//! Opens this install's Android notification settings through the Kotlin host.

use std::sync::OnceLock;

use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JClass},
};

static HOST: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_hantekllc_iptvrs_host_NotificationSettings_initialize(
    env: JNIEnv,
    class: JClass,
) {
    if let (Ok(vm), Ok(class)) = (env.get_java_vm(), env.new_global_ref(class)) {
        let _ = HOST.set((vm, class));
    }
}

pub(crate) fn open() -> bool {
    let Some((vm, class)) = HOST.get() else {
        return false;
    };
    let Ok(mut env) = vm.attach_current_thread() else {
        return false;
    };
    let class: &JClass = class.as_obj().into();
    let result = env.call_static_method(class, "open", "()Z", &[]);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return false;
    }
    result.and_then(|value| value.z()).unwrap_or(false)
}
