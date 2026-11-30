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

pub(super) trait Device {
    /// Dropping it unfinished abandons the session.
    type Session: UpdateSink;
    fn prepare(&self, length: u64, code: u64) -> Prepared;
    fn begin(&self, length: u64) -> Option<Self::Session>;
    /// Hands the verified session to Android; false means it was abandoned.
    fn commit(&self, session: Self::Session) -> bool;
    fn open_settings(&self) -> bool;
    fn outcome(&self) -> Outcome;
    /// Keeps a verified, uncommitted session for this exact asset, replacing
    /// (abandoning) any other one.
    fn retain(&self, asset: &str, session: Self::Session);
    /// The session kept for exactly this asset, if any; any other is abandoned.
    fn take(&self, asset: &str) -> Option<Self::Session>;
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

fn steps() -> Dialog {
    Dialog {
        title: key("Allow Patina to install updates"),
        body: key(
            "On Android TV, open Settings > Apps > Security & restrictions > Unknown sources and turn on Patina. On Fire TV, open Settings > My Fire TV > Developer options > Install unknown apps and turn on Patina. Then come back and choose Try again.",
        )
        .into(),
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

/// Installs the verified update, again for as long as a failure's dialog is
/// answered with Try again. `download` streams the verified asset into the
/// session and returns it only when the length and SHA-256 matched.
pub(super) async fn install<D, S, F, Fut>(
    device: &D,
    screen: &S,
    asset: &str,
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
    while attempt(device, screen, asset, length, code, url, &download).await {}
}

/// One attempt; whether the viewer asked to try again.
async fn attempt<D, S, F, Fut>(
    device: &D,
    screen: &S,
    asset: &str,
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
    let permitted = || device.prepare(length, code) != Prepared::NeedsPermission;
    'prepare: loop {
        if screen.cancelled() {
            return false;
        }
        match device.prepare(length, code) {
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
    // A download finished after the panel closed is offered without a second one.
    let session = if let Some(session) = device.take(asset) {
        session
    } else {
        screen.notify(key("Downloading…"));
        let Some(session) = device.begin(length) else {
            let dialog = failed(key(
                "Android could not prepare the installation. Try again.",
            ));
            return screen.ask(dialog, None).await == Answer::Action("retry");
        };
        let Some(session) = download(session).await else {
            if !screen.cancelled() {
                screen.notify(key("Update download failed. Try again."));
            }
            return false;
        };
        session
    };
    // Cancelling abandons the session; closing the panel keeps it for later.
    if screen.cancelled() {
        return false;
    }
    if !screen.is_open() {
        device.retain(asset, session);
        return false;
    }
    if device.prepare(length, code) == Prepared::Recording {
        device.retain(asset, session);
        screen.notify(RECORDING);
        return false;
    }
    if !device.commit(session) {
        let dialog = failed(key("Android could not open the installer. Try again."));
        return screen.ask(dialog, None).await == Answer::Action("retry");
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
            Outcome::Declined => {
                screen.notify(key("The installation was cancelled."));
                return false;
            }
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
                let args: Vec<_> = values
                    .iter()
                    .map(|(name, value)| (*name, value.as_str().into()))
                    .collect();
                // `trf` translates the key itself.
                crate::kit::i18n::trf(body, &args)
            };
            let mut options = nsh_base::alert_dialog()
                .title(prompts.translate(dialog.title))
                .description(description)
                .close_on_escape(true);
            for (id, label) in &dialog.actions {
                options = options.action(*id, prompts.translate(label));
            }
            let (cancel, label) = dialog.cancel;
            options = options.cancel(cancel, prompts.translate(label));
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
