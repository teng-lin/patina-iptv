//! Native package authorization, selection and installation.
use std::rc::Rc;

use iptv_core::{capabilities::Platform, message::key};
use iptv_runtime::Runtime;

#[cfg(windows)]
use super::until_update_cancelled;
use super::{Metadata, UpdatePrompts};

pub(crate) enum PackageAction {
    #[cfg(target_os = "macos")]
    MacOS(String),
    #[cfg(target_os = "android")]
    Install(iptv_runtime::app_updates::ReleaseAsset),
    #[cfg(target_os = "linux")]
    AppImage {
        asset: iptv_runtime::app_updates::ReleaseAsset,
        summary: String,
    },
    /// A deb, rpm or pacman install: Patina shows the verified package and
    /// the command that installs it, and never installs it itself.
    #[cfg(target_os = "linux")]
    Instructions(super::linux::Instructions),
    #[cfg(windows)]
    Windows(iptv_runtime::app_updates::ReleaseAsset),
    Download(String),
}

impl PackageAction {
    pub(crate) fn label(&self) -> &'static str {
        match *self {
            #[cfg(target_os = "macos")]
            Self::MacOS(_) => key("Download and update"),
            #[cfg(target_os = "linux")]
            Self::AppImage { .. } => key("Update AppImage"),
            #[cfg(target_os = "linux")]
            Self::Instructions(_) => key("Download package"),
            #[cfg(windows)]
            Self::Windows(_) => key("Download and update"),
            #[cfg(target_os = "android")]
            Self::Install(_) => key("Download and update"),
            Self::Download(_) => key("Download package"),
        }
    }

    pub(crate) async fn run(self, _owner: &Rc<Runtime>, prompts: &impl UpdatePrompts) {
        match self {
            #[cfg(target_os = "macos")]
            Self::MacOS(version) => super::macos::update(_owner, prompts, version).await,
            #[cfg(target_os = "linux")]
            Self::AppImage { asset, summary } => {
                super::linux::update(_owner, prompts, asset, &summary).await
            }
            #[cfg(target_os = "linux")]
            Self::Instructions(instructions) => instructions.show(prompts).await,
            #[cfg(windows)]
            Self::Windows(asset) => {
                let owner = _owner;
                if owner.recording_background_needed() {
                    return prompts.notify(key("Finish recording before installing the update."));
                }
                let setup = if let Some(setup) = owner.take_windows_setup(&asset) {
                    setup
                } else {
                    prompts.notify(key("Downloading…"));
                    let stage = if let Some(stage) = owner.take_update_download(&asset) {
                        Some(stage)
                    } else if let Ok(directory) = owner.windows_setup_directory() {
                        // Patina's own per-user directory, not a %TEMP% that
                        // TMP or TEMP may point at a folder others can write.
                        owner.download_update(asset.clone(), directory).await
                    } else {
                        None
                    };
                    let Some(stage) = stage else {
                        if prompts.cancelled() {
                            return;
                        }
                        return prompts.notify(key("Update download failed. Try again."));
                    };
                    if prompts.cancelled() {
                        return;
                    }
                    if !prompts.is_open() {
                        owner.retain_update_download(asset, stage);
                        return;
                    }
                    prompts.notify(key("Verifying installer…"));
                    let Some(result) = until_update_cancelled(
                        prompts,
                        owner.prepare_windows_setup(stage, asset.clone()),
                    )
                    .await
                    else {
                        return;
                    };
                    let Some(setup) = result else {
                        if prompts.cancelled() {
                            return;
                        }
                        return prompts
                            .notify(key("The installer could not be verified or opened."));
                    };
                    setup
                };
                if prompts.cancelled() {
                    return;
                }
                if !prompts.is_open() {
                    owner.retain_windows_setup(asset, setup);
                    return;
                }
                let confirmed = nsh_base::alert_dialog()
                    .title(prompts.translate(key("Install update?")))
                    .description(
                        prompts.translate(key("Patina will close before the installer opens.")),
                    )
                    .action("install", prompts.translate(key("Install update")))
                    .cancel("close", prompts.translate(key("Cancel")))
                    .close_on_escape(true)
                    .show()
                    .await;
                if prompts.cancelled() {
                    return;
                }
                if confirmed.ok().and_then(|r| r.action).as_deref() != Some("install") {
                    owner.retain_windows_setup(asset, setup);
                    return;
                }
                if owner.recording_background_needed() {
                    owner.retain_windows_setup(asset, setup);
                    return prompts.notify(key("Finish recording before installing the update."));
                }
                if !owner.shutdown_recording_host() {
                    owner.retain_windows_setup(asset, setup);
                    return prompts.notify(key(
                        "The recording host is still closing. Try updating again.",
                    ));
                }
                if owner.recording_background_needed() {
                    owner.start_recordings();
                    owner.retain_windows_setup(asset, setup);
                    return prompts.notify(key("Finish recording before installing the update."));
                }
                // Setup waits for every Patina process to exit, so a
                // failure to start is still reported here, not after exit.
                // The verified setup is kept for another try.
                match setup.start() {
                    Ok(()) => prompts.close_after_shutdown(),
                    Err(setup) => {
                        owner.start_recordings();
                        owner.retain_windows_setup(asset, setup);
                        prompts.notify(key("The installer could not be verified or opened."));
                    }
                }
            }

            Self::Download(url) => {
                prompts.open_url(&url).await;
            }
            #[cfg(target_os = "android")]
            Self::Install(asset) => {
                let owner = _owner;
                let Some((code, directory)) = asset.android_code().zip(super::android::directory())
                else {
                    return prompts.notify(key("Update check failed. Try again."));
                };
                if owner.recording_background_needed() {
                    return prompts.notify(key("Finish recording before installing the update."));
                }
                let path = if let Some(path) = owner.take_update_download(&asset) {
                    Some(path)
                } else {
                    owner.download_update(asset.clone(), directory).await
                };
                let Some(path) = path else {
                    if !prompts.cancelled() {
                        prompts.notify(key("Update download failed. Try again."));
                    }
                    return;
                };
                if prompts.cancelled() {
                    return;
                }
                if !prompts.is_open() {
                    owner.retain_update_download(asset, path);
                    return;
                }
                if owner.recording_background_needed() {
                    owner.retain_update_download(asset, path);
                    return prompts.notify(key("Finish recording before installing the update."));
                }
                let confirmed = nsh_base::alert_dialog()
                    .title(prompts.translate(key("Install update?")))
                    .description(
                        prompts.translate(key("Android will ask you to confirm the installation.")),
                    )
                    .cancel("close", prompts.translate(key("Close")))
                    .action("install", prompts.translate(key("Install update")))
                    .close_on_escape(true)
                    .show()
                    .await;
                if prompts.cancelled() {
                    return;
                }
                if confirmed.ok().and_then(|r| r.action).as_deref() != Some("install") {
                    owner.retain_update_download(asset, path);
                    return;
                }
                if owner.recording_background_needed() {
                    owner.retain_update_download(asset, path);
                    return prompts.notify(key("Finish recording before installing the update."));
                }
                if let Ok(owned) = path.keep() {
                    if super::android::handoff(&owned, code) {
                        return;
                    }
                    let _ = std::fs::remove_file(owned);
                }
                prompts.notify(if owner.recording_background_needed() {
                    key("Finish recording before installing the update.")
                } else {
                    key("Android could not open the installer. Try again from Settings.")
                });
            }
        }
    }
}

