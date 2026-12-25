//! On-demand (Movies, Shows, Continue watching, Recently added) view layer.
//!
//! Renders [`VodStore`] projections and dispatches typed commands. Owns no
//! reactive state, no `Ui`, and no runtime or settings calls.

use iptv_core::vod::{Card, Episode, Kind, Shelf};
use iptv_presentation::vod::Control;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::{tr, trf};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::vod::{VodMessage, VodStatusFact, VodStore};

mod browse_copy;
mod browser;
#[cfg(all(test, feature = "mixed-screens"))]
pub(crate) use browse_copy::{ACTION_CYCLE_SOURCE, ACTION_OPEN_CATEGORIES, ACTION_SORT};
#[cfg(feature = "mixed-screens")]
pub(crate) use browse_copy::{BrowseModel, BrowseProjection, VodBrowseFrame};
mod empty;
#[cfg(feature = "mixed-screens")]
pub(crate) mod model;

#[cfg(feature = "mixed-screens")]
pub(super) struct DetailActionSpec {
    pub(super) id: &'static str,
    pub(super) control: Control,
    pub(super) label: String,
}

#[cfg(feature = "mixed-screens")]
pub(super) fn detail_action_specs(store: VodStore) -> Vec<DetailActionSpec> {
    let chrome = store.chrome();
    let details = store.details();
    let mut specs = Vec::with_capacity(6);
    if chrome.can_retry {
        specs.push(DetailActionSpec {
            id: "vod-retry",
            control: Control::Retry,
            label: tr("Retry").to_owned(),
        });
    }
    specs.push(DetailActionSpec {
        id: "vod-action-play",
        control: Control::Play,
        label: if details.resumes {
            tr("Resume")
        } else {
            tr("Play")
        }
        .to_owned(),
    });
    specs.push(DetailActionSpec {
        id: "vod-action-restart",
        control: Control::Restart,
        label: tr("Play from beginning").to_owned(),
    });
    if details.has_next_episode {
        specs.push(DetailActionSpec {
            id: "vod-action-next",
            control: Control::Next,
            label: tr("Next episode").to_owned(),
        });
    }
    if details.has_trailer {
        specs.push(DetailActionSpec {
            id: "vod-action-trailer",
            control: Control::Trailer,
            label: tr("Trailer").to_owned(),
        });
    }
    specs.push(DetailActionSpec {
        id: "vod-action-block",
        control: Control::Block,
        label: if details.is_blocked {
            tr("Unblock content")
        } else {
            tr("Block content")
        }
        .to_owned(),
    });
    if details.is_series {
        specs.push(DetailActionSpec {
            id: "vod-season",
            control: Control::Seasons,
            label: format!("{} {}", tr("Season"), details.season),
        });
    }
    specs
}

#[cfg(feature = "mixed-screens")]
pub(super) fn apply_detail_action(store: VodStore, control: Control) -> bool {
    match control {
        Control::Retry => {
            if !store.chrome().can_retry {
                return false;
            }
            store.set_control(Control::Retry);
            store.retry();
            true
        }
        Control::Play => {
            store.set_control(Control::Play);
            store.play(false);
            true
        }
        Control::Restart => {
            store.set_control(Control::Restart);
            store.play(true);
            true
        }
        Control::Next => {
            if !store.details().has_next_episode {
                return false;
            }
            store.set_control(Control::Next);
            store.next_episode();
            true
        }
        Control::Trailer => {
            if !store.details().has_trailer {
                return false;
            }
            store.set_control(Control::Trailer);
            store.activate_control(Control::Trailer);
            true
        }
        Control::Seasons => {
            store.activate_control(Control::Seasons);
            true
        }
        Control::Block => {
            store.set_control(Control::Block);
            store.toggle_block();
            true
        }
        _ => false,
    }
}

fn format_message(message: VodMessage) -> &'static str {
    match message {
        VodMessage::EmbySignIn => {
            tr("Emby sign-in expired. Edit the source and enter your password again.")
        }
        VodMessage::EmbyUnreachable => {
            tr("Cannot reach the Emby server. Check the connection and try again.")
        }
        VodMessage::LoadFailed => tr("On-demand library could not be loaded"),
        VodMessage::DetailsUnavailable => {
            tr("Details unavailable; refresh the playlist and try again")
        }
        VodMessage::PlaybackUnavailable => {
            tr("Playback unavailable; refresh the playlist and try again")
        }
        VodMessage::CapacityFull => tr(
            "No provider connection available while recording; stop a recording or check Streams at once",
        ),
        VodMessage::ReadyForNext => tr("Ready for the next episode"),
        VodMessage::TrailerUnavailable => tr("No app on this device can open the trailer link."),
    }
}

fn format_status(fact: VodStatusFact) -> String {
    match fact {
        VodStatusFact::Error(msg) => format_message(msg).to_owned(),
        VodStatusFact::Loading => tr("Loading…").to_owned(),
        VodStatusFact::Notice(msg) => format_message(msg).to_owned(),
        // Importing and Failed read the same for movies and shows.
        VodStatusFact::Missing(state) => empty::message(Some(state), Kind::Movie),
        VodStatusFact::Idle => String::new(),
    }
}

#[cfg(feature = "mixed-screens")]
fn status_kind(fact: VodStatusFact) -> &'static str {
    match fact {
        VodStatusFact::Error(_) => "error",
        VodStatusFact::Loading => "loading",
        VodStatusFact::Notice(_) | VodStatusFact::Missing(_) => "notice",
        VodStatusFact::Idle => "",
    }
}

