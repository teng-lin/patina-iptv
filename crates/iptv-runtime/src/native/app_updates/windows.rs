//! Stage the manifest-authorized per-user setup and start it as Patina closes.
//!
//! Setups are downloaded into Patina's own per-user directory beside the
//! profile (`Patina.app-update\setup` in `%LOCALAPPDATA%`), never into
//! `%TEMP%`, which TMP or TEMP may point at a folder other users can write.
//! Each is moved into a fresh directory of its own (nothing else beside it for
//! setup to load), opened deny-write and re-hashed while held. It stays held
//! until Windows has mapped it into the started setup process, so the setup
//! image that runs is the one the signed manifest named. Inno's loader reads
//! its payload from that file again and unpacks into `{tmp}`; both stay in the
//! per-user directory, because setup is started with TMP and TEMP set to it.
//! Setup then waits for Patina's [`INSTALL_MUTEX`] to go away before it
//! replaces any file (`tools/ci/windows-installer.iss`).
use super::{INSTALL_MUTEX, ReleaseAsset};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::{TempDir, TempPath};

/// Arguments for the staged setup. `/PatinaUpdate=1` asks setup to wait
/// silently for Patina to exit. Setup must not ask Restart Manager to close
/// another Patina session, which may be recording.
const SETUP_ARGUMENTS: [&str; 3] = ["/PatinaUpdate=1", "/NORESTART", "/NOCLOSEAPPLICATIONS"];

/// Every staged setup lives in a directory with this prefix in
/// [`setup_root`]. A started setup cannot delete itself, so a later launch
/// sweeps.
const STAGE_PREFIX: &str = "patina-setup-";

const FILE_SHARE_READ: u32 = 0x1;

/// Hold [`INSTALL_MUTEX`] for the rest of this process, so a started setup
/// waits until this Patina, the app or a recorder launch, has exited.
pub fn hold_install_mutex() {
    let name: Vec<u16> = INSTALL_MUTEX.encode_utf16().chain([0]).collect();
    // SAFETY: a null-terminated name and no security attributes. The handle
    // is deliberately never closed; Windows releases it at process exit.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() {
        log::warn!(
            "iptv updates: install mutex unavailable: {}",
            std::io::Error::last_os_error()
        );
    }
}

/// Patina's own per-user directory for downloaded and staged setups.
fn setup_root(data_dir: &Path) -> PathBuf {
    crate::storage::sibling(data_dir, "app-update").join("setup")
}

pub struct PendingSetup {
    // Field order is drop order: release the lock, delete the file, then
    // the directory.
    held: File,
    path: TempPath,
    directory: TempDir,
}

impl PendingSetup {
    /// Start the held setup. It waits for this process to exit before
    /// installing, so the caller closes Patina next. On success the staged
    /// files stay for a later launch's [`crate::Runtime::sweep_windows_setups`].
    /// When setup cannot start, the still-held setup comes back, so the
    /// caller can keep it for another try without downloading it again.
    pub fn start(self) -> Result<(), Self> {
        let root = self.directory.path().parent().map(Path::to_owned);
        let started = system_directory()
            .zip(root)
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
            .and_then(|(system, root)| {
                Command::new(&self.path)
                    .args(SETUP_ARGUMENTS)
                    .current_dir(system)
                    // Inno unpacks into {tmp}: keep it out of a shared %TEMP%.
                    .env("TMP", &root)
                    .env("TEMP", &root)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
            });
        if let Err(error) = started {
            log::warn!(
                "iptv updates: setup did not start ({:?}, os error {:?})",
                error.kind(),
                error.raw_os_error()
            );
            return Err(self);
        }
        // Windows has mapped the image: its bytes can no longer change.
        let Self {
            held,
            path,
            directory,
        } = self;
        drop(held);
        let _ = path.keep();
        let _ = directory.keep();
        Ok(())
    }
}

