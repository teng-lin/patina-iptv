//! Native Iroh 1.6 P2P QUIC transport for on-demand device pairing and sync.

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use iroh::endpoint::{RecvStream, SendStream, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayUrl, SecretKey};
use tokio::sync::Notify;
use zeroize::{Zeroize, Zeroizing};

use crate::SyncError;
use crate::merge::merge_states;
use crate::model::{PairedPeer, SyncMergeSummary, SyncScope, SyncState};
use crate::protocol::{
    AuthProof, MAX_CONTROL_FRAME_BYTES, MAX_FRAME_BYTES, SYNC_ALPN, WIRE_VERSION, WireMessage,
    decode_body, encode_frame,
};
use crate::ticket::{SyncTicket, sanitize_device_name};

/// Maximum time to wait for a relay hint during `start_hosting` before emitting
/// the ticket with whatever direct/relay addresses are already known.
const ONLINE_WAIT_TIMEOUT: Duration = Duration::from_secs(3);

/// Maximum time an unauthenticated peer gets to open the bi-stream and send `Hello`.
const PRE_AUTH_TIMEOUT: Duration = Duration::from_secs(5);

/// Persistent Ed25519 identity for this Patina device's Iroh sync endpoint.
#[derive(Clone)]
pub struct SyncIdentity {
    secret: [u8; 32],
}

impl SyncIdentity {
    /// Generates a fresh random Ed25519 sync identity.
    pub fn generate() -> Result<Self, SyncError> {
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret)
            .map_err(|_| SyncError::Transport("random generator unavailable".to_owned()))?;
        Ok(Self { secret })
    }

    /// Reconstructs an identity from 32 raw secret key bytes.
    #[must_use]
    pub const fn from_bytes(secret: [u8; 32]) -> Self {
        Self { secret }
    }

    /// Returns the raw 32-byte secret key for secure persistence.
    #[must_use]
    pub const fn to_bytes(&self) -> [u8; 32] {
        self.secret
    }

    /// Returns this device's public Iroh `EndpointId` string.
    #[must_use]
    pub fn endpoint_id(&self) -> String {
        SecretKey::from_bytes(&self.secret).public().to_string()
    }

    fn secret_key(&self) -> SecretKey {
        SecretKey::from_bytes(&self.secret)
    }
}

impl Drop for SyncIdentity {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

/// Network mode for an Iroh sync endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportMode {
    /// Full Iroh connectivity (relay + DNS discovery + direct QUIC hole-punching).
    Network,
    /// Hermetic local-only endpoint (no external relay or DNS); used in tests.
    LoopbackOnly,
}

/// Target peer to dial for a manual sync.
#[derive(Clone, Debug)]
pub enum SyncTarget {
    /// Initial pairing and sync via a host's one-time [`SyncTicket`].
    Ticket(SyncTicket),
    /// Re-sync with a previously paired peer (optionally with direct LAN hints).
    PairedPeer {
        peer: PairedPeer,
        direct_addrs: Vec<String>,
    },
}

/// Cooperative cancellation token shared across transport and commit stages.
#[derive(Clone, Default)]
pub struct SyncCancel {
    flag: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl SyncCancel {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }

    #[must_use]
    pub fn is_canceled(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }

    pub async fn cancelled(&self) {
        let notified = self.notify.notified();
        if self.is_canceled() {
            return;
        }
        notified.await;
    }
}

/// Result of a completed bidirectional sync session.
#[derive(Clone, Debug)]
pub struct SyncOutcome {
    pub merged: SyncState,
    /// Scope-filtered state contributed by the remote peer, for fresh-snapshot merge inside the apply transaction.
    pub peer_state: SyncState,
    pub summary: SyncMergeSummary,
    pub peer: PairedPeer,
    pub effective_scope: SyncScope,
}

/// Active hosting session waiting for another Patina device to connect and sync.
pub struct HostSession {
    endpoint: Endpoint,
    ticket: SyncTicket,
    local_state: SyncState,
    scope: SyncScope,
    device_name: String,
    paired_peers: BTreeSet<String>,
}

