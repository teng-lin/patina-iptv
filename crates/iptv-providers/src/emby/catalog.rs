//! Emby libraries and items mapped to the shared Movies & Shows catalog.

use serde::Deserialize;

use super::{Client, TICKS_PER_MS, decode};
use crate::model::{ContentKind, Episode, Group, Series, SourceKind, StreamLocator, VodItem};
use crate::{ContentId, GroupId, HttpRequest, HttpResponse, ProviderError, Secret};

const FIELDS: &str = "Overview,DateCreated";

/// One accessible Emby view.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Library {
    id: String,
    name: String,
    collection_type: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Libraries {
    items: Vec<Library>,
}

impl Library {
    /// Movie and TV views map directly to Movies & Shows categories.
    pub fn groups(self) -> impl Iterator<Item = Group> {
        let kinds: &[_] = match self.collection_type.as_deref() {
            Some("movies") => &[ContentKind::Movie],
            Some("tvshows") => &[ContentKind::Series],
            Some("mixed" | "") | None => &[ContentKind::Movie, ContentKind::Series],
            _ => &[],
        };
        kinds.iter().map(move |&kind| Group {
            id: GroupId::from_provider(SourceKind::Emby, kind, &self.id),
            name: self.name.clone(),
            kind,
            provider_id: Some(self.id.clone()),
            adult: false,
        })
    }
}

/// A page of library items or episodes in Emby's sort order.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ItemPage {
    pub items: Vec<Item>,
    pub total_record_count: Option<u32>,
}

/// A movie, show, season or episode returned by Emby.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Item {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "Type")]
    pub item_type: Option<String>,
    pub overview: Option<String>,
    date_created: Option<String>,
    pub production_year: Option<u16>,
    pub community_rating: Option<f64>,
    pub run_time_ticks: Option<u64>,
    pub index_number: Option<u32>,
    pub parent_index_number: Option<u32>,
    pub user_data: Option<UserData>,
    #[serde(default, deserialize_with = "nullable")]
    image_tags: std::collections::BTreeMap<String, String>,
    #[serde(default, deserialize_with = "nullable")]
    backdrop_image_tags: Vec<String>,
}

/// Emby's saved position and watched flag for the signed-in account.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct UserData {
    #[serde(default)]
    pub playback_position_ticks: u64,
    #[serde(default)]
    pub played: bool,
    last_played_date: Option<String>,
}

fn nullable<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

/// Decode a list response with paging metadata.
pub fn parse_page(response: &HttpResponse) -> Result<ItemPage, ProviderError> {
    decode(response)
}

/// Decode fresh metadata for an individual item.
pub fn parse_item(response: &HttpResponse) -> Result<Item, ProviderError> {
    decode(response)
}

impl Client {
    pub fn views(&self, user: &str, token: &Secret) -> HttpRequest {
        self.request(self.endpoint(&["Users", user, "Views"], &[]), Some(token))
    }

    pub fn libraries(response: &HttpResponse) -> Result<Vec<Library>, ProviderError> {
        Ok(decode::<Libraries>(response)?.items)
    }

    pub fn items(
        &self,
        user: &str,
        token: &Secret,
        group: &Group,
        start: u32,
        limit: u32,
    ) -> HttpRequest {
        self.request(
            self.endpoint(
                &["Users", user, "Items"],
                &[
                    ("ParentId", group.provider_id.as_deref().unwrap_or_default()),
                    ("Recursive", "true"),
                    (
                        "IncludeItemTypes",
                        if group.kind == ContentKind::Movie {
                            "Movie"
                        } else {
                            "Series"
                        },
                    ),
                    ("Fields", FIELDS),
                    ("EnableUserData", "true"),
                    ("EnableImageTypes", "Primary,Backdrop"),
                    ("ImageTypeLimit", "1"),
                    ("SortBy", "SortName"),
                    ("StartIndex", &start.to_string()),
                    ("Limit", &limit.to_string()),
                ],
            ),
            Some(token),
        )
    }

    pub fn item(&self, user: &str, token: &Secret, id: &str) -> HttpRequest {
        self.request(
            self.endpoint(&["Users", user, "Items", id], &[]),
            Some(token),
        )
    }

    /// Episodes are returned in season and episode order, including specials with season zero.
    pub fn episodes(
        &self,
        user: &str,
        token: &Secret,
        series: &str,
        start: u32,
        limit: u32,
    ) -> HttpRequest {
        self.request(
            self.endpoint(
                &["Shows", series, "Episodes"],
                &[
                    ("UserId", user),
                    ("Fields", FIELDS),
                    ("EnableUserData", "true"),
                    ("EnableImages", "false"),
                    ("IsMissing", "false"),
                    ("StartIndex", &start.to_string()),
                    ("Limit", &limit.to_string()),
                ],
            ),
            Some(token),
        )
    }

