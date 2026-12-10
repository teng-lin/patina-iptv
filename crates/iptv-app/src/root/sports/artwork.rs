//! Resolves images for mounted Sports rows through the runtime's artwork policy.

use std::{cell::OnceCell, rc::Rc};

use iptv_core::sports::TeamKey;
use iptv_runtime::{
    Runtime,
    sports::fixtures::{ArtworkCache, ArtworkPolicy, ArtworkVisibility},
};
use nsh_core::{element::ImageSrc, prelude::*};
use tokio::sync::Semaphore;

use super::SearchIndex;
use crate::host::Extent;

pub(super) struct Artwork {
    runtime: Rc<Runtime>,
    policy: ArtworkPolicy,
    cache: OnceCell<ArtworkCache>,
    visible: Signal<bool>,
    requests: Semaphore,
}

impl Artwork {
    pub(super) fn configured(runtime: Rc<Runtime>) -> Option<Rc<Self>> {
        let revision = std::env::var("PATINA_SPORTS_ESPN_ARTWORK_POLICY")
            .unwrap_or_else(|_| "espn-team-logos-v1".to_owned());
        if revision == "0" {
            return None;
        }
        let policy = ArtworkPolicy::new("espn", &revision, &["https://a.espncdn.com"])?;
        Some(Rc::new(Self {
            runtime,
            policy,
            cache: OnceCell::new(),
            visible: signal(false),
            requests: Semaphore::new(2),
        }))
    }

    pub(super) fn update(&self, consent: bool, visible: bool) {
        let visible = consent && visible;
        if visible {
            let cache = self
                .cache
                .get_or_init(|| self.runtime.sports_artwork(extent));
            cache.set_policy(Some(self.policy.clone()));
            cache.set_visibility(ArtworkVisibility::Visible);
        } else if let Some(cache) = self.cache.get() {
            cache.set_visibility(ArtworkVisibility::Hidden);
            if !consent {
                cache.set_policy(None);
            }
        }
        self.visible.set(visible);
    }

    pub(super) fn retire(&self) {
        if let Some(cache) = self.cache.get() {
            cache.set_visibility(ArtworkVisibility::Hidden);
            cache.set_policy(None);
        }
    }

    pub(super) fn source(
        self: &Rc<Self>,
        SearchIndex(index): SearchIndex,
        team: TeamKey,
        dark: Memo<bool>,
    ) -> Signal<Option<ImageSrc>> {
        let shown = signal(None);
        let logos = computed(move || {
            index.with(|snapshot| {
                snapshot.as_ref().map_or_else(Vec::new, |snapshot| {
                    snapshot.team_logos(&team, dark.get()).cloned().collect()
                })
            })
        });
        let artwork = Rc::clone(self);
        effect(move || {
            shown.set(None);
            if !artwork.visible.get() {
                return;
            }
            let mut logos = logos.get();
            let Some(cache) = artwork.cache.get() else {
                return;
            };
            let now = crate::kit::clock::wall_unix();
            if let Some((priority, image)) = logos
                .iter()
                .enumerate()
                .find_map(|(at, logo)| cache.cached_team_logo(logo, now).map(|image| (at, image)))
            {
                shown.set(Some(
                    crate::kit::content_image::data_uri(image.bytes()).into(),
                ));
                logos.truncate(priority);
            }
            if logos.is_empty() {
                return;
            }
            let artwork = Rc::clone(&artwork);
            let cache = cache.clone();
            // NSH cancels this task when the virtual row unmounts or its team changes.
            drop(spawn(async move {
                let Ok(_permit) = artwork.requests.acquire().await else {
                    return;
                };
                for logo in logos {
                    let now = crate::kit::clock::wall_unix();
                    if let Ok(Some(image)) = cache.fetch_team_logo(&logo, now).await {
                        shown.set(Some(
                            crate::kit::content_image::data_uri(image.bytes()).into(),
                        ));
                        break;
                    }
                }
            }));
        });
        shown
    }
}

fn extent(bytes: &[u8]) -> Option<(u32, u32)> {
    match crate::host::image_extent(bytes) {
        Extent::Pixels(width, height) => Some((width, height)),
        Extent::Vector | Extent::Unknown => None,
    }
}
