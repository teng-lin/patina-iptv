//! Primary row actions, inline management and a separate destructive confirmation.

use super::*;
use crate::kit::ui_kit::icons::{self, Icon};

const MORE_BG_ALPHA: u8 = 0xE0;

fn control(
    store: RecordingsStore,
    touch: TouchHook,
    size: Scale,
    job: impl Fn() -> Option<Job> + Copy + 'static,
    icon: Icon,
    action: RecordingAction,
) -> View {
    view()
        .size(move || size.px(ui_kit::TOUCH))
        .flex_shrink_0()
        .role(AccessibilityRole::Button)
        .label(move || {
            let label = action_label(action);
            job()
                .map(|j| format!("{} · {}", label, j.request.title))
                .unwrap_or_default()
        })
        .accessibility_state(move || AccessibilityState {
            disabled: job().is_some_and(|j| store.read_screen(|s| s.row_busy(j.id))),
            ..Default::default()
        })
        .items_center()
        .justify_center()
        .on_press(move || {
            touch.notify();
            if let Some(job) = job() {
                if action == RecordingAction::Delete {
                    store.request_delete(job.id);
                } else {
                    store.row_action(job.id, action);
                }
            }
        })
        .child(
            svg(icons::src(icon))
                .size(move || size.px(24.0))
                .text_color(rgb(if icon == Icon::Stop {
                    crate::theme::RECORDING
                } else {
                    crate::theme::LIST_TEXT
                })),
        )
}

pub(super) fn job_row(
    store: RecordingsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    at: Position,
) -> impl IntoElement {
    let job = move || store.read_screen(|s| s.visible().nth(at.index()).cloned());
    let focused = move || {
        store.read_screen(|s| {
            s.visible()
                .nth(at.index())
                .is_some_and(|j| s.focus == Some(j.id))
        })
    };
    let day = move || {
        store
            .read_screen(|s| {
                let current = s.visible().nth(at.index())?;
                let previous = at.index().checked_sub(1).and_then(|n| s.visible().nth(n));
                previous
                    .is_none_or(|p| {
                        format_date_only(store, p.request.start)
                            != format_date_only(store, current.request.start)
                    })
                    .then(|| format_date_only(store, current.request.start))
            })
            .unwrap_or_default()
    };
    view()
        .gap(move || size.px(6.0))
        .child(when(
            move || !day().is_empty(),
            move || {
                ui_kit::caption(size, day)
                    .px(move || size.px(24.0))
                    .pt(move || size.px(12.0))
            },
        ))
        .child(
            style::row(size, ui_kit::ROW_THREE, focused)
                .flex_row()
                .items_center()
                .role(AccessibilityRole::Row)
                .child(
                    svg(move || {
                        icons::src(match job().map(|j| j.status) {
                            Some(Status::Recording) => Icon::Record,
                            Some(Status::Scheduled) => Icon::Clock,
                            Some(Status::Completed) => Icon::Check,
                            Some(Status::Canceled) => Icon::Close,
                            _ => Icon::Warning,
                        })
                    })
                    .test_id("recording-status")
                    .size(move || size.px(24.0))
                    .mr(move || size.px(16.0))
                    .accessibility_elements_hidden(true)
                    .text_color(move || {
                        rgb(match job().map(|j| j.status) {
                            Some(Status::Recording) => crate::theme::RECORDING,
                            Some(Status::Partial | Status::Failed | Status::Missed) => {
                                ui_kit::ERROR
                            }
                            _ => crate::theme::LIST_TEXT,
                        })
                    }),
                )
                .child(
                    view()
                        .flex_1()
                        .min_h(move || size.px(ui_kit::ROW_THREE))
                        .justify_center()
                        .role(AccessibilityRole::Button)
                        .test_id("recording-job")
                        .accessibility_state(move || AccessibilityState {
                            disabled: job()
                                .is_some_and(|j| store.read_screen(|s| s.row_busy(j.id))),
                            ..Default::default()
                        })
                        .label(move || {
                            job()
                                .map(|j| {
                                    format!(
                                        "{} · {} · {} · {}",
                                        status(store, &j),
                                        j.request.title,
                                        j.request.channel_name,
                                        format_date(store, j.request.start)
                                    )
                                })
                                .unwrap_or_default()
                        })
                        .on_press(move || {
                            touch.notify();
                            if let Some(j) = job() {
                                store.activate_job(j.id);
                            }
                        })
                        .on_long_press(move || {
                            touch.notify();
                            if let Some(j) = job() {
                                store.select_job(j.id);
                            }
                        })
                        .on_context_menu(move |_: &nsh_core::ContextMenuEvent| {
                            touch.notify();
                            if let Some(j) = job() {
                                store.select_job(j.id);
                            }
                        })
                        .child(
                            ui_kit::label(size, move || {
                                job().map(|j| j.request.title).unwrap_or_default()
                            })
                            .number_of_lines(1),
                        )
                        .child(
                            ui_kit::caption(size, move || {
                                job()
                                    .map(|j| {
                                        format!(
                                            "{} · {} – {} · {}",
                                            status(store, &j),
                                            format_time_only(store, j.request.start),
                                            format_time_only(store, j.request.end),
                                            j.request.channel_name
                                        )
                                    })
                                    .unwrap_or_default()
                            })
                            .number_of_lines(1),
                        ),
                )
                .child(when(
                    move || job().is_some_and(|j| j.status == Status::Scheduled),
                    move || {
                        control(
                            store,
                            touch,
                            size,
                            job,
                            Icon::Close,
                            RecordingAction::Cancel,
                        )
                    },
                ))
                .child(when(
                    move || job().is_some_and(|j| j.status == Status::Recording),
                    move || control(store, touch, size, job, Icon::Stop, RecordingAction::Stop),
                ))
                .child(when(
                    move || job().is_some_and(|j| !j.status.active()),
                    move || {
                        control(
                            store,
                            touch,
                            size,
                            job,
                            Icon::Trash,
                            RecordingAction::Delete,
                        )
                    },
                ))
                .child(when(
                    move || !kit.keys_shown() && job().is_some(),
                    move || {
                        view()
                            .size(move || size.px(ui_kit::TOUCH))
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .child(
                                ui_kit::round_more(
                                    || 32.0,
                                    move || {
                                        crate::tint(
                                            kit.with_theme(|t| t.background.panel),
                                            MORE_BG_ALPHA,
                                        )
                                    },
                                    move || {
                                        let name =
                                            job().map(|j| j.request.title).unwrap_or_default();
                                        crate::kit::i18n::trf(
                                            "More options for {name}",
                                            &[("name", name.as_str().into())],
                                        )
                                    },
                                    move || {
                                        touch.notify();
                                        if let Some(j) = job() {
                                            store.select_job(j.id);
                                        }
                                    },
                                )
                                .test_id("recording-more")
                                .accessibility_state(move || AccessibilityState {
                                    disabled: job()
                                        .is_some_and(|j| store.read_screen(|s| s.row_busy(j.id))),
                                    ..Default::default()
                                }),
                            )
                    },
                )),
        )
}

