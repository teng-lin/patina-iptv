//! Platform-owned app storage location. Android supplies its actual user-scoped
//! files directory before the Rust root starts; package names are not paths.

#[cfg(all(test, unix))]
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[cfg(target_os = "android")]
static ANDROID_FILES: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

struct TuiDemoProfile {
    directory: PathBuf,
    key: iptv_runtime::model::DatabaseKey,
}

static TUI_DEMO_PROFILE: std::sync::OnceLock<TuiDemoProfile> = std::sync::OnceLock::new();

/// Reserve a fresh profile with a process-local key for the terminal demo.
pub fn prepare_tui_demo_profile(
    directory: PathBuf,
) -> io::Result<iptv_runtime::model::DatabaseKey> {
    if !directory.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    let key = iptv_runtime::model::DatabaseKey::from_bytes(bytes);
    std::fs::create_dir(&directory)?;
    protect_directory(&directory)?;
    TUI_DEMO_PROFILE
        .set(TuiDemoProfile {
            directory,
            key: key.clone(),
        })
        .map_err(|_| io::ErrorKind::AlreadyExists)?;
    Ok(key)
}

pub(super) fn tui_demo_key(directory: &Path) -> Option<iptv_runtime::model::DatabaseKey> {
    TUI_DEMO_PROFILE
        .get()
        .filter(|profile| profile.directory == directory)
        .map(|profile| profile.key.clone())
}

/// Explicit process-local storage handle used only by native synthetic tests.
#[cfg(feature = "test-support")]
struct TestDirectory {
    path: Option<PathBuf>,
    resolved: bool,
}
#[cfg(feature = "test-support")]
static TEST_DIRECTORY: std::sync::Mutex<TestDirectory> = std::sync::Mutex::new(TestDirectory {
    path: None,
    resolved: false,
});

/// Install a fresh isolated profile before any app storage/runtime is resolved.
/// Requires an explicit synthetic key; existing directories are never accepted.
#[cfg(feature = "test-support")]
pub fn install_test_data_dir(directory: PathBuf) -> io::Result<()> {
    let mut state = TEST_DIRECTORY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if state.resolved || state.path.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "test storage was already installed or resolved",
        ));
    }
    if !directory.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "test storage directory must be absolute",
        ));
    }
    crate::host::native::credential_key::database_key(&directory).map_err(|_| {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "synthetic database key was not installed",
        )
    })?;
    std::fs::create_dir(&directory)?;
    protect_directory(&directory)?;
    state.path = Some(directory);
    Ok(())
}

pub(crate) fn resolve_data_dir() -> io::Result<PathBuf> {
    if let Some(profile) = TUI_DEMO_PROFILE.get() {
        return Ok(profile.directory.clone());
    }
    #[cfg(feature = "test-support")]
    {
        let mut state = TEST_DIRECTORY
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.resolved = true;
        if let Some(directory) = &state.path {
            return Ok(directory.clone());
        }
    }
    #[cfg(target_os = "android")]
    {
        ANDROID_FILES.get().cloned().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Android host has not initialized private storage",
            )
        })
    }
    #[cfg(windows)]
    {
        Ok(home_directory(std::env::var_os("LOCALAPPDATA"))?.join("Patina"))
    }
    #[cfg(not(any(target_os = "android", windows)))]
    {
        let home = home_directory(std::env::var_os("HOME"))?;
        Ok(if cfg!(any(target_os = "macos", target_os = "ios")) {
            home.join("Library/Application Support/iptv-rs")
        } else {
            home.join(".local/share/iptv-rs")
        })
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_hantekllc_iptvrs_host_TvActivity_initializeDataDirectory(
    mut env: jni::JNIEnv,
    _activity: jni::objects::JObject,
    path: jni::objects::JString,
) {
    // A panic must not unwind out of an `extern "system"` function into the
    // JVM (the process aborts): it is logged, without its message, and the
    // directory stays as it was.
    let set = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let path = match env.get_string(&path) {
            Ok(path) => PathBuf::from(String::from(path)),
            Err(_) => return, // JNI retains the conversion exception.
        };
        if !path.is_absolute() {
            let _ = env.throw_new(
                "java/lang/IllegalArgumentException",
                "Expected absolute files directory",
            );
            return;
        }
        if let Some(existing) = ANDROID_FILES.get() {
            if existing != &path {
                let _ = env.throw_new(
                    "java/lang/IllegalStateException",
                    "Files directory changed in one process",
                );
                return;
            }
        } else {
            let _ = ANDROID_FILES.set(path.clone());
        }
        crate::host::diagnostics::install();
        crate::host::diagnostics::seed_roots(&path);
    }));
    if set.is_err() {
        log::error!("iptv data: setting the files directory panicked");
    }
}

