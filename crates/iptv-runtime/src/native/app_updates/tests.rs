use super::*;
use crate::update_model::Channel;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::time::Duration;

/// The synthetic release the manifest tests sign (`tests/fixtures/update-manifest`).
fn release() -> serde_json::Value {
    serde_json::from_slice(include_bytes!(
        "../../../tests/fixtures/update-manifest/9.8.7.json"
    ))
    .unwrap()
}

fn installed() -> InstalledPackage {
    InstalledPackage {
        platform: "android",
        architecture: "arm64-v8a",
        format: Some("apk".into()),
        version: "9.8.6",
        android_code: Some(100_800_699),
        minimum: json!({"androidApi": 30}),
    }
}

#[tokio::test]
async fn dropping_the_authorization_caller_cancels_the_held_worker_and_its_private_stage() {
    let directory = tempfile::tempdir().unwrap();
    let stage = tempfile::NamedTempFile::new_in(directory.path()).unwrap();
    let path = stage.path().to_owned();
    let (caller, cancelled) = tokio::sync::oneshot::channel::<()>();
    let (started, waiting) = tokio::sync::oneshot::channel();
    let worker = tokio::spawn(authorize_until_cancelled(
        async move {
            let _stage = stage;
            started.send(()).unwrap();
            std::future::pending().await
        },
        cancelled,
    ));
    waiting.await.unwrap();
    assert!(path.exists());
    drop(caller);
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), worker)
            .await
            .unwrap()
            .unwrap(),
        UpdateResult::Unavailable
    );
    assert!(
        !path.exists(),
        "cancellation drops the worker's owned resources"
    );
}

#[test]
fn respects_version_package_architecture_and_minimums() {
    let fixture = release();
    let select = |p| selection::select(&fixture, p, Channel::Stable).unwrap();
    let mut package = installed();
    package.android_code = Some(100_800_899);
    assert_eq!(select(package), UpdateResult::NoCompatiblePackage);
    for update in [
        |p: &mut InstalledPackage| p.minimum = json!({"androidApi":25}),
        |p: &mut InstalledPackage| p.architecture = "x86_64",
        |p: &mut InstalledPackage| p.format = None,
    ] {
        let mut package = installed();
        update(&mut package);
        assert_eq!(select(package), UpdateResult::NoCompatiblePackage);
    }
    let mut package = installed();
    package.version = "10.0.0";
    assert_eq!(select(package), UpdateResult::Current);
}

