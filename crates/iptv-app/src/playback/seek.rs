//! Seeking while a program plays from the archive (catch-up).
//!
//! Archive addresses are time-based, so a seek opens the archive again from
//! the new time (`Playback::CatchUp::offset`); that works the same for every
//! provider and container. Presses add up to one target, shown on the info
//! card, and the archive reopens once the keys pause.
//!
//! Steps are the `catchup.*_step` settings (by default fast-forward 30 s,
//! rewind 10 s, one time-bar step 5 min); `catchup.seek_keys` chooses
//! which keys step along the time bar (`player_keys.rs`). A held key steps
//! a few times a second, faster the longer it is held
//! (`iptv_presentation::seek_hold`); OK opens the archive at the target at once.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use iptv_core::guide::Schedule;
use iptv_presentation::seek_hold::SeekHold;
use iptv_settings::{Settings, Target, keys};
use nsh_core::prelude::*;

use crate::Playback;
use crate::kit::play_signal::{
    SeekAction, SeekContinuation, SeekDraft, SeekIdentity, SeekPhase, SeekSpan,
};
use crate::playback::player::Stream;
use crate::root::player::PlayerCommand;
use crate::wiring::runtime_owner::schedule;

/// Seek steps in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Steps {
    pub forward: i32,
    pub rewind: i32,
    pub timebar: i32,
}

/// The steps chosen in `catchup.*_step`.
pub fn steps_of(s: &Settings) -> Steps {
    let secs = |key| i32::try_from(s.duration_ms(key, &Target::Global) / 1000).unwrap_or(i32::MAX);
    Steps {
        forward: secs(keys::FORWARD_STEP),
        rewind: secs(keys::REWIND_STEP),
        timebar: secs(keys::TIMEBAR_STEP),
    }
}

/// The current steps.
pub fn steps() -> Steps {
    steps_of(&crate::wiring::settings::get())
}
/// The archive reopens this long after the last seek key.
const COMMIT_AFTER: Duration = Duration::from_millis(900);
/// A seek stops this far before the archive's end (the program's end,
/// or now for a program still airing).
const END_MARGIN: i32 = 10;

thread_local! {
    /// Gives successive drafts distinct timer identities, even at the same target.
    static DRAFTS: Cell<u64> = const { Cell::new(0) };
    /// The seek key being held.
    static HOLD: Cell<SeekHold> = Cell::new(SeekHold::default());
}

fn bounds(
    channel: usize,
    start: i32,
    window: Option<iptv_guide::playback::Archive>,
    schedule: impl FnOnce() -> Rc<dyn Schedule>,
) -> Option<(i64, i32)> {
    if let Some(window) = window {
        let length = i32::try_from(window.end.checked_sub(window.start)?).ok()?;
        return (length > 0).then_some((window.start, length));
    }
    let schedule = schedule();
    let p = schedule.program_at(channel, start);
    let length = p.end.checked_sub(p.start)?.checked_mul(60)?;
    (length > 0).then(|| (iptv_core::guide::unix_of(&*schedule, p.start), length))
}

/// Read the span at the archive choice's resolved row and UTC anchor.
/// The presented row and guide minute may still belong to the old schedule.
fn program(owner: Owner) -> Option<(SeekSpan, i32)> {
    let play = crate::root::player::surface_play_untracked(owner);
    let Playback::CatchUp { offset, .. } = play.playback() else {
        return None;
    };
    let stream = crate::root::player::try_player(owner)?.main();
    let schedule = schedule();
    let (row, playback) = stream.seek_target(&*schedule, play.playback(), offset)?;
    Some((archive_span(stream, &schedule, row, playback)?, offset))
}

fn archive_span(
    stream: Stream,
    schedule: &Rc<dyn Schedule>,
    row: usize,
    playback: Playback,
) -> Option<SeekSpan> {
    let Playback::CatchUp { start, window, .. } = playback else {
        return None;
    };
    let (from, length) = bounds(row, start, window, || Rc::clone(schedule))?;
    let (session, token) = stream.identity_untracked();
    let aired = crate::kit::clock::wall_unix().saturating_sub(from);
    let limit = length.min(aired.clamp(0, i64::from(i32::MAX)) as i32);
    Some(SeekSpan {
        identity: SeekIdentity {
            session,
            token,
            program: Some((from, length)),
        },
        length,
        limit: (limit - END_MARGIN).max(0),
    })
}

