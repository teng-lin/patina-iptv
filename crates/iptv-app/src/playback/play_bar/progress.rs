//! The play bar's interactive timeline (`line`) with start/end times for
//! catch-up and on-demand playback (press or drag seeks, `seek.rs`).

use std::cell::Cell;

use crate::kit::playback_schedule::PlaybackSchedule;
use crate::playback::seek::{SeekAction, SeekIdentity, SeekSpan};
use iptv_presentation::play_bar::Control;
use nsh_core::platform::Idiom;
use nsh_core::prelude::*;
use nsh_core::{TouchEvent, TouchPhase};

use crate::PlayingKind;
use crate::kit::clock::hms;
use crate::kit::facts::Kit;
use crate::kit::i18n::tr;
use crate::stores::play_bar::{PlayBarCommand, PlayBarStore};
use crate::theme::{RADIUS, RESTING_ALPHA, TEXT_SECONDARY_ALPHA};
use crate::wiring::schedule_clock::clock;
use crate::{Playback, tint};

const WHITE: u32 = 0xFFFFFF;
pub(super) const TIMELINE_HEIGHT: f32 = 20.0;

/// The program shown on the bar: the pending zap target when a channel switch
/// is waiting to tune, otherwise the currently playing live or replayed program.
pub(super) fn program(store: PlayBarStore) -> (usize, iptv_core::guide::Program) {
    let hooks = store.hooks();
    (hooks.guide_data)();
    let catalog = (hooks.catalog)();
    if (hooks.playback_kind)() == Playback::Live
        && let Some(channel) = (hooks.pending_channel)()
    {
        return (channel, catalog.program_at(channel, (hooks.focus_now)()));
    }
    let channel = (hooks.playing_channel)().unwrap_or(0);
    let program = (hooks.playback_kind)().program(&*catalog, channel, || (hooks.focus_now)());
    (channel, program)
}

