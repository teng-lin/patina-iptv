//! Runs iptv-rs on the desktop backends (Linux, macOS, Windows), for fast iteration
//! with a keyboard's arrows, Enter and Escape. Android runs `App` through
//! `nsh run`; `nsh run --target macos` / `nsh package --target macos` build
//! their own runner around the same crate.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(windows)]
use nsh_platform_windows as platform;

#[cfg(all(
    patina_embedded_ui,
    any(target_os = "linux", target_os = "macos", windows)
))]
fn embedded_bundle() -> platform::Bundle {
    platform::set_ui_sets(vec![
        nsh_base::registry(),
        iptv_app::mixed::screens_registry(),
    ]);
    let bundle = platform::Bundle::source(
        include_str!(concat!(env!("OUT_DIR"), "/patina-ui.js")).to_owned(),
    );
    #[cfg(all(
        patina_embedded_ui,
        patina_dev_reload,
        not(patina_linux_release_host),
        target_os = "linux",
        feature = "mixed-screens",
        not(feature = "provider-lab"),
        debug_assertions
    ))]
    if gallery_enabled() {
        return restrict_plugin(bundle).with_chunks([nsh_engine::Chunk::source(
            "Plugin.js",
            "export const api = 0; export const gallery = true;".to_owned(),
        )]);
    }
    #[cfg(all(debug_assertions, feature = "mixed-screens"))]
    if std::env::var("PATINA_TRUST_LOCAL_VIEW").as_deref() == Ok("1")
        && let Some(path) = std::env::var_os("PATINA_LOCAL_VIEW")
        && let Some(js) = local_sports_view(path)
    {
        // A complete desktop shell is a separately trusted development
        // input. Never take its path from a view manifest or provider.
        #[cfg(not(feature = "provider-lab"))]
        let bundle = if std::env::var("PATINA_TRUST_LOCAL_EXPERIENCE").as_deref() == Ok("1") {
            let Some(source) = std::env::var_os("PATINA_LOCAL_EXPERIENCE")
                .and_then(local_sports_view)
                .filter(|source| !source.trim().is_empty())
            else {
                return bundle;
            };
            platform::Bundle::source(source)
        } else {
            bundle
        };
        #[cfg(all(target_os = "linux", feature = "provider-lab"))]
        let (bundle, js) = iptv_app::provider::install(bundle, js);
        #[cfg(not(all(target_os = "linux", feature = "provider-lab")))]
        let bundle = restrict_plugin(bundle);
        return bundle.with_chunks([nsh_engine::Chunk::source("Plugin.js", js)]);
    }
    #[cfg(all(target_os = "linux", feature = "provider-lab"))]
    return restrict_plugin(bundle);
    #[cfg(not(all(target_os = "linux", feature = "provider-lab")))]
    bundle
}

#[cfg(all(
    patina_embedded_ui,
    any(target_os = "linux", target_os = "macos", windows),
    feature = "mixed-screens",
    any(debug_assertions, feature = "provider-lab")
))]
fn restrict_plugin(bundle: platform::Bundle) -> platform::Bundle {
    let mut grants = nsh_core::access::Capabilities::default();
    grants.application = true;
    grants.windows = Some(Default::default());
    bundle.with_policy(nsh_engine::Policy {
        granted: Some(grants),
        ..Default::default()
    })
}

#[cfg(all(
    patina_embedded_ui,
    any(target_os = "linux", target_os = "macos", windows),
    debug_assertions,
    feature = "mixed-screens"
))]
fn local_sports_view(path: std::ffi::OsString) -> Option<String> {
    use std::io::Read;

    const LIMIT: u64 = 5 * 1024 * 1024;
    let path = std::path::PathBuf::from(path);
    if !path.is_file() {
        return None;
    }
    let mut js = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(LIMIT + 1)
        .read_to_string(&mut js)
        .ok()?;
    (js.len() <= LIMIT as usize).then_some(js)
}