/// The Android host's `onStop`: the activity may be the process's last
/// moment, so it waits (at most a second) for queued file writes before
/// it lets the system stop it. NSH tells Rust about the move to the
/// background asynchronously, which the same wait in `data.rs` relies on.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_hantekllc_iptvrs_host_TvActivity_flushPendingWrites(
    _env: jni::JNIEnv,
    _activity: jni::objects::JObject,
) {
    // A panic must not unwind out of an `extern "system"` function into the
    // JVM (the process aborts): it is logged, without its message.
    match std::panic::catch_unwind(|| host_stop_flush(std::time::Duration::from_secs(1))) {
        Ok(true) => {}
        Ok(false) => log::warn!("iptv files: queued writes did not finish before the stop"),
        Err(_) => log::error!("iptv files: waiting for queued writes panicked"),
    }
}

/// The registry holds registrations weakly so it cannot keep a root alive.
static HOST_STOP: std::sync::Mutex<Vec<std::sync::Weak<iptv_runtime::HostHandle>>> =
    std::sync::Mutex::new(Vec::new());

/// Register the root and keep it registered until the cleanup is called or dropped.
pub(crate) fn register_host_stop(owner: iptv_runtime::HostHandle) -> impl FnOnce() {
    let owner = std::sync::Arc::new(owner);
    let mut roots = HOST_STOP
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    roots.retain(|root| root.strong_count() != 0);
    roots.push(std::sync::Arc::downgrade(&owner));
    move || drop(owner)
}

/// The newest registered live root's owner for test observations, if any.
#[cfg(feature = "test-support")]
pub fn host_handle() -> Option<iptv_runtime::HostHandle> {
    let roots = HOST_STOP
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    roots
        .iter()
        .rev()
        .find_map(|root| root.upgrade())
        .as_deref()
        .cloned()
}

/// Waits for live roots' queued file writes using one shared `limit`.
#[cfg(any(target_os = "android", test, feature = "test-support"))]
pub fn host_stop_flush(limit: std::time::Duration) -> bool {
    crate::host::diagnostics::flush();
    let started = std::time::Instant::now();
    let owners: Vec<_> = HOST_STOP
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .rev()
        .filter_map(|root| root.upgrade().as_deref().cloned())
        .collect();
    let mut flushed = true;
    for owner in owners {
        flushed &= owner.flush_files(limit.saturating_sub(started.elapsed()));
    }
    flushed
}

/// Called before opening settings, the database, restore state, or any worker.
/// The restrictive process mask also covers SQLite WAL/SHM and temporary files.
pub(crate) fn initialize() -> io::Result<PathBuf> {
    if TUI_DEMO_PROFILE.get().is_some() {
        return resolve_data_dir();
    }
    exit_background_recorder_launch();
    #[cfg(windows)]
    if crate::host::native::recording_host::activate_existing() {
        crate::host::diagnostics::flush();
        std::process::exit(0);
    }
    let directory = resolve_data_dir()?;
    #[cfg(unix)]
    // SAFETY: umask has no pointer arguments; making the process mask more
    // restrictive is intentional and happens before app storage workers start.
    unsafe {
        libc::umask(0o077);
    }
    protect_directory(&directory)?;
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    crate::host::native::recording_host::retire_registrations(&directory, false);
    Ok(directory)
}