pub(super) fn now_playing(
    store: RecordingsStore,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    when(
        move || store.playing_recorded().is_some(),
        move || {
            style::action(
                touch,
                size,
                tr("Return to playback"),
                || false,
                move || store.return_to_player(),
            )
            .test_id("recording-return-to-player")
            .label(tr("Return to playback"))
            .flex_row()
            .items_center()
            .gap(move || size.px(16.0))
            .child(
                svg(icons::src(Icon::Play))
                    .size(move || size.px(24.0))
                    .text_color(rgb(crate::theme::LIST_TEXT)),
            )
            .child(
                ui_kit::body(size, move || {
                    store
                        .playing_recorded()
                        .map(|(_, title)| title)
                        .unwrap_or_default()
                })
                .number_of_lines(1),
            )
        },
    )
}

pub(super) fn delete_confirmation(
    store: RecordingsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    when(
        move || store.read_screen(|s| s.confirm_delete),
        move || {
            let (outer, card) = crate::kit::ui_kit::entry::frame_kit(kit, size);
            outer.test_id("recording-delete-confirmation").child(
                card.child(ui_kit::title(
                    size,
                    tr("Delete this recording permanently?"),
                ))
                .child(ui_kit::body(size, move || {
                    store.read_screen(|s| {
                        s.focused()
                            .map(|j| j.request.title.clone())
                            .unwrap_or_default()
                    })
                }))
                .child(when(
                    move || {
                        store
                            .playing_recorded()
                            .is_some_and(|(id, _)| store.read_screen(|s| s.focus == Some(id)))
                    },
                    move || {
                        ui_kit::caption(size, tr("Deleting this recording will stop its playback."))
                    },
                ))
                .child(
                    view()
                        .flex_row()
                        .gap(move || size.px(12.0))
                        .justify_end()
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            tr("Cancel"),
                            move || store.read_screen(|s| !s.delete_selected),
                            move || {
                                store.back();
                            },
                        ))
                        .child(ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            tr("Delete recording"),
                            move || store.read_screen(|s| s.delete_selected),
                            move || store.confirm_delete(),
                        )),
                ),
            )
        },
    )
}
