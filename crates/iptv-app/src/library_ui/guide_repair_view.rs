//! Batch guide repair inside the existing guide inspection workflow.
//!
//! Pure view over [`GuideRepairStore`] — holds no `Ui`, no runtime/settings
//! references, no `WindowSet`, and no sibling feature imports.

#[cfg(feature = "mixed-screens")]
pub(crate) mod model;

use iptv_library::{Choice, guide_repair as repair_model};
use iptv_presentation::library::guide_repair_screen::Row;
use nsh_core::Checked;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{LIST_ITEM, LIST_SECONDARY};
use crate::kit::guide_source::inspection_error_text;
use crate::kit::i18n::{clock_style, tr};
use crate::kit::list_rows::{self, Mark, ROW_TWO};
use crate::kit::presentation::{DisplayRow, paint};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::guide_repair::GuideRepairStore;

fn time_label(store: GuideRepairStore, at: i64) -> String {
    let now = store.now_unix();
    iptv_presentation::clock::label(at, now, |u| store.local_offset_minutes(u), clock_style())
}

fn target(value: &repair_model::Target) -> String {
    match value {
        repair_model::Target::Automatic => tr("Automatic").into(),
        repair_model::Target::NoGuide => tr("No guide data").into(),
        repair_model::Target::Configured(key) => key.epg_channel.clone(),
        repair_model::Target::Staged { epg_channel, .. } => epg_channel.clone(),
    }
}

/// A change as "before → after", or the one side an added or removed guide
/// source has; nothing when it has neither.
fn sides(before: Option<String>, after: Option<String>) -> Option<String> {
    match (before, after) {
        (Some(before), Some(after)) => Some(format!("{before} → {after}")),
        (one, other) => one.or(other),
    }
}

fn choice(value: &Choice) -> String {
    match value {
        Choice::Automatic => tr("Automatic").into(),
        Choice::NoGuide => tr("No guide data").into(),
        Choice::Channel { epg_channel, .. } => epg_channel.clone(),
    }
}

fn error(error: &repair_model::Error) -> &'static str {
    match error {
        repair_model::Error::Conflict(_) => tr("Guide changes conflict; inspect again"),
        repair_model::Error::UndoExpired => tr("Undo is no longer available"),
        repair_model::Error::CompletionUnknown { .. } => {
            tr("Save outcome is unknown; check status")
        }
        repair_model::Error::PlanExpired
        | repair_model::Error::PlanMissing
        | repair_model::Error::WrongDigest => tr("Guide evidence changed; inspect again"),
        repair_model::Error::Inspection(value) => inspection_error_text(value.clone()),
        repair_model::Error::Canceled => tr("Canceled"),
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

// Classify by source, never by inspecting the formatted string. Configured
// and staged targets include raw XMLTV identifiers, even in preview rows.
fn localized_target(value: &repair_model::Target) -> bool {
    matches!(
        value,
        repair_model::Target::Automatic | repair_model::Target::NoGuide
    )
}

#[derive(Clone, PartialEq)]
enum Detail {
    Localized(String),
    Native(String),
}

impl Detail {
    fn text(self) -> String {
        match self {
            Self::Localized(text) | Self::Native(text) => text,
        }
    }
}

fn detail(store: GuideRepairStore, row: &Row) -> String {
    row_detail(store, row).text()
}

fn row_detail(store: GuideRepairStore, row: &Row) -> Detail {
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
                let text = format!(
                    "{} → {} · {}",
                    before.map(choice).unwrap_or_default(),
                    target(&request.target),
                    tr("Allow replacing this saved choice")
                );
                Some(
                    if matches!(before, None | Some(Choice::Automatic | Choice::NoGuide))
                        && localized_target(&request.target)
                    {
                        Detail::Localized(text)
                    } else {
                        Detail::Native(text)
                    },
                )
            })
            .flatten()
            .unwrap_or_else(|| Detail::Native(String::new())),
        Row::Cancel => Detail::Localized(tr("Saved choices remain").into()),
        _ => Detail::Native(String::new()),
    }
}

pub(super) fn outcome_text(
    outcome: &repair_model::Outcome,
    verification: Option<&repair_model::Verification>,
) -> &'static str {
    if outcome.commit.undone {
        tr("Guide changes undone")
    } else if verification.is_some_and(|v| v.verified_coverage) {
        tr("Guide coverage verified")
    } else if outcome.effective == repair_model::Effective::Failed {
        tr("Guide choices saved; guide refresh failed")
    } else {
        tr("Guide choices saved; verification pending")
    }
}

pub(super) fn summary_text(preview: &repair_model::Preview) -> String {
    format!(
        "{}: {} · {}: {}",
        tr("Guide data"),
        preview.mapping_count,
        tr("Other channels affected"),
        preview.indirect_count
    )
}

pub(super) fn verification_text(verification: &repair_model::Verification) -> String {
    format!(
        "{}: {} / {}",
        tr("Program coverage available"),
        verification.programs_available,
        verification.channels
    )
}

pub(super) fn feed_title(feed: &repair_model::FeedPreview) -> String {
    if feed.name.is_empty() {
        tr("Guide sources").into()
    } else {
        feed.name.clone()
    }
}

