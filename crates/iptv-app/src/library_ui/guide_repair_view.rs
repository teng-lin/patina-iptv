//! Batch guide repair inside the existing guide inspection workflow.
//!
//! Pure view over [`GuideRepairStore`] — holds no `Ui`, no runtime/settings
//! references, no `WindowSet`, and no sibling feature imports.

use iptv_library::{Choice, guide_repair as model};
use iptv_presentation::library::guide_repair_screen::Row;
use nsh_core::Checked;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::guide_source::inspection_error_text;
use crate::kit::i18n::{clock_style, tr};
use crate::kit::list_rows::{self, Mark, ROW_TWO};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::guide_repair::GuideRepairStore;

fn time_label(store: GuideRepairStore, at: i64) -> String {
    let now = store.now_unix();
    iptv_presentation::clock::label(at, now, |u| store.local_offset_minutes(u), clock_style())
}

fn target(value: &model::Target) -> String {
    match value {
        model::Target::Automatic => tr("Automatic").into(),
        model::Target::NoGuide => tr("No guide data").into(),
        model::Target::Configured(key) => key.epg_channel.clone(),
        model::Target::Staged { epg_channel, .. } => epg_channel.clone(),
    }
}

fn choice(value: &Choice) -> String {
    match value {
        Choice::Automatic => tr("Automatic").into(),
        Choice::NoGuide => tr("No guide data").into(),
        Choice::Channel { epg_channel, .. } => epg_channel.clone(),
    }
}

fn error(error: &model::Error) -> &'static str {
    match error {
        model::Error::Conflict(_) => tr("Guide changes conflict; inspect again"),
        model::Error::UndoExpired => tr("Undo is no longer available"),
        model::Error::CompletionUnknown { .. } => tr("Save outcome is unknown; check status"),
        model::Error::PlanExpired | model::Error::PlanMissing | model::Error::WrongDigest => {
            tr("Guide evidence changed; inspect again")
        }
        model::Error::Inspection(value) => inspection_error_text(value.clone()),
        model::Error::Canceled => tr("Canceled"),
        _ => tr("Guide changes could not be saved"),
    }
}

fn title(store: GuideRepairStore, row: &Row) -> String {
    match row {
        Row::Mapping(key) => store
            .read_screen(|s| {
                s.names
                    .iter()
                    .find(|(id, _, _)| id == key)
                    .map(|(_, name, _)| name.clone())
            })
            .flatten()
            .unwrap_or_default(),
        Row::Remove(key) => format!(
            "{} · {}",
            tr("Remove"),
            store
                .read_screen(|s| {
                    s.names
                        .iter()
                        .find(|(id, _, _)| id == key)
                        .map(|(_, n, _)| n.clone())
                })
                .flatten()
                .unwrap_or_default()
        ),
        Row::Preview => tr("Preview guide changes").into(),
        Row::Apply => tr("Apply guide changes").into(),
        Row::MoreMappings | Row::MoreIndirect => tr("Next").into(),
        Row::Verify => tr("Verify guide changes").into(),
        Row::Status => tr("Check repair status").into(),
        Row::Undo => tr("Undo guide changes").into(),
        Row::Cancel => tr("Cancel").into(),
        Row::SelectMore => tr("Keep selecting channels").into(),
        Row::Clear => tr("Clear").into(),
        Row::Back => tr("Back").into(),
        Row::History(id) => store
            .read_screen(|s| {
                s.history
                    .iter()
                    .find(|h| h.id == *id)
                    .map(|h| format!("{} · {}", tr("History"), time_label(store, h.created_at)))
            })
            .flatten()
            .unwrap_or_default(),
    }
}

fn detail(store: GuideRepairStore, row: &Row) -> String {
    match row {
        Row::Mapping(key) => store
            .read_screen(|s| {
                let request = s.request.mappings.iter().find(|r| r.channel == *key)?;
                let before = s
                    .preview
                    .as_ref()
                    .and_then(|p| p.mappings.iter().find(|p| p.channel == *key))
                    .map(|p| &p.before)
                    .or_else(|| {
                        s.names
                            .iter()
                            .find(|(id, _, _)| id == key)
                            .map(|(_, _, c)| c)
                    });
                Some(format!(
                    "{} → {} · {}",
                    before.map(choice).unwrap_or_default(),
                    target(&request.target),
                    tr("Allow replacing this saved choice")
                ))
            })
            .flatten()
            .unwrap_or_default(),
        Row::Cancel => tr("Saved choices remain").into(),
        _ => String::new(),
    }
}

