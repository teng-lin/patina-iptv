//! On-demand accountless device sync owned by [`crate::Runtime`].
//!
//! Coordinates exporting/applying portable state via `iptv-store-sqlite` and
//! running Iroh P2P QUIC sessions on the owner's Tokio executor when the user
//! opens Device Sync or triggers a manual sync.

use std::cell::RefCell;
#[cfg(feature = "native")]
use std::collections::BTreeSet;
use std::rc::Rc;
#[cfg(feature = "native")]
use std::time::Duration;

#[cfg(feature = "native")]
use iptv_sync::transport::SyncCancel;

pub use crate::model::{
    PairedPeer, SyncFailure, SyncMergeSummary, SyncPhase, SyncScope, SyncStatus, SyncTicket,
};
use crate::{Runtime, RuntimeEvent};

/// Default timeout for a hosting session waiting for another device to connect.
#[cfg(feature = "native")]
const HOST_TIMEOUT: Duration = Duration::from_secs(300);

/// Default timeout for dialing a peer and completing state exchange.
#[cfg(feature = "native")]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(45);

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
    cancel: Option<SyncCancel>,
    #[cfg(all(feature = "native", feature = "test-support"))]
    loopback_only: bool,
}

impl Runtime {
    /// Registers a UI listener invoked whenever the device sync status changes.
    pub fn on_sync_status(&self, listener: Rc<dyn Fn(SyncStatus)>) {
        self.backup.sync.inner.borrow_mut().listener = Some(listener);
    }

    fn notify_sync_status(&self, status: SyncStatus) {
        let listener = self.backup.sync.inner.borrow().listener.clone();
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
        self.backup.sync.inner.borrow().status.clone()
    }

