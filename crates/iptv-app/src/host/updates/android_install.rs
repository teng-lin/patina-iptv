//! The direct APK's in-app installation, as D-pad states in the update panel.
//!
//! The device side ([`Device`]) is Android's `PackageInstaller` session
//! (`hosts/android/.../SessionInstaller.kt`, through `android.rs`). The screen
//! side ([`Screen`]) shows dialogs with a focused default action; Back closes
//! them. Both are traits so the unit tests drive every state without a device.
use std::{future::Future, pin::Pin};

use iptv_core::message::key;
use iptv_runtime::app_updates::UpdateSink;

/// Whether a download may start (`InstallStates.prepared`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Prepared {
    Ready,
    Recording,
    NoInstaller,
    NeedsPermission,
    NoSpace,
    NotNewer,
}

impl Prepared {
    pub(super) fn from_code(code: i32) -> Self {
        match code {
            0 => Self::Ready,
            1 => Self::Recording,
            3 => Self::NeedsPermission,
            4 => Self::NoSpace,
            5 => Self::NotNewer,
            _ => Self::NoInstaller,
        }
    }
}

/// Android's answer to the commit (`InstallStates.fromStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Waiting,
    Confirming,
    Success,
    Declined,
    Refused,
    Storage,
    Blocked,
    Failed,
    Unavailable,
}

impl Outcome {
    pub(super) fn from_code(code: i32) -> Self {
        match code {
            10 | 11 => Self::Waiting,
            12 => Self::Confirming,
            13 => Self::Success,
            14 => Self::Declined,
            15 => Self::Refused,
            16 => Self::Storage,
            17 => Self::Blocked,
            19 => Self::Unavailable,
            _ => Self::Failed,
        }
    }
}

/// What became of a commit (`UpdateHost.commit`).
pub(super) enum Commit<S> {
    /// Android has it: its confirmation follows.
    Committed,
    /// A recording started meanwhile: the verified session comes back.
    Recording(S),
    /// Android could not take it; the session was abandoned.
    Failed,
}

pub(super) trait Device {
    /// Dropping it unfinished abandons the session.
    type Session: UpdateSink;
    /// With `staged`, the APK is already in a kept session: only the room
    /// to install it counts.
    fn prepare(&self, length: u64, code: u64, staged: bool) -> Prepared;
    /// Creates the session, off the UI thread: Android allocates the APK's
    /// whole length before it returns.
    fn begin(&self, length: u64) -> Boxed<'_, Option<Self::Session>>;
    /// Hands the verified session to Android.
    fn commit(&self, session: Self::Session) -> Commit<Self::Session>;
    fn open_settings(&self) -> bool;
    fn outcome(&self) -> Outcome;
    /// Keeps the verified, uncommitted session for this device's asset
    /// (in the runtime, which abandons it on replacement or cancellation).
    fn retain(&self, session: Self::Session);
    /// The session kept for exactly this device's asset, if any.
    fn take(&self) -> Option<Self::Session>;
}

/// A dialog's text: a catalog key, with `{named}` values when it has any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Text(pub &'static str, pub Vec<(&'static str, String)>);