/// Seconds into the archived program: the seek being chosen, else where
/// the stream is. `None` unless a program plays from the archive.
pub fn elapsed(owner: Owner) -> Option<(i32, i32)> {
    if crate::playback::on_demand::active(owner) {
        let t = crate::root::player::player(owner).main().timeline.get();
        return Some((
            i32::try_from(t.position_ms / 1000).unwrap_or(i32::MAX),
            i32::try_from(t.duration_ms.unwrap_or(0) / 1000).unwrap_or(i32::MAX),
        ));
    }
    let playback = crate::root::player::playback(owner);
    let Playback::CatchUp { offset, .. } = playback else {
        return None;
    };
    let _ = crate::root::player::playing(owner)?;
    let stream = crate::root::player::try_player(owner)?.main();
    // The runtime publishes the schedule before this window's guide revision.
    crate::root::shared::guide_data(owner);
    let schedule = schedule();
    let (row, remapped) = stream.seek_target(&*schedule, playback, offset)?;
    let current = archive_span(stream, &schedule, row, remapped)?;
    let at = crate::root::player::seek_draft(owner)
        .filter(|draft| draft.identity == Some(current.identity))
        .map(|draft| draft.target)
        .unwrap_or_else(|| {
            let played = i32::try_from(stream.position_ms.get() / 1000).unwrap_or(i32::MAX);
            offset.saturating_add(played)
        });
    Some((at.clamp(0, current.length), current.length))
}

/// Moves the seek target by `delta` seconds; the archive reopens there
/// once the keys pause. False when nothing plays from the archive.
pub fn step(ui: nsh_core::prelude::Owner, delta: i32) -> bool {
    if crate::playback::on_demand::active(ui) {
        let moved = crate::playback::on_demand::step(ui, delta);
        if moved {
            show_info(ui);
        }
        return moved;
    }
    let Some((span, offset)) = program(ui) else {
        return false;
    };
    let from = crate::root::player::seek_draft_untracked(ui)
        .filter(|draft| draft.identity == Some(span.identity))
        .map(|draft| draft.target)
        .unwrap_or_else(|| {
            let played = i32::try_from(
                crate::root::player::player(ui)
                    .main()
                    .position_ms
                    .get_untracked()
                    / 1000,
            )
            .unwrap_or(i32::MAX);
            offset.saturating_add(played)
        });
    crate::playback::interruption::viewer_acted(ui);
    arm(
        ui,
        SeekDraft::new(
            from.saturating_add(delta).clamp(0, span.limit),
            Some(span.identity),
        ),
        COMMIT_AFTER,
    );
    show_info(ui);
    true
}

/// A seek key: one `step` (seconds, negative back), or a multiple of it
/// while the key is held (`repeat`: an auto-repeat); some repeats take
/// no step. False when nothing plays from the archive.
pub fn key(ui: nsh_core::prelude::Owner, step: i32, repeat: bool) -> bool {
    let factor = HOLD.with(|h| {
        let mut hold = h.get();
        let factor = hold.step(step, repeat, crate::root::shared::now_ms(ui));
        h.set(hold);
        factor
    });
    match factor {
        Some(f) => self::step(ui, step.saturating_mul(f)),
        None => program(ui).is_some() || crate::playback::on_demand::seekable(ui),
    }
}

/// A seek is being chosen for the active archive (not yet reopened there).
pub fn pending(owner: Owner) -> bool {
    let Some(draft) = crate::root::player::seek_draft_untracked(owner) else {
        return false;
    };
    let Some(armed) = draft.identity else {
        return false;
    };
    span(owner).is_some_and(|current| current.identity == armed)
}

/// Retires the old archive's draft whenever playback changes or stops.
pub(crate) fn cancel(owner: Owner) {
    if crate::root::player::seek_draft_untracked(owner).is_some() {
        crate::root::player::command(owner, PlayerCommand::SetSeekDraft(None));
    }
}

