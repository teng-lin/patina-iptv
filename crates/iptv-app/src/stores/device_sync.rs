//! Feature store for accountless peer-to-peer device sync (`library_ui/device_sync.rs`).
//!
//! Owns the screen's open/focus/input state using fine-grained signals and relays
//! runtime sync status snapshots via [`DeviceSyncPort`].

use std::rc::Rc;

use iptv_nav::Action;
pub(crate) use iptv_runtime::model::{PairedPeer, SyncFailure, SyncPhase, SyncScope, SyncStatus};
use nsh_core::prelude::*;

use crate::kit::i18n::tr;

/// Focused control on the Device Sync screen, tracking paired peers by content
/// identity (`endpoint_id`) so removals never shift focus onto the wrong peer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SyncFocus {
    TogglePlaylists,
    ToggleFavorites,
    ToggleHistory,
    HostAction,
    TicketInput,
    ConnectAction,
    PeerSync(String),
    PeerRemove(String),
    Close,
}

/// Narrow runtime port for Device Sync operations.
pub(crate) trait DeviceSyncPort {
    fn current_status(&self) -> SyncStatus;
    fn load_peers(&self);
    fn set_scope(&self, scope: SyncScope);
    fn start_host(&self, device_name: String);
    fn connect_ticket(&self, ticket: String, device_name: String);
    fn sync_peer(&self, endpoint_id: String, device_name: String);
    fn remove_peer(&self, endpoint_id: String);
    fn cancel(&self);
}

/// Live runtime adapter for [`DeviceSyncPort`].
pub(crate) struct LiveDeviceSyncPort {
    runtime: Rc<iptv_runtime::Runtime>,
}

impl LiveDeviceSyncPort {
    pub(crate) fn new(runtime: Rc<iptv_runtime::Runtime>) -> Self {
        Self { runtime }
    }
}

impl DeviceSyncPort for LiveDeviceSyncPort {
    fn current_status(&self) -> SyncStatus {
        self.runtime.sync_status()
    }

    fn load_peers(&self) {
        self.runtime.load_sync_peers();
    }

    fn set_scope(&self, scope: SyncScope) {
        self.runtime.set_sync_scope(scope);
    }

    fn start_host(&self, device_name: String) {
        self.runtime.start_sync_host(device_name);
    }

    fn connect_ticket(&self, ticket: String, device_name: String) {
        self.runtime.connect_sync_ticket(ticket, device_name);
    }

    fn sync_peer(&self, endpoint_id: String, device_name: String) {
        self.runtime.sync_with_paired_peer(endpoint_id, device_name);
    }

    fn remove_peer(&self, endpoint_id: String) {
        self.runtime.remove_paired_peer(endpoint_id);
    }

    fn cancel(&self) {
        self.runtime.cancel_sync();
    }
}

/// Reactive store backing the Device Sync overlay.
#[derive(Clone, Copy)]
pub(crate) struct DeviceSyncStore {
    owner: Owner,
    port: Stored<Rc<dyn DeviceSyncPort>>,
    open: Signal<bool>,
    scope: Signal<SyncScope>,
    phase: Signal<SyncPhase>,
    peers: Signal<Vec<PairedPeer>>,
    ticket_input: Signal<String>,
    focus: Signal<SyncFocus>,
    editing: Signal<bool>,
    reveal: Signal<bool>,
}

impl DeviceSyncStore {
    pub(crate) fn new(port: Rc<dyn DeviceSyncPort>) -> Self {
        let initial = port.current_status();
        Self {
            owner: Owner::current(),
            port: stored(port),
            open: signal(false),
            scope: signal(initial.scope),
            phase: signal(initial.phase),
            peers: signal(initial.peers),
            ticket_input: signal(String::new()),
            focus: signal(SyncFocus::HostAction),
            editing: signal(false),
            reveal: signal(false),
        }
    }

    fn port(self) -> Rc<dyn DeviceSyncPort> {
        self.port.with(|p| Rc::clone(p))
    }

    fn focus_order(self) -> Vec<SyncFocus> {
        let mut order = vec![
            SyncFocus::TogglePlaylists,
            SyncFocus::ToggleFavorites,
            SyncFocus::ToggleHistory,
            SyncFocus::HostAction,
            SyncFocus::TicketInput,
            SyncFocus::ConnectAction,
        ];
        self.peers.with_untracked(|peers| {
            for peer in peers {
                order.push(SyncFocus::PeerSync(peer.endpoint_id.clone()));
                order.push(SyncFocus::PeerRemove(peer.endpoint_id.clone()));
            }
        });
        order.push(SyncFocus::Close);
        order
    }

