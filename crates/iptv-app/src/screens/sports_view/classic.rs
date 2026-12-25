//! Native agenda and Classic wide hub, including the optional partial TSX slots.

#[path = "agenda.rs"]
mod agenda;
#[path = "timeline.rs"]
mod timeline;

use super::*;
use crate::kit::layout::{COLUMN_GAP, PREVIEW_MARGIN};
use crate::kit::list_rows;
use crate::kit::ui_kit::{self, FocusScroll, round_back};
use iptv_presentation::browse::RailItem;

const GROUP_WIDTH: f32 = 234.0;

#[cfg(feature = "mixed-screens")]
type HeaderRenderer = (
    Prop<Option<Renderer<model::pilot::SportsFrame>>>,
    model::Model,
    Memo<model::pilot::SportsFrame>,
);

pub(super) fn content(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    preview: Preview<
        impl Fn() -> GuideHeader + Copy + 'static,
        impl Fn() -> bool + Copy + 'static,
        impl Fn() -> String + Copy + 'static,
    >,
    covered: impl Fn() -> bool + Copy + 'static,
    #[cfg(feature = "mixed-screens")] mounted: Option<MountedRenderers>,
) -> impl IntoElement {
    let size = Scale::new();
    let Preview {
        layout,
        playing,
        label,
        fixture,
        ..
    } = preview;
    let preview = Preview {
        layout: move || {
            let guide = layout();
            if guide.stacked() && !playing() {
                GuideHeader::side_by_side(size)
            } else {
                guide
            }
        },
        playing,
        label,
        fixture,
        #[cfg(feature = "mixed-screens")]
        target: None,
    };
    let landscape = preview.clone();
    when(crate::kit::layout::sports_agenda, move || {
        agenda::content(
            store,
            kit,
            touch,
            size,
            preview.clone(),
            covered,
            #[cfg(feature = "mixed-screens")]
            mounted.map(|m| (m.renderers.header, m.model, m.frame)),
        )
    })
    .otherwise(move || {
        wide_content(
            store,
            kit,
            touch,
            size,
            landscape.clone(),
            #[cfg(feature = "mixed-screens")]
            mounted,
        )
    })
}

fn wide_content(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    preview: Preview<
        impl Fn() -> GuideHeader + Copy + 'static,
        impl Fn() -> bool + Copy + 'static,
        impl Fn() -> String + Copy + 'static,
    >,
    #[cfg(feature = "mixed-screens")] mounted: Option<MountedRenderers>,
) -> View {
    #[cfg(feature = "mixed-screens")]
    if let Some(slots) = mounted
        && preview.fixture.is_none()
        && crate::kit::layout::sports_custom()
    {
        return spotlight(store, kit, size, slots);
    }
    classic_wide_content(
        store,
        kit,
        touch,
        size,
        preview,
        #[cfg(feature = "mixed-screens")]
        mounted,
    )
}

fn classic_wide_content(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    preview: Preview<
        impl Fn() -> GuideHeader + Copy + 'static,
        impl Fn() -> bool + Copy + 'static,
        impl Fn() -> String + Copy + 'static,
    >,
    #[cfg(feature = "mixed-screens")] mounted: Option<MountedRenderers>,
) -> View {
    let layout = preview.layout;
    let has_content = computed(move || has_timeline_content(store));
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(header(
            store,
            kit,
            touch,
            size,
            preview,
            #[cfg(feature = "mixed-screens")]
            mounted,
        ))
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .flex_row()
                .bg(move || rgb(kit.with_theme(|theme| theme.background.window)))
                .child(when(
                    move || !store.exploring(),
                    move || {
                        navigation_slot(
                            store,
                            kit,
                            touch,
                            size,
                            layout,
                            #[cfg(feature = "mixed-screens")]
                            mounted,
                        )
                    },
                ))
                .child(groups(store, kit, touch, size))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(schedule_body(
                            store,
                            touch,
                            size,
                            move || !has_content.get(),
                            #[cfg(feature = "mixed-screens")]
                            mounted.map(|m| (m.renderers.header, m.model, m.frame)),
                        ))
                        .child(when(
                            move || has_content.get(),
                            move || timeline::grid(store, kit, touch, size),
                        )),
                ),
        )
}

