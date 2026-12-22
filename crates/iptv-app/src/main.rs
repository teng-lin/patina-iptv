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

#[cfg(target_os = "linux")]
fn main() -> impl std::process::Termination {
    iptv_app::configure_allocator();
    iptv_app::install_diagnostics();
    iptv_app::exit_background_recorder_launch();
    platform::set_components(iptv_app::components);
    let code = platform::run_app(
        app_source(),
        platform::AppOptions {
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
