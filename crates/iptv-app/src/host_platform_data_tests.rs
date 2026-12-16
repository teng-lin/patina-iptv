//! Host storage tests that start the app or check its runtime owner.
//!
//! They moved from `iptv-app-host`'s `native/platform_data.rs` unchanged
//! when host became its own crate: they reach `App`, `test_support` and
//! `wiring`, which the host crate cannot see. Native hosts only, as before.
#![cfg(not(target_family = "wasm"))]

use std::path::PathBuf;

use crate::host;

#[test]
#[cfg(feature = "test-support")]
fn explicit_test_profile_requires_a_key_and_precedes_all_app_storage() {
    const CHILD: &str = "IPTV_SYNTHETIC_PROFILE_CHILD";
    if let Some(parent) = std::env::var_os(CHILD) {
        let parent = PathBuf::from(parent);
        let directory = parent.join("fresh-profile");
        assert!(!crate::wiring::runtime_owner::has_runtime());
        assert!(host::install_test_data_dir(directory.clone()).is_err());
        assert!(
            !directory.exists(),
            "missing synthetic key must not create storage"
        );
        crate::install_test_key([0x81; 32]);
        assert!(host::install_test_data_dir(PathBuf::from("relative-profile")).is_err());
        assert!(
            host::install_test_data_dir(parent.clone()).is_err(),
            "existing profiles are refused"
        );
        host::install_test_data_dir(directory.clone()).unwrap();
        assert_eq!(host::resolve_data_dir().unwrap(), directory);
        assert!(
            !crate::wiring::runtime_owner::has_runtime(),
            "installation does not construct an owner"
        );
        assert!(host::install_test_data_dir(parent.join("late-profile")).is_err());
        assert!(!parent.join("late-profile").exists());
        assert_eq!(host::initialize().unwrap(), directory);
        std::fs::write(
            directory.join("generated-marker"),
            b"synthetic isolated profile",
        )
        .unwrap();
        return;
    }
    let parent = tempfile::tempdir().unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "host_platform_data_tests::explicit_test_profile_requires_a_key_and_precedes_all_app_storage", "--nocapture"])
        .env(CHILD, parent.path()).output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        std::fs::read(parent.path().join("fresh-profile/generated-marker")).unwrap(),
        b"synthetic isolated profile"
    );
}

#[test]
#[cfg(not(target_os = "android"))]
fn bad_storage_displays_error_before_runtime_construction() {
    const CHILD: &str = "IPTV_TEST_STORAGE_FAILURE";
    const RAN: &str = "IPTV_TEST_STORAGE_FAILURE_RAN";
    if std::env::var_os(CHILD).is_some() {
        use nsh_core::element::Root;
        let mut app = crate::test_support::headless::Headless::start(
            nsh_engine::EngineConfig::new(Root::of::<crate::App>()),
        )
        .unwrap();
        let locale = std::env::var("IPTV_RS_TEST_LOCALE").unwrap();
        let language = iptv_presentation::i18n::resolve("system", Some(&locale));
        let message =
            iptv_presentation::i18n::translate(language, "Private app storage is unavailable");
        if locale == "de" {
            assert_ne!(message, "Private app storage is unavailable");
        }
        app.wait_for(&format!("text:{message}")).unwrap();
        assert!(!crate::wiring::runtime_owner::has_runtime());
        std::fs::write(std::env::var_os(RAN).unwrap(), b"storage error shown").unwrap();
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let blocked = home.path().join("generated-file");
    std::fs::write(&blocked, b"synthetic non-directory").unwrap();
    let base = if cfg!(windows) {
        "LOCALAPPDATA"
    } else {
        "HOME"
    };
    for (mode, locale) in ["missing", "relative", "non-directory"]
        .into_iter()
        .flat_map(|mode| ["en", "de"].map(|locale| (mode, locale)))
    {
        let ran = home.path().join(format!("{mode}-{locale}-ran"));
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "host_platform_data_tests::bad_storage_displays_error_before_runtime_construction",
                "--nocapture",
                "--test-threads=1",
            ])
            .current_dir(home.path())
            .env(CHILD, mode)
            .env("IPTV_RS_TEST_LOCALE", locale)
            .env(RAN, &ran)
            .env("HOME", home.path())
            .env("LOCALAPPDATA", home.path());
        match mode {
            "missing" => {
                child.env_remove(base);
            }
            "relative" => {
                child.env(base, "generated-relative-home");
            }
            "non-directory" => {
                child.env(base, &blocked);
            }
            _ => unreachable!(),
        }
        let result = child.output().unwrap();
        assert!(
            result.status.success(),
            "{mode}/{locale}: {}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(std::fs::read(ran).unwrap(), b"storage error shown");
    }
}