pub(super) fn has_timeline_content(store: SportsStore) -> bool {
    let group = store.focus().group;
    !store.group_events(&group).is_empty() || !store.absences(&group).is_empty()
}

/// The header and schedule body use the same mounted Sports frame. The native
/// schedule still owns the grid/list and decides when its body is empty.
fn schedule_body(
    store: SportsStore,
    touch: TouchHook,
    size: Scale,
    empty_content: impl Fn() -> bool + Copy + 'static,
    #[cfg(feature = "mixed-screens")] chrome: Option<HeaderRenderer>,
) -> AnyElement {
    let show_empty = move || empty_content() && store.hub_header().next_schedule.is_none();
    let native = move || {
        view()
            .child(timeline::next_schedule_line(store, touch, size))
            .child(when(show_empty, move || empty(store, size)))
    };
    #[cfg(feature = "mixed-screens")]
    if let Some((render, model, frame)) = chrome {
        return when(
            // Keep the native schedule in place while an overlay retires the action frame.
            move || render.get().is_some() && model.host_eligible() && model.visible(),
            move || {
                view().flex_shrink_0().child(dynamic(move || {
                    let render = render.get()?;
                    let f = frame.get();
                    if f.mount == 0 || !f.visible {
                        return None;
                    }
                    let empty_message = if show_empty() {
                        if f.empty_message.is_empty() {
                            empty_state_text(store)
                        } else {
                            f.empty_message
                        }
                    } else {
                        String::new()
                    };
                    if empty_message.is_empty() && f.next_schedule.is_none() {
                        return None;
                    }
                    let mark = Mark::of(
                        f.next_schedule.as_ref().is_some_and(|line| line.selected),
                        true,
                    );
                    let body = model::pilot::SportsFrame {
                        surface: f.surface,
                        mount: f.mount,
                        version: f.version,
                        visible: f.visible,
                        empty_message,
                        next_schedule: f.next_schedule,
                        body_style: Some(model::pilot::SportsBodyStyle {
                            scale: size.get(),
                            title_size: size.text_px(HEADER_TITLE).0,
                            control_size: size.text_px(LIST_ITEM).0,
                            control_height: control_height(size).0,
                            font_family: SANS.to_owned(),
                            control_background: format!("#{:08X}", u32::from(mark.bg())),
                            control_color: format!("#{:08X}", u32::from(mark.text())),
                        }),
                        ..model::pilot::SportsFrame::default()
                    };
                    Some(
                        render.render(format!("sports-body:{}:{}", body.surface, body.mount), body),
                    )
                }))
            },
        )
        .otherwise(native)
        .into_element();
    }
    native().into_element()
}

fn navigation_slot(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    layout: impl Fn() -> GuideHeader + Copy + 'static,
    #[cfg(feature = "mixed-screens")] mounted: Option<MountedRenderers>,
) -> AnyElement {
    #[cfg(feature = "mixed-screens")]
    if let Some(mounted) = mounted {
        return when(
            move || mounted.renderers.rail.get().is_some() && mounted.model.host_eligible(),
            move || {
                view()
                    .flex_shrink_0()
                    .flex_col()
                    .self_stretch()
                    .child(dynamic(move || {
                        let render = mounted.renderers.rail.get()?;
                        let f = mounted.frame.get();
                        (f.mount != 0 && f.visible && f.rail.visible).then(|| {
                            render.render(format!("sports-rail:{}:{}", f.surface, f.mount), f)
                        })
                    }))
            },
        )
        .otherwise(move || navigation(store, kit, touch, size, layout))
        .into_element();
    }
    navigation(store, kit, touch, size, layout).into_element()
}

