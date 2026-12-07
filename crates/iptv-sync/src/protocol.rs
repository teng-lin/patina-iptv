//! Length-prefixed wire protocol exchanged over Iroh QUIC streams.

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::SyncError;
use crate::model::{SyncMergeSummary, SyncScope, SyncState};

/// Iroh ALPN protocol identifier for Patina device sync v1.
pub const SYNC_ALPN: &[u8] = b"patina/sync/1";

/// Wire protocol version.
pub const WIRE_VERSION: u32 = 1;

/// Upper bound for control/handshake frames (`Hello`, `HelloAck`, `Done`) — 16 KiB.
/// Keeps unauthenticated peers from forcing large allocations before auth.
pub const MAX_CONTROL_FRAME_BYTES: usize = 16 * 1024;

/// Hard upper bound for an authenticated state payload frame (16 MiB).
pub const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// How the connecting device proves it is allowed to sync.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthProof {
    /// One-time 32-byte token from the host's [`crate::SyncTicket`].
    PairingToken([u8; 32]),
    /// Previously paired peer (verified by Iroh mutual TLS `EndpointId`).
    PairedPeer,
}

impl Drop for AuthProof {
    fn drop(&mut self) {
        if let Self::PairingToken(token) = self {
            token.zeroize();
        }
    }
}

/// Messages exchanged on a single bidirectional QUIC sync stream.
#[derive(Clone, Serialize, Deserialize)]
pub enum WireMessage {
    Hello {
        version: u32,
        device_name: String,
        scope: SyncScope,
        auth: AuthProof,
    },
    HelloAck {
        accepted: bool,
        device_name: String,
        effective_scope: SyncScope,
        #[serde(default)]
        error: Option<String>,
    },
    StatePayload {
        state: SyncState,
    },
    Done {
        summary: SyncMergeSummary,
    },
}

/// Encodes a [`WireMessage`] with a 4-byte big-endian length prefix.
pub fn encode_frame(msg: &WireMessage) -> Result<Zeroizing<Vec<u8>>, SyncError> {
    let payload = Zeroizing::new(
        serde_json::to_vec(msg)
            .map_err(|_| SyncError::Protocol("could not serialize sync message"))?,
    );
    if payload.len() > MAX_FRAME_BYTES {
        return Err(SyncError::Protocol("sync payload exceeds size limit"));
    }
    let len = u32::try_from(payload.len())
        .map_err(|_| SyncError::Protocol("sync payload exceeds size limit"))?;
    let mut frame = Zeroizing::new(Vec::with_capacity(4 + payload.len()));
    frame.extend_from_slice(&len.to_be_bytes());
    frame.extend_from_slice(payload.as_slice());
    Ok(frame)
}

/// Decodes a JSON payload body into a [`WireMessage`].
pub fn decode_body(body: &[u8]) -> Result<WireMessage, SyncError> {
    if body.len() > MAX_FRAME_BYTES {
        return Err(SyncError::Protocol(
            "incoming sync message exceeds size limit",
        ));
    }
    serde_json::from_slice(body)
        .map_err(|_| SyncError::Protocol("incoming sync message is malformed"))
}
