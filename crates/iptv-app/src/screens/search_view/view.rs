//! The search screen: the field, the recent searches and the results, in
//! the lists' look (`list_rows.rs`): channel names in Roboto and program
//! titles in Roboto Condensed at the guide's sizes, the focus its light
//! pill.

use crate::kit::i18n::tr;
use nsh_core::Checked;

use super::*;
use crate::kit::fonts::{CAPTION, CONDENSED, SANS};
use crate::kit::list_rows::{self, Mark, ROW, ROW_TWO};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;

fn state<R>(screens: crate::ScreensUi, f: impl FnOnce(&Screen) -> R) -> Option<R> {
    screens.search.with(|s| s.as_ref().map(f))
}

/// A row's mark: the focus while the keys are shown.
fn mark(chrome: crate::ChromeUi, focused: bool) -> Mark {
    Mark::of(focused && chrome.keys_shown(), false)
}

pub fn layer(ui: Ui) -> impl IntoElement {
    // Kept while the window lives, for the program index every window's
    // search shares. A player window closing with its search open lets go
    // of the index too; the main window goes with the app and its runtime.
    let surface = ui.playback.player_surface;
    WINDOWS.with(|w| w.borrow_mut().push((surface, ui)));
    cleanup(move || {
        WINDOWS.with(|w| w.borrow_mut().retain(|(s, _)| *s != surface));
        if surface != 0 {
            release_unless_open();
        }
    });
    // Back from playback (full screen left): the suspended screen returns.
    effect(move || {
        let left = ui.chrome.mode.get() != ViewMode::Fullscreen;
        if left
            && ui
                .screens
                .search
                .with_untracked(|s| s.as_ref().is_some_and(|s| s.suspended))
        {
            resume(ui);
        }
    });
    // New guide data while open: fresh indexes, the query searched again.
    effect(move || {
        ui.app.data_version.get();
        if ui.screens.search.with_untracked(Option::is_some) {
            prepare(ui);
            search_again(ui);
        }
    });
    when(move || is_open(ui.screens), move || screen(ui))
}

fn screen(ui: Ui) -> impl IntoElement {
    let size = Scale::new();
    let idle =
        computed(move || state(ui.screens, |s| s.state.phase() == Phase::Idle).unwrap_or(true));
    ui_kit::screen(ui, size)
        .style_when(move || compact_header(size), move |s| s.px(size.px(16.0)))
        .test_id("search-screen")
        .accessibility_elements_hidden(move || {
            crate::kit::overlay::Overlay::Search.accessibility_covered(ui)
        })
        .child(header(ui, size))
        .child(ui_kit::caption(size, move || hint(ui)))
        .child(
            view().flex_1().child(
                when(move || idle.get(), move || history(ui, size))
                    .otherwise(move || results(ui, size)),
            ),
        )
}

fn hint(ui: Ui) -> &'static str {
    let Some((phase, editing)) = state(ui.screens, |s| {
        (
            s.state.phase(),
            s.state.keyboard_visible() && *s.state.focus() == Focus::Input,
        )
    }) else {
        return "";
    };
    if matches!(phase, Phase::NoResults | Phase::Typing) {
        return match (editing, ui.keys_shown()) {
            (true, _) => tr("Edit the query or choose Clear"),
            (false, true) if crate::host::DESKTOP => tr("Enter edit query   Esc close"),
            (false, true) => tr("OK edit query   Back close"),
            (false, false) => tr("Tap the search field to edit, or choose Clear"),
        };
    }
    let idle = phase == Phase::Idle;
    // Search and add: a result goes to multiview.
    let add = pick::picking(ui.screens);
    match (ui.keys_shown(), idle) {
        (true, true) => tr("OK type   ▼ recent searches   Back close"),
        (true, false) if add => {
            tr("▲▼ move   ◀▶ channels / programs   OK add   Back keyboard, then close")
        }
        (true, false) => {
            tr("▲▼ move   ◀▶ channels / programs   OK watch   Back keyboard, then close")
        }
        (false, true) => tr("Type a channel or program, or tap a recent search"),
        (false, false) if add => tr("Tap a result to add its channel to multiview"),
        (false, false) => tr("Tap a result to watch it"),
    }
}

