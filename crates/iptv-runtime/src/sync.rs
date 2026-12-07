//! On-demand accountless device sync owned by [`crate::Runtime`].
//!
//! Coordinates exporting/applying portable state via `iptv-store-sqlite` and
//! running Iroh P2P QUIC sessions on the owner's Tokio executor when the user
//! opens Device Sync or triggers a manual sync.

use std::cell::RefCell;
#[cfg(feature = "native")]
use std::collections::BTreeSet;
use std::fmt;
use std::rc::Rc;
#[cfg(feature = "native")]
use std::time::Duration;

#[cfg(feature = "native")]
use futures_channel::oneshot;
pub use iptv_sync::{PairedPeer, SyncMergeSummary, SyncScope, SyncTicket};
#[cfg(feature = "native")]
use zeroize::Zeroizing;

use crate::{Runtime, RuntimeEvent};

/// Default timeout for a hosting session waiting for another device to connect.
#[cfg(feature = "native")]
const HOST_TIMEOUT: Duration = Duration::from_secs(300);

/// Default timeout for dialing a peer and completing state exchange.
#[cfg(feature = "native")]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(45);

/// Typed user-facing failure reason mapped to localized messages in the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncFailure {
    EmptyScope,
    InvalidTicket,
    PeerNotFound,
    Unauthorized,
    NoCommonCategories,
    IncompatibleProtocol,
    Timeout,
    ConnectionFailed,
    LibraryReadFailed,
    LibrarySaveFailed,
    Interrupted,
}

/// Current lifecycle phase of an on-demand device sync operation.
#[derive(Clone, Default, PartialEq, Eq)]
pub enum SyncPhase {
    #[default]
    Idle,
    /// Preparing the local Iroh endpoint before a pairing ticket is ready.
    StartingHost,
    /// Waiting for another Patina device to connect using `ticket` (or paired identity).
    Hosting { ticket: String, device_name: String },
    /// Connecting outbound to a peer and exchanging playlists/history.
    Connecting,
    /// Last sync finished cleanly.
    Completed {
        peer_name: String,
        summary: SyncMergeSummary,
    },
    /// Last sync failed or timed out.
    Failed(SyncFailure),
}

impl fmt::Debug for SyncPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Idle => f.write_str("Idle"),
            Self::StartingHost => f.write_str("StartingHost"),
            Self::Hosting { device_name, .. } => f
                .debug_struct("Hosting")
                .field("ticket", &"<redacted>")
                .field("device_name", device_name)
                .finish(),
            Self::Connecting => f.write_str("Connecting"),
            Self::Completed { peer_name, summary } => f
                .debug_struct("Completed")
                .field("peer_name", peer_name)
                .field("summary", summary)
                .finish(),
            Self::Failed(reason) => f.debug_tuple("Failed").field(reason).finish(),
        }
    }
}

/// Snapshot of sync UI state emitted on [`RuntimeEvent::SyncUpdated`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncStatus {
    pub phase: SyncPhase,
    pub peers: Vec<PairedPeer>,
    pub scope: SyncScope,
}

#[derive(Default)]
pub(crate) struct State {
    inner: RefCell<Inner>,
}

#[derive(Default)]
struct Inner {
    status: SyncStatus,
    generation: u64,
    listener: Option<Rc<dyn Fn(SyncStatus)>>,
    #[cfg(feature = "native")]
    cancel: Option<oneshot::Sender<()>>,
    #[cfg(all(feature = "native", feature = "test-support"))]
    loopback_only: bool,
}

impl Runtime {
    /// Registers a UI listener invoked whenever the device sync status changes.
    pub fn on_sync_status(&self, listener: Rc<dyn Fn(SyncStatus)>) {
        self.sync.inner.borrow_mut().listener = Some(listener);
    }

    fn notify_sync_status(&self, status: SyncStatus) {
        let listener = self.sync.inner.borrow().listener.clone();
        if let Some(listener) = listener {
            listener(status.clone());
        }
        self.emit(RuntimeEvent::SyncUpdated(status));
    }

    /// Whether this build includes native Iroh P2P sync support.
    #[must_use]
    pub const fn sync_available(&self) -> bool {
        cfg!(feature = "native")
    }