/// An earlier version's login item or wake task launches Patina with
/// `--background-recordings` to run scheduled recordings, which are retired:
/// remove those registrations and exit, before any window, storage or
/// recorder. The desktop runners call this first; `initialize` calls it again
/// for runners that do not.
pub fn exit_background_recorder_launch() {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    if std::env::args().any(|arg| arg == "--background-recordings") {
        match resolve_data_dir() {
            Ok(directory) => {
                crate::host::native::recording_host::retire_registrations(&directory, true);
            }
            Err(error) => log::warn!("iptv recordings: no data directory ({:?})", error.kind()),
        }
        log::info!("iptv recordings: scheduled recording was removed; exiting a recorder launch");
        crate::host::diagnostics::flush();
        std::process::exit(0);
    }
}

#[cfg(not(target_os = "android"))]
fn home_directory(home: Option<std::ffi::OsString>) -> io::Result<PathBuf> {
    home.map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "App data base must be an absolute directory; refusing temporary storage",
            )
        })
}

/// Protect storage before opening application services.
pub(crate) fn protect_directory(path: &Path) -> io::Result<()> {
    iptv_runtime::storage::protect_directory(path, exclude_from_backup)
}

/// User-initiated exports are separate; OS backups must not copy credentials.
pub(crate) fn exclude_from_backup(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "ios")]
    {
        use objc2_foundation::{NSNumber, NSString, NSURL, NSURLIsExcludedFromBackupKey};
        let name = path.to_str().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "Storage path is not UTF-8")
        })?;
        let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(name), true);
        let value = NSNumber::numberWithBool(true);
        // SAFETY: Apple's excluded-from-backup resource key expects an NSNumber
        // boolean; both Objective-C values live through this synchronous call.
        unsafe { url.setResourceValue_forKey_error(Some(&value), NSURLIsExcludedFromBackupKey) }
            .map_err(|_| io::Error::other("Could not exclude private storage from OS backup"))?;
    }
    #[cfg(not(target_os = "ios"))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(feature = "test-support")]
    fn explicit_test_profile_requires_a_key_and_precedes_all_app_storage() {
        const CHILD: &str = "IPTV_SYNTHETIC_PROFILE_CHILD";
        if let Some(parent) = std::env::var_os(CHILD) {
            let parent = PathBuf::from(parent);
            let directory = parent.join("fresh-profile");
            assert!(!crate::wiring::runtime_owner::has_runtime());
            assert!(install_test_data_dir(directory.clone()).is_err());
            assert!(
                !directory.exists(),
                "missing synthetic key must not create storage"
            );
            crate::install_test_key([0x81; 32]);
            assert!(install_test_data_dir(PathBuf::from("relative-profile")).is_err());
            assert!(
                install_test_data_dir(parent.clone()).is_err(),
                "existing profiles are refused"
            );
            install_test_data_dir(directory.clone()).unwrap();
            assert_eq!(resolve_data_dir().unwrap(), directory);
            assert!(
                !crate::wiring::runtime_owner::has_runtime(),
                "installation does not construct an owner"
            );
            assert!(install_test_data_dir(parent.join("late-profile")).is_err());
            assert!(!parent.join("late-profile").exists());
            assert_eq!(initialize().unwrap(), directory);
            std::fs::write(
                directory.join("generated-marker"),
                b"synthetic isolated profile",
            )
            .unwrap();
            return;
        }
        let parent = tempfile::tempdir().unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "host::native::platform_data::tests::explicit_test_profile_requires_a_key_and_precedes_all_app_storage", "--nocapture"])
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
    fn a_host_stop_waits_for_the_registered_owner_and_never_for_a_later_runtime() {
        let directory = tempfile::tempdir().unwrap();
        let owner = |name: &str| {
            let path = directory.path().join(name);
            std::fs::create_dir(&path).unwrap();
            iptv_runtime::Runtime::new(iptv_runtime::Ports::new(path, |_| {
                panic!("a small-file write must not open the credential broker")
            }))
        };
        let root = owner("root");
        let _registration = register_host_stop(root.host_handle());
        // Constructing (and using) another runtime does not re-register it.
        let other = owner("other");
        root.save_combined_channel("generated-root-channel");
        other.save_combined_channel("generated-other-channel");
        let stopped = std::thread::spawn(|| host_stop_flush(std::time::Duration::from_secs(5)));
        assert!(stopped.join().unwrap());
        assert_eq!(
            std::fs::read_to_string(root.data_dir().join("last_channel_combined")).unwrap(),
            "generated-root-channel"
        );
        assert!(other.flush_files(std::time::Duration::from_secs(5)));
        // The registration does not keep the owner alive.
        drop(root);
        assert!(host_stop_flush(std::time::Duration::ZERO));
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
                    "host::native::platform_data::tests::bad_storage_displays_error_before_runtime_construction",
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

    #[test]
    #[cfg(not(target_os = "android"))]
    fn missing_or_relative_home_is_refused() {
        assert!(home_directory(None).is_err());
        assert!(home_directory(Some("".into())).is_err());
        assert!(home_directory(Some("relative".into())).is_err());
        assert_eq!(
            home_directory(Some(std::env::temp_dir().into_os_string())).unwrap(),
            std::env::temp_dir()
        );
    }

    #[cfg(unix)]
    #[test]
    fn new_storage_is_private_under_permissive_umask() {
        use std::os::unix::fs::PermissionsExt;
        const CHILD: &str = "PATINA_PRIVATE_STORAGE_TEST";
        if std::env::var_os(CHILD).is_some() {
            // SAFETY: this test runs alone in a separate process.
            unsafe {
                libc::umask(0o022);
            }
            let root = initialize().unwrap();
            let _store = rusqlite::Connection::open(root.join("iptv.sqlite")).unwrap();
            fs::write(root.join("copied.m3u"), b"#EXTM3U\n").unwrap();
            for entry in fs::read_dir(root).unwrap() {
                let entry = entry.unwrap();
                assert_eq!(
                    entry.metadata().unwrap().permissions().mode() & 0o777,
                    0o600,
                    "{}",
                    entry.path().display()
                );
            }
            return;
        }
        let home = tempfile::tempdir().unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "host::native::platform_data::tests::new_storage_is_private_under_permissive_umask",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("HOME", home.path())
            .status()
            .unwrap();
        assert!(result.success());
    }

    #[cfg(unix)]
    #[test]
    fn repairs_existing_files_and_sidecars_without_following_links() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("app");
        fs::create_dir(&app).unwrap();
        fs::set_permissions(&app, fs::Permissions::from_mode(0o755)).unwrap();
        for name in [
            "iptv.sqlite",
            "iptv.sqlite-wal",
            "iptv.sqlite-shm",
            "copied.m3u",
        ] {
            let path = app.join(name);
            fs::write(&path, b"synthetic").unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
        }
        protect_directory(&app).unwrap();
        assert_eq!(
            fs::metadata(&app).unwrap().permissions().mode() & 0o777,
            0o700
        );
        for entry in fs::read_dir(&app).unwrap() {
            assert_eq!(
                entry.unwrap().metadata().unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let outside = root.path().join("outside");
        fs::write(&outside, b"synthetic").unwrap();
        fs::set_permissions(&outside, fs::Permissions::from_mode(0o644)).unwrap();
        symlink(&outside, app.join("link")).unwrap();
        assert!(protect_directory(&app).is_err());
        assert_eq!(
            fs::metadata(outside).unwrap().permissions().mode() & 0o777,
            0o644
        );
    }
}