impl HostSession {
    /// Starts an on-demand Iroh sync host and builds its one-time [`SyncTicket`].
    pub async fn start(
        identity: &SyncIdentity,
        mode: TransportMode,
        local_state: SyncState,
        scope: SyncScope,
        device_name: String,
        paired_peers: BTreeSet<String>,
    ) -> Result<Self, SyncError> {
        let endpoint = bind_endpoint(identity, mode, true).await?;
        if mode == TransportMode::Network {
            let _ = tokio::time::timeout(ONLINE_WAIT_TIMEOUT, endpoint.online()).await;
        }

        let mut pairing_token = [0u8; 32];
        if getrandom::fill(&mut pairing_token).is_err() {
            endpoint.close().await;
            return Err(SyncError::Transport(
                "random generator unavailable".to_owned(),
            ));
        }
        if pairing_token == [0u8; 32] {
            pairing_token[0] = 1;
        }

        let addr = endpoint.addr();
        let relay_url = addr.relay_urls().next().map(ToString::to_string);
        let direct_addrs: Vec<String> = addr.ip_addrs().map(ToString::to_string).collect();
        let clean_name = sanitize_device_name(&device_name);

        let ticket = SyncTicket {
            endpoint_id: addr.id.to_string(),
            relay_url,
            direct_addrs,
            pairing_token,
            device_name: clean_name.clone(),
        };

        Ok(Self {
            endpoint,
            ticket,
            local_state,
            scope,
            device_name: clean_name,
            paired_peers,
        })
    }

    /// Returns the one-time pairing ticket to display as QR / copyable code.
    #[must_use]
    pub fn ticket(&self) -> &SyncTicket {
        &self.ticket
    }

    /// Waits for one authorized peer to connect, exchange state, and complete sync,
    /// always closing the underlying Iroh endpoint cleanly on completion, timeout,
    /// or cancellation.
    pub async fn wait_for_sync(
        self,
        timeout: Duration,
        cancel: SyncCancel,
    ) -> Result<SyncOutcome, SyncError> {
        let endpoint = self.endpoint;

        let result = tokio::select! {
            biased;
            () = cancel.cancelled() => Err(SyncError::Canceled),
            timed = tokio::time::timeout(timeout, async {
                loop {
                    if cancel.is_canceled() {
                        return Err(SyncError::Canceled);
                    }
                    let Some(incoming) = endpoint.accept().await else {
                        return Err(SyncError::Canceled);
                    };
                    let conn = match incoming.await {
                        Ok(conn) => conn,
                        Err(err) => {
                            log::debug!("iptv-sync: incoming QUIC handshake failed: {err}");
                            continue;
                        }
                    };
                    match handle_incoming_connection(
                        &conn,
                        &self.ticket,
                        &self.local_state,
                        self.scope,
                        &self.device_name,
                        &self.paired_peers,
                        &cancel,
                    )
                    .await
                    {
                        Ok(outcome) => return Ok(outcome),
                        Err(IncomingError::PreAuth(reason)) => {
                            log::warn!("iptv-sync: rejected pre-auth peer connection: {reason}");
                            conn.close(1u32.into(), b"unauthorized");
                            continue;
                        }
                        Err(IncomingError::PostAuth(err)) => {
                            conn.close(2u32.into(), b"sync-error");
                            return Err(err);
                        }
                    }
                }
            }) => match timed {
                Ok(inner) => inner,
                Err(_) => Err(SyncError::Timeout),
            },
        };

        endpoint.close().await;
        result
    }

    /// Cancels hosting and closes the Iroh endpoint immediately.
    pub async fn cancel(self) {
        self.endpoint.close().await;
    }
}

