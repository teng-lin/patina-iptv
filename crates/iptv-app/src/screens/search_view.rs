//! Pure view for the search screen: query field, recent searches, and
//! channel/program result tabs.
//!
//! Renders [`SearchStore`] state and dispatches typed [`SearchAction`]s; no
//! `Ui`, no `WindowSet`, and no direct runtime/settings access.

use iptv_core::{guide::Airing, sports::leagues::GameNoun};
use iptv_presentation::search::{Focus, Phase, ResultId, SearchAction, SportsWatch, Tab};
use iptv_search::ProgramHit;
use nsh_base::input;
use nsh_core::Checked;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{CAPTION, CONDENSED, LIST_ITEM, SANS, text_size_to_fit, text_width};
use crate::kit::i18n::{tr, trf};
use crate::kit::list_rows::{self, Mark, ROW, ROW_TWO};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::search::{LIMIT, ProgramSearch, SearchStore, VodSearchStatus, VodTitleHit};

#[cfg(feature = "mixed-screens")]
pub(crate) mod model;

/// The airing and replay marker of a program result.
fn badge(hit: &ProgramHit) -> String {
    let when = match hit.airing {
        Airing::Live => tr("On now"),
        Airing::Upcoming => tr("Later"),
        Airing::Ended => tr("Earlier"),
    };
    match (hit.airing, hit.catchup) {
        (_, true) => trf("{when} · ↺ replay", &[("when", when.into())]),
        (Airing::Ended, false) => trf("{when} · no replay", &[("when", when.into())]),
        _ => when.to_owned(),
    }
}

fn tab_label(tab: Tab, count: usize, programs: ProgramSearch) -> String {
    let count = if count >= LIMIT {
        format!("{LIMIT}+")
    } else {
        count.to_string()
    };
    match (tab, programs) {
        (Tab::Sports, _) => trf("Sports · {count}", &[("count", count.as_str().into())]),
        (Tab::Channels, _) => trf("Channels · {count}", &[("count", (&count).into())]),
        (Tab::Programs, ProgramSearch::Unavailable) => tr("Programs · no guide data").to_owned(),
        (Tab::Programs, ProgramSearch::Building) => tr("Programs · …").to_owned(),
        (Tab::Programs, ProgramSearch::Ready) => {
            trf("Programs · {count}", &[("count", (&count).into())])
        }
    }
}

fn vod_tab_label(count: usize, status: VodSearchStatus) -> String {
    if status == VodSearchStatus::Searching {
        return tr("Movies & Shows · …").to_owned();
    }
    let count = if count >= LIMIT {
        format!("{LIMIT}+")
    } else {
        count.to_string()
    };
    trf(
        "Movies & Shows · {count}",
        &[("count", count.as_str().into())],
    )
}

#[cfg(feature = "mixed-screens")]
fn vod_row_kind(hit: &VodTitleHit) -> &'static str {
    match hit.key.kind {
        iptv_core::vod::Kind::Series => "series",
        iptv_core::vod::Kind::Movie | iptv_core::vod::Kind::Episode => "movie",
    }
}

fn vod_detail_line(hit: &VodTitleHit, kind_label: &str) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(3);
    let kind_label = kind_label.trim();
    if !kind_label.is_empty() {
        parts.push(kind_label.to_owned());
    }
    if let Some(year) = hit.year.filter(|&y| y > 0) {
        parts.push(year.to_string());
    }
    let source = hit.source_name.trim();
    if !source.is_empty() {
        parts.push(source.to_owned());
    }
    parts.join(" · ")
}

fn vod_rating_badge(hit: &VodTitleHit) -> String {
    match hit.rating_x10.filter(|&rating| rating > 0) {
        Some(rating) => format!("★ {}.{}", rating / 10, rating % 10),
        None => String::new(),
    }
}

fn mark(kit: Kit, focused: bool) -> Mark {
    Mark::of(focused && kit.keys_shown(), false)
}

/// The color of a result's badge. A live program takes the window's accent
/// until the row has the focus pill, whose text must stay dark.
fn badge_color(mark: Mark, live: bool, accent: u32) -> Rgba {
    if live && mark != Mark::Focused {
        rgb(accent)
    } else {
        mark.secondary()
    }
}

