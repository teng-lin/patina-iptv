//! Shipping iOS device host for Patina's embedded MobileScreens UI.
//!
//! Runs directly on `nsh_platform_ios::run_app` with compiled-in QuickJS
//! bytecode (no external `nsh/bundle.nshc` sidecar and no OTA bundle loader),
//! validating the packaged `nsh/app.json` against the shipping manifest.

#[cfg(all(target_os = "ios", not(target_abi = "sim")))]
const RELEASE_HOST_MARKER: &str = "patina-ios-release-host-v1";

#[cfg(all(target_os = "ios", not(target_abi = "sim")))]
const FRAMED_BYTECODE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/patina-ios-ui.framed"));

#[cfg(all(target_os = "ios", not(target_abi = "sim")))]
const SHIPPING_MANIFEST: &str = include_str!(concat!(env!("OUT_DIR"), "/shipping-nsh.json"));

#[cfg(all(target_os = "ios", not(target_abi = "sim")))]
fn embedded_bytecode() -> Result<&'static [u8], &'static str> {
    // Prevent dead-stripping of the 24-byte header and avoid duplicating the
    // full 16-byte magic literal outside `FRAMED_BYTECODE`.
    let framed = std::hint::black_box(FRAMED_BYTECODE);
    if framed.len() < 24 || &framed[..8] != b"PATINA-I" || &framed[8..16] != b"OS-NSHC\0" {
        return Err("corrupt embedded UI bytecode header");
    }
    let len = u64::from_le_bytes([
        framed[16], framed[17], framed[18], framed[19], framed[20], framed[21], framed[22],
        framed[23],
    ]) as usize;
    let payload = &framed[24..];
    if len == 0 || len != payload.len() {
        return Err("corrupt embedded UI bytecode length");
    }
    Ok(payload)
}

#[cfg(all(target_os = "ios", not(target_abi = "sim")))]
struct ReleasePackage {
    app_id: String,
    schemes: Vec<String>,
    assets_dir: std::path::PathBuf,
}

#[cfg(all(target_os = "ios", not(target_abi = "sim")))]
fn load_release_package() -> Result<ReleasePackage, String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let directory = executable
        .parent()
        .ok_or("missing iOS app bundle directory")?
        .join("nsh");
    if directory.join("bundle.nshc").exists() {
        return Err("unexpected external UI bytecode".to_owned());
    }
    let info: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(directory.join("app.json"))
            .map_err(|error| format!("app.json: {error}"))?,
    )
    .map_err(|error| format!("app.json: {error}"))?;
    let expected: serde_json::Value = serde_json::from_str(SHIPPING_MANIFEST)
        .map_err(|error| format!("shipping nsh.json: {error}"))?;
    for key in ["id", "name", "schemes"] {
        if info.get(key) != expected.get(key) {
            return Err(format!("unexpected package identity field {key}"));
        }
    }
    for key in ["dataDir", "fileTypes", "application", "links"] {
        if info.get(key).is_some() {
            return Err(format!("unsupported package option {key}"));
        }
    }
    let app_id = info["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or("missing package id")?
        .to_owned();
    let schemes = info["schemes"]
        .as_array()
        .ok_or("missing package schemes")?
        .iter()
        .map(|scheme| {
            scheme
                .as_str()
                .map(str::to_owned)
                .ok_or("invalid package scheme")
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ReleasePackage {
        app_id,
        schemes,
        assets_dir: directory.join("assets"),
    })
}

#[cfg(all(target_os = "ios", not(target_abi = "sim")))]
fn main() {
    iptv_app::install_diagnostics();
    let package = match load_release_package() {
        Ok(package) => package,
        Err(error) => {
            log::error!("{RELEASE_HOST_MARKER}: {error}");
            iptv_app::flush_diagnostics();
            std::process::exit(1);
        }
    };
    let bytecode = match embedded_bytecode() {
        Ok(bytecode) => bytecode,
        Err(error) => {
            log::error!("{RELEASE_HOST_MARKER}: {error}");
            iptv_app::flush_diagnostics();
            std::process::exit(1);
        }
    };
    nsh_platform_ios::set_ui_sets(vec![
        nsh_base::registry(),
        iptv_app::mixed::screens_registry(),
    ]);
    nsh_platform_ios::set_components(iptv_app::components);
    // SAFETY: bytecode was compiled by the pinned NSH CLI from mixed/ios/Screens.tsx
    // and embedded inside this codesigned executable at build time.
    let bundle = unsafe { nsh_platform_ios::Bundle::bytecode(bytecode.to_vec()) }
        .with_app_id(Some(&package.app_id))
        .with_url_schemes(package.schemes.iter().map(String::as_str));
    let options = nsh_platform_ios::AppOptions {
        trace: false,
        asset_base: Some(nsh_platform_ios::AssetBase::Directory(package.assets_dir)),
        ..Default::default()
    };
    nsh_platform_ios::run_app(nsh_platform_ios::AppSource::Bundle(bundle), options);
}

#[cfg(not(all(target_os = "ios", not(target_abi = "sim"))))]
compile_error!("build patina-ios-release for an iOS device (aarch64-apple-ios)");