pub(super) fn feed_detail(feed: &repair_model::FeedPreview) -> String {
    let switch = |enabled| if enabled { tr("On") } else { tr("Off") };
    let position = |n: u32| format!("#{}", n + 1);
    [
        Some(format!(
            "{} → {}",
            feed.before_enabled.map(switch).unwrap_or(tr("Add")),
            feed.after_enabled.map(switch).unwrap_or(tr("Remove")),
        )),
        sides(
            feed.before_shift_minutes.map(|n| n.to_string()),
            feed.after_shift_minutes.map(|n| n.to_string()),
        ),
        sides(
            feed.before_position.map(position),
            feed.after_position.map(position),
        ),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn outcome(store: GuideRepairStore, size: Scale) -> impl IntoElement {
    when(
        move || store.read_screen(|s| s.outcome.is_some()).unwrap_or(false),
        move || {
            ui_kit::caption(size, move || {
                store
                    .read_screen(|s| {
                        s.outcome
                            .as_ref()
                            .map(|o| outcome_text(o, s.verification.as_ref()))
                    })
                    .flatten()
                    .unwrap_or_default()
            })
            .test_id("guide-repair-outcome")
        },
    )
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn summary(store: GuideRepairStore, size: Scale) -> impl IntoElement {
    when(
        move || store.read_screen(|s| s.preview.is_some()).unwrap_or(false),
        move || {
            ui_kit::caption(size, move || {
                store
                    .read_screen(|s| s.preview.as_ref().map(summary_text))
                    .flatten()
                    .unwrap_or_default()
            })
            .test_id("guide-repair-preview")
        },
    )
}

fn detail_label(
    size: Scale,
    role: &'static str,
    copy: Memo<Detail>,
    mark: impl Fn() -> Mark + Copy + 'static,
    selected: impl Fn() -> bool + Copy + 'static,
) -> AnyElement {
    let native = move || {
        ui_kit::detail(size, move || copy.get().text()).text_color(move || mark().secondary())
    };
    dynamic(move || match copy.get() {
        Detail::Native(_) => native().into_element(),
        Detail::Localized(text) => paint(
            move || DisplayRow {
                role: role.into(),
                title: text.clone(),
                focused: mark() == Mark::Focused,
                selected: selected(),
                font_size: size.text_px(LIST_SECONDARY).0,
                ..Default::default()
            },
            native,
        ),
    })
}

#[cfg(any(test, not(patina_embedded_ui)))]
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
                    let name = move || feed().map(|f| feed_title(&f)).unwrap_or_default();
                    let copy = computed(move || {
                        Detail::Localized(feed().map(|f| feed_detail(&f)).unwrap_or_default())
                    });
                    list_rows::row(size, ROW_TWO, || Mark::of(false, false))
                        .test_id("guide-repair-feed")
                        .label(name)
                        .accessibility_description(move || copy.get().text())
                        .child(ui_kit::label(size, name))
                        .child(detail_label(
                            size,
                            "guide-repair-feed",
                            copy,
                            || Mark::Plain,
                            || false,
                        ))
                },
            )
            .estimated_item_size(list_rows::pitch(size, ROW_TWO))
            .h(move || px(list_rows::pitch(size, ROW_TWO)().0 * 2.0))
        },
    )
}

fn localized_indirect(v: &repair_model::IndirectEffect) -> bool {
    v.before.as_ref().is_none_or(localized_target)
        && (v.availability_unknown || v.after.as_ref().is_none_or(localized_target))
}

fn indirect_detail(v: &repair_model::IndirectEffect) -> Detail {
    let text = format!(
        "{} → {}",
        v.before.as_ref().map(target).unwrap_or_default(),
        if v.availability_unknown {
            tr("Availability is not verified").into()
        } else {
            v.after.as_ref().map(target).unwrap_or_default()
        }
    );
    if localized_indirect(v) {
        Detail::Localized(text)
    } else {
        Detail::Native(text)
    }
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
                    let name = move || item().map(|v| v.name).unwrap_or_default();
                    let copy = computed(move || {
                        item()
                            .as_ref()
                            .map(indirect_detail)
                            .unwrap_or_else(|| Detail::Native(String::new()))
                    });
                    list_rows::row(size, ROW_TWO, || Mark::of(false, false))
                        .test_id("guide-repair-indirect-row")
                        .label(name)
                        .accessibility_description(move || copy.get().text())
                        .child(ui_kit::label(size, name))
                        .child(detail_label(
                            size,
                            "guide-repair-indirect",
                            copy,
                            || Mark::Plain,
                            || false,
                        ))
                },
            )
            .estimated_item_size(list_rows::pitch(size, ROW_TWO))
            .h(move || px(list_rows::pitch(size, ROW_TWO)().0 * 2.0))
        },
    )
}

#[cfg(any(test, not(patina_embedded_ui)))]
fn rows(store: GuideRepairStore, kit: Kit, touch: TouchHook, size: Scale) -> impl IntoElement {
    let visible_rows = computed(move || store.read_screen(|s| s.rows()).unwrap_or_default());
    let focused = computed(move || store.focused_index());
    row_list(store, kit, touch, size, visible_rows, focused)
}

fn row_key(row: &Row) -> String {
    match row {
        Row::Mapping(key) => format!("mapping:{}:{}", key.source.0, key.content.as_str()),
        Row::Remove(key) => format!("remove:{}:{}", key.source.0, key.content.as_str()),
        Row::History(id) => format!("history:{id}"),
        // The remaining row variants have no payload and occur once per screen.
        _ => format!("{row:?}"),
    }
}