/// The query takes its own row in a compact window (`crate::kit::layout`).
fn compact_header(size: Scale) -> bool {
    use crate::kit::layout::Class;
    Class::of(
        crate::kit::viewport::size().width.0,
        size.text_factor_unit(),
    ) == Class::Compact
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct SearchRenderers {
    pub(crate) input: Prop<Option<Renderer<model::SearchInputKey>>>,
    pub(crate) bind_input: fn(u32, model::InputModel) -> model::SearchInputKey,
    pub(crate) title: Prop<Option<Renderer<model::SearchHeaderFrame>>>,
    pub(crate) controls: Prop<Option<Renderer<model::SearchHeaderFrame>>>,
    pub(crate) hint: Prop<Option<Renderer<model::SearchHeaderFrame>>>,
    pub(crate) history: Prop<Option<Renderer<model::SearchHeaderFrame>>>,
    pub(crate) results: Prop<Option<Renderer<model::SearchHeaderFrame>>>,
    pub(crate) row: Prop<Option<Renderer<model::SearchRowFrame>>>,
}

#[derive(Clone, Copy, Default)]
struct Chrome {
    #[cfg(feature = "mixed-screens")]
    renderers: Option<SearchRenderers>,
    #[cfg(feature = "mixed-screens")]
    frame: Option<Memo<model::SearchHeaderFrame>>,
    #[cfg(feature = "mixed-screens")]
    covered: Option<Memo<bool>>,
}

#[derive(Clone, Copy)]
enum Part {
    Title,
    Controls,
    Hint,
    History,
    Results,
}

#[cfg(feature = "mixed-screens")]
#[derive(PartialEq)]
enum PartSlice {
    Title(u32, u32, u32, String, u32, Option<model::SearchChoice>),
    Hint(u32, u32, String, u32),
    History(u32, u32, String, u32),
    Controls(u32, u32, u32, u32, u32, Option<model::SearchChoice>),
    Results {
        surface: u32,
        mount: u32,
        revision: u32,
        status: String,
        accent: String,
        scale: u32,
        button_text_size: u32,
        caption_text_size: u32,
        compact: bool,
        tabs: Vec<model::SearchChoice>,
        filter: Option<model::SearchChoice>,
    },
}

#[cfg(feature = "mixed-screens")]
impl PartSlice {
    fn stamp(&self) -> (u32, u32) {
        match *self {
            Self::Title(s, m, ..)
            | Self::Hint(s, m, ..)
            | Self::History(s, m, ..)
            | Self::Controls(s, m, ..)
            | Self::Results {
                surface: s,
                mount: m,
                ..
            } => (s, m),
        }
    }
}

#[cfg(feature = "mixed-screens")]
impl Chrome {
    // Only a mounted cell projects data. Re-read Position inside the memo: list
    // recycling can change both its index and its contents without a remount.
    fn paint_row(
        self,
        at: Position,
        content: impl Fn() -> Option<model::SearchRowFrame> + Copy + 'static,
        custom: impl Fn(AnyElement) -> View + 'static,
        native: impl Fn() -> View + 'static,
    ) -> AnyElement {
        let (Some(renderers), Some(header), Some(covered)) =
            (self.renderers, self.frame, self.covered)
        else {
            return native().into_element();
        };
        let render = renderers.row;
        when(
            move || render.get().is_some(),
            move || {
                let cell = computed(move || {
                    let (surface, mount) = header.with(|f| (f.surface, f.mount));
                    if mount == 0 || covered.get() {
                        return None;
                    }
                    Some((surface, mount, at.index(), content()?))
                });
                custom(
                    view()
                        .w_full()
                        .min_w(px(0.0))
                        .accessibility_elements_hidden(true)
                        .child(dynamic(move || {
                            let render = render.get()?;
                            let (surface, mount, index, value) = cell.get()?;
                            let key =
                                format!("search-row:{surface}:{mount}:{}:{index}", value.kind);
                            Some(render.render(key, value))
                        }))
                        .into_element(),
                )
            },
        )
        .otherwise(native)
        .into_element()
    }
}

impl Chrome {
    fn place<E: IntoElement>(self, _part: Part, native: impl Fn() -> E + 'static) -> AnyElement {
        #[cfg(feature = "mixed-screens")]
        if let (Some(renderers), Some(frame)) = (self.renderers, self.frame) {
            let (render, tag) = match _part {
                Part::Title => (renderers.title, "title"),
                Part::Controls => (renderers.controls, "controls"),
                Part::Hint => (renderers.hint, "hint"),
                Part::History => (renderers.history, "history"),
                Part::Results => (renderers.results, "results"),
            };
            // Memoize per-part frame equality so typing a query does not re-render
            // unrelated chrome fragments (hint, history) in JS.
            let part_ready = computed(move || {
                frame.with(|f| {
                    if f.mount == 0 {
                        return None;
                    }
                    Some(match _part {
                        Part::Title => PartSlice::Title(
                            f.surface,
                            f.mount,
                            // The arrow beside the title sends a stamped command.
                            f.revision,
                            f.title.clone(),
                            f.title_text_size.to_bits(),
                            f.close.clone(),
                        ),
                        Part::Hint => PartSlice::Hint(
                            f.surface,
                            f.mount,
                            f.hint.clone(),
                            f.caption_text_size.to_bits(),
                        ),
                        Part::History => PartSlice::History(
                            f.surface,
                            f.mount,
                            f.history.clone(),
                            f.section_text_size.to_bits(),
                        ),
                        Part::Controls => PartSlice::Controls(
                            f.surface,
                            f.mount,
                            f.revision,
                            f.scale.to_bits(),
                            f.button_text_size.to_bits(),
                            f.clear.clone(),
                        ),
                        Part::Results => PartSlice::Results {
                            surface: f.surface,
                            mount: f.mount,
                            revision: f.revision,
                            status: f.status.clone(),
                            accent: f.accent.clone(),
                            scale: f.scale.to_bits(),
                            button_text_size: f.button_text_size.to_bits(),
                            caption_text_size: f.caption_text_size.to_bits(),
                            compact: f.compact,
                            tabs: f.tabs.clone(),
                            filter: f.filter.clone(),
                        },
                    })
                })
            });
            return when(
                move || render.get().is_some(),
                move || {
                    view().min_w(px(0.0)).child(dynamic(move || {
                        let render = render.get()?;
                        let (surface, mount) =
                            part_ready.with(|s| s.as_ref().map(PartSlice::stamp))?;
                        let f = frame.get_untracked();
                        let key = format!("search-{tag}:{surface}:{mount}");
                        Some(render.render(key, f))
                    }))
                },
            )
            .otherwise(native)
            .into_element();
        }
        native().into_element()
    }
}

pub(crate) fn layer(
    store: SearchStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    when(
        move || store.is_open(),
        move || screen(store, kit, touch, covered, Scale::new(), Chrome::default()),
    )
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_layer(
    renderers: Option<SearchRenderers>,
    bind: impl Fn(model::HeaderModel) -> Memo<model::SearchHeaderFrame> + Copy + 'static,
    store: SearchStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let Some(renderers) = renderers else {
        return layer(store, kit, touch, covered).into_element();
    };
    when(
        move || store.is_open(),
        move || {
            let size = Scale::new();
            let row_cover = computed(covered);
            let frame = bind(model::HeaderModel::new(
                store,
                touch,
                row_cover,
                model::Affordances {
                    controls: computed(move || renderers.controls.get().is_some()),
                    results: computed(move || renderers.results.get().is_some()),
                    back: computed(move || kit.back_controls()),
                },
                computed(move || model::HeaderLayout {
                    scale: size.get(),
                    button_text_size: size.text_px(ui_kit::BUTTON).0,
                    caption_text_size: size.text_px(CAPTION).0,
                    title_text_size: size.text_px(crate::kit::fonts::TITLE).0,
                    section_text_size: size.text_px(crate::kit::fonts::SECTION).0,
                    compact: compact_header(size),
                    keys_shown: kit.keys_shown(),
                    accent: kit.with_theme(|t| t.accent.light),
                }),
            ));
            screen(
                store,
                kit,
                touch,
                covered,
                size,
                Chrome {
                    renderers: Some(renderers),
                    frame: Some(frame),
                    covered: Some(row_cover),
                },
            )
        },
    )
    .into_element()
}

fn screen(
    store: SearchStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
    size: Scale,
    chrome: Chrome,
) -> impl IntoElement {
    let idle = computed(move || {
        store
            .read_screen(|s| s.state.phase() == Phase::Idle)
            .unwrap_or(true)
    });
    ui_kit::screen_kit(kit, size)
        .bottom(move || {
            let sports = store.read_screen(|s| s.state.tab() == Tab::Sports) == Some(true);
            px(sports_keyboard_inset(sports, keyboard_height().0))
        })
        .style_when(move || compact_header(size), move |s| s.px(size.px(16.0)))
        .test_id("search-screen")
        .accessibility_elements_hidden(covered)
        .child(header(store, kit, touch, size, chrome))
        .child(chrome.place(Part::Hint, move || {
            ui_kit::caption(size, move || hint(store, kit.keys_shown()))
        }))
        .child(
            view().flex_1().min_h(px(0.0)).child(
                when(
                    move || idle.get(),
                    move || history(store, kit, touch, size, chrome),
                )
                .otherwise(move || results(store, kit, touch, size, chrome, covered)),
            ),
        )
}

fn hint(store: SearchStore, keys_shown: bool) -> &'static str {
    let Some((phase, editing, tab, vod_active, has_vod, vod_searching)) = store.read_screen(|s| {
        let input_focused =
            *s.state.focus() == Focus::Input && !s.vod.tabs_focused && s.vod.focused.is_none();
        (
            s.state.phase(),
            s.state.keyboard_visible() && input_focused,
            s.state.tab(),
            s.vod.active,
            !s.vod.hits.is_empty(),
            s.vod.status == VodSearchStatus::Searching,
        )
    }) else {
        return "";
    };
    if (phase == Phase::NoResults && !has_vod && !vod_searching)
        || (phase == Phase::Typing && !has_vod)
    {
        return match (editing, keys_shown) {
            (true, _) => tr("Edit the query or choose Clear"),
            (false, true) if store.is_desktop() => tr("Enter edit query   Esc close"),
            (false, true) => tr("OK edit query   Back close"),
            (false, false) => tr("Tap the search field to edit, or choose Clear"),
        };
    }
    if vod_active {
        return if keys_shown {
            tr("▲▼ move   ◀▶ switch tab   OK details   Back keyboard, then close")
        } else {
            tr("Open a title for details and watch options")
        };
    }
    if store.sports_only() || tab == Tab::Sports {
        let matches_only = store.read_screen(|screen| {
            let results = screen.state.sports();
            !results.is_empty()
                && results
                    .iter()
                    .all(|hit| GameNoun::for_league(&hit.event.league.0) == GameNoun::Match)
        }) == Some(true);
        return if matches_only {
            tr("Open a fixture for match details and local watch options")
        } else {
            tr("Open a fixture for game details and local watch options")
        };
    }
    let idle = phase == Phase::Idle;
    let add = store.picking();
    match (keys_shown, idle) {
        (true, true) => tr("OK type   ▼ recent searches   Back close"),
        (true, false) if add => {
            tr("▲▼ move   ◀▶ channels / programs   OK add   Back keyboard, then close")
        }
        (true, false) => {
            tr("▲▼ move   ◀▶ channels / programs   OK watch   Back keyboard, then close")
        }
        (false, true) if store.vod_view().offered => {
            tr("Type a channel, program, movie or show, or tap a recent search")
        }
        (false, true) => tr("Type a channel or program, or tap a recent search"),
        (false, false) if add => tr("Tap a result to add its channel to multiview"),
        (false, false) => tr("Tap a result to watch it"),
    }
}

fn native_controls(
    store: SearchStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    view()
        .flex_row()
        .gap(move || size.px(8.0))
        .child(ui_kit::button_kit(
            kit,
            touch,
            size,
            move || tr("Clear"),
            || false,
            move || store.apply(SearchAction::Clear),
        ))
}

fn query_label(store: SearchStore) -> &'static str {
    if store.sports_only() {
        tr("Team or league")
    } else if store.vod_view().offered {
        tr("Channel, program, movie or show")
    } else {
        tr("Channel, number or program")
    }
}