fn outcome(store: GuideRepairStore, size: Scale) -> impl IntoElement {
    when(
        move || store.read_screen(|s| s.outcome.is_some()).unwrap_or(false),
        move || {
            ui_kit::caption(size, move || {
                store
                    .read_screen(|s| {
                        if s.outcome.as_ref().is_some_and(|o| o.commit.undone) {
                            tr("Guide changes undone")
                        } else if s.verification.as_ref().is_some_and(|v| v.verified_coverage) {
                            tr("Guide coverage verified")
                        } else if s
                            .outcome
                            .as_ref()
                            .is_some_and(|o| o.effective == model::Effective::Failed)
                        {
                            tr("Guide choices saved; guide refresh failed")
                        } else {
                            tr("Guide choices saved; verification pending")
                        }
                    })
                    .unwrap_or_default()
            })
            .test_id("guide-repair-outcome")
        },
    )
}

fn summary(store: GuideRepairStore, size: Scale) -> impl IntoElement {
    when(
        move || store.read_screen(|s| s.preview.is_some()).unwrap_or(false),
        move || {
            ui_kit::caption(size, move || {
                store
                    .read_screen(|s| {
                        s.preview.as_ref().map(|p| {
                            format!(
                                "{}: {} · {}: {}",
                                tr("Guide data"),
                                p.mapping_count,
                                tr("Other channels affected"),
                                p.indirect_count
                            )
                        })
                    })
                    .flatten()
                    .unwrap_or_default()
            })
            .test_id("guide-repair-preview")
        },
    )
}

fn feeds(store: GuideRepairStore, size: Scale) -> impl IntoElement {
    when(
        move || {
            store
                .read_screen(|s| s.preview.as_ref().is_some_and(|p| !p.feeds.is_empty()))
                .unwrap_or(false)
        },
        move || {
            nsh_core::element::list(
                move || {
                    store
                        .read_screen(|s| s.preview.as_ref().map(|p| p.feeds.len()))
                        .flatten()
                        .unwrap_or(0)
                },
                move |at| {
                    let feed = move || {
                        store
                            .read_screen(|s| {
                                s.preview
                                    .as_ref()
                                    .and_then(|p| p.feeds.get(at.index()).cloned())
                            })
                            .flatten()
                    };
                    list_rows::row(size, ROW_TWO, || Mark::of(false, false))
                        .test_id("guide-repair-feed")
                        .child(ui_kit::label(size, move || {
                            feed()
                                .map(|f| {
                                    if f.name.is_empty() {
                                        tr("Guide sources").into()
                                    } else {
                                        f.name
                                    }
                                })
                                .unwrap_or_default()
                        }))
                        .child(ui_kit::detail(size, move || {
                            feed()
                                .map(|f| {
                                    let switch =
                                        |enabled| if enabled { tr("On") } else { tr("Off") };
                                    format!(
                                        "{} → {} · {} → {} · #{} → #{}",
                                        f.before_enabled.map(switch).unwrap_or(tr("Add")),
                                        f.after_enabled.map(switch).unwrap_or(tr("Remove")),
                                        f.before_shift_minutes
                                            .map(|n| n.to_string())
                                            .unwrap_or_default(),
                                        f.after_shift_minutes
                                            .map(|n| n.to_string())
                                            .unwrap_or_default(),
                                        f.before_position
                                            .map(|n| (n + 1).to_string())
                                            .unwrap_or_default(),
                                        f.after_position
                                            .map(|n| (n + 1).to_string())
                                            .unwrap_or_default()
                                    )
                                })
                                .unwrap_or_default()
                        }))
                },
            )
            .estimated_item_size(list_rows::pitch(size, ROW_TWO))
            .h(move || px(list_rows::pitch(size, ROW_TWO)().0 * 2.0))
        },
    )
}

fn indirect(store: GuideRepairStore, size: Scale) -> impl IntoElement {
    when(
        move || {
            store
                .read_screen(|s| s.preview.as_ref().is_some_and(|p| !p.indirect.is_empty()))
                .unwrap_or(false)
        },
        move || {
            nsh_core::element::list(
                move || {
                    store
                        .read_screen(|s| s.preview.as_ref().map(|p| p.indirect.len()))
                        .flatten()
                        .unwrap_or(0)
                },
                move |at| {
                    let item = move || {
                        store
                            .read_screen(|s| {
                                s.preview
                                    .as_ref()
                                    .and_then(|p| p.indirect.get(at.index()).cloned())
                            })
                            .flatten()
                    };
                    list_rows::row(size, ROW_TWO, || Mark::of(false, false))
                        .test_id("guide-repair-indirect-row")
                        .child(ui_kit::label(size, move || {
                            item().map(|v| v.name).unwrap_or_default()
                        }))
                        .child(ui_kit::detail(size, move || {
                            item()
                                .map(|v| {
                                    format!(
                                        "{} → {}",
                                        v.before.as_ref().map(target).unwrap_or_default(),
                                        if v.availability_unknown {
                                            tr("Availability is not verified").into()
                                        } else {
                                            v.after.as_ref().map(target).unwrap_or_default()
                                        }
                                    )
                                })
                                .unwrap_or_default()
                        }))
                },
            )
            .estimated_item_size(list_rows::pitch(size, ROW_TWO))
            .h(move || px(list_rows::pitch(size, ROW_TWO)().0 * 2.0))
        },
    )
}

