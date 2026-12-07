//! Live runtime and host port for [`UpdatesStore`].

use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use iptv_runtime::Runtime;
use nsh_core::prelude::set_clipboard_text;

use crate::host::updates::{
    self as host, Channel, Frequency, Metadata, Prompt, ReleaseCheck, Service, Snapshot, Trigger,
    UpdatePrompts,
};
use crate::stores::ports::BoxFuture;
use crate::stores::updates::UpdatesPort;

struct DynPrompts(Rc<dyn UpdatePrompts>);

impl UpdatePrompts for DynPrompts {
    fn notify(&self, key: &'static str) {
        self.0.notify(key);
    }

    fn stage(&self, key: &'static str) {
        self.0.stage(key);
    }

    fn translate(&self, key: &'static str) -> &'static str {
        self.0.translate(key)
    }

    fn format(&self, key: &'static str, values: &[(&'static str, String)]) -> String {
        self.0.format(key, values)
    }

    fn is_open(&self) -> bool {
        self.0.is_open()
    }

    fn is_live(&self) -> bool {
        self.0.is_live()
    }

    fn cancelled(&self) -> bool {
        self.0.cancelled()
    }

    fn wait_cancelled(&self) -> Pin<Box<dyn Future<Output = ()> + '_>> {
        self.0.wait_cancelled()
    }

    fn ask(&self, prompt: Prompt) -> Pin<Box<dyn Future<Output = Option<&'static str>> + '_>> {
        self.0.ask(prompt)
    }

    fn open_url<'a>(&'a self, url: &'a str) -> Pin<Box<dyn Future<Output = ()> + 'a>> {
        self.0.open_url(url)
    }

    fn close_after_shutdown(&self) {
        self.0.close_after_shutdown();
    }

    fn flush_bookmarks(&self) {
        self.0.flush_bookmarks();
    }
}

pub(crate) struct LiveUpdatesPort {
    runtime: Rc<Runtime>,
}

impl LiveUpdatesPort {
    pub(crate) fn new(runtime: Rc<Runtime>) -> Self {
        Self { runtime }
    }

    fn service(&self) -> Service {
        Service::new(Rc::clone(&self.runtime))
    }
}

impl UpdatesPort for LiveUpdatesPort {
    fn available(&self) -> bool {
        host::AVAILABLE
    }

    fn supported(&self) -> bool {
        !crate::host::is_tui_mode() && !crate::host::IPAD
    }

    fn scheduled_enabled(&self) -> bool {
        #[cfg(feature = "test-support")]
        return std::env::var_os("IPTV_TEST_UPDATE_API").is_some();
        #[cfg(not(feature = "test-support"))]
        true
    }

    fn releases_url(&self) -> &'static str {
        host::RELEASES
    }

    fn metadata(&self) -> Metadata {
        let report = crate::wiring::device::reported();
        let device = crate::wiring::device::host();
        Metadata {
            platform: device.platform,
            form_factor: device.form_factor,
            direct_apk: report.and_then(|report| report.direct_apk),
            android_build: report.and_then(|report| report.direct_android_build),
        }
    }

    fn snapshot(&self) -> Snapshot {
        self.service().snapshot()
    }

    fn manual_check_pending(&self) -> bool {
        self.service().manual_check_pending()
    }

    fn queue_manual_check(&self) {
        self.service().queue_manual_check();
    }

    fn progress(&self) -> Option<(u64, u64)> {
        self.service().progress()
    }

    fn pending_url(&self) -> Option<String> {
        self.service().pending_url()
    }

    fn frequency(&self) -> Frequency {
        match self.runtime.settings().choice(
            iptv_settings::keys::APP_UPDATE_FREQUENCY,
            &iptv_settings::Target::Global,
        ) {
            "never" => Frequency::Never,
            _ => Frequency::OnLaunch,
        }
    }

    fn channel(&self) -> Channel {
        Channel::from_setting(self.runtime.settings().choice(
            iptv_settings::keys::APP_UPDATE_CHANNEL,
            &iptv_settings::Target::Global,
        ))
    }

    fn invalidate_cache(&self) {
        self.service().invalidate_cache();
    }

    fn automatic_install_supported(&self, metadata: Metadata) -> bool {
        host::automatic_install_supported(metadata)
    }

    fn verified_instructions_supported(&self) -> bool {
        host::verified_instructions_supported()
    }

    fn can_cancel_install(&self) -> bool {
        host::can_cancel_install(&self.runtime)
    }

    fn try_cancel_current(&self) -> bool {
        host::try_cancel_current(&self.runtime)
    }

    fn cancel_download(&self) {
        self.service().cancel_download();
    }

    fn skip(&self, version: &str) {
        self.service().skip(version);
    }

    fn acknowledge(&self) {
        self.service().acknowledge();
    }

    fn copy_clipboard(&self, text: String) {
        drop(set_clipboard_text(text));
    }

    fn restore(&self) -> BoxFuture<Result<(), String>> {
        let service = self.service();
        Box::pin(async move { service.restore().await.map_err(|e| e.to_string()) })
    }

    fn persist(&self) -> BoxFuture<Result<(), String>> {
        let service = self.service();
        Box::pin(async move { service.persist().await.map_err(|e| e.to_string()) })
    }

    fn begin_check(
        &self,
        trigger: Trigger,
        frequency: Frequency,
        metadata: Metadata,
    ) -> Option<BoxFuture<()>> {
        let channel = self.channel();
        let fut = self
            .service()
            .begin_check(trigger, frequency, channel, metadata)?;
        Some(Box::pin(fut))
    }

    fn open_download_url(&self, url: String, prompts: Rc<dyn UpdatePrompts>) -> BoxFuture<()> {
        Box::pin(async move {
            let prompts = DynPrompts(prompts);
            host::open_download_url(&url, &prompts).await;
        })
    }

    fn run_install(
        &self,
        metadata: Metadata,
        check: ReleaseCheck,
        prompts: Rc<dyn UpdatePrompts>,
    ) -> BoxFuture<()> {
        let owner = Rc::clone(&self.runtime);
        let channel = self.channel();
        Box::pin(async move {
            let prompts = DynPrompts(prompts);
            let Some(result) = host::until_update_cancelled(
                &prompts,
                host::action_for(&owner, metadata, channel, &check),
            )
            .await
            else {
                return;
            };
            match result {
                Ok(Some(action)) => {
                    if prompts.cancelled() {
                        return;
                    }
                    action.run(&owner, &prompts).await;
                }
                Ok(None) => prompts.open_url(&check.release.url).await,
                Err(message) => prompts.notify(message),
            }
        })
    }
}
