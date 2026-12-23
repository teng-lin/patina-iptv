//! Feature-local model for the Guide header, ruler label, and empty-state
//! mixed-screens TSX slice.
//!
//! Owns all [`GuideStore`] access so the NSH transport only handles stable
//! snapshot text and typed action indices. High-frequency time pointer and
//! pan-offset rendering stay native in Rust.

use std::rc::Rc;

use iptv_core::guide::{Schedule, unix_of};
use nsh_core::prelude::*;

use nsh_core::element::{SignalEquals, signal_with};

use super::Focused;
use crate::stores::guide::GuideStore;

mod lineup;
pub(crate) mod pilot;

#[derive(Clone, Debug, PartialEq, Eq)]
enum ChannelTarget {
    Key(String),
    CatalogPosition { guide_data: u64, index: usize },
}

/// Ignore catalog refreshes that preserve the same channel and airtime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProgramTarget {
    channel: ChannelTarget,
    start: i64,
    end: i64,
}

impl ProgramTarget {
    fn of(focused: Focused, catalog: &dyn Schedule) -> Option<Self> {
        focused.map(|(guide_data, _, _, channel, program)| Self {
            channel: catalog
                .channel_key(channel)
                .map(ChannelTarget::Key)
                .unwrap_or(ChannelTarget::CatalogPosition {
                    guide_data,
                    index: channel,
                }),
            start: unix_of(catalog, program.start),
            end: unix_of(catalog, program.end),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    OpenProgramMenu(ProgramTarget),
    ToNow,
    RemoveMissingFavorites,
    OpenEmptyGroupSettings,
}

/// What the shell offers for drawing the lineup in place of the native rows.
/// Handed in, so that the guide does not name the shell.
#[derive(Clone, Copy)]
struct LineupHost {
    render: Prop<Option<Renderer<pilot::GuideSurface>>>,
    wanted: Memo<bool>,
}

/// The lineup over the native grid. The grid stays mounted under it, so its
/// keys, scrolling and timeline go on, and it shows whenever `shown` is false.
#[derive(Clone, Copy)]
pub(crate) struct LineupSlot {
    /// The renderer is there and asked for, keys drive the app, and the rows
    /// include the focused one. Without that row the viewer has no focus to
    /// see (a locked channel, reordering, an empty list).
    pub(crate) shown: Memo<bool>,
    lease: Memo<Option<pilot::GuideSurface>>,
    host: LineupHost,
}

impl LineupSlot {
    pub(crate) fn view(self) -> AnyElement {
        dynamic(move || {
            let render = self.host.render.get()?;
            let surface = self.lease.get()?;
            Some(
                render
                    .render(surface.key(), surface)
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_hidden(),
            )
        })
        .into_element()
    }
}

/// Stable ruler snapshot shared from native `Pan` into the TSX projection.
///
/// Only updates on discrete band-base or `away` boolean changes — never on
/// per-frame `pan.offset()` animations.
#[derive(Clone, Copy)]
pub(crate) struct RulerBinding {
    pub(super) band_base: Signal<Option<i32>>,
    pub(super) away: Signal<bool>,
    to_now: Stored<Option<Rc<dyn Fn()>>>,
    lineup_host: Signal<Option<LineupHost>>,
    lineup_slot: Stored<Option<LineupSlot>>,
}

impl RulerBinding {
    pub(crate) fn new() -> Self {
        Self {
            band_base: signal(None),
            away: signal(false),
            to_now: stored(None),
            lineup_host: signal_with(None, SignalEquals::Never),
            lineup_slot: stored(None),
        }
    }

    /// Whether the lineup takes the native rows' place while keys are used.
    fn lineup_wanted(self) -> bool {
        self.lineup_host
            .get()
            .is_some_and(|host| host.wanted.get() && host.render.get().is_some())
    }

    /// Read once by the grid, which the header is built before.
    pub(crate) fn lineup_slot(self) -> Option<LineupSlot> {
        self.lineup_slot.with(|slot| *slot)
    }

    pub(crate) fn attach(self, band_base: i32, away: bool, to_now: Rc<dyn Fn()>) {
        if self.band_base.get_untracked() != Some(band_base) {
            self.band_base.set(Some(band_base));
        }
        if self.away.get_untracked() != away {
            self.away.set(away);
        }
        self.to_now.with(|slot| *slot = Some(to_now));
    }

    pub(crate) fn update(self, band_base: i32, away: bool) {
        if self.band_base.get_untracked() != Some(band_base) {
            self.band_base.set(Some(band_base));
        }
        if self.away.get_untracked() != away {
            self.away.set(away);
        }
    }

    pub(super) fn trigger_to_now(self) {
        let cb = self.to_now.with(|slot| slot.clone());
        if let Some(cb) = cb {
            cb();
        }
    }
}

/// The rows around the cursor, read once per place rather than per frame.
/// Blank while keys repeat, like the description, unless they stand in for
/// the native rows: then they follow each key as those do.
fn lineup_of(
    store: GuideStore,
    program: Memo<Focused>,
    settled: Signal<Focused>,
    hidden: Memo<bool>,
    covered: Memo<bool>,
    placed: Memo<bool>,
) -> Memo<lineup::Lineup> {
    let place = computed(move || lineup::Place::from(store.focus()));
    computed(move || {
        // Parental prompts and settings open over the guide. Reading `covered`
        // asks the parental check again when they close.
        covered.get();
        let at = |focused: Focused| focused.map(|(_, _, row, channel, p)| (row, channel, p));
        let focused = at(program.get());
        let hooks = store.hooks();
        if hidden.get()
            || focused.is_none()
            || (!placed.get() && focused != at(settled.get()))
            || (hooks.guide_order_open)()
            || (hooks.inline_order_open)()
        {
            return lineup::Lineup::default();
        }
        (hooks.guide_data)();
        (hooks.guide_pages)();
        (hooks.data_version)();
        let game = store.facts().game_guide.is_some();
        lineup::read(
            &(hooks.list_view)(),
            place.get(),
            store.visible_rows(),
            |channel| (hooks.parental_allows)(channel),
            |channel, program| !game || (hooks.game_guide_includes)(channel, program),
            |name| (hooks.channel_label)(name),
        )
    })
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    pub(super) store: GuideStore,
    pub(super) program: Memo<Focused>,
    pub(super) settled: Signal<Focused>,
    pub(super) hidden: Memo<bool>,
    pub(super) covered: Memo<bool>,
    pub(super) keys_shown: Memo<bool>,
    pub(super) accent_light: Memo<u32>,
    pub(super) ruler_date_color: Memo<u32>,
    pub(super) ruler: RulerBinding,
    pub(super) program_target: Stored<(Option<ProgramTarget>, u32)>,
    lineup: Memo<lineup::Lineup>,
}

impl Model {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn mount(
        store: GuideStore,
        program: Memo<Focused>,
        settled: Signal<Focused>,
        hidden: Memo<bool>,
        covered: Memo<bool>,
        keys_shown: Memo<bool>,
        accent_light: Memo<u32>,
        ruler_date_color: Memo<u32>,
        ruler: RulerBinding,
    ) -> Self {
        Self {
            store,
            program,
            settled,
            hidden,
            covered,
            keys_shown,
            accent_light,
            ruler_date_color,
            ruler,
            program_target: stored((None, 0)),
            lineup: lineup_of(
                store,
                program,
                settled,
                hidden,
                covered,
                computed(move || keys_shown.get() && ruler.lineup_wanted()),
            ),
        }
    }

    /// Offers a renderer for the lineup. Before this, and whenever `wanted`
    /// or the renderer goes, the native rows show.
    pub(crate) fn host_lineup(
        self,
        render: Prop<Option<Renderer<pilot::GuideSurface>>>,
        wanted: Memo<bool>,
    ) {
        self.ruler
            .lineup_host
            .set(Some(LineupHost { render, wanted }));
    }

    /// Hands the grid the slot, if the shell offered a renderer.
    pub(super) fn place_lineup(self, lease: Memo<Option<pilot::GuideSurface>>) {
        let slot = self
            .ruler
            .lineup_host
            .get_untracked()
            .map(|host| LineupSlot {
                shown: computed(move || {
                    self.keys_shown.get()
                        && self.ruler.lineup_wanted()
                        && lease.get().is_some()
                        && self
                            .lineup
                            .with(|lineup| lineup.rows.iter().any(|row| row.focused))
                }),
                lease,
                host,
            });
        self.ruler.lineup_slot.with(|current| *current = slot);
    }

    pub(crate) fn visible(self) -> bool {
        let visible = !self.hidden.get();
        if !visible {
            self.program_target.with(|state| {
                if state.0.is_some() {
                    state.0 = None;
                    state.1 = state.1.wrapping_add(1);
                }
            });
        }
        visible
    }

    pub(crate) fn apply(self, action: Action) {
        if !self.visible() || self.covered.get_untracked() {
            return;
        }
        match action {
            Action::OpenProgramMenu(target) => {
                let hooks = self.store.hooks();
                if !(hooks.inline_order_open)()
                    && ProgramTarget::of(self.program.get_untracked(), &*(hooks.catalog)())
                        == Some(target)
                {
                    (hooks.forgo_preview)();
                    (hooks.open_menu)();
                }
            }
            Action::ToNow => {
                if !(self.store.hooks().guide_order_open)() && self.ruler.away.get_untracked() {
                    self.ruler.trigger_to_now();
                }
            }
            Action::RemoveMissingFavorites => {
                let hooks = self.store.hooks();
                if !(hooks.guide_order_open)()
                    && self.store.list_len() == 0
                    && self.store.facts().game_guide.is_none()
                    && (hooks.missing_favorites_empty)()
                {
                    (hooks.missing_favorites_confirm_removal)();
                }
            }
            Action::OpenEmptyGroupSettings => {
                let hooks = self.store.hooks();
                if !(hooks.guide_order_open)()
                    && self.store.list_len() == 0
                    && self.store.facts().game_guide.is_none()
                    && (hooks.empty_group_settings_available)()
                    && !(hooks.missing_favorites_empty)()
                {
                    (hooks.open_empty_group_settings)();
                }
            }
        }
    }
}