fn row_list(
    store: GuideRepairStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    visible_rows: Memo<Vec<Row>>,
    focused: Memo<Option<usize>>,
) -> impl IntoElement {
    let list = element_ref();
    effect(move || {
        if let Some(index) = focused.get()
            && kit.keys_shown()
        {
            list.scroll_to_index(index as u32, percentage(0.5), px(0.0), false);
        }
    });
    nsh_core::element::list(
        move || visible_rows.with(Vec::len),
        move |at| {
            let identity =
                computed(move || visible_rows.with(|items| items.get(at.index()).cloned()));
            // NSH can recycle the cell even when a keyed logical row vanishes.
            // Give the pressable child its own key so a pending release cannot
            // be delivered to a different row when that cell is rebound.
            dynamic(move || {
                identity.get().map(|row| {
                    let key = row_key(&row);
                    let row = stored(row);
                    let mark = move || {
                        Mark::of(
                            kit.keys_shown()
                                && store
                                    .read_screen(|s| row.with(|r| s.focus == *r))
                                    .unwrap_or(false),
                            false,
                        )
                    };
                    let checked = move || {
                        row.with(|r| {
                            let Row::Mapping(key) = r else { return None };
                            Some(
                                store
                                    .read_screen(|s| {
                                        s.request
                                            .mappings
                                            .iter()
                                            .find(|r| r.channel == *key)
                                            .is_some_and(|r| r.replace_explicit)
                                    })
                                    .unwrap_or(false),
                            )
                        })
                    };
                    let name = move || row.with(|r| title(store, r));
                    let description = move || row.with(|r| detail(store, r));
                    let native_title =
                        move || ui_kit::label(size, name).text_color(move || mark().text());
                    let native_detail = move || {
                        ui_kit::detail(size, description).text_color(move || mark().secondary())
                    };
                    // Mapping and removal titles include provider names. The
                    // history label uses the localized time, never the commit ID.
                    let body = match row.with(|r| match r {
                        Row::Mapping(_) | Row::Remove(_) => None,
                        Row::History(_) => Some("guide-repair-history"),
                        _ => Some("guide-repair-action"),
                    }) {
                        None => view()
                            .child(native_title())
                            .child(detail_label(
                                size,
                                "guide-repair-mapping",
                                computed(move || row.with(|r| row_detail(store, r))),
                                mark,
                                move || checked() == Some(true),
                            ))
                            .into_element(),
                        Some(role) => paint(
                            move || {
                                row.with(|r| DisplayRow {
                                    role: role.into(),
                                    title: title(store, r),
                                    detail: detail(store, r),
                                    focused: mark() == Mark::Focused,
                                    destructive: matches!(r, Row::Clear),
                                    font_size: size.text_px(LIST_ITEM).0,
                                    detail_size: size.text_px(LIST_SECONDARY).0,
                                    ..Default::default()
                                })
                            },
                            move || view().child(native_title()).child(native_detail()),
                        ),
                    };
                    list_rows::row(size, ROW_TWO, mark)
                        .key(key)
                        .test_id("guide-repair-row")
                        .label(name)
                        .accessibility_description(description)
                        .role(if row.with(|r| matches!(r, Row::Mapping(_))) {
                            AccessibilityRole::Checkbox
                        } else {
                            AccessibilityRole::Button
                        })
                        .accessibility_state(move || AccessibilityState {
                            checked: checked()
                                .map(|v| if v { Checked::True } else { Checked::False }),
                            ..Default::default()
                        })
                        .child(body)
                        .on_press(move || {
                            let Some(row) = row.try_with(|r| r.clone()) else {
                                return;
                            };
                            if visible_rows.with_untracked(|rows| rows.contains(&row)) {
                                touch.notify();
                                store.activate(row);
                            }
                        })
                })
            })
        },
    )
    .key_at(move |index| visible_rows.with(|rows| rows.get(index).map(row_key)))
    .estimated_item_size(move || size.px(ROW_TWO))
    .element_ref(&list)
    .flex_1()
}

#[cfg(any(test, not(patina_embedded_ui)))]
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
                                .read_screen(|s| s.verification.as_ref().map(verification_text))
                                .flatten()
                                .unwrap_or_default()
                        })
                    },
                ))
                .child(rows(store, kit, touch, size))
        },
    )
}

