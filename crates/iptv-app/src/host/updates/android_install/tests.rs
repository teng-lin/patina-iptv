use super::*;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

/// A scripted `PackageInstaller`: each call takes the next scripted answer.
#[derive(Default)]
struct FakeDevice {
    prepared: RefCell<VecDeque<Prepared>>,
    outcomes: RefCell<VecDeque<Outcome>>,
    begins: Cell<bool>,
    commits: Cell<bool>,
    settings: Cell<bool>,
    tv: bool,
    /// The commit finds a recording started meanwhile.
    recording_at_commit: Cell<bool>,
    /// What each check was told: is the APK already staged in a kept session?
    staged: RefCell<Vec<bool>>,
    kept: RefCell<Option<FakeSession>>,
    /// Session events: "begin", "commit", "abandon", "settings", "keep".
    log: std::sync::Arc<std::sync::Mutex<Vec<&'static str>>>,
}

struct FakeSession {
    log: std::sync::Arc<std::sync::Mutex<Vec<&'static str>>>,
    committed: bool,
}

impl UpdateSink for FakeSession {
    fn write(&mut self, _: &[u8]) -> std::io::Result<()> {
        Ok(())
    }
}

impl Drop for FakeSession {
    fn drop(&mut self) {
        if !self.committed {
            self.log.lock().unwrap().push("abandon");
        }
    }
}

impl FakeDevice {
    fn new(prepared: &[Prepared]) -> Self {
        let device = Self::default();
        device.prepared.replace(prepared.iter().copied().collect());
        device.begins.set(true);
        device.commits.set(true);
        device
    }

    fn outcomes(self, outcomes: &[Outcome]) -> Self {
        self.outcomes.replace(outcomes.iter().copied().collect());
        self
    }

    fn log(&self) -> Vec<&'static str> {
        self.log.lock().unwrap().clone()
    }
}

impl Device for FakeDevice {
    type Session = FakeSession;

    fn prepare(&self, _: u64, _: u64, staged: bool) -> Prepared {
        self.staged.borrow_mut().push(staged);
        let mut prepared = self.prepared.borrow_mut();
        // The last answer stands for every later check.
        if prepared.len() > 1 {
            prepared.pop_front().unwrap()
        } else {
            *prepared.front().unwrap()
        }
    }

    fn begin(&self, _: u64) -> Boxed<'_, Option<FakeSession>> {
        self.log.lock().unwrap().push("begin");
        let session = self.begins.get().then(|| FakeSession {
            log: self.log.clone(),
            committed: false,
        });
        Box::pin(async move { session })
    }

    fn commit(&self, mut session: FakeSession) -> Commit<FakeSession> {
        if self.recording_at_commit.get() {
            self.log.lock().unwrap().push("commit deferred");
            return Commit::Recording(session);
        }
        session.committed = self.commits.get();
        self.log.lock().unwrap().push(if session.committed {
            "commit"
        } else {
            "commit refused"
        });
        if session.committed {
            Commit::Committed
        } else {
            Commit::Failed
        }
    }

    fn open_settings(&self) -> bool {
        self.log.lock().unwrap().push("settings");
        self.settings.get()
    }

    fn is_tv(&self) -> bool {
        self.tv
    }

    fn outcome(&self) -> Outcome {
        self.outcomes
            .borrow_mut()
            .pop_front()
            .unwrap_or(Outcome::Failed)
    }

    fn retain(&self, session: FakeSession) {
        self.log.lock().unwrap().push("keep");
        // Replacing the kept session drops (abandons) the earlier one.
        self.kept.replace(Some(session));
    }

    fn take(&self) -> Option<FakeSession> {
        self.kept.take()
    }
}

/// Answers dialogs from a script and records what the panel showed.
#[derive(Default)]
struct FakeScreen {
    answers: RefCell<VecDeque<Answer>>,
    dialogs: RefCell<Vec<Dialog>>,
    notices: RefCell<Vec<&'static str>>,
    closed: Cell<bool>,
}

impl FakeScreen {
    fn new(answers: &[Answer]) -> Self {
        let screen = Self::default();
        screen.answers.replace(answers.iter().copied().collect());
        screen
    }

    fn titles(&self) -> Vec<&'static str> {
        self.dialogs.borrow().iter().map(|d| d.title).collect()
    }

    fn notices(&self) -> Vec<&'static str> {
        self.notices.borrow().clone()
    }
}

