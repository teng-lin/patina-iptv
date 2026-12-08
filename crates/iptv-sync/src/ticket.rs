//! Compact one-time code that lets two devices hand over a library.
//!
//! Either side can show it: see [`TicketPurpose`].
//!
//! The code is shown as a QR symbol and can be copied as text. It is packed
//! binary in upper-case Base32, so the whole string fits QR's alphanumeric
//! mode: about 190 characters and a symbol of 49 modules a side, which a phone
//! reads off a screen at arm's length.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use data_encoding::BASE32_NOPAD;
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

use crate::SyncError;

/// Starts every code. Upper case, and only characters of QR's alphanumeric set.
pub const TICKET_PREFIX: &str = "PATINA-SYNC:2:";

/// What every version's code starts with, to tell "another version" from
/// "not a Patina code".
const TICKET_FAMILY: &str = "PATINA-SYNC:";

/// Longest accepted code. A full ticket stays well under it.
pub const MAX_TICKET_LEN: usize = 1024;

/// Address hints a code carries. Iroh finds the rest through the relay.
pub const MAX_DIRECT_ADDRS: usize = 8;

/// Maximum length (in Unicode scalar values) of a sanitized device name.
pub const MAX_DEVICE_NAME_CHARS: usize = 64;

/// Longest device name in a code, in bytes. The full name follows once the
/// devices are connected.
const MAX_TICKET_NAME_BYTES: usize = 40;

const ENDPOINT_ID_LEN: usize = 32;

/// Length of the one-time secret in a code.
pub const TOKEN_LEN: usize = 16;

/// Strips control characters and caps a peer-supplied device name.
#[must_use]
pub fn sanitize_device_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_DEVICE_NAME_CHARS)
        .collect();
    if cleaned.is_empty() {
        "Patina device".to_owned()
    } else {
        cleaned
    }
}

/// What scanning a code does. Part of the code, so a device never sends its
/// library where its user meant to fetch one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TicketPurpose {
    /// The device showing it hands its library to the one that scans.
    Share,
    /// The device showing it wants the library of the one that scans.
    Receive,
}

/// One-time code shown by one of the two devices.
#[derive(Clone, PartialEq, Eq)]
pub struct SyncTicket {
    pub purpose: TicketPurpose,
    /// The showing device's Iroh endpoint ID (its Ed25519 public key).
    pub endpoint_id: [u8; ENDPOINT_ID_LEN],
    /// Optional home relay URL hint.
    pub relay_url: Option<String>,
    /// Address hints for an immediate connection on the same network.
    pub direct_addrs: Vec<SocketAddr>,
    /// One-time secret, checked in constant time.
    pub token: [u8; TOKEN_LEN],
    /// The showing device's name.
    pub device_name: String,
}

impl SyncTicket {
    /// Encodes this ticket for a QR symbol or the clipboard.
    #[must_use]
    pub fn encode(&self) -> String {
        let mut bytes = Zeroizing::new(Vec::with_capacity(160));
        bytes.push(match self.purpose {
            TicketPurpose::Share => 0,
            TicketPurpose::Receive => 1,
        });
        bytes.extend_from_slice(&self.endpoint_id);
        bytes.extend_from_slice(&self.token);
        // Every relay is HTTPS in practice: leave the scheme out.
        let relay = self.relay_url.as_deref().unwrap_or_default();
        let relay = relay.strip_prefix("https://").unwrap_or(relay);
        push_text(&mut bytes, if relay.len() > 255 { "" } else { relay });
        let addrs = &self.direct_addrs[..self.direct_addrs.len().min(MAX_DIRECT_ADDRS)];
        bytes.push(addrs.len() as u8);
        for addr in addrs {
            match addr.ip() {
                IpAddr::V4(ip) => {
                    bytes.push(4);
                    bytes.extend_from_slice(&ip.octets());
                }
                IpAddr::V6(ip) => {
                    bytes.push(6);
                    bytes.extend_from_slice(&ip.octets());
                }
            }
            bytes.extend_from_slice(&addr.port().to_be_bytes());
        }
        push_text(
            &mut bytes,
            prefix_within(&self.device_name, MAX_TICKET_NAME_BYTES),
        );
        format!("{TICKET_PREFIX}{}", BASE32_NOPAD.encode(&bytes))
    }

