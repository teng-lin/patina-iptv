//! Opt-in Android multi-screen mixed UI bridge (`mixed-screens`, without
//! `mixed-pilot` or `test-support`). Exposes Patina's `patina/desktop`
//! Search/Recordings/Sports/Settings UI set to NSH's generated Android JS
//! runner while leaving `mixed/android/bridge` (Settings-only) and the
//! shipping `iptv-app` Rust-root runner untouched.
use nsh_core::prelude::*;

#[native_module("patina/desktop")]
fn native_module(registry: &mut Registry) {
    iptv_app::install_diagnostics();
    *registry = iptv_app::mixed::screens_registry();
}
