//! Pure view for the recordings library screen.
//!
//! Renders [`RecordingsStore`] state and dispatches typed store commands; no
//! `Ui`, no `WindowSet`, and no direct runtime/settings access.

use iptv_core::recording::{Job, Status};
use iptv_presentation::recording::status_label;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::tr;
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::recordings::{RecordingAction, RecordingsStore};

#[cfg(feature = "mixed-screens")]
pub(super) fn action_selected(current: usize, index: usize) -> bool {
    current == index
}

fn action_label(action: RecordingAction) -> &'static str {
    tr(action.label())
}

#[cfg(feature = "mixed-screens")]
pub(crate) mod model;
mod rows;
mod style;

fn format_date(store: RecordingsStore, unix: i64) -> String {
    iptv_presentation::clock::label(
        unix,
        store.wall_unix(),
        |t| store.local_offset_minutes(t),
        crate::kit::i18n::clock_style(),
    )
}

fn format_date_only(store: RecordingsStore, unix: i64) -> String {
    iptv_presentation::clock::date(
        unix,
        store.local_offset_minutes(unix),
        crate::kit::i18n::clock_style(),
    )
}

fn format_time_only(store: RecordingsStore, unix: i64) -> String {
    iptv_presentation::clock::time_at(
        unix,
        store.local_offset_minutes(unix),
        crate::kit::i18n::clock_style(),
    )
}

fn status(store: RecordingsStore, job: &Job) -> &'static str {
    let message = store.read_screen(|s| s.row_status(job));
    tr(message)
}

fn translated_reason(message: &str) -> &str {
    if message.is_empty() {
        ""
    } else if iptv_presentation::i18n::is_cataloged(message) {
        tr(message)
    } else {
        tr("Recording action failed")
    }
}