impl From<&'static str> for Text {
    fn from(key: &'static str) -> Self {
        Self(key, Vec::new())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Dialog {
    pub title: &'static str,
    pub body: Text,
    /// The first action has focus.
    pub actions: Vec<(&'static str, &'static str)>,
    /// Also what Back does.
    pub cancel: (&'static str, &'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Answer {
    Action(&'static str),
    /// Back, or the cancel button.
    Dismissed,
    /// What the dialog waited for happened, so it closed by itself.
    Resolved,
}

pub(super) type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

pub(super) trait Screen {
    /// Shows `dialog`; with `until`, also closes it once `until()` holds.
    fn ask<'a>(&'a self, dialog: Dialog, until: Option<&'a dyn Fn() -> bool>) -> Boxed<'a, Answer>;
    fn notify(&self, key: &'static str);
    /// About a quarter of a second.
    fn tick(&self) -> Boxed<'_, ()>;
    fn cancelled(&self) -> bool;
    fn is_open(&self) -> bool;
}

const RECORDING: &str = key("Finish recording before installing the update.");

fn retry_or_close(title: &'static str, body: impl Into<Text>) -> Dialog {
    Dialog {
        title,
        body: body.into(),
        actions: vec![("retry", key("Try again"))],
        cancel: ("close", key("Close")),
    }
}

fn unsupported(url: &str) -> Dialog {
    Dialog {
        title: key("Can't install updates here"),
        body: Text(
            key(
                "This device can't install updates inside Patina. On a phone or computer, open {url}",
            ),
            vec![("url", url.to_owned())],
        ),
        actions: Vec::new(),
        cancel: ("close", key("Close")),
    }
}

fn permission() -> Dialog {
    Dialog {
        title: key("Allow Patina to install updates"),
        body: key(
            "Android asks once before Patina can install its own updates. Choose Open settings, allow Patina, then come back.",
        )
        .into(),
        actions: vec![
            ("settings", key("Open settings")),
            ("steps", key("Show steps")),
        ],
        cancel: ("cancel", key("Cancel")),
    }
}

// Under rustfmt's 200-byte line limit: the Try again button says what follows.
const STEPS: &str = key(
    "Android TV: Settings > Apps > Security & restrictions > Unknown sources > Patina. Fire TV: Settings > My Fire TV > Developer options > Install unknown apps > Patina.",
);

fn steps() -> Dialog {
    Dialog {
        title: key("Allow Patina to install updates"),
        body: STEPS.into(),
        actions: vec![("retry", key("Try again"))],
        cancel: ("cancel", key("Cancel")),
    }
}

fn megabytes(bytes: u64) -> String {
    bytes.div_ceil(1024 * 1024).to_string()
}

/// `InstallStates.spaceNeeded`: the session's copy plus what installing unpacks.
pub(super) fn space_needed(length: u64) -> u64 {
    length + (64 * 1024 * 1024).max(length / 2)
}

/// A session kept from an earlier attempt, taken for this one: whatever this
/// attempt does not use goes back to be kept.
struct Kept<'d, D: Device> {
    device: &'d D,
    session: Option<D::Session>,
}

impl<D: Device> Drop for Kept<'_, D> {
    fn drop(&mut self) {
        if let Some(session) = self.session.take() {
            self.device.retain(session);
        }
    }
}

/// Installs the verified update, again for as long as a failure's dialog is
/// answered with Try again. `download` streams the verified asset into the
/// session and returns it only when the length and SHA-256 matched.
pub(super) async fn install<D, S, F, Fut>(
    device: &D,
    screen: &S,
    length: u64,
    code: u64,
    url: &str,
    download: F,
) where
    D: Device,
    S: Screen,
    F: Fn(D::Session) -> Fut,
    Fut: Future<Output = Option<D::Session>>,
{
    while attempt(device, screen, length, code, url, &download).await {}
}

/// One attempt; whether the viewer asked to try again.
async fn attempt<D, S, F, Fut>(
    device: &D,
    screen: &S,
    length: u64,
    code: u64,
    url: &str,
    download: &F,
) -> bool
where
    D: Device,
    S: Screen,
    F: Fn(D::Session) -> Fut,
    Fut: Future<Output = Option<D::Session>>,
{
    // A download finished while the panel was closed is offered without a
    // second one, and its space is not counted twice.
    let mut kept = Kept {
        device,
        session: device.take(),
    };
    let staged = kept.session.is_some();
    let permitted = || device.prepare(length, code, staged) != Prepared::NeedsPermission;
    'prepare: loop {
        if screen.cancelled() {
            // Cancelling abandons a kept session too.
            drop(kept.session.take());
            return false;
        }
        match device.prepare(length, code, staged) {
            Prepared::Ready => break,
            Prepared::Recording => {
                screen.notify(RECORDING);
                return false;
            }
            Prepared::NotNewer => {
                screen.notify(key("This version of Patina is already installed."));
                return false;
            }
            Prepared::NoInstaller => {
                screen.ask(unsupported(url), None).await;
                return false;
            }
            Prepared::NoSpace => {
                let dialog = retry_or_close(
                    key("Not enough space"),
                    Text(
                        key(
                            "Patina needs {size} MB free to install the update. Free up space, then try again.",
                        ),
                        vec![("size", megabytes(space_needed(length)))],
                    ),
                );
                if screen.ask(dialog, None).await != Answer::Action("retry") {
                    return false;
                }
            }
            Prepared::NeedsPermission => {
                let mut dialog = permission();
                loop {
                    match screen.ask(dialog.clone(), Some(&permitted)).await {
                        // Back from Android's settings with the permission.
                        Answer::Resolved | Answer::Action("retry") => continue 'prepare,
                        // Stay on this dialog: it closes once Patina is allowed.
                        Answer::Action("settings") if device.open_settings() => {}
                        Answer::Action("settings" | "steps") => dialog = steps(),
                        _ => return false,
                    }
                }
            }
        }
    }
    let failed = |body: &'static str| retry_or_close(key("Update failed"), body);
    let session = if let Some(session) = kept.session.take() {
        session
    } else {
        screen.notify(key("Downloading…"));
        let Some(session) = device.begin(length).await else {
            let dialog = failed(key(
                "Android could not prepare the installation. Try again.",
            ));
            return screen.ask(dialog, None).await == Answer::Action("retry");
        };
        // Cancelled while Android allocated it: abandoned.
        if screen.cancelled() {
            return false;
        }
        let Some(session) = download(session).await else {
            if screen.cancelled() {
                return false;
            }
            let dialog = failed(key("Update download failed. Try again."));
            return screen.ask(dialog, None).await == Answer::Action("retry");
        };
        session
    };
    // Cancelling abandons the session; closing the panel keeps it for later.
    if screen.cancelled() {
        return false;
    }
    if !screen.is_open() {
        device.retain(session);
        return false;
    }
    if device.prepare(length, code, true) == Prepared::Recording {
        device.retain(session);
        screen.notify(RECORDING);
        return false;
    }
    match device.commit(session) {
        Commit::Committed => {}
        // A recording started at the last moment: kept, as above.
        Commit::Recording(session) => {
            device.retain(session);
            screen.notify(RECORDING);
            return false;
        }
        Commit::Failed => {
            let dialog = failed(key("Android could not open the installer. Try again."));
            return screen.ask(dialog, None).await == Answer::Action("retry");
        }
    }
    screen.notify(key("Confirm the installation on the Android screen."));
    loop {
        let dialog = match device.outcome() {
            Outcome::Waiting | Outcome::Confirming => {
                // Android carries on without the panel; stop polling it.
                if screen.cancelled() || !screen.is_open() {
                    return false;
                }
                screen.tick().await;
                continue;
            }
            // Android replaces Patina and ends this process.
            Outcome::Success => {
                screen.notify(key("Update installed. Patina will restart."));
                return false;
            }
            Outcome::Declined => retry_or_close(
                key("Update cancelled"),
                key("The installation was cancelled."),
            ),
            Outcome::Refused => failed(key("Android refused this update package.")),
            Outcome::Storage => failed(key(
                "There was not enough space to install the update. Free up space, then try again.",
            )),
            Outcome::Blocked => failed(key("This device's settings block installing apps.")),
            Outcome::Unavailable => unsupported(url),
            Outcome::Failed => failed(key("The update could not be installed. Try again.")),
        };
        return screen.ask(dialog, None).await == Answer::Action("retry");
    }
}

/// The update panel's prompts as a [`Screen`]: native alert dialogs, which
/// take the D-pad's focus on their first action and close on Back.
#[cfg(target_os = "android")]
pub(super) struct PromptScreen<'a, P>(pub &'a P);

#[cfg(target_os = "android")]
impl<P: super::UpdatePrompts> Screen for PromptScreen<'_, P> {
    fn ask<'a>(&'a self, dialog: Dialog, until: Option<&'a dyn Fn() -> bool>) -> Boxed<'a, Answer> {
        Box::pin(async move {
            let prompts = self.0;
            let Text(body, values) = &dialog.body;
            let description = if values.is_empty() {
                prompts.translate(body).to_owned()
            } else {
                prompts.format(body, values)
            };
            let mut options = nsh_base::alert_dialog()
                .title(prompts.translate(dialog.title))
                .description(description)
                .close_on_escape(true);
            // NSH makes the last button Android's positive one, which Android
            // focuses for a remote: the cancel first, the main action last.
            let (cancel, label) = dialog.cancel;
            options = options.cancel(cancel, prompts.translate(label));
            for (id, label) in dialog.actions.iter().rev() {
                options = options.action(*id, prompts.translate(label));
            }
            let shown = options.show();
            let closer = shown.closer();
            let resolved = std::cell::Cell::new(false);
            let watch = async {
                let Some(until) = until else {
                    return std::future::pending::<()>().await;
                };
                loop {
                    self.tick().await;
                    if until() {
                        resolved.set(true);
                        if let Some(closer) = &closer {
                            closer.close();
                        }
                        return;
                    }
                }
            };
            let answer = {
                let mut shown = std::pin::pin!(shown);
                let mut watch = std::pin::pin!(watch);
                std::future::poll_fn(|context| {
                    if let std::task::Poll::Ready(answer) = shown.as_mut().poll(context) {
                        return std::task::Poll::Ready(Some(answer));
                    }
                    watch.as_mut().poll(context).map(|()| None)
                })
                .await
            };
            if resolved.get() {
                return Answer::Resolved;
            }
            match answer
                .and_then(Result::ok)
                .and_then(|answer| answer.action)
                .and_then(|id| {
                    dialog
                        .actions
                        .iter()
                        .find(|(action, _)| *action == id.as_ref())
                }) {
                Some((id, _)) => Answer::Action(id),
                None => Answer::Dismissed,
            }
        })
    }

    fn notify(&self, key: &'static str) {
        self.0.notify(key);
    }

    fn tick(&self) -> Boxed<'_, ()> {
        Box::pin(async {
            let (send, reply) = futures_channel::oneshot::channel();
            let _timer =
                nsh_core::prelude::set_timeout(std::time::Duration::from_millis(250), move || {
                    let _ = send.send(());
                });
            let _ = reply.await;
        })
    }

    fn cancelled(&self) -> bool {
        self.0.cancelled()
    }

    fn is_open(&self) -> bool {
        self.0.is_open()
    }
}

#[cfg(test)]
mod tests;