    /// Resolve an artwork reference against this source, keeping the token out of storage and caching keys.
    pub fn artwork(&self, reference: &str, token: &Secret) -> Option<HttpRequest> {
        let (id, kind, tag) = artwork_parts(reference)?;
        let mut url = self.endpoint(&["Items", &id, "Images", kind], &[]);
        if kind == "Backdrop" {
            url.path_segments_mut().ok()?.push("0");
        }
        url.query_pairs_mut()
            .append_pair("tag", &tag)
            .append_pair("maxWidth", "640");
        Some(self.request(url, Some(token)))
    }
}

fn artwork_parts(reference: &str) -> Option<(String, &str, String)> {
    let mut parts = reference.strip_prefix("emby-artwork:")?.split('/');
    let decode = |part| {
        percent_encoding::percent_decode_str(part)
            .decode_utf8()
            .ok()
            .map(|s| s.into_owned())
    };
    let id = decode(parts.next()?)?;
    let kind = parts.next()?;
    let tag = decode(parts.next()?)?;
    (parts.next().is_none()
        && !matches!(id.as_str(), "" | "." | "..")
        && !tag.is_empty()
        && matches!(kind, "Primary" | "Backdrop"))
    .then_some((id, kind, tag))
}

impl Item {
    /// Server-owned progress, when requested for the signed-in account.
    pub fn progress(&self) -> Option<iptv_core::vod::Progress> {
        let data = self.user_data.as_ref()?;
        Some(iptv_core::vod::Progress {
            position_ms: data.playback_position_ticks / TICKS_PER_MS,
            duration_ms: self.run_time_ticks.map(|ticks| ticks / TICKS_PER_MS),
            completed: data.played,
        })
    }

    /// Last playback time for choosing a resume episode across clients.
    pub fn last_played(&self) -> Option<i64> {
        parse_server_time(self.user_data.as_ref()?.last_played_date.as_deref()?)
    }

    pub fn duration_secs(&self) -> Option<u32> {
        u32::try_from(self.run_time_ticks? / (TICKS_PER_MS * 1_000)).ok()
    }

    pub fn poster(&self) -> Option<String> {
        Some(self.artwork("Primary", self.image_tags.get("Primary")?))
    }

    pub fn backdrop(&self) -> Option<String> {
        Some(self.artwork("Backdrop", self.backdrop_image_tags.first()?))
    }

    fn artwork(&self, kind: &str, tag: &str) -> String {
        format!(
            "emby-artwork:{}/{kind}/{}",
            crate::urlenc::component(&self.id),
            crate::urlenc::component(tag)
        )
    }

    fn rating_x10(&self) -> Option<u16> {
        self.community_rating
            .filter(|r| (0.0..=10.0).contains(r))
            .map(|r| (r * 10.0).round() as u16)
    }

    pub fn movie(self, groups: Vec<GroupId>) -> VodItem {
        let poster = self.poster().or_else(|| self.backdrop());
        let rating_x10 = self.rating_x10();
        let duration_secs = self.duration_secs();
        VodItem {
            id: content_id(ContentKind::Movie, &self.id),
            provider_id: Some(self.id.clone()),
            name: self.name,
            groups,
            poster,
            plot: self.overview,
            year: self.production_year,
            rating_x10,
            added: self.date_created.as_deref().and_then(parse_server_time),
            duration_secs,
            stream: StreamLocator::Emby { item_id: self.id },
            is_series: false,
            episode_numbers: Vec::new(),
        }
    }

    pub fn series(self, groups: Vec<GroupId>) -> Series {
        let poster = self.poster().or_else(|| self.backdrop());
        let rating_x10 = self.rating_x10();
        Series {
            id: content_id(ContentKind::Series, &self.id),
            provider_id: Some(self.id),
            name: self.name,
            groups,
            poster,
            plot: self.overview,
            year: self.production_year,
            rating_x10,
            last_modified: self.date_created.as_deref().and_then(parse_server_time),
        }
    }

    pub fn episode(self) -> Option<Episode> {
        if self.item_type.as_deref() != Some("Episode") || self.id.is_empty() {
            return None;
        }
        let duration_secs = self.duration_secs();
        let image = self.poster();
        Some(Episode {
            id: content_id(ContentKind::Episode, &self.id),
            provider_id: Some(self.id.clone()),
            season: self.parent_index_number?,
            number: self.index_number?,
            title: self.name,
            plot: self.overview,
            image,
            duration_secs,
            stream: StreamLocator::Emby { item_id: self.id },
        })
    }
}

fn content_id(kind: ContentKind, id: &str) -> ContentId {
    ContentId::from_provider(SourceKind::Emby, kind, id)
}

fn parse_server_time(text: &str) -> Option<i64> {
    let time = text.get(19..)?;
    let offset =
        if let Some((index, sign)) = time.char_indices().find(|(_, c)| matches!(c, '+' | '-')) {
            let (hours, minutes) = time.get(index + 1..)?.split_once(':')?;
            let hours: i32 = hours.parse().ok()?;
            let minutes: i32 = minutes.parse().ok()?;
            if !(0..=23).contains(&hours) || !(0..=59).contains(&minutes) {
                return None;
            }
            (hours * 60 + minutes) * if sign == '-' { -1 } else { 1 }
        } else {
            0
        };
    crate::time::parse_local_datetime(text, offset)
}
