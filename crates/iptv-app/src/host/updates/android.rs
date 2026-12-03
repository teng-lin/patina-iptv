//! The direct APK's `PackageInstaller` session, through `UpdateHost.kt`.
use jni::{
    JavaVM,
    objects::{GlobalRef, JClass, JValue},
};
use std::sync::OnceLock;

use super::android_install::{Boxed, Commit, Device, Outcome, Prepared};
use iptv_runtime::app_updates::UpdateSink;

static HOST: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_hantekllc_iptvrs_host_UpdateHost_initialize(
    env: jni::JNIEnv,
    class: JClass,
) {
    if let (Ok(vm), Ok(class)) = (env.get_java_vm(), env.new_global_ref(class)) {
        let _ = HOST.set((vm, class));
    }
}

/// Calls into `UpdateHost`. The thread stays attached (a download's every
/// chunk comes from the blocking pool), so each call runs in a local frame
/// that frees its references, also when it fails.
fn with_host<T>(
    call: impl FnOnce(&mut jni::JNIEnv, &JClass) -> jni::errors::Result<T>,
) -> Option<T> {
    let (vm, class) = HOST.get()?;
    let mut env = vm.attach_current_thread_permanently().ok()?;
    let result = env.with_local_frame(8, |env| call(env, class.as_obj().into()));
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    result.ok()
}

/// Whether Android holds a committed update whose answer is still to come:
/// it can no longer be cancelled from Patina.
pub(super) fn committed_pending() -> bool {
    // `InstallStates.WAITING` and `CONFIRMING`.
    matches!(
        with_host(|env, class| env
            .call_static_method(class, "installState", "()I", &[])?
            .i()),
        Some(11 | 12)
    )
}

fn long(value: u64) -> Option<i64> {
    i64::try_from(value).ok()
}

/// Android's installer, for one verified asset. A session kept while the
/// update panel was closed lives in the runtime's pending update.
pub(super) struct AndroidDevice<'a> {
    pub owner: &'a iptv_runtime::Runtime,
    pub asset: iptv_runtime::app_updates::ReleaseAsset,
    pub tv: bool,
}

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
            env.call_static_method(
                class,
                "write",
                "(I[B)Z",
                &[JValue::Int(id), JValue::Object(&array)],
            )?
            .z()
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

impl Device for AndroidDevice<'_> {
    type Session = Session;

    fn prepare(&self, length: u64, code: u64, staged: bool) -> Prepared {
        let (Some(length), Some(code)) = (long(length), long(code)) else {
            return Prepared::NoInstaller;
        };
        let state = with_host(|env, class| {
            env.call_static_method(
                class,
                "prepare",
                "(JJZ)I",
                &[
                    JValue::Long(length),
                    JValue::Long(code),
                    JValue::Bool(staged.into()),
                ],
            )?
            .i()
        });
        Prepared::from_code(state.unwrap_or(-1))
    }

    fn begin(&self, length: u64) -> Boxed<'_, Option<Session>> {
        Box::pin(async move {
            let length = long(length)?;
            tokio::task::spawn_blocking(move || {
                let id = with_host(|env, class| {
                    env.call_static_method(class, "begin", "(J)I", &[JValue::Long(length)])?
                        .i()
                })?;
                (id >= 0).then_some(Session {
                    id,
                    committed: false,
                })
            })
            .await
            .ok()
            .flatten()
        })
    }

    fn commit(&self, mut session: Session) -> Commit<Session> {
        let id = session.id;
        // `InstallStates.COMMITTED` / `COMMIT_RECORDING` / `COMMIT_FAILED`.
        match with_host(|env, class| {
            env.call_static_method(class, "commit", "(I)I", &[JValue::Int(id)])?
                .i()
        }) {
            Some(0) => {
                session.committed = true;
                Commit::Committed
            }
            Some(2) => Commit::Recording(session),
            // Dropped uncommitted: abandoned.
            _ => Commit::Failed,
        }
    }

    fn open_settings(&self) -> bool {
        with_host(|env, class| {
            env.call_static_method(class, "openSettings", "()Z", &[])?
                .z()
        })
        .unwrap_or(false)
    }

    fn is_tv(&self) -> bool {
        self.tv
    }

    fn retain(&self, session: Session) {
        self.owner
            .retain_update_session(self.asset.clone(), session);
    }

    fn take(&self) -> Option<Session> {
        self.owner.take_update_session(&self.asset)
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
