use std::borrow::Cow;
use std::fmt;
use std::net::IpAddr;

use hickory_proto::op::ResponseCode;

/// A parsed nameserver URL in one of the supported transport forms.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum NameServerUrl {
    /// The recursive servers supplied by the operating system or embedding host.
    System,
    Udp {
        addr: HostOrIp,
        port: u16,
    },
    Tcp {
        addr: HostOrIp,
        port: u16,
    },
    Tls {
        addr: HostOrIp,
        port: u16,
        sni: String,
    },
    Https {
        addr: HostOrIp,
        port: u16,
        path: String,
        sni: String,
        /// HTTP/3 policy for this entry: mihomo `prefer-h3` (global) and the
        /// per-entry `?h3=` parameter both land here.
        h3: H3Policy,
    },
    /// DNS over QUIC (RFC 9250) — `quic://host[:port][#sni]`.
    Quic {
        addr: HostOrIp,
        port: u16,
        sni: String,
    },
    RCode {
        code: ResponseCode,
        label: String,
    },
}

/// How a `https://` nameserver uses HTTP/3.
///
/// mihomo spells this two ways: the global `dns.prefer-h3` flag ("allow HTTP/3
/// alongside HTTP/2 and HTTP/1.1") and the per-entry `&h3=true` parameter
/// ("HTTP/3 only"). meow-rs keeps both meanings apart, and adds the explicit
/// `?h3=prefer` spelling so a config can opt one entry into the preference
/// without the global flag:
///
/// | YAML | policy |
/// | --- | --- |
/// | (nothing) | [`H3Policy::Off`] |
/// | `dns.prefer-h3: true` | [`H3Policy::Prefer`] on every `https://` entry |
/// | `?h3=prefer` | [`H3Policy::Prefer`] on that entry |
/// | `?h3=true` (mihomo spelling) | [`H3Policy::Force`], like mihomo |
///
/// `?h3=false` turns the entry back off, overriding `dns.prefer-h3`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum H3Policy {
    /// Never attempt HTTP/3 (the default).
    #[default]
    Off,
    /// Try HTTP/3 first and fall back to HTTP/2 / HTTP/1.1 when the QUIC
    /// exchange fails. This is what mihomo's `prefer-h3` asks for.
    Prefer,
    /// HTTP/3 only, no fallback — mihomo's per-entry `&h3=true`.
    Force,
}

impl H3Policy {
    pub fn is_enabled(self) -> bool {
        !matches!(self, Self::Off)
    }
}

/// Either a resolved IP address or a hostname that requires bootstrap resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostOrIp {
    Ip(IpAddr),
    Host(String),
}

impl fmt::Display for HostOrIp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HostOrIp::Ip(ip) => write!(f, "{ip}"),
            HostOrIp::Host(h) => write!(f, "{h}"),
        }
    }
}

impl fmt::Display for NameServerUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NameServerUrl::System => f.write_str("system"),
            NameServerUrl::Udp { addr, port } => write!(f, "udp://{addr}:{port}"),
            NameServerUrl::Tcp { addr, port } => write!(f, "tcp://{addr}:{port}"),
            NameServerUrl::Tls { addr, port, sni } => write!(f, "tls://{addr}:{port}#{sni}"),
            NameServerUrl::Https {
                addr,
                port,
                path,
                sni,
                h3,
            } => {
                let param = match h3 {
                    H3Policy::Off => "",
                    H3Policy::Prefer => "h3=prefer",
                    H3Policy::Force => "h3=true",
                };
                if param.is_empty() {
                    write!(f, "https://{addr}:{port}{path}#{sni}")
                } else {
                    let separator = h3_parameter_separator(path);
                    write!(f, "https://{addr}:{port}{path}{separator}{param}#{sni}")
                }
            }
            NameServerUrl::Quic { addr, port, sni } => write!(f, "quic://{addr}:{port}#{sni}"),
            NameServerUrl::RCode { label, .. } => write!(f, "rcode://{label}"),
        }
    }
}

