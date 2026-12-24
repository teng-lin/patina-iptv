//! Existing guide-source workflow's read-only coverage/candidate inspection.
//!
//! Pure view over [`GuideInspectStore`] — holds no `Ui`, no runtime/settings
//! references, no `WindowSet`, and no sibling feature imports.

#[cfg(feature = "mixed-screens")]
pub(crate) mod model;

use iptv_library::inspection::{Diagnosis, Evidence};
use iptv_presentation::library::guide_inspect::{Mode, Row};
use nsh_core::{element::input, prelude::*};

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{LIST_ITEM, LIST_SECONDARY};
#[cfg(any(test, not(patina_embedded_ui)))]
use crate::kit::guide_source::inspection_error_text;
use crate::kit::i18n::{clock_style, tr};
use crate::kit::list_rows::{self, Mark, ROW_TWO};
use crate::kit::presentation::{DisplayRow, paint};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::guide_inspect::GuideInspectStore;

fn time_label(store: GuideInspectStore, at: i64) -> String {
    let now = store.now_unix();
    iptv_presentation::clock::label(at, now, |u| store.local_offset_minutes(u), clock_style())
}

fn diagnosis(value: Diagnosis) -> &'static str {
    match value {
        Diagnosis::InputFailure => tr("Guide source failed"),
        Diagnosis::Disabled => tr("No guide data"),
        Diagnosis::UnresolvedOverride => tr("Saved guide channel is unavailable"),
        Diagnosis::Unmatched => tr("No matching guide channel"),
        Diagnosis::MissingMetadata => tr("Missing guide identity metadata"),
        Diagnosis::Ambiguous => tr("Several guide channels match"),
        Diagnosis::Empty => tr("No programs in this interval"),
        Diagnosis::Stale => tr("Guide data is out of date"),
        Diagnosis::Partial => tr("Partial program coverage"),
        Diagnosis::SuspiciousTiming => tr("Check program times"),
        Diagnosis::Covered => tr("Program coverage available"),
    }
}

fn evidence(value: Evidence) -> &'static str {
    match value {
        Evidence::Manual => tr("Current"),
        Evidence::ExactId => tr("Exact guide id"),
        Evidence::CaseInsensitiveId => tr("Guide id differs in case"),
        Evidence::NormalizedName => tr("Similar channel name"),
        Evidence::Alternative => tr("Alternative guide channel"),
    }
}

fn title(store: GuideInspectStore, row: &Row) -> String {
    match row {
        Row::Channel(key) => store
            .read_screen(|s| {
                s.audit
                    .iter()
                    .find(|r| r.channel.key == *key)
                    .map(|r| r.channel.name.clone())
            })
            .flatten()
            .unwrap_or_default(),
        Row::Candidate(key) => store
            .read_screen(|s| {
                s.candidates
                    .iter()
                    .find(|c| c.key == *key)
                    .map(|c| c.name.clone().unwrap_or_else(|| key.epg_channel.clone()))
            })
            .flatten()
            .unwrap_or_default(),
        Row::UseCandidate => tr("Add this guide choice").into(),
        Row::AutomaticRepair => tr("Automatic").into(),
        Row::NoGuideRepair => tr("No guide data").into(),
        Row::ReviewRepair => tr("Review guide changes").into(),
        Row::RepairHistory => tr("Recent guide repairs").into(),
        Row::Search => tr("Search").to_owned(),
        Row::Next => tr("Next").to_owned(),
        Row::NewLink => tr("Inspect a guide link").to_owned(),
        Row::ReuseInspected => tr("Reuse inspected guide").into(),
        Row::InspectLink => tr("Inspect guide coverage").to_owned(),
        Row::Back => tr("Back").to_owned(),
    }
}

fn detail(store: GuideInspectStore, row: &Row) -> String {
    match row {
        Row::Channel(key) => store
            .read_screen(|s| {
                s.audit.iter().find(|r| r.channel.key == *key).map(|r| {
                    format!(
                        "{} · {} / {}",
                        diagnosis(r.diagnosis),
                        r.covered_seconds,
                        s.window.to - s.window.from
                    )
                })
            })
            .flatten()
            .unwrap_or_default(),
        Row::Candidate(key) => store
            .read_screen(|s| {
                s.candidates.iter().find(|c| c.key == *key).map(|c| {
                    let evidence = c
                        .evidence
                        .iter()
                        .map(|e| evidence(*e))
                        .collect::<Vec<_>>()
                        .join(" · ");
                    format!(
                        "{} · {} · {}",
                        key.epg_channel,
                        c.names.join(" / "),
                        evidence
                    )
                })
            })
            .flatten()
            .unwrap_or_default(),
        _ => String::new(),
    }
}

