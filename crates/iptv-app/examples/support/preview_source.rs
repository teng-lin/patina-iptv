//! Selects the Screens TSX bundle (`AppSource::Bundle`) or native Rust root
//! (`AppSource::Rust`) for desktop preview examples.
//!
//! With `mixed-screens`, require `PATINA_PREVIEW_UI_BUNDLE` and load that compiled `.js`
//! bundle and registers `patina/desktop` Screens UI sets (fail-closed if the
//! example was built without `mixed-screens` or if the bundle does not pass
//! Screens verification). Native performance components (`iptv_app::components`)
//! remain registered by the caller in both modes. Only plain development builds
//! without a bundle use the native root.

#[cfg(any(test, feature = "mixed-screens"))]
use std::path::Path;

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(windows)]
use nsh_platform_windows as platform;

pub const ENV_VAR: &str = "PATINA_PREVIEW_UI_BUNDLE";

#[cfg(any(test, feature = "mixed-screens"))]
#[path = "../../desktop_bundle.rs"]
mod desktop_bundle;

#[cfg(any(test, feature = "mixed-screens"))]
fn load_bundle_source(path: &Path) -> Result<String, String> {
    if !path.extension().is_some_and(|ext| ext == "js") {
        return Err(format!(
            "{ENV_VAR} {} must point to a .js UI bundle",
            path.display()
        ));
    }
    desktop_bundle::read_verified(path)
        .map_err(|error| format!("cannot load {ENV_VAR} {}: {error}", path.display()))
}

/// Build the desktop `AppSource` for a preview example.
///
/// Registers `patina/desktop` Screens UI sets when loading a TSX bundle while
/// preserving native performance components registered by the caller.
pub fn app_source(
    fallback: impl FnOnce() -> platform::Root,
) -> Result<platform::AppSource, String> {
    let Some(raw) = std::env::var_os(ENV_VAR) else {
        #[cfg(not(feature = "mixed-screens"))]
        return Ok(platform::AppSource::Rust(fallback()));
        #[cfg(feature = "mixed-screens")]
        return Err(format!("{ENV_VAR} is required for mixed-screens previews"));
    };
    if raw.is_empty() {
        return Err(format!("{ENV_VAR} is set but empty"));
    }
    #[cfg(not(feature = "mixed-screens"))]
    {
        let _ = raw;
        Err(format!(
            "{ENV_VAR} requires building this preview with --features test-support,mixed-screens"
        ))
    }
    #[cfg(feature = "mixed-screens")]
    {
        drop(fallback);
        let payload = load_bundle_source(Path::new(&raw))?;
        platform::set_ui_sets(vec![
            nsh_base::registry(),
            iptv_app::mixed::screens_registry(),
            #[cfg(feature = "mixed-pilot")]
            iptv_app::mixed::row_bench_registry(),
        ]);
        Ok(platform::AppSource::Bundle(platform::Bundle::source(
            payload,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_settings_only_and_incomplete_screens_bundles() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.js");
        std::fs::write(&settings, r#"const id = "tsx-root-mixed-ui-v1";"#).unwrap();
        let screens = dir.path().join("screens.js");
        std::fs::write(&screens, "const id = 'tsx-root-mixed-screens-v1';").unwrap();

        assert!(load_bundle_source(&settings).is_err());
        assert!(load_bundle_source(&screens).is_err());
    }

    #[test]
    fn rejects_mismatched_missing_empty_or_non_js_bundles() {
        let dir = tempfile::tempdir().unwrap();
        let both = dir.path().join("both.js");
        std::fs::write(
            &both,
            r#"const a = "tsx-root-mixed-ui-v1", b = "tsx-root-mixed-screens-v1";"#,
        )
        .unwrap();
        let empty = dir.path().join("empty.js");
        std::fs::write(&empty, "   \n").unwrap();
        let wrong_ext = dir.path().join("bundle.txt");
        std::fs::write(&wrong_ext, r#"const id = "tsx-root-mixed-screens-v1";"#).unwrap();
        let missing = dir.path().join("missing.js");

        assert!(load_bundle_source(&both).is_err());
        assert!(load_bundle_source(&empty).is_err());
        assert!(load_bundle_source(&wrong_ext).is_err());
        assert!(load_bundle_source(&missing).is_err());
    }
}
