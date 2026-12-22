//! Staging the desktop TSX payload for Cargo.
use std::{fs, io, path::Path};

const SETTINGS: &str = "tsx-root-mixed-ui-v1";
const SCREENS: &str = "tsx-root-mixed-screens-v1";

#[path = "screens_renderers.rs"]
mod screens_renderers;

macro_rules! bundle_requirements {
    (
        library { $( $lib:ident => ($lib_prop:literal, $lib_id:literal), )* }
        screens { $( $screen:ident => ($screen_prop:literal, $screen_id:literal), )* }
    ) => {
        const REQUIRED_LIBRARY_RENDERERS: &[(&str, &str)] = &[$(($lib_prop, $lib_id)),*];
        const REQUIRED_SCREENS_ONLY_RENDERERS: &[(&str, &str)] = &[$(($screen_prop, $screen_id)),*];
    };
}

screens_renderers::required_screens_renderers!(bundle_requirements);

// Desktop artifacts carry PiP chrome. The live root may use the native
// controls if this binding is absent.
const REQUIRED_DESKTOP_ONLY_RENDERERS: &[(&str, &str)] = &[
    ("renderPipControls", "tsx-pip-controls"),
    ("renderSportsPreview", "tsx-sports-preview"),
    ("renderSportsRail", "tsx-sports-rail"),
];

/// Retired pre-renderer Library slot props that must never reappear in a
/// staged desktop `mixed-screens` bundle.
const STALE_LIBRARY_SLOT_PROPS: &[&str] = &[
    "guideInspect",
    "missingFavoritesBanner",
    "guideRepair",
    "playlists",
    "playlistsModal",
    "vodBrowse",
    "vodDetail",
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

fn is_js_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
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

fn starts_with_token(text: &str, token: &str) -> bool {
    if !text.starts_with(token) {
        return false;
    }
    text.as_bytes()
        .get(token.len())
        .is_none_or(|byte| !is_js_ident_byte(*byte))
}

fn is_nullish_expr(expr: &str) -> bool {
    let mut s = expr.trim_start();
    while s.starts_with('(') && !s.starts_with("()") {
        s = s[1..].trim_start();
    }
    for token in ["undefined", "null", "void", "false", "!1", "0"] {
        if starts_with_token(s, token) {
            return true;
        }
    }
    if s.starts_with("\"\"") || s.starts_with("''") || s.starts_with("``") {
        return true;
    }
    if let Some(rest) = s.strip_prefix('(') {
        let rest = rest.trim_start();
        if let Some(rest) = rest.strip_prefix(')') {
            let rest = rest.trim_start();
            if let Some(body) = rest.strip_prefix("=>") {
                let body = body.trim_start();
                for token in ["null", "undefined", "void"] {
                    if starts_with_token(body, token) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn is_nullish_return_body(body: &str) -> bool {
    let s = body.trim();
    if s.is_empty() || s == ";" {
        return true;
    }
    if let Some(rest) = s.strip_prefix("return")
        && rest
            .as_bytes()
            .first()
            .is_none_or(|b| !is_js_ident_byte(*b))
    {
        return is_nullish_expr(rest);
    }
    false
}

fn match_prop_key(bytes: &[u8], start: usize, name: &str) -> Option<(usize, usize)> {
    // Check unquoted `prop`, `"prop"`, or `'prop'`.
    let end = start + name.len();
    if start > 0
        && end < bytes.len()
        && matches!(bytes[start - 1], b'"' | b'\'')
        && bytes[end] == bytes[start - 1]
    {
        let key_start = start - 1;
        let key_end = end + 1;
        let before_ok = key_start == 0 || !is_js_ident_byte(bytes[key_start - 1]);
        return before_ok.then_some((key_start, key_end));
    }
    let before_ok = start == 0 || !is_js_ident_byte(bytes[start - 1]);
    let after_ok = end == bytes.len() || !is_js_ident_byte(bytes[end]);
    (before_ok && after_ok).then_some((start, end))
}

fn preceded_by_get_keyword(payload: &str, key_start: usize) -> bool {
    let prefix = payload[..key_start].trim_end();
    if let Some(before_get) = prefix.strip_suffix("get") {
        return before_get
            .as_bytes()
            .last()
            .is_none_or(|b| !is_js_ident_byte(*b));
    }
    false
}

#[derive(PartialEq)]
enum Binding {
    Missing,
    Nullish,
    Present,
}

/// Match compiled JSX property bindings (`prop: fn`, `get prop(){...}`, or
/// `{prop}` shorthand) and reject any nullish/falsy binding for `prop`.
fn renderer_binding(payload: &str, name: &str) -> Binding {
    let bytes = payload.as_bytes();
    let mut offset = 0;
    let mut binding = Binding::Missing;

    while let Some(found) = payload[offset..].find(name) {
        let start = offset + found;
        offset = start + 1;
        let Some((key_start, key_end)) = match_prop_key(bytes, start, name) else {
            continue;
        };
        let after = &payload[key_end..];
        let trimmed_after = after.trim_start();

        // 1. Key-value property binding: `prop: expr`
        if let Some(value_part) = trimmed_after.strip_prefix(':') {
            let value_end = value_part.find([',', '}']).unwrap_or(value_part.len());
            if is_nullish_expr(&value_part[..value_end]) {
                return Binding::Nullish;
            }
            binding = Binding::Present;
            continue;
        }

        // 2. Solid/NSH JSX getter binding: `get prop() { ... }`
        if preceded_by_get_keyword(payload, key_start)
            && let Some(after_open) = trimmed_after.strip_prefix('(')
            && let Some(after_close) = after_open.trim_start().strip_prefix(')')
            && let Some(after_brace) = after_close.trim_start().strip_prefix('{')
            && let Some(body_end) = after_brace.find('}')
        {
            if is_nullish_return_body(&after_brace[..body_end]) {
                return Binding::Nullish;
            }
            binding = Binding::Present;
            continue;
        }

        // 3. ES6 object shorthand property: `{ renderBackup, ... }`
        if key_start == start
            && payload[..key_start]
                .trim_end()
                .as_bytes()
                .last()
                .is_some_and(|b| matches!(b, b'{' | b','))
            && trimmed_after
                .as_bytes()
                .first()
                .is_some_and(|b| matches!(b, b',' | b'}'))
        {
            binding = Binding::Present;
        }
    }

    binding
}

/// Check the bundle's identity and required typed renderer slots against the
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
        for &(prop, marker) in REQUIRED_LIBRARY_RENDERERS
            .iter()
            .chain(REQUIRED_SCREENS_ONLY_RENDERERS.iter())
            .chain(REQUIRED_DESKTOP_ONLY_RENDERERS.iter())
        {
            if renderer_binding(&payload, prop) != Binding::Present
                || !has_quoted_literal(&payload, marker)
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "desktop screens bundle {} is missing required typed renderer {prop:?} ({marker:?})",
                        input.display(),
                    ),
                ));
            }
        }
        for &stale in STALE_LIBRARY_SLOT_PROPS {
            if renderer_binding(&payload, stale) != Binding::Missing {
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
        for &(prop, marker) in REQUIRED_SCREENS_ONLY_RENDERERS
            .iter()
            .chain(REQUIRED_DESKTOP_ONLY_RENDERERS.iter())
        {
            if has_identifier(&payload, prop) || has_quoted_literal(&payload, marker) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "desktop Settings-only bundle {} must not contain screens renderer {prop:?} ({marker:?})",
                        input.display(),
                    ),
                ));
            }
        }
    }
    // Do not reopen the input after verification: a builder may replace it.
    fs::write(output, payload)
}
