//! Pure view for the settings screen: pages on the left, rows on the right,
//! focused row description below, and editors over it (`editors`).

use nsh_core::prelude::*;

use super::model::{Action, Model};
use super::rows::rows_list;
use super::{DIM_ALPHA, WHITE, editors};
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::tr;
use crate::kit::list_rows::{self, Mark, ROW};
use crate::kit::scale::Scale;
use crate::kit::settings_words as words;
use crate::kit::ui_kit;
use crate::stores::settings_screen::{EditorAction, SettingsStore, VpnAction};
use crate::theme::{
    ERROR, LIST_TEXT, SETTINGS_FOOTER_HEIGHT, SETTINGS_PAGES_WIDTH, SETTINGS_PANEL_WIDTH,
};
use crate::tint;

/// The settings screen.
pub(crate) fn layer(
    store: SettingsStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + 'static,
) -> impl IntoElement {
    let size = Scale::new();
    view()
        .test_id("settings-layer")
        .accessibility_elements_hidden(covered)
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(when(
            move || store.is_open(),
            move || screen(store, kit, touch, size),
        ))
        .child(when(
            move || !store.is_open() && store.vpn_overlay().1.is_some(),
            move || vpn_blocked_banner(store, kit, touch, size),
        ))
}

fn vpn_blocked_banner(
    store: SettingsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    let focused = move |idx: u8| kit.keys_shown() && store.vpn_overlay().1 == Some(idx);
    view()
        .test_id("vpn-blocked-banner")
        .absolute()
        .left(move || size.px(20.0))
        .right(move || size.px(20.0))
        .bottom(move || size.px(24.0))
        .items_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(
            ui_kit::card_kit(kit, size, 860.0)
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(move || size.px(12.0))
                .border(px(1.5))
                .border_color(rgb(ERROR))
                .bg(move || rgb(kit.with_theme(|t| t.background.alt)))
                .child(
                    view()
                        .flex_1()
                        .min_w(move || size.px(220.0))
                        .gap(move || size.px(4.0))
                        .child(
                            ui_kit::body(size, move || tr("✕ Playback paused — VPN disconnected"))
                                .text_color(rgb(ERROR)),
                        )
                        .child(ui_kit::caption(size, move || {
                            tr("Traffic is paused to prevent leaks.")
                        })),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(move || size.px(10.0))
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Switch server"),
                            move || focused(0),
                            move || {
                                store.editor_action(EditorAction::Vpn(
                                    VpnAction::OpenBlockedSwitchServer,
                                ))
                            },
                        ))
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Retry"),
                            move || focused(1),
                            move || store.editor_action(EditorAction::Vpn(VpnAction::RetryNow)),
                        ))
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Turn off VPN"),
                            move || focused(2),
                            move || store.editor_action(EditorAction::Vpn(VpnAction::TurnOffVpn)),
                        ))
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("VPN settings"),
                            move || focused(3),
                            move || {
                                store.editor_action(EditorAction::Vpn(VpnAction::OpenVpnSettings))
                            },
                        )),
                ),
        )
}

fn screen(store: SettingsStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    let model = Model::mount(store);
    let editing = computed(move || store.vpn_overlay().0.is_some());
    view()
        .test_id("settings-screen")
        .absolute()
        .inset_0()
        .flex_row()
        .child(
            view()
                .flex_1()
                .accessibility_elements_hidden(move || editing.get())
                .bg(tint(0x000000, 0x90))
                .on_press(move || {
                    touch.notify();
                    model.apply(Action::Close);
                }),
        )
        .child(
            view()
                .test_id("settings-content")
                .accessibility_elements_hidden(move || editing.get())
                .w(move || size.px(SETTINGS_PANEL_WIDTH))
                .max_w(percentage(0.92))
                .pt_safe_area()
                .px(move || size.px(20.0))
                .py(move || size.px(16.0))
                .gap(move || size.px(10.0))
                .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
                .child(header(model, store, kit, touch, size))
                .child(
                    view()
                        .flex_1()
                        .flex_row()
                        .gap(move || size.px(14.0))
                        .child(pages(model, kit, touch, size))
                        .child(rows_list(store, kit, touch, model, size)),
                )
                .child(footer(store, size)),
        )
        .child(when(
            move || editing.get(),
            move || editors::layer(store, kit, touch),
        ))
}

fn header(
    model: Model,
    store: SettingsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap(move || size.px(16.0))
        .child(ui_kit::title(size, move || tr("Settings")))
        .child(
            ui_kit::caption(size, move || store.hint(kit.keys_shown()))
                .flex_1()
                .number_of_lines(1),
        )
        .child(when(
            move || kit.back_controls(),
            move || {
                ui_kit::button_kit(
                    kit,
                    touch,
                    size,
                    move || tr("Close"),
                    || false,
                    move || model.apply(Action::Close),
                )
            },
        ))
}

fn pages(model: Model, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    let list = element_ref();
    let state = model.pages;
    let chosen = computed(move || state.with(|(_, idx, _)| *idx));
    effect(move || {
        if let Some(i) = chosen.get() {
            list.scroll_to_index(i as u32, percentage(0.5), px(0.0), false);
        }
    });
    let entry = move |at: Position| {
        let page = move || state.with(|(pages, _, _)| pages.get(at.index()).copied());
        let is_chosen = move || chosen.get() == Some(at.index());
        let focused = move || {
            kit.keys_shown() && is_chosen() && state.with(|(_, _, pane_focused)| *pane_focused)
        };
        let mark = move || Mark::of(focused(), is_chosen());
        list_rows::row(size, ROW, mark)
            .role(AccessibilityRole::Tab)
            .accessible(true)
            .label(move || page().map_or("", |p| words::page(p.key)))
            .accessibility_state(move || AccessibilityState {
                selected: is_chosen(),
                ..Default::default()
            })
            .on_press(move || {
                touch.notify();
                model.apply(Action::Page(at.index()));
            })
            .child(
                list_rows::name(size, move || page().map_or("", |p| words::page(p.key)))
                    .text_color(move || match mark() {
                        Mark::Focused => Mark::Focused.text(),
                        Mark::Current => rgb(kit.with_theme(|t| t.accent.light)),
                        Mark::Plain if page().is_some_and(|p| p.lit) => rgb(LIST_TEXT),
                        Mark::Plain => tint(WHITE, DIM_ALPHA),
                    }),
            )
    };
    nsh_core::element::list(move || state.with(|(pages, _, _)| pages.len()), entry)
        .keys(move || state.with(|(pages, _, _)| pages.iter().map(|p| p.key).collect::<Vec<_>>()))
        .estimated_item_size(list_rows::pitch(size, ROW))
        .element_ref(&list)
        .w(move || size.px(SETTINGS_PAGES_WIDTH))
        .max_w(percentage(0.42))
}

fn footer(store: SettingsStore, size: Scale) -> impl IntoElement {
    ui_kit::body(size, move || store.footer_text())
        .test_id("settings-help")
        .h(move || px(size.of(SETTINGS_FOOTER_HEIGHT) * store.text_factor().max(1.0)))
        .flex_shrink_0()
        .px(move || size.px(4.0))
        .number_of_lines(4)
}