/// OK while a seek is being chosen: the archive opens there now.
pub fn commit_now(ui: Owner) {
    if let Some(draft) = crate::root::player::seek_draft_untracked(ui) {
        commit(ui, draft);
    }
}

impl SeekDraft {
    pub(crate) fn new(target: i32, identity: Option<SeekIdentity>) -> Self {
        let serial = DRAFTS.with(|last| {
            let serial = last.get().wrapping_add(1);
            last.set(serial);
            serial
        });
        Self {
            serial,
            identity,
            target,
        }
    }
}

/// The program playing from the archive: its length in seconds, how far into
/// it a seek may go now, and the active stream's [`SeekIdentity`].
/// `None` unless a seekable stream plays.
pub fn span(owner: Owner) -> Option<SeekSpan> {
    if crate::playback::on_demand::active(owner) {
        let player = crate::root::player::try_player(owner)?;
        let (session, token) = player.main().identity_untracked();
        if !crate::playback::on_demand::seekable(owner) {
            return None;
        }
        let (_, length) = elapsed(owner)?;
        return (length > 0).then_some(SeekSpan {
            identity: SeekIdentity {
                session,
                token,
                program: None,
            },
            length,
            limit: length,
        });
    }
    program(owner).map(|(span, _)| span)
}

/// Applies a native timeline event and returns the continuation a gesture
/// can use on its next event. A key step can replace a draft on the same
/// airing, so only the draft last issued to this gesture can be changed.
pub(crate) fn timeline(ui: Owner, action: SeekAction) -> Option<SeekContinuation> {
    let SeekAction {
        identity,
        phase,
        continuation,
    } = action;
    let owns_draft = || {
        let Some(SeekContinuation::Archive(serial)) = continuation else {
            return false;
        };
        crate::root::player::seek_draft_untracked(ui)
            .is_some_and(|draft| draft.serial == serial && draft.identity == Some(identity))
    };
    let target = match phase {
        SeekPhase::Start(target) | SeekPhase::Move(target) | SeekPhase::End(target) => target,
        SeekPhase::Cancel => {
            if owns_draft() {
                cancel(ui);
            }
            return None;
        }
    };
    let current = span(ui).filter(|span| span.identity == identity)?;
    let start = matches!(phase, SeekPhase::Start(_));
    let commit = matches!(phase, SeekPhase::End(_));
    if current.identity.program.is_none() {
        if !start && continuation != Some(SeekContinuation::OnDemand) {
            return None;
        }
        crate::playback::on_demand::seek_to(ui, target.max(0) as u64 * 1000, commit);
        return Some(SeekContinuation::OnDemand);
    }
    if !start && !owns_draft() {
        return None;
    }
    crate::playback::interruption::viewer_acted(ui);
    let draft = SeekDraft::new(target.clamp(0, current.limit), Some(current.identity));
    arm(
        ui,
        draft,
        if commit { Duration::ZERO } else { COMMIT_AFTER },
    );
    Some(SeekContinuation::Archive(draft.serial))
}

/// A timer owns one draft in one window. Replacing or taking that draft
/// retires the timer even if the next destination uses the same offset.
fn arm(ui: Owner, draft: SeekDraft, wait: Duration) {
    crate::root::player::command(ui, PlayerCommand::SetSeekDraft(Some(draft)));
    ui.run(|| {
        let _task = set_timeout(wait, move || {
            if ui.is_live() && crate::root::player::seek_draft_untracked(ui) == Some(draft) {
                commit(ui, draft);
            }
        });
    });
}

/// The info card shows where a remote's seek goes; a pointer's shows on
/// the play bar.
fn show_info(ui: nsh_core::prelude::Owner) {
    if crate::root::chrome::keys_shown(ui) && !crate::root::play_bar::captures(ui) {
        crate::root::panels::command(
            ui,
            crate::root::panels::PanelCommand::ShowInfo { by_key: false },
        );
    }
}