/// Connects to a hosting peer (by ticket or previously paired peer) and runs a
/// bidirectional sync, always closing the Iroh endpoint cleanly on return.
#[allow(clippy::too_many_arguments)]
pub async fn connect_and_sync(
    identity: &SyncIdentity,
    mode: TransportMode,
    target: SyncTarget,
    local_state: SyncState,
    scope: SyncScope,
    device_name: String,
    timeout: Duration,
    cancel: SyncCancel,
) -> Result<SyncOutcome, SyncError> {
    let (addr, auth, fallback_name, relay_hint) = build_dial_target(&target)?;
    let endpoint = bind_endpoint(identity, mode, false).await?;
    let clean_name = sanitize_device_name(&device_name);

    let result = tokio::select! {
        biased;
        () = cancel.cancelled() => Err(SyncError::Canceled),
        timed = tokio::time::timeout(timeout, async {
            let conn = endpoint
                .connect(addr, SYNC_ALPN)
                .await
                .map_err(|err| SyncError::Transport(format!("could not connect to peer: {err}")))?;

            let remote_id = conn.remote_id().to_string();
            let (mut send, mut recv) = conn
                .open_bi()
                .await
                .map_err(|err| SyncError::Transport(format!("could not open sync stream: {err}")))?;

            write_msg(
                &mut send,
                &WireMessage::Hello {
                    version: WIRE_VERSION,
                    device_name: clean_name,
                    scope,
                    auth,
                },
            )
            .await?;

            let (peer_name, host_effective_scope) =
                match read_msg(&mut recv, MAX_CONTROL_FRAME_BYTES).await? {
                    WireMessage::HelloAck {
                        accepted: true,
                        device_name,
                        effective_scope,
                        ..
                    } => (device_name, effective_scope),
                    WireMessage::HelloAck {
                        accepted: false,
                        error,
                        ..
                    } => {
                        if error.as_deref() == Some("unauthorized") {
                            return Err(SyncError::Unauthorized);
                        }
                        return Err(SyncError::Rejected(
                            error.unwrap_or_else(|| "peer rejected sync request".to_owned()),
                        ));
                    }
                    _ => return Err(SyncError::Protocol("unexpected handshake reply")),
                };

            // Never send or merge categories the local device disabled, and
            // abort immediately if cancellation arrived before transmitting state.
            let effective_scope = scope.intersect(host_effective_scope);
            if !effective_scope.any() {
                return Err(SyncError::Rejected(
                    "devices have no sync categories in common".to_owned(),
                ));
            }
            if cancel.is_canceled() {
                return Err(SyncError::Canceled);
            }

            let outbound = local_state.filtered(effective_scope);
            write_msg(&mut send, &WireMessage::StatePayload { state: outbound }).await?;

            let remote_state = match read_msg(&mut recv, MAX_FRAME_BYTES).await? {
                WireMessage::StatePayload { state } => state,
                _ => return Err(SyncError::Protocol("expected state payload from host")),
            };

            let peer_state = remote_state.filtered(effective_scope);
            let (merged, summary) = merge_states(&local_state, &peer_state, effective_scope);
            write_msg(&mut send, &WireMessage::Done { summary }).await?;
            let _ = send.finish();

            match read_msg(&mut recv, MAX_CONTROL_FRAME_BYTES).await? {
                WireMessage::Done { .. } => {}
                _ => return Err(SyncError::Protocol("expected completion ack from host")),
            }

            let sanitized_peer = sanitize_device_name(&peer_name);
            let resolved_name = if peer_name.trim().is_empty() {
                sanitize_device_name(&fallback_name)
            } else {
                sanitized_peer
            };

            Ok(SyncOutcome {
                merged,
                peer_state,
                summary,
                peer: PairedPeer {
                    endpoint_id: remote_id,
                    device_name: resolved_name,
                    relay_url: relay_hint,
                    last_synced_at: None,
                },
                effective_scope,
            })
        }) => match timed {
            Ok(inner) => inner,
            Err(_) => Err(SyncError::Timeout),
        },
    };

    endpoint.close().await;
    result
}

enum IncomingError {
    PreAuth(SyncError),
    PostAuth(SyncError),
}

