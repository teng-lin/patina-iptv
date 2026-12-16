//! The update operations shared by the settings panel and its host.
use std::{io, rc::Rc};

use iptv_runtime::Runtime;

use super::{Channel, Frequency, Metadata, Snapshot, Trigger};

#[cfg(any(
    target_os = "android",
    target_os = "linux",
    target_os = "windows",
    target_os = "macos"
))]
mod platform {
    use super::*;
    use std::future::Future;

    pub struct Service {
        owner: Rc<Runtime>,
    }

    impl Service {
        pub fn new(owner: Rc<Runtime>) -> Self {
            Self { owner }
        }

        pub async fn restore(&self) -> io::Result<()> {
            // A setup started by an earlier run cannot remove itself.
            #[cfg(windows)]
            self.owner.sweep_windows_setups().await;
            self.owner.restore_app_update_state().await
        }

        pub async fn persist(&self) -> io::Result<()> {
            self.owner.persist_app_update_state().await
        }

        pub fn snapshot(&self) -> Snapshot {
            self.owner.app_update_snapshot()
        }

        pub fn queue_manual_check(&self) {
            self.owner.queue_manual_app_update_check();
        }

        pub fn manual_check_pending(&self) -> bool {
            self.owner.app_update_manual_check_pending()
        }

        pub fn begin_check(
            &self,
            trigger: Trigger,
            frequency: Frequency,
            channel: Channel,
            metadata: Metadata,
        ) -> Option<impl Future<Output = ()> + use<>> {
            let token = self
                .owner
                .begin_app_update_check(now(), trigger, frequency)?;
            let owner = self.owner.clone();
            let installed = super::super::package::installed(metadata);
            Some(async move {
                let result = owner.check_github_release(installed, channel).await;
                owner.finish_app_update_check(token, now(), result);
            })
        }

        pub fn invalidate_cache(&self) {
            self.owner.invalidate_app_update_cache();
        }

        pub fn skip(&self, version: &str) {
            self.owner.skip_app_update_version(version);
        }

        pub fn acknowledge(&self) {
            self.owner.acknowledge_app_update_notice();
        }

        pub fn pending_url(&self) -> Option<String> {
            self.owner
                .pending_app_update_asset()
                .map(|asset| asset.url().to_owned())
        }

        pub fn progress(&self) -> Option<(u64, u64)> {
            self.owner.app_update_download_progress()
        }

        pub fn cancel_download(&self) {
            self.owner.cancel_app_update_download();
            self.owner.cancel_pending_app_update();
        }
    }

    fn now() -> i64 {
        crate::since_epoch().map_or(0, |d| d.as_secs().min(i64::MAX as u64) as i64)
    }
}

#[cfg(not(any(
    target_os = "android",
    target_os = "linux",
    target_os = "windows",
    target_os = "macos"
)))]
mod platform {
    use super::*;

    pub struct Service;

    impl Service {
        pub fn new(_: Rc<Runtime>) -> Self {
            Self
        }

        pub async fn restore(&self) -> io::Result<()> {
            Ok(())
        }

        pub async fn persist(&self) -> io::Result<()> {
            Ok(())
        }

        pub fn snapshot(&self) -> Snapshot {
            Snapshot::default()
        }

        pub fn queue_manual_check(&self) {}

        pub fn manual_check_pending(&self) -> bool {
            false
        }

        pub fn begin_check(
            &self,
            _: Trigger,
            _: Frequency,
            _: Channel,
            _: Metadata,
        ) -> Option<std::future::Ready<()>> {
            None
        }

        pub fn invalidate_cache(&self) {}

        pub fn skip(&self, _: &str) {}
        pub fn acknowledge(&self) {}

        pub fn pending_url(&self) -> Option<String> {
            None
        }

        pub fn progress(&self) -> Option<(u64, u64)> {
            None
        }

        pub fn cancel_download(&self) {}
    }
}

pub use platform::Service;
