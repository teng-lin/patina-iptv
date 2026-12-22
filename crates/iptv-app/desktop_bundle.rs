//! Staging the desktop TSX payload for Cargo.
use std::{fs, io, path::Path};

const SETTINGS: &str = "tsx-root-mixed-ui-v1";
const SCREENS: &str = "tsx-root-mixed-screens-v1";

fn has_profile_marker(payload: &str, id: &str) -> bool {
    // The closed Window's ID is a string literal in the generated JavaScript.
    // The pinned minifier also emits template literals. Match the entire ID.
    ['"', '\'', '`']
        .into_iter()
        .any(|quote| payload.contains(&format!("{quote}{id}{quote}")))
}

/// Check the bundle's identity against the compiled registry, then stage
/// those exact bytes at the path included by the desktop executable.
pub fn stage(input: &Path, output: &Path, screens: bool) -> io::Result<()> {
    let payload = fs::read_to_string(input)?;
    let (expected, unexpected) = if screens {
        (SCREENS, SETTINGS)
    } else {
        (SETTINGS, SCREENS)
    };
    if !has_profile_marker(&payload, expected) || has_profile_marker(&payload, unexpected) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "desktop UI bundle {} must contain profile {expected:?} and exclude {unexpected:?}; rebuild the matching TSX entry",
                input.display(),
            ),
        ));
    }
    // Do not reopen the input after verification: a builder may replace it.
    fs::write(output, payload)
}
