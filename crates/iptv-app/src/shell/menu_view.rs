//! Pure view for the guide's context menus as scrolling side panels, and
//! the program description popover (`MenuStore`).

use nsh_core::Checked;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{HEADER_BODY, HEADER_TIMES, LIST_ITEM, MEDIUM, SANS, SECTION, TITLE};
use crate::kit::i18n::tr;
use crate::kit::list_rows::{self, Mark, ROW};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::menu::{MenuPanelView, MenuStore};
use crate::theme::{LIST_TEXT, RADIUS_LARGE};
use crate::tint;

/// The panel's width at full size (scaled with the guide).
const PANEL_W: f32 = 400.0;

/// Main context menu and program description layer (when not showing the
/// playlist visibility popup).
pub(crate) fn layer(
    store: MenuStore,
    kit: Kit,
    touch: TouchHook,
    menu_hidden: impl Fn() -> bool + Copy + 'static,
    layer_covered: impl Fn() -> bool + Copy + 'static,
    description_hidden: impl Fn() -> bool + Copy + 'static,
    description_bottom: impl Fn() -> f32 + Copy + 'static,
) -> impl IntoElement {
    when(
        move || !store.is_playlist_popup_open(),
        move || {
            menu_layer(
                store,
                kit,
                touch,
                menu_hidden,
                layer_covered,
                description_hidden,
                description_bottom,
            )
        },
    )
}

/// Playlist visibility popup layer (mounted above the guide sidebar).
pub(crate) fn playlist_layer(
    store: MenuStore,
    kit: Kit,
    touch: TouchHook,
    menu_hidden: impl Fn() -> bool + Copy + 'static,
    layer_covered: impl Fn() -> bool + Copy + 'static,
    description_hidden: impl Fn() -> bool + Copy + 'static,
    description_bottom: impl Fn() -> f32 + Copy + 'static,
) -> impl IntoElement {
    when(
        move || store.is_playlist_popup_open(),
        move || {
            menu_layer(
                store,
                kit,
                touch,
                menu_hidden,
                layer_covered,
                description_hidden,
                description_bottom,
            )
        },
    )
}

fn menu_layer(
    store: MenuStore,
    kit: Kit,
    touch: TouchHook,
    menu_hidden: impl Fn() -> bool + Copy + 'static,
    layer_covered: impl Fn() -> bool + Copy + 'static,
    description_hidden: impl Fn() -> bool + Copy + 'static,
    description_bottom: impl Fn() -> f32 + Copy + 'static,
) -> impl IntoElement {
    let panel = computed(move || store.panel_view());
    let open = move || panel.with(|p| p.open);
    let fixed_heading = move || panel.with(|p| p.fixed_heading.clone());
    let count = move || panel.with(|p| p.rows.len());
    let list = element_ref();
    let size = Scale::new();
    let focus = computed(move || panel.with(|p| p.focus));
    effect(move || {
        if let Some(i) = focus.get() {
            list.scroll_to_index(i as u32, percentage(0.5), px(0.0), false);
        }
    });
    let menu_opacity = move || if open() { 1.0_f32 } else { 0.0 };
    view()
        .absolute()
        .inset_0()
        .flex_row()
        // The description popover is in it and shows without the menu.
        .test_id("menu-layer")
        .accessibility_elements_hidden(move || {
            (!open() && !store.is_description_open()) || layer_covered()
        })
        .opacity(move || {
            if open() || store.is_description_open() {
                1.0_f32
            } else {
                0.0
            }
        })
        .pointer_events(move || {
            if open() {
                PointerEvents::Auto
            } else {
                PointerEvents::None
            }
        })
        .child(
            view()
                .flex_1()
                .bg(tint(0x000000, 0x80))
                .accessibility_elements_hidden(menu_hidden)
                .opacity(menu_opacity)
                .on_press(move || {
                    touch.notify();
                    store.close();
                }),
        )
        .child(
            view()
                .test_id("menu-panel")
                .w(move || {
                    px(size
                        .whole(PANEL_W)
                        .min(crate::kit::viewport::size().width.0))
                })
                .accessibility_elements_hidden(menu_hidden)
                .opacity(menu_opacity)
                .pt_safe_area()
                .px(px(12.0))
                .py(px(16.0))
                .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
                .child(when(
                    move || fixed_heading().is_some(),
                    move || {
                        view()
                            .flex_shrink(0.0)
                            .px(move || size.px(list_rows::INSET))
                            .py(move || size.px(12.0))
                            .bg(move || rgb(kit.with_theme(|theme| theme.background.alt)))
                            .child(
                                ui_kit::title(size, move || fixed_heading().unwrap_or_default())
                                    .role(AccessibilityRole::Header)
                                    .number_of_lines(1),
                            )
                    },
                ))
                .child(
                    nsh_core::element::list(count, move |at| {
                        menu_row(store, kit, touch, size, panel, focus, at)
                    })
                    .keys(move || panel.with(|p| p.rows.iter().map(|r| r.key).collect::<Vec<_>>()))
                    .estimated_item_size(list_rows::pitch(size, ROW))
                    .element_ref(&list)
                    .flex_1(),
                ),
        )
        .child(description(
            store,
            kit,
            touch,
            description_hidden,
            description_bottom,
        ))
}