#[cfg(all(
    patina_embedded_ui,
    patina_dev_reload,
    not(patina_linux_release_host),
    target_os = "linux",
    feature = "mixed-screens",
    not(feature = "provider-lab"),
    debug_assertions
))]
fn gallery_enabled() -> bool {
    std::env::var("PATINA_GUIDE_GALLERY").as_deref() == Ok("1")
        && std::env::var_os("PATINA_LOCAL_VIEW").is_none()
        && std::env::var_os("PATINA_DEV_RELOAD_DIR").is_none()
}

// Called on the Linux chunk worker. The helper and catalog are compiled
// into the host. Never accept paths, URLs or digests from the script.
#[cfg(all(
    patina_embedded_ui,
    patina_dev_reload,
    not(patina_linux_release_host),
    target_os = "linux",
    feature = "mixed-screens",
    not(feature = "provider-lab"),
    debug_assertions
))]
fn gallery_chunk(id: &str, owner: &std::sync::Weak<()>) -> Result<String, String> {
    if !id.starts_with("Gallery-") || id.len() > 48 {
        return Err("unknown gallery request".to_owned());
    }
    use std::io::{Read, Seek};
    use std::time::{Duration, Instant};
    let failed = || "gallery unavailable".to_owned();
    let mut output = tempfile::tempfile().map_err(|_| failed())?;
    let mut child = std::process::Command::new("/usr/bin/python3")
        .args([
            "-I",
            "-S",
            "-c",
            include_str!("../../../tools/screen-sdk/dev/gallery.py"),
            id,
            include_str!("../../../tools/screen-sdk/dev/gallery.json"),
        ])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .stdout(output.try_clone().map_err(|_| failed())?)
        .spawn()
        .map_err(|_| failed())?;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err(failed()),
            Ok(None) if owner.strong_count() > 0 && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(30))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed());
            }
        }
    }
    output.rewind().map_err(|_| failed())?;
    let mut source = String::new();
    output
        .take(2_097_153)
        .read_to_string(&mut source)
        .map_err(|_| failed())?;
    if source.len() > 2_097_152 {
        return Err(failed());
    }
    Ok(source)
}

/// Answers the shell's reload imports when `launch_view.py --dev-reload` asked
/// for it. The new code runs under the same restricted policy as the startup view.
#[cfg(all(
    patina_embedded_ui,
    patina_dev_reload,
    not(patina_linux_release_host),
    target_os = "linux",
    feature = "mixed-screens",
    not(feature = "provider-lab"),
    debug_assertions
))]
fn plugin_reloads() -> Option<platform::ChunkLoader> {
    if gallery_enabled() {
        return Some(platform::ChunkLoader::new(gallery_chunk));
    }
    let startup = local_sports_view(std::env::var_os("PATINA_LOCAL_VIEW")?)?;
    let reloads = iptv_app::plugin_reload::Reloads::from_environment(&startup)?;
    Some(platform::ChunkLoader::new(move |id, owner| {
        reloads.load(id, owner)
    }))
}

#[cfg(all(
    not(any(patina_linux_release_host, patina_macos_release_host)),
    any(target_os = "linux", target_os = "macos", windows)
))]
fn app_source() -> platform::AppSource {
    #[cfg(patina_embedded_ui)]
    {
        platform::AppSource::Bundle(embedded_bundle())
    }
    #[cfg(not(patina_embedded_ui))]
    {
        platform::AppSource::Rust(platform::Root::of::<iptv_app::App>())
    }
}

// Shared package metadata validation and option parsing for packaged Linux and
// macOS release hosts. Both keep OS-specific directory layout, AppOptions and
// URL scheme plumbing in their own callers.
#[cfg(any(
    all(target_os = "linux", patina_linux_release_host),
    all(target_os = "macos", patina_macos_release_host)
))]
struct PackagedReleaseConfig {
    title: String,
    app_id: String,
    size: (i32, i32),
    appearance: platform::Appearance,
    schemes: Vec<String>,
    assets_dir: std::path::PathBuf,
    window_json: String,
}

