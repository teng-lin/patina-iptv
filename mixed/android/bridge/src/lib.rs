//! Opt-in Android mixed UI bridge. Exposes Patina's `patina/desktop`
//! Settings UI set to NSH's generated Android JS runner without modifying
//! the default shipping `iptv-app` Rust-root runner.
use nsh_core::prelude::*;

#[native_module("patina/desktop")]
fn native_module(registry: &mut Registry) {
    iptv_app::install_diagnostics();
    *registry = iptv_app::mixed::registry();
}
