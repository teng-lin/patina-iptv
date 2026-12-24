//! Open a desktop window on one synthetic page state.
//!
//! Settings states require mixed-screens and PATINA_PREVIEW_UI_BUNDLE pointing
//! to a compiled desktop Screens bundle. Other page states always use their
//! isolated Rust root. --require-tsx makes binaries from before this rule
//! refuse Settings too.
//!
//! ```text
//! cargo run -p iptv-app --features test-support --example page_state -- vod-loaded
//! page_state vod-loaded --size 1920x1080        # the window's size in points
//! page_state vod-loaded --shot vod-loaded.png   # save a picture and exit (Linux)
//! page_state --list                             # the states it knows
//! ```
//!
//! `tools/ui-shot.py` wraps the last two: it runs this on a hidden display.

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;

#[cfg(target_os = "linux")]
#[path = "support/shot.rs"]
mod shot;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[path = "support/preview_source.rs"]
mod preview_source;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
struct Request {
    state: String,
    require_tsx: bool,
    size: (i32, i32),
    shot: Option<std::path::PathBuf>,
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn request() -> Result<Request, String> {
    let mut request = Request {
        state: String::new(),
        require_tsx: false,
        size: (1280, 720),
        shot: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--require-tsx" => request.require_tsx = true,
            "--list" => {
                for name in iptv_app::page_state_names() {
                    println!("{name}");
                }
                std::process::exit(0);
            }
            "--size" => {
                let value = args.next().ok_or("--size needs WIDTHxHEIGHT")?;
                request.size = value
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                    .filter(|&(w, h): &(i32, i32)| w > 0 && h > 0)
                    .ok_or(format!(
                        "--size {value}: expected WIDTHxHEIGHT, such as 1920x1080"
                    ))?;
            }
            "--shot" => request.shot = Some(args.next().ok_or("--shot needs a PNG path")?.into()),
            name if !name.starts_with('-') && request.state.is_empty() => {
                request.state = name.to_owned();
            }
            other => return Err(format!("unexpected argument {other}")),
        }
    }
    Ok(request)
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn page_source(request: &Request, root: platform::Root) -> Result<platform::AppSource, String> {
    if !request.state.starts_with("settings-") {
        if request.require_tsx {
            return Err("--require-tsx only supports Settings page states".into());
        }
        return Ok(platform::AppSource::Rust(root));
    }
    let source = preview_source::app_source(|| root)?;
    if matches!(source, platform::AppSource::Rust(_)) {
        return Err(format!("Settings requires {}", preview_source::ENV_VAR));
    }
    #[cfg(feature = "mixed-screens")]
    iptv_app::mixed::configure_settings_preview(&request.state)?;
    Ok(source)
}

#[cfg(all(
    test,
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
mod tests {
    use super::*;

    #[test]
    fn settings_never_fall_back_to_the_rust_root() {
        for (state, allowed) in [("settings-general", false), ("vod-loaded", true)] {
            let request = Request {
                state: state.into(),
                require_tsx: false,
                size: (1280, 720),
                shot: None,
            };
            let root = iptv_app::mount_page_state(state).unwrap();
            // No bundle is configured for this process.
            assert_eq!(page_source(&request, root).is_ok(), allowed, "{state}");
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn main() -> impl std::process::Termination {
    let request = request().unwrap_or_else(|error| {
        eprintln!("{error}");
        std::process::exit(2);
    });
    let root = match iptv_app::mount_page_state(&request.state) {
        Ok(root) => root,
        Err(error) => {
            eprintln!("{error}; supply a page state such as vod-loaded (--list names them)");
            std::process::exit(2);
        }
    };
    let source = page_source(&request, root).unwrap_or_else(|error| {
        eprintln!("{error}");
        std::process::exit(2);
    });
    #[cfg(target_os = "linux")]
    let shooting = request.shot.is_some();
    if let Some(path) = request.shot {
        // Text is laid out again when the bundled fonts arrive.
        #[cfg(target_os = "linux")]
        shot::when_settled(path, iptv_app::fonts_registered);
        #[cfg(not(target_os = "linux"))]
        {
            eprintln!("--shot {} is implemented on Linux only", path.display());
            std::process::exit(2);
        }
    }
    let code = platform::run_app(
        source,
        platform::AppOptions {
            title: format!("Patina page state — {}", request.state),
            app_id: "org.example.patina.page-state".into(),
            size: request.size,
            ..Default::default()
        },
    );
    // Also when the window closed before the picture was taken.
    #[cfg(target_os = "linux")]
    if shooting && shot::failed() {
        std::process::exit(1);
    }
    code
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn main() {
    eprintln!("page_state opens a window on Linux, macOS, or Windows");
}
