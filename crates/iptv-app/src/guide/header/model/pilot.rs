//! Stable snapshot projection for the Guide header text, time bar label, and
//! empty-state mixed-screens TSX slice.
//!
//! Only discrete snapshot strings, quantized progress (0..=100), and typed
//! action indices cross into TSX. High-frequency time pointer geometry and
//! pan-offset animations remain in Rust.

use iptv_core::guide::Airing;
use iptv_presentation::guide::timeline::MARGIN;
use iptv_presentation::guide::{PAST, Pane};
use iptv_presentation::lists::{FAVORITES, RECENT};
use nsh_core::prelude::*;

use super::super::{channel_labels, left, program_description, span};
use super::lineup::{GuideLineupNext, GuideLineupRow};
use super::{Action, Model, ProgramTarget};
use crate::clock;
use crate::kit::i18n::tr;

fn hex_rgb(color: u32) -> String {
    format!("#{:06X}", color & 0x00FF_FFFF)
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    pub(crate) frame: GuideHeaderFrame,
    actions: Vec<Action>,
}

impl Projection {
    pub(crate) fn resolve(&self, index: u32) -> Option<impl FnOnce(Model) + use<>> {
        let action = self.actions.get(index.checked_sub(1)? as usize)?.clone();
        Some(move |model: Model| model.apply(action))
    }
}

/// The lease passed to the renderer stays equal while the Guide frame repaints.
/// The mounted TSX view reads the frame for this surface separately.
#[derive(Clone, Copy, Debug, PartialEq, Eq, JsObject)]
pub struct GuideSurface {
    pub surface: u32,
    pub mount: u32,
}

impl GuideSurface {
    pub(crate) fn key(self) -> String {
        format!("{}:{}", self.surface, self.mount)
    }
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct GuideHeaderFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub visible: bool,
    pub accent_color: String,
    pub ruler_date_color: String,
    pub game_title: String,
    pub game_notice: String,
    pub channel_name: String,
    pub favorite: bool,
    pub program_title: String,
    pub source_label: String,
    pub time_span: String,
    pub time_left: String,
    pub live: bool,
    pub progress_pct: u32,
    pub description: String,
    pub menu_label: String,
    pub open_menu: u32,
    pub program_target: u32,
    pub ruler_date_time: String,
    pub ruler_now_label: String,
    pub ruler_now: u32,
    pub empty: bool,
    pub empty_message: String,
    pub empty_action_id: String,
    pub empty_action_label: String,
    pub empty_action_focused: bool,
    pub empty_action: u32,
    /// Whether keys move in the guide now, and not in the groups or the rail.
    pub lineup_keys: bool,
    /// The guide cursor's time, over `lineup`.
    pub lineup_time: String,
    pub lineup_next: GuideLineupNext,
    /// The focused row and the visible rows beside it at that time, in list
    /// order. Display only.
    pub lineup: Vec<GuideLineupRow>,
}

impl Model {
    pub(crate) fn paint_focus(self, frame: &mut GuideHeaderFrame) {
        frame.empty_action_focused &= self.keys_shown.get();
    }

    /// Fills the rows after the command stamp. They offer no action, so a
    /// neighbour's change must not retire a press on the focused programme.
    pub(crate) fn paint_lineup(self, frame: &mut GuideHeaderFrame) {
        if frame.visible {
            frame.lineup_keys = self.keys_shown.get() && self.store.focus_pane() == Pane::Guide;
            self.lineup.with(|lineup| {
                frame.lineup_time.clone_from(&lineup.time);
                frame.lineup_next.clone_from(&lineup.next);
                frame.lineup.clone_from(&lineup.rows);
            });
        }
    }

