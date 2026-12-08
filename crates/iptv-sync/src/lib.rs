//! Accountless peer-to-peer playlist and watch-history sync for Patina IPTV.
//!
//! Portable data model, deterministic bidirectional merge, and pairing ticket
//! codec compile cleanly for `wasm32-unknown-unknown`. Enabling the `native`
//! feature adds the on-demand Iroh QUIC P2P transport.

mod merge;
mod model;
mod protocol;
pub mod qr;
mod ticket;
#[cfg(all(feature = "native", not(target_family = "wasm")))]
pub mod transport;

use std::fmt;

pub use merge::merge_states;
pub use model::{
    PairedPeer, SYNC_SCHEMA_VERSION, SyncMergeSummary, SyncScope, SyncState, SyncedChannelOverlay,
    SyncedCustomGroup, SyncedFavorite, SyncedGuideSource, SyncedSource, SyncedVodProgress,
    SyncedWatchHistory, SyncedWatchTime,
};
pub use protocol::{
    AuthProof, MAX_CONTROL_FRAME_BYTES, MAX_FRAME_BYTES, SYNC_ALPN, WIRE_VERSION, WireMessage,
    decode_body, encode_frame,
};
pub use ticket::{
    MAX_DEVICE_NAME_CHARS, MAX_DIRECT_ADDRS, MAX_TICKET_LEN, SyncTicket, TICKET_PREFIX,
    sanitize_device_name,
};

/// Errors produced by pairing ticket validation, wire framing, or Iroh transport.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncError {
    InvalidTicket(&'static str),
    Protocol(&'static str),
    Unauthorized,
    Rejected(String),
    Transport(String),
    Timeout,
    Canceled,
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTicket(msg) | Self::Protocol(msg) => f.write_str(msg),
            Self::Unauthorized => f.write_str("peer was not authorized to sync"),
            Self::Rejected(msg) | Self::Transport(msg) => f.write_str(msg),
            Self::Timeout => f.write_str("sync timed out waiting for the other device"),
            Self::Canceled => f.write_str("sync was canceled"),
        }
    }
}

impl std::error::Error for SyncError {}