    pub(crate) fn is_open(self) -> bool {
        self.owner.is_live() && self.open.get()
    }

    pub(crate) fn scope(self) -> SyncScope {
        if !self.owner.is_live() {
            return SyncScope::default();
        }
        self.scope.get()
    }

    pub(crate) fn phase(self) -> SyncPhase {
        if !self.owner.is_live() {
            return SyncPhase::Idle;
        }
        self.phase.get()
    }

    pub(crate) fn peers(self) -> Vec<PairedPeer> {
        if !self.owner.is_live() {
            return Vec::new();
        }
        self.peers.get()
    }

    pub(crate) fn focus(self) -> SyncFocus {
        if !self.owner.is_live() {
            return SyncFocus::HostAction;
        }
        self.focus.get()
    }

    pub(crate) fn editing(self) -> bool {
        self.owner.is_live() && self.editing.get()
    }

    pub(crate) fn reveal(self) -> bool {
        self.owner.is_live() && self.reveal.get()
    }

    pub(crate) fn ticket_input(self) -> String {
        if !self.owner.is_live() {
            return String::new();
        }
        self.ticket_input.get()
    }

    pub(crate) fn set_ticket_input(self, value: String) {
        if !self.owner.is_live() {
            return;
        }
        self.ticket_input.set(value);
    }

    pub(crate) fn begin_editing(self) {
        if !self.owner.is_live() {
            return;
        }
        self.focus.set(SyncFocus::TicketInput);
        self.editing.set(true);
    }

    pub(crate) fn end_editing(self) {
        if !self.owner.is_live() {
            return;
        }
        self.editing.set(false);
    }

    pub(crate) fn open(self) {
        if !self.owner.is_live() {
            return;
        }
        self.open.set(true);
        self.focus.set(SyncFocus::HostAction);
        self.editing.set(false);
        self.reveal.set(false);
        self.port().load_peers();
    }

    pub(crate) fn close(self) {
        if !self.owner.is_live() {
            return;
        }
        self.editing.set(false);
        self.open.set(false);
        self.port().cancel();
    }

    pub(crate) fn back(self) -> bool {
        if !self.is_open() {
            return false;
        }
        if self.editing.get_untracked() {
            self.editing.set(false);
            return true;
        }
        self.close();
        true
    }

    pub(crate) fn on_runtime_status(self, status: SyncStatus) {
        if !self.owner.is_live() {
            return;
        }
        if self.scope.get_untracked() != status.scope {
            self.scope.set(status.scope);
        }
        if self.phase.get_untracked() != status.phase {
            self.phase.set(status.phase);
        }
        let peers_changed = self.peers.with_untracked(|cur| *cur != status.peers);
        if peers_changed {
            self.peers.set(status.peers);
            let order = self.focus_order();
            let current = self.focus.get_untracked();
            if !order.contains(&current) {
                self.focus.set(SyncFocus::Close);
            }
        }
    }

    pub(crate) fn toggle_playlists(self) {
        if !self.owner.is_live() {
            return;
        }
        let mut scope = self.scope.get_untracked();
        scope.playlists = !scope.playlists;
        self.port().set_scope(scope);
    }

    pub(crate) fn toggle_favorites(self) {
        if !self.owner.is_live() {
            return;
        }
        let mut scope = self.scope.get_untracked();
        scope.favorites_and_organization = !scope.favorites_and_organization;
        self.port().set_scope(scope);
    }

    pub(crate) fn toggle_history(self) {
        if !self.owner.is_live() {
            return;
        }
        let mut scope = self.scope.get_untracked();
        scope.watch_history = !scope.watch_history;
        self.port().set_scope(scope);
    }

    pub(crate) fn toggle_host(self) {
        if !self.owner.is_live() {
            return;
        }
        match self.phase.get_untracked() {
            SyncPhase::StartingHost | SyncPhase::Hosting { .. } => self.port().cancel(),
            _ => self.port().start_host(default_device_name()),
        }
    }

    pub(crate) fn connect_or_cancel(self) {
        if !self.owner.is_live() {
            return;
        }
        self.editing.set(false);
        if matches!(self.phase.get_untracked(), SyncPhase::Connecting) {
            self.port().cancel();
            return;
        }
        let ticket = self.ticket_input.get_untracked();
        self.port().connect_ticket(ticket, default_device_name());
    }