impl crate::Runtime {
    /// The per-user directory a Windows setup is downloaded into, created
    /// on demand. Pass it to [`crate::Runtime::download_update`].
    pub fn windows_setup_directory(&self) -> std::io::Result<PathBuf> {
        let root = setup_root(self.data_dir());
        std::fs::create_dir_all(&root)?;
        Ok(root)
    }

    /// Move a verified download into a fresh private directory and hold it
    /// against change. `None` when its bytes no longer match the manifest.
    pub async fn prepare_windows_setup(
        &self,
        stage: TempPath,
        asset: ReleaseAsset,
    ) -> Option<PendingSetup> {
        self.services()
            .spawn_blocking(move || {
                prepare(stage, &asset)
                    .inspect_err(|error| {
                        log::warn!(
                            "iptv updates: setup could not be staged ({:?}, os error {:?})",
                            error.kind(),
                            error.raw_os_error()
                        )
                    })
                    .ok()
            })
            .await
            .ok()
            .flatten()
    }

    /// Remove setups staged by earlier runs. A setup that is still running,
    /// or still held by another Patina, cannot be deleted and stays.
    pub async fn sweep_windows_setups(&self) {
        let root = setup_root(self.data_dir());
        let _ = self.services().spawn_blocking(move || sweep(&root)).await;
    }
}

fn prepare(stage: TempPath, asset: &ReleaseAsset) -> std::io::Result<PendingSetup> {
    let invalid = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let name = asset.url.rsplit('/').next().ok_or_else(invalid)?;
    let parent = stage.parent().ok_or_else(invalid)?;
    let directory = tempfile::Builder::new()
        .prefix(STAGE_PREFIX)
        .tempdir_in(parent)?;
    let target = directory.path().join(name);
    stage.persist(&target).map_err(|error| error.error)?;
    let path = TempPath::try_from_path(target)?;
    // Deny writers and deletion from here until setup has started.
    let mut held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&path)?;
    let mut hash = Sha256::new();
    let mut length = 0u64;
    let mut buffer = vec![0; 1 << 16];
    loop {
        let read = held.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        length += read as u64;
        hash.update(&buffer[..read]);
    }
    if length != asset.length || format!("{:x}", hash.finalize()) != asset.sha256 {
        return Err(invalid());
    }
    Ok(PendingSetup {
        held,
        path,
        directory,
    })
}

