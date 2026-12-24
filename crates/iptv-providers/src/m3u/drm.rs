//! ClearKey content keys from Kodi's `inputstream.adaptive` properties.
//!
//! Three generations of the same setting are in use. The newest one an entry
//! has decides, as in Kodi:
//!
//! - `drm={"org.w3.clearkey":{"license":{"keyids":{"<id>":"<key>"}}}}`
//! - `drm_legacy=org.w3.clearkey|<id>:<key>[,<id>:<key>…]`
//! - `license_type=org.w3.clearkey` with `license_key=<id>:<key>[,…]`
//!
//! The last two also take the key list as JSON, either `{"<id>":"<key>"}` or
//! the W3C license (`{"keys":[{"kid":…,"k":…}]}`, base64url). Other DRM
//! systems and license servers yield no keys.

use iptv_core::playback::ClearKeys;
use serde_json::{Map, Value};

const PREFIX: &str = "inputstream.adaptive.";

/// The keys `properties` (of a [`crate::model::StreamLocator::Url`]) name.
pub fn clear_keys(properties: &[(String, String)]) -> ClearKeys {
    // The last line of a name wins, as a repeated header does.
    let property = |name: &str| {
        properties
            .iter()
            .rev()
            .find(|(key, _)| {
                key.get(..PREFIX.len())
                    .is_some_and(|p| p.eq_ignore_ascii_case(PREFIX))
                    && key[PREFIX.len()..].eq_ignore_ascii_case(name)
            })
            .map(|(_, value)| value.as_str())
    };
    if let Some(value) = property("drm") {
        return from_drm(value).unwrap_or_default();
    }
    if let Some(value) = property("drm_legacy") {
        let mut parts = value.split('|');
        return match (parts.next(), parts.next()) {
            (Some(system), Some(license)) if is_clear_key(system) => from_license(license),
            _ => ClearKeys::default(),
        };
    }
    match (property("license_type"), property("license_key")) {
        (Some(system), Some(license)) if is_clear_key(system) => {
            // Request fields for a license server may follow.
            from_license(license.split('|').next().unwrap_or_default())
        }
        _ => ClearKeys::default(),
    }
}

fn is_clear_key(system: &str) -> bool {
    let system = system.trim();
    system.eq_ignore_ascii_case("org.w3.clearkey") || system.eq_ignore_ascii_case("clearkey")
}

fn from_drm(value: &str) -> Option<ClearKeys> {
    let value: Value = serde_json::from_str(value).ok()?;
    let (_, config) = value.as_object()?.iter().find(|(k, _)| is_clear_key(k))?;
    Some(from_map(config.get("license")?.get("keyids")?.as_object()?))
}

fn from_license(value: &str) -> ClearKeys {
    if let Ok(Value::Object(map)) = serde_json::from_str(value) {
        return match map.get("keys").and_then(Value::as_array) {
            Some(keys) => from_jwk_set(keys),
            None => from_map(&map),
        };
    }
    let mut keys = ClearKeys::default();
    for (id, key) in value.split(',').filter_map(|pair| pair.split_once(':')) {
        keys.insert(id, key);
    }
    keys
}

fn from_map(map: &Map<String, Value>) -> ClearKeys {
    let mut keys = ClearKeys::default();
    for (id, key) in map {
        if let Some(key) = key.as_str() {
            keys.insert(id, key);
        }
    }
    keys
}

fn from_jwk_set(set: &[Value]) -> ClearKeys {
    let mut keys = ClearKeys::default();
    for jwk in set {
        let part = |name| {
            jwk.get(name)
                .and_then(Value::as_str)
                .and_then(base64url_hex)
        };
        if let (Some(id), Some(key)) = (part("kid"), part("k")) {
            keys.insert(&id, &key);
        }
    }
    keys
}