    /// Updates which categories (playlists, favorites/groups, history) are synced.
    ///
    /// If any hosting or connecting session is currently active, cancels it so
    /// neither side ever sends or applies categories the user just turned off.
    pub fn set_sync_scope(&self, scope: SyncScope) {
        let status = {
            let mut inner = self.backup.sync.inner.borrow_mut();
            inner.status.scope = scope;
            if matches!(
                inner.status.phase,
                SyncPhase::StartingHost | SyncPhase::Hosting { .. } | SyncPhase::Connecting
            ) {
                inner.generation = inner.generation.wrapping_add(1);
                #[cfg(feature = "native")]
                if let Some(cancel) = inner.cancel.take() {
                    cancel.cancel();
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
        self.backup.sync.inner.borrow_mut().loopback_only = loopback_only;
    }

    /// Loads paired peers from the encrypted store and emits [`RuntimeEvent::SyncUpdated`].
    pub fn load_sync_peers(self: &Rc<Self>) {
        let services = self.services();
        let owner = Rc::clone(self);
        self.spawn(async move {
            if let Ok(peers) = services.call(|store| store.paired_sync_peers()).await {
                let status = {
                    let mut inner = owner.backup.sync.inner.borrow_mut();
                    inner.status.peers = peers;
                    inner.status.clone()
                };
                owner.notify_sync_status(status);
            }
        });
    }

    fn parental_blocks_sync(&self) -> bool {
        self.parental_has_pin() && !self.parental_settings_allowed()
    }

    /// Removes a previously paired device from the local peer list.
    ///
    /// If any hosting or connecting session is currently active, cancels it so
    /// the removed peer cannot authenticate or be re-inserted by a pending sync.
    pub fn remove_paired_peer(self: &Rc<Self>, endpoint_id: String) {
        if self.parental_blocks_sync() {
            return;
        }
        let canceled_status = {
            let mut inner = self.backup.sync.inner.borrow_mut();
            if matches!(
                inner.status.phase,
                SyncPhase::StartingHost | SyncPhase::Hosting { .. } | SyncPhase::Connecting
            ) {
                inner.generation = inner.generation.wrapping_add(1);
                #[cfg(feature = "native")]
                if let Some(cancel) = inner.cancel.take() {
                    cancel.cancel();
                }
                inner.status.phase = SyncPhase::Idle;
                Some(inner.status.clone())
            } else {
                None
            }
        };
        if let Some(status) = canceled_status {
            self.notify_sync_status(status);
        }
        let services = self.services();
        let owner = Rc::clone(self);
        self.spawn(async move {
            if let Ok(peers) = services
                .call(move |store| store.remove_paired_sync_peer(&endpoint_id))
                .await
            {
                let status = {
                    let mut inner = owner.backup.sync.inner.borrow_mut();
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
            let mut inner = self.backup.sync.inner.borrow_mut();
            inner.generation = inner.generation.wrapping_add(1);
            #[cfg(feature = "native")]
            if let Some(cancel) = inner.cancel.take() {
                cancel.cancel();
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
        if self.parental_blocks_sync() {
            let generation = self.bump_sync_generation();
            self.finish_sync_failure(generation, SyncFailure::Unauthorized);
            return;
        }
        let (generation, scope, mode, cancel) = {
            let mut inner = self.backup.sync.inner.borrow_mut();
            inner.generation = inner.generation.wrapping_add(1);
            if let Some(prev) = inner.cancel.take() {
                prev.cancel();
            }
            let cancel = SyncCancel::new();
            inner.cancel = Some(cancel.clone());
            inner.status.phase = SyncPhase::StartingHost;
            let mode = transport_mode(&inner);
            (inner.generation, inner.status.scope, mode, cancel)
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
                    let identity = crate::backup::load_or_create_sync_identity(store)?;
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
                let mut inner = owner.backup.sync.inner.borrow_mut();
                inner.status.phase = SyncPhase::Hosting {
                    ticket,
                    device_name: host_name,
                };
            }
            owner.notify_sync_status(owner.sync_status());

            let cancel_for_wait = cancel.clone();
            let outcome = services
                .spawn(async move { session.wait_for_sync(HOST_TIMEOUT, cancel_for_wait).await })
                .await;

            let outcome = match outcome {
                Ok(res) => res,
                Err(_) => Err(iptv_sync::SyncError::Canceled),
            };
            owner.apply_sync_outcome(generation, cancel, outcome).await;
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
        if self.parental_blocks_sync() {
            let generation = self.bump_sync_generation();
            self.finish_sync_failure(generation, SyncFailure::Unauthorized);
            return;
        }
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
        if self.parental_blocks_sync() {
            let generation = self.bump_sync_generation();
            self.finish_sync_failure(generation, SyncFailure::Unauthorized);
            return;
        }
        let peer = self
            .backup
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
        let mut inner = self.backup.sync.inner.borrow_mut();
        inner.generation = inner.generation.wrapping_add(1);
        if let Some(prev) = inner.cancel.take() {
            prev.cancel();
        }
        inner.generation
    }

    #[cfg(feature = "native")]
    fn is_current_sync(&self, generation: u64) -> bool {
        self.backup.sync.inner.borrow().generation == generation
    }

    #[cfg(feature = "native")]
    fn connect_target(
        self: &Rc<Self>,
        target: iptv_sync::transport::SyncTarget,
        device_name: String,
    ) {
        let (generation, scope, mode, cancel) = {
            let mut inner = self.backup.sync.inner.borrow_mut();
            inner.generation = inner.generation.wrapping_add(1);
            if let Some(prev) = inner.cancel.take() {
                prev.cancel();
            }
            let cancel = SyncCancel::new();
            inner.cancel = Some(cancel.clone());
            inner.status.phase = SyncPhase::Connecting;
            let mode = transport_mode(&inner);
            (inner.generation, inner.status.scope, mode, cancel)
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
                    let identity = crate::backup::load_or_create_sync_identity(store)?;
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

            let cancel_for_connect = cancel.clone();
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
                        cancel_for_connect,
                    )
                    .await
                })
                .await;

            let outcome = match outcome {
                Ok(res) => res,
                Err(_) => Err(iptv_sync::SyncError::Canceled),
            };
            owner.apply_sync_outcome(generation, cancel, outcome).await;
        });
    }

    #[cfg(feature = "native")]
    async fn apply_sync_outcome(
        self: &Rc<Self>,
        generation: u64,
        cancel: SyncCancel,
        outcome: Result<iptv_sync::transport::SyncOutcome, iptv_sync::SyncError>,
    ) {
        if !self.is_current_sync(generation) || cancel.is_canceled() {
            return;
        }
        if self.parental_blocks_sync() {
            self.finish_sync_failure(generation, SyncFailure::Unauthorized);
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
        let peer_state = outcome.peer_state;
        let effective_scope = outcome.effective_scope;
        let cancel_for_write = cancel.clone();

        let applied = self
            .services()
            .call(move |store| {
                if cancel_for_write.is_canceled() {
                    return Ok(None);
                }
                let (apply_result, summary) =
                    store.merge_and_apply_sync_state(&peer_state, effective_scope)?;
                let peers = store.upsert_paired_sync_peer(peer)?;
                Ok(Some((apply_result, peers, summary)))
            })
            .await;

        match applied {
            Ok(None) => {}
            Ok(Some((apply_result, peers, summary))) => {
                let sources_changed = !apply_result.added_source_ids.is_empty()
                    || !apply_result.updated_source_ids.is_empty();
                // Always reconcile the library once a write commits, even if the
                // sync screen was closed or canceled while the commit ran.
                if sources_changed && let Ok(snapshot) = crate::library::snapshot(self).await {
                    crate::library::install(self, snapshot);
                }

                if self.is_current_sync(generation) {
                    let status = {
                        let mut inner = self.backup.sync.inner.borrow_mut();
                        inner.cancel = None;
                        inner.status.peers = peers;
                        inner.status.phase = SyncPhase::Completed { peer_name, summary };
                        inner.status.clone()
                    };
                    self.notify_sync_status(status);
                }

                if sources_changed || apply_result.user_data_changed {
                    self.emit(RuntimeEvent::LibraryChanged);
                }
                if apply_result.user_data_changed {
                    crate::favorites::resync(self);
                    if let Some(shown) = self.catalog.shown_source() {
                        crate::data::organization_changed(self, shown);
                    }
                }
                if sources_changed {
                    crate::data::activate_after_sync(
                        self,
                        &apply_result.added_source_ids,
                        &apply_result.updated_source_ids,
                    );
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
            let mut inner = self.backup.sync.inner.borrow_mut();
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
