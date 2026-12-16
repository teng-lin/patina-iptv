//! Shell version, Windows resource stamping and the macOS dev rpath.
//! The host's Apple shims and the iOS simulator entitlements are built by
//! `crates/iptv-app-host/build.rs`.
mod build_version;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build_version.rs");
    println!("cargo:rerun-if-changed=../../nsh.rev");
    println!(
        "cargo:rustc-env=IPTV_TARGET={}",
        std::env::var("TARGET").unwrap_or_default()
    );
    build_version::emit();
    println!("cargo:rustc-check-cfg=cfg(patina_airplay_probe)");
    println!("cargo:rerun-if-env-changed=PATINA_AIRPLAY_PROBE");
    let probe = std::env::var("PATINA_AIRPLAY_PROBE").as_deref() == Ok("1");
    if probe {
        println!("cargo:rustc-cfg=patina_airplay_probe");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        emit_macos_dev_rpath();
    }
    if let Ok("windows") = std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        println!("cargo:rerun-if-changed=windows.rc");
        println!("cargo:rerun-if-changed=icon.ico");
        embed_resource::compile_for("windows.rc", ["iptv-app"], embed_resource::NONE)
            .manifest_required()
            .expect("compile Windows app icon resource");
    }
}

/// Embeds `IPTV_RS_MPV_LIB_DIR` as a dev rpath for local binaries and tests on macOS.
///
/// Homebrew's `rustup` wraps `cargo` in a `#!/bin/bash` shim, which causes
/// macOS SIP to strip `DYLD_LIBRARY_PATH` exported by `target/dev-env.sh`.
/// `tools/bundle-macos.py` strips build-machine rpaths when packaging `.app`.
fn emit_macos_dev_rpath() {
    println!("cargo:rerun-if-env-changed=IPTV_RS_MPV_LIB_DIR");
    if let Ok(directory) = std::env::var("IPTV_RS_MPV_LIB_DIR")
        && !directory.is_empty()
    {
        println!("cargo:rustc-link-arg=-Wl,-rpath");
        println!("cargo:rustc-link-arg=-Xlinker");
        println!("cargo:rustc-link-arg={directory}");
    }
}
