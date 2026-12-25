use crate::screens::vod_view;
use crate::shell::mixed::{
    custom_surface,
    vod::{bind, bind_browse},
};
use crate::stores::vod::VodStore;
use iptv_core::vod::Kind;
use nsh_core::prelude::*;

/// Whether an installed page draws the whole library of `kind`.
pub(crate) fn full_library(kind: Kind) -> bool {
    match kind {
        Kind::Movie => custom_surface("full-movies"),
        Kind::Series => custom_surface("full-shows"),
        Kind::Episode => false,
    }
}

impl super::ScreenHost {
    pub(crate) fn vod(
        self,
        store: VodStore,
        covered: impl Fn() -> bool + Copy + 'static,
    ) -> impl IntoElement {
        let (detail, browse) =
            Self::renderers(|props| (props.render_vod_detail, props.render_vod_browse)).unzip();
        vod_view::mixed_layer(
            vod_view::VodRenderers {
                detail,
                browse,
                custom_surface: |kind, full| match (kind, full) {
                    (kind, true) => full_library(kind),
                    (Kind::Movie, false) => custom_surface("movies"),
                    (Kind::Series, false) => custom_surface("shows"),
                    (Kind::Episode, false) => false,
                },
                // The other windows get a frozen page for every frame.
                posters: self.surface == 0,
            },
            self.binder(bind),
            self.binder(bind_browse),
            store,
            self.kit,
            self.touch,
            covered,
        )
    }
}