/// Whether this build can authorize an installation: it carries a manifest
/// key and, on Android, is the direct-download (not Play) package.
pub(crate) fn verified_updates(android_build: Option<(u64, u64)>) -> bool {
    if cfg!(target_os = "android") && android_build.is_none() {
        return false;
    }
    iptv_runtime::app_updates::manifest::enabled()
}

pub(super) fn installed(metadata: Metadata) -> iptv_runtime::app_updates::InstalledPackage {
    let mut installed =
        iptv_runtime::app_updates::InstalledPackage::native(env!("CARGO_PKG_VERSION"));
    // The device host also drives the existing synthetic Android app scenarios.
    if metadata.platform == Platform::Android {
        installed.platform = "android";
        installed.architecture = match std::env::consts::ARCH {
            "aarch64" => "arm64-v8a",
            "arm" => "armeabi-v7a",
            architecture => architecture,
        };
        #[cfg(feature = "test-support")]
        if std::env::var("IPTV_TEST_PLATFORM").as_deref() == Ok("android") {
            // The synthetic device represents the same supported Android ABI
            // on x86 CI hosts as on an ARM Mac.
            installed.architecture = "arm64-v8a";
        }
        installed.format = None;
        installed.minimum = serde_json::json!({"androidApi": 26});
    }
    // Synthetic scenarios name the Linux package format a release stamps
    // beside the executable (`patina-package`).
    #[cfg(all(target_os = "linux", feature = "test-support"))]
    if let Ok(format) = std::env::var("IPTV_TEST_PACKAGE_FORMAT") {
        installed.format = Some(format);
    }
    if let Some((code, api)) = metadata.android_build {
        installed.format = Some("apk".into());
        installed.android_code = Some(code);
        installed.minimum = serde_json::json!({"androidApi": api});
    }
    installed
}

