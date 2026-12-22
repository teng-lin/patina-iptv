//! Shared display formatting for guide source links and titles.
//!
//! Used by both `epg_sources_view` and the Guide Assign live port so neither
//! imports a sibling feature page.

#[cfg(feature = "mixed-screens")]
use iptv_core::add_playlist::{UrlScheme, url_origin, validate_url};
use iptv_library::GuideSource;
use iptv_library::inspection::InspectionError;
use iptv_presentation::wizard::FieldError;

use crate::kit::i18n::{tr, trf};

/// How much of a source URL may be shown in a display surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LinkDisplay {
    /// Native display: strips userinfo, masks query values, preserves host and path.
    Native,
    /// Origin-only display for mixed TSX frames: only validated `http`/`https`
    /// origin via `iptv_core::add_playlist::url_origin`; malformed or incomplete
    /// inputs fail closed to `•••`.
    #[cfg(feature = "mixed-screens")]
    OriginOnly,
}

#[cfg(feature = "mixed-screens")]
const REDACTED_LINK: &str = "•••";

/// Shared validation message for URL, port, and MAC input fields.
pub(crate) fn field_error(error: FieldError) -> &'static str {
    match error {
        FieldError::Required => tr("Fill this in"),
        FieldError::ContainsWhitespace => tr("Remove the spaces"),
        FieldError::MissingScheme => tr("Start with http:// or https://"),
        FieldError::UnsupportedScheme => tr("Only http:// and https:// links work"),
        FieldError::InvalidHost => tr("Check the server name"),
        FieldError::InvalidPort => tr("The port is a number from 1 to 65535"),
        FieldError::InvalidMac => tr("A MAC address has 12 hexadecimal digits"),
    }
}

/// Shared user-facing text for guide inspection failures.
pub(crate) fn inspection_error_text(error: InspectionError) -> &'static str {
    match error {
        InspectionError::Canceled => tr("Canceled"),
        InspectionError::Deadline => tr("The request timed out"),
        InspectionError::PermissionDenied => tr("Channel is blocked"),
        InspectionError::StaleCursor | InspectionError::StaleEvidence => {
            tr("Guide evidence changed; inspect again")
        }
        InspectionError::InvalidFeed => tr("The source is not a complete XMLTV guide"),
        InspectionError::LimitExceeded | InspectionError::Busy => {
            tr("Guide inspection limit reached")
        }
        _ => tr("Guide inspection failed"),
    }
}

/// A guide link for display: the address without user info, query values
/// hidden (accounts and tokens go there).
pub(crate) fn masked_link(link: &str) -> String {
    let (scheme, rest) = link.split_once("://").unwrap_or(("", link));
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let host = authority.rsplit('@').next().unwrap_or("");
    let (path, query) = tail.split_once('?').unwrap_or((tail, ""));
    let path = path.split('#').next().unwrap_or("");
    let mut shown = if scheme.is_empty() {
        format!("{host}{path}")
    } else {
        format!("{scheme}://{host}{path}")
    };
    if !query.is_empty() {
        let query = query.split('#').next().unwrap_or("");
        let keys: Vec<String> = query
            .split('&')
            .filter(|p| !p.is_empty())
            .map(|p| match p.split_once('=') {
                Some((k, _)) => format!("{k}=•••"),
                None => "•••".to_owned(),
            })
            .collect();
        shown.push('?');
        shown.push_str(&keys.join("&"));
    }
    shown
}

/// Formats a link according to `display`.
pub(crate) fn format_link(link: &str, display: LinkDisplay) -> String {
    match display {
        LinkDisplay::Native => masked_link(link),
        #[cfg(feature = "mixed-screens")]
        LinkDisplay::OriginOnly => origin_only_link(link),
    }
}

/// A guide source's title: its name, else where it comes from formatted with `display`.
pub(crate) fn title_with(s: &GuideSource, display: LinkDisplay) -> String {
    match (&s.name, s.provider_index) {
        (Some(name), _) => name.clone(),
        (None, Some(0)) => tr("The provider's guide").to_owned(),
        (None, Some(n)) => trf(
            "The provider's guide {number}",
            &[("number", (n + 1).into())],
        ),
        (None, None) => format_link(s.url.expose(), display),
    }
}

/// A guide source's title: its name, else where it comes from.
pub(crate) fn title(s: &GuideSource) -> String {
    title_with(s, LinkDisplay::Native)
}