    pub(crate) fn project(self) -> Projection {
        if !self.visible() {
            return Projection::default();
        }
        let store = self.store;
        let hooks = store.hooks();
        let covered = self.covered.get();

        let mut actions = Vec::new();
        let mut register = |action: Action| {
            actions.push(action);
            u32::try_from(actions.len()).expect("guide header action count fits in u32")
        };

        let facts = store.facts();
        let (game_title, game_notice) = facts.game_guide.as_ref().map_or_else(
            || (String::new(), String::new()),
            |guide| {
                (
                    guide.title.clone(),
                    guide.notice.clone().unwrap_or_default(),
                )
            },
        );

        let focused = self.program.get();
        let catalog = (hooks.catalog)();
        let (
            channel_name,
            source_label,
            favorite,
            program_title,
            time_span,
            time_left,
            live,
            progress_pct,
        ) = if let Some((_, now, _, ch, program)) = focused {
            (hooks.library_version)();
            (hooks.data_version)();
            let single_playlist = (hooks.single_playlist_name)();
            let (raw_name, source_label) =
                channel_labels(&*catalog, ch, single_playlist.as_deref());
            let channel_name = (hooks.channel_label)(raw_name);
            let favorite = (hooks.favorites_contains)(ch);
            let program_title = crate::kit::listing_labels::history_title(
                crate::kit::listing_labels::listing(catalog.listing(ch, program)),
                store.list_entry() == RECENT,
            );
            let timing = iptv_presentation::player_info::ProgramTiming::in_guide(program, now);
            let live = timing.airing == Airing::Live;
            let progress_pct = if live {
                (timing.progress.clamp(0.0, 1.0) * 100.0).round() as u32
            } else {
                0
            };
            (
                channel_name,
                source_label,
                favorite,
                program_title,
                span(program),
                left(now, program),
                live,
                progress_pct,
            )
        } else {
            (
                String::new(),
                String::new(),
                false,
                String::new(),
                String::new(),
                String::new(),
                false,
                0,
            )
        };

        // Description uses the 160ms debounced `settled` signal so rapid held-key
        // navigation does not churn description text across the JS bridge.
        (hooks.guide_pages)();
        let description = self
            .settled
            .with(|p| {
                let (_, _, _, ch, program) = (*p)?;
                program_description(&*catalog, ch, program)
            })
            .unwrap_or_default();

        let inline_order_open = (hooks.inline_order_open)();
        let current_target = (!covered && !inline_order_open)
            .then(|| ProgramTarget::of(focused, &*catalog))
            .flatten();
        let program_target = self.program_target.with(|state| {
            if state.0 != current_target {
                state.0 = current_target.clone();
                state.1 = state.1.wrapping_add(1);
            }
            state.1
        });
        let (menu_label, open_menu) = if let Some(target) = current_target {
            (
                tr("More options").to_owned(),
                register(Action::OpenProgramMenu(target)),
            )
        } else {
            (String::new(), 0)
        };

        // Stable ruler date/time label (changes only when minute or band day changes).
        (hooks.guide_data)();
        let now = store.focus_now();
        let band_base = self
            .ruler
            .band_base
            .get()
            .unwrap_or_else(|| now - PAST - MARGIN);
        let shown = band_base + MARGIN + PAST;
        let unix = iptv_core::guide::unix_of(&*catalog, shown);
        let ruler_date_time = format!(
            "{}  {}",
            iptv_presentation::clock::date(
                unix,
                crate::kit::clock::offset_minutes(unix),
                crate::kit::i18n::clock_style()
            ),
            clock(now)
        );
        let guide_order_open = (hooks.guide_order_open)();
        let (ruler_now_label, ruler_now) = if !guide_order_open && self.ruler.away.get() && !covered
        {
            (tr("Now").to_owned(), register(Action::ToNow))
        } else {
            (String::new(), 0)
        };

        // Empty state presentation and remote-focused action button.
        // The empty overlay opts its button back into pointer events. Retire
        // that button and its command while the grid owns reordering.
        let empty = !guide_order_open && store.list_len() == 0 && facts.game_guide.is_none();
        let (
            empty_message,
            empty_action_id,
            empty_action_label,
            empty_action_focused,
            empty_action,
        ) = if empty {
            let remove_missing = (hooks.missing_favorites_empty)();
            let settings_available = (hooks.empty_group_settings_available)();
            let message = match store.list_entry() {
                    FAVORITES if remove_missing => (hooks.missing_favorites_empty_text)(),
                    FAVORITES => tr(
                        "No favorite channels yet. Hold OK (or press Menu) on a channel and choose “Add to favorites”, or star channels with “Manage favorites…”.",
                    )
                    .to_owned(),
                    RECENT => tr("Channels you watch will appear here.").to_owned(),
                    _ => tr("This group has no channels.").to_owned(),
                };
            let focused_guide = store.focus_pane() == Pane::Guide;
            if remove_missing && !covered {
                (
                    message,
                    "missing-favorites-remove".to_owned(),
                    tr("Remove missing favorites…").to_owned(),
                    focused_guide,
                    register(Action::RemoveMissingFavorites),
                )
            } else if settings_available && !remove_missing && !covered {
                (
                    message,
                    "guide-empty-group-settings".to_owned(),
                    tr("Group settings").to_owned(),
                    focused_guide,
                    register(Action::OpenEmptyGroupSettings),
                )
            } else {
                (message, String::new(), String::new(), false, 0)
            }
        } else {
            (String::new(), String::new(), String::new(), false, 0)
        };

        let frame = GuideHeaderFrame {
            visible: true,
            accent_color: hex_rgb(self.accent_light.get()),
            ruler_date_color: hex_rgb(self.ruler_date_color.get()),
            game_title,
            game_notice,
            channel_name,
            favorite,
            program_title,
            source_label,
            time_span,
            time_left,
            live,
            progress_pct,
            description,
            menu_label,
            open_menu,
            program_target,
            ruler_date_time,
            ruler_now_label,
            ruler_now,
            empty,
            empty_message,
            empty_action_id,
            empty_action_label,
            empty_action_focused,
            empty_action,
            ..GuideHeaderFrame::default()
        };

        Projection { frame, actions }
    }
}