fn button(ui: Ui, size: Scale, label: &'static str, act: fn(Ui)) -> impl IntoElement {
    ui_kit::button(ui, size, move || tr(label), || false, move || act(ui))
}

/// The query takes its own row in a compact window (`crate::kit::layout`).
fn compact_header(size: Scale) -> bool {
    use crate::kit::layout::Class;
    let text = size.of(1.0) * crate::wiring::settings::text_factor();
    Class::of(crate::kit::viewport::size().width.0, text) == Class::Compact
}

fn header(ui: Ui, size: Scale) -> impl IntoElement {
    let field = element_ref();
    let want_keyboard = computed(move || {
        state(ui.screens, |s| {
            s.state.keyboard_visible() && *s.state.focus() == Focus::Input
        })
        .unwrap_or(false)
    });
    crate::kit::input::bind_field_focus(field, move || want_keyboard.get());
    crate::kit::keyboard::on_dismissed(
        move || want_keyboard.get(),
        move || apply(ui, SearchAction::KeyboardHidden),
    );
    let field_focused =
        move || state(ui.screens, |s| *s.state.focus() == Focus::Input).unwrap_or(false);
    let compact = move || compact_header(size);
    // Change the field's grid position without remounting the native editor.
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
        .child(
            ui_kit::title(size, move || {
                if pick::picking(ui.screens) {
                    tr("Search and add")
                } else {
                    tr("Search")
                }
            })
            .row_start(1)
            .col_start(1)
            .min_w(px(0.0)),
        )
        .child(
            ui_kit::field(size, input())
                .element_ref(&field)
                .row_start(move || if compact() { 2_i16 } else { 1 })
                .col_start(move || if compact() { 1_i16 } else { 2 })
                .col_end(move || if compact() { -1_i16 } else { 3 })
                .min_w(px(0.0))
                .label(move || tr("Channel, number or program"))
                .value(move || {
                    state(ui.screens, |s| s.state.query().to_owned()).unwrap_or_default()
                })
                .placeholder(move || tr("Channel, number or program"))
                .auto_focus(want_keyboard.get_untracked())
                .auto_capitalize(AutoCapitalize::None)
                .auto_correct(false)
                .return_key_type(ReturnKeyType::Search)
                // Search decides when to leave the field. Native submit must
                // keep focus when Return has nothing to select yet.
                .submit_behavior(SubmitBehavior::Submit)
                .test_id("search-field")
                .bg(move || ui_kit::field_fill(ui, field_focused()))
                .border(move || size.px(2.0))
                .px(move || size.px(12.0))
                .py(move || size.px(ui_kit::FIELD_PAD_Y - 2.0))
                .border_color(move || ui_kit::field_border(ui, field_focused()))
                .on_change(move |text: &str| {
                    let same = state(ui.screens, |s| s.state.query() == text).unwrap_or(true);
                    if !same {
                        apply(ui, SearchAction::Type(text.to_owned()));
                    }
                })
                .on_submit(move |_: &str| apply(ui, SearchAction::Ok))
                .on_focus(move || {
                    if !state(ui.screens, |s| s.state.keyboard_visible()).unwrap_or(true) {
                        apply(ui, SearchAction::ShowKeyboard);
                    }
                })
                .on_blur(move || {
                    if state(ui.screens, |s| s.state.keyboard_visible()).unwrap_or(false) {
                        apply(ui, SearchAction::KeyboardHidden);
                    }
                }),
        )
        .child(
            view()
                .row_start(1)
                .col_start(move || if compact() { 2_i16 } else { 3 })
                .flex_row()
                .gap(move || size.px(8.0))
                .child(button(ui, size, "Clear", |ui| {
                    apply(ui, SearchAction::Clear)
                }))
                .child(when(
                    move || ui.back_controls(),
                    move || button(ui, size, "Close", close),
                )),
        )
}

