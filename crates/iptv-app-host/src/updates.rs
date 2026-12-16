//! Platform release checks and installer handoffs.
use std::{future::Future, pin::Pin};

use iptv_core::{
    capabilities::{FormFactor, Platform},
    message::key,
};

pub use iptv_runtime::app_updates::{
    github::{CheckError, ReleaseCheck, ReleaseStatus},
    state::{Channel, Frequency, Snapshot, Trigger},
};

mod service;
pub use service::Service;

#[cfg(target_os = "android")]
mod android;
#[cfg(any(target_os = "android", test))]
mod android_install;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

#[cfg(any(
    target_os = "android",
    target_os = "linux",
    target_os = "windows",
    target_os = "macos"
))]
mod package;
#[cfg(not(any(
    target_os = "android",
    target_os = "linux",
    target_os = "windows",
    target_os = "macos"
)))]
#[path = "updates/unavailable.rs"]
mod package;
pub use package::{
    action_for, automatic_install_supported, can_cancel_install, try_cancel_current,
    verified_instructions_supported,
};

pub const AVAILABLE: bool = super::ANDROID || super::LINUX || super::MACOS || super::WINDOWS;
pub const RELEASES: &str = "https://github.com/teng-lin/patina-iptv/releases";

#[derive(Clone, Copy)]
pub struct Metadata {
    pub platform: Platform,
    pub form_factor: FormFactor,
    pub direct_apk: Option<bool>,
    pub android_build: Option<(u64, u64)>,
}

impl Metadata {
    /// Android distinguishes distribution channels only after the activity reports them.
    pub fn ready(self) -> bool {
        self.platform != Platform::Android
            || match self.direct_apk {
                Some(false) => true,
                Some(true) => self.android_build.is_some(),
                None => false,
            }
    }
}

/// An app-owned update prompt. The title and button labels are catalog keys.
pub struct Prompt {
    pub title: &'static str,
    pub description: String,
    pub actions: Vec<PromptAction>,
    pub dismiss: &'static str,
}

pub enum PromptAction {
    Answer {
        id: &'static str,
        label: &'static str,
    },
    CopyCommand(String),
}

impl From<(&'static str, &'static str)> for PromptAction {
    fn from((id, label): (&'static str, &'static str)) -> Self {
        Self::Answer { id, label }
    }
}

/// UI effects a native installer may request while its originating owner lives.
pub trait UpdatePrompts {
    fn notify(&self, key: &'static str);
    #[allow(dead_code)] // Only the in-app downloaders report these stages.
    fn stage(&self, key: &'static str);
    fn translate(&self, key: &'static str) -> &'static str;
    /// A catalog message with `{named}` values filled in.
    #[allow(dead_code)] // Android installation dialogs.
    fn format(&self, key: &'static str, values: &[(&'static str, String)]) -> String;
    #[allow(dead_code)] // Used during native package handoff.
    fn is_open(&self) -> bool;
    fn is_live(&self) -> bool;
    fn cancelled(&self) -> bool;
    fn wait_cancelled(&self) -> Pin<Box<dyn Future<Output = ()> + '_>>;
    fn ask(&self, prompt: Prompt) -> Pin<Box<dyn Future<Output = Option<&'static str>> + '_>>;
    fn open_url<'a>(&'a self, url: &'a str) -> Pin<Box<dyn Future<Output = ()> + 'a>>;
    #[allow(dead_code)] // Windows installer handoff.
    fn close_after_shutdown(&self);
    #[allow(dead_code)] // macOS relaunch approval.
    fn flush_bookmarks(&self);
}

pub async fn open_download_url(url: &str, prompts: &impl UpdatePrompts) {
    if !nsh_core::prelude::open_url(url).await {
        prompts
            .ask(Prompt {
                title: key("Release notes and downloads"),
                description: url.to_owned(),
                actions: Vec::new(),
                dismiss: key("Close"),
            })
            .await;
    }
}

pub async fn until_cancelled<T>(
    operation: impl Future<Output = T>,
    cancellation: impl Future<Output = ()>,
    cancelled: impl Fn() -> bool,
) -> Option<T> {
    let mut operation = std::pin::pin!(operation);
    let mut cancellation = std::pin::pin!(cancellation);
    std::future::poll_fn(move |context| {
        // Check the flag even if the authorization wakes before the timer does.
        if cancelled() || cancellation.as_mut().poll(context).is_ready() {
            return std::task::Poll::Ready(None);
        }
        operation.as_mut().poll(context).map(Some)
    })
    .await
}

pub async fn until_update_cancelled<T>(
    prompts: &impl UpdatePrompts,
    operation: impl Future<Output = T>,
) -> Option<T> {
    until_cancelled(operation, prompts.wait_cancelled(), || {
        !prompts.is_live() || prompts.cancelled()
    })
    .await
}
