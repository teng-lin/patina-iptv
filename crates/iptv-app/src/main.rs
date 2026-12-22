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
fn app_source(
    app_id: &str,
    schemes: &[String],
    main_window_json: Option<&str>,
) -> platform::AppSource {
    #[cfg(patina_embedded_ui)]
    {
        platform::set_ui_sets(vec![nsh_base::registry(), iptv_app::mixed::registry()]);
        let bundle = platform::Bundle::source(
            include_str!(concat!(env!("OUT_DIR"), "/patina-ui.js")).to_owned(),
        )
        .with_app_id(Some(app_id))
        .with_url_schemes(schemes.iter().map(String::as_str))
        .with_main_window(main_window_json);
        platform::AppSource::Bundle(bundle)
    }
    #[cfg(not(patina_embedded_ui))]
    {
        let _ = (app_id, schemes, main_window_json);
        platform::AppSource::Rust(platform::Root::of::<iptv_app::App>())
    }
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
    Ok((
        platform::AppOptions {
            title: info["name"]
                .as_str()
                .ok_or("missing package name")?
                .to_owned(),
            app_id: info["id"].as_str().ok_or("missing package id")?.to_owned(),
            size,
            appearance,
            schemes,
            asset_base: Some(platform::AssetBase::Directory(directory.join("assets"))),
            limits: platform::Limits::standalone(),
            login_item: true,
            ..Default::default()
        },
        window_json,
    ))
}

#[cfg(target_os = "linux")]
fn main() -> impl std::process::Termination {
    iptv_app::configure_allocator();
    iptv_app::install_diagnostics();
    iptv_app::exit_background_recorder_launch();
    platform::set_components(iptv_app::components);
    #[cfg(patina_linux_release_host)]
    let (options, main_window_json) = match linux_release_options() {
        Ok((options, window_json)) => (options, Some(window_json)),
        Err(error) => {
            eprintln!("patina-linux-release-host-v1: {error}");
            iptv_app::flush_diagnostics();
            return platform::gtk4::glib::ExitCode::FAILURE;
        }
    };
    #[cfg(not(patina_linux_release_host))]
    let (options, main_window_json): (platform::AppOptions, Option<String>) = (
        platform::AppOptions {
            title: "Patina".to_owned(),
            app_id: "com.hantekllc.iptvrs".to_owned(),
            size: (960, 540),
            schemes: vec!["patina".into()],
            ..Default::default()
        },
        None,
    );
    let source = app_source(
        &options.app_id,
        &options.schemes,
        main_window_json.as_deref(),
    );
    let code = platform::run_app(source, options);
    iptv_app::flush_diagnostics();
    code
}

#[cfg(target_os = "macos")]
fn main() -> impl std::process::Termination {
    iptv_app::install_diagnostics();
    iptv_app::exit_background_recorder_launch();
    platform::set_components(iptv_app::components);
    let options = platform::AppOptions {
        title: "Patina".to_owned(),
        app_id: "com.hantekllc.iptvrs".to_owned(),
        size: (1280, 720),
        ..Default::default()
    };
    let schemes = vec!["patina".to_owned()];
    let source = app_source(&options.app_id, &schemes, None);
    let code = platform::run_app(source, options);
    iptv_app::flush_diagnostics();
    code
}

#[cfg(windows)]
fn main() -> impl std::process::Termination {
    iptv_app::hold_install_mutex();
    iptv_app::install_diagnostics();
    iptv_app::exit_background_recorder_launch();
    platform::set_components(iptv_app::components);
    let options = platform::AppOptions {
        title: "Patina".to_owned(),
        app_id: "com.hantekllc.iptvrs".to_owned(),
        size: (1280, 720),
        schemes: vec!["patina".into()],
        ..Default::default()
    };
    let source = app_source(&options.app_id, &options.schemes, None);
    let code = platform::run_app(source, options);
    iptv_app::flush_diagnostics();
    code
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn main() {}