/// Accept the draft against the current archive on the same schedule used
/// for the channel/UTC remap. The old offset only belongs to that program.
fn commit(ui: Owner, draft: SeekDraft) {
    crate::root::player::command(ui, PlayerCommand::SetSeekDraft(None));
    let Some(armed) = draft.identity else {
        return;
    };
    let Some(player) = crate::root::player::try_player(ui) else {
        return;
    };
    if crate::playback::on_demand::active(ui) {
        return;
    }
    let stream = player.main();
    let play = crate::root::player::surface_play_untracked(ui);
    let schedule = schedule();
    let Some((channel, playback)) = stream.seek_target(&*schedule, play.playback(), draft.target)
    else {
        return;
    };
    let Some(current) = archive_span(stream, &schedule, channel, playback) else {
        return;
    };
    if armed != current.identity {
        return;
    }
    log::info!("iptv seek: catch-up to {} s into the program", draft.target);
    stream.position_ms.set(0);
    crate::root::sports_watch::seek_replay(ui, channel, playback);
    show_info(ui);
}

/// `m:ss` or `h:mm:ss`.
#[cfg(test)]
mod tests {
    use crate::kit::clock::hms;
    use crate::stores::player::PlayerCommand;
    use crate::stores::window::FixtureStores;
    use iptv_settings::Value;
    use nsh_core::element::{Root, create_root};

    use super::*;

    #[component]
    fn SeekTimerHarness() -> impl IntoElement {
        let main_owner = Owner::current();
        let (main, _) = crate::root::player::build_player_store();
        FixtureStores::default().with(main).provide();
        let (secondary_owner, ()) = create_root(|| {
            let (secondary, _) = crate::root::player::build_secondary_player_store(main_owner, 1);
            FixtureStores::default().with(secondary).provide();
        });
        cleanup(move || {
            if secondary_owner.is_live() {
                secondary_owner.dispose();
            }
        });
        view()
            .child(
                view()
                    .label("Arm seek")
                    .w(px(220.))
                    .h(px(40.))
                    .on_press(move || {
                        arm(main_owner, SeekDraft::new(200, None), COMMIT_AFTER);
                    }),
            )
            .child(
                view()
                    .label("Arm and retire secondary")
                    .w(px(220.))
                    .h(px(40.))
                    .on_press(move || {
                        main.command(PlayerCommand::SetSeekDraft(Some(SeekDraft::new(333, None))));
                        arm(secondary_owner, SeekDraft::new(400, None), COMMIT_AFTER);
                        secondary_owner.dispose();
                    }),
            )
            .child(text(move || match main.seek_draft() {
                Some(draft) => format!("Main seek {}", draft.target),
                None => "Main seek clear".to_owned(),
            }))
    }

    #[test]
    fn seek_timer_runs_on_its_live_window_and_leaves_main_alone_after_secondary_close() {
        let mut config = nsh_engine::EngineConfig::new(Root::of::<SeekTimerHarness>());
        config.clock = crate::host::manual_test_clock();
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("text:Main seek clear").unwrap();
        app.press("label:Arm seek").unwrap();
        app.wait_for("text:Main seek 200").unwrap();
        app.fast_forward(COMMIT_AFTER).unwrap();
        app.wait_for("text:Main seek clear").unwrap();

        app.press("label:Arm and retire secondary").unwrap();
        app.fast_forward(COMMIT_AFTER).unwrap();
        app.wait_for("text:Main seek 333").unwrap();
    }

    #[test]
    fn steps_follow_the_settings() {
        let mut s = Settings::new();
        let defaults = Steps {
            forward: 30,
            rewind: 10,
            timebar: 300,
        };
        assert_eq!(steps_of(&s), defaults);
        s.set("catchup.forward_step", Value::secs(60)).unwrap();
        s.set("catchup.rewind_step", Value::secs(5)).unwrap();
        s.set("catchup.timebar_step", Value::secs(15 * 60)).unwrap();
        assert_eq!(
            steps_of(&s),
            Steps {
                forward: 60,
                rewind: 5,
                timebar: 900,
            }
        );
    }

    #[test]
    fn times_read_as_minutes_or_hours() {
        assert_eq!(hms(0), "0:00");
        assert_eq!(hms(75), "1:15");
        assert_eq!(hms(3600 + 62), "1:01:02");
        assert_eq!(hms(-5), "0:00");
    }
}
