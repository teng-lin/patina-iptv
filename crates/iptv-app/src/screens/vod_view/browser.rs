//! Poster browsing view: navigation rail, category preview, focused metadata,
//! and a bounded virtualized grid. Renders [`VodStore`] projections only.

#[cfg(any(test, not(patina_embedded_ui)))]
use iptv_core::vod::Sort;
use iptv_core::vod::{Card, Kind};
use iptv_presentation::browse::RailItem;
#[cfg(any(test, not(patina_embedded_ui)))]
use iptv_presentation::vod::Destination;
use iptv_presentation::vod::{CatalogGroup, Control};
use nsh_base::input;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::{tr, trf};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::vod::VodStore;

use super::browse_copy::{BrowseCopy, Part};
use super::{StartingAt, button, card_label, format_status};

fn all_label(kind: Kind) -> &'static str {
    if kind == Kind::Series {
        tr("All shows")
    } else {
        tr("All movies")
    }
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn rail_labels(store: VodStore) -> bool {
    store.chrome().control == Control::Navigation && !store.chrome().one_pane
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn native_navigation(store: VodStore, kit: Kit, touch: TouchHook, size: Scale) -> View {
    view()
        .w(move || size.px(if rail_labels(store) { 275.0 } else { 70.0 }))
        .h_full()
        .flex_shrink_0()
        .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
        .py(move || size.px(24.0))
        .gap(move || size.px(10.0))
        .child(when(
            move || kit.back_controls(),
            move || {
                view()
                    .size(move || size.px(ui_kit::TOUCH))
                    .items_center()
                    .justify_center()
                    .role(AccessibilityRole::Button)
                    .label(tr("Close"))
                    .on_press(move || {
                        touch.notify();
                        store.close();
                    })
                    .child(
                        svg(ui_kit::icons::src(ui_kit::icons::Icon::Close))
                            .size(move || size.px(24.0))
                            .text_color(rgb(crate::theme::LIST_TEXT)),
                    )
            },
        ))
        .child(view().flex_1())
        .children(
            [
                (Destination::Live, RailItem::Tv, tr("Live TV")),
                (Destination::Sports, RailItem::Sports, tr("Sports")),
                (Destination::Movies, RailItem::Movies, tr("Movies")),
                (Destination::Shows, RailItem::Shows, tr("Shows")),
                (
                    Destination::Recordings,
                    RailItem::Recordings,
                    tr("Recordings"),
                ),
            ]
            .into_iter()
            .map(move |(destination, item, label)| {
                let offered = move || store.chrome().destinations.contains(&destination);
                when(offered, move || {
                    let focused = move || {
                        store.chrome().control == Control::Navigation
                            && store.chrome().destination == destination
                    };
                    view()
                        .h(move || size.px(52.0))
                        .mx(move || size.px(6.0))
                        .items_center()
                        .justify_center()
                        .rounded(move || size.px(crate::theme::RADIUS))
                        .bg(move || {
                            if focused() {
                                rgb(crate::theme::FOCUSED_CELL)
                            } else {
                                crate::tint(0, 0)
                            }
                        })
                        .role(AccessibilityRole::Tab)
                        .label(label)
                        .accessibility_state(move || AccessibilityState {
                            selected: match destination {
                                Destination::Movies => store.chrome().kind == Kind::Movie,
                                Destination::Shows => store.chrome().kind == Kind::Series,
                                _ => false,
                            },
                            ..Default::default()
                        })
                        .on_press(move || {
                            touch.notify();
                            store.choose_destination(destination);
                        })
                        .flex_row()
                        .gap(move || size.px(14.0))
                        .child(
                            svg(ui_kit::icons::rail(item))
                                .size(move || size.px(26.0))
                                .text_color(move || {
                                    rgb(if focused() {
                                        crate::theme::FOCUSED_TEXT
                                    } else {
                                        crate::theme::LIST_TEXT
                                    })
                                }),
                        )
                        .child(when(
                            move || rail_labels(store),
                            move || {
                                ui_kit::label(size, label).number_of_lines(1).text_color(
                                    move || {
                                        rgb(if focused() {
                                            crate::theme::FOCUSED_TEXT
                                        } else {
                                            crate::theme::LIST_TEXT
                                        })
                                    },
                                )
                            },
                        ))
                })
            }),
        )
        .child(view().flex_1())
}

fn category_button(
    touch: TouchHook,
    size: Scale,
    label: impl IntoReactive<SharedString>,
    focused: impl Fn() -> bool + Copy + 'static,
    pressed: impl Fn() + 'static,
) -> View {
    let label = label.into_reactive();
    let mark = move || crate::kit::list_rows::Mark::of(focused(), false);
    category_control(touch, size, label.clone(), focused, pressed).child(
        ui_kit::label(size, label)
            .number_of_lines(1)
            .text_color(move || mark().text()),
    )
}

fn category_control(
    touch: TouchHook,
    size: Scale,
    label: impl IntoReactive<SharedString>,
    focused: impl Fn() -> bool + Copy + 'static,
    pressed: impl Fn() + 'static,
) -> View {
    let label = label.into_reactive();
    let mark = move || crate::kit::list_rows::Mark::of(focused(), false);
    view()
        .min_h(move || size.px(ui_kit::TOUCH))
        .px(move || size.px(16.0))
        .justify_center()
        .rounded(move || size.px(crate::theme::RADIUS))
        .bg(move || mark().bg())
        .role(AccessibilityRole::Button)
        .label(move || label.get().to_string())
        .on_press(move || {
            touch.notify();
            pressed();
        })
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn navigation(
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    copy: BrowseCopy,
) -> AnyElement {
    copy.control(Part::Navigation, move || {
        native_navigation(store, kit, touch, size)
    })
}

fn categories(
    store: VodStore,
    touch: TouchHook,
    size: Scale,
    copy: BrowseCopy,
) -> impl IntoElement {
    when(
        move || store.chrome().shows_categories,
        move || {
            let rows = element_ref();
            let chosen = move || store.catalog().chosen_category_index;
            effect(move || {
                rows.scroll_to_index(chosen() as u32, percentage(0.5), px(0.0), false);
            });
            view()
                .w(move || size.px(320.0))
                .flex_shrink_0()
                .h_full()
                .px(move || size.px(20.0))
                .pt(move || size.px(210.0))
                .child(copy.control(
                    Part::Source,
                    #[cfg(all(patina_embedded_ui, not(test)))]
                    view,
                    #[cfg(any(test, not(patina_embedded_ui)))]
                    move || {
                        category_button(
                            touch,
                            size,
                            move || {
                                store
                                    .catalog()
                                    .source_name
                                    .unwrap_or_else(|| tr("All playlists").into())
                            },
                            move || store.chrome().control == Control::Source,
                            move || {
                                store.set_control(Control::Source);
                                store.cycle_source();
                            },
                        )
                    },
                ))
                .child(
                    list(
                        move || store.catalog().category_count,
                        move |at| {
                            let category = move || store.category_at(at.index());
                            let selected = move || store.is_category_selected(at.index());
                            category_button(
                                touch,
                                size,
                                move || match at.index() {
                                    0 => tr("Continue watching").into(),
                                    1 => all_label(store.chrome().kind).into(),
                                    _ => category().map(|c| c.name).unwrap_or_default(),
                                },
                                move || selected() && store.chrome().control == Control::Category,
                                move || {
                                    let group = match at.index() {
                                        0 => CatalogGroup::ContinueWatching,
                                        _ => category().map_or(CatalogGroup::All, |c| {
                                            CatalogGroup::Category {
                                                source: c.source,
                                                id: c.id,
                                            }
                                        }),
                                    };
                                    store.choose_category_group(group);
                                },
                            )
                            .test_id(if at.index() == 0 {
                                "vod-continue"
                            } else {
                                "vod-category"
                            })
                            .accessibility_state(move || {
                                AccessibilityState {
                                    selected: selected(),
                                    ..Default::default()
                                }
                            })
                        },
                    )
                    .starting_at(Some(untracked(chosen)))
                    .element_ref(&rows)
                    .estimated_item_size(move || size.px(ui_kit::TOUCH))
                    .flex_1(),
                )
        },
    )
}

fn summary(card: &Card) -> String {
    let mut parts = Vec::new();
    if let Some(rating) = card.rating_x10 {
        parts.push(format!("{:.1}", f32::from(rating) / 10.0));
    }
    if let Some(year) = card.year {
        parts.push(year.to_string());
    }
    if let Some(duration) = card.duration_secs {
        parts.push(trf("{minutes} min", &[("minutes", (duration / 60).into())]));
    }
    parts.push(card.source_name.clone());
    parts.join(" · ")
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn native_tools(store: VodStore, touch: TouchHook, size: Scale) -> View {
    view().flex_row().gap(move || size.px(12.0)).children(
        [Control::Search, Control::Sort]
            .into_iter()
            .map(move |control| {
                let focused = move || store.chrome().control == control;
                view()
                    .size(move || size.px(ui_kit::TOUCH))
                    .rounded(move || size.px(crate::theme::RADIUS))
                    .role(AccessibilityRole::Button)
                    .label(move || {
                        if control == Control::Search {
                            tr("Search").to_owned()
                        } else {
                            format!(
                                "{} · {}",
                                tr("Sort"),
                                match store.chrome().sort {
                                    Sort::Name => tr("Name"),
                                    Sort::Newest => tr("Recently added"),
                                    Sort::Year => tr("Year"),
                                    Sort::Rating => tr("Rating"),
                                }
                            )
                        }
                    })
                    .items_center()
                    .justify_center()
                    .bg(move || {
                        if focused() {
                            rgb(crate::theme::FOCUSED_CELL)
                        } else {
                            crate::tint(0, 0)
                        }
                    })
                    .on_press(move || {
                        touch.notify();
                        store.activate_control(control);
                    })
                    .child(
                        svg(if control == Control::Search {
                            ui_kit::icons::rail(RailItem::Search)
                        } else {
                            ui_kit::icons::src(ui_kit::icons::Icon::Sort)
                        })
                        .size(move || size.px(26.0))
                        .text_color(move || {
                            rgb(if focused() {
                                crate::theme::FOCUSED_TEXT
                            } else {
                                crate::theme::LIST_TEXT
                            })
                        }),
                    )
            }),
    )
}

pub(super) fn hero_summary(store: VodStore) -> String {
    hero_metadata(&store.hero())
}

pub(super) fn hero_metadata(hero: &crate::stores::vod::VodHeroView) -> String {
    let mut line = hero.card.as_ref().map(summary).unwrap_or_default();
    if let Some(count) = hero.seasons_count.filter(|count| *count > 0) {
        let label = if count == 1 {
            tr("1 season").to_owned()
        } else {
            trf("{count} seasons", &[("count", count.into())])
        };
        if !line.is_empty() {
            line.push_str(" · ");
        }
        line.push_str(&label);
    }
    line
}

pub(super) fn hero_info(store: VodStore, size: Scale) -> View {
    view()
        .gap(move || size.px(12.0))
        .test_id("vod-detail-info-native")
        .child(
            ui_kit::library_title(size, move || {
                store.hero().card.map(|c| c.name).unwrap_or_default()
            })
            .pr(move || size.px(130.0)),
        )
        .child(ui_kit::body(size, move || hero_summary(store)))
        .child(
            ui_kit::body(size, move || {
                store.hero().card.and_then(|c| c.plot).unwrap_or_default()
            })
            .number_of_lines(4),
        )
}

pub(super) fn hero_with_info(
    store: VodStore,
    touch: TouchHook,
    size: Scale,
    info: impl Fn(Scale) -> AnyElement + Copy + 'static,
) -> View {
    hero_with_controls(store, touch, size, BrowseCopy::default(), info)
}

fn hero_with_controls(
    store: VodStore,
    _touch: TouchHook,
    size: Scale,
    copy: BrowseCopy,
    info: impl Fn(Scale) -> AnyElement + Copy + 'static,
) -> View {
    view()
        .h(move || {
            size.px(if store.chrome().one_pane {
                32.0 + ui_kit::TOUCH
            } else {
                300.0
            })
        })
        .flex_shrink_0()
        .pt(move || size.px(30.0))
        .gap(move || size.px(12.0))
        .test_id("vod-focused-metadata")
        .child(when(
            move || store.hero().backdrop.is_some(),
            move || {
                view()
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .child(
                        image(crate::kit::content_image::vod_source(move || {
                            store.hero().backdrop
                        }))
                        .absolute()
                        .inset_0()
                        .object_fit(ResizeMode::Cover),
                    )
                    .child(view().absolute().inset_0().bg(crate::tint(0, 172)))
            },
        ))
        .child(info(size))
        .child(when(
            move || !store.chrome().has_details,
            move || {
                view()
                    .absolute()
                    .right(px(0.0))
                    .top(move || size.px(20.0))
                    .child(copy.control(
                        Part::Tools,
                        #[cfg(all(patina_embedded_ui, not(test)))]
                        view,
                        #[cfg(any(test, not(patina_embedded_ui)))]
                        move || native_tools(store, _touch, size),
                    ))
            },
        ))
}

fn hero(store: VodStore, touch: TouchHook, size: Scale, copy: BrowseCopy) -> View {
    hero_with_controls(store, touch, size, copy, move |size| {
        hero_info(store, size).into_element()
    })
}

fn poster(
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    index: impl Fn() -> usize + Copy + 'static,
    width: Signal<f32>,
) -> View {
    let card = move || store.card_at(index());
    let focused = move || {
        card().is_some_and(|c| {
            store.chrome().control == Control::Catalog
                && store.catalog().focused_key.as_ref() == Some(&c.key)
        })
    };
    view()
        .flex_1()
        .min_w(px(0.0))
        .rounded(move || size.px(crate::theme::RADIUS_LARGE))
        .overflow_hidden()
        .border(move || size.px(2.0))
        .border_color(move || {
            if focused() {
                rgb(crate::theme::LIST_TEXT)
            } else {
                crate::tint(0, 0)
            }
        })
        .role(AccessibilityRole::Button)
        .test_id("vod-title")
        .label(move || card().map(|c| card_label(&c, false)).unwrap_or_default())
        .accessibility_state(move || AccessibilityState {
            selected: card().is_some_and(|c| store.catalog().focused_key.as_ref() == Some(&c.key)),
            ..Default::default()
        })
        .on_press(move || {
            touch.notify();
            if let Some(c) = card() {
                store.select(c.key);
            }
        })
        .child(
            view()
                .h(move || px(width.get() * 1.5))
                .bg(move || rgb(kit.with_theme(|t| t.background.panel)))
                .child(
                    when(
                        move || {
                            card().is_some_and(|c| c.poster.as_ref().is_some_and(|p| !p.is_empty()))
                        },
                        move || {
                            let source = crate::kit::content_image::vod_source(move || {
                                let card = card()?;
                                Some((card.key, card.poster?))
                            });
                            image(source)
                                .absolute()
                                .inset_0()
                                .object_fit(ResizeMode::Cover)
                        },
                    )
                    .otherwise(move || {
                        view()
                            .absolute()
                            .inset_0()
                            .items_center()
                            .justify_center()
                            .child(
                                svg(ui_kit::icons::rail(
                                    if card().is_some_and(|c| c.key.kind == Kind::Series) {
                                        RailItem::Shows
                                    } else {
                                        RailItem::Movies
                                    },
                                ))
                                .size(move || size.px(40.0))
                                .text_color(ui_kit::secondary()),
                            )
                    }),
                )
                .child(when(
                    move || card().is_some_and(|c| c.rating_x10.is_some()),
                    move || {
                        ui_kit::caption(size, move || {
                            card()
                                .and_then(|c| c.rating_x10)
                                .map(|r| format!("{:.1}", f32::from(r) / 10.0))
                                .unwrap_or_default()
                        })
                        .absolute()
                        .left(move || size.px(6.0))
                        .bottom(move || size.px(6.0))
                        .px(move || size.px(4.0))
                        .rounded(move || size.px(3.0))
                        .bg(move || rgb(kit.with_theme(|t| t.accent.main)))
                        .text_color(rgb(crate::theme::LIST_TEXT))
                    },
                )),
        )
        .child(
            ui_kit::body(size, move || card().map(|c| c.name).unwrap_or_default())
                .text_color(move || {
                    rgb(if focused() {
                        crate::theme::FOCUSED_TEXT
                    } else {
                        crate::theme::LIST_TEXT
                    })
                })
                .number_of_lines(1)
                .px(move || size.px(6.0))
                .py(move || size.px(6.0))
                .bg(move || {
                    rgb(if focused() {
                        crate::theme::FOCUSED_CELL
                    } else {
                        kit.with_theme(|t| t.background.panel)
                    })
                }),
        )
}

#[cfg(feature = "mixed-screens")]
fn shelf_columns(bounds: &Bounds<Points>, size: Scale) -> usize {
    if bounds.size.width.0 < size.of(450.0) {
        2
    } else {
        3
    }
}

fn posters(
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    copy: BrowseCopy,
) -> AnyElement {
    let native = move || grid(store, kit, touch, size);
    #[cfg(feature = "mixed-screens")]
    if copy.has_renderer() {
        return when(
            move || copy.shelf_visible(),
            move || {
                view()
                    .flex_1()
                    .min_h(px(0.0))
                    .test_id("vod-poster-shelf")
                    .on_layout(move |bounds: &Bounds<Points>| {
                        store.set_columns(shelf_columns(bounds, size));
                    })
                    .child(copy.control(Part::Shelf, native))
            },
        )
        .otherwise(native)
        .into_element();
    }
    #[cfg(not(feature = "mixed-screens"))]
    let _ = copy;
    native().into_element()
}

fn grid(store: VodStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    let rows = element_ref();
    let width = signal(size.of(150.0));
    let focused_row = computed(move || {
        store
            .catalog()
            .focused_index
            .map(|at| at / store.catalog().columns)
    });
    effect(move || {
        if let Some(at) = focused_row.get() {
            rows.scroll_to_index(at as u32, percentage(0.0), px(0.0), false);
        }
    });
    view()
        .flex_1()
        .min_h(px(0.0))
        .test_id("vod-poster-grid")
        .on_layout(move |b: &Bounds<Points>| {
            let columns = ((b.size.width.0 + size.of(10.0)) / size.of(150.0))
                .floor()
                .clamp(1.0, 12.0) as usize;
            width.set(
                ((b.size.width.0 - size.of(10.0) * (columns - 1) as f32) / columns as f32
                    - size.of(4.0))
                .max(1.0),
            );
            store.set_columns(columns);
        })
        .child(
            list(
                move || store.catalog().cards_len.div_ceil(store.catalog().columns),
                move |row| {
                    view()
                        .flex_row()
                        .gap(move || size.px(10.0))
                        .pb(move || size.px(10.0))
                        .children((0..12).map(move |column| {
                            when(
                                move || column < store.catalog().columns,
                                move || {
                                    let index =
                                        move || row.index() * store.catalog().columns + column;
                                    when(
                                        move || index() < store.catalog().cards_len,
                                        move || poster(store, kit, touch, size, index, width),
                                    )
                                    .otherwise(|| view().flex_1())
                                },
                            )
                        }))
                },
            )
            .starting_at(focused_row.get_untracked())
            .element_ref(&rows)
            .estimated_item_size(move || px(width.get() * 1.5 + size.of(50.0)))
            .flex_1(),
        )
}

fn category_heading(
    store: VodStore,
    _touch: TouchHook,
    _size: Scale,
    copy: BrowseCopy,
) -> impl IntoElement {
    when(
        move || !store.chrome().one_pane,
        move || {
            copy.control(
                Part::Heading,
                #[cfg(all(patina_embedded_ui, not(test)))]
                view,
                #[cfg(any(test, not(patina_embedded_ui)))]
                move || {
                    let label = computed(move || -> SharedString {
                        let catalog = store.catalog();
                        if catalog.continue_watching {
                            tr("Continue watching").into()
                        } else {
                            catalog
                                .active_category_name
                                .map(SharedString::from)
                                .unwrap_or_else(|| all_label(store.chrome().kind).into())
                        }
                    });
                    category_control(
                        _touch,
                        _size,
                        label,
                        || false,
                        move || store.open_categories(),
                    )
                    .px(px(0.0))
                    .test_id("vod-browse-heading")
                    .child(
                        ui_kit::label(_size, move || label.get())
                            .number_of_lines(1)
                            .test_id("vod-browse-heading-native"),
                    )
                },
            )
        },
    )
}

fn search_field(store: VodStore, size: Scale) -> impl IntoElement {
    let field = element_ref();
    crate::kit::input::bind_field_focus(field, move || store.catalog().search_focused);
    when(
        move || store.catalog().search_visible,
        move || {
            ui_kit::field(size, input())
                .element_ref(&field)
                .test_id("vod-search")
                .value(move || store.catalog().search_text)
                .placeholder(tr("Search movies and series"))
                .on_change(move |text: &str| store.set_search_text(text))
                .auto_correct(false)
                .auto_capitalize(AutoCapitalize::None)
                .return_key_type(ReturnKeyType::Search)
                .on_submit(move |_: &str| store.close_search())
                .on_focus(move || store.set_control(Control::Search))
        },
    )
}

pub(super) fn screen(
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    covered: impl Fn() -> bool + Copy + 'static,
    copy: BrowseCopy,
) -> AnyElement {
    store.bind_browser_effects();
    let compact = computed(move || {
        use crate::kit::layout::Class;
        let text = size.text_factor_unit();
        Class::of(crate::kit::viewport::size().width.0, text) == Class::Compact
    });
    effect(move || {
        store.set_compact(compact.get());
    });
    let root = move || {
        view()
            .absolute()
            .inset_0()
            .pt_safe_area()
            .pb_safe_area()
            .test_id("vod-screen")
            .bg(move || rgb(kit.with_theme(|t| t.background.window)))
            .accessibility_elements_hidden(covered)
    };
    let native = move || native_body(root(), store, kit, touch, size, copy);
    #[cfg(feature = "mixed-screens")]
    if copy.has_renderer() {
        // A covered session deliberately returns a blank frame. Never interpret
        // that as a request to remount the original catalog under the modal.
        return when(
            move || !covered(),
            move || {
                when(
                    move || copy.screen_visible(),
                    move || {
                        root()
                            .on_layout(move |bounds: &Bounds<Points>| {
                                store.set_columns(shelf_columns(bounds, size));
                            })
                            .child(search_field(store, size))
                            .child(copy.control(Part::Screen, view))
                    },
                )
                .otherwise(native)
            },
        )
        .into_element();
    }
    native().into_element()
}

fn native_body(
    root: View,
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    copy: BrowseCopy,
) -> View {
    root.flex_row()
        .child(when(
            move || store.chrome().shows_navigation,
            move || {
                #[cfg(all(patina_embedded_ui, not(test)))]
                {
                    copy.control(Part::Navigation, view)
                }
                #[cfg(any(test, not(patina_embedded_ui)))]
                {
                    navigation(store, kit, touch, size, copy)
                }
            },
        ))
        .child(categories(store, touch, size, copy))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .px(move || size.px(30.0))
                .child(hero(store, touch, size, copy))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(move || size.px(10.0))
                        .child(category_heading(store, touch, size, copy))
                        .child(view().flex_1())
                        .child(ui_kit::caption(size, move || {
                            let cat = store.catalog();
                            cat.focused_index
                                .map(|at| {
                                    format!(
                                        "{} / {}{}",
                                        at + 1,
                                        cat.cards_len,
                                        if cat.has_more { "+" } else { "" }
                                    )
                                })
                                .unwrap_or_default()
                        })),
                )
                .child(search_field(store, size))
                .child(ui_kit::caption(size, move || {
                    format_status(store.chrome().status)
                }))
                .child(when(
                    move || store.chrome().can_retry,
                    move || {
                        button(
                            store,
                            kit,
                            touch,
                            size,
                            Control::Retry,
                            tr("Retry"),
                            move || store.retry(),
                        )
                        .test_id("vod-retry")
                    },
                ))
                .child(super::empty::screen(store, kit, touch, size, copy))
                .child(posters(store, kit, touch, size, copy))
                .child(when(
                    move || store.catalog().has_more,
                    move || {
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            tr("Load more"),
                            || false,
                            move || {
                                store.load_more_if_idle();
                            },
                        )
                    },
                )),
        )
}