/// A nameserver entry — a [`NameServerUrl`] plus an optional proxy tag
/// telling the resolver to tunnel queries through the named proxy.
///
/// See [ADR-0012](../../../../docs/adr/0012-dns-via-proxy.md) for the
/// design (issue #67 phase 2). Plain `Udp` / `Tcp` forms take the proxy
/// name in the `#PROXY` fragment; `Tls` / `Https` forms already use `#`
/// for SNI, so they take it in the `?proxy=NAME` parameter section
/// instead. Both spellings land in this same `proxy` slot.
///
/// `?` parameter-section rule [canonical — every doc/test must state it
/// the same way]:
///
/// **A `?` parameter section is only legal on `tls://` / `https://`
/// entries. Using the entry's *last* `?` as the boundary: when any
/// `&`-separated segment of the tail is a `proxy=` key, that `?` section
/// is a parameter section — an `&`-separated `k=v` list whose only
/// currently-legal key is `proxy`. Key detection trims whitespace around
/// the key and is ASCII case-insensitive, so `? proxy=P`, `?proxy =P`
/// and `?Proxy=P` also mark a parameter section — then fail validation
/// as non-canonical spellings rather than riding inside the request
/// path. The `proxy` value is trimmed like the `#PROXY` slot and must
/// then be non-empty and contain no `#`/`?`/`&`; any other key is a hard
/// [`NameServerParseError::InvalidParams`], so `?a=b&proxy=P` errors
/// rather than silently dropping the proxy tag. When no `&`-separated
/// segment is a `proxy=` key, the `?` section is not a parameter section
/// and stays in the URL (path) verbatim — whitespace *inside* a key
/// (`?p roxy=P`) and percent-spellings (`?%20proxy=`) stay path
/// material — and if any earlier `?` section still carries a `proxy=`
/// key (the `?proxy=P?x=1` double-`?` typo), parse fails: a stranded
/// `proxy=` key would travel inside the request path and leak the proxy
/// name to the upstream. A path that legitimately needs the key
/// percent-spells it (`?%70roxy=`).**
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameServerEntry {
    pub url: NameServerUrl,
    pub proxy: Option<String>,
}

impl NameServerEntry {
    pub fn plain(url: NameServerUrl) -> Self {
        Self { url, proxy: None }
    }

