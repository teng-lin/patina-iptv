//! Stable snapshot projection for the Guide header text, time bar label, and
//! empty-state mixed-screens TSX slice.
//!
//! Only discrete snapshot strings, quantized progress (0..=100), and typed
//! action indices cross into TSX. High-frequency time pointer geometry and
//! pan-offset animations remain in Rust.

use iptv_core::guide::Airing;
use iptv_presentation::guide::timeline::MARGIN;
use iptv_presentation::guide::{PAST, Pane, STEP};
use iptv_presentation::lists::{ALL, FAVORITES, RECENT};
use nsh_core::prelude::*;

use super::super::{PREVIEW_MARGIN, channel_labels, left, program_description, span};
use super::lineup::{GuideLineupNext, GuideLineupRow};
use super::{Action, Model, ProgramTarget};
use crate::kit::i18n::tr;

fn hex_rgb(color: u32) -> String {
    format!("#{:06X}", color & 0x00FF_FFFF)
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    pub(crate) frame: GuideHeaderFrame,
    pub(crate) logos: Vec<Option<String>>,
    actions: Vec<Action>,
    // Retire even when adjacent channels have identical projected content.
    wheel_origin: Option<usize>,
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

/// What a layout for the whole browsing screen needs beside the header and the
/// lineup. The view fills the guide from the window's top left, and the video
/// lies behind it. An action of 0 is not offered.
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct GuideFullFrame {
    pub active: bool,
    /// `ready`, `loading` or `empty`.
    pub state: String,
    /// A native prompt or menu is open over the guide. No action is offered.
    pub covered: bool,
    pub list_name: String,
    /// Where the player shows. Leave it clear.
    pub preview_x: f32,
    pub preview_y: f32,
    pub preview_width: f32,
    pub preview_height: f32,
    pub playing: bool,
    /// The playing channel's name, which no row may carry. Empty while it is refused.
    pub playing_name: String,
    pub preview_focused: bool,
    /// The native rail or groups are open over the left edge.
    pub columns_open: bool,
    pub columns_width: f32,
    pub open_player: u32,
    /// Leaves an open game guide first.
    pub open_groups: u32,
    pub favorites_label: String,
    pub open_favorites: u32,
    pub timeline: bool,
    pub switch_page: u32,
    pub page_version: u32,
    pub home: u32,
    pub add_playlist: u32,
    pub add_label: String,
    pub add_focused: bool,
    /// One-based rail row, or zero outside the destination list.
    pub destination_focus: u32,
    pub list_focus: bool,
    pub all_label: String,
    pub open_all: u32,
    pub open_rail: u32,
    pub close_columns: u32,
    /// The guide moves its own focus for a television's remote.
    pub remote: bool,
    /// Returns the remote to the programmes.
    pub leave_controls: u32,
    /// Tell whether Back leaves the app from here, as from a menu.
    pub at_root: u32,
    pub not_at_root: u32,
    /// Whether the guide moves the focus, and not the app.
    pub controls_active: bool,
    /// Which visit `control_keys` belongs to.
    pub control_entry: u32,
    /// The keys of this visit, oldest first: `u`, `d`, `l` and `r`, `o` for OK,
    /// `m` for Menu, `b` for Back, `g` out of the groups, `c` a chosen group.
    pub control_keys: String,
    pub row_up: u32,
    pub row_down: u32,
    /// Signed wheel grants at index 9 + delta. Empty when disabled.
    pub wheel_rows: Vec<u32>,
    pub rows_up: u32,
    pub rows_down: u32,
    pub earlier: u32,
    pub later: u32,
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
    /// order. Only a full-screen layout gets actions on them.
    pub lineup: Vec<GuideLineupRow>,
    pub full: GuideFullFrame,
}

impl Model {
    pub(crate) fn paint_focus(self, frame: &mut GuideHeaderFrame) {
        frame.empty_action_focused &= self.keys_shown.get();
    }

    /// Fills the rows after the command stamp. They offer no action, so a
    /// neighbour's change must not retire a press on the focused programme.
    /// A full-screen layout's rows do, and `project` has filled them.
    pub(crate) fn paint_lineup(self, frame: &mut GuideHeaderFrame) {
        if frame.visible {
            frame.lineup_keys = self.keys_shown.get() && self.store.focus_pane() == Pane::Guide;
            if frame.full.active {
                let controls = self.store.facts().controls;
                frame.full.controls_active =
                    crate::guide::remote::place(self.store).is_some_and(|place| place.own());
                frame.lineup_keys &= !frame.full.controls_active;
                if let Some((x, y, width, height)) = crate::guide::remote::corner(self.store) {
                    frame.full.preview_x = x;
                    frame.full.preview_y = y;
                    frame.full.preview_width = width;
                    frame.full.preview_height = height;
                }
                frame.full.control_entry = controls.entry;
                frame.full.control_keys = controls.keys;
                frame.full.preview_focused =
                    self.keys_shown.get() && self.store.focus_pane() == Pane::Preview;
                return;
            }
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
        let full = self.listed.get();
        let mut lineup = if full {
            self.lineup.get()
        } else {
            super::lineup::Lineup::default()
        };
        // A full-screen layout says no more about the focused programme over
        // its rows than in them.
        let focused_row = lineup.rows.iter().find(|row| row.focused).cloned();
        let withheld = full
            && focused_row
                .as_ref()
                .is_none_or(|row| row.state == "unavailable");
        let (
            mut channel_name,
            source_label,
            favorite,
            mut program_title,
            time_span,
            time_left,
            live,
            progress_pct,
        ) = if let Some((_, now, _, ch, program)) = focused.filter(|_| !withheld) {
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

        if full && let Some(row) = &focused_row {
            channel_name.clone_from(&row.channel);
            program_title.clone_from(&row.title);
        }

        // Description uses the 160ms debounced `settled` signal so rapid held-key
        // navigation does not churn description text across the JS bridge.
        (hooks.guide_pages)();
        let described = !full || focused_row.is_some_and(|row| row.state == "title");
        let description = self
            .settled
            .with(|p| {
                let (_, _, row, ch, program) = (*p)?;
                // The settled programme can be one the focus has just left.
                let stale =
                    focused.map(|(_, _, row, ch, p)| (row, ch, p)) != Some((row, ch, program));
                if !described || (full && stale) {
                    return None;
                }
                program_description(&*catalog, ch, program)
            })
            .unwrap_or_default();

        let inline_order_open = (hooks.inline_order_open)();
        let current_target = (!covered && !inline_order_open && !withheld)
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
        let ruler_date_time = super::super::ruler_label(&*catalog, shown, now);
        let guide_order_open = (hooks.guide_order_open)();
        let (ruler_now_label, ruler_now) = if !guide_order_open
            && (self.ruler.away.get() || crate::guide::remote::before_now(store))
            && !covered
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

        if let Some(keys) = self.row_keys {
            if !full || covered || lineup.access != (hooks.row_access)() {
                keys.with(super::row_keys::RowKeys::retire);
            } else {
                let candidates: Vec<_> = lineup
                    .targets
                    .iter()
                    .zip(&lineup.positions)
                    .map(|(target, position)| {
                        let super::ChannelTarget::Key(key) = &target.as_ref()?.channel else {
                            return None;
                        };
                        Some(((*position)?, key.as_str()))
                    })
                    .collect();
                let tokens =
                    keys.with(|state| state.project(lineup.generation, lineup.access, &candidates));
                for (row, token) in lineup.rows.iter_mut().zip(tokens) {
                    row.row_key = token;
                }
            }
        }
        let mut wheel_origin = None;
        let full = if full {
            let playing_index = (hooks.playing_channel)();
            let playing_name = playing_index
                .filter(|&index| (hooks.parental_allows)(index))
                .map(|index| (hooks.channel_label)(catalog.channel_name(index)))
                .unwrap_or_default();
            let playing_channel = playing_index
                .and_then(|index| catalog.channel_key(index))
                .map(super::ChannelTarget::Key);
            for (row, target) in lineup.rows.iter_mut().zip(lineup.targets) {
                row.playing = target
                    .as_ref()
                    .is_some_and(|t| Some(&t.channel) == playing_channel.as_ref());
                if let Some(target) = target.filter(|_| !covered) {
                    row.select = register(Action::Watch(target.clone()));
                    row.menu = register(Action::RowMenu(target));
                }
            }
            // OK on the remote asks for the PIN here, so a press can too. Only
            // on what airs now: anything else opens details, which name it.
            if withheld
                && !covered
                && focused.is_some_and(|(_, now, _, _, p)| p.airing(now) == Airing::Live)
                && let Some(target) = ProgramTarget::of(focused, &*catalog)
                && let Some(row) = lineup.rows.iter_mut().find(|row| row.focused)
            {
                row.select = register(Action::WatchFocused(target));
            }
            let mut offer = |offered: bool, action: Action| {
                if offered && !covered {
                    register(action)
                } else {
                    0
                }
            };
            let (row, len) = (store.focus_channel(), store.list_len());
            let columns_open = (hooks.columns_shown)();
            let playing = (hooks.has_active_playback)();
            let page = super::lineup::PAGE as isize;
            // A game guide stays at its kickoff, and the time moves only while
            // the rows have the focus.
            let timed = len > 0 && facts.game_guide.is_none() && store.focus_pane() == Pane::Guide;
            let (preview_width, preview_height) = (hooks.guide_header)().preview;
            let entries = (hooks.visible_entries)();
            let list_label = |entry| {
                if !covered && facts.game_guide.is_none() && entries.position(entry).is_some() {
                    crate::kit::listing_labels::entry_name(entry, &*catalog)
                } else {
                    String::new()
                }
            };
            use crate::stores::guide::Shelf;
            let shelf = facts.shelf.filter(|_| facts.game_guide.is_none());
            let timeline = shelf == Some(Shelf::Timeline)
                || (shelf.is_none() && facts.timeline_page && facts.game_guide.is_none());
            let destination_focus = match shelf {
                Some(Shelf::Destination(item)) => (hooks.rail_items)()
                    .iter()
                    .position(|v| *v == item)
                    .map_or(0, |i| i as u32 + 1),
                _ => 0,
            };
            let favorites_label = list_label(FAVORITES);
            let all_label = list_label(ALL);
            let mut frame = GuideFullFrame {
                active: true,
                timeline,
                home: offer(
                    shelf.is_some() || (timeline && crate::wiring::navigation::guide_backdrop()),
                    Action::Timeline(false),
                ),
                add_playlist: offer(
                    shelf.is_some() && hooks.add_playlist.is_some(),
                    Action::AddPlaylist,
                ),
                add_label: tr("Add playlist").to_owned(),
                add_focused: shelf == Some(Shelf::AddPlaylist),
                page_version: 0,
                switch_page: offer(facts.game_guide.is_none(), Action::Timeline(!timeline)),
                destination_focus,
                list_focus: matches!(shelf, Some(Shelf::List(_))),
                open_favorites: offer(
                    !favorites_label.is_empty() && store.list_entry() != FAVORITES,
                    Action::OpenList(FAVORITES),
                ),
                favorites_label,
                open_all: offer(
                    !all_label.is_empty() && store.list_entry() != ALL,
                    Action::OpenList(ALL),
                ),
                all_label,
                state: if len == 0 {
                    "empty"
                } else if lineup.rows.is_empty() {
                    "loading"
                } else {
                    "ready"
                }
                .to_owned(),
                covered,
                list_name: (hooks.list_name)(),
                preview_x: PREVIEW_MARGIN,
                preview_y: self.ruler.top() + PREVIEW_MARGIN,
                preview_width,
                preview_height,
                playing,
                playing_name,
                preview_focused: false,
                columns_open,
                columns_width: crate::guide::rail::width(store)
                    + crate::guide::panels::groups_width(store),
                open_player: offer(playing, Action::OpenPlayer),
                open_groups: offer(true, Action::OpenGroups),
                open_rail: offer(true, Action::OpenRail),
                close_columns: offer(columns_open, Action::CloseColumns),
                leave_controls: offer(
                    crate::wiring::navigation::guide_controls(),
                    Action::LeaveControls,
                ),
                at_root: offer(
                    crate::wiring::navigation::guide_controls(),
                    Action::ControlsRoot(true),
                ),
                not_at_root: offer(
                    crate::wiring::navigation::guide_controls(),
                    Action::ControlsRoot(false),
                ),
                remote: crate::wiring::navigation::guide_controls(),
                controls_active: false,
                control_entry: 0,
                control_keys: String::new(),
                row_up: offer(row > 0, Action::Rows(-1)),
                row_down: offer(row + 1 < len, Action::Rows(1)),
                wheel_rows: Vec::new(),
                rows_up: offer(row > 0, Action::Rows(-page)),
                rows_down: offer(row + 1 < len, Action::Rows(page)),
                earlier: offer(timed, Action::Minutes(-STEP)),
                later: offer(timed, Action::Minutes(STEP)),
            };
            frame.wheel_rows = super::wheel::grants(
                row < len && !covered,
                frame.row_up,
                frame.row_down,
                |delta| offer(true, Action::Rows(delta)),
            );
            if !frame.wheel_rows.is_empty() {
                wheel_origin = Some(row);
            }
            frame
        } else {
            GuideFullFrame::default()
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
            lineup_time: lineup.time,
            lineup_next: lineup.next,
            lineup: lineup.rows,
            full,
            ..GuideHeaderFrame::default()
        };

        Projection {
            frame,
            actions,
            wheel_origin,
            logos: if (hooks.show_channel_logos)() {
                lineup.logos
            } else {
                Vec::new()
            },
        }
    }
}