fn menu_row(
    store: MenuStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    panel: Memo<MenuPanelView>,
    focus: Memo<Option<usize>>,
    at: Position,
) -> View {
    let row = move || panel.with(|p| p.rows.get(at.index()).cloned());
    let focused = move || kit.keys_shown() && focus.get() == Some(at.index());
    let mark = move || Mark::of(focused(), false);
    let heading = move || row().is_some_and(|r| r.is_heading);
    let playlist_checked = move || row().and_then(|r| r.playlist_checked);
    let title = move || row().map(|r| r.title).unwrap_or_default();
    let subtitle = move || row().map(|r| r.subtitle).unwrap_or_default();
    let accessible_label = move || {
        let subtitle = subtitle();
        if subtitle.is_empty() {
            title()
        } else {
            format!("{} · {}", title(), subtitle)
        }
    };
    let wraps = move || row().is_some_and(|r| r.wraps);
    let name = list_rows::name(size, title)
        .number_of_lines(move || if wraps() { 0_u32 } else { 1 })
        .min_w(px(0.0))
        // Headings in the lists' heading size.
        .text_size(move || size.text_px(if heading() { SECTION } else { LIST_ITEM }))
        .text_color(move || match row() {
            Some(r) if r.is_heading => mark().secondary(),
            Some(r) if r.enabled => mark().text(),
            _ => mark().disabled(),
        });
    list_rows::row_minimum(
        size,
        move || {
            if subtitle().is_empty() {
                ROW
            } else {
                list_rows::ROW_TWO
            }
        },
        mark,
    )
    .justify_center()
    .py(move || size.px(if wraps() { 5.0 } else { 0.0 }))
    .role(move || match row() {
        Some(r) if r.is_heading => AccessibilityRole::Header,
        Some(r) if r.playlist_checked.is_some() => AccessibilityRole::Checkbox,
        _ => AccessibilityRole::Menuitem,
    })
    .label(accessible_label)
    .disabled(move || row().is_some_and(|r| !r.is_heading && !r.enabled))
    .accessibility_state(move || AccessibilityState {
        selected: focused(),
        checked: playlist_checked().map(|on| if on { Checked::True } else { Checked::False }),
        ..Default::default()
    })
    .child(
        view()
            .flex_row()
            .items_center()
            .child(when(
                move || playlist_checked().is_some(),
                move || {
                    ui_kit::playlist_checkbox_kit(
                        kit,
                        size,
                        || true,
                        move || playlist_checked() == Some(true),
                        mark,
                    )
                    .mr(move || size.px(12.0))
                },
            ))
            .child(name.flex_1()),
    )
    .child(when(
        move || !subtitle().is_empty(),
        move || ui_kit::caption(size, subtitle).text_color(move || mark().secondary()),
    ))
    .on_press(move || {
        touch.notify();
        if let Some(item) = panel.with(|p| {
            p.rows
                .get(at.index())
                .and_then(|r| r.enabled.then_some(r.item).flatten())
        }) {
            store.perform(item);
        }
    })
}

/// The description popover. Back or a tap closes it.
fn description(
    store: MenuStore,
    kit: Kit,
    touch: TouchHook,
    description_hidden: impl Fn() -> bool + Copy + 'static,
    description_bottom: impl Fn() -> f32 + Copy + 'static,
) -> impl IntoElement {
    let size = Scale::new();
    let desc = computed(move || store.description_view());
    let shown = move || desc.with(Option::is_some);
    let scrolling = store.description_scroll();
    effect(move || {
        if store.is_description_open() {
            scrolling.reset();
        }
    });
    view()
        .absolute()
        .inset_0()
        .items_end()
        .pt_safe_area()
        .px(px(40.0))
        .pt(px(40.0))
        .pb(move || px(description_bottom()))
        .bg(move || tint(0x000000, if shown() { 0x80 } else { 0 }))
        .test_id("description-layer")
        .accessibility_elements_hidden(description_hidden)
        .opacity(move || if shown() { 1.0_f32 } else { 0.0 })
        .pointer_events(move || {
            if shown() {
                PointerEvents::Auto
            } else {
                PointerEvents::None
            }
        })
        .on_press(move || {
            touch.notify();
            store.close();
        })
        .child(
            scrolling
                .view()
                .test_id("description-scroll")
                .max_h(percentage(1.0))
                .max_w(percentage(1.0))
                .w(px(480.0))
                .child(
                    view()
                        .gap(px(10.0))
                        .p(px(24.0))
                        .rounded(px(RADIUS_LARGE))
                        .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
                        .child(
                            text(move || {
                                desc.with(|d| {
                                    d.as_ref().map(|d| d.title.clone()).unwrap_or_default()
                                })
                            })
                            .font_family(SANS)
                            .font_weight(MEDIUM)
                            .text_size(move || size.text_px(TITLE))
                            .text_color(rgb(LIST_TEXT)),
                        )
                        .child(
                            text(move || {
                                desc.with(|d| {
                                    d.as_ref().map(|d| d.subtitle.clone()).unwrap_or_default()
                                })
                            })
                            .font_family(SANS)
                            .text_size(move || size.text_px(HEADER_TIMES))
                            .text_color(Mark::Plain.secondary()),
                        )
                        .child(
                            text(move || {
                                desc.with(|d| {
                                    d.as_ref().map(|d| d.body.clone()).unwrap_or_default()
                                })
                            })
                            .font_family(SANS)
                            .text_size(move || size.text_px(HEADER_BODY))
                            .text_color(rgb(LIST_TEXT)),
                        )
                        .child(when(
                            move || desc.with(|d| d.as_ref().is_some_and(|d| d.can_record)),
                            move || {
                                ui_kit::button_kit(
                                    kit,
                                    touch,
                                    size,
                                    tr("Record"),
                                    || true,
                                    move || store.record_description(),
                                )
                            },
                        )),
                ),
        )
}
