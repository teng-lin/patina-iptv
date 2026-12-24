//! Feature-local model for the Recordings mixed-pilot vertical slice.
//!
//! Owns all [`RecordingsStore`] access so the NSH transport only handles
//! versioned display frames and typed action indices.

use iptv_core::recording::JobId;
use iptv_presentation::recording::{DeleteChoice, RecordingAction};
use nsh_core::prelude::Memo;

use crate::stores::recordings::RecordingsStore;

#[cfg(feature = "mixed-screens")]
pub(crate) mod pilot;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Close,
    ReturnToPlayer(JobId),
    Activate(JobId),
    Select(JobId),
    PageFocus(isize),
    Row(JobId, RecordingAction),
    CancelDelete(DeleteChoice),
    ConfirmDelete(DeleteChoice),
}

impl Action {
    /// Pressed on a row or the pager, so only the list's owner may send it.
    /// `Row` comes from the open action menu, which the bundle always draws.
    fn needs_bundle_rows(&self) -> bool {
        matches!(
            self,
            Self::Activate(_) | Self::Select(_) | Self::PageFocus(_)
        )
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    pub(super) store: RecordingsStore,
    covered: Memo<bool>,
    pub(super) section_style: Memo<pilot::RecordingsSectionStyle>,
    keys: Option<Memo<bool>>,
    full_screen: Option<Memo<bool>>,
    custom_list: Option<Memo<bool>>,
}

impl Model {
    pub(crate) fn mount(
        store: RecordingsStore,
        covered: Memo<bool>,
        section_style: Memo<pilot::RecordingsSectionStyle>,
    ) -> Self {
        Self {
            store,
            covered,
            section_style,
            keys: None,
            full_screen: None,
            custom_list: None,
        }
    }

    /// Whether a remote or keyboard is in use, so the page shows its focus.
    pub(crate) fn with_keys(mut self, keys: Memo<bool>) -> Self {
        self.keys = Some(keys);
        self
    }

    pub(super) fn close_focused(self) -> bool {
        self.keys.is_some_and(|keys| keys.get()) && self.store.read_screen(|s| s.rests_on_close())
    }

    pub(crate) fn with_full_screen(mut self, full_screen: Memo<bool>) -> Self {
        self.full_screen = Some(full_screen);
        self
    }

    /// Whether the bundle asks to draw the rows. The frame must not feed this
    /// flag: the projection reads it, so that would be a cycle.
    pub(crate) fn with_custom_list(mut self, custom_list: Memo<bool>) -> Self {
        self.custom_list = Some(custom_list);
        self
    }

    pub(super) fn is_custom_list(self) -> bool {
        self.custom_list.is_some_and(|flag| flag.get())
    }

    pub(super) fn is_full_screen(self) -> bool {
        self.full_screen.is_some_and(|flag| flag.get())
    }

    pub(crate) fn visible(self) -> bool {
        self.store.is_open() && !self.covered.get()
    }

    pub(crate) fn apply(self, action: Action) {
        match action {
            Action::Close => self.store.close(),
            Action::ReturnToPlayer(id) => {
                if self
                    .store
                    .playing_recorded()
                    .is_some_and(|(playing, _)| playing == id)
                    && self.store.read_screen(|s| s.delete_choice().is_none())
                {
                    self.store.return_to_player();
                }
            }
            Action::Activate(id) => {
                if self.store.read_screen(|s| s.delete_choice().is_none()) {
                    self.store.activate_job(id);
                }
            }
            Action::Select(id) => {
                if self
                    .store
                    .read_screen(|s| s.delete_choice().is_none() && !s.row_busy(id))
                {
                    self.store.select_job(id);
                }
            }
            Action::PageFocus(delta) => {
                if self
                    .store
                    .read_screen(|s| !s.actions && s.delete_choice().is_none())
                {
                    let key = if delta < 0 {
                        iptv_nav::Action::MoveUp
                    } else {
                        iptv_nav::Action::MoveDown
                    };
                    for _ in 0..delta.unsigned_abs() {
                        self.store.key(key);
                    }
                }
            }
            Action::Row(id, action) => self.store.perform(id, action),
            Action::CancelDelete(choice) => self.store.cancel_delete(choice),
            Action::ConfirmDelete(choice) => self.store.confirm_delete(choice),
        }
    }
}

#[cfg(test)]
pub(crate) use test_support::{RecordingsHarness, sample_job};

#[cfg(test)]
mod test_support {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    use iptv_core::recording::{Job, JobId, Request, Status};
    use nsh_core::element::create_root;
    use nsh_core::prelude::{Owner, Signal, computed, signal};

    use super::Model;
    use crate::stores::fakes::recordings::{FakeRecordingsPort, FakeRecordingsState};
    use crate::stores::ports::{BoxFuture, NoticePort, StoreNotice, TaskPort};
    use crate::stores::recordings::{RecordingsHooks, RecordingsStore};

