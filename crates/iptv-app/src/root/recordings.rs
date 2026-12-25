//! Cross-feature root coordinator for recordings.

use std::rc::Rc;

use iptv_core::guide::Program;
use iptv_presentation::menu::{MenuItem, Origin};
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
    store(owner).is_some_and(|s| s.recording_control(false).active)
}

pub(crate) fn record_button_end(owner: Owner) -> Option<String> {
    if !crate::wiring::capabilities::record_now().offered()
        || crate::playback::browse_playback::pending_channel(owner).is_some()
    {
        return None;
    }
    crate::root::shared::guide_data(owner);
    crate::root::shared::data_version(owner);
    crate::root::shared::settings_version(owner);
    crate::root::guide::focus_now(owner);
    let channel = crate::root::player::live_surface(owner)?.playing_channel()?;
    let control = store(owner)?.recording_control(true);
    control
        .end
        .filter(|_| control.start_channel == Some(channel))
        .map(crate::kit::clock::time_only)
}

pub(crate) fn details_can_record(owner: Owner, origin: Origin, now_minute: i32) -> bool {
    store(owner).is_some_and(|s| s.details_can_record(origin, now_minute))
}

pub(crate) fn record_details(owner: Owner, origin: Origin) {
    if let Some(s) = store(owner) {
        s.record_details(origin);
    }
}

pub(crate) fn record_airing(
    owner: Owner,
    target: iptv_core::recording::AiringTarget,
    current: Rc<dyn Fn() -> bool>,
) {
    if let Some(s) = store(owner) {
        s.record_airing(target, current);
    }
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
    let control = s.recording_control(false);
    !control.busy
        && (control.active
            || (crate::wiring::capabilities::record_now().offered()
                && control
                    .start_channel
                    .is_some_and(|ch| live.playing_channel() == Some(ch))))
}

/// Whether the Record control waits for its own last press: a recording
/// starts or stops, and the control can act again once it has. It keeps its
/// place, and a remote's focus, meanwhile.
pub(crate) fn record_control_waits(owner: Owner) -> bool {
    let Some(live) = crate::root::player::live_surface(owner) else {
        return false;
    };
    let Some(s) = store(owner) else {
        return false;
    };
    let control = s.recording_control(false);
    control.busy
        && (control.active
            || (crate::wiring::capabilities::record_now().offered()
                && live.playing_channel().is_some()))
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
        stop_recording_for_delete: Rc::new(move |id, replacement| {
            crate::playback::player::stop_recording_for_delete(ui, id, replacement.as_ref())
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

    use iptv_core::recording::{CaptureSelection, Job, JobId, Request, Status};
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
        make_recordings_with(state, ReadyTasks, playing_live_channel)
    }

    fn make_recordings_with(
        state: &Rc<FakeRecordingsState>,
        tasks: impl TaskPort + 'static,
        playing_live_channel: Rc<dyn Fn() -> Option<usize>>,
    ) -> RecordingsStore {
        let store = RecordingsStore::new(
            FakeRecordingsPort {
                state: Rc::clone(state),
            },
            tasks,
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
                stop_recording_for_delete: Rc::new(|_, _| None),
                return_to_player: Rc::new(|| {}),
                now_minute: Rc::new(|| 100),
                close_description: Rc::new(|| {}),
            },
        );
        store.open();
        store.close();
        store
    }

    /// Starts no task, so a requested recording stays on its way.
    struct HeldTasks;
    impl TaskPort for HeldTasks {
        fn spawn(&self, _task: BoxFuture<()>) {}
    }

    #[test]
    fn a_starting_recording_makes_the_control_wait_and_not_vanish() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = create_root(|| {
            let ui = Owner::current();
            let (player, _) = crate::root::player::build_player_store();
            player.command(PlayerCommand::SetPlayback(Playback::Live));
            player.command(PlayerCommand::SetPlaying(Some(0)));
            let state = Rc::new(FakeRecordingsState::default());
            *state.capture.borrow_mut() = Some(CaptureSelection::Channel {
                original: active_job("ch-0").request,
                incarnation: "one".to_owned(),
            });
            let live = Rc::new(Cell::new(Some(0)));
            let playing_live = Rc::clone(&live);
            let recordings =
                make_recordings_with(&state, HeldTasks, Rc::new(move || playing_live.get()));
            crate::stores::window::FixtureStores::default()
                .with(player)
                .with(recordings)
                .provide();
            assert!(!record_control_waits(ui), "idle");
            recordings.toggle_current();
            assert!(!record_control_enabled(ui), "one press, one recording");
            assert!(record_control_waits(ui));
            // A replay has no Record to keep.
            live.set(None);
            player.command(PlayerCommand::SetPlayback(Playback::CatchUp {
                start: 60,
                offset: 15,
                window: None,
            }));
            assert!(!record_control_waits(ui));
        });
        owner.dispose();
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