#[tokio::test]
async fn download_rejects_truncated_oversized_or_changed_bytes_and_cleans_up() {
    use iptv_import::MemoryBody;
    let dir = tempfile::tempdir().unwrap();
    let payload = b"synthetic";
    let digest = format!("{:x}", Sha256::digest(payload));
    for bytes in [b"change-me".as_slice(), b"short", b"extra bytes"] {
        assert!(
            download::receive(MemoryBody::new(bytes, 2), dir.path().into(), 9, &digest)
                .await
                .is_none()
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
    let file = download::receive(MemoryBody::new(payload, 3), dir.path().into(), 9, &digest)
        .await
        .unwrap();
    assert_eq!(fs::read(&file).unwrap(), payload);
    drop(file);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// Stands in for an Android `PackageInstaller` session: records what it was
/// given, and whether it was finished or abandoned (dropped unfinished).
struct Session {
    log: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    received: Vec<u8>,
    finished: bool,
    fail_after: Option<usize>,
}

impl super::UpdateSink for Session {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        if self
            .fail_after
            .is_some_and(|limit| self.received.len() >= limit)
        {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        self.received.extend_from_slice(bytes);
        Ok(())
    }

    fn finish(&mut self) -> std::io::Result<()> {
        self.finished = true;
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let outcome = if self.finished { "kept" } else { "abandoned" };
        self.log.lock().unwrap().push(outcome.into());
    }
}

#[tokio::test]
async fn a_session_is_returned_only_for_the_exact_bytes_and_abandoned_otherwise() {
    use iptv_import::MemoryBody;
    let payload = b"synthetic";
    let digest = format!("{:x}", Sha256::digest(payload));
    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let session = |fail_after| Session {
        log: log.clone(),
        received: Vec::new(),
        finished: false,
        fail_after,
    };
    for (bytes, fail_after) in [
        (b"change-me".as_slice(), None),
        (b"short", None),
        (b"extra bytes", None),
        // The session's storage runs out part way.
        (payload.as_slice(), Some(4)),
    ] {
        let result = download::receive_into(
            MemoryBody::new(bytes, 2),
            session(fail_after),
            9,
            &digest,
            None,
        )
        .await;
        assert!(result.is_none());
        assert_eq!(log.lock().unwrap().pop().as_deref(), Some("abandoned"));
    }
    let kept = download::receive_into(MemoryBody::new(payload, 3), session(None), 9, &digest, None)
        .await
        .unwrap();
    assert!(kept.finished);
    assert_eq!(kept.received, payload);
    drop(kept);
    assert_eq!(log.lock().unwrap().as_slice(), ["kept"]);
}

#[test]
fn desktop_packages_require_the_matching_artifact_and_report_publisher_status() {
    let cases = [
        (
            "windows",
            "x86_64",
            "exe",
            "windows-x86_64-setup.exe",
            json!({"windows":"10.0.0"}),
        ),
        (
            "macos",
            "arm64",
            "dmg",
            "macos-arm64.dmg",
            json!({"macos":"14.0"}),
        ),
        (
            "linux",
            "x86_64",
            "deb",
            "linux-x86_64.deb",
            json!({"glibc":"2.39"}),
        ),
        (
            "linux",
            "x86_64",
            "rpm",
            "linux-x86_64.rpm",
            json!({"glibc":"2.39"}),
        ),
        (
            "linux",
            "x86_64",
            "pacman",
            "linux-x86_64.pkg.tar.zst",
            json!({"glibc":"2.39"}),
        ),
        (
            "linux",
            "x86_64",
            "appimage",
            "linux-x86_64.AppImage",
            json!({"glibc":"2.39"}),
        ),
    ];
    for (platform, arch, format, suffix, minimum) in cases {
        let mut installed = InstalledPackage::native("0.9.9");
        installed.platform = platform;
        installed.architecture = arch;
        installed.format = Some(format.into());
        installed.minimum = json!({"windows":"10.0","macos":"14.0","glibc":"2.39","gtk":"4.14"});
        let url = format!(
            "https://github.com/teng-lin/patina-iptv/releases/download/v0.10.0/Patina-0.10.0-{suffix}"
        );
        let mut index = json!({
            "schema": 1, "purpose": "patina-update-manifest", "source": "github-release",
            "version": "0.10.0", "tag": "v0.10.0", "released": "2026-12-01", "summary": "Synthetic.",
            "notes": "https://github.com/teng-lin/patina-iptv/releases/tag/v0.10.0",
            "packages": [{
                "platform": platform, "format": format, "architectures": [arch], "minimum": minimum,
                "url": url, "length": 9, "sha256": "0".repeat(64), "signing": "preview",
            }]
        });
        let select = |index: &serde_json::Value| {
            selection::select(index, installed.clone(), Channel::Stable)
        };
        for status in ["preview", "signed"] {
            index["packages"][0]["signing"] = json!(status);
            let Some(UpdateResult::Available { asset, preview, .. }) = select(&index) else {
                panic!("{platform} {format}");
            };
            assert_eq!(asset.url(), url);
            assert_eq!(preview, platform != "linux" && status == "preview");
        }
        index["packages"][0]["url"] = json!("https://example.invalid/other");
        assert!(select(&index).is_none());
    }
}

#[test]
fn a_newer_desktop_requirement_needs_manual_confirmation() {
    let mut index = release();
    index["packages"] = json!([index["packages"][0].clone()]);
    let entry = &mut index["packages"][0];
    entry["platform"] = json!("macos");
    entry["minimum"] = json!({"macos": "15.0"});
    entry["format"] = json!("dmg");
    entry["architectures"] = json!(["arm64"]);
    let mut package = installed();
    package.platform = "macos";
    package.format = Some("dmg".into());
    package.architecture = "arm64";
    package.minimum = json!({"macos":"14.0"});
    assert_eq!(
        selection::select(&index, package, Channel::Stable),
        Some(UpdateResult::RequirementsUnconfirmed)
    );
}

#[test]
fn the_selected_package_carries_the_signed_summary_and_refuses_inconsistent_releases() {
    let Some(UpdateResult::Available {
        version,
        summary,
        asset,
        ..
    }) = selection::select(&release(), installed(), Channel::Stable)
    else {
        panic!("expected the synthetic Android package");
    };
    assert_eq!(version, "9.8.7");
    assert!(summary.starts_with("Synthetic release 9.8.7."));
    assert_eq!(asset.length, 9);
    assert_eq!(asset.sha256, format!("{:x}", Sha256::digest(b"synthetic")));
    for (field, value) in [
        ("tag", json!("v9.8.8")),
        (
            "notes",
            json!("https://github.com/teng-lin/patina-iptv/releases/tag/v9.8.8"),
        ),
        ("summary", json!("x".repeat(601))),
        ("summary", json!(null)),
        ("schema", json!(2)),
        ("source", json!("other")),
    ] {
        let mut release = release();
        release[field] = value;
        assert_eq!(
            selection::select(&release, installed(), Channel::Stable),
            None,
            "{field}"
        );
    }
    // Two entries for this platform and format are ambiguous, never a choice.
    let mut release = release();
    let first = release["packages"][0].clone();
    release["packages"].as_array_mut().unwrap().push(first);
    assert_eq!(
        selection::select(&release, installed(), Channel::Stable),
        None
    );
}

#[test]
fn installed_alpha_two_can_upgrade_but_alpha_offers_remain_excluded() {
    let offer = |version: &str, code: u64| {
        let mut manifest = release();
        manifest["version"] = json!(version);
        manifest["tag"] = json!(format!("v{version}"));
        manifest["notes"] = json!(format!(
            "https://github.com/teng-lin/patina-iptv/releases/tag/v{version}"
        ));
        manifest["packages"][0]["url"] = json!(format!(
            "https://github.com/teng-lin/patina-iptv/releases/download/v{version}/Patina-{version}-android-tablet-tv.apk"
        ));
        manifest["packages"][0]["versionCode"] = json!(code);
        manifest
    };
    let installed_alpha = |version, code| InstalledPackage {
        version,
        android_code: Some(code),
        ..installed()
    };
    let beta = offer("0.3.0-beta.1", 10_300_101);
    let stable = offer("0.3.0", 10_300_199);
    let alpha = offer("0.3.0-alpha.3", 10_300_002);
    for channel in [Channel::Stable, Channel::Beta] {
        assert!(selection::version_for_channel("0.3.0-alpha.2", channel).is_none());
        assert_eq!(
            selection::select(
                &alpha,
                installed_alpha("0.3.0-alpha.2", 10_300_001),
                channel
            ),
            None
        );
        assert!(matches!(
            selection::select(
                &stable,
                installed_alpha("0.3.0-alpha.2", 10_300_001),
                channel
            ),
            Some(UpdateResult::Available { .. })
        ));
        assert_eq!(
            selection::select(
                &offer("0.2.5", 10_200_599),
                installed_alpha("0.3.0-alpha.2", 10_300_001),
                channel
            ),
            Some(UpdateResult::Current)
        );
    }
    assert!(matches!(
        selection::select(
            &beta,
            installed_alpha("0.3.0-alpha.2", 10_300_001),
            Channel::Beta
        ),
        Some(UpdateResult::Available { .. })
    ));
    assert_eq!(
        selection::select(
            &beta,
            installed_alpha("0.3.0-alpha.2", 10_300_001),
            Channel::Stable
        ),
        None
    );
    for invalid in [
        "0.3.0-alpha.0",
        "0.3.0-alpha.02",
        "0.3.0-alpha.100",
        "0.2.5-alpha.2",
    ] {
        assert_eq!(
            selection::select(&stable, installed_alpha(invalid, 10_300_001), Channel::Beta),
            None
        );
    }
}

#[test]
fn beta_versions_precede_stable_and_are_rejected_on_stable_channel() {
    let b1 = selection::version("0.3.0-beta.1").unwrap();
    let b2 = selection::version("0.3.0-beta.2").unwrap();
    let stable = selection::version("0.3.0").unwrap();
    assert!(b1 < b2);
    assert!(b2 < stable);
    assert!(b1.is_prerelease());
    assert!(!stable.is_prerelease());
    for invalid in [
        "0.3.0-beta.0",
        "0.3.0-beta.01",
        "0.3.0-alpha.1",
        "0.3.0-rc.1",
    ] {
        assert!(selection::version(invalid).is_none(), "{invalid}");
    }

    let mut beta_manifest = release();
    beta_manifest["version"] = json!("9.9.0-beta.1");
    beta_manifest["tag"] = json!("v9.9.0-beta.1");
    beta_manifest["notes"] =
        json!("https://github.com/teng-lin/patina-iptv/releases/tag/v9.9.0-beta.1");
    beta_manifest["packages"][0]["url"] = json!(
        "https://github.com/teng-lin/patina-iptv/releases/download/v9.9.0-beta.1/Patina-9.9.0-beta.1-android-tablet-tv.apk"
    );
    beta_manifest["packages"][0]["versionCode"] = json!(109_900_001);

    let earlier_alpha = InstalledPackage {
        version: "9.8.7-alpha.1",
        android_code: Some(100_800_700),
        ..installed()
    };
    assert!(matches!(
        selection::select(&release(), earlier_alpha, Channel::Stable),
        Some(UpdateResult::Available { .. })
    ));
    let alpha = || InstalledPackage {
        version: "9.9.0-alpha.1",
        android_code: Some(109_900_000),
        ..installed()
    };
    for channel in [Channel::Stable, Channel::Beta] {
        assert!(selection::version_for_channel("9.9.0-alpha.1", channel).is_none());
        assert_eq!(
            selection::select(&release(), alpha(), channel),
            Some(UpdateResult::Current)
        );
    }
    assert!(matches!(
        selection::select(&beta_manifest, alpha(), Channel::Beta),
        Some(UpdateResult::Available { .. })
    ));
    assert_eq!(
        selection::select(&beta_manifest, alpha(), Channel::Stable),
        None
    );

    // Stable channel refuses a beta manifest outright.
    assert_eq!(
        selection::select(&beta_manifest, installed(), Channel::Stable),
        None
    );
    // Beta channel accepts it.
    let Some(UpdateResult::Available { version, .. }) =
        selection::select(&beta_manifest, installed(), Channel::Beta)
    else {
        panic!("expected beta package");
    };
    assert_eq!(version, "9.9.0-beta.1");

    // An installation on 9.9.0-beta.1 that switches back to Stable (9.8.7) is never downgraded.
    let mut on_beta = installed();
    on_beta.version = "9.9.0-beta.1";
    on_beta.android_code = Some(109_900_001);
    assert_eq!(
        selection::select(&release(), on_beta, Channel::Stable),
        Some(UpdateResult::Current)
    );
}

#[test]
fn the_windows_installer_waits_on_the_mutex_patina_holds() {
    let script = include_str!("../../../../../tools/ci/windows-installer.iss");
    assert!(
        script.contains(&format!("#define PatinaMutex \"{INSTALL_MUTEX}\"")),
        "tools/ci/windows-installer.iss must wait on {INSTALL_MUTEX}"
    );
    assert!(script.contains("{param:PatinaUpdate|0}"));
    assert!(script.contains("CheckForMutexes('{#PatinaMutex}')"));
    // Before the wizard, and again just before files are replaced.
    assert!(script.contains("function InitializeSetup(): Boolean;"));
    assert!(script.contains("function PrepareToInstall(var NeedsRestart: Boolean): String;"));
}