    /// Parse a nameserver string, returning the parsed `NameServerUrl` plus
    /// the optional proxy name carried by a plain-form `#PROXY` fragment or
    /// an encrypted-form `?proxy=NAME` parameter section. The latter decodes
    /// percent escapes once; encode a literal percent as `%25`. Parameter keys,
    /// the DoH request path and plain-form fragments are not decoded here.
    pub fn parse(s: &str) -> Result<Self, NameServerParseError> {
        let s = s.trim();
        if s.is_empty() {
            return Err(NameServerParseError::EmptyInput);
        }

        // Only encrypted entries (`tls://`, `https://`, `quic://`) may carry
        // a `?` parameter section; strip it here so the `#` fragment dispatch
        // below — and `NameServerUrl::parse`'s hostname/path consumption —
        // sees the remainder untouched. On plain forms any `?` at all is a
        // config bug (previously it was silently swallowed into the
        // hostname).
        let is_encrypted_form =
            s.starts_with("tls://") || s.starts_with("https://") || s.starts_with("quic://");
        let mut head: Cow<'_, str> = Cow::Borrowed(s);
        let mut query_proxy: Option<String> = None;
        let mut query_h3: Option<H3Policy> = None;
        if is_encrypted_form {
            if let Some(qidx) = s.rfind('?') {
                // mihomo writes parameters into the `#` fragment, meow-rs
                // writes them into a `?` section — a URL can therefore carry
                // its SNI *after* the parameters (`?h3=true#dns.google`).
                // Split the fragment off the section before validating keys,
                // then re-attach it ahead of the `?` so the fragment rules
                // below see it as SNI.
                let after = &s[qidx + 1..];
                let (tail, trailing_frag) = match after.find('#') {
                    Some(idx) => (&after[..idx], Some(&after[idx..])),
                    None => (after, None),
                };
                // The tail is a parameter section when ANY `&`-separated
                // segment is a known parameter key — `?a=b&proxy=P` must
                // hard-error on the unknown `a` key below, not silently
                // lose the proxy tag inside the path (r15 review I1). The
                // shared key predicate trims whitespace and is ASCII
                // case-insensitive, so `? proxy=P` / `?Proxy=P` mark the
                // section too — and then fail validation below as
                // non-canonical spellings.
                if tail.split('&').any(is_param_key_segment) {
                    // The tail is a parameter section: an `&`-separated
                    // `k=v` list of `proxy` and `h3`.
                    let mut proxy_value: Option<&str> = None;
                    for kv in tail.split('&') {
                        let (key, val) = kv.split_once('=').unwrap_or((kv, ""));
                        if key.eq_ignore_ascii_case("proxy") {
                            // Case-variant keys reached this section through
                            // the case-insensitive detection above — name the
                            // canonical spelling instead of reporting `Proxy`
                            // as just another unknown key.
                            if key != "proxy" {
                                return Err(NameServerParseError::InvalidParams(format!(
                                    "nameserver parameter '{key}' must be spelled \
                                     lowercase 'proxy' in '{s}'"
                                )));
                            }
                            if proxy_value.is_some() {
                                return Err(NameServerParseError::InvalidParams(format!(
                                    "duplicate 'proxy' parameter in '{s}'"
                                )));
                            }
                            // Same trim as the `#PROXY` slot below:
                            // `?proxy= P` means the proxy named `P`.
                            let val = val.trim();
                            if val.is_empty() || val.contains('#') {
                                return Err(NameServerParseError::InvalidParams(format!(
                                    "invalid proxy name '{val}' in '{s}'"
                                )));
                            }
                            proxy_value = Some(val);
                            continue;
                        }
                        if key.eq_ignore_ascii_case("h3") {
                            if key != "h3" {
                                return Err(NameServerParseError::InvalidParams(format!(
                                    "nameserver parameter '{key}' must be spelled \
                                     lowercase 'h3' in '{s}'"
                                )));
                            }
                            if !s.starts_with("https://") {
                                return Err(NameServerParseError::InvalidParams(format!(
                                    "'h3' is only valid on https:// nameserver entries \
                                     (it selects HTTP/3 for DoH), got '{s}'"
                                )));
                            }
                            if query_h3.is_some() {
                                return Err(NameServerParseError::InvalidParams(format!(
                                    "duplicate 'h3' parameter in '{s}'"
                                )));
                            }
                            query_h3 = Some(match val.trim() {
                                // mihomo spells the per-entry form `&h3=true`
                                // and means "HTTP/3 only".
                                "true" => H3Policy::Force,
                                "false" => H3Policy::Off,
                                // meow-rs addition: prefer without forcing, so
                                // one entry can opt into the global behaviour.
                                "prefer" => H3Policy::Prefer,
                                other => {
                                    return Err(NameServerParseError::InvalidParams(format!(
                                        "invalid 'h3' value '{other}' in '{s}' (expected \
                                         'true', 'false' or 'prefer')"
                                    )));
                                }
                            });
                            continue;
                        }
                        // Whitespace-padded known keys marked this a parameter
                        // section above; give the key its own hint — the
                        // generic arm would print `' proxy'` with the defect
                        // invisible.
                        if key.trim().eq_ignore_ascii_case("proxy")
                            || key.trim().eq_ignore_ascii_case("h3")
                        {
                            return Err(NameServerParseError::InvalidParams(format!(
                                "whitespace is not allowed in the '{key}' parameter \
                                 name in '{s}' — spell it exactly '{stripped}'",
                                stripped = key.trim()
                            )));
                        }
                        return Err(NameServerParseError::InvalidParams(format!(
                            "unknown nameserver parameter '{key}' in '{s}' \
                             (only 'proxy' and 'h3' are supported)"
                        )));
                    }
                    query_proxy = proxy_value.map(decode_proxy_name).transpose()?;
                    head = match trailing_frag {
                        Some(frag) => Cow::Owned(format!("{}{frag}", &s[..qidx])),
                        None => Cow::Borrowed(&s[..qidx]),
                    };
                }
            }
            // Every `?` section still standing (post-strip on either
            // branch — `head` is final here) must be parameter-key-free: a
            // `proxy=` key stranded in an earlier `?` section — the
            // `?proxy=P?x=1` double-`?` typo, or `?proxy=A?proxy=B`
            // where the last `?` still tagged — would travel inside the
            // request path and leak the proxy name to the upstream.
            // Key-level per `?`-section, `skip(1)` so `&` inside the
            // path (`/p&proxy=P?x=1`) stays path material.
            if head
                .as_ref()
                .split('?')
                .skip(1)
                .flat_map(|sec| sec.split('&'))
                .any(is_param_key_segment)
            {
                return Err(NameServerParseError::InvalidParams(format!(
                    "the parameter section must be the last '?' section in '{s}'"
                )));
            }
            // The fragment that survives `?`-section stripping must be
            // clean SNI material: leftover `&`/`?` is the classic mihomo
            // `#sni&proxy=P` migration typo — under our `#`=SNI
            // divergence it is a garbage SNI that would only fail at
            // handshake time, so refuse it at parse time instead.
            if let Some(hidx) = head.as_ref().find('#') {
                let frag = &head.as_ref()[hidx + 1..];
                if frag.contains('&') || frag.contains('?') {
                    return Err(NameServerParseError::InvalidParams(format!(
                        "invalid SNI fragment '#{frag}' in '{s}'"
                    )));
                }
                // A DNS name never contains '=', so a fragment that does is
                // the mihomo spelling of a per-entry parameter (`#h3=true`).
                // `#` is SNI in meow-rs: say so instead of failing the TLS
                // handshake on a nonsense server name later.
                if frag.contains('=') {
                    return Err(NameServerParseError::InvalidParams(format!(
                        "invalid SNI fragment '#{frag}' in '{s}' — '#' is SNI on \
                         tls://, https:// and quic:// entries; parameters go in the \
                         '?' section (e.g. '?h3=true')"
                    )));
                }
                // `#P?proxy=Q` would be read by a mihomo migrant as a
                // second proxy tag; in meow-rs `#` is SNI, so the pair is
                // unresolvable — a bare fragment (no `.`, proxy-name
                // shaped) next to an explicit `?proxy=` is refused loudly.
                // `#dns.google?proxy=P` is the intended SNI+proxy form.
                if query_proxy.is_some() && !frag.contains('.') {
                    return Err(NameServerParseError::InvalidParams(format!(
                        "'#{frag}' next to '?proxy=' is ambiguous — '#' on a \
                         tls:///https:// entry is SNI in meow-rs, so a bare \
                         fragment reads as a second proxy tag (a config bug). \
                         Use a dotted SNI, e.g. '#dns.google?proxy=NAME'"
                    )));
                }
            }
        } else if s.contains('?') {
            return Err(NameServerParseError::InvalidParams(format!(
                "'?' parameters are only valid on tls:// / https:// / quic:// \
                 nameserver entries, got '{s}'"
            )));
        }

        // Only plain forms (no scheme, `udp://`, `tcp://`) treat the `#`
        // fragment as a proxy name. For `tls://` / `https://` the
        // fragment is SNI — leave it intact and let NameServerUrl::parse
        // consume it normally.
        if !is_encrypted_form {
            if let Some(idx) = head.as_ref().find('#') {
                let proxy = head.as_ref()[idx + 1..].trim();
                if proxy.is_empty() {
                    return Err(NameServerParseError::InvalidHost(s.to_string()));
                }
                let url = NameServerUrl::parse(&head.as_ref()[..idx])?;
                if url == NameServerUrl::System {
                    return Err(NameServerParseError::InvalidParams(
                        "system nameservers use the system network and cannot be proxy-tagged"
                            .into(),
                    ));
                }
                return Ok(Self {
                    url,
                    proxy: Some(proxy.to_string()),
                });
            }
        }
        let url = NameServerUrl::parse(head.as_ref())?;
        // `?h3=` only reaches here on `https://` (validated above); apply it
        // to the parsed entry. `None` leaves the entry at `H3Policy::Off` —
        // `dns.prefer-h3` is applied later, by the config layer, so an
        // explicit `?h3=false` keeps overriding it.
        let url = match query_h3 {
            None => url,
            Some(h3) => match url {
                NameServerUrl::Https {
                    addr,
                    port,
                    path,
                    sni,
                    ..
                } => NameServerUrl::Https {
                    addr,
                    port,
                    path,
                    sni,
                    h3,
                },
                other => {
                    return Err(NameServerParseError::InvalidParams(format!(
                        "'h3' is only valid on https:// nameserver entries, got '{other}'"
                    )));
                }
            },
        };
        Ok(Self {
            url,
            proxy: query_proxy,
        })
    }
}

