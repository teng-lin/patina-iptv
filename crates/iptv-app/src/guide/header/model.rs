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
use crate::stores::guide::{GuideCommand, GuideStore};

mod lineup;
pub(crate) mod pilot;
mod row_keys;
mod wheel;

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
    /// A row of a full-screen layout.
    Watch(ProgramTarget),
    /// The focused programme while its row is withheld: native playback asks
    /// for the PIN or says why it is blocked.
    WatchFocused(ProgramTarget),
    RowMenu(ProgramTarget),
    OpenPlayer,
    OpenGroups,
    OpenList(usize),
    Timeline(bool),
    AddPlaylist,
    OpenRail,
    CloseColumns,
    Rows(isize),
    Minutes(i32),
}

/// What the shell offers for drawing the lineup in place of the native rows.
/// Handed in, so that the guide does not name the shell.
#[derive(Clone, Copy)]
struct LineupHost {
    render: Prop<Option<Renderer<pilot::GuideSurface>>>,
    wanted: Memo<bool>,
    /// The same renderer draws the whole browsing screen.
    full: Memo<bool>,
    /// A page over the guide reads its rows. The native grid stays as it is.
    rows: Memo<bool>,
    /// The height the system's bar takes over the guide.
    top: Memo<f32>,
}

/// The lineup over the native grid. The grid stays mounted under it, so its
/// keys, scrolling and timeline go on, and it shows whenever `shown` is false.
#[derive(Clone, Copy)]
pub(crate) struct LineupSlot {
    /// The renderer is there and asked for, keys drive the app, and the rows
    /// include the focused one. Without that row the viewer has no focus to
    /// see (a locked channel, reordering, an empty list).
    pub(crate) shown: Memo<bool>,
    /// The renderer takes the whole screen, whatever the input is. The native
    /// header and grid stay mounted, unseen and inert.
    pub(crate) full: Memo<bool>,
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
    pub(crate) independent_order: Option<Memo<bool>>,
    lineup_host: Signal<Option<LineupHost>>,
    lineup_slot: Stored<Option<LineupSlot>>,
}