    /// Returns the current device sync status snapshot.
    #[must_use]
    pub fn sync_status(&self) -> SyncStatus {
        self.sync.inner.borrow().status.clone()
    }

    /// Updates which categories (playlists, favorites/groups, history) are synced.
    ///
    /// If a hosting session is currently active, cancels it so the host never
    /// serves categories the user just turned off.
    pub fn set_sync_scope(&self, scope: SyncScope) {
        let status = {
            let mut inner = self.sync.inner.borrow_mut();
            inner.status.scope = scope;
            if matches!(
                inner.status.phase,
                SyncPhase::StartingHost | SyncPhase::Hosting { .. }
            ) {
                inner.generation = inner.generation.wrapping_add(1);
                #[cfg(feature = "native")]
                if let Some(tx) = inner.cancel.take() {
                    let _ = tx.send(());
                }
                inner.status.phase = SyncPhase::Idle;
            }
            inner.status.clone()
        };
        self.notify_sync_status(status);
    }

    /// Forces Iroh sync to use loopback-only mode in hermetic tests.
    #[cfg(all(feature = "native", feature = "test-support"))]
    pub fn set_sync_loopback_for_test(&self, loopback_only: bool) {
        self.sync.inner.borrow_mut().loopback_only = loopback_only;
    }

    /// Loads paired peers from the encrypted store and emits [`RuntimeEvent::SyncUpdated`].
    pub fn load_sync_peers(self: &Rc<Self>) {
        let services = self.services();
        let owner = Rc::clone(self);
        self.spawn(async move {
            if let Ok(peers) = services.call(|store| store.paired_sync_peers()).await {
                let status = {
                    let mut inner = owner.sync.inner.borrow_mut();
                    inner.status.peers = peers;
                    inner.status.clone()
                };
                owner.notify_sync_status(status);
            }
        });
    }

    /// Removes a previously paired device from the local peer list.
    ///
    /// If a hosting session is currently active, cancels it so the removed peer
    /// cannot authenticate against the active session.
    pub fn remove_paired_peer(self: &Rc<Self>, endpoint_id: String) {
        {
            let mut inner = self.sync.inner.borrow_mut();
            if matches!(
                inner.status.phase,
                SyncPhase::StartingHost | SyncPhase::Hosting { .. }
            ) {
                inner.generation = inner.generation.wrapping_add(1);
                #[cfg(feature = "native")]
                if let Some(tx) = inner.cancel.take() {
                    let _ = tx.send(());
                }
                inner.status.phase = SyncPhase::Idle;
            }
        }
        let services = self.services();
        let owner = Rc::clone(self);
        self.spawn(async move {
            if let Ok(peers) = services
                .call(move |store| store.remove_paired_sync_peer(&endpoint_id))
                .await
            {
                let status = {
                    let mut inner = owner.sync.inner.borrow_mut();
                    inner.status.peers = peers;
                    inner.status.clone()
                };
                owner.notify_sync_status(status);
            }
        });
    }

    /// Cancels any active hosting or connecting sync session.
    pub fn cancel_sync(&self) {
        let status = {
            let mut inner = self.sync.inner.borrow_mut();
            inner.generation = inner.generation.wrapping_add(1);
            #[cfg(feature = "native")]
            if let Some(tx) = inner.cancel.take() {
                let _ = tx.send(());
            }
            inner.status.phase = SyncPhase::Idle;
            inner.status.clone()
        };
        self.notify_sync_status(status);
    }

