//! Selects the TSX bundle (`AppSource::Bundle`) or native Rust root
//! (`AppSource::Rust`) for desktop preview examples.
//!
//! When `PATINA_PREVIEW_UI_BUNDLE` is set, the preview loads that compiled `.js`
//! bundle and registers `patina/desktop` UI sets (fail-closed if the example
//! was built without `mixed-ui` or if the bundle profile does not match the
//! compiled feature set). Native performance components (`iptv_app::components`)
//! remain registered by the caller in both modes.

#[cfg(any(test, feature = "mixed-ui"))]
use std::path::Path;

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(windows)]
use nsh_platform_windows as platform;

pub const ENV_VAR: &str = "PATINA_PREVIEW_UI_BUNDLE";

#[cfg(any(test, feature = "mixed-ui"))]
const SETTINGS_PROFILE: &str = "tsx-root-mixed-ui-v1";
#[cfg(any(test, feature = "mixed-ui"))]
const SCREENS_PROFILE: &str = "tsx-root-mixed-screens-v1";

#[cfg(any(test, feature = "mixed-ui"))]
fn has_quoted_literal(payload: &str, id: &str) -> bool {
    ['"', '\'', '`']
        .into_iter()
        .any(|quote| payload.contains(&format!("{quote}{id}{quote}")))
}

#[cfg(any(test, feature = "mixed-ui"))]
fn validate_bundle_payload(path: &Path, payload: &str, screens: bool) -> Result<(), String> {
    if payload.trim().is_empty() {
        return Err(format!("{ENV_VAR} {} is empty", path.display()));
    }
    let (expected, unexpected) = if screens {
        (SCREENS_PROFILE, SETTINGS_PROFILE)
    } else {
        (SETTINGS_PROFILE, SCREENS_PROFILE)
    };
    if !has_quoted_literal(payload, expected) || has_quoted_literal(payload, unexpected) {
        return Err(format!(
            "{ENV_VAR} {} must contain profile {expected:?} and exclude {unexpected:?}; rebuild the matching TSX entry",
            path.display()
        ));
    }
    Ok(())
}

#[cfg(any(test, feature = "mixed-ui"))]
fn load_bundle_source(path: &Path, screens: bool) -> Result<String, String> {
    if !path.extension().is_some_and(|ext| ext == "js") {
        return Err(format!(
            "{ENV_VAR} {} must point to a .js UI bundle",
            path.display()
        ));
    }
    let payload = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {ENV_VAR} {}: {error}", path.display()))?;
    validate_bundle_payload(path, &payload, screens)?;
    Ok(payload)
}

/// Build the desktop `AppSource` for a preview example.
///
/// Registers `patina/desktop` UI sets when loading a TSX bundle so Settings
/// (and any `mixed-screens` surfaces) render through TSX while preserving
/// native performance components registered by the caller.
pub fn app_source(
    fallback: impl FnOnce() -> platform::Root,
) -> Result<platform::AppSource, String> {
    let Some(raw) = std::env::var_os(ENV_VAR) else {
        return Ok(platform::AppSource::Rust(fallback()));
    };
    if raw.is_empty() {
        return Err(format!("{ENV_VAR} is set but empty"));
    }
    #[cfg(not(feature = "mixed-ui"))]
    {
        let _ = raw;
        Err(format!(
            "{ENV_VAR} requires building this preview with --features test-support,mixed-ui (or test-support,mixed-screens)"
        ))
    }
    #[cfg(feature = "mixed-ui")]
    {
        let screens = cfg!(feature = "mixed-screens");
        let payload = load_bundle_source(Path::new(&raw), screens)?;
        #[cfg(feature = "mixed-screens")]
        let registry = iptv_app::mixed::screens_registry();
        #[cfg(not(feature = "mixed-screens"))]
        let registry = iptv_app::mixed::registry();
        platform::set_ui_sets(vec![nsh_base::registry(), registry]);
        Ok(platform::AppSource::Bundle(platform::Bundle::source(
            payload,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_matching_settings_and_screens_bundles() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.js");
        std::fs::write(&settings, r#"const id = "tsx-root-mixed-ui-v1";"#).unwrap();
        let screens = dir.path().join("screens.js");
        std::fs::write(&screens, "const id = 'tsx-root-mixed-screens-v1';").unwrap();

        assert!(load_bundle_source(&settings, false).is_ok());
        assert!(load_bundle_source(&screens, true).is_ok());
    }

    #[test]
    fn rejects_mismatched_missing_empty_or_non_js_bundles() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.js");
        std::fs::write(&settings, r#"const id = "tsx-root-mixed-ui-v1";"#).unwrap();
        let screens = dir.path().join("screens.js");
        std::fs::write(&screens, r#"const id = "tsx-root-mixed-screens-v1";"#).unwrap();
        let both = dir.path().join("both.js");
        std::fs::write(
            &both,
            r#"const a = "tsx-root-mixed-ui-v1", b = "tsx-root-mixed-screens-v1";"#,
        )
        .unwrap();
        let empty = dir.path().join("empty.js");
        std::fs::write(&empty, "   \n").unwrap();
        let wrong_ext = dir.path().join("bundle.txt");
        std::fs::write(&wrong_ext, r#"const id = "tsx-root-mixed-ui-v1";"#).unwrap();
        let missing = dir.path().join("missing.js");

        assert!(load_bundle_source(&settings, true).is_err());
        assert!(load_bundle_source(&screens, false).is_err());
        assert!(load_bundle_source(&both, false).is_err());
        assert!(load_bundle_source(&both, true).is_err());
        assert!(load_bundle_source(&empty, false).is_err());
        assert!(load_bundle_source(&wrong_ext, false).is_err());
        assert!(load_bundle_source(&missing, false).is_err());
    }
}
