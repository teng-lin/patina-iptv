//! Compact pairing ticket encoding for QR codes and copy/paste pairing.

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};

use crate::SyncError;

/// Prefix identifying a Patina device sync pairing ticket.
pub const TICKET_PREFIX: &str = "patina-sync:v1:";

/// Maximum accepted encoded ticket length (4 KiB).
pub const MAX_TICKET_LEN: usize = 4096;

/// Maximum direct socket address hints accepted in a ticket.
pub const MAX_DIRECT_ADDRS: usize = 32;

/// Maximum length (in Unicode scalar values) of a sanitized device name.
pub const MAX_DEVICE_NAME_CHARS: usize = 64;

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

/// One-time pairing ticket displayed by the hosting device (as QR or code).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncTicket {
    /// Hosting device's Iroh `EndpointId` (string form).
    pub endpoint_id: String,
    /// Optional home relay URL hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay_url: Option<String>,
    /// Optional direct IP:port hints for immediate LAN connection.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub direct_addrs: Vec<String>,
    /// One-time 32-byte pairing secret checked in constant time.
    pub pairing_token: [u8; 32],
    /// Friendly device name shown to the connecting peer.
    pub device_name: String,
}

impl SyncTicket {
    /// Encodes this ticket into a compact, QR- and clipboard-friendly string.
    pub fn encode(&self) -> Result<String, SyncError> {
        let json = Zeroizing::new(
            serde_json::to_vec(self)
                .map_err(|_| SyncError::InvalidTicket("could not encode pairing ticket"))?,
        );
        let encoded = format!("{TICKET_PREFIX}{}", URL_SAFE_NO_PAD.encode(json.as_slice()));
        if encoded.len() > MAX_TICKET_LEN {
            return Err(SyncError::InvalidTicket(
                "pairing ticket exceeds size limit",
            ));
        }
        Ok(encoded)
    }

    /// Decodes and validates a pairing ticket string.
    pub fn decode(input: &str) -> Result<Self, SyncError> {
        let trimmed = input.trim();
        if trimmed.len() > MAX_TICKET_LEN {
            return Err(SyncError::InvalidTicket("pairing code is too long"));
        }
        let body = trimmed
            .strip_prefix(TICKET_PREFIX)
            .ok_or(SyncError::InvalidTicket(
                "pairing code must start with patina-sync:v1:",
            ))?;
        let raw = Zeroizing::new(
            URL_SAFE_NO_PAD
                .decode(body)
                .map_err(|_| SyncError::InvalidTicket("pairing code is not valid base64"))?,
        );
        let mut ticket: Self = serde_json::from_slice(raw.as_slice())
            .map_err(|_| SyncError::InvalidTicket("pairing code is malformed"))?;
        if ticket.endpoint_id.trim().is_empty() {
            return Err(SyncError::InvalidTicket("pairing code has no device ID"));
        }
        if ticket.pairing_token == [0u8; 32] {
            return Err(SyncError::InvalidTicket("pairing code has an empty token"));
        }
        if ticket.direct_addrs.len() > MAX_DIRECT_ADDRS {
            ticket.direct_addrs.truncate(MAX_DIRECT_ADDRS);
        }
        if let Some(relay) = &ticket.relay_url {
            let lower = relay.to_ascii_lowercase();
            if !(lower.starts_with("https://") || lower.starts_with("http://")) {
                ticket.relay_url = None;
            }
        }
        ticket.device_name = sanitize_device_name(&ticket.device_name);
        Ok(ticket)
    }

    /// Constant-time verification of a candidate pairing token.
    #[must_use]
    pub fn verify_token(&self, candidate: &[u8; 32]) -> bool {
        bool::from(self.pairing_token.ct_eq(candidate))
    }
}

impl fmt::Debug for SyncTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncTicket")
            .field("endpoint_id", &self.endpoint_id)
            .field("relay_url", &self.relay_url)
            .field("direct_addrs_count", &self.direct_addrs.len())
            .field("pairing_token", &"<redacted>")
            .field("device_name", &self.device_name)
            .finish()
    }
}

impl Drop for SyncTicket {
    fn drop(&mut self) {
        self.pairing_token.zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_round_trips_and_redacts_token() {
        let ticket = SyncTicket {
            endpoint_id: "synthetic-endpoint-id".to_owned(),
            relay_url: Some("https://relay.synthetic.invalid/".to_owned()),
            direct_addrs: vec!["127.0.0.1:41234".to_owned()],
            pairing_token: [0xAB; 32],
            device_name: "Living Room TV".to_owned(),
        };
        let encoded = ticket.encode().unwrap();
        assert!(encoded.starts_with(TICKET_PREFIX));
        let decoded = SyncTicket::decode(&encoded).unwrap();
        assert_eq!(decoded, ticket);
        assert!(decoded.verify_token(&[0xAB; 32]));
        assert!(!decoded.verify_token(&[0xCD; 32]));

        let dbg = format!("{decoded:?}");
        assert!(!dbg.contains("171"));
        assert!(dbg.contains("<redacted>"));
    }

    #[test]
    fn rejects_invalid_or_zero_token_tickets_and_sanitizes_fields() {
        assert!(SyncTicket::decode("not-a-ticket").is_err());
        let zero = SyncTicket {
            endpoint_id: "id".to_owned(),
            relay_url: None,
            direct_addrs: Vec::new(),
            pairing_token: [0u8; 32],
            device_name: "TV".to_owned(),
        };
        let encoded = zero.encode().unwrap();
        assert!(SyncTicket::decode(&encoded).is_err());

        let dirty = SyncTicket {
            endpoint_id: "id".to_owned(),
            relay_url: Some("file:///etc/passwd".to_owned()),
            direct_addrs: vec!["127.0.0.1:1".to_owned(); 50],
            pairing_token: [0x11; 32],
            device_name: "TV\n\x1b[31mName".to_owned(),
        };
        let decoded = SyncTicket::decode(&dirty.encode().unwrap()).unwrap();
        assert!(decoded.relay_url.is_none());
        assert_eq!(decoded.direct_addrs.len(), MAX_DIRECT_ADDRS);
        assert_eq!(decoded.device_name, "TV[31mName");
    }

    #[test]
    fn rejects_oversized_empty_id_and_bad_base64_tickets() {
        let oversized = format!("{TICKET_PREFIX}{}", "A".repeat(MAX_TICKET_LEN + 1));
        assert!(SyncTicket::decode(&oversized).is_err());
        assert!(SyncTicket::decode(&format!("{TICKET_PREFIX}!!!not-base64!!!")).is_err());

        let blank_id = SyncTicket {
            endpoint_id: "   ".to_owned(),
            relay_url: None,
            direct_addrs: Vec::new(),
            pairing_token: [0x22; 32],
            device_name: "   \n\t  ".to_owned(),
        };
        assert!(SyncTicket::decode(&blank_id.encode().unwrap()).is_err());

        let long_name = "📺".repeat(80);
        let sanitized = sanitize_device_name(&long_name);
        assert_eq!(sanitized.chars().count(), MAX_DEVICE_NAME_CHARS);
        assert_eq!(sanitize_device_name(" \r\n\t "), "Patina device");
    }
}
