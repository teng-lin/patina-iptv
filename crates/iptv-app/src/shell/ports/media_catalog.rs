//! Live runtime adapter for the read-only media service.

use std::rc::Rc;
use std::time::Duration;

use iptv_core::parental::Target;
use iptv_core::vod::{Kind, Query};
use iptv_runtime::Runtime;
use iptv_runtime::model::VodListQuery;

use crate::shell::services::media_catalog::{MediaPort, Playlist, Titles};
use crate::stores::ports::BoxFuture;

pub(crate) struct LiveMediaPort {
    runtime: Rc<Runtime>,
}

impl LiveMediaPort {
    pub(crate) fn new(runtime: Rc<Runtime>) -> Self {
        Self { runtime }
    }
}

impl MediaPort for LiveMediaPort {
    fn listed(&self, target: &Target) -> bool {
        self.runtime.parental_allowed(target) && !self.runtime.parental_is_blocked(target)
    }

    fn access_revision(&self) -> (u64, u64, u64) {
        self.runtime.parental_access_revision()
    }

    fn playlists(&self) -> Vec<Playlist> {
        self.runtime
            .playlists()
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p.policy.enabled)
            .map(|p| (p.id.0, p.incarnation))
            .collect()
    }

    fn titles(&self, kind: Kind, at_least: u32) -> BoxFuture<Titles> {
        let runtime = Rc::clone(&self.runtime);
        Box::pin(async move {
            let query = VodListQuery::Catalog {
                query: Query {
                    kind,
                    ..Query::default()
                },
                offset: 0,
                at_least,
            };
            let list = runtime.vod_list(query, false).await.map_err(|_| ())?;
            Ok((list.page.cards, list.page.more))
        })
    }

    fn pause(&self) -> BoxFuture<()> {
        Box::pin(nsh_core::prelude::timer(Duration::from_secs(1)))
    }
}