fn navigation(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    layout: impl Fn() -> GuideHeader + Copy + 'static,
) -> View {
    use crate::kit::navigation_rail::{self as rail, ItemState};

    let items = computed(move || store.navigation().rail_items);
    let expanded = move || matches!(store.pane(), Pane::Rail(_));
    let height = move || {
        let inset = safe_area();
        let available = crate::kit::viewport::size().height.0
            - layout().height
            - inset.top.0
            - inset.bottom.0
            - 16.0;
        items.with(|items| rail::item_height(available, items, expanded()))
    };
    let part = move |bottom, list: Option<FocusScroll>| {
        view().child(dynamic(move || {
            view().children(
                items
                    .get()
                    .into_iter()
                    .filter(move |item| item.at_bottom() == bottom)
                    .map(move |item| {
                        let row = rail::item_button(
                            kit,
                            touch,
                            size,
                            item,
                            ItemState {
                                visible: || true,
                                expanded,
                                focused: move || store.pane() == Pane::Rail(item),
                                selected: move || item == RailItem::Sports,
                                height,
                            },
                            move || store.choose_destination(item),
                        );
                        match list {
                            Some(list) => {
                                list.control(row, move || store.pane() == Pane::Rail(item))
                            }
                            None => row,
                        }
                    }),
            )
        }))
    };
    view()
        .test_id("sports-navigation-rail")
        .w(move || {
            px(if expanded() {
                size.of(rail::RAIL_OPEN_W)
            } else {
                rail::RAIL_W
            })
        })
        .flex_shrink_0()
        .overflow_hidden()
        .py(px(8.0))
        .bg(move || rgb(kit.with_theme(|theme| theme.background.panel)))
        .child(when(|| !rail::scrolls(), move || part(false, None)))
        .child(
            when(rail::scrolls, move || {
                let list = FocusScroll::new();
                list.view().flex_1().child(part(false, Some(list)))
            })
            .otherwise(|| view().flex_1()),
        )
        .child(part(true, None))
}

fn header(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    preview: Preview<
        impl Fn() -> GuideHeader + Copy + 'static,
        impl Fn() -> bool + Copy + 'static,
        impl Fn() -> String + Copy + 'static,
    >,
    #[cfg(feature = "mixed-screens")] mounted: Option<MountedRenderers>,
) -> View {
    let layout = preview.layout;
    view()
        .min_h(move || px(layout().height))
        .p(px(PREVIEW_MARGIN))
        .flex_row()
        .gap(move || size.px(COLUMN_GAP))
        .child(preview_slot(
            store,
            kit,
            touch,
            size,
            preview,
            #[cfg(feature = "mixed-screens")]
            mounted,
        ))
        .child(header_body(
            store,
            kit,
            touch,
            size,
            #[cfg(feature = "mixed-screens")]
            mounted,
        ))
}

fn preview_slot(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    preview: Preview<
        impl Fn() -> GuideHeader + Copy + 'static,
        impl Fn() -> bool + Copy + 'static,
        impl Fn() -> String + Copy + 'static,
    >,
    #[cfg(feature = "mixed-screens")] mounted: Option<MountedRenderers>,
) -> AnyElement {
    #[cfg(feature = "mixed-screens")]
    if let Some(mounted) = mounted
        && preview.fixture.is_none()
    {
        return when(
            move || mounted.renderers.preview.get().is_some() && mounted.model.host_eligible(),
            move || {
                view().flex_shrink_0().child(dynamic(move || {
                    let render = mounted.renderers.preview.get()?;
                    let f = mounted.frame.get();
                    (f.mount != 0 && f.visible).then(|| {
                        render.render(format!("sports-preview:{}:{}", f.surface, f.mount), f)
                    })
                }))
            },
        )
        .otherwise(move || preview_card(store, kit, touch, size, preview.clone()))
        .into_element();
    }
    preview_card(store, kit, touch, size, preview).into_element()
}

