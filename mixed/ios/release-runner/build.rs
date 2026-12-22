//! Stage the verified iOS MobileScreens QuickJS bytecode and shipping manifest
//! for the device release host.
use std::{env, fs, path::PathBuf};

const EMBEDDED_BYTECODE_MAGIC: &[u8; 16] = b"PATINA-IOS-NSHC\0";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=PATINA_IOS_COMPILED_UI");
    println!("cargo:rerun-if-env-changed=PATINA_IOS_SHIPPING_MANIFEST");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_abi = env::var("CARGO_CFG_TARGET_ABI").unwrap_or_default();
    assert!(
        target_os == "ios" && target_abi != "sim",
        "patina-ios-release must target an iOS device (aarch64-apple-ios)"
    );
    assert!(
        env::var("PROFILE").as_deref() == Ok("release"),
        "patina-ios-release requires the release Cargo profile"
    );
    assert!(
        env::var_os("CARGO_FEATURE_TEST_SUPPORT").is_none(),
        "patina-ios-release must never enable test-support"
    );

    let input = PathBuf::from(
        env::var_os("PATINA_IOS_COMPILED_UI")
            .expect("PATINA_IOS_COMPILED_UI must point to a verified bundle.nshc"),
    );
    assert!(
        input.extension().is_some_and(|ext| ext == "nshc"),
        "PATINA_IOS_COMPILED_UI must be a compiled .nshc bytecode file"
    );
    println!("cargo:rerun-if-changed={}", input.display());

    let bytes = fs::read(&input).expect("read PATINA_IOS_COMPILED_UI bytecode");
    assert!(
        !bytes.is_empty(),
        "PATINA_IOS_COMPILED_UI bytecode must not be empty"
    );
    let mut framed = Vec::with_capacity(EMBEDDED_BYTECODE_MAGIC.len() + 8 + bytes.len());
    framed.extend_from_slice(EMBEDDED_BYTECODE_MAGIC);
    framed.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
    framed.extend_from_slice(&bytes);

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    fs::write(out.join("patina-ios-ui.framed"), framed).expect("stage iOS UI bytecode");

    let manifest = env::var_os("PATINA_IOS_SHIPPING_MANIFEST")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
                .join("../../../crates/iptv-app/nsh.json")
        });
    println!("cargo:rerun-if-changed={}", manifest.display());
    let manifest_bytes = fs::read(&manifest).expect("read PATINA_IOS_SHIPPING_MANIFEST");
    assert!(
        !manifest_bytes.is_empty(),
        "PATINA_IOS_SHIPPING_MANIFEST must not be empty"
    );
    fs::write(out.join("shipping-nsh.json"), manifest_bytes)
        .expect("stage iOS shipping manifest");
}