pub(super) fn button(
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    control: Control,
    label: impl IntoReactive<SharedString>,
    callback: impl Fn() + 'static,
) -> View {
    ui_kit::button_kit(
        kit,
        touch,
        size,
        label,
        move || store.chrome().control == control,
        move || {
            store.set_control(control);
            callback();
        },
    )
    .accessibility_state(move || AccessibilityState {
        selected: store.chrome().control == control,
        ..Default::default()
    })
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Movie => tr("Film"),
        Kind::Series | Kind::Episode => tr("TV series"),
    }
}

pub(super) fn card_label(card: &Card, kind: bool) -> String {
    format!(
        "{}{}{} · {}{}",
        card.name,
        if kind {
            format!(" · {}", kind_name(card.key.kind))
        } else {
            String::new()
        },
        card.year.map(|y| format!(" · {y}")).unwrap_or_default(),
        card.source_name,
        match card.progress.resume_ms() {
            0 if card.progress.completed => format!(" · {}", tr("Watched")),
            0 => String::new(),
            1..60_000 => format!(" · {}", tr("Resume")),
            ms => trf(
                " · Resume at {minutes} min",
                &[("minutes", (ms / 60_000).into())],
            ),
        }
    )
}

fn card_row(
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    at: Position,
) -> impl IntoElement {
    let card = move || store.card_at(at.index());
    let mixed = move || store.chrome().is_shelf;
    ui_kit::button_kit(
        kit,
        touch,
        size,
        move || {
            card()
                .as_ref()
                .map(|c| card_label(c, mixed()))
                .unwrap_or_default()
        },
        move || {
            card().is_some_and(|c| {
                store.chrome().control == Control::Catalog
                    && store.catalog().focused_key.as_ref() == Some(&c.key)
            })
        },
        move || {
            if let Some(card) = card() {
                store.select(card.key);
            }
        },
    )
    .test_id("vod-title")
    .accessibility_state(move || AccessibilityState {
        selected: card().is_some_and(|c| store.catalog().focused_key.as_ref() == Some(&c.key)),
        ..Default::default()
    })
}

pub(super) trait StartingAt {
    fn starting_at(self, at: Option<usize>) -> Self;
}

impl StartingAt for List {
    fn starting_at(self, at: Option<usize>) -> Self {
        match at {
            Some(at) => self.initial_scroll_index(at),
            None => self,
        }
    }
}

fn shelf_catalog(store: VodStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    let rows = element_ref();
    effect(move || {
        if let Some(at) = store.catalog().focused_index {
            rows.scroll_to_index(at as u32, percentage(0.5), px(0.0), false);
        }
    });
    let empty = when(
        move || store.chrome().show_empty,
        move || {
            ui_kit::body(size, move || {
                if store.chrome().shelf == Some(Shelf::ContinueWatching) {
                    tr("Nothing to continue yet. Titles you start on any playlist appear here.")
                } else {
                    tr(
                        "No titles found. Enable movie and series imports in playlist settings, then refresh your playlist.",
                    )
                }
            })
        },
    );
    let titles = list(
        move || store.catalog().cards_len,
        move |at| card_row(store, kit, touch, size, at),
    )
    .starting_at(store.focused_index_untracked())
    .element_ref(&rows)
    .flex_1();
    let more = when(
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
    );
    let previous = when(
        move || store.catalog().has_previous && !store.chrome().has_details,
        move || {
            ui_kit::button_kit(
                kit,
                touch,
                size,
                tr("Load previous"),
                || false,
                move || {
                    store.load_previous_if_idle();
                },
            )
            .test_id("vod-previous")
        },
    );
    view()
        .flex_1()
        .gap(move || size.px(8.0))
        .child(empty)
        .child(previous)
        .child(titles)
        .child(more)
}

fn episode_label(ep: &Episode) -> String {
    let watched = if ep.progress.completed {
        format!(" · {}", tr("Watched"))
    } else {
        String::new()
    };
    format!("{} · {}{watched}", ep.number, ep.title)
}

