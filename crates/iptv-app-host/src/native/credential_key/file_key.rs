//! One persistent Linux key per profile, provisioned only with explicit consent.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use iptv_runtime::{Error, model::DatabaseKey, storage::LIBRARY_FILE_KEY};
use zeroize::Zeroizing;

use crate::host::library_key::{FILE_KEY_ERROR, FILE_KEY_EXISTING};

pub(super) fn read(root: &Path) -> Result<Option<DatabaseKey>, Error> {
    let invalid = |_| Error::key_unavailable(FILE_KEY_ERROR);
    let mut file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(root.join(LIBRARY_FILE_KEY))
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(invalid(error)),
    };
    let info = file.metadata().map_err(invalid)?;
    let mut bytes = Zeroizing::new([0; 32]);
    if !info.is_file()
        || info.permissions().mode() & 0o777 != 0o600
        || info.len() != bytes.len() as u64
    {
        return Err(Error::key_unavailable(FILE_KEY_ERROR));
    }
    file.read_exact(bytes.as_mut()).map_err(invalid)?;
    Ok(Some(DatabaseKey::from_bytes(*bytes)))
}

/// Only a new profile can consent to a new key. Interrupted restores, encrypted
/// migrations, and quarantined libraries can still depend on the keyring.
pub(super) fn is_new_profile(root: &Path) -> bool {
    let absent = |path| matches!(fs::symlink_metadata(path), Err(error) if error.kind() == io::ErrorKind::NotFound);
    [
        "iptv.sqlite",
        "iptv.sqlite-wal",
        "iptv.sqlite-shm",
        "iptv.sqlite-journal",
        "iptv.sqlite.encrypted",
        "playlists",
        "recovered",
    ]
    .into_iter()
    .all(|name| absent(root.join(name)))
        && [
            "restore-pending",
            "restore-previous",
            "restore-replaced",
            "restore-prior",
            "restore-corrupt-active",
            "restore-corrupt-staged",
        ]
        .into_iter()
        .all(|suffix| absent(iptv_runtime::storage::sibling(root, suffix)))
}

pub(in crate::host) fn enable(root: &Path) -> Result<(), Error> {
    // A store worker may regain keyring access and create the catalog after
    // recovery was shown. Hold the same gate through the check and publication.
    iptv_runtime::storage::with_directory_replacement(root, || create_if_new(root))
}

fn create_if_new(root: &Path) -> Result<(), Error> {
    let _lock = super::catalog_lock(&root.join("iptv.sqlite"))?;
    if read(root)?.is_some() {
        return Ok(());
    }
    if !is_new_profile(root) {
        return Err(Error::key_unavailable(FILE_KEY_EXISTING));
    }
    let mut bytes = Zeroizing::new([0; 32]);
    getrandom::fill(bytes.as_mut())
        .map_err(|_| Error::unavailable("secure random generator failed"))?;
    let publish = || -> io::Result<()> {
        let mut temporary = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o600))
            .tempfile_in(root)?;
        temporary
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))?;
        temporary.write_all(bytes.as_ref())?;
        temporary.as_file().sync_all()?;
        temporary.persist_noclobber(root.join(LIBRARY_FILE_KEY))?;
        File::open(root)?.sync_all()
    };
    publish().map_err(|_| Error::key_unavailable(FILE_KEY_ERROR))
}

#[cfg(test)]
mod tests {
    use std::sync::{Barrier, mpsc};
    use std::time::Duration;

    use super::*;

    #[test]
    fn opt_in_waits_for_store_open_and_checks_the_library_again() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let attempting = Barrier::new(2);
        let (done, result) = mpsc::channel();
        std::thread::scope(|scope| {
            let early = iptv_runtime::storage::with_directory_replacement(root, || {
                scope.spawn(|| {
                    attempting.wait();
                    done.send(enable(root)).unwrap();
                });
                attempting.wait();
                let early = result.recv_timeout(Duration::from_millis(250));
                // A store open that just regained access to a keyring can
                // create the catalog before releasing the directory gate.
                fs::write(root.join("iptv.sqlite"), b"synthetic existing library").unwrap();
                early
            });
            assert!(matches!(early, Err(mpsc::RecvTimeoutError::Timeout)));
            assert_eq!(
                result
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .unwrap_err()
                    .unavailable_reason(),
                Some(FILE_KEY_EXISTING)
            );
        });
        assert!(!root.join(LIBRARY_FILE_KEY).exists());
    }
}