#[cfg(feature = "mixed-screens")]
fn virtualized_rows(
    store: GuideRepairStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    let visible_rows = computed(move || {
        store
            .read_screen(|s| {
                s.rows()
                    .into_iter()
                    .filter(model::is_virtualized_row)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    });
    let focused = computed(move || {
        let focus = store.read_screen(|s| s.focus.clone())?;
        visible_rows.with(|list| list.iter().position(|r| *r == focus))
    });
    row_list(store, kit, touch, size, visible_rows, focused)
}

#[cfg(feature = "mixed-screens")]
pub(crate) type GuideRepairRenderer = Prop<Option<Renderer<model::GuideRepairFrame>>>;

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_layer(
    render: Option<GuideRepairRenderer>,
    bind: impl Fn(model::Model) -> Memo<model::GuideRepairFrame> + Copy + 'static,
    covered: impl Fn() -> bool + Copy + 'static,
    store: GuideRepairStore,
    kit: Kit,
    touch: TouchHook,
) -> impl IntoElement {
    #[cfg(all(patina_embedded_ui, not(test)))]
    let fallback = move || {
        when(
            move || store.is_open(),
            move || crate::kit::missing_renderer(covered),
        )
    };
    #[cfg(any(test, not(patina_embedded_ui)))]
    let fallback = move || layer(store, kit, touch, covered);

    if let Some(render) = render {
        let size = Scale::new();
        return when(
            move || render.get().is_some() && store.is_open(),
            move || {
                let frame = bind(model::Model::mount(store, kit, covered));
                ui_kit::screen_kit(kit, size)
                    .test_id("guide-repair-screen")
                    .accessibility_elements_hidden(covered)
                    .child(dynamic(move || {
                        let render = render.get()?;
                        let frame = frame.get();
                        frame.open.then(|| {
                            let key = format!("guide-repair:{}:{}", frame.surface, frame.mount);
                            render.render(key, frame).w(percentage(1.0))
                        })
                    }))
                    .child(indirect(store, size))
                    .child(virtualized_rows(store, kit, touch, size))
            },
        )
        .otherwise(fallback)
        .into_element();
    }
    fallback().into_element()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use iptv_epg::FeedId;
    use iptv_library::inspection::{
        CandidateRef, ChannelInfo, ChannelRef, InspectionError, ProbeEvidence, ProbeId, TimeWindow,
    };
    use iptv_library::{SourceId, guide_repair as model};
    use nsh_core::{EventKind, EventPayload};

    use super::*;
    use crate::kit::facts::{InputFacts, ThemeFacts};
    use crate::stores::fakes::guide_repair::{FakeGuideRepairPort, FakeGuideRepairState};
    use crate::stores::guide_repair::GuideRepairHooks;
    use crate::stores::ports::{BoxFuture, NoticePort, StoreNotice, TaskPort};
    use crate::test_support::headless::Headless;

    struct ReadyTasks;
    impl TaskPort for ReadyTasks {
        fn spawn(&self, mut task: BoxFuture<()>) {
            let _ = task
                .as_mut()
                .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()));
        }
    }
    struct Quiet;
    impl NoticePort for Quiet {
        fn notify(&self, _notice: StoreNotice) {}
    }

    const WINDOW: TimeWindow = TimeWindow {
        from: 1_700_000_000,
        to: 1_700_003_600,
    };

    fn key(id: &str) -> ChannelRef {
        ChannelRef {
            source: SourceId(1),
            content: iptv_providers::ContentId::from_stored(id),
        }
    }

    fn info(id: &str, name: &str, choice: Choice) -> ChannelInfo {
        ChannelInfo {
            key: key(id),
            name: name.into(),
            number: None,
            hidden: false,
            blocked: false,
            epg_id: None,
            epg_name: None,
            choice,
        }
    }

    fn configured(epg_channel: &str) -> repair_model::Target {
        repair_model::Target::Configured(CandidateRef {
            source: SourceId(1),
            feed: FeedId(4),
            incarnation: "generated".into(),
            epg_channel: epg_channel.into(),
        })
    }

    #[test]
    fn indirect_ids_stay_native_even_when_the_target_looks_like_a_label() {
        let mut item = model::IndirectEffect {
            channel: key("synthetic"),
            name: "Synthetic".into(),
            before: Some(model::Target::Automatic),
            after: Some(configured("Automatic")),
            timing_changed: false,
            availability_unknown: false,
        };
        assert!(!localized_indirect(&item));
        item.availability_unknown = true;
        assert!(localized_indirect(&item));
        item.before = Some(configured("before.id"));
        assert!(!localized_indirect(&item));
    }

    fn commit(id: &str, undone: bool) -> repair_model::Commit {
        repair_model::Commit {
            id: id.into(),
            source: SourceId(1),
            created_at: WINDOW.from,
            undo_expires_at: WINDOW.to,
            undone,
            revisions: repair_model::Revisions {
                mapping: 1,
                configuration: 1,
            },
            added_feeds: Vec::new(),
        }
    }

    fn outcome(effective: repair_model::Effective, undone: bool) -> repair_model::Outcome {
        repair_model::Outcome {
            commit: commit("generated-commit", undone),
            configuration_committed: true,
            mapping_saved: true,
            effective,
            verification_pending: true,
            operation: "generated-operation".into(),
        }
    }

    fn preview() -> repair_model::Preview {
        repair_model::Preview {
            id: "generated-plan".into(),
            digest: [3; 32],
            source: SourceId(1),
            created_at: WINDOW.from,
            expires_at: WINDOW.to,
            mapping_count: 2,
            indirect_count: 5,
            indirect_complete: true,
            mappings: vec![repair_model::MappingPreview {
                channel: key("channel-a"),
                name: "Generated Channel A".into(),
                before: Choice::Channel {
                    feed: FeedId(4),
                    epg_channel: "previewed.before".into(),
                },
                after: configured("generated.after"),
                explicit_replacement: true,
            }],
            feeds: Vec::new(),
            indirect: Vec::new(),
            next_mapping: None,
            next_indirect: None,
            expires_on_owner_close: true,
        }
    }

    /// The repair screen over a fake port that `setup` prepares and acts on
    /// before the first frame. A "Next failure" button fails the next
    /// preview with the next of [`FAILURES`].
    fn fixture(setup: fn(&FakeGuideRepairState, GuideRepairStore)) -> impl IntoElement {
        let state = Rc::new(FakeGuideRepairState::default());
        let store = GuideRepairStore::new(
            FakeGuideRepairPort {
                state: Rc::clone(&state),
            },
            ReadyTasks,
            Quiet,
            GuideRepairHooks {
                protected_settings_if: Rc::new(|current, run| {
                    if current() {
                        run();
                    }
                }),
                dismiss_inspection_input: Rc::new(|| {}),
                inspection_cancel_token: Rc::new(|| None),
            },
        );
        setup(&state, store);
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
        );
        let failures = Cell::new(0);
        view()
            .w(px(1280.))
            .h(px(2000.))
            .child(text("Next failure").on_press(move || {
                let at = failures.get();
                failures.set(at + 1);
                *state.preview.borrow_mut() = Some(Err(FAILURES[at % FAILURES.len()].0.clone()));
                store.activate(Row::Preview);
            }))
            .child(layer(store, kit, TouchHook::new(|| {}), || false))
    }

    fn start<C: nsh_core::element::Component + 'static>() -> Headless
    where
        C::Props: Default,
    {
        let config = nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<C>());
        Headless::start_controlled(config).unwrap()
    }

    /// Presses the fixture's own button (under the full-screen layer, so by its node).
    fn press_button(app: &mut Headless, label: &str) {
        let button = app
            .screen()
            .layout_nodes()
            .into_iter()
            .find(|n| n.text.as_ref().is_some_and(|t| t.text.text == label))
            .unwrap()
            .id;
        app.engine()
            .control()
            .dispatch_event(button, EventKind::Press, EventPayload::None);
        app.settle();
    }

    fn draft(state: &FakeGuideRepairState, store: GuideRepairStore) {
        *state.channel.borrow_mut() = Some(info(
            "channel-a",
            "Generated Channel A",
            Choice::Channel {
                feed: FeedId(4),
                epg_channel: "saved.before".into(),
            },
        ));
        store.add(key("channel-a"), configured("generated.after"), WINDOW);
    }

    #[component]
    fn DraftFixture() -> impl IntoElement {
        fixture(draft)
    }

    /// A selected channel reads as what its saved choice becomes, offers its
    /// removal, and is a checkbox for "replace this saved choice" that a
    /// press turns on.
    #[test]
    fn a_selected_channel_shows_its_change_and_a_press_allows_the_replacement() {
        let mut app = start::<DraftFixture>();
        app.wait_for("text:Generated Channel A").unwrap();
        assert!(
            app.screen()
                .shows("saved.before → generated.after · Allow replacing this saved choice"),
            "{:?}",
            app.screen().texts()
        );
        assert!(app.screen().shows("Remove · Generated Channel A"));
        let row = "id:guide-repair-screen >> role:checkbox";
        assert_eq!(
            app.screen().accessibility_state(row).unwrap().checked,
            Some(Checked::False)
        );
        app.press("text:Generated Channel A").unwrap();
        app.settle();
        assert_eq!(
            app.screen().accessibility_state(row).unwrap().checked,
            Some(Checked::True),
            "the press allows replacing the saved choice"
        );
    }

    fn automatic(state: &FakeGuideRepairState, store: GuideRepairStore) {
        *state.channel.borrow_mut() = Some(info("channel-a", "Generated A", Choice::NoGuide));
        store.add(key("channel-a"), model::Target::Automatic, WINDOW);
        *state.channel.borrow_mut() = Some(info("channel-b", "Generated B", Choice::Automatic));
        store.add(key("channel-b"), model::Target::NoGuide, WINDOW);
        *state.channel.borrow_mut() = Some(info("channel-c", "Generated C", Choice::Automatic));
        store.add(
            key("channel-c"),
            model::Target::Staged {
                evidence: ProbeEvidence {
                    stage: ProbeId("generated-probe".into()),
                    source: SourceId(1),
                    feed: None,
                    incarnation: "generated".into(),
                    digest: [1; 32],
                    expires_at: WINDOW.to,
                },
                epg_channel: "staged.channel".into(),
                addition: None,
            },
            WINDOW,
        );
    }

    #[component]
    fn AutomaticFixture() -> impl IntoElement {
        fixture(automatic)
    }

    /// "Automatic" and "No guide data" name the saved choice and the target
    /// in words, never as an empty guide channel; a target from a source not
    /// yet added reads as its guide channel.
    #[test]
    fn automatic_and_no_guide_read_as_words() {
        let mut app = start::<AutomaticFixture>();
        app.wait_for("text:Generated B").unwrap();
        let screen = app.screen();
        assert!(
            screen.shows("No guide data → Automatic · Allow replacing this saved choice"),
            "{:?}",
            screen.texts()
        );
        assert!(screen.shows("Automatic → No guide data · Allow replacing this saved choice"));
        assert!(
            screen.shows("Automatic → staged.channel · Allow replacing this saved choice"),
            "{:?}",
            screen.texts()
        );
    }

    fn previewed(state: &FakeGuideRepairState, store: GuideRepairStore) {
        draft(state, store);
        let mut plan = preview();
        plan.indirect_complete = false;
        plan.next_mapping = Some(200);
        plan.feeds = vec![
            model::FeedPreview {
                feed: Some(FeedId(4)),
                name: String::new(),
                before_position: Some(0),
                after_position: Some(2),
                before_enabled: Some(true),
                after_enabled: Some(false),
                before_shift_minutes: Some(0),
                after_shift_minutes: Some(30),
                added: false,
                removed: false,
            },
            // As the runtime previews an added source: no before side.
            model::FeedPreview {
                feed: None,
                name: "Generated Feed".into(),
                before_position: None,
                after_position: Some(2),
                before_enabled: None,
                after_enabled: Some(true),
                before_shift_minutes: None,
                after_shift_minutes: Some(30),
                added: true,
                removed: false,
            },
            // As it previews a removed source: no after side.
            model::FeedPreview {
                feed: Some(FeedId(5)),
                name: "Generated Removed".into(),
                before_position: Some(0),
                after_position: None,
                before_enabled: Some(true),
                after_enabled: None,
                before_shift_minutes: Some(0),
                after_shift_minutes: None,
                added: false,
                removed: true,
            },
        ];
        plan.indirect = vec![
            model::IndirectEffect {
                channel: key("channel-c"),
                name: "Generated Neighbour".into(),
                before: Some(model::Target::NoGuide),
                after: Some(configured("generated.neighbour")),
                timing_changed: false,
                availability_unknown: false,
            },
            model::IndirectEffect {
                channel: key("channel-d"),
                name: "Generated Unknown".into(),
                before: Some(model::Target::Automatic),
                after: Some(configured("never.shown")),
                timing_changed: false,
                availability_unknown: true,
            },
        ];
        *state.preview.borrow_mut() = Some(Ok(plan));
    }

    #[component]
    fn PreviewFixture() -> impl IntoElement {
        fixture(previewed)
    }

    /// The preview counts the changes, lists each guide source change with
    /// one-based positions (an unnamed source by its kind, and an added or
    /// removed one without the side it lacks), lists the other
    /// channels affected (or says their availability is unverified), warns
    /// when the preview may be incomplete, and reads "before" from the plan.
    #[test]
    fn a_preview_lists_source_and_neighbour_changes_and_warns_when_incomplete() {
        let mut app = start::<PreviewFixture>();
        app.wait_for("text:Preview guide changes").unwrap();
        app.press("text:Preview guide changes").unwrap();
        app.wait_for("id:guide-repair-preview").unwrap();
        let screen = app.screen();
        let texts = screen.texts();
        assert!(
            screen.shows("Guide data: 2 · Other channels affected: 5"),
            "{texts:?}"
        );
        assert!(
            screen.shows("Guide sources"),
            "an unnamed source: {texts:?}"
        );
        assert!(screen.shows("On → Off · 0 → 30 · #1 → #3"), "{texts:?}");
        assert!(screen.shows("Generated Feed"));
        assert!(
            screen.shows("Add → On · 30 · #3"),
            "an added source has no before side: {texts:?}"
        );
        assert!(screen.shows("Generated Removed"));
        assert!(
            screen.shows("On → Remove · 0 · #1"),
            "a removed source has no after side: {texts:?}"
        );
        assert!(screen.shows("Generated Neighbour"));
        assert!(
            screen.shows("No guide data → generated.neighbour"),
            "{texts:?}"
        );
        assert!(
            screen.shows("Automatic → Availability is not verified"),
            "{texts:?}"
        );
        assert!(!texts.iter().any(|t| t.contains("never.shown")));
        assert!(
            screen.shows("Some guide inputs are unavailable; preview effects may be incomplete")
        );
        assert!(
            screen.shows("previewed.before → generated.after · Allow replacing this saved choice"),
            "before is the plan's, not the inspected one: {texts:?}"
        );
        assert!(screen.shows("Next"), "more mappings page: {texts:?}");
    }

    /// Each failure of a step, in the order the fixture's button raises them,
    /// with the words the screen must show for it.
    const FAILURES: [(model::Error, &str); 10] = [
        (
            model::Error::Conflict(Vec::new()),
            "Guide changes conflict; inspect again",
        ),
        (model::Error::UndoExpired, "Undo is no longer available"),
        (
            model::Error::CompletionUnknown {
                operation: String::new(),
            },
            "Save outcome is unknown; check status",
        ),
        (
            model::Error::PlanExpired,
            "Guide evidence changed; inspect again",
        ),
        (
            model::Error::PlanMissing,
            "Guide evidence changed; inspect again",
        ),
        (
            model::Error::WrongDigest,
            "Guide evidence changed; inspect again",
        ),
        (
            model::Error::Inspection(InspectionError::Deadline),
            "The request timed out",
        ),
        (model::Error::Canceled, "Canceled"),
        (model::Error::Storage, "Guide changes could not be saved"),
        (model::Error::Busy, "Guide changes could not be saved"),
    ];

    /// A failed step is shown as the reason the viewer can act on, one
    /// message per kind of failure.
    #[test]
    fn each_failure_reads_as_its_own_message() {
        let mut app = start::<DraftFixture>();
        app.wait_for("text:Generated Channel A").unwrap();
        for (error, words) in FAILURES {
            press_button(&mut app, "Next failure");
            let shown = app.screen().texts();
            assert!(
                shown.contains(&words),
                "{error:?} should read {words:?}: {shown:?}"
            );
        }
    }

    fn applied(state: &FakeGuideRepairState, store: GuideRepairStore) {
        draft(state, store);
        *state.preview.borrow_mut() = Some(Ok(preview()));
        *state.applied.borrow_mut() = Some(Ok(outcome(model::Effective::Failed, false)));
        store.activate(Row::Preview);
    }

    #[component]
    fn RefreshFailedFixture() -> impl IntoElement {
        fixture(applied)
    }

    /// Saved choices whose guide refresh failed say so, and the screen then
    /// offers status, verification, undo and cancel instead of the draft.
    #[test]
    fn saved_choices_say_when_the_guide_refresh_failed() {
        let mut app = start::<RefreshFailedFixture>();
        app.wait_for("text:Apply guide changes").unwrap();
        app.press("text:Apply guide changes").unwrap();
        app.wait_for("id:guide-repair-outcome").unwrap();
        let screen = app.screen();
        assert!(
            screen.shows("Guide choices saved; guide refresh failed"),
            "{:?}",
            screen.texts()
        );
        for row in [
            "Check repair status",
            "Verify guide changes",
            "Undo guide changes",
            "Cancel",
            "Saved choices remain",
        ] {
            assert!(screen.shows(row), "{row}: {:?}", screen.texts());
        }
        assert!(!screen.shows("Apply guide changes"));
    }

    fn verifiable(state: &FakeGuideRepairState, store: GuideRepairStore) {
        draft(state, store);
        *state.preview.borrow_mut() = Some(Ok(preview()));
        store.activate(Row::Preview);
        *state.applied.borrow_mut() = Some(Ok(outcome(model::Effective::Pending, false)));
        *state.verified.borrow_mut() = Some(Ok(model::Verification {
            commit: "generated-commit".into(),
            source: SourceId(1),
            examined: model::Revisions {
                mapping: 1,
                configuration: 1,
            },
            evidence_revision: "generated".into(),
            current_evidence_revision: "generated".into(),
            expected: model::Revisions {
                mapping: 1,
                configuration: 1,
            },
            current: model::Revisions {
                mapping: 1,
                configuration: 1,
            },
            window: WINDOW,
            channels: 4,
            programs_available: 3,
            covered_seconds: 3_600,
            identity_unresolved: false,
            current_revision: true,
            configuration_effective: true,
            verified_coverage: true,
        }));
        *state.undone.borrow_mut() = Some(Ok(outcome(model::Effective::Installed, true)));
    }

    #[component]
    fn VerifyFixture() -> impl IntoElement {
        fixture(verifiable)
    }

    /// Saved choices wait for verification; verifying reports how many
    /// channels have programs, and undoing says so and stops offering undo.
    #[test]
    fn saved_choices_can_be_verified_then_undone() {
        let mut app = start::<VerifyFixture>();
        app.wait_for("text:Apply guide changes").unwrap();
        app.press("text:Apply guide changes").unwrap();
        app.wait_for("text:Guide choices saved; verification pending")
            .unwrap();
        assert!(!app.screen().shows("Program coverage available: 3 / 4"));
        app.press("text:Verify guide changes").unwrap();
        app.wait_for("text:Guide coverage verified").unwrap();
        assert!(
            app.screen().shows("Program coverage available: 3 / 4"),
            "{:?}",
            app.screen().texts()
        );
        app.press("text:Undo guide changes").unwrap();
        app.wait_for("text:Guide changes undone").unwrap();
        assert!(!app.screen().shows("Undo guide changes"));
    }

    fn history(state: &FakeGuideRepairState, store: GuideRepairStore) {
        state
            .recent
            .borrow_mut()
            .push(commit("generated-earlier", false));
        state.now_unix.set(WINDOW.from);
        store.history(SourceId(1), WINDOW);
    }

    #[component]
    fn HistoryFixture() -> impl IntoElement {
        fixture(history)
    }

    /// Earlier repairs are listed by when they were made, and the Back row
    /// closes the screen.
    #[test]
    fn earlier_repairs_are_listed_and_back_closes_the_screen() {
        let mut app = start::<HistoryFixture>();
        app.wait_for("id:guide-repair-screen").unwrap();
        let screen = app.screen();
        assert!(
            screen.texts().iter().any(|t| t.starts_with("History · ")),
            "{:?}",
            screen.texts()
        );
        app.press("text:Back").unwrap();
        app.wait_for_gone("id:guide-repair-screen", nsh_testing::WAIT)
            .unwrap();
    }

    #[cfg(feature = "mixed-screens")]
    #[component]
    fn MixedFallbackFixture() -> impl IntoElement {
        let state = Rc::new(FakeGuideRepairState::default());
        let store = GuideRepairStore::new(
            FakeGuideRepairPort {
                state: Rc::clone(&state),
            },
            ReadyTasks,
            Quiet,
            GuideRepairHooks {
                protected_settings_if: Rc::new(|current, run| {
                    if current() {
                        run();
                    }
                }),
                dismiss_inspection_input: Rc::new(|| {}),
                inspection_cancel_token: Rc::new(|| None),
            },
        );
        *state.channel.borrow_mut() =
            Some(info("channel-a", "Generated Channel A", Choice::Automatic));
        store.add(key("channel-a"), configured("generated.after"), WINDOW);
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Keys)),
        );
        let touch = TouchHook::new(|| {});
        mixed_layer(
            None,
            |_| computed(super::model::GuideRepairFrame::default),
            || false,
            store,
            kit,
            touch,
        )
    }

    /// When no TSX slot is provided (e.g. a fallback fixture omitting the slot),
    /// mixed_layer falls back cleanly to the native Rust Guide Repair screen.
    #[cfg(feature = "mixed-screens")]
    #[test]
    fn mixed_layer_falls_back_to_native_when_slot_is_absent() {
        let mut app = start::<MixedFallbackFixture>();
        app.wait_for("id:guide-repair-screen").unwrap();
        app.wait_for("text:Preview guide changes").unwrap();
        app.press("text:Back").unwrap();
        app.wait_for_gone("id:guide-repair-screen", nsh_testing::WAIT)
            .unwrap();
    }

    #[cfg(feature = "mixed-screens")]
    fn row_identity_fixture(mixed: bool, paged: bool) -> impl IntoElement {
        let state = Rc::new(FakeGuideRepairState::default());
        let store = GuideRepairStore::new(
            FakeGuideRepairPort {
                state: Rc::clone(&state),
            },
            ReadyTasks,
            Quiet,
            GuideRepairHooks {
                protected_settings_if: Rc::new(|current, run| {
                    if current() {
                        run();
                    }
                }),
                dismiss_inspection_input: Rc::new(|| {}),
                inspection_cancel_token: Rc::new(|| None),
            },
        );
        if paged {
            let total = model::MAX_MAPPING_CHANGES;
            let limit = model::MAX_PREVIEW_PAGE;
            let mappings: Vec<_> = (1..=total)
                .map(|i| {
                    let id = format!("channel-{i}");
                    let name = format!("Generated page channel {i}");
                    *state.channel.borrow_mut() = Some(info(&id, &name, Choice::Automatic));
                    store.add(key(&id), configured("generated.epg"), WINDOW);
                    model::MappingPreview {
                        channel: key(&id),
                        name,
                        before: Choice::Automatic,
                        after: configured("generated.epg"),
                        explicit_replacement: false,
                    }
                })
                .collect();
            let page = |offset| {
                let mut plan = preview();
                plan.mapping_count = total;
                plan.indirect_count = 0;
                plan.mappings = mappings.iter().skip(offset).take(limit).cloned().collect();
                plan.next_mapping = (offset + limit < total).then_some(offset + limit);
                plan
            };
            *state.preview.borrow_mut() = Some(Ok(page(0)));
            *state.page.borrow_mut() = Some(Ok(page(limit)));
            store.activate(Row::Preview);
        } else {
            for (id, name) in [("channel-a", "Generated A"), ("channel-b", "Generated B")] {
                *state.channel.borrow_mut() = Some(info(id, name, Choice::Automatic));
                store.add(key(id), configured("generated.epg"), WINDOW);
            }
        }
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
        );
        view()
            .flex_1()
            .child(text("Change rows independently").on_press(move || {
                if paged {
                    store.activate(Row::MoreMappings);
                } else {
                    store.activate(Row::Remove(key("channel-a")));
                }
            }))
            .child(text(move || {
                format!("Pending mappings: {}", store.pending_repairs())
            }))
            .child(text(move || {
                let target = key(if paged { "channel-201" } else { "channel-b" });
                let present = store
                    .read_screen(|s| s.request.mappings.iter().any(|r| r.channel == target))
                    .unwrap_or(false);
                format!("Target present: {present}")
            }))
            .child(if mixed {
                virtualized_rows(store, kit, TouchHook::new(|| {}), Scale::new()).into_element()
            } else {
                rows(store, kit, TouchHook::new(|| {}), Scale::new()).into_element()
            })
    }

    #[cfg(feature = "mixed-screens")]
    #[component]
    fn MixedRowIdentityFixture() -> impl IntoElement {
        row_identity_fixture(true, false)
    }

    #[cfg(feature = "mixed-screens")]
    #[component]
    fn NativeRowIdentityFixture() -> impl IntoElement {
        row_identity_fixture(false, false)
    }

    #[cfg(feature = "mixed-screens")]
    fn check_delayed_row_press(mut app: Headless, first: &str, second: &str, pending: usize) {
        app.wait_for(first).unwrap();
        app.wait_for("text:Target present: true").unwrap();
        // The row owns the gesture even when the title is nested in a renderer.
        let name = first.strip_prefix("text:").unwrap();
        let held = app.screen().id(&format!("label:{name}")).unwrap();
        let nodes = app.screen().layout_nodes();
        assert!(
            nodes
                .iter()
                .any(|n| n.id == held && n.test_id.as_deref() == Some("guide-repair-row"))
        );
        app.engine()
            .control()
            .dispatch_event(held, EventKind::PressDown, EventPayload::None);
        // Another input replaces the visible row while the press is held.
        // The pending release must not act on the new row at that position.
        press_button(&mut app, "Change rows independently");
        app.wait_for_gone(first, nsh_testing::WAIT).unwrap();
        app.wait_for(second).unwrap();
        app.wait_for(&format!("text:Pending mappings: {pending}"))
            .unwrap();
        for kind in [EventKind::PressUp, EventKind::Press] {
            app.engine()
                .control()
                .dispatch_event(held, kind, EventPayload::None);
        }
        app.settle();
        assert!(
            app.screen().shows("Target present: true"),
            "the delayed press removed a different mapping"
        );
        // A fresh press on the new target still performs the ordinary removal.
        app.press(second).unwrap();
        app.wait_for("text:Target present: false").unwrap();
        app.wait_for(&format!("text:Pending mappings: {}", pending - 1))
            .unwrap();
    }

    #[cfg(feature = "mixed-screens")]
    #[test]
    fn a_delayed_virtual_repair_row_press_cannot_remove_a_different_mapping() {
        check_delayed_row_press(
            start::<MixedRowIdentityFixture>(),
            "text:Remove · Generated A",
            "text:Remove · Generated B",
            1,
        );
    }

    #[cfg(feature = "mixed-screens")]
    #[test]
    fn a_delayed_native_repair_row_press_cannot_remove_a_different_mapping() {
        check_delayed_row_press(
            start::<NativeRowIdentityFixture>(),
            "text:Remove · Generated A",
            "text:Remove · Generated B",
            1,
        );
    }

    #[cfg(feature = "mixed-screens")]
    #[component]
    fn MixedPageIdentityFixture() -> impl IntoElement {
        row_identity_fixture(true, true)
    }

    #[cfg(feature = "mixed-screens")]
    #[test]
    fn a_delayed_virtual_repair_row_press_cannot_retarget_on_same_count_page_turn() {
        check_delayed_row_press(
            start::<MixedPageIdentityFixture>(),
            "text:Remove · Generated page channel 1",
            "text:Remove · Generated page channel 201",
            model::MAX_MAPPING_CHANGES,
        );
    }

    #[cfg(feature = "mixed-screens")]
    #[component]
    fn MixedNarrowFeedsFixture() -> impl IntoElement {
        let state = Rc::new(FakeGuideRepairState::default());
        let store = GuideRepairStore::new(
            FakeGuideRepairPort {
                state: Rc::clone(&state),
            },
            ReadyTasks,
            Quiet,
            GuideRepairHooks {
                protected_settings_if: Rc::new(|current, run| {
                    if current() {
                        run();
                    }
                }),
                dismiss_inspection_input: Rc::new(|| {}),
                inspection_cancel_token: Rc::new(|| None),
            },
        );
        previewed(&state, store);
        store.activate(Row::Preview);
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
        );
        let touch = TouchHook::new(|| {});
        let renderer = Renderer::new(|frame: &super::model::GuideRepairFrame| {
            let mut panel = view()
                .test_id("tsx-guide-repair")
                .flex_col()
                .w(percentage(1.0));
            for row in &frame.rows {
                let mut item = view()
                    .test_id(&row.id)
                    .flex_col()
                    .child(text(row.title.clone()));
                if !row.subtitle.is_empty() {
                    item = item.child(text(row.subtitle.clone()));
                }
                panel = panel.child(item);
            }
            panel.into_element()
        });
        view().w(px(390.0)).h(px(844.0)).child(mixed_layer(
            Some(Prop::new(Some(renderer))),
            move |m| crate::mixed::bind_guide_repair(0, m, touch),
            || false,
            store,
            kit,
            touch,
        ))
    }

    #[cfg(feature = "mixed-screens")]
    #[test]
    fn mixed_layer_renders_feeds_in_renderer_without_duplicate_native_feeds_at_narrow_width() {
        let config = nsh_engine::EngineConfig {
            viewport: Size::new(px(390.0), px(844.0)),
            ..nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<MixedNarrowFeedsFixture>())
        };
        let mut app = Headless::start_controlled(config).unwrap();
        app.wait_for("id:guide-repair-screen >> id:tsx-guide-repair >> id:guide-repair-feed")
            .unwrap();
        let screen = app.screen();
        assert!(screen.shows("Guide data: 2 · Other channels affected: 5"));
        assert!(screen.shows("Generated Feed"));
        assert!(screen.shows("Add → On · 30 · #3"));
        assert!(screen.shows("Generated Removed"));
        assert!(screen.shows("On → Remove · 0 · #1"));
        assert!(screen.shows("Guide sources"));
        assert!(screen.shows("On → Off · 0 → 30 · #1 → #3"));
        // Exactly 3 projected feeds inside tsx-guide-repair; no duplicate native feeds list.
        assert!(
            screen
                .matches(
                    "id:guide-repair-screen >> id:tsx-guide-repair >> id:guide-repair-feed >> nth=2"
                )
                .unwrap()
        );
        assert!(
            !screen
                .matches("id:guide-repair-screen >> id:guide-repair-feed >> nth=3")
                .unwrap(),
            "mixed_layer must not render a duplicate native feeds list alongside the TSX renderer"
        );
        // Virtualized indirect neighbour rows stay native below the TSX summary.
        assert!(
            screen
                .matches("id:guide-repair-screen >> id:guide-repair-indirect-row")
                .unwrap()
        );
    }
}