/// Fail-closed origin-only URL formatting for TSX projections: validates an
/// `http`/`https` URL with `iptv_core::add_playlist::validate_url`, rejects
/// backslashes, nested `://`, control characters, or malformed multi-`@`
/// authorities, and delegates origin formatting to `iptv_core::add_playlist::url_origin`.
/// Incomplete or malformed inputs fail closed to `•••` so raw fragments or
/// credentials never cross into JS.
#[cfg(feature = "mixed-screens")]
fn origin_only_link(link: &str) -> String {
    let trimmed = link.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.contains('\\')
        || trimmed.chars().any(char::is_control)
        || validate_url(trimmed, UrlScheme::Required).is_err()
    {
        return REDACTED_LINK.to_owned();
    }
    let Some((_, rest)) = trimmed.split_once("://") else {
        return REDACTED_LINK.to_owned();
    };
    if rest.contains("://") {
        return REDACTED_LINK.to_owned();
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.matches('@').count() > 1 {
        return REDACTED_LINK.to_owned();
    }
    url_origin(trimmed)
}

#[cfg(all(test, feature = "mixed-screens"))]
mod tests {
    use super::{LinkDisplay, REDACTED_LINK, format_link, masked_link};

    #[test]
    fn origin_only_link_redacts_valid_urls_and_preserves_native_masked_link() {
        assert_eq!(
            format_link(
                "https://acct:s3cr3t@provider.example.test:8443/api/pathTok77/epg.xml?token=priv99#frag",
                LinkDisplay::OriginOnly,
            ),
            "https://provider.example.test:8443/…"
        );
        assert_eq!(
            format_link(
                "https://provider.example.test/get/myuser/mypass/list.m3u",
                LinkDisplay::OriginOnly,
            ),
            "https://provider.example.test/…"
        );
        assert_eq!(
            format_link(
                "http://provider.example.test/?api_key=secret",
                LinkDisplay::OriginOnly,
            ),
            "http://provider.example.test/…"
        );
        assert_eq!(
            format_link("http://provider.example.test", LinkDisplay::OriginOnly),
            "http://provider.example.test"
        );
        assert_eq!(
            format_link("http://provider.example.test/", LinkDisplay::OriginOnly),
            "http://provider.example.test/…"
        );
        assert_eq!(
            format_link("http://[::1]:8080/secret/epg.xml", LinkDisplay::OriginOnly),
            "http://[::1]:8080/…"
        );
        assert_eq!(format_link("", LinkDisplay::OriginOnly), "");
        assert_eq!(format_link("   ", LinkDisplay::OriginOnly), "");
        // Native masked_link behavior remains unchanged.
        assert_eq!(
            masked_link("http://guide.example.test:8080/xmltv.php?username=u1&password=p1"),
            "http://guide.example.test:8080/xmltv.php?username=•••&password=•••"
        );
    }

    #[test]
    fn origin_only_link_fails_closed_on_malformed_or_incomplete_inputs() {
        let malformed = [
            // Missing scheme / bare credentials / raw userinfo
            "panel.example.test/secret/path?a=1",
            "s3cr3tTok3n",
            "acct:s3cr3t",
            "acct:12345",
            "acct:s3cr3t@provider.example.test/epg.xml",
            "acct:s3cr3t@",
            "https://acct:s3cr3t@",
            "https://acct:s3cr3t",
            "https://user:p@ss@provider.example.test/epg.xml",
            // Unexpected scheme prefixes
            "ftp://acct:s3cr3t@provider.example.test/epg.xml",
            "file:///Users/private/secret.m3u",
            "secret:tok://provider.example.test/a",
            "javascript:alert(s3cr3t)",
            "mailto:acct:s3cr3t@provider.example.test",
            "data:text/plain,s3cr3t",
            "http:/provider.example.test/secret",
            // Nested ://
            "https://secret://provider.example.test/a",
            "https://acct:s3cr3t@http://provider.example.test/a",
            "https://provider.example.test/http://nested.example.test/secret",
            // Backslashes
            r"C:\Users\private\secret.m3u",
            r"https:\\acct:s3cr3t@provider.example.test\secret",
            r"https://provider.example.test\secret",
            r"https://acct:s3cr3t\@provider.example.test/a",
            // Incomplete / invalid host, port, whitespace, control chars
            "http://",
            "https://",
            "http://:8080/secret",
            "http://provider.example.test:99999/secret",
            "http://provider.example.test:badport/secret",
            "http://provider.example.test /secret",
            "http://[2001:db8::1/secret",
            "https://provider.example.test/\0secret",
        ];
        for raw in malformed {
            assert_eq!(
                format_link(raw, LinkDisplay::OriginOnly),
                REDACTED_LINK,
                "malformed input must fail closed: {raw:?}"
            );
        }
    }
}