fn sweep(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let stale = entry
            .file_name()
            .to_string_lossy()
            .starts_with(STAGE_PREFIX)
            && entry.file_type().is_ok_and(|kind| kind.is_dir());
        if stale {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    fn CreateMutexW(
        attributes: *const std::ffi::c_void,
        initial_owner: i32,
        name: *const u16,
    ) -> *mut std::ffi::c_void;
}

fn system_directory() -> Option<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    // SAFETY: Windows writes at most the supplied number of UTF-16 code units.
    let count = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    (count > 0 && count < buffer.len())
        .then(|| PathBuf::from(std::ffi::OsString::from_wide(&buffer[..count])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn asset(bytes: &[u8]) -> ReleaseAsset {
        let index = serde_json::json!({
            "schema": 1, "purpose": "patina-update-manifest", "source": "github-release",
            "version": "9.8.7", "tag": "v9.8.7", "released": "2026-12-01", "summary": "",
            "notes": "https://github.com/teng-lin/patina-iptv/releases/tag/v9.8.7",
            "packages": [{
                "platform": "windows", "format": "exe", "architectures": ["x86_64"],
                "minimum": {"windows": "10.0"}, "signing": "preview",
                "url": "https://github.com/teng-lin/patina-iptv/releases/download/v9.8.7/Patina-9.8.7-windows-x86_64-setup.exe",
                "length": bytes.len(), "sha256": format!("{:x}", Sha256::digest(bytes))
            }]
        });
        let installed = super::super::InstalledPackage {
            platform: "windows",
            architecture: "x86_64",
            format: Some("exe".into()),
            version: "9.8.6",
            android_code: None,
            minimum: serde_json::json!({"windows": "10.0"}),
        };
        let Some(super::super::UpdateResult::Available { asset, .. }) =
            super::super::selection::select(
                &index,
                installed,
                crate::update_model::Channel::Stable,
            )
        else {
            panic!("expected generated installer record")
        };
        asset
    }

    fn download(directory: &Path, bytes: &[u8]) -> TempPath {
        let mut stage = tempfile::Builder::new()
            .prefix("patina-update-")
            .suffix(".exe")
            .tempfile_in(directory)
            .unwrap();
        stage.write_all(bytes).unwrap();
        stage.into_temp_path()
    }

    fn stages(directory: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(directory)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(STAGE_PREFIX)
            })
            .collect()
    }

    #[test]
    fn holds_the_verified_setup_alone_in_a_private_directory_against_change() {
        let temporary = tempfile::tempdir().unwrap();
        let bytes = b"synthetic installer";
        let downloaded = download(temporary.path(), bytes);
        let original = downloaded.to_path_buf();
        let setup = prepare(downloaded, &asset(bytes)).unwrap();
        assert!(!original.exists(), "the download moved into its own stage");
        assert_eq!(
            setup.path.file_name().unwrap(),
            "Patina-9.8.7-windows-x86_64-setup.exe"
        );
        let staged: Vec<_> = std::fs::read_dir(setup.directory.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        assert_eq!(staged, [setup.path.to_path_buf()]);
        assert!(
            std::fs::OpenOptions::new()
                .write(true)
                .open(&setup.path)
                .is_err(),
            "the held setup refuses writers"
        );
        assert!(
            std::fs::remove_file(&setup.path).is_err(),
            "the held setup cannot be deleted or replaced"
        );
        assert_eq!(std::fs::read(&setup.path).unwrap(), bytes, "readers may");
        drop(setup);
        assert!(
            stages(temporary.path()).is_empty(),
            "an unused setup leaves nothing behind"
        );
    }

    #[test]
    fn refuses_and_removes_bytes_that_differ_from_the_manifest() {
        let temporary = tempfile::tempdir().unwrap();
        for (bytes, expected) in [
            (b"different".as_slice(), b"synthetic setup".as_slice()),
            (b"synthetic setup!", b"synthetic setup"),
            (b"synthetic", b"synthetic setup"),
        ] {
            let downloaded = download(temporary.path(), bytes);
            assert!(prepare(downloaded, &asset(expected)).is_err());
            assert!(
                std::fs::read_dir(temporary.path())
                    .unwrap()
                    .next()
                    .is_none(),
                "nothing remains of a refused setup"
            );
        }
    }

    #[test]
    fn a_started_setup_stays_until_a_later_sweep_after_it_exits() {
        let temporary = tempfile::tempdir().unwrap();
        // A harmless system executable stands in for setup; it rejects the
        // setup arguments and exits.
        let bytes = std::fs::read(system_directory().unwrap().join("whoami.exe")).unwrap();
        let setup = prepare(download(temporary.path(), &bytes), &asset(&bytes)).unwrap();
        let path = setup.path.to_path_buf();
        assert!(setup.start().is_ok(), "the stand-in setup starts");
        assert!(path.exists(), "a started setup is kept for its own run");
        let unrelated = temporary.path().join("patina-update-unrelated.exe");
        std::fs::write(&unrelated, b"other").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while path.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "the sweep did not remove the exited setup"
            );
            sweep(temporary.path());
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(stages(temporary.path()).is_empty());
        assert!(unrelated.exists(), "the sweep keeps other files");
    }

    #[test]
    fn the_sweep_keeps_a_setup_another_patina_still_holds() {
        let temporary = tempfile::tempdir().unwrap();
        let bytes = b"synthetic installer";
        let setup = prepare(download(temporary.path(), bytes), &asset(bytes)).unwrap();
        sweep(temporary.path());
        assert!(setup.path.exists());
        drop(setup);
        assert!(stages(temporary.path()).is_empty());
    }
}