fn episode_row(
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    at: Position,
) -> impl IntoElement {
    // A virtual cell can move. Rebuild its label and callback together so an
    // earlier tap always carries the identity shown when it was rendered.
    let row = computed(move || store.episode_at(at.index()));
    dynamic(move || {
        row.get().map(|rendered| {
            let key = rendered.episode.key.clone();
            let selected =
                computed(move || store.details().selected_episode.as_ref() == Some(&key));
            let label = episode_label(&rendered.episode);
            ui_kit::button_kit(
                kit,
                touch,
                size,
                label,
                move || selected.get(),
                move || store.select_and_play_episode(&rendered),
            )
            .w(move || size.px(300.0))
            .min_h(move || size.px(180.0))
            .mr(move || size.px(12.0))
            .justify_end()
            .test_id("vod-episode")
            .accessibility_state(move || AccessibilityState {
                selected: selected.get(),
                ..Default::default()
            })
        })
    })
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn native_season_control(store: VodStore, kit: Kit, touch: TouchHook, size: Scale) -> View {
    button(
        store,
        kit,
        touch,
        size,
        Control::Seasons,
        move || format!("{} {}", tr("Season"), store.details().season),
        move || store.activate_control(Control::Seasons),
    )
}

fn episodes(
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    season: AnyElement,
) -> impl IntoElement {
    let rows = element_ref();
    let chosen = move || store.details().chosen_episode_index;
    effect(move || {
        if let Some(at) = chosen() {
            rows.scroll_to_index(at as u32, percentage(0.5), px(0.0), false);
        }
    });
    let empty = when(
        move || store.details().episodes_empty,
        move || {
            ui_kit::body(
                size,
                tr("This playlist does not provide playable episodes for this series."),
            )
        },
    );
    let list = list(
        move || store.details().season_episodes_len,
        move |at| episode_row(store, kit, touch, size, at),
    )
    .starting_at(untracked(chosen))
    .element_ref(&rows)
    .horizontal()
    .estimated_item_size(move || size.px(312.0))
    .flex_1();
    view()
        .flex_1()
        .gap(move || size.px(8.0))
        .child(season)
        .child(empty)
        .child(list)
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn native_detail_actions(store: VodStore, kit: Kit, touch: TouchHook, size: Scale) -> View {
    let play_button = button(
        store,
        kit,
        touch,
        size,
        Control::Play,
        move || {
            if store.details().resumes {
                tr("Resume")
            } else {
                tr("Play")
            }
        },
        move || store.play(false),
    );
    let restart = button(
        store,
        kit,
        touch,
        size,
        Control::Restart,
        tr("Play from beginning"),
        move || store.play(true),
    );
    let next = when(
        move || store.details().has_next_episode,
        move || {
            button(
                store,
                kit,
                touch,
                size,
                Control::Next,
                tr("Next episode"),
                move || store.next_episode(),
            )
        },
    );
    let trailer = when(
        move || store.details().has_trailer,
        move || {
            button(
                store,
                kit,
                touch,
                size,
                Control::Trailer,
                tr("Trailer"),
                move || store.activate_control(Control::Trailer),
            )
        },
    );
    view()
        .flex_row()
        .flex_wrap()
        .gap(move || size.px(12.0))
        .test_id("vod-detail-actions-native")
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
        .child(play_button)
        .child(restart)
        .child(next)
        .child(trailer)
        .child(button(
            store,
            kit,
            touch,
            size,
            Control::Block,
            move || {
                if store.details().is_blocked {
                    tr("Unblock content")
                } else {
                    tr("Block content")
                }
            },
            move || store.toggle_block(),
        ))
}

fn details(
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    detail_info: impl Fn(Scale) -> AnyElement + Copy + 'static,
    season_control: impl Fn() -> AnyElement + Copy + 'static,
    #[cfg(any(test, not(patina_embedded_ui)))] tsx_detail_active: bool,
) -> impl IntoElement {
    let page = ui_kit::FocusScroll::new();
    let seasons = when(
        move || store.details().is_series,
        move || {
            page.control(
                view().h(move || size.px(260.0)).child(episodes(
                    store,
                    kit,
                    touch,
                    size,
                    season_control(),
                )),
                move || matches!(store.chrome().control, Control::Seasons | Control::Episodes),
            )
        },
    );
    let body = view()
        .min_h(move || px(crate::kit::viewport::size().height.0 * 0.9))
        .gap(move || size.px(12.0))
        .child(
            browser::hero_with_info(store, touch, size, detail_info)
                .h(move || px(crate::kit::viewport::size().height.0 * 0.75)),
        );
    #[cfg(any(test, not(patina_embedded_ui)))]
    let body = body.child(when(
        move || !tsx_detail_active,
        move || {
            page.control(native_detail_actions(store, kit, touch, size), move || {
                matches!(
                    store.chrome().control,
                    Control::Retry
                        | Control::Play
                        | Control::Restart
                        | Control::Next
                        | Control::Trailer
                        | Control::Block
                )
            })
        },
    ));
    page.view().flex_1().child(body.child(seasons))
}

fn detail_screen(
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    covered: impl Fn() -> bool + Copy + 'static,
    detail_content: impl Fn(Scale) -> AnyElement + Copy + 'static,
) -> View {
    view()
        .absolute()
        .inset_0()
        .pt_safe_area()
        .pb_safe_area()
        .px(move || size.px(30.0))
        .pb(move || size.px(24.0))
        .bg(move || rgb(kit.with_theme(|t| t.background.window)))
        .test_id("vod-screen")
        .accessibility_elements_hidden(covered)
        .child(when(
            move || kit.back_controls(),
            move || {
                ui_kit::corner_page_back(size, move || {
                    touch.notify();
                    store.back();
                })
                .mt(move || size.px(16.0))
                .mb(move || size.px(8.0))
                .ml(move || size.px(20.0 - 30.0))
            },
        ))
        .child(detail_content(size))
        .child(ui_kit::body(size, move || {
            format_status(store.chrome().status)
        }))
}

fn library_screen(
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    covered: impl Fn() -> bool + Copy + 'static,
    detail_content: impl Fn(Scale) -> AnyElement + Copy + 'static,
) -> View {
    let header = ui_kit::header_kit(
        kit,
        touch,
        size,
        move || match store.chrome().shelf {
            Some(Shelf::ContinueWatching) => tr("Continue watching"),
            Some(Shelf::RecentlyAdded) => tr("Recently added"),
            None if store.chrome().kind == Kind::Series => tr("Shows"),
            None => tr("Movies"),
        },
        move || store.close(),
    );
    let hint = ui_kit::caption(size, move || match store.chrome().shelf {
        Some(_) if store.chrome().has_details => tr(
            "Choose a title, then play or resume. Left/Right changes controls; Up/Down browses titles and episodes.",
        ),
        Some(Shelf::ContinueWatching) => tr(
            "Titles you have started on any playlist, most recent first. Choose one to resume it.",
        ),
        Some(Shelf::RecentlyAdded) => tr(
            "Newest titles from every playlist first, by the date each playlist added them; titles without a date follow by name.",
        ),
        None => tr(
            "Choose a title, then play or resume. Left/Right changes controls; Up/Down browses titles and episodes.",
        ),
    });
    let retry_button = when(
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
    );
    let error = ui_kit::body(size, move || {
        store
            .chrome()
            .error
            .map(|e| format_message(e).to_owned())
            .unwrap_or_default()
    });
    let notice = ui_kit::caption(size, move || {
        store
            .chrome()
            .notice
            .map(|e| format_message(e).to_owned())
            .unwrap_or_default()
    });
    let busy = ui_kit::caption(size, move || {
        if store.chrome().busy {
            tr("Loading…")
        } else {
            ""
        }
    });
    let content = when(
        move || store.chrome().has_details,
        move || detail_content(size),
    )
    .otherwise(move || shelf_catalog(store, kit, touch, size));
    ui_kit::screen_kit(kit, size)
        .test_id("vod-screen")
        .accessibility_elements_hidden(covered)
        .child(header)
        .child(hint)
        .child(error)
        .child(retry_button)
        .child(notice)
        .child(busy)
        .child(content)
}

/// The details page: its content inside the native screen, and what replaces
/// that whole screen while `full` holds.
struct DetailPage<C, F> {
    content: C,
    full: Option<(Memo<bool>, F)>,
}

fn full_detail_screen(
    kit: Kit,
    covered: impl Fn() -> bool + Copy + 'static,
    content: AnyElement,
) -> View {
    view()
        .absolute()
        .inset_0()
        .pt_safe_area()
        .pb_safe_area()
        .bg(move || rgb(kit.with_theme(|t| t.background.window)))
        .test_id("vod-screen")
        .accessibility_elements_hidden(covered)
        .child(view().flex_1().child(content))
}

fn layer_with_details(
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
    DetailPage {
        content: detail_content,
        full: full_detail,
    }: DetailPage<
        impl Fn(Scale) -> AnyElement + Copy + 'static,
        impl Fn(Scale) -> AnyElement + Copy + 'static,
    >,
    browse_renderer: Option<Prop<Option<Renderer<browse_copy::VodBrowseFrame>>>>,
    bind_browse: Option<
        impl Fn(Scale, Memo<bool>) -> Memo<browse_copy::VodBrowseFrame> + Copy + 'static,
    >,
) -> impl IntoElement {
    let size = Scale::new();
    let covered_memo = computed(covered);
    when(
        move || store.is_open(),
        move || {
            when(
                move || store.chrome().in_browser,
                move || {
                    let screen =
                        move |copy| browser::screen(store, kit, touch, size, covered, copy);
                    when(
                        move || browse_renderer.is_some_and(|r| r.get().is_some()),
                        move || {
                            let controls = bind_browse.map(|bind| bind(size, covered_memo));
                            screen(browse_copy::BrowseCopy::new(browse_renderer, controls))
                        },
                    )
                    .otherwise(move || {
                        #[cfg(all(patina_embedded_ui, not(test)))]
                        {
                            crate::kit::missing_renderer(covered)
                        }
                        #[cfg(any(test, not(patina_embedded_ui)))]
                        {
                            screen(browse_copy::BrowseCopy::new(None, None))
                        }
                    })
                },
            )
            .otherwise(move || {
                when(
                    move || full_detail.is_some_and(|(active, _)| active.get()),
                    move || {
                        full_detail
                            .map(|(_, content)| full_detail_screen(kit, covered, content(size)))
                    },
                )
                .otherwise(move || {
                    when(
                        move || store.chrome().has_details,
                        move || detail_screen(store, kit, touch, size, covered, detail_content),
                    )
                    .otherwise(move || {
                        library_screen(store, kit, touch, size, covered, detail_content)
                    })
                })
            })
        },
    )
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn native_details(store: VodStore, kit: Kit, touch: TouchHook, size: Scale) -> AnyElement {
    details(
        store,
        kit,
        touch,
        size,
        move |size| browser::hero_info(store, size).into_element(),
        move || native_season_control(store, kit, touch, size).into_element(),
        false,
    )
    .into_element()
}

#[cfg(any(not(feature = "mixed-screens"), feature = "test-support"))]
pub(crate) fn layer(
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    layer_with_details(
        store,
        kit,
        touch,
        covered,
        DetailPage {
            content: move |size| native_details(store, kit, touch, size),
            full: None::<(Memo<bool>, fn(Scale) -> AnyElement)>,
        },
        None,
        None::<fn(Scale, Memo<bool>) -> Memo<browse_copy::VodBrowseFrame>>,
    )
}

#[cfg(feature = "mixed-screens")]
pub(crate) type VodDetailRenderer = Prop<Option<Renderer<model::VodFrame>>>;

#[cfg(feature = "mixed-screens")]
pub(crate) struct VodRenderers {
    pub(crate) custom_surface: fn(Kind, bool) -> bool,
    /// Whether the page that draws the whole library scrolls its posters.
    pub(crate) posters: bool,
    pub(crate) detail: Option<VodDetailRenderer>,
    pub(crate) browse: Option<Prop<Option<Renderer<browse_copy::VodBrowseFrame>>>>,
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_layer(
    VodRenderers {
        detail: render,
        browse: browse_renderer,
        custom_surface,
        posters,
    }: VodRenderers,
    bind: impl Fn(model::Model) -> Memo<model::VodFrame> + Copy + 'static,
    bind_browse: impl Fn(browse_copy::BrowseModel) -> Memo<browse_copy::VodBrowseFrame> + Copy + 'static,
    store: VodStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    // The open title decides, not the list it came from: a mixed shelf such as
    // Continue watching opens both movies and shows.
    let full = render.map(|render| {
        let active = computed(move || {
            render.get().is_some()
                && store.is_open()
                && store.chrome().has_details
                && custom_surface(
                    if store.details().is_series {
                        Kind::Series
                    } else {
                        Kind::Movie
                    },
                    true,
                )
        });
        (active, move |size: Scale| {
            let frame =
                bind(model::Model::mount(store, kit, size, computed(covered)).with_full_screen());
            dynamic(move || {
                let render = render.get()?;
                let frame = frame.get();
                frame.visible.then(|| {
                    let key = format!("vod-detail-full:{}:{}", frame.surface, frame.mount);
                    render.render(key, frame).absolute().inset_0()
                })
            })
            .into_element()
        })
    });
    let content = move |size: Scale| {
        let unavailable = move || {
            #[cfg(all(patina_embedded_ui, not(test)))]
            {
                crate::kit::missing_renderer(covered)
            }
            #[cfg(any(test, not(patina_embedded_ui)))]
            {
                native_details(store, kit, touch, size)
            }
        };
        let Some(render) = render else {
            return unavailable();
        };
        when(
            move || render.get().is_some(),
            move || {
                let frame = bind(model::Model::mount(store, kit, size, computed(covered)));
                let part = move |season_only: bool| {
                    dynamic(move || {
                        let render = render.get()?;
                        let mut frame = frame.get();
                        if !frame.visible {
                            return None;
                        }
                        frame.season_only = season_only;
                        let key =
                            format!("vod-detail:{}:{}:{season_only}", frame.surface, frame.mount);
                        Some(render.render(key, frame).w(percentage(1.0)))
                    })
                    .into_element()
                };
                details(
                    store,
                    kit,
                    touch,
                    size,
                    move |_| part(false),
                    move || part(true),
                    #[cfg(any(test, not(patina_embedded_ui)))]
                    true,
                )
            },
        )
        .otherwise(unavailable)
        .into_element()
    };
    layer_with_details(
        store,
        kit,
        touch,
        covered,
        DetailPage { content, full },
        browse_renderer,
        Some(move |size, covered_memo| {
            let shelf = computed(move || {
                if !browse_renderer.is_some_and(|renderer| renderer.get().is_some()) {
                    return false;
                }
                custom_surface(store.chrome().kind, false)
            });
            let full = computed(move || {
                if !browse_renderer.is_some_and(|renderer| renderer.get().is_some()) {
                    return false;
                }
                custom_surface(store.chrome().kind, true)
            });
            bind_browse(
                browse_copy::BrowseModel::mount(store, kit, size, covered_memo)
                    .with_shelf(shelf)
                    .with_full_screen(full)
                    .with_posters(computed(move || {
                        posters && crate::shell::mixed::custom_surface("full-posters")
                    })),
            )
        }),
    )
    .into_element()
}

#[cfg(all(test, feature = "mixed-pilot"))]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::task::{Context, Waker};

    use iptv_core::vod::{Card, Key, Kind, Progress};
    use iptv_presentation::vod::SourceVod;
    use nsh_core::prelude::*;

    use super::{layer, mixed_layer, model};
    use crate::kit::facts::{InputFacts, Kit, ThemeFacts, TouchHook};
    use crate::stores::fakes::vod::{FakeVodPort, FakeVodState};
    use crate::stores::ports::{BoxFuture, TaskPort};
    use crate::stores::vod::{VodHooks, VodStore};

    struct ReadyTasks;
    impl TaskPort for ReadyTasks {
        fn spawn(&self, mut task: BoxFuture<()>) {
            let _ = task.as_mut().poll(&mut Context::from_waker(Waker::noop()));
        }
    }

    fn test_card(id: &str, name: &str, plot: &str) -> Card {
        Card {
            key: Key {
                source: 1,
                kind: Kind::Movie,
                id: id.into(),
            },
            name: name.into(),
            source_name: "Synthetic".into(),
            year: Some(2025),
            rating_x10: Some(82),
            duration_secs: Some(5_400),
            poster: None,
            plot: Some(plot.into()),
            categories: Vec::new(),
            progress: Progress::default(),
        }
    }

    #[test]
    fn card_labels_avoid_zero_minutes_for_short_resume_points() {
        crate::kit::i18n::in_language("en", || {
            let mut card = test_card("film", "Voyage", "");
            for (ms, ended, suffix) in [
                (4_999, false, ""),
                (5_000, false, " · Resume"),
                (59_999, false, " · Resume"),
                (60_000, false, " · Resume at 1 min"),
                (59_999, true, " · Watched"),
            ] {
                card.progress = Progress::observed(ms, None, ended);
                assert_eq!(
                    super::card_label(&card, true),
                    format!("Voyage · Film · 2025 · Synthetic{suffix}"),
                    "position {ms} ms, ended {ended}"
                );
            }
        });
    }

    fn make_store(cards: Vec<Card>) -> VodStore {
        let state = Rc::new(std::cell::RefCell::new(FakeVodState {
            cards,
            ..Default::default()
        }));
        let store = VodStore::new(
            0,
            FakeVodPort(state),
            ReadyTasks,
            VodHooks {
                source_vods: Rc::new(|_| {
                    vec![SourceVod {
                        source: 1,
                        eligible: true,
                        imports_enabled: true,
                        has_titles: true,
                        ..Default::default()
                    }]
                }),
                ..Default::default()
            },
        );
        store.open(Kind::Movie);
        if let Some(card) = store.card_at(0) {
            store.select(card.key);
        }
        store
    }

    #[derive(Clone, PartialEq, Props)]
    struct FallbackProps {
        use_mixed_none: bool,
    }

    fn test_kit() -> Kit {
        crate::kit::viewport::provide(Size::new(px(1280.0), px(800.0)));
        Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
        )
    }

    #[component]
    fn FallbackHost(props: FallbackProps) -> impl IntoElement {
        let kit = test_kit();
        let touch = TouchHook::new(|| {});
        let store = make_store(vec![test_card(
            "m-default",
            "Native Horizon",
            "Fallback plot text.",
        )]);
        if props.use_mixed_none {
            mixed_layer(
                super::VodRenderers {
                    custom_surface: |_, _| false,
                    posters: false,
                    detail: None,
                    browse: None,
                },
                |_| unreachable!(),
                |_| computed(super::VodBrowseFrame::default),
                store,
                kit,
                touch,
                || false,
            )
            .into_element()
        } else {
            layer(store, kit, touch, || false).into_element()
        }
    }

    #[test]
    fn default_layer_and_missing_slot_fallback_render_native_detail_info() {
        for use_mixed_none in [false, true] {
            let root = nsh_core::element::Root::new::<FallbackHost>(move || FallbackProps {
                use_mixed_none,
            });
            let mut app = crate::test_support::headless::Headless::start_controlled(
                nsh_engine::EngineConfig::new(root),
            )
            .unwrap();
            app.wait_for("id:vod-detail-info-native").unwrap();
            let texts: Vec<String> = app
                .screen()
                .layout_nodes()
                .into_iter()
                .filter_map(|n| n.text.map(|t| t.text.text.to_string()))
                .collect();
            assert!(
                texts.iter().any(|t| t == "Native Horizon"),
                "native title must render (use_mixed_none={use_mixed_none}): {texts:?}"
            );
            assert!(
                texts
                    .iter()
                    .any(|t| t.contains("8.2") && t.contains("2025")),
                "native metadata must render (use_mixed_none={use_mixed_none}): {texts:?}"
            );
            assert!(
                texts.iter().any(|t| t == "Fallback plot text."),
                "native plot must render (use_mixed_none={use_mixed_none}): {texts:?}"
            );
            assert_eq!(
                app.screen().count("id:vod-pilot-detail-header").unwrap(),
                0,
                "TSX pilot header must not render in native fallback"
            );
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct MountedSlotHostProps {
        pub render_vod_detail: Prop<Option<Renderer<model::VodFrame>>>,
    }

    #[component]
    fn MountedSlotHost(props: MountedSlotHostProps) -> impl IntoElement {
        let kit = test_kit();
        let touch = TouchHook::new(|| {});
        let first = test_card("m-one", "First Voyage", "Initial synthetic plot.");
        let second = test_card("m-two", "Second Voyage", "Updated synthetic plot.");
        let second_key = second.key.clone();
        let store = make_store(vec![first, second]);
        let switched = Rc::new(Cell::new(false));
        view()
            .flex_1()
            .child(mixed_layer(
                super::VodRenderers {
                    custom_surface: |_, _| false,
                    posters: false,
                    detail: Some(props.render_vod_detail),
                    browse: None,
                },
                move |model: model::Model| crate::mixed::bind_vod(0, model, touch),
                move |model: super::BrowseModel| crate::mixed::bind_vod_browse(0, model, touch),
                store,
                kit,
                touch,
                || false,
            ))
            .child(
                view()
                    .absolute()
                    .bottom(px(10.0))
                    .right(px(10.0))
                    .w(px(120.0))
                    .h(px(40.0))
                    .test_id("test-switch-vod")
                    .role(AccessibilityRole::Button)
                    .label("Switch VOD")
                    .on_press(move || {
                        if !switched.replace(true) {
                            store.select(second_key.clone());
                        }
                    }),
            )
    }

    #[test]
    fn mounted_tsx_slot_replaces_native_info_without_second_renderer_and_updates_reactively() {
        let mut reg = Registry::ui_set("patina/desktop");
        reg.register::<MountedSlotHost>();
        let mut app_reg = crate::mixed::registry();
        for m in app_reg.module_specs() {
            let _ = m;
        }
        // Register VodPilot via the real app registry alongside our test host component.
        app_reg.register::<MountedSlotHost>();
        let js = r#"
            import { append, component, element, insert, prop } from "nsh:rt";
            import { mount, nativeModule } from "nsh";
            const { MountedSlotHost } = nativeModule("patina/desktop");
            mount(() => component(MountedSlotHost, {
                renderVodDetail(f) {
                    const slot = element("view");
                    prop(slot, "testID", "tsx-vod-detail");
                    insert(slot, () => {
                        if (!f.visible || f.seasonOnly) return null;
                        const box = element("view");
                        prop(box, "testID", "vod-pilot-detail-header");
                        const title = element("text");
                        prop(title, "testID", "vod-pilot-title");
                        insert(title, () => f.title);
                        const meta = element("text");
                        prop(meta, "testID", "vod-pilot-metadata");
                        insert(meta, () => f.metadata);
                        const plot = element("text");
                        prop(plot, "testID", "vod-pilot-plot");
                        insert(plot, () => f.plot);
                        append(box, [title, meta, plot]);
                        return box;
                    });
                    return slot;
                }
            }));
        "#;
        let bundle = nsh_engine::Bundle::source(js.to_string());
        let mut config = nsh_engine::EngineConfig::new(bundle);
        config.ui_sets.push(app_reg);
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();

        app.wait_for("id:vod-pilot-detail-header").unwrap();
        assert_eq!(
            app.screen().count("id:vod-detail-info-native").unwrap(),
            0,
            "native detail info must not render alongside mounted TSX slot"
        );
        assert_eq!(
            app.screen().count("id:vod-detail-actions-native").unwrap(),
            0,
            "native detail actions must not render alongside mounted TSX slot"
        );
        let text_of = |app: &crate::test_support::headless::Headless, id: &str| {
            app.screen()
                .layout_nodes()
                .into_iter()
                .find(|n| n.test_id.as_deref() == Some(id))
                .and_then(|n| n.text)
                .map(|t| t.text.text.to_string())
        };
        assert_eq!(
            text_of(&app, "vod-pilot-title").as_deref(),
            Some("First Voyage")
        );
        assert_eq!(
            text_of(&app, "vod-pilot-plot").as_deref(),
            Some("Initial synthetic plot.")
        );

        // Trigger a live Rust store update and confirm the mounted TSX slot reflects it.
        app.press("id:test-switch-vod").unwrap();
        app.wait_for("text:Second Voyage").unwrap();
        assert_eq!(
            app.screen().count("id:vod-detail-info-native").unwrap(),
            0,
            "native detail info must remain hidden after reactive update"
        );
        assert_eq!(
            text_of(&app, "vod-pilot-title").as_deref(),
            Some("Second Voyage")
        );
        assert_eq!(
            text_of(&app, "vod-pilot-plot").as_deref(),
            Some("Updated synthetic plot.")
        );
    }

    /// Whether the test's renderer asks for the whole movie page.
    struct FullMovies(Signal<bool>);
    impl Default for FullMovies {
        fn default() -> Self {
            Self(signal(true))
        }
    }

    fn full_movies(kind: Kind, full: bool) -> bool {
        let requested = global::<FullMovies>().with_untracked(|state| state.0);
        full && kind == Kind::Movie && requested.get()
    }

    #[component]
    fn FullDetailHost(props: MountedSlotHostProps) -> impl IntoElement {
        let kit = test_kit();
        let touch = TouchHook::new(|| {});
        let store = make_store(vec![test_card("m-one", "First Voyage", "Synthetic plot.")]);
        let requested = global::<FullMovies>().with_untracked(|state| state.0);
        view()
            .flex_1()
            .child(mixed_layer(
                super::VodRenderers {
                    custom_surface: full_movies,
                    posters: false,
                    detail: Some(props.render_vod_detail),
                    browse: None,
                },
                move |model: model::Model| crate::mixed::bind_vod(0, model, touch),
                move |model: super::BrowseModel| crate::mixed::bind_vod_browse(0, model, touch),
                store,
                kit,
                touch,
                || false,
            ))
            .child(
                view()
                    .absolute()
                    .bottom(px(10.0))
                    .right(px(10.0))
                    .w(px(120.0))
                    .h(px(40.0))
                    .test_id("test-withdraw-full")
                    .role(AccessibilityRole::Button)
                    .label("Withdraw")
                    .on_press(move || requested.set(!requested.get_untracked())),
            )
    }

    #[test]
    fn a_full_screen_renderer_replaces_the_page_and_its_withdrawal_restores_it() {
        let mut registry = crate::mixed::registry();
        registry.register::<FullDetailHost>();
        let bundle = nsh_engine::Bundle::source(
            r#"
            import { component, element, insert, prop } from "nsh:rt";
            import { mount, nativeModule } from "nsh";
            const { FullDetailHost } = nativeModule("patina/desktop");
            mount(() => component(FullDetailHost, {
                renderVodDetail(f) {
                    const label = element("text");
                    prop(label, "testID", f.fullScreen ? "custom-page" : "ordinary-part");
                    insert(label, () => f.title);
                    return label;
                }
            }));
        "#
            .to_string(),
        );
        let mut config = nsh_engine::EngineConfig::new(bundle);
        config.ui_sets.push(registry);
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        let hero = "id:vod-focused-metadata";

        app.wait_for("id:custom-page").unwrap();
        assert_eq!(app.screen().count(hero).unwrap(), 0, "no native page");
        assert_eq!(app.screen().count("id:ordinary-part").unwrap(), 0);

        app.press("id:test-withdraw-full").unwrap();
        app.wait_for("id:ordinary-part").unwrap();
        assert_eq!(app.screen().count("id:custom-page").unwrap(), 0);
        assert_eq!(app.screen().count(hero).unwrap(), 1, "native page is back");

        app.press("id:test-withdraw-full").unwrap();
        app.wait_for("id:custom-page").unwrap();
        assert_eq!(app.screen().count(hero).unwrap(), 0);
    }

    /// A 30-episode series page that counts what the native transport accepts.
    #[component]
    fn SeriesDispatchHost(props: MountedSlotHostProps) -> impl IntoElement {
        let kit = test_kit();
        let touches = signal(0);
        let blocks = signal(0);
        let touch = TouchHook::new(move || touches.update(|count| *count += 1));
        let mut item = test_card("series", "Generated series", "Synthetic plot.");
        item.key.kind = Kind::Series;
        let episodes: Vec<_> = (1..=30)
            .map(|number| iptv_core::vod::Episode {
                key: Key {
                    source: 1,
                    kind: Kind::Episode,
                    id: format!("episode-{number}"),
                },
                season: 1,
                number,
                title: format!("Generated episode {number}"),
                plot: None,
                duration_secs: None,
                progress: Progress::default(),
            })
            .collect();
        let first = episodes[0].key.clone();
        let store = VodStore::new(
            0,
            FakeVodPort(Rc::new(std::cell::RefCell::new(FakeVodState::default()))),
            ReadyTasks,
            VodHooks {
                block_parental: Rc::new(move |_, _| blocks.update(|count| *count += 1)),
                ..Default::default()
            },
        );
        store.open(Kind::Series);
        store.return_from_player(
            iptv_core::vod::Details {
                item,
                incarnation: "synthetic".into(),
                backdrop: None,
                trailer: None,
                episodes,
                resume_episode: None,
            },
            &first,
            false,
        );
        view()
            .flex_1()
            .child(mixed_layer(
                super::VodRenderers {
                    custom_surface: |kind, full| full && kind == Kind::Series,
                    posters: false,
                    detail: Some(props.render_vod_detail),
                    browse: None,
                },
                move |model: model::Model| crate::mixed::bind_vod(0, model, touch),
                move |model: super::BrowseModel| crate::mixed::bind_vod_browse(0, model, touch),
                store,
                kit,
                touch,
                || false,
            ))
            // Clear of the buttons under test.
            .child(
                view()
                    .absolute()
                    .bottom(px(10.0))
                    .right(px(10.0))
                    .child(text(move || {
                        format!(
                            "blocks:{} touches:{} episode:{}",
                            blocks.get(),
                            touches.get(),
                            store.details().chosen_episode_index.unwrap_or_default()
                        )
                    })),
            )
    }

    #[test]
    fn native_dispatch_rejects_a_repeated_or_returning_episode_page_press() {
        let mut registry = crate::mixed::registry();
        registry.register::<SeriesDispatchHost>();
        // Each press ends with Block. Commands run in order, so its count shows
        // that every earlier command of that press was accepted or rejected.
        let bundle = nsh_engine::Bundle::source(
            r#"
            import { append, component, element, insert, prop } from "nsh:rt";
            import { mount, nativeModule } from "nsh";
            const { SeriesDispatchHost, VodPilot } = nativeModule("patina/desktop");
            let latest, first;
            const send = (action) => VodPilot.send({
                surface: latest.surface, mount: latest.mount, action,
            });
            const block = () =>
                latest.actions.find((item) => item.id === "vod-action-block").action;
            const button = (id, press) => {
                const box = element("view");
                prop(box, "testID", id);
                prop(box, "style", { width: 100, height: 60 });
                prop(box, "onPress", press);
                return box;
            };
            mount(() => component(SeriesDispatchHost, {
                renderVodDetail(f) {
                    latest = f;
                    const page = element("view");
                    append(page, [
                        button("next-twice", () => {
                            latest = f;
                            first = f.nextEpisodes;
                            const last = block();
                            send(first); send(first); send(last);
                        }),
                        button("back-then-old-next", () => {
                            latest = f;
                            const previous = f.previousEpisodes, last = block();
                            send(previous); send(first); send(last);
                        }),
                    ]);
                    const title = element("text");
                    insert(title, () => `offset:${f.episodesOffset}`);
                    append(page, title);
                    return page;
                }
            }));
        "#
            .to_string(),
        );
        let mut config = nsh_engine::EngineConfig::new(bundle);
        config.ui_sets.push(registry);
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();

        app.wait_for("text:blocks:0 touches:0 episode:0").unwrap();
        app.wait_for("text:offset:0").unwrap();
        app.press("id:next-twice").unwrap();
        // An accepted repeat would make this three touches.
        app.wait_for("text:blocks:1 touches:2 episode:12").unwrap();
        app.wait_for("text:offset:12").unwrap();
        app.press("id:back-then-old-next").unwrap();
        // An accepted old press would add a touch and return to episode 12.
        app.wait_for("text:blocks:2 touches:4 episode:0").unwrap();
    }

    #[derive(Clone, PartialEq, Props)]
    struct BrowseFallbackHostProps {
        attach_renderer: bool,
    }

    #[component]
    fn BrowseFallbackHost(props: BrowseFallbackHostProps) -> impl IntoElement {
        let kit = test_kit();
        let touch = TouchHook::new(|| {});
        let store = make_store(vec![test_card("m-browse", "Browse Film", "Plot.")]);
        store.back();
        let binds = signal(0usize);
        let renderer_sig = signal(None::<Renderer<super::VodBrowseFrame>>);
        let renderer_prop = Prop::bind(move || renderer_sig.get());
        let browse_renderer = props.attach_renderer.then_some(renderer_prop);
        view()
            .flex_1()
            .child(mixed_layer(
                super::VodRenderers {
                    custom_surface: |_, _| false,
                    posters: false,
                    detail: None,
                    browse: browse_renderer,
                },
                move |model: model::Model| crate::mixed::bind_vod(0, model, touch),
                move |model: super::BrowseModel| {
                    binds.update(|n| *n += 1);
                    crate::mixed::bind_vod_browse(0, model, touch)
                },
                store,
                kit,
                touch,
                || false,
            ))
            .child(
                view()
                    .absolute()
                    .bottom(px(10.0))
                    .right(px(10.0))
                    .w(px(120.0))
                    .h(px(40.0))
                    .test_id("test-toggle-browse-renderer")
                    .role(AccessibilityRole::Button)
                    .label("Toggle browse renderer")
                    .on_press(move || {
                        if renderer_sig.get_untracked().is_some() {
                            renderer_sig.set(None);
                        } else {
                            renderer_sig.set(Some(Renderer::new(
                                |_frame: &super::VodBrowseFrame| {
                                    view().test_id("test-tsx-browse-attached").into_element()
                                },
                            )));
                        }
                    }),
            )
            .child(
                text(move || format!("browse-binds:{}", binds.get())).test_id("test-browse-binds"),
            )
    }

    #[test]
    fn browse_native_fallback_does_not_bind_session_and_renderer_reattach_rotates_mount() {
        // 1. Native fallback (browse_renderer = None): must NOT bind Sessions::<BrowseModel>.
        let root_none =
            nsh_core::element::Root::new::<BrowseFallbackHost>(|| BrowseFallbackHostProps {
                attach_renderer: false,
            });
        let mut app_none = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(root_none),
        )
        .unwrap();
        app_none.wait_for("text:browse-binds:0").unwrap();

        // 2. Reactive attach -> detach -> reattach on the same in_browser session:
        //    must stay unbound while None, bind once on attach, dispose on detach, and
        //    rebind (rotating mount) on reattach.
        let root_toggle =
            nsh_core::element::Root::new::<BrowseFallbackHost>(|| BrowseFallbackHostProps {
                attach_renderer: true,
            });
        let mut app_toggle = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(root_toggle),
        )
        .unwrap();
        app_toggle.wait_for("text:browse-binds:0").unwrap();
        app_toggle.press("id:test-toggle-browse-renderer").unwrap();
        app_toggle.wait_for("text:browse-binds:1").unwrap();
        app_toggle.press("id:test-toggle-browse-renderer").unwrap();
        app_toggle.press("id:test-toggle-browse-renderer").unwrap();
        app_toggle.wait_for("text:browse-binds:2").unwrap();
    }
}