    pub(crate) fn sync_peer(self, endpoint_id: &str) {
        if !self.owner.is_live() || matches!(self.phase.get_untracked(), SyncPhase::Connecting) {
            return;
        }
        self.port()
            .sync_peer(endpoint_id.to_owned(), default_device_name());
    }

    pub(crate) fn remove_peer(self, endpoint_id: String) {
        if !self.owner.is_live() {
            return;
        }
        self.port().remove_peer(endpoint_id);
    }

    pub(crate) fn key(self, action: Action) {
        if !self.owner.is_live() {
            return;
        }
        if self.editing.get_untracked() {
            if matches!(action, Action::Back) {
                self.editing.set(false);
            }
            return;
        }
        match action {
            Action::MoveUp | Action::MoveLeft => {
                self.reveal.set(true);
                let order = self.focus_order();
                let current = self.focus.get_untracked();
                let idx = order.iter().position(|f| f == &current).unwrap_or(0);
                let next = idx.saturating_sub(1);
                if let Some(target) = order.get(next) {
                    self.focus.set(target.clone());
                }
            }
            Action::MoveDown | Action::MoveRight => {
                self.reveal.set(true);
                let order = self.focus_order();
                let current = self.focus.get_untracked();
                let idx = order.iter().position(|f| f == &current).unwrap_or(0);
                let next = (idx + 1).min(order.len().saturating_sub(1));
                if let Some(target) = order.get(next) {
                    self.focus.set(target.clone());
                }
            }
            Action::Select => match self.focus.get_untracked() {
                SyncFocus::TogglePlaylists => self.toggle_playlists(),
                SyncFocus::ToggleFavorites => self.toggle_favorites(),
                SyncFocus::ToggleHistory => self.toggle_history(),
                SyncFocus::HostAction => self.toggle_host(),
                SyncFocus::TicketInput => self.begin_editing(),
                SyncFocus::ConnectAction => self.connect_or_cancel(),
                SyncFocus::PeerSync(id) => self.sync_peer(&id),
                SyncFocus::PeerRemove(id) => self.remove_peer(id),
                SyncFocus::Close => self.close(),
            },
            Action::Back => {
                self.close();
            }
            _ => {}
        }
    }
}

