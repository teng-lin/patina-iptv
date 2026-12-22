//! Staging the desktop TSX payload for Cargo.
use std::{fs, io, path::Path};

const SETTINGS: &str = "tsx-root-mixed-ui-v1";
const SCREENS: &str = "tsx-root-mixed-screens-v1";

/// Typed Library renderer props and their mounted test IDs required in every
/// desktop `mixed-screens` bundle before UI activation. Optional slots (such
/// as `guide`, `channels`, and `guideSources`) are intentionally omitted here
/// so they retain native Rust fallbacks when absent.
const REQUIRED_LIBRARY_RENDERERS: &[(&str, &str)] = &[
    ("renderBackup", "tsx-backup"),
    ("renderGuideInspect", "tsx-guide-inspect"),
    (
        "renderMissingFavoritesBanner",
        "tsx-missing-favorites-banner",
    ),
    ("renderGuideRepair", "tsx-guide-repair"),
    ("renderPlaylists", "tsx-playlists"),
    ("renderPlaylistsModal", "tsx-playlists-modal"),
    ("renderWizard", "tsx-wizard"),
];

/// Retired pre-renderer Library slot props that must never reappear in a
/// staged desktop `mixed-screens` bundle.
const STALE_LIBRARY_SLOT_PROPS: &[&str] = &[
    "guideInspect",
    "missingFavoritesBanner",
    "guideRepair",
    "playlists",
    "playlistsModal",
];

fn has_quoted_literal(payload: &str, id: &str) -> bool {
    // String literals in generated JavaScript (including template literals
    // emitted by the pinned minifier). Match the entire literal.
    ['"', '\'', '`']
        .into_iter()
        .any(|quote| payload.contains(&format!("{quote}{id}{quote}")))
}

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

fn has_identifier(payload: &str, name: &str) -> bool {
    let bytes = payload.as_bytes();
    let mut offset = 0;
    while let Some(found) = payload[offset..].find(name) {
        let start = offset + found;
        let end = start + name.len();
        let before_ok = start == 0 || !is_ident_byte(bytes[start - 1]);
        let after_ok = end == bytes.len() || !is_ident_byte(bytes[end]);
        if before_ok && after_ok {
            return true;
        }
        offset = start + 1;
    }
    false
}

/// Check the bundle's identity and required typed Library slots against the
/// compiled registry, then stage those exact bytes at the path included by the
/// desktop executable.
pub fn stage(input: &Path, output: &Path, screens: bool) -> io::Result<()> {
    let payload = fs::read_to_string(input)?;
    let (expected, unexpected) = if screens {
        (SCREENS, SETTINGS)
    } else {
        (SETTINGS, SCREENS)
    };
    if !has_quoted_literal(&payload, expected) || has_quoted_literal(&payload, unexpected) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "desktop UI bundle {} must contain profile {expected:?} and exclude {unexpected:?}; rebuild the matching TSX entry",
                input.display(),
            ),
        ));
    }
    if screens {
        for &(prop, marker) in REQUIRED_LIBRARY_RENDERERS {
            if !has_identifier(&payload, prop) || !has_quoted_literal(&payload, marker) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "desktop screens bundle {} is missing required typed Library renderer {prop:?} ({marker:?})",
                        input.display(),
                    ),
                ));
            }
        }
        for &stale in STALE_LIBRARY_SLOT_PROPS {
            if has_identifier(&payload, stale) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "desktop screens bundle {} contains stale Library slot prop {stale:?}",
                        input.display(),
                    ),
                ));
            }
        }
    } else {
        for &(prop, marker) in REQUIRED_LIBRARY_RENDERERS {
            if has_identifier(&payload, prop) || has_quoted_literal(&payload, marker) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "desktop Settings-only bundle {} must not contain Library renderer {prop:?} ({marker:?})",
                        input.display(),
                    ),
                ));
            }
        }
    }
    // Do not reopen the input after verification: a builder may replace it.
    fs::write(output, payload)
}