impl Screen for FakeScreen {
    fn ask<'a>(&'a self, dialog: Dialog, until: Option<&'a dyn Fn() -> bool>) -> Boxed<'a, Answer> {
        self.dialogs.borrow_mut().push(dialog);
        let answer = self
            .answers
            .borrow_mut()
            .pop_front()
            .expect("a dialog the script did not expect");
        if answer == Answer::Resolved {
            assert!(
                until.is_some_and(|until| until()),
                "resolved without its condition"
            );
        }
        Box::pin(async move { answer })
    }

    fn notify(&self, key: &'static str) {
        self.notices.borrow_mut().push(key);
    }

    fn downloading(&self) {
        self.notify("Downloading…");
    }

    fn tick(&self) -> Boxed<'_, ()> {
        Box::pin(async {})
    }

    fn cancelled(&self) -> bool {
        false
    }

    fn is_open(&self) -> bool {
        !self.closed.get()
    }
}

const APK: u64 = 87 * 1024 * 1024;
const URL: &str = "https://github.com/teng-lin/patina-iptv/releases/tag/v9.8.7";

#[test]
fn explicit_dismissal_wins_when_install_permission_resolves_at_the_same_time() {
    use std::future::{pending, ready};

    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    assert_eq!(
        runtime.block_on(answer_or_permission(ready(None), ready(()))),
        Answer::Dismissed
    );
    assert_eq!(
        runtime.block_on(answer_or_permission(pending(), ready(()))),
        Answer::Resolved
    );
}

/// Runs the flow; how many downloads it started.
fn run(device: &FakeDevice, screen: &FakeScreen, download_ok: bool) -> usize {
    let downloads = Cell::new(0);
    let future = install(device, screen, APK, 1_009_008_007, URL, |session| {
        downloads.set(downloads.get() + 1);
        async move { download_ok.then_some(session) }
    });
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future);
    downloads.get()
}

#[test]
fn a_ready_device_streams_commits_and_waits_for_android_s_confirmation() {
    let device = FakeDevice::new(&[Prepared::Ready]).outcomes(&[
        Outcome::Waiting,
        Outcome::Confirming,
        Outcome::Confirming,
        Outcome::Success,
    ]);
    let screen = FakeScreen::new(&[]);
    run(&device, &screen, true);
    assert_eq!(device.log(), ["begin", "commit"]);
    assert!(
        screen.dialogs.borrow().is_empty(),
        "no dialog of ours before Android's"
    );
    assert_eq!(
        screen.notices(),
        ["Downloading…", "Update installed. Patina will restart.",]
    );
}

#[test]
fn a_failed_download_abandons_the_session_and_offers_try_again() {
    let device = FakeDevice::new(&[Prepared::Ready]);
    let screen = FakeScreen::new(&[Answer::Dismissed]);
    run(&device, &screen, false);
    assert_eq!(device.log(), ["begin", "abandon"]);
    assert_eq!(screen.notices(), ["Downloading…"]);
    let dialogs = screen.dialogs.borrow();
    assert_eq!(dialogs[0].title, "Update failed");
    assert_eq!(
        dialogs[0].body,
        Text::from("Update download failed. Try again.")
    );
    assert_eq!(dialogs[0].actions, [("retry", "Try again")]);
}

#[test]
fn closing_the_panel_during_the_download_keeps_the_verified_session_for_later() {
    let device = FakeDevice::new(&[Prepared::Ready]).outcomes(&[Outcome::Success]);
    let screen = FakeScreen::new(&[]);
    screen.closed.set(true);
    assert_eq!(run(&device, &screen, true), 1);
    assert_eq!(device.log(), ["begin", "keep"]);
    // Asked again: no second download, straight to Android's confirmation.
    device.staged.borrow_mut().clear();
    let screen = FakeScreen::new(&[]);
    assert_eq!(run(&device, &screen, true), 0);
    assert_eq!(device.log(), ["begin", "keep", "commit"]);
    assert!(!screen.notices().contains(&"Downloading…"));
    // The space check knew the APK was already staged: not counted twice.
    assert!(device.staged.borrow()[0]);
}

#[test]
fn a_kept_session_goes_back_when_the_attempt_stops_before_using_it() {
    let device = FakeDevice::new(&[Prepared::Ready]);
    let screen = FakeScreen::new(&[]);
    screen.closed.set(true);
    run(&device, &screen, true);
    // Asked again, and a recording has started meanwhile.
    device
        .prepared
        .replace([Prepared::Recording].into_iter().collect());
    let screen = FakeScreen::new(&[]);
    run(&device, &screen, true);
    assert_eq!(device.log(), ["begin", "keep", "keep"]);
    assert!(device.kept.borrow().is_some(), "still kept, not abandoned");
}