// Decode only an already-isolated proxy value. Decoding before splitting the
// URL would turn escaped group-name delimiters into path/SNI/parameter syntax.
// A plus is literal (these are config URLs, not HTML form submissions).
fn decode_proxy_name(encoded: &str) -> Result<String, NameServerParseError> {
    let invalid =
        || NameServerParseError::InvalidParams("invalid percent-encoded proxy name".into());
    let mut bytes = Vec::with_capacity(encoded.len());
    let mut input = encoded.bytes();
    while let Some(byte) = input.next() {
        if byte == b'%' {
            let hi = input.next().and_then(|b| (b as char).to_digit(16));
            let lo = input.next().and_then(|b| (b as char).to_digit(16));
            let (Some(hi), Some(lo)) = (hi, lo) else {
                return Err(invalid());
            };
            bytes.push((hi * 16 + lo) as u8);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes)
        .ok()
        .filter(|name| !name.trim().is_empty() && !name.chars().any(char::is_control))
        .ok_or_else(invalid)
}

impl From<NameServerUrl> for NameServerEntry {
    fn from(url: NameServerUrl) -> Self {
        Self::plain(url)
    }
}

impl NameServerUrl {
    /// Returns `Some(hostname)` if this entry needs bootstrap DNS resolution,
    /// `None` if the address is already an IP literal.
    pub fn needs_bootstrap(&self) -> Option<&str> {
        let addr = match self {
            NameServerUrl::Udp { addr, .. }
            | NameServerUrl::Tcp { addr, .. }
            | NameServerUrl::Tls { addr, .. }
            | NameServerUrl::Https { addr, .. }
            | NameServerUrl::Quic { addr, .. } => addr,
            NameServerUrl::System | NameServerUrl::RCode { .. } => return None,
        };
        match addr {
            HostOrIp::Host(h) => Some(h.as_str()),
            HostOrIp::Ip(_) => None,
        }
    }

    /// Replace the host/IP address slot with a resolved IP literal, preserving
    /// scheme, port, SNI, path, and H3 policy. `System` and `RCode` are
    /// returned unchanged.
    pub fn with_ip(self, ip: IpAddr) -> Self {
        match self {
            NameServerUrl::Udp { port, .. } => NameServerUrl::Udp {
                addr: HostOrIp::Ip(ip),
                port,
            },
            NameServerUrl::Tcp { port, .. } => NameServerUrl::Tcp {
                addr: HostOrIp::Ip(ip),
                port,
            },
            NameServerUrl::Tls { port, sni, .. } => NameServerUrl::Tls {
                addr: HostOrIp::Ip(ip),
                port,
                sni,
            },
            NameServerUrl::Https {
                port,
                path,
                sni,
                h3,
                ..
            } => NameServerUrl::Https {
                addr: HostOrIp::Ip(ip),
                port,
                path,
                sni,
                h3,
            },
            NameServerUrl::Quic { port, sni, .. } => NameServerUrl::Quic {
                addr: HostOrIp::Ip(ip),
                port,
                sni,
            },
            other @ (NameServerUrl::System | NameServerUrl::RCode { .. }) => other,
        }
    }

    /// Returns true if this is a plain (non-encrypted) nameserver.
    pub fn is_plain(&self) -> bool {
        matches!(
            self,
            NameServerUrl::System
                | NameServerUrl::Udp { .. }
                | NameServerUrl::Tcp { .. }
                | NameServerUrl::RCode { .. }
        )
    }

    /// Parse a nameserver string into a `NameServerUrl`.
    ///
    /// Accepted forms:
    /// - `system` / `system://` / `dhcp://system` — system DNS
    /// - `8.8.8.8` / `8.8.8.8:53`  — plain UDP
    /// - `dns.google` / `dns.google:53`  — plain UDP with hostname
    /// - `udp://host[:port]`
    /// - `tcp://host[:port]`
    /// - `tls://host[:port][#sni]`
    /// - `https://host[:port][/path][#sni]`
    /// - `quic://host[:port][#sni]`
    pub fn parse(s: &str) -> Result<Self, NameServerParseError> {
        let s = s.trim();
        if s.is_empty() {
            return Err(NameServerParseError::EmptyInput);
        }

        // Split off #fragment before any URL parsing — the fragment is NOT a
        // standard URL anchor in this context; it carries the SNI override.
        let (s_no_frag, fragment) = match s.find('#') {
            Some(idx) => (&s[..idx], Some(&s[idx + 1..])),
            None => (s, None),
        };

        if matches!(s_no_frag, "system" | "system://" | "dhcp://system") {
            return match fragment {
                None => Ok(Self::System),
                Some(_) => Err(NameServerParseError::InvalidParams(
                    "system nameservers do not accept a fragment".into(),
                )),
            };
        }
        if s_no_frag.starts_with("system://") {
            return Err(NameServerParseError::InvalidParams(
                "system:// has no server address".into(),
            ));
        }

        // Dispatch on scheme
        if let Some(rest) = s_no_frag.strip_prefix("tls://") {
            return Self::parse_tls(rest, fragment);
        }
        if let Some(rest) = s_no_frag.strip_prefix("https://") {
            return Self::parse_https(rest, fragment);
        }
        if let Some(rest) = s_no_frag.strip_prefix("udp://") {
            let (addr, port) = parse_host_port(rest, 53)?;
            return Ok(NameServerUrl::Udp { addr, port });
        }
        if let Some(rest) = s_no_frag.strip_prefix("tcp://") {
            let (addr, port) = parse_host_port(rest, 53)?;
            return Ok(NameServerUrl::Tcp { addr, port });
        }
        if let Some(rest) = s_no_frag.strip_prefix("quic://") {
            return Self::parse_quic(rest, fragment);
        }
        if let Some(rest) = s_no_frag.strip_prefix("rcode://") {
            return parse_rcode(rest);
        }
        // Any other explicit scheme → unsupported
        if let Some(colon) = s_no_frag.find("://") {
            let scheme = &s_no_frag[..colon];
            // Make sure it's actually a scheme (letters only, reasonable length)
            if scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.')
                && colon <= 20
            {
                return Err(NameServerParseError::UnsupportedScheme(scheme.to_string()));
            }
        }

        // No scheme — bare IP or hostname, defaults to UDP port 53
        let (addr, port) = parse_host_port(s_no_frag, 53)?;
        Ok(NameServerUrl::Udp { addr, port })
    }

    #[cfg(feature = "encrypted")]
    fn parse_tls(rest: &str, fragment: Option<&str>) -> Result<Self, NameServerParseError> {
        let (addr, port) = parse_host_port(rest, 853)?;
        let sni = match fragment {
            Some(f) if !f.is_empty() => f.to_string(),
            // Default SNI = the host string (IP or hostname)
            _ => addr.to_string(),
        };
        Ok(NameServerUrl::Tls { addr, port, sni })
    }

    #[cfg(not(feature = "encrypted"))]
    fn parse_tls(_rest: &str, _fragment: Option<&str>) -> Result<Self, NameServerParseError> {
        Err(NameServerParseError::EncryptedFeatureDisabled)
    }

    #[cfg(feature = "encrypted")]
    fn parse_https(rest: &str, fragment: Option<&str>) -> Result<Self, NameServerParseError> {
        // Split path off the host[:port] portion. Path starts at first '/' after host.
        let (hostport, path) = match rest.find('/') {
            Some(idx) => (&rest[..idx], rest[idx..].to_string()),
            None => (rest, "/dns-query".to_string()),
        };
        // Ensure path starts with /
        let path = if path.is_empty() {
            "/dns-query".to_string()
        } else {
            path
        };

        let (addr, port) = parse_host_port(hostport, 443)?;
        let sni = match fragment {
            Some(f) if !f.is_empty() => f.to_string(),
            _ => addr.to_string(),
        };
        Ok(NameServerUrl::Https {
            addr,
            port,
            path,
            sni,
            // `?h3=` / `dns.prefer-h3` are applied by `NameServerEntry::parse`
            // and the config layer; a bare `https://` entry is HTTP/2 / HTTP/1.1 DoH.
            h3: H3Policy::Off,
        })
    }

    #[cfg(not(feature = "encrypted"))]
    fn parse_https(_rest: &str, _fragment: Option<&str>) -> Result<Self, NameServerParseError> {
        Err(NameServerParseError::EncryptedFeatureDisabled)
    }

    #[cfg(feature = "quic-dns")]
    fn parse_quic(rest: &str, fragment: Option<&str>) -> Result<Self, NameServerParseError> {
        // RFC 9250 does not fix a port; 853 is the DoQ default the ecosystem
        // uses (and mihomo's `quic://` default).
        let (addr, port) = parse_host_port(rest, 853)?;
        let sni = match fragment {
            Some(f) if !f.is_empty() => f.to_string(),
            _ => addr.to_string(),
        };
        Ok(NameServerUrl::Quic { addr, port, sni })
    }

    #[cfg(not(feature = "quic-dns"))]
    fn parse_quic(_rest: &str, _fragment: Option<&str>) -> Result<Self, NameServerParseError> {
        Err(NameServerParseError::QuicNotSupported)
    }
}

/// Which separator appends an `h3=` parameter to `path` without changing what
/// the path means.
///
/// The parser reads the entry's **last** `?` section as the parameter section,
/// and only when one of its segments is a known key. So a DoH path that
/// already carries a query string (`/dns-query?x=1`) needs a *new* `?`
/// section — `&` would fold `x=1` into the parameter list, where it is an
/// unknown key and a hard parse error.
pub(crate) fn h3_parameter_separator(path: &str) -> &'static str {
    match path.rsplit_once('?').map(|(_, tail)| tail) {
        Some(tail) if tail.split('&').any(is_param_key_segment) => "&",
        _ => "?",
    }
}