fn history(ui: Ui, size: Scale) -> impl IntoElement {
    let count = move || state(ui.screens, |s| s.state.history().len()).unwrap_or(0);
    let entry = move |i: usize| {
        state(ui.screens, |s| s.state.history().entries().get(i).cloned()).flatten()
    };
    let row = move |at: Position| {
        let focused = move || {
            let e = entry(at.index());
            e.is_some() && state(ui.screens, |s| s.state.focus().clone()) == e.map(Focus::History)
        };
        let mark = move || mark(ui.chrome, focused());
        list_rows::row(size, ROW, mark)
            .on_press(move || {
                ui.touched();
                if let Some(e) = entry(at.index()) {
                    apply(ui, SearchAction::Pick(Focus::History(e)));
                }
            })
            .child(
                list_rows::name(size, move || entry(at.index()).unwrap_or_default())
                    .text_color(move || mark().text()),
            )
    };
    view()
        .flex_1()
        .gap(move || size.px(8.0))
        .child(ui_kit::heading(size, move || {
            if !options(&crate::wiring::settings_wiring::read(ui.app)).show_history {
                ""
            } else if count() == 0 {
                tr("No recent searches yet")
            } else {
                tr("Recent searches")
            }
        }))
        .child(
            virtual_list(count, row)
                .estimated_item_size(list_rows::pitch(size, ROW))
                .flex_1(),
        )
}

fn tab_button(ui: Ui, tab: Tab, size: Scale) -> impl IntoElement {
    let selected = move || state(ui.screens, |s| s.state.tab() == tab).unwrap_or(false);
    let focused =
        move || selected() && state(ui.screens, |s| *s.state.focus() == Focus::Tabs) == Some(true);
    let label = move || {
        state(ui.screens, |s| {
            tab_label(tab, s.state.count(tab), s.programs)
        })
        .unwrap_or_default()
    };
    ui_kit::tab(ui, size, label, selected, focused, move || {
        apply(ui, SearchAction::ShowTab(tab));
    })
}

/// The filter row below the tabs: finished programs that cannot be
/// replayed, listed or not (#282).
fn filter_button(ui: Ui, size: Scale) -> impl IntoElement {
    let on = move || state(ui.screens, |s| s.state.past_without_replay()).unwrap_or(false);
    let focused = move || state(ui.screens, |s| *s.state.focus() == Focus::Filter) == Some(true);
    ui_kit::tab(
        ui,
        size,
        move || tr("Finished programs without replay").to_owned(),
        on,
        focused,
        move || apply(ui, SearchAction::Pick(Focus::Filter)),
    )
    .role(AccessibilityRole::Switch)
    .accessibility_state(move || AccessibilityState {
        checked: Some(if on() { Checked::True } else { Checked::False }),
        ..Default::default()
    })
    .test_id("search-filter-past")
}

fn status(screens: crate::ScreensUi) -> String {
    state(screens, |s| match s.state.phase() {
        Phase::Typing => tr("Searching…").to_owned(),
        Phase::NoResults => trf(
            "Nothing found for “{query}”",
            &[("query", s.state.query().trim().into())],
        ),
        Phase::Idle | Phase::Results => String::new(),
    })
    .unwrap_or_default()
}

/// The result at `i` of the shown tab, with its identity.
fn result_at(screens: crate::ScreensUi, i: usize) -> Option<(ResultId, Option<ProgramHit>)> {
    state(screens, |s| match s.state.tab() {
        Tab::Channels => s
            .state
            .channels()
            .get(i)
            .map(|h| (ResultId::Channel(h.identity.clone()), None)),
        Tab::Programs => s.state.programs().get(i).map(|h| {
            let id = ResultId::Program {
                channel: h.identity.clone(),
                start: h.start,
            };
            (id, Some(h.clone()))
        }),
    })
    .flatten()
    .and_then(|(id, mut hit)| {
        let schedule = crate::wiring::runtime_owner::schedule();
        let channel = resolve_result_channel(
            &crate::wiring::runtime_owner::runtime(),
            id.channel(),
            &*schedule,
        )?;
        if let Some(hit) = hit.as_mut() {
            hit.channel = channel;
        }
        Some((id, hit))
    })
}