fn header(
    store: SearchStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    chrome: Chrome,
) -> impl IntoElement {
    let want_keyboard = computed(move || {
        store
            .read_screen(|s| {
                s.state.keyboard_visible()
                    && *s.state.focus() == Focus::Input
                    && !s.vod.tabs_focused
                    && s.vod.focused.is_none()
            })
            .unwrap_or(false)
    });
    crate::kit::keyboard::on_dismissed(
        move || want_keyboard.get(),
        move || store.apply(SearchAction::KeyboardHidden),
    );
    let field_focused = move || {
        store
            .read_screen(|s| {
                *s.state.focus() == Focus::Input && !s.vod.tabs_focused && s.vod.focused.is_none()
            })
            .unwrap_or(false)
    };
    let compact = move || compact_header(size);
    let query_label = move || query_label(store);
    let native = move || {
        let field = element_ref();
        crate::kit::input::bind_field_focus(field, move || want_keyboard.get());
        ui_kit::field(size, input())
            .element_ref(&field)
            .label(query_label)
            .value(move || {
                store
                    .read_screen(|s| s.state.query().to_owned())
                    .unwrap_or_default()
            })
            .placeholder(query_label)
            .auto_focus(want_keyboard.get_untracked())
            .auto_capitalize(AutoCapitalize::None)
            .auto_correct(false)
            .return_key_type(ReturnKeyType::Search)
            .submit_behavior(SubmitBehavior::Submit)
            .test_id("search-field")
            .bg(move || ui_kit::field_fill_on(kit, field_focused()))
            .border(move || size.px(2.0))
            .px(move || size.px(12.0))
            .py(move || size.px(ui_kit::FIELD_PAD_Y - 2.0))
            .border_color(move || ui_kit::field_border_on(kit, field_focused()))
            .on_change(move |text: &str| {
                let same = store
                    .read_screen(|s| s.state.query() == text)
                    .unwrap_or(true);
                if !same {
                    store.apply(SearchAction::Type(text.to_owned()));
                }
            })
            .on_submit(move |_: &str| store.apply(SearchAction::Ok))
            .on_focus(move || {
                if !store
                    .read_screen(|s| s.state.keyboard_visible())
                    .unwrap_or(true)
                {
                    store.apply(SearchAction::ShowKeyboard);
                }
            })
            .on_blur(move || {
                if store
                    .read_screen(|s| s.state.keyboard_visible())
                    .unwrap_or(false)
                {
                    store.apply(SearchAction::KeyboardHidden);
                }
            })
    };
    #[cfg(feature = "mixed-screens")]
    let query = if let (Some(renderers), Some(frame), Some(covered)) =
        (chrome.renderers, chrome.frame, chrome.covered)
    {
        when(
            move || renderers.input.get().is_some(),
            move || {
                let surface = frame.with_untracked(|f| f.surface);
                let key = (renderers.bind_input)(
                    surface,
                    model::InputModel {
                        search: store,
                        kit,
                        size,
                        covered,
                    },
                );
                let editing = std::cell::Cell::new(false);
                effect(move || {
                    let active = want_keyboard.get();
                    if editing.replace(active) && !active && !covered.get() {
                        crate::kit::input::focus_remote_root();
                    }
                });
                dynamic(move || {
                    let render = renderers.input.get()?;
                    Some(
                        render.render(format!("search-input:{surface}:{}", key.mount), key.clone()),
                    )
                })
            },
        )
        .otherwise(native)
        .into_element()
    } else {
        native().into_element()
    };
    #[cfg(not(feature = "mixed-screens"))]
    let query = native();
    view()
        .grid()
        .grid_template_columns(move || {
            if compact() {
                "minmax(0, 1fr) auto"
            } else {
                "auto minmax(0, 1fr) auto"
            }
        })
        .items_center()
        .gap(move || size.px(12.0))
        .mt(move || ui_kit::corner_offset(kit, size, 16.0 - ui_kit::MARGIN_Y))
        .child(
            view()
                .row_start(1)
                .col_start(1)
                .min_w(px(0.0))
                // Only the arrow moves into the page's side padding, not the field.
                .ml(move || {
                    let side = if compact() { 16.0 } else { ui_kit::MARGIN_X };
                    ui_kit::corner_offset(kit, size, 20.0 - side)
                })
                .child(chrome.place(Part::Title, move || {
                    view()
                        .flex_row()
                        .items_center()
                        .gap(move || size.px(12.0))
                        .child(when(
                            move || kit.back_controls(),
                            move || {
                                ui_kit::corner_page_back(size, move || {
                                    touch.notify();
                                    store.close();
                                })
                            },
                        ))
                        .child(ui_kit::title(size, move || title(store)))
                })),
        )
        .child(
            view()
                .row_start(move || if compact() { 2_i16 } else { 1 })
                .col_start(move || if compact() { 1_i16 } else { 2 })
                .col_end(move || if compact() { -1_i16 } else { 3 })
                .min_w(px(0.0))
                .child(query),
        )
        .child(
            view()
                .row_start(1)
                .col_start(move || if compact() { 2_i16 } else { 3 })
                .child(chrome.place(Part::Controls, move || {
                    native_controls(store, kit, touch, size)
                })),
        )
}

