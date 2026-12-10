//! Bounded Emby sign-in and paginated VOD catalog import.

use std::collections::HashSet;

use iptv_providers::Secret;
use iptv_providers::emby::{Client, Library, parse_page};
use iptv_providers::model::{ContentKind, EmbyAuth, EmbyCredentials};

use crate::ctx::Ctx;
use crate::{
    Catalog, CatalogRow, CatalogSink, Fetch, ImportError, Phase, Progress, ProgressSink,
    SourceMeta, Step,
};

const PAGE_SIZE: u32 = 200;

pub(crate) async fn import<F: Fetch, P: ProgressSink>(
    ctx: &mut Ctx<'_, F, P>,
    credentials: &EmbyCredentials,
) -> Result<Catalog, ImportError> {
    let mut credentials = credentials.clone();
    let client = Client::new(&credentials.server_url, &credentials.device_id)
        .map_err(|error| ImportError::provider(Step::Authentication, error))?;
    credentials.server_url = client.base_url().to_owned();
    let mut server_name = None;
    if let EmbyAuth::SignIn { password } = &credentials.auth {
        ctx.phase(Phase::Authenticating);
        let step = Step::Authentication;
        let response = ctx
            .send(step, client.sign_in(&credentials.username, password))
            .await?;
        credentials.auth =
            Client::session(&response).map_err(|error| ImportError::provider(step, error))?;
        if let EmbyAuth::Session { token, .. } = &credentials.auth {
            let info = ctx
                .send(Step::AccountInfo, client.server_info(token))
                .await?;
            server_name = Client::server_name(&info)
                .map_err(|error| ImportError::provider(Step::AccountInfo, error))?;
        }
    }
    let EmbyAuth::Session { user_id, token, .. } = &credentials.auth else {
        return Err(ImportError::InvalidConfig("missing Emby session".into()));
    };
    let step = Step::Categories(ContentKind::Movie);
    ctx.phase(Phase::Connecting);
    let response = ctx.send(step, client.views(user_id, token)).await?;
    let groups =
        Client::libraries(&response).map_err(|error| ImportError::provider(step, error))?;
    let mut catalog = Catalog::new(SourceMeta::Emby {
        credentials: credentials.clone(),
        server_name,
    });
    let mut sink = ctx.catalog_sink.take();
    let begin = if let Some(sink) = &mut sink {
        sink.begin_step()
            .map_err(|error| ImportError::Storage(error.to_string()))
    } else {
        Ok(())
    };
    let result = match begin {
        Ok(()) => {
            let loaded = import_libraries(
                ctx,
                &mut catalog,
                (&client, user_id, token),
                groups,
                &mut sink,
            )
            .await;
            let ended = if let Some(sink) = &mut sink {
                sink.end_step(loaded.is_ok())
                    .map_err(|error| ImportError::Storage(error.to_string()))
            } else {
                Ok(())
            };
            loaded.and(ended)
        }
        Err(error) => Err(error),
    };
    ctx.catalog_sink = sink;
    result?;
    catalog.set_transport_stats(&ctx.stats);
    ctx.phase(Phase::Done);
    Ok(catalog)
}

async fn import_libraries<F: Fetch, P: ProgressSink>(
    ctx: &mut Ctx<'_, F, P>,
    catalog: &mut Catalog,
    account: (&Client, &str, &Secret),
    groups: Vec<Library>,
    sink: &mut Option<&mut dyn CatalogSink>,
) -> Result<(), ImportError> {
    let (client, user_id, token) = account;
    let mut seen = HashSet::new();
    for group in groups
        .into_iter()
        .flat_map(iptv_providers::emby::Library::groups)
    {
        let kind = group.kind;
        let step = Step::Items(kind);
        let mut start = 0u32;
        let mut previous_first = None;
        crate::xtream::accept_row(
            catalog,
            sink,
            CatalogRow::Group(group.clone()),
            ctx.limits,
            false,
        )?;
        loop {
            let response = ctx
                .send(step, client.items(user_id, token, &group, start, PAGE_SIZE))
                .await?;
            let page = parse_page(&response).map_err(|error| ImportError::provider(step, error))?;
            let count = u32::try_from(page.items.len()).unwrap_or(u32::MAX);
            let first = page.items.first().map(|item| item.id.clone());
            if first.is_some() && first == previous_first {
                return Err(ImportError::parse(
                    step,
                    crate::ParseProblem::InvalidBody("Emby pagination did not advance".into()),
                ));
            }
            previous_first = first;
            for item in page.items {
                ctx.check()?;
                let expected = if kind == ContentKind::Movie {
                    "Movie"
                } else {
                    "Series"
                };
                if item.item_type.as_deref() != Some(expected)
                    || item.id.trim().is_empty()
                    || item.name.trim().is_empty()
                {
                    catalog.stats.skipped += 1;
                    continue;
                }
                let progress = item.progress();
                let groups = vec![group.id.clone()];
                let (id, row) = if kind == ContentKind::Movie {
                    let item = item.movie(groups);
                    (item.id.clone(), CatalogRow::Vod(item))
                } else {
                    let item = item.series(groups);
                    (item.id.clone(), CatalogRow::Series(item))
                };
                if seen.insert(id.clone()) {
                    crate::xtream::accept_row(catalog, sink, row, ctx.limits, false)?;
                    if let Some(sink) = &mut *sink
                        && let Some(progress) = progress
                    {
                        let vod_kind = if kind == ContentKind::Movie {
                            iptv_core::vod::Kind::Movie
                        } else {
                            iptv_core::vod::Kind::Series
                        };
                        sink.provider_progress(vod_kind, &id, progress)
                            .map_err(|error| ImportError::Storage(error.to_string()))?;
                    }
                }
            }
            let previous = start;
            start = start.saturating_add(count);
            ctx.stats.pages += 1;
            ctx.report(Progress {
                items: catalog.stats.content_items,
                ..Progress::phase(Phase::Items(kind))
            });
            if start == previous
                || page
                    .total_record_count
                    .map_or(count < PAGE_SIZE, |total| start >= total)
            {
                break;
            }
        }
    }
    Ok(())
}