fn action_view(store: RecordingsStore, touch: TouchHook, size: Scale) -> impl IntoElement {
    view()
        .child(
            ui_kit::title(size, move || {
                store.read_screen(|s| {
                    s.focused()
                        .map(|j| j.request.title.clone())
                        .unwrap_or_default()
                })
            })
            .px(move || size.px(24.0))
            .py(move || size.px(16.0)),
        )
        .child(
            ui_kit::body(size, move || {
                store.read_screen(|s| {
                    s.focused()
                        .map(|j| {
                            let media =
                                format!("{:.2} {}", j.bytes as f64 / (1024.0 * 1024.0), tr("MiB"));
                            format!(
                                "{} · {}\n{}–{} · {}\n{}",
                                tr(status_label(j.status)),
                                j.request.channel_name,
                                format_date(store, j.request.start),
                                format_time_only(store, j.request.end),
                                media,
                                translated_reason(&j.message)
                            )
                        })
                        .unwrap_or_default()
                })
            })
            .px(move || size.px(24.0))
            .pb(move || size.px(16.0)),
        )
        .child(each(
            move || {
                store.read_screen(|s| {
                    s.focused()
                        .map(|j| {
                            store
                                .actions_for(j)
                                .into_iter()
                                .map(|action| (j.id, action))
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                })
            },
            |command| *command,
            move |command, index| {
                let (id, action) = command.get();
                style::action(
                    touch,
                    size,
                    move || action_label(action).to_owned(),
                    move || {
                        store.read_screen(|s| {
                            #[cfg(feature = "mixed-screens")]
                            {
                                action_selected(s.action, index.get())
                            }
                            #[cfg(not(feature = "mixed-screens"))]
                            {
                                s.action == index.get()
                            }
                        })
                    },
                    move || store.perform(id, action),
                )
            },
        ))
}

fn requirements(store: RecordingsStore) -> &'static str {
    if store.is_ipad() {
        tr("Keep Patina open and this device awake for recordings. \
             Recordings use local app storage and are excluded from backups.")
    } else {
        tr("Recordings continue when you close the player. \
             Recordings use local storage and are excluded from backups.")
    }
}

fn message(store: RecordingsStore) -> String {
    store.read_screen(|s| {
        s.error
            .as_ref()
            .map(|message| tr(message).to_owned())
            .unwrap_or_default()
    })
}

fn library_content(store: RecordingsStore, kit: Kit, touch: TouchHook, size: Scale) -> View {
    view()
        .absolute()
        .inset_0()
        .pt_safe_area()
        .pb_safe_area()
        .bg(rgb(style::WINDOW))
        .child(
            view()
                .flex_row()
                .items_center()
                .px(move || size.px(24.0))
                .min_h(move || size.px(72.0))
                .child(when(
                    move || kit.back_controls() && store.read_screen(|s| !s.actions),
                    move || {
                        style::action(touch, size, tr("Close"), || false, move || store.close())
                    },
                ))
                .child(view().flex_1())
                .child(ui_kit::title(size, tr("Recordings"))),
        )
        .child(library_sections(store, touch, size))
        .child(
            ui_kit::body(size, move || message(store))
                .text_color(rgb(ui_kit::ERROR))
                .px(move || size.px(24.0)),
        )
        .child(when(
            move || store.read_screen(|s| s.visible().next().is_none()),
            move || {
                ui_kit::body(
                    size,
                    tr("No recordings here. Choose a program on now in the guide, then Record."),
                )
                .px(move || size.px(24.0))
                .py(move || size.px(24.0))
            },
        ))
        .child(recording_list(store, kit, touch, size))
        .child(
            ui_kit::caption(size, requirements(store))
                .px(move || size.px(24.0))
                .py(move || size.px(16.0)),
        )
}

/// What the upgrade that retired scheduled recording canceled. Read-only
/// text: nothing here takes focus or acts.
fn retired_schedules(store: RecordingsStore, size: Scale) -> View {
    view()
        .test_id("retired-schedules")
        .px(move || size.px(style::ROW_INSET))
        .py(move || size.px(style::RETIRED_VERTICAL_INSET))
        .gap(move || size.px(style::RETIRED_GAP))
        .child(ui_kit::label(size, tr("Scheduled recording was removed")))
        .child(ui_kit::caption(
            size,
            tr("These schedules were canceled. Recordings already made are kept."),
        ))
        .child(ui_kit::caption(size, move || retired_lines(store)))
}

fn retired_lines(store: RecordingsStore) -> String {
    store.read_screen(|s| {
        let mut lines = s
            .retired
            .iter()
            .take(RETIRED_LINES)
            .map(|r| retired_line(store, r))
            .collect::<Vec<_>>();
        if s.retired.len() > RETIRED_LINES {
            lines.push(format!("+{}", s.retired.len() - RETIRED_LINES));
        }
        lines.join("\n")
    })
}

const RETIRED_LINES: usize = 8;

fn retired_line(
    store: RecordingsStore,
    schedule: &iptv_core::recording::RetiredSchedule,
) -> String {
    use iptv_core::recording::Repeat;
    format!(
        "{} · {} · {} {} · {}",
        schedule.title,
        schedule.channel_name,
        format_date_only(store, schedule.start),
        format_time_only(store, schedule.start),
        match schedule.repeat {
            Repeat::Once => tr("Once"),
            Repeat::Daily => tr("Every day"),
            Repeat::Weekly => tr("Every week"),
            Repeat::Series => tr("Every matching program"),
        }
    )
}

fn library_sections(store: RecordingsStore, touch: TouchHook, size: Scale) -> View {
    view()
        .flex_shrink_0()
        .child(rows::now_playing(store, touch, size))
        .child(when(
            move || store.read_screen(|s| !s.retired.is_empty()),
            move || retired_schedules(store, size),
        ))
}

fn library(store: RecordingsStore, kit: Kit, touch: TouchHook, size: Scale) -> View {
    view()
        .absolute()
        .inset_0()
        .child(
            library_content(store, kit, touch, size).accessibility_elements_hidden(move || {
                store.read_screen(|s| s.actions || s.delete_choice().is_some())
            }),
        )
        .child(when(
            move || store.read_screen(|s| s.actions),
            move || {
                view()
                    .absolute()
                    .inset_0()
                    .items_end()
                    .bg(crate::tint(0, 0x55))
                    .child(
                        view()
                            .w(move || size.px(400.0))
                            .max_w(percentage(0.9))
                            .h_full()
                            .pt_safe_area()
                            .pb_safe_area()
                            .bg(rgb(style::PANEL))
                            .child(style::header(store, kit, size, tr("Recordings")))
                            .child(scroll().flex_1().child(action_view(store, touch, size))),
                    )
            },
        ))
}

pub(crate) fn layer(
    store: RecordingsStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let size = Scale::new();
    when(
        move || store.is_open(),
        move || {
            view()
                .absolute()
                .inset_0()
                .test_id("recordings-screen")
                .accessibility_elements_hidden(covered)
                .child(library(store, kit, touch, size))
                .child(rows::delete_confirmation(store, kit, touch, size))
        },
    )
}

#[cfg(feature = "mixed-screens")]
pub(crate) struct Layouts {
    pub(crate) custom_list: fn() -> bool,
    pub(crate) full_screen: fn() -> bool,
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_layer(
    Layouts {
        custom_list,
        full_screen,
    }: Layouts,
    render: Option<Prop<Option<Renderer<model::pilot::RecordingsFrame>>>>,
    bind: impl Fn(model::Model) -> Memo<model::pilot::RecordingsFrame> + Copy + 'static,
    covered: impl Fn() -> bool + Copy + 'static,
    store: RecordingsStore,
    kit: Kit,
    touch: TouchHook,
) -> impl IntoElement {
    if let Some(render) = render {
        let size = Scale::new();
        return when(
            move || render.get().is_some() && store.is_open(),
            move || {
                let confirming =
                    computed(move || store.read_screen(|s| s.delete_choice().is_some()));
                let full_screen = computed(move || render.get().is_some() && full_screen());
                let section_style = computed(move || style::mixed_sections(size));
                // Rows also need items, which the projection already tracks.
                let list_requested =
                    computed(move || !full_screen.get() && render.get().is_some() && custom_list());
                let frame = bind(
                    model::Model::mount(store, computed(covered), section_style)
                        .with_full_screen(full_screen)
                        .with_custom_list(list_requested),
                );
                let custom_list =
                    computed(move || list_requested.get() && frame.with(|f| !f.items.is_empty()));
                let render_chrome = move || {
                    dynamic(move || {
                        let render = render.get()?;
                        let frame = frame.get();
                        // The native list stays outside the renderer when it owns the rows.
                        frame.open.then(|| {
                            let key = format!("{}:{}", frame.surface, frame.mount);
                            render.render(key, frame)
                        })
                    })
                };
                view()
                    .absolute()
                    .inset_0()
                    .test_id("recordings-screen")
                    .accessibility_elements_hidden(covered)
                    .child(
                        view()
                            .flex_1()
                            .pt_safe_area()
                            .pb_safe_area()
                            .bg(rgb(style::WINDOW))
                            .child(
                                when(
                                    move || full_screen.get(),
                                    move || {
                                        view()
                                            .flex_1()
                                            .min_h(px(0.0))
                                            .child(when(move || !confirming.get(), render_chrome))
                                            // The covered session has no active frame. Preserve the
                                            // native sections without accepting input through the cover.
                                            .child(when(
                                                move || covered() && !confirming.get(),
                                                move || {
                                                    library_sections(store, touch, size)
                                                        .pointer_events(PointerEvents::None)
                                                },
                                            ))
                                    },
                                )
                                .otherwise(move || {
                                    view()
                                        .flex_1()
                                        .min_h(px(0.0))
                                        .child(
                                            when(
                                                move || custom_list.get(),
                                                move || {
                                                    view()
                                                        .flex_1()
                                                        .min_h(px(0.0))
                                                        .child(when(
                                                            move || !confirming.get(),
                                                            render_chrome,
                                                        ))
                                                        // The covered session has no active frame.
                                                        // Preserve the native sections without
                                                        // accepting input through the cover.
                                                        .child(when(
                                                            move || covered() && !confirming.get(),
                                                            move || {
                                                                library_sections(store, touch, size)
                                                                    .pointer_events(
                                                                        PointerEvents::None,
                                                                    )
                                                            },
                                                        ))
                                                },
                                            )
                                            .otherwise(move || {
                                                view()
                                                    .flex_1()
                                                    .min_h(px(0.0))
                                                    .child(view().flex_shrink_0().child(when(
                                                        move || !confirming.get(),
                                                        render_chrome,
                                                    )))
                                                    // The covered session has no active frame.
                                                    // Preserve the native sections above the list
                                                    // without accepting input through the cover.
                                                    .child(when(
                                                        move || covered() && !confirming.get(),
                                                        move || {
                                                            library_sections(store, touch, size)
                                                                .pointer_events(PointerEvents::None)
                                                        },
                                                    ))
                                                    .child(
                                                        view()
                                                            .flex_1()
                                                            .min_h(px(0.0))
                                                            .accessibility_elements_hidden(
                                                                move || confirming.get(),
                                                            )
                                                            .pointer_events(move || {
                                                                if confirming.get() {
                                                                    PointerEvents::None
                                                                } else {
                                                                    PointerEvents::Auto
                                                                }
                                                            })
                                                            .child(recording_list(
                                                                store, kit, touch, size,
                                                            )),
                                                    )
                                            }),
                                        )
                                        .child(
                                            view()
                                                .flex_shrink_0()
                                                .accessibility_elements_hidden(move || {
                                                    confirming.get()
                                                })
                                                .child(
                                                    ui_kit::caption(size, requirements(store))
                                                        .px(move || size.px(24.0))
                                                        .py(move || size.px(16.0)),
                                                ),
                                        )
                                }),
                            ),
                    )
                    .child(when(
                        move || confirming.get() && !covered(),
                        move || {
                            view()
                                .test_id("recording-delete-backdrop")
                                .absolute()
                                .inset_0()
                                .justify_center()
                                .items_center()
                                .p(move || size.px(24.0))
                                .bg(crate::tint(0x000000, 0xA6))
                                .child(render_chrome())
                        },
                    ))
            },
        )
        .otherwise(move || layer(store, kit, touch, covered))
        .into_element();
    }
    layer(store, kit, touch, covered).into_element()
}

fn recording_list(
    store: RecordingsStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    let rows = element_ref();
    let focused =
        computed(move || store.read_screen(|s| s.visible().position(|j| Some(j.id) == s.focus)));
    effect(move || {
        if let Some(at) = focused.get() {
            rows.scroll_to_index(at as u32, percentage(0.5), px(0.0), false);
        }
    });
    list(
        move || store.read_screen(|s| s.visible().count()),
        move |at| rows::job_row(store, kit, touch, size, at),
    )
    .element_ref(&rows)
    .test_id("recordings-list")
    .estimated_item_size(move || size.px(ui_kit::ROW_THREE + 24.0))
    .flex_1()
}