fn results(ui: Ui, size: Scale) -> impl IntoElement {
    let list = element_ref();
    let count = move || state(ui.screens, |s| s.state.count(s.state.tab())).unwrap_or(0);
    let focused_index = computed(move || {
        let focus = state(ui.screens, |s| s.state.focus().clone())?;
        (0..count()).find(|&i| {
            result_at(ui.screens, i)
                .map(|r| Focus::Result(r.0))
                .as_ref()
                == Some(&focus)
        })
    });
    effect(move || {
        if let Some(i) = focused_index.get()
            && ui.keys_shown()
        {
            list.scroll_to_index(i as u32, percentage(0.5), px(0.0), false);
        }
    });
    view()
        .flex_1()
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
                        .child(tab_button(ui, Tab::Channels, size))
                        .child(tab_button(ui, Tab::Programs, size)),
                )
                .child(when(
                    move || !status(ui.screens).is_empty(),
                    move || {
                        ui_kit::caption(size, move || status(ui.screens))
                            .style_when(move || !compact_header(size), |s| s.flex_1())
                            .number_of_lines(move || if compact_header(size) { 2_u32 } else { 1 })
                    },
                )),
        )
        .child(when(
            move || state(ui.screens, |s| s.state.filter_shown()).unwrap_or(false),
            move || view().flex_row().flex_wrap().child(filter_button(ui, size)),
        ))
        .child(
            virtual_list(count, move |at| result_row(ui, at, focused_index, size))
                .estimated_item_size(list_rows::pitch(size, ROW_TWO))
                .element_ref(&list)
                .flex_1(),
        )
}

fn result_row(
    ui: Ui,
    at: Position,
    focused_index: Memo<Option<usize>>,
    size: Scale,
) -> impl IntoElement {
    let item = move || result_at(ui.screens, at.index());
    // Program titles in the grid's type, channel names in the column's.
    let family = move || match item() {
        Some((_, Some(_))) => CONDENSED,
        _ => SANS,
    };
    let focused = move || focused_index.get() == Some(at.index());
    let mark = move || mark(ui.chrome, focused());
    let line1 = move || match item() {
        Some((ResultId::Channel(id), _)) => {
            let schedule = crate::wiring::runtime_owner::schedule();
            let Some(c) =
                crate::wiring::runtime_owner::runtime().resolve_search_channel(&id, &*schedule)
            else {
                return String::new();
            };
            let star = ui.app.favorites.with(|f| f.contains(&c));
            format!(
                "{}   {}{}",
                crate::wiring::runtime_owner::schedule().channel_number(c),
                if star { "★ " } else { "" },
                channel_name(c)
            )
        }
        // A guide stored before badges were folded at import.
        Some((_, Some(h))) => iptv_epg::fold_superscripts(&h.title).into_owned(),
        _ => String::new(),
    };
    let line2 = move || match item() {
        Some((ResultId::Channel(id), _))
            if crate::wiring::runtime_owner::runtime()
                .resolve_search_channel(&id, &*crate::wiring::runtime_owner::schedule())
                .is_some_and(|c| ui.playback.playing.get() == Some(c)) =>
        {
            tr("Playing").to_owned()
        }
        Some((_, Some(h))) => {
            let epoch = guide_epoch();
            format!(
                "{} · {}–{}",
                channel_name(h.channel),
                clock(display_minute(h.start, epoch)),
                clock(display_minute(h.end, epoch))
            )
        }
        _ => String::new(),
    };
    let marker = move || match item() {
        Some((_, Some(h))) => badge(&h),
        _ => String::new(),
    };
    list_rows::row(size, ROW_TWO, mark)
        .test_id("search-result")
        .role(AccessibilityRole::Button)
        .accessible(true)
        .label(line1)
        .hint(line2)
        .accessibility_state(move || AccessibilityState {
            selected: focused(),
            ..Default::default()
        })
        .flex_row()
        .items_center()
        .justify_start()
        .gap(px(16.0))
        .on_press(move || {
            ui.touched();
            if let Some((id, _)) = item() {
                apply(ui, SearchAction::Pick(Focus::Result(id)));
            }
        })
        .child(
            view()
                .flex_1()
                .accessibility_elements_hidden(true)
                .child(
                    list_rows::name(size, line1)
                        .font_family(family)
                        .text_color(move || mark().text()),
                )
                .child(list_rows::second(size, line2, SANS).text_color(move || mark().secondary())),
        )
        .child(
            list_rows::small(size, marker, CAPTION)
                .accessibility_elements_hidden(true)
                .text_color(move || match item() {
                    Some((_, Some(h))) if h.airing == Airing::Live && mark() != Mark::Focused => {
                        rgb(ui.app.theme.with(|t| t.accent.light))
                    }
                    _ => mark().secondary(),
                }),
        )
}