#[cfg(any(
    all(target_os = "linux", patina_linux_release_host),
    all(target_os = "macos", patina_macos_release_host)
))]
fn load_packaged_release_config(
    directory: &std::path::Path,
    extra_unsupported: &[&str],
) -> Result<PackagedReleaseConfig, String> {
    let info: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(directory.join("app.json")).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("../nsh.json")).map_err(|error| error.to_string())?;
    for key in ["name", "id", "appearance", "schemes", "version", "window"] {
        if info.get(key) != expected.get(key) {
            return Err(format!("unexpected package identity field {key}"));
        }
    }
    for key in [
        "dataDir",
        "logDir",
        "fileTypes",
        "singleInstance",
        "application",
        "links",
    ]
    .into_iter()
    .chain(extra_unsupported.iter().copied())
    {
        if info.get(key).is_some() {
            return Err(format!("unsupported package option {key}"));
        }
    }
    if directory.join("bundle.nshc").exists() {
        return Err("unexpected external UI bytecode".to_owned());
    }
    let appearance = match info["appearance"].as_str() {
        Some("dark") => platform::Appearance::Dark,
        Some("light") => platform::Appearance::Light,
        _ => return Err("unsupported package appearance".to_owned()),
    };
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
    let window = info.get("window").ok_or("missing package window")?;
    let default_size = window
        .get("defaultSize")
        .ok_or("missing package window.defaultSize")?;
    let dimension = |axis: &str| -> Result<i32, String> {
        let value = default_size
            .get(axis)
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| format!("invalid package window.defaultSize.{axis}"))?;
        let pixels = i32::try_from(value)
            .map_err(|_| format!("invalid package window.defaultSize.{axis}"))?;
        if pixels < 1 {
            return Err(format!("invalid package window.defaultSize.{axis}"));
        }
        Ok(pixels)
    };
    let size = (dimension("width")?, dimension("height")?);
    let window_json = serde_json::to_string(window).map_err(|error| error.to_string())?;
    Ok(PackagedReleaseConfig {
        title: info["name"]
            .as_str()
            .ok_or("missing package name")?
            .to_owned(),
        app_id: info["id"].as_str().ok_or("missing package id")?.to_owned(),
        size,
        appearance,
        schemes,
        assets_dir: directory.join("assets"),
        window_json,
    })
}

// The packaged candidate uses the same identity, window options, URL schemes,
// asset directory, limits and login-item semantics as the pinned NSH Linux
// release runner. Its renderer remains a compile-time choice, and missing
// package metadata is fatal.
#[cfg(all(target_os = "linux", patina_linux_release_host))]
fn linux_release_options() -> Result<(platform::AppOptions, String), String> {
    let executable = std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .map_err(|error| error.to_string())?;
    let directory = executable
        .parent()
        .ok_or("missing package directory")?
        .join("nsh");
    let config = load_packaged_release_config(&directory, &[])?;
    Ok((
        platform::AppOptions {
            title: config.title,
            app_id: config.app_id,
            size: config.size,
            appearance: config.appearance,
            schemes: config.schemes,
            asset_base: Some(platform::AssetBase::Directory(config.assets_dir)),
            limits: platform::Limits::standalone(),
            login_item: true,
            ..Default::default()
        },
        config.window_json,
    ))
}