async fn bind_endpoint(
    identity: &SyncIdentity,
    mode: TransportMode,
    accepting: bool,
) -> Result<Endpoint, SyncError> {
    let builder = match mode {
        TransportMode::Network => Endpoint::builder(presets::N0),
        TransportMode::LoopbackOnly => Endpoint::builder(presets::Minimal),
    };
    let mut builder = builder.secret_key(identity.secret_key());
    if accepting {
        builder = builder.alpns(vec![SYNC_ALPN.to_vec()]);
    }
    builder
        .bind()
        .await
        .map_err(|err| SyncError::Transport(format!("could not start sync endpoint: {err}")))
}

fn build_dial_target(
    target: &SyncTarget,
) -> Result<(EndpointAddr, AuthProof, String, Option<String>), SyncError> {
    match target {
        SyncTarget::Ticket(ticket) => {
            let endpoint_id = EndpointId::from_str(&ticket.endpoint_id)
                .map_err(|_| SyncError::InvalidTicket("invalid device ID in pairing code"))?;
            let mut addr = EndpointAddr::new(endpoint_id);
            let mut valid_relay = None;
            if let Some(relay_str) = &ticket.relay_url
                && let Ok(relay_url) = RelayUrl::from_str(relay_str)
            {
                valid_relay = Some(relay_url.to_string());
                addr = addr.with_relay_url(relay_url);
            }
            for raw in &ticket.direct_addrs {
                if let Ok(sock) = SocketAddr::from_str(raw) {
                    addr = addr.with_ip_addr(sock);
                }
            }
            Ok((
                addr,
                AuthProof::PairingToken(ticket.pairing_token),
                sanitize_device_name(&ticket.device_name),
                valid_relay,
            ))
        }
        SyncTarget::PairedPeer { peer, direct_addrs } => {
            let endpoint_id = EndpointId::from_str(&peer.endpoint_id)
                .map_err(|_| SyncError::InvalidTicket("invalid paired device ID"))?;
            let mut addr = EndpointAddr::new(endpoint_id);
            let mut valid_relay = None;
            if let Some(relay_str) = &peer.relay_url
                && let Ok(relay_url) = RelayUrl::from_str(relay_str)
            {
                valid_relay = Some(relay_url.to_string());
                addr = addr.with_relay_url(relay_url);
            }
            for raw in direct_addrs {
                if let Ok(sock) = SocketAddr::from_str(raw) {
                    addr = addr.with_ip_addr(sock);
                }
            }
            Ok((
                addr,
                AuthProof::PairedPeer,
                sanitize_device_name(&peer.device_name),
                valid_relay,
            ))
        }
    }
}