fn rows(store: GuideRepairStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    let list = element_ref();
    let focused = computed(move || store.focused_index());
    effect(move || {
        if let Some(index) = focused.get()
            && kit.keys_shown()
        {
            list.scroll_to_index(index as u32, percentage(0.5), px(0.0), false);
        }
    });
    nsh_core::element::list(
        move || store.read_screen(|s| s.rows().len()).unwrap_or(0),
        move |at| {
            let row = move || {
                store
                    .read_screen(|s| s.rows().get(at.index()).cloned())
                    .flatten()
            };
            let mark = move || {
                Mark::of(
                    kit.keys_shown()
                        && store
                            .read_screen(|s| {
                                s.rows().get(at.index()).is_some_and(|r| s.focus == *r)
                            })
                            .unwrap_or(false),
                    false,
                )
            };
            list_rows::row(size, ROW_TWO, mark)
                .test_id("guide-repair-row")
                .role(move || {
                    if matches!(row(), Some(Row::Mapping(_))) {
                        AccessibilityRole::Checkbox
                    } else {
                        AccessibilityRole::Button
                    }
                })
                .accessibility_state(move || AccessibilityState {
                    checked: if let Some(Row::Mapping(key)) = row() {
                        Some(
                            if store
                                .read_screen(|s| {
                                    s.request
                                        .mappings
                                        .iter()
                                        .find(|r| r.channel == key)
                                        .is_some_and(|r| r.replace_explicit)
                                })
                                .unwrap_or(false)
                            {
                                Checked::True
                            } else {
                                Checked::False
                            },
                        )
                    } else {
                        None
                    },
                    ..Default::default()
                })
                .child(
                    ui_kit::label(size, move || {
                        row().map(|r| title(store, &r)).unwrap_or_default()
                    })
                    .text_color(move || mark().text()),
                )
                .child(
                    ui_kit::detail(size, move || {
                        row().map(|r| detail(store, &r)).unwrap_or_default()
                    })
                    .text_color(move || mark().secondary()),
                )
                .on_press(move || {
                    touch.notify();
                    if let Some(row) = row() {
                        store.activate(row);
                    }
                })
        },
    )
    .estimated_item_size(move || size.px(ROW_TWO))
    .element_ref(&list)
    .flex_1()
}

pub(crate) fn layer(
    store: GuideRepairStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let size = Scale::new();
    when(
        move || store.is_open(),
        move || {
            let screen = ui_kit::screen_kit(kit, size)
                .test_id("guide-repair-screen")
                .accessibility_elements_hidden(covered)
                .child(ui_kit::header_kit(
                    kit,
                    touch,
                    size,
                    move || tr("Repair guide data"),
                    move || store.close(),
                ))
                .child(ui_kit::caption(size, move || {
                    store
                        .read_screen(|s| {
                            format!(
                                "{} — {}",
                                time_label(store, s.request.window.from),
                                time_label(store, s.request.window.to)
                            )
                        })
                        .unwrap_or_default()
                }))
                .child(ui_kit::body(size, move || {
                    tr("Program coverage does not verify channel identity")
                }));
            let screen = screen.child(when(
                move || store.read_screen(|s| s.busy).unwrap_or(false),
                move || ui_kit::body(size, move || tr("Loading…")),
            ));
            let screen = screen.child(when(
                move || store.read_screen(|s| s.error.is_some()).unwrap_or(false),
                move || {
                    ui_kit::body(size, move || {
                        store
                            .read_screen(|s| s.error.as_ref().map(error))
                            .flatten()
                            .unwrap_or_default()
                    })
                    .text_color(rgb(ui_kit::ERROR))
                },
            ));
            let screen = screen
                .child(outcome(store, size))
                .child(summary(store, size));
            let screen = screen.child(when(
                move || {
                    store
                        .read_screen(|s| s.preview.as_ref().is_some_and(|p| !p.indirect_complete))
                        .unwrap_or(false)
                },
                move || {
                    ui_kit::body(size, move || {
                        tr("Some guide inputs are unavailable; preview effects may be incomplete")
                    })
                },
            ));
            let screen = screen
                .child(feeds(store, size))
                .child(indirect(store, size));
            screen
                .child(when(
                    move || {
                        store
                            .read_screen(|s| s.verification.is_some())
                            .unwrap_or(false)
                    },
                    move || {
                        ui_kit::caption(size, move || {
                            store
                                .read_screen(|s| {
                                    s.verification.as_ref().map(|v| {
                                        format!(
                                            "{}: {} / {}",
                                            tr("Program coverage available"),
                                            v.programs_available,
                                            v.channels
                                        )
                                    })
                                })
                                .flatten()
                                .unwrap_or_default()
                        })
                    },
                ))
                .child(rows(store, kit, touch, size))
        },
    )
}