fn interactive_body(
    store: GuideInspectStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    let rows = element_ref();
    let focused = computed(move || store.focused_index());
    effect(move || {
        if kit.keys_shown()
            && let Some(index) = focused.get()
        {
            rows.scroll_to_index(index as u32, percentage(0.5), px(0.0), false);
        }
    });
    let field = element_ref();
    crate::kit::input::bind_field_focus(field, move || store.typing());
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap(move || size.px(12.0))
        .child(when(
            move || {
                store
                    .read_screen(|s| s.mode != Mode::Samples && s.mode != Mode::Link)
                    .unwrap_or(false)
            },
            move || {
                ui_kit::field(size, input())
                    .test_id("guide-inspection-search")
                    .element_ref(&field)
                    .value(move || store.read_screen(|s| s.query.clone()).unwrap_or_default())
                    .placeholder(tr("Search"))
                    .auto_capitalize(AutoCapitalize::None)
                    .auto_correct(false)
                    .on_change(move |value: &str| store.set_query(value))
                    .on_focus(move || store.set_typing(true))
                    .on_submit(move |_: &str| store.submit_search())
            },
        ))
        .child(when(
            move || store.read_screen(|s| s.mode == Mode::Link).unwrap_or(false),
            move || {
                ui_kit::field(size, input())
                    .test_id("guide-inspection-link")
                    .element_ref(&field)
                    .value(move || store.read_screen(|s| s.link.clone()).unwrap_or_default())
                    .placeholder(tr("An XMLTV link (.xml or .xml.gz)"))
                    .auto_capitalize(AutoCapitalize::None)
                    .auto_correct(false)
                    .on_change(move |value: &str| store.set_link(value))
                    .on_submit(move |_: &str| store.inspect_link())
            },
        ))
        .child(when(
            move || {
                store
                    .read_screen(|s| s.mode == Mode::Samples)
                    .unwrap_or(false)
            },
            move || {
                list(
                    move || store.read_screen(|s| s.samples.len()).unwrap_or(0),
                    move |at| {
                        ui_kit::body(size, move || {
                            store
                                .read_screen(|s| {
                                    s.samples.get(at.index()).map(|p| {
                                        format!(
                                            "{} — {} · {}",
                                            time_label(store, p.start),
                                            time_label(store, p.stop),
                                            p.title
                                        )
                                    })
                                })
                                .flatten()
                                .unwrap_or_default()
                        })
                    },
                )
                .estimated_item_size(move || size.px(ROW_TWO))
                .flex_1()
            },
        ))
        .child(
            list(
                move || store.read_screen(|s| s.rows().len()).unwrap_or(0),
                move |at| {
                    let row = move || {
                        store
                            .read_screen(|s| s.rows().get(at.index()).cloned())
                            .flatten()
                    };
                    let mark = move || {
                        Mark::of(
                            store
                                .read_screen(|s| {
                                    s.rows().get(at.index()).is_some_and(|r| s.focus == *r)
                                })
                                .unwrap_or(false)
                                && kit.keys_shown(),
                            false,
                        )
                    };
                    // Re-evaluate the row kind when a cell is recycled. Candidate
                    // text can contain raw XMLTV IDs, and names come from providers.
                    let current = computed(row);
                    let name = move || {
                        current.with(|r| r.as_ref().map(|r| title(store, r)).unwrap_or_default())
                    };
                    let description = move || {
                        current.with(|r| r.as_ref().map(|r| detail(store, r)).unwrap_or_default())
                    };
                    let native_name =
                        move || ui_kit::label(size, name).text_color(move || mark().text());
                    let native_detail = move || {
                        ui_kit::detail(size, description).text_color(move || mark().secondary())
                    };
                    list_rows::row(size, ROW_TWO, mark)
                        .role(AccessibilityRole::Button)
                        .test_id("guide-inspection-row")
                        .label(name)
                        .accessibility_description(description)
                        .child(dynamic(move || match current.get() {
                            Some(Row::Channel(_) | Row::Candidate(_)) | None => {
                                native_name().into_element()
                            }
                            Some(action) => paint(
                                move || DisplayRow {
                                    role: "guide-inspection-action".into(),
                                    title: title(store, &action),
                                    focused: mark() == Mark::Focused,
                                    font_size: size.text_px(LIST_ITEM).0,
                                    ..Default::default()
                                },
                                native_name,
                            ),
                        }))
                        .child(dynamic(move || match current.get() {
                            Some(channel @ Row::Channel(_)) => paint(
                                move || DisplayRow {
                                    role: "guide-inspection-coverage".into(),
                                    title: detail(store, &channel),
                                    focused: mark() == Mark::Focused,
                                    font_size: size.text_px(LIST_SECONDARY).0,
                                    ..Default::default()
                                },
                                native_detail,
                            ),
                            _ => native_detail().into_element(),
                        }))
                        .on_press(move || {
                            touch.notify();
                            if let Some(row) = row() {
                                store.activate(row);
                            }
                        })
                },
            )
            .element_ref(&rows)
            .estimated_item_size(move || size.px(ROW_TWO))
            .flex_1(),
        )
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn native_chrome(store: GuideInspectStore, kit: Kit, touch: TouchHook, size: Scale) -> View {
    view()
        .gap(move || size.px(12.0))
        .child(ui_kit::header_kit(
            kit,
            touch,
            size,
            move || tr("Inspect guide coverage"),
            // One step back where there is one, as in the default UI.
            move || {
                if store.read_screen(|s| s.mode == Mode::Audit).unwrap_or(true) {
                    store.close();
                } else {
                    store.back();
                }
            },
        ))
        .child(ui_kit::caption(size, move || {
            store
                .read_screen(|s| {
                    format!(
                        "{} — {}",
                        time_label(store, s.window.from),
                        time_label(store, s.window.to)
                    )
                })
                .unwrap_or_default()
        }))
        .child(ui_kit::body(size, move || {
            tr("Program coverage does not verify channel identity")
        }))
        .child(when(
            move || store.read_screen(|s| s.busy).unwrap_or(false),
            move || ui_kit::body(size, move || tr("Loading…")),
        ))
        .child(when(
            move || store.read_screen(|s| s.error.is_some()).unwrap_or(false),
            move || {
                ui_kit::body(size, move || {
                    store
                        .read_screen(|s| s.error.clone().map(inspection_error_text))
                        .flatten()
                        .unwrap_or_default()
                })
                .text_color(rgb(ui_kit::ERROR))
            },
        ))
        .child(when(
            move || {
                store
                    .read_screen(|s| s.mode == Mode::Candidates && !s.current.is_empty())
                    .unwrap_or(false)
            },
            move || {
                ui_kit::caption(size, move || {
                    store
                        .read_screen(|s| {
                            format!(
                                "{}: {}",
                                tr("Current"),
                                s.current
                                    .iter()
                                    .map(|p| p.title.as_str())
                                    .collect::<Vec<_>>()
                                    .join(" · ")
                            )
                        })
                        .unwrap_or_default()
                })
            },
        ))
        .child(when(
            move || {
                store
                    .read_screen(|s| s.mode == Mode::Samples && s.samples.is_empty())
                    .unwrap_or(false)
            },
            move || ui_kit::body(size, move || tr("No programs in this interval")),
        ))
}

fn inspection_layer<E: IntoElement>(
    store: GuideInspectStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
    chrome: impl Fn(Scale) -> E + 'static,
) -> impl IntoElement {
    let size = Scale::new();
    when(
        move || store.is_open(),
        move || {
            ui_kit::screen_kit(kit, size)
                .test_id("guide-inspection-screen")
                .accessibility_elements_hidden(covered)
                .child(chrome(size))
                .child(interactive_body(store, kit, touch, size))
        },
    )
}

#[cfg(any(test, not(patina_embedded_ui)))]
pub(crate) fn layer(
    store: GuideInspectStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    inspection_layer(store, kit, touch, covered, move |size| {
        native_chrome(store, kit, touch, size)
    })
}

#[cfg(feature = "mixed-screens")]
pub(crate) type GuideInspectRenderer = Prop<Option<Renderer<model::pilot::GuideInspectFrame>>>;

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_layer(
    render: Option<GuideInspectRenderer>,
    bind: impl Fn(model::Model) -> Memo<model::pilot::GuideInspectFrame> + Copy + 'static,
    store: GuideInspectStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> AnyElement {
    let Some(render) = render else {
        #[cfg(all(patina_embedded_ui, not(test)))]
        return when(
            move || store.is_open(),
            move || crate::kit::missing_renderer(covered),
        )
        .into_element();
        #[cfg(any(test, not(patina_embedded_ui)))]
        return layer(store, kit, touch, covered).into_element();
    };
    inspection_layer(store, kit, touch, covered, move |size| {
        #[cfg(all(patina_embedded_ui, not(test)))]
        let fallback = move || crate::kit::renderer_alert(covered).py(move || size.px(12.0));
        #[cfg(any(test, not(patina_embedded_ui)))]
        let fallback = move || native_chrome(store, kit, touch, size);

        // A renderer change only replaces the chrome. The native body keeps
        // its window owner and its editor and list keep their element refs.
        when(
            move || render.get().is_some(),
            move || {
                let frame = bind(model::Model::mount(
                    store,
                    computed(covered),
                    computed(move || kit.back_controls()),
                ));
                dynamic(move || {
                    let render = render.get()?;
                    let frame = frame.get();
                    frame.open.then(|| {
                        let key = format!("{}:{}", frame.surface, frame.mount);
                        render.render(key, frame)
                    })
                })
            },
        )
        .otherwise(fallback)
    })
    .into_element()
}