    /// Decodes and validates a code, ignoring case and line breaks a mail or
    /// chat app may have added.
    pub fn decode(input: &str) -> Result<Self, SyncError> {
        if input.len() > MAX_TICKET_LEN {
            return Err(SyncError::InvalidTicket("the code is too long"));
        }
        let text: Zeroizing<String> = Zeroizing::new(
            input
                .chars()
                .filter(|c| !c.is_whitespace())
                .map(|c| c.to_ascii_uppercase())
                .collect(),
        );
        let Some(body) = text.strip_prefix(TICKET_PREFIX) else {
            return Err(if text.starts_with(TICKET_FAMILY) {
                SyncError::Incompatible
            } else {
                SyncError::InvalidTicket("not a Patina code")
            });
        };
        let bytes = Zeroizing::new(
            BASE32_NOPAD
                .decode(body.as_bytes())
                .map_err(|_| SyncError::InvalidTicket("the code is damaged"))?,
        );
        let mut fields = Fields(&bytes);
        let ticket = fields
            .ticket()
            .filter(|_| fields.0.is_empty())
            .ok_or(SyncError::InvalidTicket("the code is incomplete"))?;
        if ticket.token == [0; TOKEN_LEN] {
            return Err(SyncError::InvalidTicket("the code has no secret"));
        }
        Ok(ticket)
    }

    /// Constant-time check of the secret another device presents.
    #[must_use]
    pub fn verify_token(&self, candidate: &[u8; TOKEN_LEN]) -> bool {
        bool::from(self.token.ct_eq(candidate))
    }
}

/// Appends `text` with its length; callers keep it within 255 bytes.
fn push_text(bytes: &mut Vec<u8>, text: &str) {
    bytes.push(text.len() as u8);
    bytes.extend_from_slice(text.as_bytes());
}

/// The longest start of `text` within `max` bytes that ends on a character.
fn prefix_within(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Reads a ticket's fields off the front of a byte slice.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }

    fn text(&mut self) -> Option<String> {
        let [len] = self.take()?;
        let (head, rest) = self.0.split_at_checked(usize::from(len))?;
        self.0 = rest;
        Some(std::str::from_utf8(head).ok()?.to_owned())
    }

    fn address(&mut self) -> Option<SocketAddr> {
        let ip = match self.take()? {
            [4] => IpAddr::V4(Ipv4Addr::from(self.take::<4>()?)),
            [6] => IpAddr::V6(Ipv6Addr::from(self.take::<16>()?)),
            _ => return None,
        };
        Some(SocketAddr::new(ip, u16::from_be_bytes(self.take()?)))
    }

    fn ticket(&mut self) -> Option<SyncTicket> {
        let purpose = match self.take()? {
            [0] => TicketPurpose::Share,
            [1] => TicketPurpose::Receive,
            _ => return None,
        };
        let endpoint_id = self.take()?;
        let token = self.take()?;
        let relay = self.text()?;
        let relay_url = match relay.split_once("://") {
            _ if relay.is_empty() => None,
            None => Some(format!("https://{relay}")),
            Some(("http", _)) => Some(relay),
            // Nothing but HTTP(S) is ever dialed.
            Some(_) => None,
        };
        let [count] = self.take()?;
        if usize::from(count) > MAX_DIRECT_ADDRS {
            return None;
        }
        let direct_addrs = (0..count)
            .map(|_| self.address())
            .collect::<Option<Vec<_>>>()?;
        let device_name = sanitize_device_name(&self.text()?);
        Some(SyncTicket {
            purpose,
            endpoint_id,
            relay_url,
            direct_addrs,
            token,
            device_name,
        })
    }
}

impl fmt::Debug for SyncTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncTicket")
            .field("purpose", &self.purpose)
            .field("relay_url", &self.relay_url)
            .field("direct_addrs_count", &self.direct_addrs.len())
            .field("token", &"<redacted>")
            .field("device_name", &self.device_name)
            .finish_non_exhaustive()
    }
}