    /// Starts an on-demand Iroh hosting session and publishes a one-time pairing
    /// ticket so another Patina device can connect and merge playlists/history.
    #[cfg(feature = "native")]
    pub fn start_sync_host(self: &Rc<Self>, device_name: String) {
        let (generation, scope, mode, cancel_rx) = {
            let mut inner = self.sync.inner.borrow_mut();
            inner.generation = inner.generation.wrapping_add(1);
            if let Some(prev) = inner.cancel.take() {
                let _ = prev.send(());
            }
            let (tx, rx) = oneshot::channel();
            inner.cancel = Some(tx);
            inner.status.phase = SyncPhase::StartingHost;
            let mode = transport_mode(&inner);
            (inner.generation, inner.status.scope, mode, rx)
        };
        self.notify_sync_status(self.sync_status());

        if !scope.any() {
            self.finish_sync_failure(generation, SyncFailure::EmptyScope);
            return;
        }

        let services = self.services();
        let owner = Rc::clone(self);
        self.spawn(async move {
            let prepared = services
                .call(move |store| {
                    let identity = load_or_create_identity(store)?;
                    let peers = store.paired_sync_peers()?;
                    let state = store.export_sync_state(scope)?;
                    Ok((identity, peers, state))
                })
                .await;

            let (identity, peers, local_state) = match prepared {
                Ok(data) => data,
                Err(err) => {
                    log::warn!("iptv sync: could not read local library: {err}");
                    owner.finish_sync_failure(generation, SyncFailure::LibraryReadFailed);
                    return;
                }
            };

            let paired_ids: BTreeSet<String> =
                peers.iter().map(|p| p.endpoint_id.clone()).collect();
            let host_name = iptv_sync::sanitize_device_name(&device_name);
            let host_name_for_task = host_name.clone();

            let started = services
                .spawn(async move {
                    iptv_sync::transport::HostSession::start(
                        &identity,
                        mode,
                        local_state,
                        scope,
                        host_name_for_task,
                        paired_ids,
                    )
                    .await
                })
                .await;

            let session = match started {
                Ok(Ok(session)) => session,
                Ok(Err(err)) => {
                    log::warn!("iptv sync: host start failed: {err}");
                    owner.finish_sync_failure(generation, map_sync_error(&err));
                    return;
                }
                Err(_) => {
                    owner.finish_sync_failure(generation, SyncFailure::Interrupted);
                    return;
                }
            };

            let ticket = match session.ticket().encode() {
                Ok(encoded) => encoded,
                Err(err) => {
                    log::warn!("iptv sync: ticket encode failed: {err}");
                    let _ = services.spawn(async move { session.cancel().await }).await;
                    owner.finish_sync_failure(generation, map_sync_error(&err));
                    return;
                }
            };

            if !owner.is_current_sync(generation) {
                let _ = services.spawn(async move { session.cancel().await }).await;
                return;
            }

            {
                let mut inner = owner.sync.inner.borrow_mut();
                inner.status.phase = SyncPhase::Hosting {
                    ticket,
                    device_name: host_name,
                };
            }
            owner.notify_sync_status(owner.sync_status());

            let outcome = services
                .spawn(async move {
                    session
                        .wait_for_sync(HOST_TIMEOUT, async move {
                            let _ = cancel_rx.await;
                        })
                        .await
                })
                .await;

            let outcome = match outcome {
                Ok(res) => res,
                Err(_) => Err(iptv_sync::SyncError::Canceled),
            };
            owner.apply_sync_outcome(generation, outcome).await;
        });
    }

    /// Unavailable stub for non-native (wasm32) builds.
    #[cfg(not(feature = "native"))]
    pub fn start_sync_host(self: &Rc<Self>, _device_name: String) {
        self.emit(RuntimeEvent::Notify(
            "Device sync is not available on this platform.",
        ));
    }

    /// Connects to a hosting Patina device using its pairing ticket and merges
    /// playlists, favorites, and watch history bidirectionally.
    #[cfg(feature = "native")]
    pub fn connect_sync_ticket(self: &Rc<Self>, ticket_text: String, device_name: String) {
        let ticket = match SyncTicket::decode(&ticket_text) {
            Ok(ticket) => ticket,
            Err(err) => {
                log::warn!("iptv sync: invalid pairing ticket: {err}");
                let generation = self.bump_sync_generation();
                self.finish_sync_failure(generation, SyncFailure::InvalidTicket);
                return;
            }
        };
        self.connect_target(
            iptv_sync::transport::SyncTarget::Ticket(ticket),
            device_name,
        );
    }

    /// Unavailable stub for non-native (wasm32) builds.
    #[cfg(not(feature = "native"))]
    pub fn connect_sync_ticket(self: &Rc<Self>, _ticket_text: String, _device_name: String) {
        self.emit(RuntimeEvent::Notify(
            "Device sync is not available on this platform.",
        ));
    }