async fn handle_incoming_connection(
    conn: &iroh::endpoint::Connection,
    ticket: &SyncTicket,
    local_state: &SyncState,
    host_scope: SyncScope,
    host_name: &str,
    paired_peers: &BTreeSet<String>,
    cancel: &SyncCancel,
) -> Result<SyncOutcome, IncomingError> {
    let remote_id = conn.remote_id().to_string();

    // Bound pre-auth stream acceptance and Hello reading so unauthenticated
    // peers cannot stall the accept loop or force 16 MiB allocations.
    let (mut send, mut recv, peer_name, peer_scope) =
        tokio::time::timeout(PRE_AUTH_TIMEOUT, async {
            let (mut send, mut recv) = conn.accept_bi().await.map_err(|err| {
                SyncError::Transport(format!("could not accept sync stream: {err}"))
            })?;

            let (peer_name, peer_scope, auth) = match read_msg(&mut recv, MAX_CONTROL_FRAME_BYTES)
                .await?
            {
                WireMessage::Hello {
                    version,
                    device_name,
                    scope,
                    auth,
                } => {
                    if version != WIRE_VERSION {
                        let _ = write_msg(
                            &mut send,
                            &WireMessage::HelloAck {
                                accepted: false,
                                device_name: host_name.to_owned(),
                                effective_scope: SyncScope::default(),
                                error: Some("incompatible sync protocol version".to_owned()),
                            },
                        )
                        .await;
                        let _ = send.finish();
                        let _ =
                            tokio::time::timeout(Duration::from_millis(250), send.stopped()).await;
                        return Err(SyncError::Protocol("incompatible sync protocol version"));
                    }
                    (device_name, scope, auth)
                }
                _ => return Err(SyncError::Protocol("expected Hello from peer")),
            };

            let authorized = match &auth {
                AuthProof::PairingToken(candidate) => ticket.verify_token(candidate),
                AuthProof::PairedPeer => paired_peers.contains(&remote_id),
            };
            if !authorized {
                let _ = write_msg(
                    &mut send,
                    &WireMessage::HelloAck {
                        accepted: false,
                        device_name: host_name.to_owned(),
                        effective_scope: host_scope,
                        error: Some("unauthorized".to_owned()),
                    },
                )
                .await;
                let _ = send.finish();
                let _ = tokio::time::timeout(Duration::from_millis(500), send.stopped()).await;
                return Err(SyncError::Unauthorized);
            }

            Ok((send, recv, peer_name, peer_scope))
        })
        .await
        .map_err(|_| IncomingError::PreAuth(SyncError::Timeout))?
        .map_err(IncomingError::PreAuth)?;

    let effective_scope = host_scope.intersect(peer_scope);
    if !effective_scope.any() {
        let _ = write_msg(
            &mut send,
            &WireMessage::HelloAck {
                accepted: false,
                device_name: host_name.to_owned(),
                effective_scope,
                error: Some("devices have no sync categories in common".to_owned()),
            },
        )
        .await;
        let _ = send.finish();
        let _ = tokio::time::timeout(Duration::from_millis(500), send.stopped()).await;
        return Err(IncomingError::PostAuth(SyncError::Rejected(
            "devices have no sync categories in common".to_owned(),
        )));
    }

    write_msg(
        &mut send,
        &WireMessage::HelloAck {
            accepted: true,
            device_name: host_name.to_owned(),
            effective_scope,
            error: None,
        },
    )
    .await
    .map_err(IncomingError::PostAuth)?;

    let remote_state = match read_msg(&mut recv, MAX_FRAME_BYTES)
        .await
        .map_err(IncomingError::PostAuth)?
    {
        WireMessage::StatePayload { state } => state,
        _ => {
            return Err(IncomingError::PostAuth(SyncError::Protocol(
                "expected state payload from peer",
            )));
        }
    };

    if cancel.is_canceled() {
        return Err(IncomingError::PostAuth(SyncError::Canceled));
    }

    let outbound = local_state.filtered(effective_scope);
    write_msg(&mut send, &WireMessage::StatePayload { state: outbound })
        .await
        .map_err(IncomingError::PostAuth)?;

    let peer_state = remote_state.filtered(effective_scope);
    let (merged, summary) = merge_states(local_state, &peer_state, effective_scope);

    match read_msg(&mut recv, MAX_CONTROL_FRAME_BYTES)
        .await
        .map_err(IncomingError::PostAuth)?
    {
        WireMessage::Done { .. } => {}
        _ => {
            return Err(IncomingError::PostAuth(SyncError::Protocol(
                "expected completion ack from peer",
            )));
        }
    }

    write_msg(&mut send, &WireMessage::Done { summary })
        .await
        .map_err(IncomingError::PostAuth)?;
    let _ = send.finish();
    let _ = tokio::time::timeout(Duration::from_secs(2), send.stopped()).await;

    Ok(SyncOutcome {
        merged,
        peer_state,
        summary,
        peer: PairedPeer {
            endpoint_id: remote_id,
            device_name: sanitize_device_name(&peer_name),
            relay_url: None,
            last_synced_at: None,
        },
        effective_scope,
    })
}

async fn write_msg(send: &mut SendStream, msg: &WireMessage) -> Result<(), SyncError> {
    let frame = encode_frame(msg)?;
    send.write_all(frame.as_slice())
        .await
        .map_err(|err| SyncError::Transport(format!("failed sending sync data: {err}")))?;
    Ok(())
}

