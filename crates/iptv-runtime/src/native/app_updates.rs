//! Update discovery and installation authorization from the signed release manifest.

#[cfg(target_os = "linux")]
pub mod appimage;
mod download;
pub mod github;
pub mod manifest;
pub(crate) mod pending;
mod selection;
pub mod state;
#[cfg(windows)]
pub mod windows;
pub use download::UpdateSink;
pub use selection::{InstalledPackage, ReleaseAsset, UpdateResult};

use std::cell::RefCell;

const USER_AGENT: &str = "Patina";

/// Held by every running Patina.exe (`windows::hold_install_mutex`). The
/// Windows installer waits for it to disappear before it replaces files
/// (`tools/ci/windows-installer.iss`).
#[cfg_attr(not(windows), allow(dead_code))]
const INSTALL_MUTEX: &str = r"Local\com.hantekllc.iptvrs.running";

impl crate::Runtime {
    /// Authorizes this installation's package from the latest verified
    /// manifest on this owner's worker. Provider settings, headers and
    /// cookies are never used on the update connection.
    pub async fn check_app_update(
        &self,
        installed: InstalledPackage,
        channel: crate::update_model::Channel,
    ) -> UpdateResult {
        // The UI may cancel while the manifest is still being verified.
        // Dropping its waiter must also drop the worker's request.
        let (_cancel_on_drop, cancel) = tokio::sync::oneshot::channel::<()>();
        let floor = manifest::floor_path(self.data_dir(), channel);
        self.services()
            .spawn(async move {
                let check = async {
                    let keys = manifest::Keys::embedded();
                    let release = manifest::latest(&keys, &floor, channel).await.ok()?;
                    let installed = tokio::task::spawn_blocking(move || installed.packaged())
                        .await
                        .ok()?;
                    selection::select(&release, installed, channel)
                };
                authorize_until_cancelled(check, cancel).await
            })
            .await
            .unwrap_or(UpdateResult::Unavailable)
    }
}

async fn authorize_until_cancelled(
    check: impl std::future::Future<Output = Option<UpdateResult>>,
    cancel: tokio::sync::oneshot::Receiver<()>,
) -> UpdateResult {
    tokio::select! {
        biased;
        _ = cancel => UpdateResult::Unavailable,
        result = check => result.unwrap_or(UpdateResult::Unavailable),
    }
}

/// Per-owner update admission and publication state.
#[derive(Default)]
pub(crate) struct OwnerState {
    #[cfg(any(target_os = "linux", test))]
    file_commits: std::cell::Cell<usize>,
    controller: RefCell<state::Controller>,
    pending: RefCell<Option<pending::Pending>>,
    download: RefCell<Option<pending::Active>>,
}

#[cfg(test)]
mod tests;