    /// Re-syncs with an already-paired device (without needing a new pairing code).
    #[cfg(feature = "native")]
    pub fn sync_with_paired_peer(self: &Rc<Self>, endpoint_id: String, device_name: String) {
        let peer = self
            .sync
            .inner
            .borrow()
            .status
            .peers
            .iter()
            .find(|p| p.endpoint_id == endpoint_id)
            .cloned();
        let Some(peer) = peer else {
            let generation = self.bump_sync_generation();
            self.finish_sync_failure(generation, SyncFailure::PeerNotFound);
            return;
        };
        self.connect_target(
            iptv_sync::transport::SyncTarget::PairedPeer {
                peer,
                direct_addrs: Vec::new(),
            },
            device_name,
        );
    }

    /// Unavailable stub for non-native (wasm32) builds.
    #[cfg(not(feature = "native"))]
    pub fn sync_with_paired_peer(self: &Rc<Self>, _endpoint_id: String, _device_name: String) {
        self.emit(RuntimeEvent::Notify(
            "Device sync is not available on this platform.",
        ));
    }

    #[cfg(feature = "native")]
    fn bump_sync_generation(&self) -> u64 {
        let mut inner = self.sync.inner.borrow_mut();
        inner.generation = inner.generation.wrapping_add(1);
        if let Some(prev) = inner.cancel.take() {
            let _ = prev.send(());
        }
        inner.generation
    }

    #[cfg(feature = "native")]
    fn is_current_sync(&self, generation: u64) -> bool {
        self.sync.inner.borrow().generation == generation
    }

    #[cfg(feature = "native")]
    fn connect_target(
        self: &Rc<Self>,
        target: iptv_sync::transport::SyncTarget,
        device_name: String,
    ) {
        let (generation, scope, mode, cancel_rx) = {
            let mut inner = self.sync.inner.borrow_mut();
            inner.generation = inner.generation.wrapping_add(1);
            if let Some(prev) = inner.cancel.take() {
                let _ = prev.send(());
            }
            let (tx, rx) = oneshot::channel();
            inner.cancel = Some(tx);
            inner.status.phase = SyncPhase::Connecting;
            let mode = transport_mode(&inner);
            (inner.generation, inner.status.scope, mode, rx)
        };
        self.notify_sync_status(self.sync_status());

        if !scope.any() {
            self.finish_sync_failure(generation, SyncFailure::EmptyScope);
            return;
        }

        let services = self.services();
        let owner = Rc::clone(self);
        let local_name = iptv_sync::sanitize_device_name(&device_name);

        self.spawn(async move {
            let prepared = services
                .call(move |store| {
                    let identity = load_or_create_identity(store)?;
                    let state = store.export_sync_state(scope)?;
                    Ok((identity, state))
                })
                .await;

            let (identity, local_state) = match prepared {
                Ok(data) => data,
                Err(err) => {
                    log::warn!("iptv sync: could not read local library: {err}");
                    owner.finish_sync_failure(generation, SyncFailure::LibraryReadFailed);
                    return;
                }
            };

            let outcome = services
                .spawn(async move {
                    iptv_sync::transport::connect_and_sync(
                        &identity,
                        mode,
                        target,
                        local_state,
                        scope,
                        local_name,
                        CONNECT_TIMEOUT,
                        async move {
                            let _ = cancel_rx.await;
                        },
                    )
                    .await
                })
                .await;

            let outcome = match outcome {
                Ok(res) => res,
                Err(_) => Err(iptv_sync::SyncError::Canceled),
            };
            owner.apply_sync_outcome(generation, outcome).await;
        });
    }

    #[cfg(feature = "native")]
    async fn apply_sync_outcome(
        self: &Rc<Self>,
        generation: u64,
        outcome: Result<iptv_sync::transport::SyncOutcome, iptv_sync::SyncError>,
    ) {
        if !self.is_current_sync(generation) {
            return;
        }
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(iptv_sync::SyncError::Canceled) => return,
            Err(err) => {
                log::warn!("iptv sync: session failed: {err}");
                self.finish_sync_failure(generation, map_sync_error(&err));
                return;
            }
        };