async fn read_msg(recv: &mut RecvStream, max_bytes: usize) -> Result<WireMessage, SyncError> {
    let mut len_buf = [0u8; 4];
    recv.read_exact(&mut len_buf)
        .await
        .map_err(|err| SyncError::Transport(format!("failed reading sync header: {err}")))?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > max_bytes {
        return Err(SyncError::Protocol(
            "incoming sync message exceeds size limit",
        ));
    }
    let mut body = Zeroizing::new(vec![0u8; len]);
    recv.read_exact(body.as_mut_slice())
        .await
        .map_err(|err| SyncError::Transport(format!("failed reading sync payload: {err}")))?;
    decode_body(body.as_slice())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::model::{SyncedSource, SyncedWatchHistory};

    fn source(uid: &str, name: &str, updated_at: i64) -> SyncedSource {
        let mut credentials = BTreeMap::new();
        credentials.insert(
            "url".to_owned(),
            format!("https://synthetic.invalid/{uid}.m3u"),
        );
        SyncedSource {
            uid: uid.to_owned(),
            kind: "m3u".to_owned(),
            name: name.to_owned(),
            config: "{}".to_owned(),
            position: 0,
            created_at: 100,
            updated_at,
            epg_url: None,
            epg_url_updated_at: None,
            credentials,
        }
    }

    #[tokio::test]
    async fn loopback_pairing_and_bidirectional_sync_merges_both_sides() {
        let host_id = SyncIdentity::generate().unwrap();
        let client_id = SyncIdentity::generate().unwrap();

        let mut host_state = SyncState::empty();
        host_state
            .sources
            .push(source("src-host", "TV Playlist", 200));
        host_state.watch_history.push(SyncedWatchHistory {
            source_uid: "src-host".to_owned(),
            item_id: "ch-tv".to_owned(),
            kind: "live".to_owned(),
            watched_at: 1000,
            position_secs: None,
        });

        let mut client_state = SyncState::empty();
        client_state
            .sources
            .push(source("src-phone", "Phone Playlist", 250));
        client_state.watch_history.push(SyncedWatchHistory {
            source_uid: "src-phone".to_owned(),
            item_id: "ch-phone".to_owned(),
            kind: "live".to_owned(),
            watched_at: 2000,
            position_secs: None,
        });

        let host = HostSession::start(
            &host_id,
            TransportMode::LoopbackOnly,
            host_state,
            SyncScope::ALL,
            "Living Room TV".to_owned(),
            BTreeSet::new(),
        )
        .await
        .unwrap();

        let encoded_ticket = host.ticket().encode().unwrap();
        let decoded_ticket = SyncTicket::decode(&encoded_ticket).unwrap();

        let host_task =
            tokio::spawn(host.wait_for_sync(Duration::from_secs(10), SyncCancel::new()));
        let client_outcome = connect_and_sync(
            &client_id,
            TransportMode::LoopbackOnly,
            SyncTarget::Ticket(decoded_ticket),
            client_state,
            SyncScope::ALL,
            "My Phone".to_owned(),
            Duration::from_secs(10),
            SyncCancel::new(),
        )
        .await
        .unwrap();
        let host_outcome = host_task.await.unwrap().unwrap();

        assert_eq!(host_outcome.peer.device_name, "My Phone");
        assert_eq!(host_outcome.peer.endpoint_id, client_id.endpoint_id());
        assert_eq!(client_outcome.peer.device_name, "Living Room TV");
        assert_eq!(client_outcome.peer.endpoint_id, host_id.endpoint_id());
        assert_eq!(host_outcome.effective_scope, SyncScope::ALL);
        assert_eq!(client_outcome.effective_scope, SyncScope::ALL);

        assert_eq!(host_outcome.merged.sources.len(), 2);
        assert_eq!(client_outcome.merged.sources.len(), 2);
        assert_eq!(host_outcome.merged.watch_history.len(), 2);
        assert_eq!(client_outcome.merged.watch_history.len(), 2);
        assert_eq!(host_outcome.summary.sources_added, 1);
        assert_eq!(client_outcome.summary.sources_added, 1);
    }

    #[tokio::test]
    async fn paired_peer_can_resync_without_new_token_and_wrong_token_is_rejected() {
        let host_id = SyncIdentity::generate().unwrap();
        let paired_id = SyncIdentity::generate().unwrap();
        let intruder_id = SyncIdentity::generate().unwrap();

        let mut paired_set = BTreeSet::new();
        paired_set.insert(paired_id.endpoint_id());

        let host = HostSession::start(
            &host_id,
            TransportMode::LoopbackOnly,
            SyncState::empty(),
            SyncScope::ALL,
            "Desktop".to_owned(),
            paired_set,
        )
        .await
        .unwrap();

        let mut bad_ticket = host.ticket().clone();
        bad_ticket.pairing_token[0] ^= 0xFF;
        let direct_addrs = host.ticket().direct_addrs.clone();

        let host_task =
            tokio::spawn(host.wait_for_sync(Duration::from_secs(10), SyncCancel::new()));

        let intruder_res = connect_and_sync(
            &intruder_id,
            TransportMode::LoopbackOnly,
            SyncTarget::Ticket(bad_ticket),
            SyncState::empty(),
            SyncScope::ALL,
            "Intruder".to_owned(),
            Duration::from_secs(5),
            SyncCancel::new(),
        )
        .await;
        assert!(matches!(intruder_res, Err(SyncError::Unauthorized)));

        let paired_res = connect_and_sync(
            &paired_id,
            TransportMode::LoopbackOnly,
            SyncTarget::PairedPeer {
                peer: PairedPeer {
                    endpoint_id: host_id.endpoint_id(),
                    device_name: "Desktop".to_owned(),
                    relay_url: None,
                    last_synced_at: None,
                },
                direct_addrs,
            },
            SyncState::empty(),
            SyncScope::ALL,
            "Tablet".to_owned(),
            Duration::from_secs(5),
            SyncCancel::new(),
        )
        .await
        .unwrap();
        let host_res = host_task.await.unwrap().unwrap();
        assert_eq!(paired_res.peer.endpoint_id, host_id.endpoint_id());
        assert_eq!(host_res.peer.endpoint_id, paired_id.endpoint_id());
    }

    #[tokio::test]
    async fn host_cancellation_closes_cleanly_with_canceled_error() {
        let host_id = SyncIdentity::generate().unwrap();
        let host = HostSession::start(
            &host_id,
            TransportMode::LoopbackOnly,
            SyncState::empty(),
            SyncScope::ALL,
            "TV".to_owned(),
            BTreeSet::new(),
        )
        .await
        .unwrap();

        let cancel = SyncCancel::new();
        let host_task = tokio::spawn(host.wait_for_sync(Duration::from_secs(30), cancel.clone()));
        cancel.cancel();
        let res = host_task.await.unwrap();
        assert!(matches!(res, Err(SyncError::Canceled)));
    }

    #[tokio::test]
    async fn disjoint_scopes_are_rejected_and_partial_scope_filters_both_sides() {
        let host_id = SyncIdentity::generate().unwrap();
        let client_id = SyncIdentity::generate().unwrap();

        let playlists_only = SyncScope {
            playlists: true,
            favorites_and_organization: false,
            watch_history: false,
        };
        let history_only = SyncScope {
            playlists: false,
            favorites_and_organization: false,
            watch_history: true,
        };

        // 1. Disjoint scopes: rejected with no common categories.
        let host = HostSession::start(
            &host_id,
            TransportMode::LoopbackOnly,
            SyncState::empty(),
            playlists_only,
            "Host".to_owned(),
            BTreeSet::new(),
        )
        .await
        .unwrap();
        let ticket = host.ticket().clone();
        let host_task =
            tokio::spawn(host.wait_for_sync(Duration::from_secs(10), SyncCancel::new()));
        let client_res = connect_and_sync(
            &client_id,
            TransportMode::LoopbackOnly,
            SyncTarget::Ticket(ticket),
            SyncState::empty(),
            history_only,
            "Client".to_owned(),
            Duration::from_secs(10),
            SyncCancel::new(),
        )
        .await;
        assert!(matches!(client_res, Err(SyncError::Rejected(_))));
        assert!(matches!(
            host_task.await.unwrap(),
            Err(SyncError::Rejected(_))
        ));

        // 2. Partial scope intersection: host has ALL, client wants history_only.
        let mut host_state = SyncState::empty();
        host_state
            .sources
            .push(source("src-secret", "Private M3U", 100));
        host_state.watch_history.push(SyncedWatchHistory {
            source_uid: "src-secret".to_owned(),
            item_id: "ch-1".to_owned(),
            kind: "live".to_owned(),
            watched_at: 500,
            position_secs: None,
        });

        let host = HostSession::start(
            &host_id,
            TransportMode::LoopbackOnly,
            host_state,
            SyncScope::ALL,
            "Host".to_owned(),
            BTreeSet::new(),
        )
        .await
        .unwrap();
        let ticket = host.ticket().clone();
        let host_task =
            tokio::spawn(host.wait_for_sync(Duration::from_secs(10), SyncCancel::new()));
        let client_out = connect_and_sync(
            &client_id,
            TransportMode::LoopbackOnly,
            SyncTarget::Ticket(ticket),
            SyncState::empty(),
            history_only,
            "Client".to_owned(),
            Duration::from_secs(10),
            SyncCancel::new(),
        )
        .await
        .unwrap();
        let host_out = host_task.await.unwrap().unwrap();
        assert_eq!(client_out.effective_scope, history_only);
        assert_eq!(host_out.effective_scope, history_only);
        // Client must NOT receive host's playlists when playlists=false.
        assert!(client_out.merged.sources.is_empty());
        assert_eq!(client_out.merged.watch_history.len(), 1);
    }

    #[tokio::test]
    async fn pre_auth_oversized_hello_does_not_abort_hosting_session() {
        let host_id = SyncIdentity::generate().unwrap();
        let attacker_id = SyncIdentity::generate().unwrap();
        let good_client_id = SyncIdentity::generate().unwrap();

        let host = HostSession::start(
            &host_id,
            TransportMode::LoopbackOnly,
            SyncState::empty(),
            SyncScope::ALL,
            "Host".to_owned(),
            BTreeSet::new(),
        )
        .await
        .unwrap();
        let good_ticket = host.ticket().clone();
        let (host_addr, _, _, _) =
            build_dial_target(&SyncTarget::Ticket(good_ticket.clone())).unwrap();

        let host_task =
            tokio::spawn(host.wait_for_sync(Duration::from_secs(10), SyncCancel::new()));

        // Attacker connects and claims a 10 MiB Hello frame (above MAX_CONTROL_FRAME_BYTES).
        let attacker_ep = bind_endpoint(&attacker_id, TransportMode::LoopbackOnly, false)
            .await
            .unwrap();
        let conn = attacker_ep.connect(host_addr, SYNC_ALPN).await.unwrap();
        let (mut send, _recv) = conn.open_bi().await.unwrap();
        let huge_len: u32 = 10 * 1024 * 1024;
        let _ = send.write_all(&huge_len.to_be_bytes()).await;
        let _ = send.finish();
        attacker_ep.close().await;

        // Host must still be alive and accept the real client right after.
        let good_out = connect_and_sync(
            &good_client_id,
            TransportMode::LoopbackOnly,
            SyncTarget::Ticket(good_ticket),
            SyncState::empty(),
            SyncScope::ALL,
            "Good Client".to_owned(),
            Duration::from_secs(10),
            SyncCancel::new(),
        )
        .await
        .unwrap();
        let host_out = host_task.await.unwrap().unwrap();
        assert_eq!(good_out.peer.endpoint_id, host_id.endpoint_id());
        assert_eq!(host_out.peer.endpoint_id, good_client_id.endpoint_id());
    }
}
