//! Startup recovery supplied by the Linux credential broker.

use iptv_core::message::key;
use iptv_runtime::Error;

pub(super) const NO_KEYRING: &str = key(
    "No Secret Service keyring is available. Start the keyring that holds your library key, then try again.",
);
pub(super) const LOCKED: &str =
    key("Your Secret Service keyring is locked. Unlock it, then try again.");
pub(super) const NO_KEYRING_NEW: &str = "no Secret Service keyring for a new library";
pub(super) const LOCKED_NEW: &str = "locked Secret Service keyring for a new library";
pub(super) const FILE_KEY_ERROR: &str =
    key("Patina couldn’t open the file key. Check permissions and free space, then try again.");
pub(super) const FILE_KEY_EXISTING: &str =
    key("Patina found an existing library. Restore access to its keyring, then try again.");

pub(crate) fn recovery(reason: &'static str) -> Option<(&'static str, bool)> {
    match reason {
        NO_KEYRING => Some((NO_KEYRING, false)),
        LOCKED => Some((LOCKED, false)),
        NO_KEYRING_NEW => Some((
            key(
                "No Secret Service keyring is available. Start or install a keyring, then try again.",
            ),
            true,
        )),
        LOCKED_NEW => Some((LOCKED, true)),
        FILE_KEY_ERROR | FILE_KEY_EXISTING => Some((reason, false)),
        _ => None,
    }
}

/// Create a file key only after the user chooses it in startup recovery.
pub(crate) async fn enable(directory: std::path::PathBuf) -> Result<(), Error> {
    #[cfg(all(target_os = "linux", not(feature = "test-support")))]
    {
        let (send, receive) = futures_channel::oneshot::channel();
        super::background("library-file-key", move || {
            let _ = send.send(super::native::enable_library_file_key(&directory));
        })
        .map_err(|_| Error::key_unavailable(FILE_KEY_ERROR))?;
        receive
            .await
            .map_err(|_| Error::key_unavailable(FILE_KEY_ERROR))?
    }
    #[cfg(not(all(target_os = "linux", not(feature = "test-support"))))]
    {
        let _ = directory;
        Err(Error::key_unavailable(FILE_KEY_ERROR))
    }
}
