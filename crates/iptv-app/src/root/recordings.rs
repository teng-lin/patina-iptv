//! Cross-feature root coordinator for recordings.

use std::rc::Rc;

use iptv_core::guide::Program;
use iptv_presentation::menu::{MenuItem, Origin};
use iptv_runtime::{Runtime, inspection::InspectionControl, sports::SportsOption};
use nsh_core::prelude::*;

use crate::stores::recordings::{RecordingsHooks, RecordingsStore};
use crate::stores::window::WindowSet;

fn store(owner: Owner) -> Option<RecordingsStore> {
    owner.run(WindowSet::lookup).regular(|main| main.recordings)
}

pub(crate) fn library_offered(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.library_offered())
}

pub(crate) fn open(owner: Owner) {
    if let Some(s) = store(owner) {
        s.open();
    }
}

pub(crate) fn bind(owner: Owner) {
    if let Some(s) = store(owner) {
        s.bind();
    }
}

pub(crate) fn on_startup_recovered(owner: Owner) {
    if let Some(s) = store(owner) {
        s.on_startup_recovered();
    }
}

pub(crate) fn badge(owner: Owner, channel: usize, program: Program) -> &'static str {
    store(owner).map_or("", |s| s.badge(channel, program))
}

pub(crate) fn current(owner: Owner, target: Option<iptv_core::recording::AiringTarget>) {
    if let Some(s) = store(owner) {
        s.current(target);
    }
}

pub(crate) fn toggle_current(owner: Owner) {
    if let Some(s) = store(owner) {
        s.toggle_current();
    }
}

pub(crate) fn recording_active(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.recording_control().0)
}

pub(crate) fn details_can_record(owner: Owner, origin: Origin, now_minute: i32) -> bool {
    store(owner).is_some_and(|s| s.details_can_record(origin, now_minute))
}

pub(crate) fn record_details(owner: Owner, origin: Origin) {
    if let Some(s) = store(owner) {
        s.record_details(origin);
    }
}

/// Offers recording only for a verified program airing on the current guide.
pub(crate) fn sports_recordable(ui: Owner, choice: &SportsOption) -> bool {
    let owner = crate::wiring::runtime_owner::runtime();
    let at = crate::kit::clock::wall_unix();
    let Some((origin, now)) = sports_origin(&owner, choice, at) else {
        return false;
    };
    details_can_record(ui, origin, now)
}

/// Sends a verified game to the regular recorder and keeps its airing check
/// attached to the existing parental continuation.
pub(crate) fn record_sports(ui: Owner, choice: SportsOption) {
    let fullscreen_session = if crate::root::menu::is_sports_program_details(ui) {
        let Some(session) = crate::playback::player::main_session(ui) else {
            return;
        };
        Some(session)
    } else {
        None
    };
    let owner = crate::wiring::runtime_owner::runtime();
    let now = crate::kit::clock::wall_unix();
    let Some(target) = owner.sports_recording_target(&choice) else {
        crate::kit::toast::notify(crate::kit::i18n::tr("Channel unavailable"));
        return;
    };
    let request = owner.revalidate_sports(choice.clone(), now, InspectionControl::default());
    crate::wiring::tasks::spawn_in_app(async move {
        let Ok(admission) = request.await else {
            if ui.is_live() {
                ui.run(|| crate::kit::toast::notify(crate::kit::i18n::tr("Channel unavailable")));
            }
            return;
        };
        #[cfg(feature = "test-support")]
        let test_owner = Rc::clone(&owner);
        let valid_origin = move || {
            if !ui.is_live() {
                return None;
            }
            // The action closes Program details immediately. The intent
            // belongs to the session that opened them, including during PIN entry.
            let still_here = ui.run(|| match fullscreen_session {
                Some(session) => {
                    crate::root::chrome::mode_untracked(ui) == crate::ViewMode::Fullscreen
                        && crate::root::sports::store(ui).is_some()
                        && crate::playback::player::main_session(ui) == Some(session)
                }
                None => crate::root::sports::visible(ui),
            });
            if !still_here {
                return None;
            }
            let now = crate::kit::clock::wall_unix();
            let (origin, minute) = sports_origin(&owner, &choice, now)?;
            (owner.sports_live_row(&admission, now).ok() == Some(origin.channel)
                && details_can_record(ui, origin, minute))
            .then_some(origin)
        };
        if let Some(origin) = valid_origin()
            && let Some(store) = store(ui)
        {
            ui.run(|| {
                store.record_airing(target, Rc::new(move || valid_origin() == Some(origin)));
            });
        } else {
            // Let a retune test observe the refusal before checking the job store.
            #[cfg(feature = "test-support")]
            test_owner
                .wait_boundary_hold("sports_recording", "origin_declined")
                .await;
        }
    });
}