fn title(store: SearchStore) -> &'static str {
    if store.picking() {
        tr("Search and add")
    } else {
        tr("Search")
    }
}

fn history_heading(store: SearchStore) -> &'static str {
    if !store.show_history() {
        ""
    } else if store
        .read_screen(|s| s.state.history().is_empty())
        .unwrap_or(true)
    {
        tr("No recent searches yet")
    } else {
        tr("Recent searches")
    }
}

fn history(
    store: SearchStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    chrome: Chrome,
) -> impl IntoElement {
    let count = move || store.read_screen(|s| s.state.history().len()).unwrap_or(0);
    let entry = move |i: usize| {
        store
            .read_screen(|s| s.state.history().entries().get(i).cloned())
            .flatten()
    };
    let row = move |at: Position| {
        let focused = move || {
            store
                .read_screen(|s| {
                    let e = s.state.history().entries().get(at.index())?;
                    Some(*s.state.focus() == Focus::History(e.clone()))
                })
                .flatten()
                .unwrap_or(false)
        };
        let mark = move || mark(kit, focused());
        let press = move || {
            touch.notify();
            if let Some(e) = entry(at.index()) {
                store.apply(SearchAction::Pick(Focus::History(e)));
            }
        };
        let native = move || {
            list_rows::row(size, ROW, mark).on_press(press).child(
                list_rows::name(size, move || entry(at.index()).unwrap_or_default())
                    .text_color(move || mark().text()),
            )
        };
        #[cfg(feature = "mixed-screens")]
        {
            let surface = crate::kit::presentation::finish();
            chrome.paint_row(
                at,
                move || {
                    Some(model::SearchRowFrame::new(
                        size,
                        surface,
                        "history",
                        entry(at.index())?,
                        mark(),
                    ))
                },
                move |body| {
                    view()
                        .role(AccessibilityRole::Row)
                        .accessible(true)
                        .label(move || entry(at.index()).unwrap_or_default())
                        .accessibility_state(move || AccessibilityState {
                            selected: focused(),
                            ..Default::default()
                        })
                        .my(move || px(size.whole(list_rows::GAP)))
                        .h(move || px(model::row_height(size, ROW)))
                        .on_press(press)
                        .child(body)
                },
                native,
            )
        }
        #[cfg(not(feature = "mixed-screens"))]
        native()
    };
    view()
        .flex_1()
        .gap(move || size.px(8.0))
        .child(chrome.place(Part::History, move || {
            ui_kit::heading(size, move || history_heading(store))
        }))
        .child(
            nsh_core::element::list(count, row)
                .estimated_item_size(list_rows::pitch(size, ROW))
                .flex_1(),
        )
}

