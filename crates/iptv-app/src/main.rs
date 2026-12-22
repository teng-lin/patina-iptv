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

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn app_source() -> platform::AppSource {
    #[cfg(patina_embedded_ui)]
    {
        platform::set_ui_sets(vec![nsh_base::registry(), iptv_app::mixed::registry()]);
        platform::AppSource::Bundle(platform::Bundle::source(
            include_str!(concat!(env!("OUT_DIR"), "/patina-ui.js")).to_owned(),
        ))
    }
    #[cfg(not(patina_embedded_ui))]
    {
        platform::AppSource::Rust(platform::Root::of::<iptv_app::App>())
    }
}

// The packaged candidate uses the same identity, asset directory, limits and
// login-item semantics as the pinned NSH Linux release runner. Its renderer
// remains a compile-time choice, and missing package metadata is fatal.
#[cfg(all(target_os = "linux", patina_linux_release_host))]
fn linux_release_options() -> Result<platform::AppOptions, String> {
    let executable = std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .map_err(|error| error.to_string())?;
    let directory = executable
        .parent()
        .ok_or("missing package directory")?
        .join("nsh");
    let info: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(directory.join("app.json")).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("../nsh.json")).map_err(|error| error.to_string())?;
    for key in ["name", "id", "appearance", "schemes", "version"] {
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
    ] {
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
    Ok(platform::AppOptions {
        title: info["name"]
            .as_str()
            .ok_or("missing package name")?
            .to_owned(),
        app_id: info["id"].as_str().ok_or("missing package id")?.to_owned(),
        appearance,
        schemes,
        asset_base: Some(platform::AssetBase::Directory(directory.join("assets"))),
        limits: platform::Limits::standalone(),
        login_item: true,
        ..Default::default()
    })
}

#[cfg(target_os = "linux")]
fn main() -> impl std::process::Termination {
    iptv_app::configure_allocator();
    iptv_app::install_diagnostics();
    iptv_app::exit_background_recorder_launch();
    platform::set_components(iptv_app::components);
    #[cfg(patina_linux_release_host)]
    let options = match linux_release_options() {
        Ok(options) => options,
        Err(error) => {
            eprintln!("patina-linux-release-host-v1: {error}");
            iptv_app::flush_diagnostics();
            return platform::gtk4::glib::ExitCode::FAILURE;
        }
    };
    #[cfg(not(patina_linux_release_host))]
    let options = platform::AppOptions {
        title: "Patina".to_owned(),
        app_id: "com.hantekllc.iptvrs".to_owned(),
        size: (960, 540),
        schemes: vec!["patina".into()],
        ..Default::default()
    };
    let code = platform::run_app(app_source(), options);
    iptv_app::flush_diagnostics();
    code
}

#[cfg(target_os = "macos")]
fn main() -> impl std::process::Termination {
    iptv_app::install_diagnostics();
    iptv_app::exit_background_recorder_launch();
    platform::set_components(iptv_app::components);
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