#[test]
fn a_recording_that_starts_at_the_commit_keeps_the_verified_session() {
    let device = FakeDevice::new(&[Prepared::Ready]);
    device.recording_at_commit.set(true);
    let screen = FakeScreen::new(&[]);
    run(&device, &screen, true);
    assert_eq!(device.log(), ["begin", "commit deferred", "keep"]);
    assert_eq!(screen.notices().last(), Some(&RECORDING));
    assert!(
        screen.dialogs.borrow().is_empty(),
        "not reported as a failure"
    );
}

#[test]
fn a_recording_that_starts_during_the_download_keeps_the_session_uncommitted() {
    let device = FakeDevice::new(&[Prepared::Ready, Prepared::Recording]);
    let screen = FakeScreen::new(&[]);
    run(&device, &screen, true);
    assert_eq!(device.log(), ["begin", "keep"]);
    assert_eq!(screen.notices().last(), Some(&RECORDING));
}

#[test]
fn the_permission_dialog_opens_settings_then_continues_by_itself_once_allowed() {
    let device = FakeDevice::new(&[
        Prepared::NeedsPermission,
        // Allowed once the viewer returns from settings: the dialog's own
        // check sees it and the dialog resolves itself.
        Prepared::Ready,
    ])
    .outcomes(&[Outcome::Success]);
    device.settings.set(true);
    let screen = FakeScreen::new(&[Answer::Action("settings"), Answer::Resolved]);
    run(&device, &screen, true);
    assert_eq!(device.log(), ["settings", "begin", "commit"]);
    let dialogs = screen.dialogs.borrow();
    assert_eq!(
        dialogs[0].actions[0].0, "settings",
        "Open settings has focus"
    );
    assert_eq!(dialogs[0], dialogs[1], "the same dialog stays up meanwhile");
    assert_eq!(dialogs[0].dismiss, "Cancel");
}

#[test]
fn without_a_settings_screen_the_dialog_shows_plain_steps() {
    // Fire OS builds that hide the app from the list, and uncertified boxes.
    let mut device = FakeDevice::new(&[Prepared::NeedsPermission, Prepared::NeedsPermission]);
    device.tv = true;
    let screen = FakeScreen::new(&[Answer::Action("settings"), Answer::Dismissed]);
    run(&device, &screen, true);
    assert_eq!(device.log(), ["settings"]);
    let dialogs = screen.dialogs.borrow();
    assert_eq!(dialogs[1], steps(true));
    assert!(dialogs[1].body.0.contains("Fire TV:") && dialogs[1].body.0.contains("Android TV:"));
    assert_eq!(dialogs[1].actions, [("retry", "Try again")]);
}

#[test]
fn show_steps_then_try_again_checks_the_permission_again() {
    let device = FakeDevice::new(&[Prepared::NeedsPermission, Prepared::Ready])
        .outcomes(&[Outcome::Declined]);
    let screen = FakeScreen::new(&[
        Answer::Action("steps"),
        Answer::Action("retry"),
        Answer::Dismissed,
    ]);
    run(&device, &screen, true);
    assert_eq!(device.log(), ["begin", "commit"]);
    // Declined on Android's screen: said so, with Try again.
    let dialogs = screen.dialogs.borrow();
    assert_eq!(dialogs[1].body, Text::from(HANDHELD_STEPS));
    let declined = dialogs.last().unwrap();
    assert_eq!(declined.title, "Update cancelled");
    assert_eq!(declined.body, Text::from("The installation was cancelled."));
    assert_eq!(declined.actions, [("retry", "Try again")]);
}

#[test]
fn back_on_the_permission_dialog_ends_without_downloading() {
    let device = FakeDevice::new(&[Prepared::NeedsPermission]);
    let screen = FakeScreen::new(&[Answer::Dismissed]);
    run(&device, &screen, true);
    assert!(device.log().is_empty());
}

#[test]
fn a_device_without_an_installer_shows_the_address_to_open_elsewhere() {
    let device = FakeDevice::new(&[Prepared::NoInstaller]);
    let screen = FakeScreen::new(&[Answer::Dismissed]);
    run(&device, &screen, true);
    let dialogs = screen.dialogs.borrow();
    assert_eq!(dialogs[0], unsupported(URL));
    assert_eq!(dialogs[0].body.1, [("url", URL.to_owned())]);
    assert!(dialogs[0].actions.is_empty(), "Close is the only action");
    assert!(device.log().is_empty());
}