fn tab_shown(store: SearchStore, tab: Tab) -> bool {
    match tab {
        Tab::Channels | Tab::Programs => !store.sports_only(),
        Tab::Sports => store.sports_offered(),
    }
}

fn vod_tab_shown(store: SearchStore) -> bool {
    store.vod_view().offered
}

fn filter_shown(store: SearchStore) -> bool {
    !store.vod_view().active
        && store
            .read_screen(|s| s.state.filter_shown())
            .unwrap_or(false)
}

fn filter_label() -> &'static str {
    tr("Finished programs without replay")
}

#[derive(Default, PartialEq)]
struct ChoiceState {
    label: String,
    selected: bool,
    focused: bool,
}

fn tab_state(store: SearchStore, tab: Tab) -> ChoiceState {
    store
        .read_screen(|s| {
            let selected = !s.vod.active && s.state.tab() == tab;
            ChoiceState {
                label: tab_label(tab, s.state.count(tab), s.programs),
                selected,
                focused: selected && *s.state.focus() == Focus::Tabs && !s.vod.tabs_focused,
            }
        })
        .unwrap_or_default()
}

fn vod_tab_state(store: SearchStore) -> ChoiceState {
    store
        .read_screen(|s| ChoiceState {
            label: vod_tab_label(s.vod.hits.len(), s.vod.status),
            selected: s.vod.active,
            focused: s.vod.active
                && s.vod.focused.is_none()
                && (*s.state.focus() == Focus::Tabs || s.vod.tabs_focused),
        })
        .unwrap_or_default()
}

fn filter_state(store: SearchStore) -> ChoiceState {
    store
        .read_screen(|s| ChoiceState {
            label: filter_label().to_owned(),
            selected: s.state.past_without_replay(),
            focused: *s.state.focus() == Focus::Filter,
        })
        .unwrap_or_default()
}

fn tab_button(
    store: SearchStore,
    kit: Kit,
    touch: TouchHook,
    tab: Tab,
    size: Scale,
) -> impl IntoElement {
    let state = computed(move || tab_state(store, tab));
    ui_kit::tab_kit(
        kit,
        touch,
        size,
        move || state.with(|s| s.label.clone()),
        move || state.with(|s| s.selected),
        move || state.with(|s| s.focused),
        move || store.apply(SearchAction::ShowTab(tab)),
    )
}

fn vod_tab_button(store: SearchStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    let state = computed(move || vod_tab_state(store));
    ui_kit::tab_kit(
        kit,
        touch,
        size,
        move || state.with(|s| s.label.clone()),
        move || state.with(|s| s.selected),
        move || state.with(|s| s.focused),
        move || store.show_vod_tab(),
    )
    .test_id("search-tab-vod")
}