        let now = chrono::Utc::now().timestamp();
        let mut peer = outcome.peer;
        peer.last_synced_at = Some(now);
        let peer_name = peer.device_name.clone();
        let summary = outcome.summary;
        let merged = outcome.merged;
        let effective_scope = outcome.effective_scope;

        let applied = self
            .services()
            .call(move |store| {
                let apply_result = store.apply_sync_state(&merged, effective_scope)?;
                let peers = store.upsert_paired_sync_peer(peer)?;
                Ok((apply_result, peers))
            })
            .await;

        if !self.is_current_sync(generation) {
            return;
        }

        match applied {
            Ok((apply_result, peers)) => {
                let sources_changed = !apply_result.added_source_ids.is_empty()
                    || !apply_result.updated_source_ids.is_empty();
                if sources_changed && let Ok(snapshot) = crate::library::snapshot(self).await {
                    crate::library::install(self, snapshot);
                }

                let status = {
                    let mut inner = self.sync.inner.borrow_mut();
                    inner.cancel = None;
                    inner.status.peers = peers;
                    inner.status.phase = SyncPhase::Completed { peer_name, summary };
                    inner.status.clone()
                };
                self.notify_sync_status(status);

                if sources_changed || apply_result.user_data_changed {
                    self.emit(RuntimeEvent::LibraryChanged);
                }
                if sources_changed {
                    crate::data::refresh_all(self);
                }
            }
            Err(err) => {
                log::warn!("iptv sync: could not save synced data: {err}");
                self.finish_sync_failure(generation, SyncFailure::LibrarySaveFailed);
            }
        }
    }

    #[cfg(feature = "native")]
    fn finish_sync_failure(&self, generation: u64, reason: SyncFailure) {
        if !self.is_current_sync(generation) {
            return;
        }
        let status = {
            let mut inner = self.sync.inner.borrow_mut();
            inner.cancel = None;
            inner.status.phase = SyncPhase::Failed(reason);
            inner.status.clone()
        };
        self.notify_sync_status(status);
    }
}

#[cfg(feature = "native")]
fn map_sync_error(err: &iptv_sync::SyncError) -> SyncFailure {
    match err {
        iptv_sync::SyncError::InvalidTicket(_) => SyncFailure::InvalidTicket,
        iptv_sync::SyncError::Unauthorized => SyncFailure::Unauthorized,
        iptv_sync::SyncError::Timeout => SyncFailure::Timeout,
        iptv_sync::SyncError::Protocol(_) => SyncFailure::IncompatibleProtocol,
        iptv_sync::SyncError::Rejected(msg) if msg.contains("no sync categories") => {
            SyncFailure::NoCommonCategories
        }
        iptv_sync::SyncError::Rejected(_) | iptv_sync::SyncError::Transport(_) => {
            SyncFailure::ConnectionFailed
        }
        iptv_sync::SyncError::Canceled => SyncFailure::Interrupted,
    }
}

#[cfg(feature = "native")]
fn transport_mode(inner: &Inner) -> iptv_sync::transport::TransportMode {
    #[cfg(feature = "test-support")]
    if inner.loopback_only {
        return iptv_sync::transport::TransportMode::LoopbackOnly;
    }
    let _ = inner;
    iptv_sync::transport::TransportMode::Network
}

#[cfg(feature = "native")]
fn load_or_create_identity(
    store: &mut iptv_store_sqlite::Store,
) -> iptv_store_sqlite::Result<iptv_sync::transport::SyncIdentity> {
    if let Some(bytes) = store.sync_identity_key()? {
        let bytes = Zeroizing::new(bytes);
        return Ok(iptv_sync::transport::SyncIdentity::from_bytes(*bytes));
    }
    let identity = iptv_sync::transport::SyncIdentity::generate().map_err(|_| {
        iptv_store_sqlite::StoreError::Unavailable("secure random generator failed")
    })?;
    let bytes = Zeroizing::new(identity.to_bytes());
    store.save_sync_identity_key(&bytes)?;
    Ok(identity)
}