#[cfg(target_os = "linux")]
fn main() -> impl std::process::Termination {
    if cfg!(debug_assertions)
        && std::env::var_os("PATINA_DEV_RELOAD_DIR").is_some()
        && !cfg!(all(
            patina_dev_reload,
            patina_embedded_ui,
            feature = "mixed-screens",
            not(feature = "provider-lab")
        ))
    {
        eprintln!("Use the Linux dev host from tools/screen-sdk/dev/build.py for --dev-reload.");
        return platform::gtk4::glib::ExitCode::FAILURE;
    }
    // Reject a test-discovery invocation before diagnostics or profile access.
    if cfg!(debug_assertions) && std::env::args_os().any(|arg| arg == "--list") {
        eprintln!("This is the Patina application. Use the app test executable for --list.");
        return platform::gtk4::glib::ExitCode::FAILURE;
    }
    iptv_app::configure_allocator();
    iptv_app::install_diagnostics();
    iptv_app::exit_background_recorder_launch();
    platform::set_components(iptv_app::components);
    #[cfg(patina_linux_release_host)]
    let code = {
        let (options, window_json) = match linux_release_options() {
            Ok(options) => options,
            Err(error) => {
                eprintln!("patina-linux-release-host-v1: {error}");
                iptv_app::flush_diagnostics();
                return platform::gtk4::glib::ExitCode::FAILURE;
            }
        };
        let bundle = embedded_bundle()
            .with_app_id(Some(&options.app_id))
            .with_url_schemes(options.schemes.iter().map(String::as_str))
            .with_main_window(Some(&window_json));
        platform::run_app(platform::AppSource::Bundle(bundle), options)
    };
    #[cfg(not(patina_linux_release_host))]
    let code = platform::run_app(
        app_source(),
        platform::AppOptions {
            #[cfg(all(feature = "provider-lab", debug_assertions))]
            asset_base: iptv_app::provider::audio_directory().map(platform::AssetBase::Directory),
            #[cfg(all(
                patina_embedded_ui,
                patina_dev_reload,
                feature = "mixed-screens",
                not(feature = "provider-lab"),
                debug_assertions
            ))]
            chunk_loader: plugin_reloads(),
            title: "Patina".to_owned(),
            app_id: "com.hantekllc.iptvrs".to_owned(),
            size: (960, 540),
            schemes: vec!["patina".into()],
            ..Default::default()
        },
    );
    iptv_app::flush_diagnostics();
    code
}

// The packaged macOS host uses the same identity, appearance, window options,
// URL schemes, asset directory, limits and login-item semantics as the pinned
// NSH macOS release runner. Its renderer remains a compile-time choice, and
// missing package metadata is fatal.
#[cfg(all(target_os = "macos", patina_macos_release_host))]
fn macos_release_options() -> Result<(platform::AppOptions, Vec<String>, String), String> {
    let executable = std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .map_err(|error| error.to_string())?;
    let directory = executable
        .parent()
        .and_then(|macos| macos.parent())
        .ok_or("missing app bundle directory")?
        .join("Resources")
        .join("nsh");
    let config = load_packaged_release_config(&directory, &["activationPolicy"])?;
    Ok((
        platform::AppOptions {
            title: config.title,
            app_id: config.app_id,
            size: config.size,
            appearance: config.appearance,
            asset_base: Some(platform::AssetBase::Directory(config.assets_dir)),
            limits: platform::Limits::standalone(),
            login_item: true,
            ..Default::default()
        },
        config.schemes,
        config.window_json,
    ))
}

#[cfg(target_os = "macos")]
fn main() -> impl std::process::Termination {
    iptv_app::install_diagnostics();
    iptv_app::exit_background_recorder_launch();
    platform::set_components(iptv_app::components);
    #[cfg(patina_macos_release_host)]
    let code = {
        let (options, schemes, window_json) = match macos_release_options() {
            Ok(options) => options,
            Err(error) => {
                eprintln!("patina-macos-release-host-v1: {error}");
                iptv_app::flush_diagnostics();
                return std::process::ExitCode::FAILURE;
            }
        };
        let bundle = embedded_bundle()
            .with_app_id(Some(&options.app_id))
            .with_url_schemes(schemes.iter().map(String::as_str))
            .with_main_window(Some(&window_json));
        platform::run_app(platform::AppSource::Bundle(bundle), options)
    };
    #[cfg(not(patina_macos_release_host))]
    let code = platform::run_app(
        app_source(),
        platform::AppOptions {
            title: "Patina".to_owned(),
            app_id: "com.hantekllc.iptvrs".to_owned(),
            size: (1280, 720),
            ..Default::default()
        },
    );
    iptv_app::flush_diagnostics();
    code
}

#[cfg(windows)]
fn main() -> impl std::process::Termination {
    iptv_app::hold_install_mutex();
    iptv_app::install_diagnostics();
    iptv_app::exit_background_recorder_launch();
    platform::set_components(iptv_app::components);
    let code = platform::run_app(
        app_source(),
        platform::AppOptions {
            title: "Patina".to_owned(),
            app_id: "com.hantekllc.iptvrs".to_owned(),
            size: (1280, 720),
            schemes: vec!["patina".into()],
            ..Default::default()
        },
    );
    iptv_app::flush_diagnostics();
    code
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn main() {}