fn filter_button(store: SearchStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    let state = computed(move || filter_state(store));
    ui_kit::tab_kit(
        kit,
        touch,
        size,
        move || state.with(|s| s.label.clone()),
        move || state.with(|s| s.selected),
        move || state.with(|s| s.focused),
        move || store.apply(SearchAction::Pick(Focus::Filter)),
    )
    .role(AccessibilityRole::Switch)
    .accessibility_state(move || AccessibilityState {
        checked: Some(if state.with(|s| s.selected) {
            Checked::True
        } else {
            Checked::False
        }),
        ..Default::default()
    })
    .test_id("search-filter-past")
}

fn status(store: SearchStore) -> String {
    store
        .read_screen(|s| match s.state.phase() {
            Phase::Idle => String::new(),
            Phase::Typing => tr("Searching…").to_owned(),
            Phase::NoResults if s.vod.status == VodSearchStatus::Searching => {
                tr("Searching…").to_owned()
            }
            Phase::NoResults if !s.vod.hits.is_empty() => String::new(),
            Phase::NoResults => trf(
                "Nothing found for “{query}”",
                &[("query", s.state.query().trim().into())],
            ),
            Phase::Results => String::new(),
        })
        .unwrap_or_default()
}

fn native_results_chrome(
    store: SearchStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    view()
        .gap(move || size.px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .style_when(move || compact_header(size), |s| s.flex_col().items_start())
                .gap(move || size.px(8.0))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap(move || size.px(8.0))
                        .children([Tab::Channels, Tab::Programs].map(|tab| {
                            when(
                                move || tab_shown(store, tab),
                                move || tab_button(store, kit, touch, tab, size),
                            )
                        }))
                        .child(when(
                            move || vod_tab_shown(store),
                            move || vod_tab_button(store, kit, touch, size),
                        ))
                        .child(when(
                            move || tab_shown(store, Tab::Sports),
                            move || tab_button(store, kit, touch, Tab::Sports, size),
                        )),
                )
                .child(when(
                    move || !status(store).is_empty(),
                    move || {
                        ui_kit::caption(size, move || status(store))
                            .style_when(move || !compact_header(size), |s| s.flex_1())
                            .number_of_lines(move || if compact_header(size) { 2_u32 } else { 1 })
                    },
                )),
        )
        .child(when(
            move || filter_shown(store),
            move || {
                view()
                    .flex_row()
                    .flex_wrap()
                    .child(filter_button(store, kit, touch, size))
            },
        ))
}

#[derive(Clone, PartialEq)]
enum ResultTarget {
    Result(ResultId),
    Vod(iptv_core::vod::Key),
}

#[derive(Clone, PartialEq)]
struct ResultOffer {
    target: ResultTarget,
    stamp: Option<(u32, u32, u32)>,
}

// A mismatch observed before the next render also retires the old press.
fn validate_result(
    saved: &mut Option<ResultOffer>,
    current: Option<ResultOffer>,
) -> Option<ResultTarget> {
    if *saved != current {
        *saved = None;
        return None;
    }
    current.map(|offer| offer.target)
}

fn result_offer(store: SearchStore, _chrome: Chrome, index: usize) -> Option<ResultOffer> {
    if !store.is_open() {
        return None;
    }
    #[cfg(feature = "mixed-screens")]
    let stamp = _chrome
        .frame
        .map(|frame| frame.with(|f| (f.surface, f.mount, f.revision)));
    #[cfg(not(feature = "mixed-screens"))]
    let stamp = None;
    if matches!(stamp, Some((_, 0, _) | (_, _, 0))) {
        return None;
    }
    let target = if store.read_screen(|s| s.vod.active)? {
        if !store.vod_view().offered {
            return None;
        }
        ResultTarget::Vod(store.read_screen(|s| s.vod.hits.get(index).map(|h| h.key.clone()))??)
    } else {
        ResultTarget::Result(store.result_at(index)?.0)
    };
    Some(ResultOffer { target, stamp })
}

fn results(
    store: SearchStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    chrome: Chrome,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let list = element_ref();
    let list_height = signal(0.0_f32);
    let count = move || {
        let vod = store.vod_view();
        if vod.active {
            vod.count
        } else {
            store
                .read_screen(|s| s.state.count(s.state.tab()))
                .unwrap_or(0)
        }
    };
    let focused_index = computed(move || {
        let vod = store.vod_view();
        if vod.active {
            return vod.focused_index;
        }
        let focus = store.read_screen(|s| s.state.focus().clone())?;
        (0..count())
            .find(|&i| store.result_at(i).map(|r| Focus::Result(r.0)).as_ref() == Some(&focus))
    });
    effect(move || {
        let sports = store.read_screen(|s| s.state.tab() == Tab::Sports) == Some(true);
        if let Some(i) = focused_index.get()
            && (!sports || list_height.get() > 0.0)
            && kit.keys_shown()
        {
            list.scroll_to_index(i as u32, percentage(0.5), px(0.0), false);
        }
    });
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap(move || size.px(8.0))
        .child(chrome.place(Part::Results, move || {
            native_results_chrome(store, kit, touch, size)
        }))
        .child(
            nsh_core::element::list(count, move |at| {
                // Recycle the cell, but replace its press owner when its offer changes.
                let current = computed(move || {
                    if covered() {
                        None
                    } else {
                        result_offer(store, chrome, at.index())
                    }
                });
                dynamic(move || {
                    let saved = stored(current.get());
                    let press = move || {
                        let Some(target) = saved
                            .try_with(|old| validate_result(old, current.get_untracked()))
                            .flatten()
                        else {
                            return;
                        };
                        touch.notify();
                        match target {
                            ResultTarget::Vod(key) => store.pick_vod_result(key),
                            ResultTarget::Result(id) => {
                                store.apply(SearchAction::Pick(Focus::Result(id)))
                            }
                        }
                    };
                    result_row(store, kit, press, at, focused_index, size, chrome)
                })
            })
            .estimated_item_size(list_rows::pitch(size, ROW_TWO))
            .element_ref(&list)
            .on_layout(move |bounds: &Bounds<Points>| list_height.set(bounds.size.height.0))
            .min_h(px(0.0))
            .flex_1(),
        )
}

