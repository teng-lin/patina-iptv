//! The direct APK's `PackageInstaller` session, through `UpdateHost.kt`.
use jni::{
    JavaVM,
    objects::{GlobalRef, JClass, JValue},
};
use std::sync::{Mutex, OnceLock};

use super::android_install::{Device, Outcome, Prepared};
use iptv_runtime::app_updates::UpdateSink;

static HOST: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();
/// A verified, uncommitted session kept while the update panel was closed,
/// with the exact asset it holds. The next launch abandons any left over.
static KEPT: Mutex<Option<(String, Session)>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_hantekllc_iptvrs_host_UpdateHost_initialize(
    env: jni::JNIEnv,
    class: JClass,
) {
    if let (Ok(vm), Ok(class)) = (env.get_java_vm(), env.new_global_ref(class)) {
        let _ = HOST.set((vm, class));
    }
}

fn with_host<T>(
    call: impl FnOnce(&mut jni::JNIEnv, &JClass) -> jni::errors::Result<T>,
) -> Option<T> {
    let (vm, class) = HOST.get()?;
    let mut env = vm.attach_current_thread().ok()?;
    let result = call(&mut env, class.as_obj().into());
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    result.ok()
}

fn long(value: u64) -> Option<i64> {
    i64::try_from(value).ok()
}

/// Android's installer, for the update flow.
pub(super) struct AndroidDevice;

/// An open session. Dropping it before a commit abandons it.
pub(super) struct Session {
    id: i32,
    committed: bool,
}

impl UpdateSink for Session {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        let id = self.id;
        let written = with_host(|env, class| {
            let array = env.byte_array_from_slice(bytes)?;
            let written = env
                .call_static_method(
                    class,
                    "write",
                    "(I[B)Z",
                    &[JValue::Int(id), JValue::Object(&array)],
                )?
                .z();
            env.delete_local_ref(array)?;
            written
        });
        if written == Some(true) {
            Ok(())
        } else {
            Err(std::io::ErrorKind::Other.into())
        }
    }

    fn finish(&mut self) -> std::io::Result<()> {
        let id = self.id;
        match with_host(|env, class| {
            env.call_static_method(class, "finish", "(I)Z", &[JValue::Int(id)])?
                .z()
        }) {
            Some(true) => Ok(()),
            _ => Err(std::io::ErrorKind::Other.into()),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.committed {
            let id = self.id;
            with_host(|env, class| {
                env.call_static_method(class, "abandon", "(I)V", &[JValue::Int(id)])
                    .map(drop)
            });
        }
    }
}

impl Device for AndroidDevice {
    type Session = Session;

    fn prepare(&self, length: u64, code: u64) -> Prepared {
        let (Some(length), Some(code)) = (long(length), long(code)) else {
            return Prepared::NoInstaller;
        };
        let state = with_host(|env, class| {
            env.call_static_method(
                class,
                "prepare",
                "(JJ)I",
                &[JValue::Long(length), JValue::Long(code)],
            )?
            .i()
        });
        Prepared::from_code(state.unwrap_or(-1))
    }

    fn begin(&self, length: u64) -> Option<Session> {
        let length = long(length)?;
        let id = with_host(|env, class| {
            env.call_static_method(class, "begin", "(J)I", &[JValue::Long(length)])?
                .i()
        })?;
        (id >= 0).then_some(Session {
            id,
            committed: false,
        })
    }

    fn commit(&self, mut session: Session) -> bool {
        let id = session.id;
        session.committed = with_host(|env, class| {
            env.call_static_method(class, "commit", "(I)Z", &[JValue::Int(id)])?
                .z()
        })
        .unwrap_or(false);
        session.committed
    }

    fn open_settings(&self) -> bool {
        with_host(|env, class| {
            env.call_static_method(class, "openSettings", "()Z", &[])?
                .z()
        })
        .unwrap_or(false)
    }

    fn retain(&self, asset: &str, session: Session) {
        let previous = KEPT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .replace((asset.to_owned(), session));
        // Abandoned outside the lock.
        drop(previous);
    }

    fn take(&self, asset: &str) -> Option<Session> {
        let kept = KEPT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()?;
        (kept.0 == asset).then_some(kept.1)
    }

    fn outcome(&self) -> Outcome {
        Outcome::from_code(
            with_host(|env, class| {
                env.call_static_method(class, "installState", "()I", &[])?
                    .i()
            })
            .unwrap_or(18),
        )
    }
}