fn header_body(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    #[cfg(feature = "mixed-screens")] mounted: Option<MountedRenderers>,
) -> AnyElement {
    #[cfg(feature = "mixed-screens")]
    if let Some(mounted) = mounted {
        return when(
            move || mounted.renderers.header.get().is_some() && mounted.model.host_eligible(),
            move || {
                view().flex_1().min_w(px(0.0)).child(dynamic(move || {
                    let render = mounted.renderers.header.get()?;
                    let f = mounted.frame.get();
                    (f.mount != 0 && f.visible).then(|| {
                        render.render(format!("sports-header:{}:{}", f.surface, f.mount), f)
                    })
                }))
            },
        )
        .otherwise(move || header_details(store, kit, touch, size))
        .into_element();
    }
    header_details(store, kit, touch, size).into_element()
}

fn preview_card(
    store: SportsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    preview: Preview<
        impl Fn() -> GuideHeader + Copy + 'static,
        impl Fn() -> bool + Copy + 'static,
        impl Fn() -> String + Copy + 'static,
    >,
) -> View {
    let Preview {
        layout,
        playing,
        label,
        fixture,
        ..
    } = preview;
    let idle = move || !playing();
    let fixture_art = fixture.is_some();
    let can_open = move || playing() && !fixture_art;
    let video = view()
        .test_id("sports-preview")
        .w(move || px(layout().preview.0))
        .h(move || px(layout().preview.1))
        .overflow_hidden()
        .rounded(px(10.0))
        .items_center()
        .justify_center()
        .role(AccessibilityRole::Button)
        .label(|| tr("Back to the player"))
        .disabled(move || !can_open())
        .on_press(move || {
            if can_open() {
                touch.notify();
                store.key(iptv_nav::Action::ReturnToPlayer);
            }
        })
        .bg(move || {
            if idle() {
                rgb(kit.with_theme(|t| t.guide().cell))
            } else {
                rgba(0)
            }
        })
        .child(fixture.map(|src| {
            image(src)
                .absolute()
                .inset_0()
                .w_full()
                .h_full()
                .object_fit(ResizeMode::Cover)
                .accessible(false)
        }))
        .child(when(idle, move || {
            secondary(size, || tr("Nothing playing").to_owned())
        }))
        .child(when(playing, move || {
            view()
                .absolute()
                .bottom(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .px(move || size.px(10.0))
                .py(move || size.px(4.0))
                .bg(tint(0, 170))
                .pointer_events(PointerEvents::None)
                .child(
                    text(move || {
                        if !fixture_art && store.hub_header().hint == Some(HubHint::FullScreen) {
                            tr(if ui_kit::touch_surface() {
                                "Current preview"
                            } else {
                                "Preview · OK for full screen"
                            })
                            .to_owned()
                        } else if !fixture_art && store.hub_header().generic_caption {
                            tr("Current preview").to_owned()
                        } else {
                            label()
                        }
                    })
                    .font_family(SANS)
                    .text_size(move || size.text_px(LIST_ITEM))
                    .text_color(rgb(BRIGHT_TEXT))
                    .number_of_lines(1),
                )
        }));
    view().flex_shrink_0().child(video).child(
        // From the hub's panel a tap would do nothing (Back leaves the app,
        // which a button does not): the button is not shown then (#1231).
        when(
            move || store.exploring() || !matches!(store.pane(), Pane::Rail(_)),
            move || {
                round_back(
                    TOUCH,
                    0.0,
                    move || tint(kit.with_theme(|theme| theme.background.panel), 0xE0),
                    || tr("Back"),
                    move || {
                        touch.notify();
                        store.back();
                    },
                )
                .test_id("sports-corner-back")
                .focusable(true)
                .absolute()
                .left(px(20.0 - PREVIEW_MARGIN))
                .top(px(16.0 - PREVIEW_MARGIN))
            },
        ),
    )
}

fn header_details(store: SportsStore, kit: Kit, touch: TouchHook, size: Scale) -> View {
    let header = computed(move || store.hub_header());
    view()
        .flex_1()
        .min_w(px(0.0))
        .gap(move || size.px(6.0))
        .child(
            text(move || header.with(header_league_text))
                .font_family(SANS)
                .text_size(move || size.text_px(HEADER_TIMES))
                .text_color(move || rgb(kit.with_theme(|theme| theme.accent.light))),
        )
        .child(
            title(size, move || {
                header.with(|h| header_focused_title_text(store, h))
            })
            .test_id("sports-focused-event"),
        )
        .child(
            secondary(size, move || {
                header.with(|h| header_event_time_text(store, h))
            })
            .test_id("sports-event-time"),
        )
        .child(
            secondary(size, move || header.with(header_watch_state_text))
                .test_id("sports-watch-state"),
        )
        .child(when(
            || !ui_kit::touch_surface(),
            move || {
                text(move || header.with(header_ok_hint_text))
                    .font_family(SANS)
                    .text_size(move || size.text_px(HEADER_TIMES))
                    .text_color(rgb(BRIGHT_TEXT))
                    .number_of_lines(1)
                    .test_id("sports-ok-hint")
            },
        ))
        .child(when(
            move || !fixture_stale_notice(store).is_empty(),
            move || secondary(size, move || fixture_stale_notice(store)),
        ))
        .child(actions(store, touch, size))
}

fn actions(store: SportsStore, touch: TouchHook, size: Scale) -> impl IntoElement {
    let controls = computed(move || {
        let next_schedule = store.hub_header().next_schedule;
        store
            .controls()
            .into_iter()
            .filter(|action| !schedule_line_control(action, next_schedule.as_ref()))
            .collect::<Vec<_>>()
    });
    dynamic(move || {
        view()
            .w_full()
            .min_w(px(0.0))
            .flex_row()
            .flex_wrap()
            .gap(move || size.px(6.0))
            .children(controls.get().into_iter().map(move |action| {
                let label_action = action.clone();
                let selected = action.clone();
                control(
                    size,
                    touch,
                    move || control_label(&label_action, store),
                    move || store.pane() == Pane::Controls(selected.clone()),
                    move || store.control(action.clone()),
                )
                .flex_shrink_0()
                .max_w(percentage(1.0))
            }))
    })
}

fn groups(store: SportsStore, kit: Kit, touch: TouchHook, size: Scale) -> View {
    let groups = computed(move || store.navigation().groups);
    view()
        .test_id("sports-groups")
        .w(move || size.px(GROUP_WIDTH))
        .style_when(ui_kit::touch_surface, |style| {
            style.max_w(move || px(crate::kit::viewport::size().width.0 * 0.30))
        })
        .flex_shrink_0()
        .px(move || size.px(8.0))
        .pb(move || size.px(4.0))
        .child(scroll().flex_1().scrollbar(false).child(dynamic(move || {
            view().children(groups.get().into_iter().map(move |group| {
                let g = group.clone();
                let selected = computed(move || store.focus().group == g);
                let group_name = group.clone();
                let visible_name = group.clone();
                let menu_group = group.clone();
                let options = move || {
                    touch.notify();
                    store.open_group_options(menu_group.clone());
                };
                list_rows::row(size, list_rows::ROW, move || {
                    Mark::of(
                        selected.get() && store.pane() == Pane::Groups,
                        selected.get(),
                    )
                })
                .role(AccessibilityRole::Tab)
                .label(move || group_label(&group_name))
                .accessibility_state(move || AccessibilityState {
                    selected: selected.get(),
                    ..Default::default()
                })
                .on_press(move || {
                    touch.notify();
                    store.select_group(group.clone());
                })
                .on_long_press(options.clone())
                .on_context_menu(move |_: &nsh_core::ContextMenuEvent| options())
                .child(
                    list_rows::name(size, move || group_label(&visible_name)).text_color(
                        move || {
                            if selected.get() && store.pane() != Pane::Groups {
                                rgb(kit.with_theme(|theme| theme.accent.light))
                            } else {
                                Mark::of(selected.get(), false).text()
                            }
                        },
                    ),
                )
            }))
        })))
}

fn empty(store: SportsStore, size: Scale) -> View {
    view()
        .test_id("sports-empty")
        .p(move || size.px(24.0))
        .gap(move || size.px(12.0))
        .items_start()
        .child(title(size, move || empty_state_text(store)))
}