fn sports_origin(owner: &Runtime, choice: &SportsOption, now: i64) -> Option<(Origin, i32)> {
    let occurrence =
        owner.sports_recording_occurrence(choice, now, crate::kit::clock::shown_secs)?;
    Some((
        Origin {
            channel: occurrence.row,
            program_start: occurrence.program_start,
        },
        occurrence.now_minute,
    ))
}

pub(crate) fn record_origin(owner: Owner, origin: Origin) {
    if let Some(s) = store(owner) {
        s.record_origin(origin);
    }
}

pub(crate) fn remember(owner: Owner, origin: Origin) {
    if let Some(s) = store(owner) {
        s.remember(origin);
    }
}

pub(crate) fn channel_menu_action(owner: Owner, origin: Origin) -> Option<MenuItem> {
    store(owner)?.channel_menu_action(origin)
}

pub(crate) fn perform_channel_action(owner: Owner, origin: Origin, item: MenuItem) -> bool {
    store(owner).is_some_and(|s| s.perform_channel_action(origin, item))
}

/// Whether the Record control on the player panels or play bar can act now.
///
/// Requires a live player surface and an idle recorder. An active recording
/// remains stoppable even when starting a new recording is not offered, the
/// channel is not newly recordable, or no playing channel row is reported.
pub(crate) fn record_control_enabled(owner: Owner) -> bool {
    let Some(live) = crate::root::player::live_surface(owner) else {
        return false;
    };
    let Some(s) = store(owner) else {
        return false;
    };
    let (active, busy) = s.recording_control();
    if busy {
        return false;
    }
    active
        || (crate::wiring::capabilities::record_now().offered()
            && live.playing_channel().is_some_and(|ch| s.available(ch)))
}

pub(crate) fn invalidate_context(owner: Owner, shifted: impl Fn(usize) -> bool) {
    if let Some(s) = store(owner) {
        s.invalidate_context(shifted);
    }
}

pub(crate) fn subscribe(owner: Owner) {
    if let Some(s) = store(owner) {
        s.read_screen(|_| ());
    }
}

