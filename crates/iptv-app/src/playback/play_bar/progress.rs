//! The play bar's interactive timeline (`line`) with start/end times for
//! catch-up and on-demand playback (press or drag seeks, `seek.rs`).

use super::{Transport, TransportFrame};
use std::cell::Cell;

use crate::kit::play_signal::{SeekAction, SeekContinuation, SeekIdentity, SeekPhase, SeekSpan};
use crate::kit::playback_schedule::PlaybackSchedule;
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
pub(super) fn transport_line(
    store: PlayBarStore,
    kit: Kit,
    transport: Transport,
) -> impl IntoElement {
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
            let continuation = seek_to(action);
            drag.set_continuation(continuation);
            if continuation.is_some() {
                store.command(PlayBarCommand::Used);
            }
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
    let ends_paint = ends.clone();
    let progress = fraction.clone();
    let interactive = catch_up.clone();
    let hovered = signal(false);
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
        .child(transport.paint(move || {
            let (label, end) = ends_paint();
            TransportFrame {
                part: "timeline".into(),
                label,
                end,
                fraction: progress().clamp(0.0, 1.0),
                disabled: !interactive(),
                focused: super::focused(store, Control::Timeline),
                hovered: hovered.get(),
                size: TIMELINE_HEIGHT,
            }
        }))
        .child(
            when(move || transport.active(), || view().w(px(64.0))).otherwise(move || {
                let read = ends_start.clone();
                time(Box::new(move || read().0))
            }),
        )
        .child(
            view()
                .flex_1()
                .h(px(TIMELINE_HEIGHT))
                .justify_center()
                .on_layout(move |b: &Bounds<Points>| width.set(b.size.width.0))
                .child(when(
                    move || !transport.active(),
                    move || {
                        let fraction_w = fraction_w.clone();
                        let fraction_left = fraction_left.clone();
                        let catch_up_dot = catch_up_dot.clone();
                        view()
                            .absolute()
                            .inset_0()
                            .justify_center()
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
                    },
                ))
                // On top, for presses and drags along the whole line.
                .child(
                    view()
                        .test_id("play-bar-seek")
                        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
                        .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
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
                                    if !transport.active()
                                        && super::focused(store, Control::Timeline)
                                    {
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
        .child(
            when(move || transport.active(), || view().w(px(64.0))).otherwise(move || {
                let read = ends_end.clone();
                time(Box::new(move || read().1))
            }),
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ActiveDrag {
    pointer: u32,
    identity: SeekIdentity,
    continuation: Option<SeekContinuation>,
}

impl ActiveDrag {
    fn action(self, phase: SeekPhase) -> SeekAction {
        SeekAction {
            identity: self.identity,
            phase,
            continuation: self.continuation,
        }
    }

    fn cancel(self, current: Option<SeekIdentity>) -> Option<SeekAction> {
        current
            .is_none_or(|identity| self.identity.same_stream(identity))
            .then_some(self.action(SeekPhase::Cancel))
    }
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
    fn set_continuation(&self, continuation: Option<SeekContinuation>) {
        if let Some(mut active) = self.active.get() {
            active.continuation = continuation;
            self.active.set(Some(active));
        }
    }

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
                let active = ActiveDrag {
                    pointer: p.id,
                    identity: span.identity,
                    continuation: None,
                };
                self.active.set(Some(active));
                Some(active.action(SeekPhase::Start(seek_target(
                    p.location.x.0,
                    width,
                    span.length,
                    span.limit,
                ))))
            }
            TouchPhase::Move => {
                let active = self.active.get()?;
                let p = e
                    .points
                    .iter()
                    .find(|p| p.id == active.pointer && p.changed)?;
                let Some(span) = span.filter(|span| span.identity == active.identity) else {
                    self.active.set(None);
                    return active.cancel(current);
                };
                Some(active.action(SeekPhase::Move(seek_target(
                    p.location.x.0,
                    width,
                    span.length,
                    span.limit,
                ))))
            }
            TouchPhase::End => {
                let active = self.active.get()?;
                if let Some(p) = e
                    .points
                    .iter()
                    .find(|p| p.id == active.pointer && p.changed)
                {
                    self.active.set(None);
                    let Some(span) = span.filter(|span| span.identity == active.identity) else {
                        return active.cancel(current);
                    };
                    return Some(active.action(SeekPhase::End(seek_target(
                        p.location.x.0,
                        width,
                        span.length,
                        span.limit,
                    ))));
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
                active.cancel(current)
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
                active.cancel(current)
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

    use super::{
        SeekAction, SeekContinuation, SeekIdentity, SeekPhase, SeekSpan, TimelineDrag, Transport,
        seek_target, transport_line,
    };
    use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
    use crate::stores::fakes::play_bar::{FakePlayBarPort, FakePlayBarState, hooks as fake_hooks};
    use crate::stores::play_bar::PlayBarStore;
    use crate::stores::window::FixtureStores;

    fn line(store: PlayBarStore, kit: Kit) -> impl IntoElement {
        transport_line(store, kit, Transport::Native)
    }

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

    fn catchup_span(session: u64, token: u64, from: i64, length: i32) -> SeekSpan {
        SeekSpan {
            identity: SeekIdentity {
                session,
                token,
                program: Some((from, length)),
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
        let s1 = span(1, 1, 600);
        let s2 = Some(span(2, 2, 300));

        // Finger 1 starts at x=100 (100s).
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::Start, vec![touch_point(1, 100.0, true)]),
                600.0,
                Some(s1)
            )
            .map(|action| action.phase),
            Some(SeekPhase::Start(100))
        );
        // Accidental finger 2 down, move, and up while finger 1 stays down are ignored.
        assert_eq!(
            drag.handle(
                &touch_event(
                    TouchPhase::Start,
                    vec![touch_point(1, 100.0, false), touch_point(2, 400.0, true)],
                ),
                600.0,
                Some(s1),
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
                Some(s1),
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
                Some(s1),
            ),
            None
        );
        // Finger 1 still commits normally.
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::End, vec![touch_point(1, 200.0, true)]),
                600.0,
                Some(s1)
            )
            .map(|action| action.phase),
            Some(SeekPhase::End(200))
        );

        // End with no changed point clears the drag and cancels any leftover draft on same stream.
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::Start, vec![touch_point(3, 150.0, true)]),
                600.0,
                Some(s1)
            )
            .map(|action| action.phase),
            Some(SeekPhase::Start(150))
        );
        assert_eq!(
            drag.handle(&touch_event(TouchPhase::End, Vec::new()), 600.0, Some(s1))
                .map(|action| (action.phase, action.identity)),
            Some((SeekPhase::Cancel, s1.identity))
        );
        // Drag is not wedged: a fresh Start works immediately.
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::Start, vec![touch_point(4, 300.0, true)]),
                600.0,
                Some(s1)
            )
            .map(|action| action.phase),
            Some(SeekPhase::Start(300))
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
            )
            .map(|action| action.phase),
            Some(SeekPhase::Start(150))
        );
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::End, vec![touch_point(5, 400.0, true)]),
                600.0,
                s2
            )
            .map(|action| action.phase),
            Some(SeekPhase::End(200))
        );

        // Issue 2 witness (seek60proof): Finger 1 starts on s1 -> stream replaced to s2 ->
        // Finger 2 starts on s2 -> stale Finger 1 lifts: Finger 1 must NOT commit on s2,
        // and Finger 2's drag remains active.
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::Start, vec![touch_point(1, 100.0, true)]),
                600.0,
                Some(s1)
            )
            .map(|action| action.phase),
            Some(SeekPhase::Start(100))
        );
        assert_eq!(
            drag.handle(
                &touch_event(
                    TouchPhase::Start,
                    vec![touch_point(1, 100.0, false), touch_point(2, 120.0, true)],
                ),
                600.0,
                s2
            )
            .map(|action| action.phase),
            Some(SeekPhase::Start(60))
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
            )
            .map(|action| action.phase),
            Some(SeekPhase::End(150))
        );

        // Issue 4 witness (seek60proof): archive program rollover on same (session, token)
        // fences the stale drag release.
        let p1 = catchup_span(1, 1, 1_000, 600);
        let p2 = Some(catchup_span(1, 1, 1_600, 600));
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::Start, vec![touch_point(7, 100.0, true)]),
                600.0,
                Some(p1)
            )
            .map(|action| action.phase),
            Some(SeekPhase::Start(100))
        );
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::End, vec![touch_point(7, 400.0, true)]),
                600.0,
                p2
            )
            .map(|action| (action.phase, action.identity)),
            Some((SeekPhase::Cancel, p1.identity))
        );
    }

    fn make_bar(
        stream: Signal<SeekSpan>,
        on_action: impl Fn(SeekAction) -> Option<SeekContinuation> + 'static,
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
            .map(|&(tok, act)| match act.phase {
                SeekPhase::Start(s) | SeekPhase::Move(s) => format!("t{tok}:preview:{s}"),
                SeekPhase::End(s) => format!("t{tok}:commit:{s}"),
                SeekPhase::Cancel => format!("t{tok}:cancel"),
            })
            .collect();
        format!("seeks=[{}]", items.join(","))
    }

    #[component]
    fn MountedTimelineHarness() -> impl IntoElement {
        let owner = Owner::current();
        let directory = stored(tempfile::tempdir().unwrap());
        let runtime = Rc::new(crate::wiring::runtime_owner::new_runtime(
            directory.with(|dir| dir.path().to_owned()),
        ));
        crate::wiring::runtime_owner::bind_test_runtime(Rc::clone(&runtime));
        let epoch = crate::kit::clock::wall_unix().div_euclid(60) * 60;
        let start = epoch - 3600;
        let end = start + 1800;
        let original = rollover_guide(epoch, start, end, false);
        let playback = crate::Playback::CatchUp {
            start: original.minute(start),
            offset: 0,
            window: None,
        };
        runtime.set_test_schedule(Rc::new(original));

        let (player_store, _) = crate::root::player::build_player_store();
        FixtureStores::default().with(player_store).provide();
        crate::playback::player::begin_main(owner, 0, playback).unwrap();

        let main_stream = signal(span(1, 1, 120));
        let main_log: Signal<Vec<(u64, SeekAction)>> = signal(Vec::new());
        let archive_identity = crate::playback::seek::span(owner).unwrap().identity;
        let (main_bar, main_kit) = make_bar(main_stream, move |mut action| {
            let tok = main_stream.get_untracked().identity.token;
            main_log.update(|log| log.push((tok, action)));
            // This fixture varies a synthetic span for the pointer reducer.
            // The accepted action still drives the real archive's draft.
            action.identity = archive_identity;
            crate::playback::seek::timeline(owner, action)
        });

        let peer_stream = signal(span(10, 10, 240));
        let peer_log: Signal<Vec<(u64, SeekAction)>> = signal(Vec::new());
        let (peer_bar, peer_kit) = make_bar(peer_stream, move |action| {
            let tok = peer_stream.get_untracked().identity.token;
            peer_log.update(|log| log.push((tok, action)));
            (action.phase != SeekPhase::Cancel).then_some(SeekContinuation::OnDemand)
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
            .child(text(move || match player_store.seek_draft() {
                Some(draft) => format!("draft:{}", draft.target),
                None => "draft:none".to_owned(),
            }))
    }

    #[test]
    fn mounted_timeline_fences_replacement_clears_draft_on_cancel_and_isolates_windows() {
        let mut config = nsh_engine::EngineConfig::new(Root::of::<MountedTimelineHarness>());
        config.viewport = nsh_core::Size::new(px(640.0), px(720.0));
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
    fn rollover_guide(
        epoch: i64,
        start: i64,
        end: i64,
        reordered: bool,
    ) -> iptv_guide::EpgSchedule {
        use iptv_epg::{
            ChannelKey, EpgRef, FeedId, GuideStore, MatchKind, ParseOptions, SourceBuilder,
            StoreOptions, format_xmltv_time, parse_xmltv,
        };
        use iptv_guide::playback::SourceAuthority;
        use iptv_providers::{
            SecretUrl,
            model::{M3uSourceConfig, SourceConfig},
        };

        let playlist = iptv_providers::m3u::parse_m3u(concat!(
            "#EXTM3U\n",
            "#EXTINF:-1 tvg-id=\"one\" catchup=\"shift\" catchup-days=\"3\",Generated One\n",
            "https://stream.example.test/one.ts\n",
            "#EXTINF:-1 tvg-id=\"two\" catchup=\"shift\" catchup-days=\"3\",Generated Two\n",
            "https://stream.example.test/two.ts\n",
        ));
        let xml = format!(
            "<tv><channel id=\"one\"><display-name>Generated One</display-name></channel>
             <programme channel=\"one\" start=\"{}\" stop=\"{}\"><title>Generated airing</title></programme></tv>",
            format_xmltv_time(start), format_xmltv_time(end),
        );
        let parsed = parse_xmltv(xml.as_bytes(), ParseOptions::default()).unwrap();
        let feed = FeedId(1);
        let mut builder = SourceBuilder::new(feed, 0, StoreOptions::default(), epoch);
        for channel in parsed.channels {
            builder.push_channel(channel);
        }
        for program in parsed.programs {
            builder.push_program(program);
        }
        let mut channels = playlist.channels.items;
        let one = ChannelKey::new(channels[0].id.as_str());
        let mut guide = GuideStore::new();
        guide.replace_source(builder.finish());
        guide.set_matches(
            [(
                one,
                vec![EpgRef {
                    source: feed,
                    epg_id: "one".into(),
                    kind: MatchKind::TvgId,
                }],
            )]
            .into(),
        );
        if reordered {
            channels.reverse();
        }
        iptv_guide::EpgSchedule::from_catalog(&playlist.groups, &channels, guide, epoch)
            .with_source_authority(Some(std::sync::Arc::new(SourceAuthority::new(
                7,
                "generated-original".into(),
                SourceConfig::M3u(M3uSourceConfig {
                    location: SecretUrl::new("https://stream.example.test/generated.m3u"),
                    user_agent: None,
                    referrer: None,
                    origin: None,
                }),
            ))))
    }

    #[component]
    fn RolloverTimelineHarness() -> impl IntoElement {
        use iptv_core::guide::Schedule;

        let owner = Owner::current();
        let directory = stored(tempfile::tempdir().unwrap());
        let runtime = Rc::new(crate::wiring::runtime_owner::new_runtime(
            directory.with(|dir| dir.path().to_owned()),
        ));
        crate::wiring::runtime_owner::bind_test_runtime(Rc::clone(&runtime));
        let epoch = crate::kit::clock::wall_unix().div_euclid(60) * 60;
        let start = epoch - 3600;
        let end = start + 1800;
        let original = rollover_guide(epoch, start, end, false);
        let playback = crate::Playback::CatchUp {
            start: original.minute(start),
            offset: 0,
            window: None,
        };
        let original: Rc<dyn Schedule> = Rc::new(original);
        runtime.set_test_schedule(Rc::clone(&original));

        let (player_store, player) = crate::root::player::build_player_store();
        FixtureStores::default()
            .with(player_store)
            .with(crate::root::shared::build_shared_store())
            .provide();
        crate::playback::player::begin_main(owner, 0, playback).unwrap();
        let stream = player.main();
        stream.position_ms.set(17_000);
        let initial = stream.identity_untracked();
        let initial_span = crate::playback::seek::span(owner).unwrap().identity;
        let revision = signal("original");
        let roll_on_release = signal(false);
        let replace_on_release = signal(false);
        let last_gesture = signal("none");
        let previews = signal(0);
        let refreshed: Rc<dyn Schedule> = Rc::new(rollover_guide(epoch, start - 600, end, false));
        let seek_runtime = Rc::clone(&runtime);
        let mut h = fake_hooks();
        h.playing_kind = Rc::new(move || crate::root::player::kind(owner));
        h.seek_elapsed = Rc::new(move || crate::playback::seek::elapsed(owner));
        h.seek_span = Rc::new(move || crate::playback::seek::span(owner));
        h.seek_to = Rc::new(move |action| {
            let continuation = crate::playback::seek::timeline(owner, action);
            match action.phase {
                SeekPhase::Start(_) | SeekPhase::Move(_) => previews.update(|count| *count += 1),
                SeekPhase::End(_) => {
                    if continuation.is_some() && roll_on_release.get_untracked() {
                        // Publish the live guide update before the zero-delay timer runs.
                        seek_runtime.set_test_schedule(Rc::clone(&refreshed));
                        crate::root::shared::apply(
                            owner,
                            crate::root::shared::SharedCommand::BumpGuidePages,
                        );
                        assert_eq!(stream.identity_untracked(), initial);
                        revision.set("rolled after release");
                    }
                    if continuation.is_some() && replace_on_release.get_untracked() {
                        crate::playback::player::begin_main(owner, 0, playback).unwrap();
                        assert_ne!(stream.identity_untracked(), initial);
                        stream.position_ms.set(23_000);
                        revision.set("replaced after release");
                    }
                    last_gesture.set("release");
                }
                SeekPhase::Cancel => last_gesture.set("cancel"),
            }
            continuation
        });
        let bar_state = Rc::new(FakePlayBarState::default());
        let bar = PlayBarStore::new(
            FakePlayBarPort {
                state: Rc::clone(&bar_state),
            },
            h,
        );
        bar.command(crate::stores::play_bar::PlayBarCommand::Tapped);
        let used_timeouts = signal(bar_state.calls.borrow().len());
        let bar_state_live = Rc::clone(&bar_state);
        let bar_state_sync = Rc::clone(&bar_state);
        let timeout_reads = signal(0);
        let sync_timeouts = move || {
            used_timeouts.set(bar_state_sync.calls.borrow().len());
            timeout_reads.update(|reads| *reads += 1);
        };
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
        );
        on_key("right", move |_| {
            assert!(crate::playback::seek::key(owner, 30, false));
        });
        view()
            .w(px(600.0))
            .gap(px(10.0))
            .child(line(bar, kit))
            .children(
                [
                    ("Refresh listing", "rolled", epoch, start - 600, false),
                    ("Remap same listing", "remapped", epoch + 3600, start, true),
                ]
                .map(|(label, name, epoch, start, reordered)| {
                    let runtime = Rc::clone(&runtime);
                    view()
                        .label(label)
                        .w(px(250.0))
                        .h(px(36.0))
                        .on_press(move || {
                            runtime.set_test_schedule(Rc::new(rollover_guide(
                                epoch, start, end, reordered,
                            )));
                            crate::root::shared::apply(
                                owner,
                                crate::root::shared::SharedCommand::BumpGuidePages,
                            );
                            assert_eq!(stream.identity_untracked(), initial);
                            revision.set(name);
                        })
                }),
            )
            .child(
                view()
                    .label("Refresh after release")
                    .w(px(250.0))
                    .h(px(36.0))
                    .on_press(move || roll_on_release.set(true)),
            )
            .child(
                view()
                    .label("Replace after release")
                    .w(px(250.0))
                    .h(px(36.0))
                    .on_press(move || replace_on_release.set(true)),
            )
            .child(text(move || {
                format!("replace after release:{}", replace_on_release.get())
            }))
            .child(text(move || format!("gesture:{}", last_gesture.get())))
            .child(text(move || format!("previews:{}", previews.get())))
            .child(
                view()
                    .label("Choose a fresh seek")
                    .w(px(250.0))
                    .h(px(36.0))
                    .on_press(move || assert!(crate::playback::seek::step(owner, 30))),
            )
            .child(
                view()
                    .label("Cancel seek")
                    .w(px(250.0))
                    .h(px(36.0))
                    .on_press(move || crate::playback::seek::cancel(owner)),
            )
            .child(
                view()
                    .label("Seek to 500")
                    .w(px(250.0))
                    .h(px(36.0))
                    .on_press(move || {
                        crate::playback::seek::timeline(
                            owner,
                            SeekAction {
                                identity: initial_span,
                                phase: SeekPhase::Start(500),
                                continuation: None,
                            },
                        );
                    }),
            )
            .child(
                view()
                    .label("Seek past limit")
                    .w(px(250.0))
                    .h(px(36.0))
                    .on_press(move || {
                        crate::playback::seek::timeline(
                            owner,
                            SeekAction {
                                identity: initial_span,
                                phase: SeekPhase::Start(99_999),
                                continuation: None,
                            },
                        );
                    }),
            )
            .child(
                view()
                    .label("Switch to live")
                    .w(px(250.0))
                    .h(px(36.0))
                    .on_press(move || {
                        bar_state_live
                            .now_ms
                            .set(bar_state_live.now_ms.get() + 1_000);
                        crate::playback::player::begin_main(owner, 0, crate::Playback::Live)
                            .unwrap();
                        revision.set("live");
                    }),
            )
            .child(
                view()
                    .label("Read timeouts")
                    .w(px(250.0))
                    .h(px(36.0))
                    .on_press(sync_timeouts),
            )
            .child(text(move || {
                format!("refresh after release:{}", roll_on_release.get())
            }))
            .child(text(move || format!("guide:{}", revision.get())))
            .child(text(move || {
                format!("position:{}", stream.position_ms.get())
            }))
            .child(text(move || match player_store.seek_draft() {
                Some(draft) => format!("draft:{}", draft.target),
                None => "draft:none".to_owned(),
            }))
            .child(text(move || match crate::playback::seek::elapsed(owner) {
                Some((at, length)) => format!("elapsed:{at}/{length}"),
                None => "elapsed:none".to_owned(),
            }))
            .child(text(move || {
                crate::root::shared::guide_data(owner);
                let _ = player_store.seek_draft();
                format!("pending:{}", crate::playback::seek::pending(owner))
            }))
            .child(text(move || format!("timeouts:{}", used_timeouts.get())))
            .child(text(move || {
                format!("timeout reads:{}", timeout_reads.get())
            }))
    }

    fn begin_rollover_scrub() -> crate::test_support::headless::Headless {
        let mut config = nsh_engine::EngineConfig::new(Root::of::<RolloverTimelineHarness>());
        config.viewport = nsh_core::Size::new(px(640.0), px(900.0));
        config.clock = crate::host::manual_test_clock();
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("id:play-bar-seek").unwrap();
        app.wait_for("text:position:17000").unwrap();
        app.touch(&[TouchPointer::new(
            1,
            vec![TouchAction::Down {
                target: "id:play-bar-seek".into(),
                position: Some(Point::new(px(100.0), px(10.0))),
            }],
        )])
        .unwrap();
        app.wait_for("text:/^draft:[0-9]+$/").unwrap();
        app
    }

    #[test]
    fn held_scrub_does_not_commit_after_the_active_listing_rolls() {
        let mut app = begin_rollover_scrub();
        app.press("label:Refresh listing").unwrap();
        app.wait_for("text:guide:rolled").unwrap();
        app.fast_forward(Duration::from_millis(900)).unwrap();
        app.wait_for("text:draft:none").unwrap();
        assert!(
            app.screen().shows("position:17000"),
            "held scrub invoked archive seek after rollover"
        );
        app.touch(&[TouchPointer::new(1, vec![TouchAction::Up])])
            .unwrap();
    }

    #[test]
    fn released_scrub_does_not_commit_after_the_active_listing_rolls() {
        let mut app = begin_rollover_scrub();
        app.press("label:Refresh listing").unwrap();
        app.wait_for("text:guide:rolled").unwrap();
        app.touch(&[TouchPointer::new(1, vec![TouchAction::Up])])
            .unwrap();
        app.wait_for("text:draft:none").unwrap();
        app.fast_forward(Duration::from_millis(900)).unwrap();
        app.wait_for("text:draft:none").unwrap();
        assert!(
            app.screen().shows("position:17000"),
            "released scrub invoked archive seek after rollover"
        );
    }

    #[test]
    fn released_scrub_rechecks_the_listing_before_the_queued_commit_runs() {
        let mut app = begin_rollover_scrub();
        app.press("label:Refresh after release").unwrap();
        app.wait_for("text:refresh after release:true").unwrap();
        app.touch(&[TouchPointer::new(1, vec![TouchAction::Up])])
            .unwrap();
        app.wait_for("text:guide:rolled after release").unwrap();
        app.fast_forward(Duration::from_millis(900)).unwrap();
        app.wait_for("text:draft:none").unwrap();
        assert!(
            app.screen().shows("position:17000"),
            "the queued commit used the previous listing"
        );
    }

    #[test]
    fn late_cancel_leaves_the_next_listings_seek_intact() {
        let mut app = begin_rollover_scrub();
        app.press("label:Refresh listing").unwrap();
        app.wait_for("text:guide:rolled").unwrap();
        app.press("label:Choose a fresh seek").unwrap();
        // The new seek starts at the player's 17 seconds, plus the 30 s step.
        app.wait_for("text:draft:47").unwrap();
        app.touch(&[TouchPointer::new(1, vec![TouchAction::Cancel])])
            .unwrap();
        app.fast_forward(Duration::from_millis(900)).unwrap();
        app.wait_for("text:draft:none").unwrap();
        app.wait_for("text:position:0").unwrap();
    }

    fn keyboard_takes_over_scrub(end: TouchAction, acknowledgement: &str) {
        let mut app = begin_rollover_scrub();
        let previous: i32 = app
            .screen()
            .texts()
            .into_iter()
            .find_map(|text| text.strip_prefix("draft:")?.parse().ok())
            .unwrap();
        app.press_key("right").unwrap();
        let keyboard = format!("draft:{}", previous + 30);
        app.wait_for(&format!("text:{keyboard}")).unwrap();

        app.touch(&[TouchPointer::new(1, vec![end])]).unwrap();
        app.wait_for(acknowledgement).unwrap();
        assert!(
            app.screen().shows(&keyboard),
            "late gesture replaced the keyboard's chosen seek: {:?}",
            app.screen().texts()
        );
        app.fast_forward(Duration::from_millis(900)).unwrap();
        app.wait_for("text:position:0").unwrap();
        app.wait_for("text:draft:none").unwrap();
    }

    #[test]
    fn late_cancel_leaves_a_keyboard_seek_on_the_same_airing_intact() {
        keyboard_takes_over_scrub(TouchAction::Cancel, "text:gesture:cancel");
    }

    #[test]
    fn late_move_leaves_a_keyboard_seek_on_the_same_airing_intact() {
        keyboard_takes_over_scrub(
            TouchAction::Move {
                position: Point::new(px(240.0), px(10.0)),
            },
            "text:previews:2",
        );
    }

    #[test]
    fn late_release_leaves_a_keyboard_seek_on_the_same_airing_intact() {
        keyboard_takes_over_scrub(TouchAction::Up, "text:gesture:release");
    }

    #[test]
    fn release_queued_before_session_replacement_cannot_seek_the_new_session() {
        let mut app = begin_rollover_scrub();
        app.press("label:Replace after release").unwrap();
        app.wait_for("text:replace after release:true").unwrap();
        app.touch(&[TouchPointer::new(1, vec![TouchAction::Up])])
            .unwrap();
        app.wait_for("text:guide:replaced after release").unwrap();
        app.fast_forward(Duration::from_millis(900)).unwrap();
        app.wait_for("text:draft:none").unwrap();
        assert!(app.screen().shows("position:23000"));

        app.press_key("right").unwrap();
        app.wait_for("text:draft:53").unwrap();
        app.fast_forward(Duration::from_millis(900)).unwrap();
        app.wait_for("text:position:0").unwrap();
    }

    #[test]
    fn held_scrub_still_commits_after_the_same_listing_moves_to_another_row() {
        let mut app = begin_rollover_scrub();
        app.press("label:Remap same listing").unwrap();
        app.wait_for("text:guide:remapped").unwrap();
        app.fast_forward(Duration::from_millis(900)).unwrap();
        app.wait_for("text:draft:none").unwrap();
        app.wait_for("text:position:0").unwrap();
        app.touch(&[TouchPointer::new(1, vec![TouchAction::Cancel])])
            .unwrap();
    }

    #[test]
    fn timeline_drag_cancels_draft_when_span_vanishes_mid_drag() {
        let s1 = catchup_span(1, 1, 1000, 1800);
        let s2 = Some(span(2, 2, 300));

        // Move, End, and Cancel with None span all emit Cancel(s1.identity).
        for phase in [TouchPhase::Move, TouchPhase::End, TouchPhase::Cancel] {
            let drag = TimelineDrag::default();
            assert!(
                drag.handle(
                    &touch_event(TouchPhase::Start, vec![touch_point(1, 100.0, true)]),
                    600.0,
                    Some(s1),
                )
                .is_some()
            );
            assert_eq!(
                drag.handle(
                    &touch_event(phase, vec![touch_point(1, 200.0, true)]),
                    600.0,
                    None,
                )
                .map(|action| (action.phase, action.identity)),
                Some((SeekPhase::Cancel, s1.identity)),
                "vanished span during {phase:?} must cancel the active draft"
            );
        }

        // Negative control: replacement to a different stream must not cancel the new stream.
        let drag = TimelineDrag::default();
        assert!(
            drag.handle(
                &touch_event(TouchPhase::Start, vec![touch_point(1, 100.0, true)]),
                600.0,
                Some(s1),
            )
            .is_some()
        );
        assert_eq!(
            drag.handle(
                &touch_event(TouchPhase::End, vec![touch_point(1, 200.0, true)]),
                600.0,
                s2,
            ),
            None
        );
    }

    #[test]
    fn elapsed_remaps_after_row_move_and_filters_stale_rolled_over_draft() {
        let mut app = begin_rollover_scrub();
        let draft_text = app
            .screen()
            .texts()
            .into_iter()
            .find(|t| t.starts_with("draft:"))
            .unwrap();
        let target: i32 = draft_text.strip_prefix("draft:").unwrap().parse().unwrap();

        // Row remap: elapsed() must remap to the moved channel row and keep showing the draft.
        app.press("label:Remap same listing").unwrap();
        app.wait_for("text:guide:remapped").unwrap();
        assert!(
            app.screen().shows(&format!("elapsed:{target}/1800")),
            "expected remapped elapsed:{target}/1800, got {:?}",
            app.screen().texts()
        );
        assert!(
            app.screen().shows("pending:true"),
            "same listing remap must keep draft pending"
        );

        // Rollover to a different airing (length 2400s): elapsed() must ignore the stale draft
        // and show actual playback (17s), and pending() must return false so OK is not swallowed.
        app.press("label:Refresh listing").unwrap();
        app.wait_for("text:guide:rolled").unwrap();
        assert!(
            app.screen().shows("elapsed:17/2400"),
            "rolled-over elapsed must show actual playback 17/2400, got {:?}",
            app.screen().texts()
        );
        assert!(
            app.screen().shows("pending:false"),
            "rolled-over stale draft must not report pending:true"
        );

        // Unconditional cancel must still clear the stale rolled-over draft.
        app.press("label:Cancel seek").unwrap();
        app.wait_for("text:draft:none").unwrap();
    }

    #[test]
    fn timeline_ignores_none_span_and_clamps_to_limit() {
        let mut app = begin_rollover_scrub();
        // Catch-up airing is 1800s long, END_MARGIN = 10s -> limit = 1790s.
        app.press("label:Seek past limit").unwrap();
        app.wait_for("text:draft:1790").unwrap();

        // Switch to non-seekable live TV (span == None): seek::to() must be a no-op.
        app.press("label:Switch to live").unwrap();
        app.wait_for("text:guide:live").unwrap();
        app.press("label:Cancel seek").unwrap();
        app.wait_for("text:draft:none").unwrap();
        app.press("label:Seek to 500").unwrap();
        assert!(
            app.screen().shows("draft:none"),
            "seek::to() with None span must not arm a draft, got {:?}",
            app.screen().texts()
        );
        assert!(app.screen().shows("pending:false"));
    }

    #[test]
    fn stale_cancel_after_replacement_to_live_does_not_extend_play_bar_timer() {
        let mut app = begin_rollover_scrub();
        app.press("label:Read timeouts").unwrap();
        app.wait_for("text:timeout reads:1").unwrap();
        let before = app
            .screen()
            .texts()
            .into_iter()
            .find(|t| t.starts_with("timeouts:"))
            .unwrap()
            .to_owned();
        assert_ne!(
            before, "timeouts:0",
            "Show + Start should schedule timeouts"
        );

        // Replace with non-seekable live TV, then release the stale touch.
        app.press("label:Switch to live").unwrap();
        app.wait_for("text:guide:live").unwrap();
        app.touch(&[TouchPointer::new(1, vec![TouchAction::Up])])
            .unwrap();
        app.press("label:Read timeouts").unwrap();
        app.wait_for("text:timeout reads:2").unwrap();
        assert!(
            app.screen().shows(&before),
            "stale Cancel after replacement to live must not call PlayBarCommand::Used (expected {before}, got {:?})",
            app.screen().texts()
        );
    }
}