fn result_row(
    store: SearchStore,
    kit: Kit,
    press: impl Fn() + Copy + 'static,
    at: Position,
    focused_index: Memo<Option<usize>>,
    size: Scale,
    _chrome: Chrome,
) -> impl IntoElement {
    let vod = move || {
        store
            .read_screen(|s| {
                s.vod
                    .active
                    .then(|| s.vod.hits.get(at.index()).cloned())
                    .flatten()
            })
            .flatten()
    };
    let item = move || {
        if store.vod_view().active {
            None
        } else {
            store.result_at(at.index())
        }
    };
    let sports = move || {
        if store.vod_view().active {
            None
        } else {
            store.sports_result_at(at.index())
        }
    };
    let is_sports = move || matches!(item(), Some((ResultId::Sports(_), _)));
    let title_width = signal(0.0_f32);
    let family = move || match item() {
        Some((_, Some(_))) => CONDENSED,
        _ => SANS,
    };
    let focused = move || focused_index.get() == Some(at.index());
    let mark = move || mark(kit, focused());
    let line1 = move || {
        if let Some(hit) = vod() {
            return hit.name;
        }
        match item() {
            Some((ResultId::Sports(_), _)) => sports()
                .map(|hit| {
                    crate::kit::sports_fit::full_title(
                        &hit.event,
                        &hit.roles,
                        hit.event_label.as_deref(),
                    )
                })
                .unwrap_or_default(),
            Some((ResultId::Channel(id), _)) => store
                .channel_row_info(&id)
                .map(|(line, _, _)| line)
                .unwrap_or_default(),
            Some((_, Some(h))) => iptv_epg::fold_superscripts(&h.title).into_owned(),
            _ => String::new(),
        }
    };
    let visible_title = computed(move || {
        let width = title_width.get();
        if width > 0.0
            && let Some(hit) = sports()
            && hit.event.matchup(&hit.roles).display_pair().is_some()
        {
            let measure = text_width(size, LIST_ITEM, SANS, 400);
            return iptv_presentation::sports::fit_matchup(
                hit.event.matchup(&hit.roles),
                true,
                |text| text.lines().all(|line| measure(line) <= width),
            );
        }
        line1()
    });
    let line2 = move || {
        if let Some(hit) = vod() {
            let kind_label = match hit.key.kind {
                iptv_core::vod::Kind::Series => tr("Show"),
                iptv_core::vod::Kind::Movie | iptv_core::vod::Kind::Episode => tr("Movie"),
            };
            return vod_detail_line(&hit, kind_label);
        }
        match item() {
            Some((ResultId::Sports(_), _)) => sports()
                .map(|hit| {
                    let league = crate::kit::sports_words::league_name(&hit.event.league);
                    let time = crate::kit::sports_words::event_time_for_league(
                        &hit.event,
                        crate::kit::listing_labels::sports_scores_for(&hit.event.key),
                        crate::wiring::schedule_clock::now(),
                    );
                    match sports_watch_label(hit.watch) {
                        Some(watch)
                            if hit.event.status == iptv_core::sports::EventStatus::Final =>
                        {
                            format!("{league} · {time} · {watch}")
                        }
                        Some(watch) => format!("{watch} · {league} · {time}"),
                        None => format!("{league} · {time}"),
                    }
                })
                .unwrap_or_default(),
            Some((ResultId::Channel(id), _)) => {
                let detail = store.channel_row_detail(&id, tr("Playing"));
                if detail.trim().is_empty() {
                    tr("Channel").to_owned()
                } else {
                    detail
                }
            }
            Some((_, Some(h))) => store.program_row_line2(h.channel, h.start, h.end),
            _ => String::new(),
        }
    };
    let marker = move || {
        if let Some(hit) = vod() {
            return vod_rating_badge(&hit);
        }
        match item() {
            Some((_, Some(h))) => badge(&h),
            _ => String::new(),
        }
    };
    let title_size = move || {
        if sports().is_some_and(|hit| hit.event.participants.len() == 2) {
            visible_title
                .with(|text| text_size_to_fit(size, LIST_ITEM, SANS, 400, text, title_width.get()))
        } else {
            size.text_px(LIST_ITEM)
        }
    };
    // Keep activation and accessibility on the native virtual row even when
    // its visual children are rendered by the bundle.
    let interactive = move |row: View| {
        row.test_id("search-result")
            .role(AccessibilityRole::Button)
            .accessible(true)
            .label(line1)
            .hint(line2)
            .accessibility_state(move || AccessibilityState {
                selected: focused(),
                ..Default::default()
            })
            .on_press(press)
    };
    let native = move || {
        interactive(
            list_rows::row(size, ROW_TWO, mark).style_when(is_sports, move |style| {
                let pitch = list_rows::pitch(size, ROW_TWO);
                style
                    .h(nsh_core::geometry::auto())
                    .min_h(move || px(pitch().0 - 2.0 * size.whole(list_rows::GAP)))
            }),
        )
        .flex_row()
        .items_center()
        .justify_start()
        .gap(px(16.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .on_layout(move |bounds: &Bounds<Points>| title_width.set(bounds.size.width.0))
                .accessibility_elements_hidden(true)
                .child(
                    list_rows::name(size, move || visible_title.get())
                        .font_family(family)
                        .number_of_lines(move || if is_sports() { 2_u32 } else { 1 })
                        .text_size(title_size)
                        .text_color(move || mark().text()),
                )
                .child(
                    list_rows::second(size, line2, SANS)
                        .number_of_lines(move || if is_sports() { 2_u32 } else { 1 })
                        .text_color(move || mark().secondary()),
                ),
        )
        .child(when(
            move || !is_sports(),
            move || {
                list_rows::small(size, marker, CAPTION)
                    .accessibility_elements_hidden(true)
                    .text_color(move || {
                        let live = matches!(item(), Some((_, Some(h))) if h.airing == Airing::Live);
                        badge_color(mark(), live, kit.with_theme(|t| t.accent.light))
                    })
            },
        ))
    };
    #[cfg(feature = "mixed-screens")]
    {
        // The window's finish is fixed at mount. Its theme is read per frame.
        let surface = crate::kit::presentation::finish();
        _chrome.paint_row(
            at,
            move || {
                if let Some(hit) = vod() {
                    let mut frame = model::SearchRowFrame::new(
                        size,
                        surface,
                        vod_row_kind(&hit),
                        hit.name.clone(),
                        mark(),
                    );
                    frame.title_size = title_size().0;
                    frame.detail = line2();
                    frame.badge = vod_rating_badge(&hit);
                    return Some(frame);
                }
                let (id, hit) = item()?;
                let kind = match id {
                    ResultId::Sports(_) => "sports",
                    ResultId::Channel(_) => "channel",
                    ResultId::Program { .. } => "program",
                };
                let mut frame =
                    model::SearchRowFrame::new(size, surface, kind, visible_title.get(), mark());
                frame.title_size = title_size().0;
                frame.detail = line2();
                Some(match hit {
                    Some(hit) => frame.with_badge(
                        badge(&hit),
                        hit.airing == Airing::Live,
                        mark(),
                        kit.with_theme(|t| t.accent.light),
                    ),
                    None => frame,
                })
            },
            move |body| {
                interactive(
                    view()
                        .my(move || px(size.whole(list_rows::GAP)))
                        .min_h(move || px(model::row_height(size, ROW_TWO)))
                        .on_layout(move |bounds: &Bounds<Points>| {
                            title_width.set(
                                (bounds.size.width.0 - 2.0 * size.of(list_rows::INSET)).max(0.0),
                            );
                        }),
                )
                .child(body)
            },
            native,
        )
    }
    #[cfg(not(feature = "mixed-screens"))]
    native()
}

fn sports_watch_label(watch: SportsWatch) -> Option<&'static str> {
    Some(match watch {
        SportsWatch::Unlisted => tr("Not on your channels"),
        SportsWatch::Unverified(watch) => crate::kit::sports_words::watch_label(watch),
        SportsWatch::Live => tr("Watch live"),
        SportsWatch::Replay => tr("Replay available"),
        SportsWatch::Aired => tr("Previously aired"),
        SportsWatch::Upcoming => return None,
    })
}