fn default_device_name() -> String {
    match crate::host::PLATFORM {
        iptv_core::capabilities::Platform::Android => tr("Android device").to_owned(),
        iptv_core::capabilities::Platform::Ipad => tr("iPad").to_owned(),
        iptv_core::capabilities::Platform::Macos => tr("Mac").to_owned(),
        iptv_core::capabilities::Platform::Windows => tr("Windows PC").to_owned(),
        iptv_core::capabilities::Platform::Linux => tr("Linux PC").to_owned(),
        iptv_core::capabilities::Platform::Unknown => tr("Patina device").to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use nsh_core::element::create_root;

    use super::*;

    #[derive(Default)]
    struct FakeSyncPort {
        events: RefCell<Vec<String>>,
        status: RefCell<SyncStatus>,
    }

    impl DeviceSyncPort for FakeSyncPort {
        fn current_status(&self) -> SyncStatus {
            self.status.borrow().clone()
        }
        fn load_peers(&self) {
            self.events.borrow_mut().push("load_peers".to_owned());
        }
        fn set_scope(&self, scope: SyncScope) {
            self.status.borrow_mut().scope = scope;
            self.events.borrow_mut().push(format!(
                "scope:{},{},{}",
                scope.playlists, scope.favorites_and_organization, scope.watch_history
            ));
        }
        fn start_host(&self, _device_name: String) {
            self.events.borrow_mut().push("start_host".to_owned());
        }
        fn connect_ticket(&self, ticket: String, _device_name: String) {
            self.events.borrow_mut().push(format!("connect:{ticket}"));
        }
        fn sync_peer(&self, endpoint_id: String, _device_name: String) {
            self.events
                .borrow_mut()
                .push(format!("sync_peer:{endpoint_id}"));
        }
        fn remove_peer(&self, endpoint_id: String) {
            self.events
                .borrow_mut()
                .push(format!("remove_peer:{endpoint_id}"));
        }
        fn cancel(&self) {
            self.events.borrow_mut().push("cancel".to_owned());
        }
    }

    #[test]
    fn open_navigate_edit_peers_and_close_dispatches_expected_port_calls() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = create_root(|| {
            let port = Rc::new(FakeSyncPort::default());
            let store = DeviceSyncStore::new(Rc::clone(&port) as Rc<dyn DeviceSyncPort>);
            assert!(!store.is_open());

            store.open();
            assert!(store.is_open());
            assert_eq!(store.focus(), SyncFocus::HostAction);

            // Receive a paired peer from runtime.
            store.on_runtime_status(SyncStatus {
                phase: SyncPhase::Idle,
                peers: vec![PairedPeer {
                    endpoint_id: "peer-1".to_owned(),
                    device_name: "Living Room TV".to_owned(),
                    relay_url: None,
                    last_synced_at: None,
                }],
                scope: SyncScope::ALL,
            });

            // HostAction -> Select starts hosting.
            store.key(Action::Select);
            // MoveDown -> TicketInput -> Select enters editing; Back exits editing without closing.
            store.key(Action::MoveDown);
            assert_eq!(store.focus(), SyncFocus::TicketInput);
            store.key(Action::Select);
            assert!(store.editing());
            assert!(store.back());
            assert!(!store.editing());
            assert!(store.is_open());

            // ConnectAction -> PeerSync("peer-1") -> PeerRemove("peer-1") -> Close.
            store.set_ticket_input("patina-sync:v1:synthetic".to_owned());
            store.key(Action::MoveDown);
            assert_eq!(store.focus(), SyncFocus::ConnectAction);
            store.key(Action::Select);
            store.key(Action::MoveDown);
            assert_eq!(store.focus(), SyncFocus::PeerSync("peer-1".to_owned()));
            store.key(Action::Select);
            store.key(Action::MoveDown);
            assert_eq!(store.focus(), SyncFocus::PeerRemove("peer-1".to_owned()));
            store.key(Action::Select);

            store.toggle_playlists();
            assert!(store.back());
            assert!(!store.is_open());

            let events = port.events.borrow().clone();
            assert_eq!(
                events,
                vec![
                    "load_peers",
                    "start_host",
                    "connect:patina-sync:v1:synthetic",
                    "sync_peer:peer-1",
                    "remove_peer:peer-1",
                    "scope:false,true,true",
                    "cancel",
                ]
            );
        });
        owner.dispose();
    }

    #[test]
    fn peer_removal_clamps_focus_and_connecting_guards_duplicate_syncs() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, store) = create_root(|| {
            let port = Rc::new(FakeSyncPort::default());
            let store = DeviceSyncStore::new(Rc::clone(&port) as Rc<dyn DeviceSyncPort>);
            store.open();
            store.on_runtime_status(SyncStatus {
                phase: SyncPhase::Idle,
                peers: vec![PairedPeer {
                    endpoint_id: "peer-a".to_owned(),
                    device_name: "TV".to_owned(),
                    relay_url: None,
                    last_synced_at: None,
                }],
                scope: SyncScope::ALL,
            });
            // Move focus onto PeerSync("peer-a").
            store.key(Action::MoveDown); // TicketInput
            store.key(Action::MoveDown); // ConnectAction
            store.key(Action::MoveDown); // PeerSync("peer-a")
            assert_eq!(store.focus(), SyncFocus::PeerSync("peer-a".to_owned()));

            // Removing that peer clamps focus safely to Close.
            store.on_runtime_status(SyncStatus {
                phase: SyncPhase::Connecting,
                peers: Vec::new(),
                scope: SyncScope::ALL,
            });
            assert_eq!(store.focus(), SyncFocus::Close);

            // While Connecting, sync_peer is ignored and connect_or_cancel cancels.
            store.sync_peer("peer-a");
            store.connect_or_cancel();
            assert_eq!(port.events.borrow().as_slice(), &["load_peers", "cancel"]);

            // While Hosting, toggle_host cancels instead of starting another host.
            store.on_runtime_status(SyncStatus {
                phase: SyncPhase::Hosting {
                    ticket: "patina-sync:v1:synthetic".to_owned(),
                    device_name: "TV".to_owned(),
                },
                peers: Vec::new(),
                scope: SyncScope::ALL,
            });
            store.toggle_host();
            assert_eq!(
                port.events.borrow().as_slice(),
                &["load_peers", "cancel", "cancel"]
            );
            store
        });
        owner.dispose();
        // Calling store methods after root disposal must be a safe no-op.
        store.on_runtime_status(SyncStatus::default());
        assert!(!store.is_open());
    }
}