/// The hex of a short base64url value (a JWK's 16 bytes). Padding and the
/// standard alphabet are accepted too.
fn base64url_hex(value: &str) -> Option<String> {
    let value = value.trim_end_matches('=');
    if value.len() != 22 {
        return None;
    }
    let mut bits = 0_u32;
    let mut held = 0;
    let mut hex = String::with_capacity(32);
    for b in value.bytes() {
        let digit = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(digit);
        held += 6;
        while held >= 4 {
            held -= 4;
            hex.push(char::from_digit((bits >> held) & 0xf, 16)?);
        }
        bits &= (1 << held) - 1;
    }
    // 22 digits hold 132 bits: the last four are filler.
    hex.truncate(32);
    Some(hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "00112233445566778899aabbccddeeff";
    const KEY: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f0";
    const ID2: &str = "ffeeddccbbaa99887766554433221100";

    fn keys(properties: &[(&str, &str)]) -> Vec<(String, String)> {
        let properties: Vec<_> = properties
            .iter()
            .map(|(k, v)| (format!("inputstream.adaptive.{k}"), (*v).to_owned()))
            .collect();
        clear_keys(&properties)
            .iter()
            .map(|(id, key)| (id.to_owned(), key.to_owned()))
            .collect()
    }

    fn one() -> Vec<(String, String)> {
        vec![(ID.to_owned(), KEY.to_owned())]
    }

    #[test]
    fn all_three_generations_name_the_same_key() {
        let pair = format!("{ID}:{KEY}");
        let json =
            format!(r#"{{"org.w3.clearkey":{{"license":{{"keyids":{{"{ID}":"{KEY}"}}}}}}}}"#);
        assert_eq!(keys(&[("drm", &json)]), one());
        assert_eq!(
            keys(&[("drm_legacy", &format!("org.w3.clearkey|{pair}"))]),
            one()
        );
        assert_eq!(
            keys(&[(
                "drm_legacy",
                &format!("org.w3.clearkey|{pair}|User-Agent=A")
            )]),
            one(),
            "license headers follow the keys"
        );
        for system in ["org.w3.clearkey", "clearkey", "ClearKey"] {
            assert_eq!(
                keys(&[("license_type", system), ("license_key", &pair)]),
                one()
            );
        }
    }

    #[test]
    fn a_license_may_hold_several_keys_or_json() {
        let list = format!("{ID}:{KEY},{ID2}:{KEY}");
        let two = vec![one().remove(0), (ID2.to_owned(), KEY.to_owned())];
        assert_eq!(
            keys(&[("drm_legacy", &format!("org.w3.clearkey|{list}"))]),
            two
        );
        let license = |value: &str| keys(&[("license_type", "clearkey"), ("license_key", value)]);
        assert_eq!(license(&list), two);
        assert_eq!(license(&format!("{list}|User-Agent=A|R{{SSM}}|")), two);
        assert_eq!(license(&format!(r#"{{"{ID}":"{KEY}"}}"#)), one());
        // base64url of ID and KEY.
        let jwk = r#"{"keys":[{"kty":"oct","kid":"ABEiM0RVZneImaq7zN3u_w","k":"Dx4tPEtaaXiHlqW0w9Lh8A"}],"type":"temporary"}"#;
        assert_eq!(license(jwk), one());
    }

    #[test]
    fn the_newest_generation_decides() {
        let old = format!("{ID2}:{KEY}");
        let legacy = format!("org.w3.clearkey|{ID}:{KEY}");
        let license = [("license_type", "clearkey"), ("license_key", old.as_str())];
        assert_eq!(
            keys(&[license[0], license[1], ("drm_legacy", &legacy)]),
            one()
        );
        assert_eq!(keys(&[("drm", "{}"), ("drm_legacy", &legacy)]), []);
    }

    #[test]
    fn other_systems_servers_and_malformed_values_yield_no_keys() {
        let pair = format!("{ID}:{KEY}");
        assert_eq!(keys(&[]), []);
        assert_eq!(keys(&[("license_key", &pair)]), [], "no system named");
        assert_eq!(
            keys(&[
                ("license_type", "com.widevine.alpha"),
                ("license_key", &pair)
            ]),
            []
        );
        assert_eq!(
            keys(&[("drm_legacy", &format!("com.widevine.alpha|{pair}"))]),
            []
        );
        assert_eq!(keys(&[("drm_legacy", "org.w3.clearkey")]), []);
        assert_eq!(
            keys(&[(
                "drm_legacy",
                "org.w3.clearkey|https://license.example.test/"
            )]),
            []
        );
        for bad in [
            "",
            "not json",
            "[]",
            r#"{"org.w3.clearkey":{"license":{}}}"#,
        ] {
            assert_eq!(keys(&[("drm", bad)]), [], "{bad}");
        }
        let jwk = r#"{"keys":[{"kid":"short","k":"Dx4tPEtaaXiHlqW0w9Lh8A"}]}"#;
        assert_eq!(
            keys(&[("license_type", "clearkey"), ("license_key", jwk)]),
            []
        );
    }
}
