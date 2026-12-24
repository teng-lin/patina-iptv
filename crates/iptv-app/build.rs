//! Shell version, Windows resource stamping and iOS simulator entitlements.
mod build_version;
mod bundled_guides;
mod desktop_bundle;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build_version.rs");
    println!("cargo:rerun-if-changed=bundled_guides.rs");
    println!("cargo:rerun-if-changed=desktop_bundle.rs");
    println!("cargo:rerun-if-changed=../../mixed/guides");
    println!("cargo:rerun-if-changed=../../mixed/BundledGuides.ts");
    println!("cargo:rerun-if-changed=screens_renderers.rs");
    println!("cargo:rerun-if-changed=../../nsh.rev");
    println!(
        "cargo:rustc-env=IPTV_TARGET={}",
        std::env::var("TARGET").unwrap_or_default()
    );
    build_version::emit();
    // Set the same mode for the library and desktop binary. A binary-only
    // rustc flag leaves the complete native Settings renderer in the library.
    println!("cargo:rustc-check-cfg=cfg(patina_ui_ota)");
    println!("cargo:rerun-if-env-changed=PATINA_UI_OTA_CONFIG");
    if let Some(config) = std::env::var_os("PATINA_UI_OTA_CONFIG") {
        assert!(
            std::env::var_os("CARGO_FEATURE_UI_OTA").is_some()
                && std::env::var_os("PATINA_COMPILED_UI").is_some()
                && std::env::var_os("PATINA_DEV_RELOAD_HOST").is_none()
                && std::env::var_os("CARGO_FEATURE_PROVIDER_LAB").is_none()
                && std::env::var_os("CARGO_FEATURE_TEST_SUPPORT").is_none()
                && matches!(
                    std::env::var("CARGO_CFG_TARGET_OS").as_deref(),
                    Ok("linux" | "macos" | "windows")
                ),
            "UI OTA requires a dedicated embedded desktop ui-ota build"
        );
        let path = std::path::PathBuf::from(config);
        assert!(path.is_absolute(), "use an absolute OTA configuration path");
        println!("cargo:rerun-if-changed={}", path.display());
        for input in [
            "mixed/native.d.ts",
            "tools/screen-sdk/kit/sdk.pin",
            "tools/ci/ui_contract.py",
            "tools/ci/ui_updater.py",
        ] {
            println!("cargo:rerun-if-changed=../../{input}");
        }
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let result = std::process::Command::new(if cfg!(windows) { "python" } else { "python3" })
            .args([
                "-B",
                "../../tools/ci/ui_updater.py",
                "desktop",
                "--validate",
            ])
            .arg(path)
            .arg("--output")
            .arg(out.join("ui-updater.json"))
            .output()
            .expect("validate UI update configuration");
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        println!(
            "cargo:rustc-env=PATINA_UI_ID={}",
            String::from_utf8_lossy(&result.stdout).trim()
        );
        println!("cargo:rustc-cfg=patina_ui_ota");
    }
    println!("cargo:rustc-check-cfg=cfg(patina_dev_reload)");
    println!("cargo:rerun-if-env-changed=PATINA_DEV_RELOAD_HOST");
    if std::env::var("PATINA_DEV_RELOAD_HOST").as_deref() == Ok("1") {
        println!("cargo:rustc-cfg=patina_dev_reload");
    }
    println!("cargo:rustc-check-cfg=cfg(patina_embedded_ui)");
    println!("cargo:rerun-if-env-changed=PATINA_COMPILED_UI");
    println!("cargo:rerun-if-env-changed=PATINA_ANDROID_MIXED_UI");
    println!("cargo:rerun-if-env-changed=PATINA_IOS_COMPILED_UI");
    println!("cargo:rustc-check-cfg=cfg(patina_linux_release_host)");
    println!("cargo:rerun-if-env-changed=PATINA_LINUX_RELEASE_HOST");
    println!("cargo:rustc-check-cfg=cfg(patina_macos_release_host)");
    println!("cargo:rerun-if-env-changed=PATINA_MACOS_RELEASE_HOST");
    let linux_release_host = match std::env::var_os("PATINA_LINUX_RELEASE_HOST") {
        None => false,
        Some(value) if value == "1" => true,
        Some(_) => panic!("PATINA_LINUX_RELEASE_HOST must be unset or 1"),
    };
    let macos_release_host = match std::env::var_os("PATINA_MACOS_RELEASE_HOST") {
        None => false,
        Some(value) if value == "1" => true,
        Some(_) => panic!("PATINA_MACOS_RELEASE_HOST must be unset or 1"),
    };
    let embedded_desktop = matches!(
        std::env::var("CARGO_CFG_TARGET_OS").as_deref(),
        Ok("linux" | "macos" | "windows")
    ) && std::env::var_os("PATINA_COMPILED_UI").is_some();
    println!("cargo:rustc-check-cfg=cfg(patina_tsx_hub)");
    println!("cargo:rerun-if-env-changed=PATINA_TSX_HUB");
    if let Some(value) = std::env::var_os("PATINA_TSX_HUB") {
        assert!(
            value == "1"
                && embedded_desktop
                && std::env::var_os("CARGO_FEATURE_MIXED_SCREENS").is_some()
                && std::env::var_os("CARGO_FEATURE_TEST_SUPPORT").is_none(),
            "PATINA_TSX_HUB=1 requires the embedded desktop mixed-screens host without test-support"
        );
        println!("cargo:rustc-cfg=patina_tsx_hub");
    }
    if linux_release_host {
        assert!(
            std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
                && std::env::var("PROFILE").as_deref() == Ok("release")
                && embedded_desktop
                && std::env::var_os("CARGO_FEATURE_MIXED_SCREENS").is_some()
                && std::env::var_os("CARGO_FEATURE_TEST_SUPPORT").is_none(),
            "Linux release host requires the embedded production mixed-screens release build"
        );
        println!("cargo:rustc-cfg=patina_linux_release_host");
    }
    if macos_release_host {
        assert!(
            std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos")
                && std::env::var("PROFILE").as_deref() == Ok("release")
                && embedded_desktop
                && std::env::var_os("CARGO_FEATURE_MIXED_SCREENS").is_some()
                && std::env::var_os("CARGO_FEATURE_TEST_SUPPORT").is_none(),
            "macOS release host requires the embedded production mixed-screens release build"
        );
        println!("cargo:rustc-cfg=patina_macos_release_host");
    }
    let embedded_android = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android")
        && std::env::var("PATINA_ANDROID_MIXED_UI").as_deref() == Ok("1");
    // The iOS device release runner supplies this input and stages it itself.
    let embedded_ios = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios")
        && std::env::var("CARGO_CFG_TARGET_ABI").as_deref() != Ok("sim")
        && std::env::var("PROFILE").as_deref() == Ok("release")
        && std::env::var_os("PATINA_IOS_COMPILED_UI").is_some();
    // Cargo reports dependency features only to the crate that owns them.
    if embedded_ios {
        assert!(
            std::env::var_os("CARGO_FEATURE_MIXED_SCREENS").is_some()
                && std::env::var_os("CARGO_FEATURE_TEST_SUPPORT").is_none(),
            "iOS release host requires the production mixed-screens feature without test-support"
        );
    }
    if std::env::var_os("CARGO_FEATURE_MIXED_SCREENS").is_some()
        && std::env::var_os("CARGO_FEATURE_TEST_SUPPORT").is_none()
        && (embedded_desktop || embedded_android || embedded_ios)
    {
        if embedded_desktop {
            // Keep the embedded input explicit for Cargo and the CI include scanner.
            let bundle = std::path::PathBuf::from(std::env::var_os("PATINA_COMPILED_UI").unwrap());
            assert!(
                bundle.extension().is_some_and(|ext| ext == "js"),
                "expected a .js UI bundle"
            );
            println!("cargo:rerun-if-changed={}", bundle.display());
            let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
            desktop_bundle::read_verified(&bundle)
                .and_then(|payload| std::fs::write(out.join("patina-ui.js"), payload))
                .expect("stage compiled desktop UI");
        }
        // Every platform compiles this crate, so no build ships unreviewed guides.
        bundled_guides::verify(std::path::Path::new("../../mixed"))
            .expect("check the bundled guides");
        println!("cargo:rustc-cfg=patina_embedded_ui");
    }
    println!("cargo:rustc-check-cfg=cfg(patina_airplay_probe)");
    println!("cargo:rerun-if-env-changed=PATINA_AIRPLAY_PROBE");
    let probe = std::env::var("PATINA_AIRPLAY_PROBE").as_deref() == Ok("1");
    if probe {
        println!("cargo:rustc-cfg=patina_airplay_probe");
    }
    if matches!(
        std::env::var("CARGO_CFG_TARGET_OS").as_deref(),
        Ok("macos" | "ios")
    ) {
        let log_shim = "src/host/native/apple_os_log.c";
        println!("cargo:rerun-if-changed={log_shim}");
        cc::Build::new()
            .file(log_shim)
            .compile("patina_apple_os_log");
        let source = "src/host/native/apple_airplay.m";
        println!("cargo:rerun-if-changed={source}");
        cc::Build::new()
            .file(source)
            .flag("-fobjc-arc")
            .compile("patina_airplay_probe");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
        println!("cargo:rustc-link-lib=framework=AVKit");
        println!("cargo:rustc-link-lib=framework=AVFoundation");
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
            println!("cargo:rustc-link-lib=framework=SystemConfiguration");
            emit_macos_dev_rpath();
            let source = "src/host/updates/macos_sparkle.m";
            println!("cargo:rerun-if-changed={source}");
            cc::Build::new()
                .file(source)
                .flag("-fobjc-arc")
                .compile("patina_sparkle");
            println!("cargo:rustc-link-lib=framework=Security");
        }
    }
    if let Ok("windows") = std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        println!("cargo:rerun-if-changed=windows.rc");
        println!("cargo:rerun-if-changed=icon.ico");
        embed_resource::compile_for("windows.rc", ["iptv-app"], embed_resource::NONE)
            .manifest_required()
            .expect("compile Windows app icon resource");
    }
    let os = std::env::var("CARGO_CFG_TARGET_OS");
    let abi = std::env::var("CARGO_CFG_TARGET_ABI");
    if let (Ok("ios"), Ok("sim")) = (os.as_deref(), abi.as_deref()) {
        let manifest = if probe {
            "../../tools/apple-airplay-probe/nsh.json"
        } else {
            "nsh.json"
        };
        simulator_entitlements(manifest);
    }
}

/// Writes the iOS simulator's entitlements for `src/host/native/simulator_entitlements.rs`
/// to link: the app's identity and its own Keychain access group, both the
/// bundle id in `nsh.json`, as Xcode gives a simulator build.
fn simulator_entitlements(manifest: &str) {
    println!("cargo:rerun-if-changed={manifest}");
    let config: serde_json::Value =
        serde_json::from_slice(&std::fs::read(manifest).expect("read nsh.json"))
            .expect("parse nsh.json");
    let id = config["id"].as_str().expect("nsh.json has an `id`");
    assert!(
        !id.is_empty()
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-'),
        "nsh.json `id` is not a bundle identifier: {id:?}"
    );
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>application-identifier</key>
	<string>{id}</string>
	<key>keychain-access-groups</key>
	<array>
		<string>{id}</string>
	</array>
</dict>
</plist>
"#
    );
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out.join("simulator.entitlements"), plist)
        .expect("write the simulator entitlements");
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