    struct ReadyTasks;
    impl TaskPort for ReadyTasks {
        fn spawn(&self, mut task: BoxFuture<()>) {
            assert!(matches!(
                task.as_mut().poll(&mut Context::from_waker(Waker::noop())),
                Poll::Ready(())
            ));
        }
    }

    struct LogNotices(Rc<FakeRecordingsState>);
    impl NoticePort for LogNotices {
        fn notify(&self, notice: StoreNotice) {
            self.0.notices.borrow_mut().push(notice);
        }
    }

    pub(crate) struct RecordingsHarness {
        pub(crate) owner: Owner,
        pub(crate) model: Model,
        state: Rc<FakeRecordingsState>,
        covered: Signal<bool>,
        full_screen: Signal<bool>,
    }

    impl RecordingsHarness {
        pub(crate) fn open(jobs: Vec<Job>) -> Self {
            let state = Rc::new(FakeRecordingsState::default());
            *state.jobs.borrow_mut() = jobs;
            let state_for_root = Rc::clone(&state);
            let (owner, (model, covered, full_screen)) = create_root(move || {
                let played = Rc::clone(&state_for_root);
                let store = RecordingsStore::new(
                    FakeRecordingsPort {
                        state: Rc::clone(&state_for_root),
                    },
                    ReadyTasks,
                    LogNotices(Rc::clone(&state_for_root)),
                    RecordingsHooks {
                        request_parental: Rc::new(|_, current, done| {
                            if current() {
                                done();
                            }
                        }),
                        playing_recorded: Rc::new(|| None),
                        playing_live_channel: Rc::new(|| None),
                        checkpoint_before_playback: Rc::new(|| true),
                        play_recording: Rc::new(move |_, _, _| {
                            played.played.set(played.played.get() + 1)
                        }),
                        stop_playback: Rc::new(|| {}),
                        stop_recording_for_delete: Rc::new(|_, _| None),
                        return_to_player: Rc::new(|| {}),
                        now_minute: Rc::new(|| 100),
                        close_description: Rc::new(|| {}),
                    },
                );
                let covered = signal(false);
                let full_screen = signal(false);
                (
                    Model::mount(
                        store,
                        computed(move || covered.get()),
                        computed(Default::default),
                    )
                    .with_keys(computed(|| true))
                    .with_full_screen(computed(move || full_screen.get()))
                    .with_custom_list(computed(|| true)),
                    covered,
                    full_screen,
                )
            });
            model.store.open();
            Self {
                owner,
                model,
                state,
                covered,
                full_screen,
            }
        }

        pub(crate) fn store(&self) -> RecordingsStore {
            self.model.store
        }

        pub(crate) fn open_actions(&self) {
            let id = self.model.store.read_screen(|s| s.focused().unwrap().id);
            self.model.store.select_job(id);
        }

        pub(crate) fn replace_jobs(&self, jobs: Vec<Job>) {
            *self.state.jobs.borrow_mut() = jobs;
            self.model.store.open();
        }

        pub(crate) fn set_status(&self, id: JobId, status: Status) {
            for job in self.state.jobs.borrow_mut().iter_mut() {
                if job.id == id {
                    job.status = status;
                }
            }
            self.model.store.open();
        }

        pub(crate) fn calls(&self) -> Vec<String> {
            self.state.calls.borrow().clone()
        }

        pub(crate) fn played_count(&self) -> usize {
            self.state.played.get()
        }

        pub(crate) fn clear_calls(&self) {
            self.state.calls.borrow_mut().clear();
        }

        pub(crate) fn has_delete_confirmation(&self) -> bool {
            self.model
                .store
                .read_screen(|s| s.delete_choice().is_some())
        }

        pub(crate) fn set_covered(&self, covered: bool) {
            self.covered.set(covered);
        }

        pub(crate) fn set_full_screen(&self, enabled: bool) {
            self.full_screen.set(enabled);
        }

        pub(crate) fn visible_count(&self) -> usize {
            self.model.store.read_screen(|s| s.visible().count())
        }

        pub(crate) fn is_open(&self) -> bool {
            self.model.store.is_open()
        }

        pub(crate) fn touch_hook() -> (crate::kit::facts::TouchHook, Rc<Cell<usize>>) {
            let count = Rc::new(Cell::new(0usize));
            let c = Rc::clone(&count);
            (
                crate::kit::facts::TouchHook::new(move || c.set(c.get() + 1)),
                count,
            )
        }

        pub(crate) fn dispose(self) {
            self.owner.dispose();
        }
    }

    pub(crate) fn sample_job(id: i64, title: &str, status: Status) -> Job {
        Job {
            id: JobId(id),
            request: Request {
                source: 1,
                channel: format!("ch-{id}"),
                channel_name: "Alpha".to_owned(),
                title: title.to_owned(),
                start: 1_700_000_000,
                end: 1_700_003_600,
            },
            status,
            series_start: None,
            message: String::new(),
            bytes: 1024 * 1024,
            source_current: true,
        }
    }
}