/// A `k=v` segment names a *known* nameserver parameter when its key trims to
/// `proxy` or `h3` in any ASCII case. Used to decide whether the `?` tail is a
/// parameter section at all; validation of the exact spelling happens after
/// the decision (so `? proxy=P` is reported as a padded `proxy` key rather
/// than as an unknown one).
fn is_param_key_segment(kv: &str) -> bool {
    kv.split_once('=')
        .is_some_and(|(k, _)| is_param_name(k.trim()))
}

fn is_param_name(key: &str) -> bool {
    key.eq_ignore_ascii_case("proxy") || key.eq_ignore_ascii_case("h3")
}

fn parse_rcode(s: &str) -> Result<NameServerUrl, NameServerParseError> {
    let label = s.trim();
    let code = match label {
        "success" => ResponseCode::NoError,
        "format_error" => ResponseCode::FormErr,
        "server_failure" => ResponseCode::ServFail,
        "name_error" => ResponseCode::NXDomain,
        "not_implemented" => ResponseCode::NotImp,
        "refused" => ResponseCode::Refused,
        _ => return Err(NameServerParseError::UnsupportedRCode(label.to_string())),
    };
    Ok(NameServerUrl::RCode {
        code,
        label: label.to_string(),
    })
}

/// Parse `host:port` or `[ipv6]:port` or bare `host`, returning `(HostOrIp, port)`.
/// `default_port` is used when no port is present.
fn parse_host_port(s: &str, default_port: u16) -> Result<(HostOrIp, u16), NameServerParseError> {
    // IPv6 bracketed form: [::1]:853 or [::1]
    if s.starts_with('[') {
        let close = s
            .find(']')
            .ok_or_else(|| NameServerParseError::InvalidHost(s.to_string()))?;
        let ipv6_str = &s[1..close];
        let ip: IpAddr = ipv6_str
            .parse()
            .map_err(|_| NameServerParseError::InvalidHost(s.to_string()))?;
        let port = if close + 1 < s.len() {
            let port_str = s[close + 1..]
                .strip_prefix(':')
                .ok_or_else(|| NameServerParseError::InvalidHost(s.to_string()))?;
            parse_port(port_str)?
        } else {
            default_port
        };
        return Ok((HostOrIp::Ip(ip), port));
    }

    if let Ok(ip) = s.parse::<IpAddr>() {
        return Ok((HostOrIp::Ip(ip), default_port));
    }

    if let Some(idx) = s.rfind(':') {
        let maybe_port = &s[idx + 1..];
        if maybe_port.chars().all(|c| c.is_ascii_digit()) {
            let port = parse_port(maybe_port)?;
            let host_str = &s[..idx];
            let addr = parse_host_or_ip(host_str)?;
            return Ok((addr, port));
        }
    }

    // No port — use default
    let addr = parse_host_or_ip(s)?;
    Ok((addr, default_port))
}