pub(crate) fn hooks(ui: Owner, player: crate::playback::player::Player) -> RecordingsHooks {
    RecordingsHooks {
        request_parental: Rc::new(move |target, current, done| {
            crate::wiring::navigation::request_if(ui, target, current, done);
        }),
        playing_recorded: Rc::new(move || {
            player.recorded.with(|r| {
                r.as_ref()
                    .map(|(job, _)| (job.id, job.request.title.clone()))
            })
        }),
        playing_live_channel: Rc::new(move || {
            crate::root::player::live_surface(ui).and_then(|live| live.playing_channel())
        }),
        checkpoint_before_playback: Rc::new(move || {
            if !ui.is_live() || crate::root::cast::refuse_local_playback(ui) {
                return false;
            }
            crate::playback::on_demand::flush(
                ui,
                player,
                crate::playback::on_demand::Flush::Checkpoint,
            );
            true
        }),
        play_recording: Rc::new(move |job, source, resume_ms| {
            if ui.is_live() {
                crate::playback::player::play_recording(ui, job, source, resume_ms);
            }
        }),
        stop_playback: Rc::new(move || {
            crate::playback::player_keys::stop_playback(ui);
        }),
        return_to_player: Rc::new(move || {
            crate::root::chrome::apply(
                ui,
                crate::root::chrome::ChromeCommand::ApplyMode(
                    crate::kit::mode::Action::EnterFullscreen,
                ),
            );
            crate::root::play_bar::tapped(ui);
        }),
        now_minute: Rc::new(crate::wiring::schedule_clock::now_minute),
        close_description: Rc::new(move || {
            crate::root::menu::close_description(ui);
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    use iptv_core::recording::{Job, JobId, Request, Status};
    use iptv_presentation::panels::Control;
    use nsh_core::element::{Runtime, create_root};

    use super::*;
    use crate::Playback;
    use crate::stores::fakes::recordings::{FakeRecordingsPort, FakeRecordingsState};
    use crate::stores::player::PlayerCommand;
    use crate::stores::ports::{BoxFuture, NoticePort, StoreNotice, TaskPort};

    struct ReadyTasks;
    impl TaskPort for ReadyTasks {
        fn spawn(&self, mut task: BoxFuture<()>) {
            assert!(matches!(
                task.as_mut().poll(&mut Context::from_waker(Waker::noop())),
                Poll::Ready(())
            ));
        }
    }

    struct IgnoreNotices;
    impl NoticePort for IgnoreNotices {
        fn notify(&self, _notice: StoreNotice) {}
    }

    fn active_job(channel: &str) -> Job {
        Job {
            id: JobId(42),
            source_current: true,
            series_start: None,
            request: Request {
                source: 1,
                channel: channel.to_owned(),
                channel_name: "Synthetic Channel".to_owned(),
                title: "Synthetic Program".to_owned(),
                start: 1_699_999_000,
                end: 1_700_001_000,
            },
            status: Status::Recording,
            bytes: 4096,
            message: String::new(),
        }
    }

    fn make_recordings(
        state: &Rc<FakeRecordingsState>,
        playing_live_channel: Rc<dyn Fn() -> Option<usize>>,
    ) -> RecordingsStore {
        let store = RecordingsStore::new(
            FakeRecordingsPort {
                state: Rc::clone(state),
            },
            ReadyTasks,
            IgnoreNotices,
            RecordingsHooks {
                request_parental: Rc::new(|_, current, done| {
                    if current() {
                        done();
                    }
                }),
                playing_recorded: Rc::new(|| None),
                playing_live_channel,
                checkpoint_before_playback: Rc::new(|| true),
                play_recording: Rc::new(|_, _, _| {}),
                stop_playback: Rc::new(|| {}),
                return_to_player: Rc::new(|| {}),
                now_minute: Rc::new(|| 100),
                close_description: Rc::new(|| {}),
            },
        );
        store.open();
        store.close();
        store
    }

    #[test]
    fn record_control_enabled_preserves_live_short_circuit_and_active_stop() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = create_root(|| {
            let ui = Owner::current();
            let rec_state = Rc::new(FakeRecordingsState::default());
            let recordings = make_recordings(&rec_state, Rc::new(|| Some(0)));

            // Without a player store, Record control is disabled.
            crate::stores::window::FixtureStores::default()
                .with(recordings)
                .provide();
            assert!(!record_control_enabled(ui));
            assert!(!crate::root::panels::enabled(ui, Control::Record));

            let (player, _) = crate::root::player::build_player_store();
            let catchup = Playback::CatchUp {
                start: 60,
                offset: 15,
                window: None,
            };
            player.command(PlayerCommand::SetPlayback(catchup));
            player.command(PlayerCommand::SetPlaying(Some(0)));

            // Seed an active recording on channel 0 while player is in CatchUp.
            rec_state.jobs.borrow_mut().push(active_job("ch-0"));
            let recordings = make_recordings(&rec_state, Rc::new(|| Some(0)));
            crate::stores::window::FixtureStores::default()
                .with(player)
                .with(recordings)
                .provide();

            let runs = Rc::new(Cell::new(0usize));
            let runs_in = Rc::clone(&runs);
            let enabled = computed(move || {
                runs_in.set(runs_in.get() + 1);
                crate::root::panels::enabled(ui, Control::Record)
            });

            // In CatchUp, Record is disabled and channel changes do not re-run the computed.
            assert!(!enabled.get());
            assert_eq!(runs.get(), 1);
            player.command(PlayerCommand::SetPlaying(None));
            assert!(!enabled.get());
            assert_eq!(
                runs.get(),
                1,
                "CatchUp must short-circuit before subscribing to playing"
            );

            // In Live mode with NO playing channel on PlayerStore, an active recording
            // remains stoppable (Record control stays enabled).
            player.command(PlayerCommand::SetPlayback(Playback::Live));
            assert!(
                enabled.get(),
                "active recording stop must stay enabled even with no playing channel"
            );
            assert_eq!(runs.get(), 2);

            // Negative control: once no active recording exists and no channel plays,
            // Record control is disabled.
            rec_state.jobs.borrow_mut().clear();
            let idle_recordings = make_recordings(
                &rec_state,
                Rc::new(move || {
                    crate::root::player::live_surface(ui).and_then(|live| live.playing_channel())
                }),
            );
            crate::stores::window::FixtureStores::default()
                .with(player)
                .with(idle_recordings)
                .provide();
            assert!(!record_control_enabled(ui));
        });
        owner.dispose();
    }
}
