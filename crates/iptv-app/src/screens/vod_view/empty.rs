//! The empty Movies or Shows catalog view: formats [`VodState`] and dispatches
//! its action on [`VodStore`].

use iptv_core::vod::Kind;
use iptv_presentation::vod::{Control, EmptyAction, ImportProblem, VodState};
use nsh_core::prelude::*;

use super::browse_copy::BrowseCopy;
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::{tr, trf};
use crate::kit::scale::Scale;
use crate::stores::vod::VodStore;

fn reason(problem: ImportProblem) -> &'static str {
    match problem {
        ImportProblem::Network => tr("no answer from the server"),
        ImportProblem::Refused => tr("the server turned the request down"),
        ImportProblem::Busy => tr("too many playlists are updating; try again shortly"),
        ImportProblem::Access => tr("access was refused"),
        ImportProblem::Format => tr("the answer was not a playlist"),
        ImportProblem::Stopped => tr("it was stopped"),
        ImportProblem::Other => tr("something went wrong"),
    }
}

pub(super) fn message(state: Option<VodState>, kind: Kind) -> String {
    let Some(state) = state else {
        return tr("No titles found.").to_owned();
    };
    match state {
        VodState::Available => tr("No titles found.").to_owned(),
        VodState::NoEligibleSource => tr(
            "Movies and shows come from Xtream Codes and Stalker playlists. M3U playlists have live channels only.",
        )
        .to_owned(),
        VodState::ImportsDisabled { .. } => {
            tr("Movie and series imports are off for this playlist.").to_owned()
        }
        VodState::Importing => tr("Importing movies and shows…").to_owned(),
        VodState::Failed { problem, .. } => trf(
            "Last refresh failed: {reason}",
            &[("reason", reason(problem).into())],
        ),
        VodState::Empty { .. } if kind == Kind::Series => {
            tr("No shows found. Refresh the playlist to look for new ones.").to_owned()
        }
        VodState::Empty { .. } => {
            tr("No movies found. Refresh the playlist to look for new ones.").to_owned()
        }
    }
}

pub(super) fn label(action: EmptyAction) -> &'static str {
    match action {
        EmptyAction::AddPlaylist => tr("Add playlist"),
        EmptyAction::PlaylistSettings(_) => tr("Playlist settings"),
        EmptyAction::Retry(_) => tr("Retry"),
        EmptyAction::Refresh(_) => tr("Refresh now"),
    }
}

pub(super) fn screen(
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    copy: BrowseCopy,
) -> impl IntoElement {
    when(
        move || store.chrome().show_empty,
        move || {
            let text = move || {
                let chrome = store.chrome();
                message(chrome.empty_state, chrome.kind)
            };
            let action = move || store.chrome().empty_action;
            view()
                .gap(move || size.px(10.0))
                .items_start()
                .test_id("vod-empty")
                .child(copy.empty_text(size, move || text().into()))
                .child(when(
                    move || action().is_some(),
                    move || {
                        super::button(
                            store,
                            kit,
                            touch,
                            size,
                            Control::Catalog,
                            move || action().map_or("", label),
                            move || store.run_empty_action(),
                        )
                        .test_id("vod-empty-action")
                    },
                ))
        },
    )
}