fn sports_keyboard_inset(sports: bool, keyboard: f32) -> f32 {
    if sports { keyboard.max(0.0) } else { 0.0 }
}

#[cfg(test)]
mod result_tests {
    use super::*;

    #[test]
    fn saved_result_press_expires_on_replacement_cover_or_new_grant() {
        let channel = |incarnation| ResultOffer {
            target: ResultTarget::Result(ResultId::Channel(iptv_search::ChannelId::in_source(
                1,
                incarnation,
                "shared",
            ))),
            stamp: Some((0, 1, 1)),
        };
        let movie = |source| ResultOffer {
            target: ResultTarget::Vod(iptv_core::vod::Key {
                source,
                kind: iptv_core::vod::Kind::Movie,
                id: "shared".into(),
            }),
            stamp: Some((0, 1, 1)),
        };
        let original = channel("a");
        let renewed = ResultOffer {
            stamp: Some((0, 1, 2)),
            ..original.clone()
        };
        for (first, next) in [
            (original.clone(), Some(movie(1))),
            (movie(1), Some(original.clone())),
            (movie(1), Some(movie(2))),
            (original.clone(), Some(channel("b"))),
            (original.clone(), None),
            (original, Some(renewed)),
        ] {
            let mut saved = Some(first.clone());
            assert!(validate_result(&mut saved, next.clone()).is_none());
            assert!(validate_result(&mut saved, Some(first)).is_none());
            if let Some(fresh) = next {
                assert!(
                    validate_result(&mut Some(fresh.clone()), Some(fresh.clone()))
                        == Some(fresh.target)
                );
            }
        }
    }
}