impl RulerBinding {
    pub(crate) fn new() -> Self {
        Self {
            band_base: signal(None),
            away: signal(false),
            to_now: stored(None),
            independent_order: None,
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

    fn full_wanted(self) -> bool {
        self.lineup_host
            .get()
            .is_some_and(|host| host.full.get() && host.render.get().is_some())
    }

    fn rows_wanted(self) -> bool {
        self.lineup_host
            .get()
            .is_some_and(|host| host.rows.get() && host.render.get().is_some())
    }

    fn top(self) -> f32 {
        self.lineup_host.get().map_or(0.0, |host| host.top.get())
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

/// Whether TV Guide shows, and not a design's Home or a game's guide.
fn on_timeline(store: GuideStore) -> bool {
    use crate::stores::guide::Shelf;
    let facts = store.facts();
    facts.game_guide.is_none()
        && (facts.shelf == Some(Shelf::Timeline) || (facts.shelf.is_none() && facts.timeline_page))
}

/// The rows around the cursor, read once per place rather than per frame.
/// Blank while keys repeat, like the description, unless they stand in for
/// the native rows: then they follow each key as those do.
#[allow(clippy::too_many_arguments)]
fn lineup_of(
    store: GuideStore,
    program: Memo<Focused>,
    settled: Signal<Focused>,
    hidden: Memo<bool>,
    covered: Memo<bool>,
    placed: Memo<bool>,
    full: Memo<bool>,
    window: Signal<Option<usize>>,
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
            || (!placed.get() && !full.get() && focused != at(settled.get()))
            || (!full.get() && ((hooks.guide_order_open)() || (hooks.inline_order_open)()))
        {
            return lineup::Lineup::default();
        }
        let generation = (hooks.guide_data)();
        let access = full.get().then(|| (hooks.row_access)()).flatten();
        (hooks.guide_pages)();
        (hooks.data_version)();
        let game = store.facts().game_guide.is_some();
        let view = (hooks.list_view)();
        let read = |extent| {
            lineup::read(
                &view,
                place.get(),
                extent,
                |channel| (hooks.parental_allows)(channel),
                |channel, program| !game || (hooks.game_guide_includes)(channel, program),
                |name| (hooks.channel_label)(name),
            )
        };
        // A page that scrolls its own rows needs only the nearest around the focus.
        let window = window.get().filter(|_| full.get() && on_timeline(store));
        let mut page = read(if !full.get() {
            lineup::Extent::Beside(store.visible_rows())
        } else if window.is_some() {
            lineup::Extent::Page(lineup::PAGE)
        } else {
            lineup::Extent::Page(lineup::page_rows(
                crate::wiring::navigation::guide_fills()
                    .then(|| crate::kit::viewport::size().height.0),
            ))
        });
        if let Some(first) = window {
            page.extend(read(lineup::Extent::Window {
                first,
                rows: lineup::WINDOW,
            }));
        }
        page.generation = generation;
        page.access = access;
        page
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
    row_keys: Option<Stored<row_keys::RowKeys>>,
    lineup: Memo<lineup::Lineup>,
    /// The first row a page that scrolls by itself looks at. It only reads: the
    /// focus, playback and every permission stay as they are.
    window: Signal<Option<usize>>,
    full: Memo<bool>,
    /// `full`, or a page over the guide that acts on the same rows.
    listed: Memo<bool>,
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
        // Only the inline editor needs to expose the stock grid and its grips.
        let full = computed(move || {
            let hooks = store.hooks();
            ruler.full_wanted()
                && (ruler.independent_order.is_some_and(|own| own.get())
                    || (!(hooks.guide_order_open)() && !(hooks.inline_order_open)()))
        });
        let listed = computed(move || {
            let hooks = store.hooks();
            full.get()
                || (ruler.rows_wanted()
                    && !(hooks.guide_order_open)()
                    && !(hooks.inline_order_open)())
        });
        let window = signal(None);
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
            row_keys: None,
            lineup: lineup_of(
                store,
                program,
                settled,
                hidden,
                covered,
                computed(move || keys_shown.get() && ruler.lineup_wanted()),
                listed,
                window,
            ),
            window,
            full,
            listed,
        }
    }

    /// Reads the rows from `first`, for a page scrolled there.
    pub(crate) fn show_rows(self, first: usize) {
        if self.window.get_untracked() != Some(first) {
            self.window.set(Some(first));
        }
    }

    pub(crate) fn for_lease(mut self) -> Self {
        self.row_keys = Some(stored(row_keys::RowKeys::default()));
        self
    }

    /// Offers a renderer for the lineup. Before this, and whenever `wanted`
    /// or the renderer goes, the native rows show. `full` asks for the whole
    /// screen instead and goes the same way.
    pub(crate) fn host_lineup(
        self,
        render: Prop<Option<Renderer<pilot::GuideSurface>>>,
        wanted: Memo<bool>,
        full: Memo<bool>,
        rows: Memo<bool>,
        top: Memo<f32>,
    ) {
        self.ruler.lineup_host.set(Some(LineupHost {
            render,
            wanted,
            full,
            rows,
            top,
        }));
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
                        && !self.full.get()
                        && self.ruler.lineup_wanted()
                        && lease.get().is_some()
                        && self
                            .lineup
                            .with(|lineup| lineup.rows.iter().any(|row| row.focused))
                }),
                full: computed(move || self.full.get() && lease.get().is_some()),
                lease,
                host,
            });
        self.ruler.lineup_slot.with(|current| *current = slot);
    }

    pub(crate) fn visible(self) -> bool {
        let visible = !self.hidden.get();
        if !visible {
            if let Some(keys) = self.row_keys {
                keys.with(row_keys::RowKeys::retire);
            }
            self.program_target.with(|state| {
                if state.0.is_some() {
                    state.0 = None;
                    state.1 = state.1.wrapping_add(1);
                }
            });
        }
        visible
    }

    /// Focuses the row that `target` was drawn for, if it is still offered
    /// there now. The parental answer is asked for again, not remembered.
    fn focus_row(self, target: &ProgramTarget) -> bool {
        let hooks = self.store.hooks();
        if crate::IOS {
            (hooks.settle_list)();
        }
        if crate::guide::grid::closed_columns(self.store) {
            return false;
        }
        let ChannelTarget::Key(key) = &target.channel else {
            return false;
        };
        let offered = self
            .lineup
            .with_untracked(|lineup| lineup.targets.iter().flatten().any(|t| t == target));
        let view = (hooks.list_view)();
        let Some(row) = view.find_channel(key) else {
            return false;
        };
        let Some(channel) = view.channel(row) else {
            return false;
        };
        if !offered || !view.catalog().channel_usable(channel) || !(hooks.parental_allows)(channel)
        {
            return false;
        }
        // A row can have an earlier limit than the focused one, which would
        // move the cursor onto another programme.
        let mut focus = self.store.focus_untracked();
        let minute = focus.cursor;
        focus.tap(row, minute, &view);
        let program = focus.program(&view);
        if (unix_of(&view, program.start), unix_of(&view, program.end))
            != (target.start, target.end)
        {
            return false;
        }
        (hooks.forgo_preview)();
        self.store.command(GuideCommand::Tap { row, minute, view });
        true
    }

    pub(crate) fn apply(self, action: Action) {
        if !self.visible() || self.covered.get_untracked() {
            return;
        }
        match action {
            Action::OpenProgramMenu(target) => {
                let hooks = self.store.hooks();
                let focused = self.program.get_untracked();
                if !(hooks.inline_order_open)()
                    && (!self.listed.get_untracked()
                        || focused.is_some_and(|(_, _, _, ch, _)| (hooks.parental_allows)(ch)))
                    && ProgramTarget::of(focused, &*(hooks.catalog)()) == Some(target)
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
            action => {
                if self.listed.get_untracked() {
                    self.apply_full(action);
                }
            }
        }
    }

    /// Moves the focus to look around, which never tunes, as scrolling the
    /// native grid never does. Autoplay stays off on the channel this lands
    /// on, also once a menu over the guide closes or its programme starts, and
    /// is back when the viewer moves to another. Both are written at once: the
    /// new focus alone would start a preview, and the hold alone would be
    /// dropped as not the focused channel's.
    fn look(self, to: GuideCommand) {
        let store = self.store;
        batch(|| {
            store.command(to);
            let view = (store.hooks().list_view)();
            store.command(GuideCommand::HoldAutoplay(
                view.channel_key(store.focus_untracked().channel),
            ));
        });
    }

    /// Actions only a full-screen layout is given. They do what the native
    /// controls it hides do.
    fn apply_full(self, action: Action) {
        let store = self.store;
        let hooks = store.hooks();
        match action {
            Action::Watch(target) => {
                if self.focus_row(&target) {
                    (hooks.watch_focused)();
                }
            }
            Action::RowMenu(target) => {
                // As a long press on the native cell: this also holds
                // autoplay, or closing the menu would tune the row.
                if self.focus_row(&target) {
                    (hooks.open_timeline_context)();
                }
            }
            Action::WatchFocused(target) => {
                if !crate::guide::grid::closed_columns(store)
                    && ProgramTarget::of(self.program.get_untracked(), &*(hooks.catalog)())
                        == Some(target)
                {
                    (hooks.watch_focused)();
                }
            }
            Action::OpenPlayer => {
                if (hooks.has_active_playback)() {
                    (hooks.enter_fullscreen)();
                    (hooks.show_playing_panel)();
                }
            }
            Action::OpenGroups => (hooks.open_groups)(),
            Action::AddPlaylist => {
                let facts = store.facts();
                if facts.shelf.is_some()
                    && facts.game_guide.is_none()
                    && let Some(add) = &hooks.add_playlist
                {
                    add();
                }
            }
            Action::Timeline(show) => {
                use crate::stores::guide::Shelf;
                if store.facts().game_guide.is_some() {
                    return;
                }
                if !show {
                    store.command(GuideCommand::CloseColumns { clear_hint: true });
                    store.command(GuideCommand::JumpToNow);
                }
                if store.facts().shelf.is_none() {
                    store.command(GuideCommand::TimelinePage(show));
                } else {
                    store.command(GuideCommand::Shelf(Some(if show {
                        Shelf::Timeline
                    } else {
                        Shelf::Home
                    })));
                }
            }
            Action::OpenList(entry) => {
                if store.facts().game_guide.is_none()
                    && (hooks.visible_entries)().position(entry).is_some()
                    && store.list_entry() != entry
                {
                    use crate::stores::guide::Shelf;
                    (hooks.activate_entry)(entry);
                    if let Some(page) = store.facts().shelf
                        && page != Shelf::Timeline
                    {
                        store.command(GuideCommand::Shelf(Some(Shelf::Home)));
                    }
                    // Direct shortcuts must leave the empty-list recovery controls reachable.
                    if store.facts().shelf.is_some() || crate::wiring::navigation::guide_backdrop()
                    {
                        store.command(GuideCommand::CloseColumns { clear_hint: true });
                    }
                }
            }
            Action::OpenRail => (hooks.open_rail)(),
            Action::CloseColumns => {
                store.command(GuideCommand::CloseColumns { clear_hint: true });
            }
            Action::Rows(delta) => self.look(GuideCommand::Page { delta }),
            Action::Minutes(minutes) => self.look(GuideCommand::StepTime {
                minutes,
                view: (hooks.list_view)(),
            }),
            Action::OpenProgramMenu(_)
            | Action::ToNow
            | Action::RemoveMissingFavorites
            | Action::OpenEmptyGroupSettings => {}
        }
    }
}