impl Drop for SyncTicket {
    fn drop(&mut self) {
        self.token.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticket() -> SyncTicket {
        SyncTicket {
            purpose: TicketPurpose::Share,
            endpoint_id: [0x3C; 32],
            relay_url: Some("https://use1-1.relay.synthetic.invalid./".to_owned()),
            direct_addrs: vec![
                "192.0.2.10:41234".parse().unwrap(),
                "198.51.100.7:41234".parse().unwrap(),
                "[2001:db8::7]:41235".parse().unwrap(),
            ],
            token: [0xAB; TOKEN_LEN],
            device_name: "Salon 📺".to_owned(),
        }
    }

    #[test]
    fn round_trips_in_the_qr_alphanumeric_set_and_redacts_the_secret() {
        let ticket = ticket();
        let code = ticket.encode();
        assert!(code.starts_with(TICKET_PREFIX));
        assert!(
            code.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b"-:".contains(&b)),
            "{code}"
        );
        let decoded = SyncTicket::decode(&code).unwrap();
        assert_eq!(decoded, ticket);
        assert!(decoded.verify_token(&[0xAB; TOKEN_LEN]));
        assert!(!decoded.verify_token(&[0xCD; TOKEN_LEN]));
        let debug = format!("{decoded:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("171"));
    }

    #[test]
    fn a_code_keeps_its_direction() {
        let mut receive = ticket();
        receive.purpose = TicketPurpose::Receive;
        assert_ne!(receive.encode(), ticket().encode());
        let decoded = SyncTicket::decode(&receive.encode()).unwrap();
        assert_eq!(decoded.purpose, TicketPurpose::Receive);
    }

    #[test]
    fn pasted_codes_survive_lower_casing_and_line_breaks() {
        let code = ticket().encode().to_ascii_lowercase();
        let (a, b) = code.split_at(70);
        let pasted = format!("  {a}\r\n{b}\n");
        assert_eq!(SyncTicket::decode(&pasted).unwrap(), ticket());
    }

    #[test]
    fn every_truncation_is_rejected() {
        let code = ticket().encode();
        for end in 0..code.len() {
            assert!(SyncTicket::decode(&code[..end]).is_err(), "length {end}");
        }
        assert!(SyncTicket::decode(&format!("{code}AAAAAAAA")).is_err());
    }

    #[test]
    fn tells_another_version_from_other_text() {
        for other in ["patina-sync:v1:eyJ4Ijox", "PATINA-SYNC:3:ABCD"] {
            assert_eq!(SyncTicket::decode(other), Err(SyncError::Incompatible));
        }
        for text in [
            "",
            "https://example.invalid/",
            "PATINA-SYNC:2:!!!",
            &"A".repeat(5000),
        ] {
            assert!(matches!(
                SyncTicket::decode(text),
                Err(SyncError::InvalidTicket(_))
            ));
        }
    }

    #[test]
    fn untrusted_fields_are_bounded_and_cleaned() {
        let mut dirty = ticket();
        dirty.relay_url = Some("file:///etc/passwd".to_owned());
        dirty.direct_addrs = vec!["192.0.2.1:1".parse().unwrap(); 50];
        dirty.device_name = format!("TV\n\x1b[31m{}", "📺".repeat(80));
        let decoded = SyncTicket::decode(&dirty.encode()).unwrap();
        assert_eq!(decoded.relay_url, None);
        assert_eq!(decoded.direct_addrs.len(), MAX_DIRECT_ADDRS);
        assert!(decoded.device_name.starts_with("TV[31m📺"));
        assert!(decoded.device_name.len() <= MAX_TICKET_NAME_BYTES);

        let mut blank = ticket();
        blank.token = [0; TOKEN_LEN];
        assert!(SyncTicket::decode(&blank.encode()).is_err());
        blank.token = [1; TOKEN_LEN];
        blank.device_name = " \n\t ".to_owned();
        let decoded = SyncTicket::decode(&blank.encode()).unwrap();
        assert_eq!(decoded.device_name, "Patina device");
    }
}