fn parse_host_or_ip(s: &str) -> Result<HostOrIp, NameServerParseError> {
    if s.is_empty() {
        return Err(NameServerParseError::InvalidHost(s.to_string()));
    }
    if let Ok(ip) = s.parse::<IpAddr>() {
        return Ok(HostOrIp::Ip(ip));
    }
    // Validate it looks like a hostname (not arbitrary junk). `?` and `&`
    // must never reach the hostname slot: a `?proxy=` tail that was not
    // stripped (e.g. `tls://h?x`, or `?x` on a scheme that does not take
    // parameters) would otherwise be swallowed into the host silently.
    if s.contains('/') || s.contains(' ') || s.contains('?') || s.contains('&') {
        return Err(NameServerParseError::InvalidHost(s.to_string()));
    }
    Ok(HostOrIp::Host(s.to_string()))
}

fn parse_port(s: &str) -> Result<u16, NameServerParseError> {
    s.parse::<u32>()
        .ok()
        .filter(|&p| p > 0 && p <= 65535)
        .map(|p| p as u16)
        .ok_or_else(|| NameServerParseError::InvalidPort(s.to_string()))
}

/// Parse error for `NameServerUrl::parse`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum NameServerParseError {
    #[error("nameserver string is empty")]
    EmptyInput,
    #[error(
        "nameserver uses the 'quic' scheme which requires the 'quic-dns' Cargo feature; rebuild with --features quic-dns (or use 'tls://' / 'https://')"
    )]
    QuicNotSupported,
    #[error("nameserver uses unsupported scheme '{0}'")]
    UnsupportedScheme(String),
    #[error("invalid host in nameserver: '{0}'")]
    InvalidHost(String),
    #[error("invalid port in nameserver: '{0}'")]
    InvalidPort(String),
    #[error(
        "encrypted DNS (tls:// / https://) requires the 'encrypted' Cargo feature to be enabled"
    )]
    EncryptedFeatureDisabled,
    #[error("unsupported rcode nameserver type '{0}'")]
    UnsupportedRCode(String),
    #[error("invalid nameserver parameters: {0}")]
    InvalidParams(String),
}