#[test]
fn too_little_space_says_how_much_and_try_again_rechecks() {
    let device = FakeDevice::new(&[Prepared::NoSpace, Prepared::NoSpace, Prepared::Ready])
        .outcomes(&[Outcome::Success]);
    let screen = FakeScreen::new(&[Answer::Action("retry"), Answer::Action("retry")]);
    run(&device, &screen, true);
    assert_eq!(screen.titles(), ["Not enough space", "Not enough space"]);
    // 87 MB plus the 64 MB margin.
    assert_eq!(
        screen.dialogs.borrow()[0].body.1,
        [("size", "151".to_owned())]
    );
    assert_eq!(device.log(), ["begin", "commit"]);
}

#[test]
fn recording_or_an_installed_version_end_with_a_notice_and_no_session() {
    for (prepared, notice) in [
        (Prepared::Recording, RECORDING),
        (
            Prepared::NotNewer,
            "This version of Patina is already installed.",
        ),
    ] {
        let device = FakeDevice::new(&[prepared]);
        let screen = FakeScreen::new(&[]);
        run(&device, &screen, true);
        assert_eq!(screen.notices(), [notice]);
        assert!(device.log().is_empty());
    }
}

#[test]
fn android_s_refusals_are_plain_dialogs_and_try_again_starts_over() {
    for (outcome, body) in [
        (Outcome::Refused, "Android refused this update package."),
        (
            Outcome::Storage,
            "There was not enough space to install the update. Free up space, then try again.",
        ),
        (
            Outcome::Blocked,
            "This device's settings block installing apps.",
        ),
        (
            Outcome::Failed,
            "The update could not be installed. Try again.",
        ),
    ] {
        let device = FakeDevice::new(&[Prepared::Ready]).outcomes(&[outcome, Outcome::Success]);
        let screen = FakeScreen::new(&[Answer::Action("retry")]);
        run(&device, &screen, true);
        assert_eq!(
            screen.dialogs.borrow()[0].body,
            Text::from(body),
            "{outcome:?}"
        );
        assert_eq!(screen.titles(), ["Update failed"]);
        // Try again ran a whole new attempt: a new session and download.
        assert_eq!(device.log(), ["begin", "commit", "begin", "commit"]);
    }
}

#[test]
fn no_confirmation_screen_after_the_commit_is_the_cannot_install_state() {
    let device = FakeDevice::new(&[Prepared::Ready]).outcomes(&[Outcome::Unavailable]);
    let screen = FakeScreen::new(&[Answer::Dismissed]);
    run(&device, &screen, true);
    assert_eq!(screen.dialogs.borrow()[0], unsupported(URL));
}

#[test]
fn a_session_android_cannot_create_or_commit_is_a_retryable_failure() {
    let device = FakeDevice::new(&[Prepared::Ready]);
    device.begins.set(false);
    let screen = FakeScreen::new(&[Answer::Dismissed]);
    run(&device, &screen, true);
    assert_eq!(
        screen.dialogs.borrow()[0].body,
        Text::from("Android could not prepare the installation. Try again.")
    );
    let device = FakeDevice::new(&[Prepared::Ready]);
    device.commits.set(false);
    let screen = FakeScreen::new(&[Answer::Dismissed]);
    run(&device, &screen, true);
    assert_eq!(device.log(), ["begin", "commit refused", "abandon"]);
}

#[test]
fn state_codes_match_the_kotlin_constants() {
    // hosts/android/.../InstallStates.kt
    for (code, prepared) in [
        (0, Prepared::Ready),
        (1, Prepared::Recording),
        (2, Prepared::NoInstaller),
        (3, Prepared::NeedsPermission),
        (4, Prepared::NoSpace),
        (5, Prepared::NotNewer),
        (-1, Prepared::NoInstaller),
    ] {
        assert_eq!(Prepared::from_code(code), prepared);
    }
    for (code, outcome) in [
        (10, Outcome::Waiting),
        (11, Outcome::Waiting),
        (12, Outcome::Confirming),
        (13, Outcome::Success),
        (14, Outcome::Declined),
        (15, Outcome::Refused),
        (16, Outcome::Storage),
        (17, Outcome::Blocked),
        (18, Outcome::Failed),
        (19, Outcome::Unavailable),
    ] {
        assert_eq!(Outcome::from_code(code), outcome);
    }
    assert_eq!(space_needed(APK), APK + 64 * 1024 * 1024);
    assert_eq!(space_needed(400 * 1024 * 1024), 600 * 1024 * 1024);
}
