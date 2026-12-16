//! Build metadata for the host's diagnostics, the Apple shims the host links,
//! and the iOS simulator's entitlements.
#[path = "../iptv-app/build_version.rs"]
mod build_version;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../iptv-app/build_version.rs");
    println!("cargo:rerun-if-changed=../../nsh.rev");
    println!(
        "cargo:rustc-env=IPTV_TARGET={}",
        std::env::var("TARGET").unwrap_or_default()
    );
    build_version::emit();
    println!("cargo:rerun-if-env-changed=PATINA_AIRPLAY_PROBE");
    let probe = std::env::var("PATINA_AIRPLAY_PROBE").as_deref() == Ok("1");
    if matches!(
        std::env::var("CARGO_CFG_TARGET_OS").as_deref(),
        Ok("macos" | "ios")
    ) {
        let log_shim = "src/native/apple_os_log.c";
        println!("cargo:rerun-if-changed={log_shim}");
        cc::Build::new()
            .file(log_shim)
            .compile("patina_apple_os_log");
        let source = "src/native/apple_airplay.m";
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
            let source = "src/updates/macos_sparkle.m";
            println!("cargo:rerun-if-changed={source}");
            cc::Build::new()
                .file(source)
                .flag("-fobjc-arc")
                .compile("patina_sparkle");
            println!("cargo:rustc-link-lib=framework=Security");
        }
    }
    let os = std::env::var("CARGO_CFG_TARGET_OS");
    let abi = std::env::var("CARGO_CFG_TARGET_ABI");
    if let (Ok("ios"), Ok("sim")) = (os.as_deref(), abi.as_deref()) {
        let manifest = if probe {
            "../../tools/apple-airplay-probe/nsh.json"
        } else {
            "../iptv-app/nsh.json"
        };
        simulator_entitlements(manifest);
    }
}
/// Writes the iOS simulator's entitlements for `src/native/simulator_entitlements.rs`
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