/// The progress line with its times; in catch-up a press or a drag on it
/// seeks.
pub(super) fn line(store: PlayBarStore, kit: Kit) -> impl IntoElement {
    let hooks = store.hooks();
    let width = signal(0.0_f32);
    let playing_kind = hooks.playing_kind.clone();
    let on_demand_seekable = hooks.on_demand_seekable.clone();
    let catch_up = move || playing_kind() == PlayingKind::CatchUp || on_demand_seekable();
    let seek_elapsed_frac = hooks.seek_elapsed.clone();
    let focus_now_frac = hooks.focus_now.clone();
    let fraction = move || match seek_elapsed_frac() {
        Some((at, length)) => {
            if length > 0 {
                at as f32 / length as f32
            } else {
                0.0
            }
        }
        None => {
            let (_, p) = program(store);
            p.progress(focus_now_frac())
        }
    };
    let seek_elapsed_ends = hooks.seek_elapsed.clone();
    let ends = move || match seek_elapsed_ends() {
        Some((at, length)) => (
            hms(at),
            if length > 0 {
                hms(length)
            } else {
                "–:––".into()
            },
        ),
        None => {
            let (_, p) = program(store);
            (clock(p.start), clock(p.end))
        }
    };
    let seek_span = hooks.seek_span.clone();
    let seek_to = hooks.seek_to.clone();
    let drag = TimelineDrag::default();
    let seek = move |e: &TouchEvent| {
        if let Some(action) = drag.handle(e, width.get_untracked(), seek_span()) {
            seek_to(action);
            store.command(PlayBarCommand::Used);
        }
    };
    let accent = move || kit.with_theme(|t| rgb(t.accent.light));
    let time = move |s: Box<dyn Fn() -> String>| {
        text(s)
            .w(px(64.0))
            .number_of_lines(1)
            .text_center()
            .text_size(px(12.0))
            .text_color(tint(WHITE, TEXT_SECONDARY_ALPHA))
    };
    let touch_slop = if matches!(idiom(), Idiom::Desktop | Idiom::Tv) {
        0.0
    } else {
        8.0
    };
    let ends_start = ends.clone();
    let ends_label = ends.clone();
    let ends_end = ends;
    let fraction_w = fraction.clone();
    let fraction_left = fraction;
    let catch_up_dot = catch_up.clone();
    let catch_up_disabled = catch_up;
    let seek_timeline = hooks.seek_timeline.clone();
    view()
        .test_id("play-bar-time-line")
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(6.0))
        .child(time(Box::new(move || ends_start().0)))
        .child(
            view()
                .flex_1()
                .h(px(TIMELINE_HEIGHT))
                .justify_center()
                .on_layout(move |b: &Bounds<Points>| width.set(b.size.width.0))
                .child(
                    view()
                        .h(px(4.0))
                        .rounded(px(2.0))
                        .bg(tint(WHITE, RESTING_ALPHA * 2))
                        .child(
                            view()
                                .h_full()
                                .rounded(px(2.0))
                                .w(move || percentage(fraction_w()))
                                .bg(accent),
                        ),
                )
                .child(
                    // The playing place (catch-up: draggable).
                    view()
                        .absolute()
                        .top(px((TIMELINE_HEIGHT - 12.0) / 2.0))
                        .left(move || percentage(fraction_left()))
                        .ml(px(-6.0))
                        .w(px(12.0))
                        .h(px(12.0))
                        .rounded(px(6.0))
                        .bg(rgb(WHITE))
                        .opacity(move || if catch_up_dot() { 1.0_f32 } else { 0.0 }),
                )
                // On top, for presses and drags along the whole line.
                .child(
                    view()
                        .test_id("play-bar-seek")
                        .role(AccessibilityRole::Adjustable)
                        .label(move || {
                            let (a, b) = ends_label();
                            format!("{} · {a} / {b}", tr("Playback position"))
                        })
                        .accessibility_actions(vec![
                            nsh_core::AccessibilityActionDef {
                                name: "increment".into(),
                                label: None,
                            },
                            nsh_core::AccessibilityActionDef {
                                name: "decrement".into(),
                                label: None,
                            },
                        ])
                        .on_accessibility_action(move |action: &str| match action {
                            "increment" => seek_timeline(true),
                            "decrement" => seek_timeline(false),
                            _ => {}
                        })
                        .disabled(move || !catch_up_disabled())
                        .accessibility_state(move || AccessibilityState {
                            selected: super::focused(store, Control::Timeline),
                            ..Default::default()
                        })
                        .border(px(2.0))
                        .border_color(move || {
                            kit.with_theme(|t| {
                                tint(
                                    t.accent.light,
                                    if super::focused(store, Control::Timeline) {
                                        255
                                    } else {
                                        0
                                    },
                                )
                            })
                        })
                        .absolute()
                        .inset_0()
                        .hit_slop(EdgeInsets {
                            top: px(touch_slop),
                            bottom: px(touch_slop),
                            left: px(0.0),
                            right: px(0.0),
                        })
                        .rounded(px(RADIUS))
                        .on_touch(seek),
                ),
        )
        .child(time(Box::new(move || ends_end().1)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ActiveDrag {
    pointer: u32,
    identity: SeekIdentity,
}

/// Tracks the single active touch pointer and the [`SeekIdentity`] it began
/// dragging on, rejecting accidental secondary touches, stale releases after
/// playback replacement or archive program rollover, and dangling drafts on
/// cancel or malformed end.
#[derive(Default)]
struct TimelineDrag {
    active: Cell<Option<ActiveDrag>>,
}

impl TimelineDrag {
    fn handle(&self, e: &TouchEvent, width: f32, span: Option<SeekSpan>) -> Option<SeekAction> {
        let current = span.map(|s| s.identity);
        match e.phase {
            TouchPhase::Start => {
                let p = e.points.iter().find(|p| p.changed)?;
                let span = span?;
                if let Some(active) = self.active.get()
                    && active.identity == span.identity
                    && active.pointer != p.id
                {
                    return None;
                }
                self.active.set(Some(ActiveDrag {
                    pointer: p.id,
                    identity: span.identity,
                }));
                Some(SeekAction::Preview(seek_target(
                    p.location.x.0,
                    width,
                    span.length,
                    span.limit,
                )))
            }
            TouchPhase::Move => {
                let active = self.active.get()?;
                let p = e
                    .points
                    .iter()
                    .find(|p| p.id == active.pointer && p.changed)?;
                let span = span?;
                if span.identity != active.identity {
                    self.active.set(None);
                    return None;
                }
                Some(SeekAction::Preview(seek_target(
                    p.location.x.0,
                    width,
                    span.length,
                    span.limit,
                )))
            }
            TouchPhase::End => {
                let active = self.active.get()?;
                if let Some(p) = e
                    .points
                    .iter()
                    .find(|p| p.id == active.pointer && p.changed)
                {
                    self.active.set(None);
                    let span = span?;
                    if span.identity != active.identity {
                        return None;
                    }
                    return Some(SeekAction::Commit(seek_target(
                        p.location.x.0,
                        width,
                        span.length,
                        span.limit,
                    )));
                }
                // Another finger lifted while our active finger is still down.
                if e.points.iter().any(|p| p.id == active.pointer)
                    && e.points.iter().any(|p| p.changed && p.id != active.pointer)
                {
                    return None;
                }
                // No changed point for the active pointer at End: clear drag
                // and cancel any leftover draft on the same stream.
                self.active.set(None);
                (current == Some(active.identity)).then_some(SeekAction::Cancel)
            }
            TouchPhase::Cancel => {
                let active = self.active.get()?;
                if e.points
                    .iter()
                    .any(|p| p.id == active.pointer && !p.changed)
                    && e.points.iter().any(|p| p.changed && p.id != active.pointer)
                {
                    return None;
                }
                self.active.set(None);
                (current == Some(active.identity)).then_some(SeekAction::Cancel)
            }
        }
    }
}

/// Where a press `x` points into a progress bar `width` points wide seeks
/// to, in seconds into a program `length` seconds long, no further than
/// `limit` (what the archive holds so far).
fn seek_target(x: f32, width: f32, length: i32, limit: i32) -> i32 {
    // A NaN width seeks nowhere too.
    if width.is_nan() || width <= 0.0 || length <= 0 {
        return 0;
    }
    let fraction = (x / width).clamp(0.0, 1.0);
    ((fraction * length as f32).round() as i32).clamp(0, limit.clamp(0, length))
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;
    use std::time::Duration;

    use nsh_core::element::Root;
    use nsh_core::geometry::Point;
    use nsh_core::prelude::*;
    use nsh_core::{NodeId, PointerType, TouchEvent, TouchPhase, TouchPoint};
    use nsh_testing::{TouchAction, TouchPointer};

    use super::{SeekAction, SeekIdentity, SeekSpan, TimelineDrag, line, seek_target};
    use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
    use crate::stores::fakes::play_bar::{FakePlayBarPort, FakePlayBarState, hooks as fake_hooks};
    use crate::stores::play_bar::PlayBarStore;
    use crate::stores::window::FixtureStores;

    fn span(session: u64, token: u64, length: i32) -> SeekSpan {
        SeekSpan {
            identity: SeekIdentity {
                session,
                token,
                program: None,
            },
            length,
            limit: length,
        }
    }

    fn catchup_span(session: u64, token: u64, channel: usize, from: i64, length: i32) -> SeekSpan {
        SeekSpan {
            identity: SeekIdentity {
                session,
                token,
                program: Some((channel, from, length)),
            },
            length,
            limit: length,
        }
    }

    fn touch_point(id: u32, x: f32, changed: bool) -> TouchPoint {
        TouchPoint {
            id,
            target: NodeId::default(),
            path: Vec::new(),
            page: Point::new(px(x), px(10.0)),
            location: Point::new(px(x), px(10.0)),
            changed,
            pointer_type: PointerType::Touch,
            pressure: 0.5,
            tilt_x: 0.0,
            tilt_y: 0.0,
            coalesced: Vec::new(),
            eraser: false,
            barrel: false,
        }
    }

    fn touch_event(phase: TouchPhase, points: Vec<TouchPoint>) -> TouchEvent {
        TouchEvent {
            phase,
            points,
            timestamp: 0.0,
            activated: None,
            modifiers: Default::default(),
        }
    }

    #[test]
    fn a_press_on_the_progress_bar_seeks_within_the_archive() {
        assert_eq!(seek_target(300.0, 600.0, 3_600, 3_600), 1_800);
        assert_eq!(seek_target(-20.0, 600.0, 3_600, 3_600), 0);
        assert_eq!(seek_target(900.0, 600.0, 3_600, 3_600), 3_600);
        assert_eq!(seek_target(540.0, 600.0, 3_600, 1_200), 1_200);
        assert_eq!(seek_target(10.0, 0.0, 3_600, 3_600), 0);
        assert_eq!(seek_target(10.0, 600.0, 0, 0), 0);
    }

    #[test]
    fn timeline_drag_fences_second_finger_no_changed_point_end_and_stale_cancel() {
        let drag = TimelineDrag::default();
        let s1 = Some(span(1, 1, 600));
        let s2 = Some(span(2, 2, 300));

        // Finger 1 starts at x=100 (100s).
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::Start, vec![touch_point(1, 100.0, true)]),
                600.0,
                s1
            ),
            Some(SeekAction::Preview(100))
        );
        // Accidental finger 2 down, move, and up while finger 1 stays down are ignored.
        assert_eq!(
            drag.handle(
                &touch_event(
                    TouchPhase::Start,
                    vec![touch_point(1, 100.0, false), touch_point(2, 400.0, true)],
                ),
                600.0,
                s1,
            ),
            None
        );
        assert_eq!(
            drag.handle(
                &touch_event(
                    TouchPhase::Move,
                    vec![touch_point(1, 100.0, false), touch_point(2, 450.0, true)],
                ),
                600.0,
                s1,
            ),
            None
        );
        assert_eq!(
            drag.handle(
                &touch_event(
                    TouchPhase::End,
                    vec![touch_point(1, 100.0, false), touch_point(2, 450.0, true)],
                ),
                600.0,
                s1,
            ),
            None
        );
        // Finger 1 still commits normally.
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::End, vec![touch_point(1, 200.0, true)]),
                600.0,
                s1
            ),
            Some(SeekAction::Commit(200))
        );

        // End with no changed point clears the drag and cancels any leftover draft on same stream.
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::Start, vec![touch_point(3, 150.0, true)]),
                600.0,
                s1
            ),
            Some(SeekAction::Preview(150))
        );
        assert_eq!(
            drag.handle(&touch_event(TouchPhase::End, Vec::new()), 600.0, s1),
            Some(SeekAction::Cancel)
        );
        // Drag is not wedged: a fresh Start works immediately.
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::Start, vec![touch_point(4, 300.0, true)]),
                600.0,
                s1
            ),
            Some(SeekAction::Preview(300))
        );
        // Cancel after stream replacement clears stale drag without cancelling replacement stream's draft.
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::Cancel, vec![touch_point(4, 300.0, true)]),
                600.0,
                s2
            ),
            None
        );
        // Fresh drag on replacement stream commits cleanly.
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::Start, vec![touch_point(5, 300.0, true)]),
                600.0,
                s2
            ),
            Some(SeekAction::Preview(150))
        );
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::End, vec![touch_point(5, 400.0, true)]),
                600.0,
                s2
            ),
            Some(SeekAction::Commit(200))
        );

        // Issue 2 witness (seek60proof): Finger 1 starts on s1 -> stream replaced to s2 ->
        // Finger 2 starts on s2 -> stale Finger 1 lifts: Finger 1 must NOT commit on s2,
        // and Finger 2's drag remains active.
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::Start, vec![touch_point(1, 100.0, true)]),
                600.0,
                s1
            ),
            Some(SeekAction::Preview(100))
        );
        assert_eq!(
            drag.handle(
                &touch_event(
                    TouchPhase::Start,
                    vec![touch_point(1, 100.0, false), touch_point(2, 120.0, true)],
                ),
                600.0,
                s2
            ),
            Some(SeekAction::Preview(60))
        );
        assert_eq!(
            drag.handle(
                &touch_event(
                    TouchPhase::End,
                    vec![touch_point(1, 590.0, true), touch_point(2, 120.0, false)],
                ),
                600.0,
                s2
            ),
            None
        );
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::End, vec![touch_point(2, 300.0, true)]),
                600.0,
                s2
            ),
            Some(SeekAction::Commit(150))
        );

        // Issue 4 witness (seek60proof): archive program rollover on same (session, token)
        // fences the stale drag release.
        let p1 = Some(catchup_span(1, 1, 0, 1_000, 600));
        let p2 = Some(catchup_span(1, 1, 0, 1_600, 600));
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::Start, vec![touch_point(7, 100.0, true)]),
                600.0,
                p1
            ),
            Some(SeekAction::Preview(100))
        );
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::End, vec![touch_point(7, 400.0, true)]),
                600.0,
                p2
            ),
            None
        );
    }

    fn make_bar(
        stream: Signal<SeekSpan>,
        on_action: impl Fn(SeekAction) + 'static,
    ) -> (PlayBarStore, Kit) {
        let mut h = fake_hooks();
        h.on_demand_seekable = Rc::new(|| true);
        h.seek_elapsed = Rc::new(move || Some((0, stream.get().length)));
        h.seek_span = Rc::new(move || Some(stream.get_untracked()));
        h.seek_to = Rc::new(on_action);
        let store = PlayBarStore::new(
            FakePlayBarPort {
                state: Rc::new(FakePlayBarState::default()),
            },
            h,
        );
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
        );
        (store, kit)
    }

    fn format_actions(actions: &[(u64, SeekAction)]) -> String {
        let items: Vec<String> = actions
            .iter()
            .map(|&(tok, act)| match act {
                SeekAction::Preview(s) => format!("t{tok}:preview:{s}"),
                SeekAction::Commit(s) => format!("t{tok}:commit:{s}"),
                SeekAction::Cancel => format!("t{tok}:cancel"),
            })
            .collect();
        format!("seeks=[{}]", items.join(","))
    }

    #[component]
    fn MountedTimelineHarness() -> impl IntoElement {
        let owner = Owner::current();
        let (player_store, _) = crate::root::player::build_player_store();
        FixtureStores::default().with(player_store).provide();

        let main_stream = signal(span(1, 1, 120));
        let main_log: Signal<Vec<(u64, SeekAction)>> = signal(Vec::new());
        let (main_bar, main_kit) = make_bar(main_stream, move |action| {
            let tok = main_stream.get_untracked().identity.token;
            match action {
                SeekAction::Preview(t) => crate::playback::seek::to(owner, t, false),
                SeekAction::Commit(t) => crate::playback::seek::to(owner, t, true),
                SeekAction::Cancel => crate::playback::seek::cancel(owner),
            }
            main_log.update(|log| log.push((tok, action)));
        });

        let peer_stream = signal(span(10, 10, 240));
        let peer_log: Signal<Vec<(u64, SeekAction)>> = signal(Vec::new());
        let (peer_bar, peer_kit) = make_bar(peer_stream, move |action| {
            let tok = peer_stream.get_untracked().identity.token;
            peer_log.update(|log| log.push((tok, action)));
        });

        view()
            .w(px(600.0))
            .gap(px(10.0))
            .child(view().test_id("main-bar").child(line(main_bar, main_kit)))
            .child(view().test_id("peer-bar").child(line(peer_bar, peer_kit)))
            .child(
                view()
                    .label("Replace main")
                    .w(px(160.0))
                    .h(px(36.0))
                    .on_press(move || {
                        crate::playback::seek::cancel(owner);
                        main_stream.set(span(2, 2, 300));
                    }),
            )
            .child(
                view()
                    .label("Replace peer")
                    .w(px(160.0))
                    .h(px(36.0))
                    .on_press(move || peer_stream.set(span(11, 11, 360))),
            )
            .child(text(move || {
                format!("main:{}", format_actions(&main_log.get()))
            }))
            .child(text(move || {
                format!("peer:{}", format_actions(&peer_log.get()))
            }))
            .child(text(move || match player_store.seek_target() {
                Some(t) => format!("draft:{t}"),
                None => "draft:none".to_owned(),
            }))
    }

    #[test]
    fn mounted_timeline_fences_replacement_clears_draft_on_cancel_and_isolates_windows() {
        let mut config = nsh_engine::EngineConfig::new(Root::of::<MountedTimelineHarness>());
        config.viewport = nsh_core::Size::new(px(640.0), px(420.0));
        config.clock = crate::host::manual_test_clock();
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("id:main-bar >> id:play-bar-seek").unwrap();

        // 1. Start drag on main -> Cancel clears CatchUp draft immediately (no leftover draft).
        app.touch(&[TouchPointer::new(
            1,
            vec![TouchAction::Down {
                target: "id:main-bar >> id:play-bar-seek".into(),
                position: Some(Point::new(px(100.0), px(10.0))),
            }],
        )])
        .unwrap();
        app.wait_for("text:draft:27").unwrap();
        app.touch(&[TouchPointer::new(1, vec![TouchAction::Cancel])])
            .unwrap();
        app.wait_for("text:draft:none").unwrap();
        app.fast_forward(Duration::from_secs(2)).unwrap();
        app.wait_for("text:draft:none").unwrap();

        // 2. Both windows start dragging; peer replaces its stream mid-drag.
        //    Main's drag commits cleanly; peer's stale Move/Up is discarded.
        app.touch(&[TouchPointer::new(
            2,
            vec![TouchAction::Down {
                target: "id:main-bar >> id:play-bar-seek".into(),
                position: Some(Point::new(px(100.0), px(10.0))),
            }],
        )])
        .unwrap();
        app.touch(&[TouchPointer::new(
            3,
            vec![TouchAction::Down {
                target: "id:peer-bar >> id:play-bar-seek".into(),
                position: Some(Point::new(px(100.0), px(10.0))),
            }],
        )])
        .unwrap();
        app.press("label:Replace peer").unwrap();
        app.touch(&[TouchPointer::new(
            2,
            vec![
                TouchAction::Move {
                    position: Point::new(px(200.0), px(10.0)),
                },
                TouchAction::Up,
            ],
        )])
        .unwrap();
        app.touch(&[TouchPointer::new(
            3,
            vec![
                TouchAction::Move {
                    position: Point::new(px(200.0), px(10.0)),
                },
                TouchAction::Up,
            ],
        )])
        .unwrap();
        app.wait_until(
            "main commits and peer fences stale release",
            Duration::from_secs(2),
            |s| {
                let texts = s.texts();
                texts.contains(
                &"main:seeks=[t1:preview:27,t1:cancel,t1:preview:27,t1:preview:55,t1:commit:55]",
            ) && texts.contains(&"peer:seeks=[t10:preview:55]")
            },
        )
        .unwrap();

        // 3. Main replaces stream mid-drag -> stale release ignored, fresh drag on new stream commits.
        app.touch(&[TouchPointer::new(
            4,
            vec![TouchAction::Down {
                target: "id:main-bar >> id:play-bar-seek".into(),
                position: Some(Point::new(px(100.0), px(10.0))),
            }],
        )])
        .unwrap();
        app.press("label:Replace main").unwrap();
        app.touch(&[TouchPointer::new(
            4,
            vec![
                TouchAction::Move {
                    position: Point::new(px(250.0), px(10.0)),
                },
                TouchAction::Up,
            ],
        )])
        .unwrap();
        let main_line = app
            .screen()
            .texts()
            .into_iter()
            .find(|t| t.starts_with("main:seeks=["))
            .unwrap_or_default();
        assert!(
            !main_line.contains("t2:"),
            "stale release must not seek replacement stream 2: {main_line}"
        );
        app.touch(&[TouchPointer::new(
            5,
            vec![
                TouchAction::Down {
                    target: "id:main-bar >> id:play-bar-seek".into(),
                    position: Some(Point::new(px(100.0), px(10.0))),
                },
                TouchAction::Up,
            ],
        )])
        .unwrap();
        app.wait_until(
            "fresh drag on replacement stream 2 commits",
            Duration::from_secs(2),
            |s| {
                s.texts()
                    .iter()
                    .any(|t| t.starts_with("main:seeks=[") && t.contains("t2:commit:"))
            },
        )
        .unwrap();
    }
}