/// Discovery stays usable without installation credentials. Only authenticated
/// metadata (or Sparkle's signed appcast) can authorize an in-app installation.
pub(crate) async fn action_for(
    owner: &Rc<Runtime>,
    metadata: Metadata,
    check: &iptv_runtime::app_updates::github::ReleaseCheck,
) -> Result<Option<PackageAction>, &'static str> {
    use iptv_runtime::app_updates::{UpdateResult, github::ReleaseStatus};
    if check.status != ReleaseStatus::UpdateAvailable {
        return Ok(None);
    }
    let Some(download) = check.release.download.as_ref() else {
        return Ok(None);
    };
    let manual = || Ok(Some(PackageAction::Download(download.url.clone())));
    #[cfg(target_os = "macos")]
    if super::macos::supported() {
        return Ok(Some(PackageAction::MacOS(check.release.version.clone())));
    }
    if !automatic_install_supported(metadata) && !verified_instructions_supported() {
        return manual();
    }
    if !verified_updates(metadata.android_build) {
        return manual();
    }
    let verified = owner.check_app_update(installed(metadata)).await;
    let UpdateResult::Available {
        version,
        asset,
        summary,
        ..
    } = verified
    else {
        // Verification failure never falls back to an unverified installer.
        return Err(key("The update could not be verified. Try again."));
    };
    if version != check.release.version || asset.url() != download.url {
        return Err(key("The update could not be verified. Try again."));
    }
    #[cfg(target_os = "linux")]
    if cfg!(target_arch = "x86_64") && asset.url().ends_with(".AppImage") {
        return Ok(Some(PackageAction::AppImage { asset, summary }));
    }
    #[cfg(target_os = "linux")]
    if let Some(instructions) = super::linux::Instructions::new(&asset, summary.clone()) {
        return Ok(Some(PackageAction::Instructions(instructions)));
    }
    let _ = summary;
    // The signed manifest authorizes the exact setup bytes. The installer
    // itself carries no Authenticode signature yet, so a preview installs too.
    #[cfg(windows)]
    if asset.url().ends_with("-windows-x86_64-setup.exe") {
        return Ok(Some(PackageAction::Windows(asset)));
    }
    #[cfg(target_os = "android")]
    if option_env!("PATINA_APK_HANDOFF") == Some("1") && metadata.android_build.is_some() {
        return Ok(Some(PackageAction::Install(asset)));
    }
    manual()
}

pub(crate) fn automatic_install_supported(metadata: Metadata) -> bool {
    #[cfg(target_os = "macos")]
    if super::macos::supported() {
        return true;
    }
    if !verified_updates(metadata.android_build) {
        return false;
    }
    if cfg!(target_os = "android") {
        return option_env!("PATINA_APK_HANDOFF") == Some("1");
    }
    #[cfg(target_os = "linux")]
    {
        linux_format().as_deref() == Some("appimage")
    }
    #[cfg(windows)]
    {
        // Only the per-user setup stamps `exe`; a development build has no stamp.
        let format = std::env::current_exe()
            .ok()
            .and_then(|exe| std::fs::read_to_string(exe.parent()?.join("patina-package")).ok());
        format.is_some_and(|format| format.trim() == "exe")
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    false
}

/// Whether a deb, rpm or pacman install with a manifest key is shown the
/// verified package and its install command.
fn verified_instructions_supported() -> bool {
    #[cfg(target_os = "linux")]
    {
        verified_updates(None)
            && linux_format()
                .is_some_and(|format| matches!(format.as_str(), "deb" | "rpm" | "pacman"))
    }
    #[cfg(not(target_os = "linux"))]
    false
}

/// The Linux package format, stamped beside the executable because the four
/// formats share one build.
#[cfg(target_os = "linux")]
fn linux_format() -> Option<String> {
    #[cfg(feature = "test-support")]
    if let Ok(format) = std::env::var("IPTV_TEST_PACKAGE_FORMAT") {
        return Some(format);
    }
    let exe = std::env::current_exe().ok()?;
    let format = std::fs::read_to_string(exe.parent()?.join("patina-package")).ok()?;
    Some(format.trim().to_owned())
}

/// Whether the active native installer still offers genuine cancellation.
pub(crate) fn can_cancel_install(_owner: &Runtime) -> bool {
    #[cfg(target_os = "macos")]
    return super::macos::cancelable();
    #[cfg(target_os = "linux")]
    return !_owner.app_update_file_commit_active();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    true
}

/// Accept cancellation before callers change UI state or persist a skip.
pub(crate) fn try_cancel_current(_owner: &Runtime) -> bool {
    #[cfg(target_os = "macos")]
    return super::macos::try_cancel_current();
    #[cfg(target_os = "linux")]
    return !_owner.app_update_file_commit_active();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    true
}

#[cfg(all(
    test,
    any(
        target_os = "android",
        target_os = "linux",
        target_os = "windows",
        target_os = "macos"
    )
))]
mod tests {
    use super::*;

    #[test]
    fn android_discovery_waits_for_the_channel_and_direct_package_identity() {
        let mut metadata = Metadata {
            platform: Platform::Android,
            direct_apk: None,
            android_build: None,
        };
        assert!(!metadata.ready());
        assert!(
            Metadata {
                platform: Platform::Macos,
                ..metadata
            }
            .ready()
        );
        metadata.direct_apk = Some(true);
        assert!(!metadata.ready());
        metadata.android_build = Some((42, 36));
        assert!(metadata.ready());
        metadata.direct_apk = Some(false);
        metadata.android_build = None;
        assert!(metadata.ready());
    }
}
