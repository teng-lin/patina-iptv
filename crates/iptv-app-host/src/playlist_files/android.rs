//! Android: playlist files through the Storage Access Framework (#551).
//!
//! The pick goes through `tv.backup`'s `playlist` operation
//! ([`crate::host::backup_documents`]), which opens the real (non-stub)
//! document picker and keeps a persisted read grant for the chosen document;
//! its `content://` URI is the origin. [`Saf`] reopens an origin through
//! `PlaylistDocuments` (Kotlin) on the calling worker and copies the
//! descriptor here, never holding the file in memory. URIs stay out of logs.

use super::PickedOrigin;
use iptv_runtime::file_host::documents::{DocumentError, Documents};
use jni::{
    JavaVM,
    objects::{GlobalRef, JClass, JValue},
};
use std::{
    fs::File,
    io,
    os::fd::{FromRawFd, RawFd},
    path::Path,
    sync::{Arc, OnceLock},
};

/// `PlaylistDocuments`, registered when the activity starts.
static HOST: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_hantekllc_iptvrs_host_PlaylistDocuments_initialize(
    env: jni::JNIEnv,
    class: JClass,
) {
    if let (Ok(vm), Ok(class)) = (env.get_java_vm(), env.new_global_ref(class)) {
        let _ = HOST.set((vm, class));
    }
}

/// `PlaylistDocuments.open`'s answers that are not a descriptor.
const UNAVAILABLE: i32 = -1;

pub(super) fn available() -> bool {
    crate::host::backup_documents::open_supported()
}

pub(super) async fn pick() -> Option<PickedOrigin> {
    match crate::host::backup_documents::pick_playlist().await {
        Ok(picked) => picked.map(|(origin, name)| PickedOrigin { origin, name }),
        Err(_) => {
            log::warn!("iptv playlist file: the document picker failed");
            None
        }
    }
}

pub(super) fn documents() -> Option<Arc<dyn Documents>> {
    Some(Arc::new(Saf))
}

/// Picked documents, read through `ContentResolver`.
struct Saf;

impl Documents for Saf {
    fn snapshot(&self, origin: &str, destination: &Path) -> Result<u64, DocumentError> {
        let mut source = open(origin)?;
        let mut copy = File::create(destination).map_err(DocumentError::Other)?;
        let copied = io::copy(&mut source, &mut copy).and_then(|bytes| {
            copy.sync_all()?;
            Ok(bytes)
        });
        copied.map_err(|error| {
            drop(copy);
            let _ = std::fs::remove_file(destination);
            DocumentError::Other(error)
        })
    }

    fn held(&self) -> Vec<String> {
        call(|env, class| {
            let held = env
                .call_static_method(class, "held", "()Ljava/lang/String;", &[])?
                .l()?;
            let held: String = env.get_string(&held.into())?.into();
            Ok(held)
        })
        .map(|held| held_origins(&held))
        .unwrap_or_default()
    }

    fn release(&self, origin: &str) {
        let _ = call(|env, class| {
            let origin = env.new_string(origin)?;
            env.call_static_method(
                class,
                "release",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&origin)],
            )
            .map(drop)
        });
    }
}

/// Opens `origin` for reading, as a file this side owns.
fn open(origin: &str) -> Result<File, DocumentError> {
    let answer = call(|env, class| {
        let origin = env.new_string(origin)?;
        env.call_static_method(
            class,
            "open",
            "(Ljava/lang/String;)I",
            &[JValue::Object(&origin)],
        )?
        .i()
    })
    .ok_or_else(|| DocumentError::Other(io::Error::other("the document host is unavailable")))?;
    descriptor(answer).map(|fd| {
        // SAFETY: `PlaylistDocuments.open` detached this descriptor from its
        // ParcelFileDescriptor; nothing else owns or closes it.
        unsafe { File::from_raw_fd(fd) }
    })
}

/// `PlaylistDocuments.held`'s answer: one document URI per line.
fn held_origins(held: &str) -> Vec<String> {
    held.lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// What `PlaylistDocuments.open` answered: a descriptor, or why there is none.
fn descriptor(answer: i32) -> Result<RawFd, DocumentError> {
    match answer {
        fd if fd >= 0 => Ok(fd),
        UNAVAILABLE => Err(DocumentError::Unavailable),
        _ => Err(DocumentError::Other(io::Error::other(
            "the document could not be opened",
        ))),
    }
}

/// Calls into `PlaylistDocuments` from this thread, attaching it to the VM
/// for the call. A thrown exception is cleared, never described: it may
/// quote the URI.
fn call<T>(work: impl FnOnce(&mut jni::JNIEnv, &JClass) -> jni::errors::Result<T>) -> Option<T> {
    let (vm, class) = HOST.get()?;
    let mut env = vm.attach_current_thread().ok()?;
    let class: &JClass = class.as_obj().into();
    // A frame of its own: a worker may already be attached, and must not
    // keep the call's local references.
    let result = env.with_local_frame(4, |env| work(env, class));
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    result.ok()
}

#[cfg(test)]
mod tests {
    use super::held_origins;

    #[test]
    fn held_grants_arrive_one_per_line() {
        assert!(held_origins("").is_empty());
        assert_eq!(
            held_origins("content://p/document/1\ncontent://p/document/2"),
            ["content://p/document/1", "content://p/document/2"]
        );
    }
}
