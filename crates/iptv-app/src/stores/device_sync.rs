//! Feature store for accountless peer-to-peer device sync (`library_ui/device_sync.rs`).
//!
//! Owns the screen's open/mode/QR/focus/input state using fine-grained signals
//! and relays runtime sync status snapshots, clipboard actions, and mobile
//! camera QR scanning via [`DeviceSyncPort`].

use std::rc::Rc;

use iptv_nav::Action;
pub(crate) use iptv_runtime::model::{PairedPeer, SyncFailure, SyncPhase, SyncScope, SyncStatus};
use nsh_core::prelude::*;

use crate::host::qr_scan::{self, QrScanResult};
use crate::kit::i18n::tr;
use crate::stores::ports::BoxFuture;

/// Sync scope category toggled from the Device Sync screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SyncCategory {
    Playlists,
    Favorites,
    History,
}

/// Device capabilities probed when Device Sync opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SyncCapabilities {
    pub(crate) can_scan_qr: bool,
    pub(crate) can_share: bool,
}

/// Pairing, mode, scope, and clipboard actions invoked from the Device Sync screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SyncAction {
    SetMode(SyncMode),
    ToggleScope(SyncCategory),
    ToggleHost,
    CopyCode,
    ShareCode,
    ToggleQr,
    PasteCode,
    ScanQr,
    BeginEditing,
    EndEditing,
    ConnectOrCancel,
}

/// Active workflow tab on the Device Sync screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SyncMode {
    /// Share this device's library by generating a pairing code and optional QR code.
    Share,
    /// Connect to another device by scanning its QR code or pasting its pairing code.
    Connect,
}

/// Snapshot of local UI flags for the Device Sync screen (excludes `mode` and
/// `notice`, which have dedicated fine-grained accessors so mode-card and
/// banner subscriptions stay isolated).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SyncUiState {
    pub(crate) show_qr: bool,
    pub(crate) copied: bool,
    pub(crate) is_tv: bool,
    pub(crate) share_available: bool,
    pub(crate) camera_available: bool,
    pub(crate) scanning_qr: bool,
}

/// Local UI status or feedback banner (separate from runtime [`SyncPhase`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SyncNotice {
    CodeCopied,
    CopyFailed,
    CodeShared,
    CodePasted,
    CodeScanned,
    ClipboardEmpty,
    ScanningQr,
    QrNoCodeFound,
    QrCameraDenied,
    QrCameraUnavailable,
    QrScanFailed,
}

impl SyncNotice {
    /// Whether this notice represents an error condition (styled with `ERROR` and `Alert` role).
    #[must_use]
    pub(crate) fn is_error(self) -> bool {
        matches!(
            self,
            Self::CopyFailed
                | Self::ClipboardEmpty
                | Self::QrNoCodeFound
                | Self::QrCameraDenied
                | Self::QrCameraUnavailable
                | Self::QrScanFailed
        )
    }
}

/// Focused control on the Device Sync screen, tracking paired peers by content
/// identity (`endpoint_id`) so removals never shift focus onto the wrong peer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SyncFocus {
    TogglePlaylists,
    ToggleFavorites,
    ToggleHistory,
    ModeShare,
    ModeConnect,
    HostAction,
    CopyCode,
    ShareCode,
    ToggleQr,
    ScanQr,
    PasteCode,
    TicketInput,
    ConnectAction,
    PeerSync(String),
    PeerRemove(String),
    Close,
}

/// Narrow runtime and device port for Device Sync operations.
pub(crate) trait DeviceSyncPort {
    fn current_status(&self) -> SyncStatus;
    fn load_peers(&self);
    fn set_scope(&self, scope: SyncScope);
    fn start_host(&self, device_name: String);
    fn connect_ticket(&self, ticket: String, device_name: String);
    fn sync_peer(&self, endpoint_id: String, device_name: String);
    fn remove_peer(&self, endpoint_id: String);
    fn cancel(&self);
    fn copy_clipboard(&self, text: String) -> BoxFuture<bool>;
    fn read_clipboard(&self) -> BoxFuture<String>;
    fn is_tv(&self) -> bool;
    fn capabilities(&self) -> BoxFuture<SyncCapabilities>;
    fn share_code(&self, text: String) -> BoxFuture<bool>;
    fn scan_qr_code(&self) -> BoxFuture<QrScanResult>;
    fn spawn(&self, task: BoxFuture<()>);
}

/// Live runtime and host adapter for [`DeviceSyncPort`].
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

    fn copy_clipboard(&self, text: String) -> BoxFuture<bool> {
        Box::pin(async move {
            !matches!(
                set_clipboard_text(text).await,
                nsh_core::element::ClipboardWrite::Failed
            )
        })
    }

    fn read_clipboard(&self) -> BoxFuture<String> {
        Box::pin(clipboard_text())
    }

    fn is_tv(&self) -> bool {
        nsh_core::prelude::idiom() == nsh_core::platform::Idiom::Tv
            || crate::wiring::device::host().form_factor == iptv_core::capabilities::FormFactor::Tv
    }

    fn capabilities(&self) -> BoxFuture<SyncCapabilities> {
        Box::pin(async {
            let (can_scan_qr, can_share) =
                (qr_scan::available().await, qr_scan::share_available().await);
            SyncCapabilities {
                can_scan_qr,
                can_share,
            }
        })
    }

    fn share_code(&self, text: String) -> BoxFuture<bool> {
        let title = tr("Patina pairing code").to_owned();
        Box::pin(qr_scan::share_ticket(title, text))
    }

    fn scan_qr_code(&self) -> BoxFuture<QrScanResult> {
        Box::pin(qr_scan::scan_ticket())
    }

    fn spawn(&self, task: BoxFuture<()>) {
        drop(spawn(task));
    }
}

/// Reactive store backing the Device Sync overlay.
#[derive(Clone, Copy)]
pub(crate) struct DeviceSyncStore {
    owner: Owner,
    port: Stored<Rc<dyn DeviceSyncPort>>,
    open: Signal<bool>,
    session_gen: Signal<u64>,
    mode: Signal<SyncMode>,
    scope: Signal<SyncScope>,
    phase: Signal<SyncPhase>,
    peers: Signal<Vec<PairedPeer>>,
    ticket_input: Signal<String>,
    show_qr: Signal<bool>,
    copied: Signal<bool>,
    share_available: Signal<bool>,
    camera_available: Signal<bool>,
    scanning_qr: Signal<bool>,
    notice: Signal<Option<SyncNotice>>,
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
            session_gen: signal(0),
            mode: signal(SyncMode::Share),
            scope: signal(initial.scope),
            phase: signal(initial.phase),
            peers: signal(initial.peers),
            ticket_input: signal(String::new()),
            show_qr: signal(false),
            copied: signal(false),
            share_available: signal(false),
            camera_available: signal(false),
            scanning_qr: signal(false),
            notice: signal(None),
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
        ];
        self.peers.with_untracked(|peers| {
            for peer in peers {
                order.push(SyncFocus::PeerSync(peer.endpoint_id.clone()));
                order.push(SyncFocus::PeerRemove(peer.endpoint_id.clone()));
            }
        });
        order.push(SyncFocus::ModeShare);
        order.push(SyncFocus::ModeConnect);
        match self.mode.get_untracked() {
            SyncMode::Share => {
                order.push(SyncFocus::HostAction);
                let (hosting, qr_available) = self.phase.with_untracked(|phase| match phase {
                    SyncPhase::Hosting { ticket, .. } => {
                        (true, iptv_sync::qr::encode_qr_svg(ticket).is_ok())
                    }
                    _ => (false, false),
                });
                if hosting {
                    order.push(SyncFocus::CopyCode);
                    if self.share_available.get_untracked() {
                        order.push(SyncFocus::ShareCode);
                    }
                    if qr_available {
                        order.push(SyncFocus::ToggleQr);
                    }
                }
            }
            SyncMode::Connect => {
                if self.camera_available.get_untracked() {
                    order.push(SyncFocus::ScanQr);
                }
                order.push(SyncFocus::PasteCode);
                order.push(SyncFocus::TicketInput);
                order.push(SyncFocus::ConnectAction);
            }
        }
        order.push(SyncFocus::Close);
        order
    }

    fn clamp_focus(self, fallback: SyncFocus) {
        let order = self.focus_order();
        let current = self.focus.get_untracked();
        if !order.contains(&current) {
            if order.contains(&fallback) {
                self.focus.set(fallback);
            } else {
                self.focus.set(SyncFocus::Close);
            }
        }
    }

    pub(crate) fn is_open(self) -> bool {
        self.owner.is_live() && self.open.get()
    }

    pub(crate) fn mode(self) -> SyncMode {
        if !self.owner.is_live() {
            return SyncMode::Share;
        }
        self.mode.get()
    }

    pub(crate) fn notice(self) -> Option<SyncNotice> {
        if !self.owner.is_live() {
            return None;
        }
        self.notice.get()
    }

    pub(crate) fn ui_state(self) -> SyncUiState {
        if !self.owner.is_live() {
            return SyncUiState {
                show_qr: false,
                copied: false,
                is_tv: false,
                share_available: false,
                camera_available: false,
                scanning_qr: false,
            };
        }
        SyncUiState {
            show_qr: self.show_qr.get(),
            copied: self.copied.get(),
            is_tv: self.port().is_tv(),
            share_available: self.share_available.get(),
            camera_available: self.camera_available.get(),
            scanning_qr: self.scanning_qr.get(),
        }
    }

    fn set_mode(self, mode: SyncMode) {
        if !self.owner.is_live() {
            return;
        }
        if self.mode.get_untracked() == mode {
            return;
        }
        self.editing.set(false);
        self.notice.set(None);
        self.mode.set(mode);
        let fallback = match mode {
            SyncMode::Share => SyncFocus::HostAction,
            SyncMode::Connect => SyncFocus::TicketInput,
        };
        self.clamp_focus(fallback);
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

    /// Returns the SVG markup for the currently hosted pairing ticket, if hosting.
    pub(crate) fn qr_svg(self) -> Option<String> {
        if !self.owner.is_live() {
            return None;
        }
        match self.phase.get() {
            SyncPhase::Hosting { ticket, .. } => iptv_sync::qr::encode_qr_svg(&ticket).ok(),
            _ => None,
        }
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
        self.notice.set(None);
        self.ticket_input.set(value);
    }

    fn begin_editing(self) {
        if !self.owner.is_live() {
            return;
        }
        self.mode.set(SyncMode::Connect);
        self.focus.set(SyncFocus::TicketInput);
        self.editing.set(true);
    }

    fn end_editing(self) {
        if !self.owner.is_live() {
            return;
        }
        self.editing.set(false);
    }

    pub(crate) fn open(self) {
        if !self.owner.is_live() {
            return;
        }
        let generation = self.session_gen.get_untracked().wrapping_add(1);
        self.session_gen.set(generation);
        self.open.set(true);
        self.mode.set(SyncMode::Share);
        self.focus.set(SyncFocus::HostAction);
        self.editing.set(false);
        self.reveal.set(false);
        self.show_qr.set(false);
        self.copied.set(false);
        self.scanning_qr.set(false);
        self.notice.set(None);
        self.port().load_peers();

        let port = self.port();
        self.port().spawn(Box::pin(async move {
            let caps = port.capabilities().await;
            if !self.owner.is_live() || self.session_gen.get_untracked() != generation {
                return;
            }
            let mut changed = false;
            if self.camera_available.get_untracked() != caps.can_scan_qr {
                self.camera_available.set(caps.can_scan_qr);
                changed = true;
            }
            if self.share_available.get_untracked() != caps.can_share {
                self.share_available.set(caps.can_share);
                changed = true;
            }
            if changed {
                self.clamp_focus(SyncFocus::HostAction);
            }
        }));
    }

    pub(crate) fn close(self) {
        if !self.owner.is_live() {
            return;
        }
        let generation = self.session_gen.get_untracked().wrapping_add(1);
        self.session_gen.set(generation);
        self.editing.set(false);
        self.scanning_qr.set(false);
        self.show_qr.set(false);
        self.copied.set(false);
        self.notice.set(None);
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
        let phase_changed = self.phase.with_untracked(|cur| *cur != status.phase);
        if phase_changed {
            match &status.phase {
                SyncPhase::Hosting { ticket, .. } => {
                    let can_qr = iptv_sync::qr::encode_qr_svg(ticket).is_ok();
                    self.show_qr.set(self.port().is_tv() && can_qr);
                }
                _ => {
                    self.show_qr.set(false);
                }
            }
            self.copied.set(false);
            if !matches!(status.phase, SyncPhase::Idle) {
                self.notice.set(None);
            }
            self.phase.set(status.phase);
            self.clamp_focus(SyncFocus::HostAction);
        }
        let peers_changed = self.peers.with_untracked(|cur| *cur != status.peers);
        if peers_changed {
            self.peers.set(status.peers);
            self.clamp_focus(SyncFocus::Close);
        }
    }

    fn toggle_scope(self, category: SyncCategory) {
        if !self.owner.is_live() {
            return;
        }
        let mut scope = self.scope.get_untracked();
        match category {
            SyncCategory::Playlists => scope.playlists = !scope.playlists,
            SyncCategory::Favorites => {
                scope.favorites_and_organization = !scope.favorites_and_organization;
            }
            SyncCategory::History => scope.watch_history = !scope.watch_history,
        }
        self.port().set_scope(scope);
    }

    fn toggle_host(self) {
        if !self.owner.is_live() {
            return;
        }
        self.notice.set(None);
        match self.phase.get_untracked() {
            SyncPhase::StartingHost | SyncPhase::Hosting { .. } | SyncPhase::Connecting => {
                self.port().cancel();
            }
            _ => {
                self.mode.set(SyncMode::Share);
                self.port().start_host(default_device_name());
            }
        }
    }

    pub(crate) fn perform(self, action: SyncAction) {
        match action {
            SyncAction::SetMode(mode) => self.set_mode(mode),
            SyncAction::ToggleScope(category) => self.toggle_scope(category),
            SyncAction::ToggleHost => self.toggle_host(),
            SyncAction::CopyCode => self.copy_ticket(),
            SyncAction::ShareCode => self.share_ticket(),
            SyncAction::ToggleQr => self.toggle_qr(),
            SyncAction::PasteCode => self.paste_ticket(),
            SyncAction::ScanQr => self.scan_qr(),
            SyncAction::BeginEditing => self.begin_editing(),
            SyncAction::EndEditing => self.end_editing(),
            SyncAction::ConnectOrCancel => self.connect_or_cancel(),
        }
    }

    fn copy_ticket(self) {
        if !self.owner.is_live() {
            return;
        }
        let ticket = self.phase.with_untracked(|phase| match phase {
            SyncPhase::Hosting { ticket, .. } => Some(ticket.clone()),
            _ => None,
        });
        let Some(ticket) = ticket else {
            return;
        };
        let generation = self.session_gen.get_untracked();
        let port = self.port();
        self.port().spawn(Box::pin(async move {
            let ok = port.copy_clipboard(ticket).await;
            if !self.owner.is_live() || self.session_gen.get_untracked() != generation {
                return;
            }
            if !matches!(self.phase.get_untracked(), SyncPhase::Hosting { .. }) {
                return;
            }
            if ok {
                self.copied.set(true);
                self.notice.set(Some(SyncNotice::CodeCopied));
            } else {
                self.copied.set(false);
                self.notice.set(Some(SyncNotice::CopyFailed));
            }
        }));
    }

    fn share_ticket(self) {
        if !self.owner.is_live() {
            return;
        }
        let ticket = self.phase.with_untracked(|phase| match phase {
            SyncPhase::Hosting { ticket, .. } => Some(ticket.clone()),
            _ => None,
        });
        let Some(ticket) = ticket else {
            return;
        };
        let generation = self.session_gen.get_untracked();
        let port = self.port();
        self.port().spawn(Box::pin(async move {
            let shared = port.share_code(ticket).await;
            if !self.owner.is_live() || self.session_gen.get_untracked() != generation {
                return;
            }
            if shared && matches!(self.phase.get_untracked(), SyncPhase::Hosting { .. }) {
                self.notice.set(Some(SyncNotice::CodeShared));
            }
        }));
    }

    fn toggle_qr(self) {
        if !self.owner.is_live() {
            return;
        }
        let can_qr = self.phase.with_untracked(|phase| match phase {
            SyncPhase::Hosting { ticket, .. } => iptv_sync::qr::encode_qr_svg(ticket).is_ok(),
            _ => false,
        });
        if !can_qr {
            return;
        }
        self.show_qr.set(!self.show_qr.get_untracked());
    }

    fn paste_ticket(self) {
        if !self.owner.is_live() {
            return;
        }
        let generation = self.session_gen.get_untracked();
        let port = self.port();
        self.port().spawn(Box::pin(async move {
            let text = port.read_clipboard().await;
            if !self.owner.is_live() || self.session_gen.get_untracked() != generation {
                return;
            }
            let trimmed = text.trim();
            if trimmed.is_empty() {
                self.notice.set(Some(SyncNotice::ClipboardEmpty));
                return;
            }
            self.editing.set(false);
            self.mode.set(SyncMode::Connect);
            self.ticket_input.set(trimmed.to_owned());
            self.focus.set(SyncFocus::ConnectAction);
            self.notice.set(Some(SyncNotice::CodePasted));
        }));
    }

    fn scan_qr(self) {
        if !self.owner.is_live() || self.scanning_qr.get_untracked() {
            return;
        }
        let generation = self.session_gen.get_untracked();
        self.editing.set(false);
        self.mode.set(SyncMode::Connect);
        self.scanning_qr.set(true);
        self.notice.set(Some(SyncNotice::ScanningQr));
        let port = self.port();
        self.port().spawn(Box::pin(async move {
            let result = port.scan_qr_code().await;
            if !self.owner.is_live() || self.session_gen.get_untracked() != generation {
                return;
            }
            self.scanning_qr.set(false);
            match result {
                QrScanResult::Code(code) => {
                    self.editing.set(false);
                    self.mode.set(SyncMode::Connect);
                    self.ticket_input.set(code);
                    self.focus.set(SyncFocus::ConnectAction);
                    self.notice.set(Some(SyncNotice::CodeScanned));
                }
                QrScanResult::Canceled => {
                    self.notice.set(None);
                }
                QrScanResult::PermissionDenied => {
                    self.notice.set(Some(SyncNotice::QrCameraDenied));
                }
                QrScanResult::Unavailable => {
                    self.camera_available.set(false);
                    self.clamp_focus(SyncFocus::TicketInput);
                    self.notice.set(Some(SyncNotice::QrCameraUnavailable));
                }
                QrScanResult::InvalidCode => {
                    self.notice.set(Some(SyncNotice::QrNoCodeFound));
                }
                QrScanResult::Failed => {
                    self.notice.set(Some(SyncNotice::QrScanFailed));
                }
            }
        }));
    }

    fn connect_or_cancel(self) {
        if !self.owner.is_live() {
            return;
        }
        self.editing.set(false);
        self.notice.set(None);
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
        self.editing.set(false);
        self.notice.set(None);
        self.mode.set(SyncMode::Connect);
        self.focus.set(SyncFocus::ConnectAction);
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
                SyncFocus::TogglePlaylists => self.toggle_scope(SyncCategory::Playlists),
                SyncFocus::ToggleFavorites => self.toggle_scope(SyncCategory::Favorites),
                SyncFocus::ToggleHistory => self.toggle_scope(SyncCategory::History),
                SyncFocus::ModeShare => self.set_mode(SyncMode::Share),
                SyncFocus::ModeConnect => self.set_mode(SyncMode::Connect),
                SyncFocus::HostAction => self.toggle_host(),
                SyncFocus::CopyCode => self.copy_ticket(),
                SyncFocus::ShareCode => self.share_ticket(),
                SyncFocus::ToggleQr => self.toggle_qr(),
                SyncFocus::ScanQr => self.scan_qr(),
                SyncFocus::PasteCode => self.paste_ticket(),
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
    use iptv_core::capabilities::{FormFactor, Platform};

    let form_factor = crate::wiring::device::host().form_factor;
    let label = match (crate::host::PLATFORM, form_factor) {
        (Platform::Android, FormFactor::Tv) => tr("Android TV"),
        (Platform::Android, FormFactor::Tablet) => tr("Android tablet"),
        (Platform::Android, FormFactor::Phone) => tr("Android phone"),
        (Platform::Android, _) => tr("Android device"),
        (Platform::Ipad, _) => tr("iPad"),
        (Platform::Macos, _) => tr("Mac"),
        (Platform::Windows, _) => tr("Windows PC"),
        (Platform::Linux, _) => tr("Linux PC"),
        (Platform::Unknown, _) => tr("Patina device"),
    };
    label.to_owned()
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::task::{Context, Waker};

    use nsh_core::element::create_root;

    use super::*;

    struct FakeSyncPort {
        events: RefCell<Vec<String>>,
        status: RefCell<SyncStatus>,
        clipboard: RefCell<String>,
        clipboard_write_ok: Cell<bool>,
        is_tv: Cell<bool>,
        share_available: Cell<bool>,
        camera_available: Cell<bool>,
        scan_result: RefCell<QrScanResult>,
        tasks: RefCell<Vec<BoxFuture<()>>>,
    }

    impl FakeSyncPort {
        fn drain_tasks(&self) {
            let waker = Waker::noop();
            let mut cx = Context::from_waker(waker);
            while !self.tasks.borrow().is_empty() {
                let pending = std::mem::take(&mut *self.tasks.borrow_mut());
                for mut task in pending {
                    let _ = task.as_mut().poll(&mut cx);
                }
            }
        }
    }

    impl Default for FakeSyncPort {
        fn default() -> Self {
            Self {
                events: RefCell::new(Vec::new()),
                status: RefCell::new(SyncStatus::default()),
                clipboard: RefCell::new(String::new()),
                clipboard_write_ok: Cell::new(true),
                is_tv: Cell::new(false),
                share_available: Cell::new(false),
                camera_available: Cell::new(false),
                scan_result: RefCell::new(QrScanResult::Canceled),
                tasks: RefCell::new(Vec::new()),
            }
        }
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
        fn copy_clipboard(&self, text: String) -> BoxFuture<bool> {
            let ok = self.clipboard_write_ok.get();
            if ok {
                *self.clipboard.borrow_mut() = text.clone();
            }
            self.events.borrow_mut().push(format!("copy:{text}"));
            Box::pin(async move { ok })
        }
        fn read_clipboard(&self) -> BoxFuture<String> {
            let text = self.clipboard.borrow().clone();
            Box::pin(async move { text })
        }
        fn is_tv(&self) -> bool {
            self.is_tv.get()
        }
        fn capabilities(&self) -> BoxFuture<SyncCapabilities> {
            let caps = SyncCapabilities {
                can_scan_qr: self.camera_available.get(),
                can_share: self.share_available.get(),
            };
            Box::pin(async move { caps })
        }
        fn share_code(&self, text: String) -> BoxFuture<bool> {
            self.events.borrow_mut().push(format!("share:{text}"));
            let available = self.share_available.get();
            Box::pin(async move { available })
        }
        fn scan_qr_code(&self) -> BoxFuture<QrScanResult> {
            let result = self.scan_result.borrow().clone();
            Box::pin(async move { result })
        }
        fn spawn(&self, task: BoxFuture<()>) {
            self.tasks.borrow_mut().push(task);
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
            assert_eq!(store.mode(), SyncMode::Share);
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

            // Switch to Connect mode and enter editing on TicketInput.
            store.set_mode(SyncMode::Connect);
            assert_eq!(store.mode(), SyncMode::Connect);
            assert_eq!(store.focus(), SyncFocus::TicketInput);
            store.key(Action::Select);
            assert!(store.editing());
            assert!(store.back());
            assert!(!store.editing());
            assert!(store.is_open());

            // ConnectAction -> MoveUp through PasteCode, ModeConnect, ModeShare, PeerRemove, PeerSync.
            store.set_ticket_input("patina-sync:v1:synthetic".to_owned());
            store.key(Action::MoveDown);
            assert_eq!(store.focus(), SyncFocus::ConnectAction);
            store.key(Action::Select);
            // Move up to PeerRemove("peer-1") then PeerSync("peer-1").
            store.key(Action::MoveUp); // TicketInput
            store.key(Action::MoveUp); // PasteCode
            store.key(Action::MoveUp); // ModeConnect
            store.key(Action::MoveUp); // ModeShare
            store.key(Action::MoveUp); // PeerRemove("peer-1")
            assert_eq!(store.focus(), SyncFocus::PeerRemove("peer-1".to_owned()));
            store.key(Action::MoveUp); // PeerSync("peer-1")
            assert_eq!(store.focus(), SyncFocus::PeerSync("peer-1".to_owned()));
            store.key(Action::Select);
            assert_eq!(store.mode(), SyncMode::Connect);
            assert_eq!(store.focus(), SyncFocus::ConnectAction);
            // Move back up to PeerRemove("peer-1") and remove it.
            store.key(Action::MoveUp); // TicketInput
            store.key(Action::MoveUp); // PasteCode
            store.key(Action::MoveUp); // ModeConnect
            store.key(Action::MoveUp); // ModeShare
            store.key(Action::MoveUp); // PeerRemove("peer-1")
            assert_eq!(store.focus(), SyncFocus::PeerRemove("peer-1".to_owned()));
            store.key(Action::Select);

            store.toggle_scope(SyncCategory::Playlists);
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
            // Move focus up onto PeerSync("peer-a") from HostAction.
            store.key(Action::MoveUp); // ModeConnect
            store.key(Action::MoveUp); // ModeShare
            store.key(Action::MoveUp); // PeerRemove("peer-a")
            store.key(Action::MoveUp); // PeerSync("peer-a")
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

    #[test]
    fn copy_qr_toggle_paste_and_camera_scan_lifecycle() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = create_root(|| {
            let port = Rc::new(FakeSyncPort::default());
            port.camera_available.set(true);
            port.share_available.set(true);
            let store = DeviceSyncStore::new(Rc::clone(&port) as Rc<dyn DeviceSyncPort>);
            store.open();
            port.drain_tasks();
            assert!(store.ui_state().camera_available);
            assert!(store.ui_state().share_available);

            // Hosting exposes CopyCode, ShareCode, and ToggleQr in Share mode.
            store.on_runtime_status(SyncStatus {
                phase: SyncPhase::Hosting {
                    ticket: "patina-sync:v1:synthetic".to_owned(),
                    device_name: "TV".to_owned(),
                },
                peers: Vec::new(),
                scope: SyncScope::ALL,
            });
            assert!(!store.ui_state().show_qr);
            assert!(!store.ui_state().copied);
            assert!(store.qr_svg().is_some());

            store.copy_ticket();
            port.drain_tasks();
            assert!(store.ui_state().copied);
            assert_eq!(store.notice(), Some(SyncNotice::CodeCopied));
            assert_eq!(port.clipboard.borrow().as_str(), "patina-sync:v1:synthetic");

            // Failed clipboard write reports CopyFailed and does not mark Copied.
            port.clipboard_write_ok.set(false);
            store.copy_ticket();
            port.drain_tasks();
            assert!(!store.ui_state().copied);
            assert_eq!(store.notice(), Some(SyncNotice::CopyFailed));
            port.clipboard_write_ok.set(true);

            store.share_ticket();
            port.drain_tasks();
            assert_eq!(store.notice(), Some(SyncNotice::CodeShared));

            // Canceled share leaves notice unchanged.
            port.share_available.set(false);
            store.share_ticket();
            port.drain_tasks();
            assert_eq!(store.notice(), Some(SyncNotice::CodeShared));
            port.share_available.set(true);

            store.toggle_qr();
            assert!(store.ui_state().show_qr);

            // On TV, starting hosting automatically opens the QR code for easy scanning.
            store.on_runtime_status(SyncStatus::default());
            assert!(!store.ui_state().show_qr);
            port.is_tv.set(true);
            store.on_runtime_status(SyncStatus {
                phase: SyncPhase::Hosting {
                    ticket: "patina-sync:v1:tv-ticket".to_owned(),
                    device_name: "Living Room TV".to_owned(),
                },
                peers: Vec::new(),
                scope: SyncScope::ALL,
            });
            assert!(store.ui_state().show_qr);

            // Oversized ticket that cannot fit in QR disables QR auto-open and toggle.
            store.on_runtime_status(SyncStatus {
                phase: SyncPhase::Hosting {
                    ticket: format!("patina-sync:v1:{}", "A".repeat(3200)),
                    device_name: "Living Room TV".to_owned(),
                },
                peers: Vec::new(),
                scope: SyncScope::ALL,
            });
            assert!(!store.ui_state().show_qr);
            store.toggle_qr();
            assert!(!store.ui_state().show_qr);
            port.is_tv.set(false);

            // Stopping host hides QR and clears copied flag.
            store.on_runtime_status(SyncStatus::default());
            assert!(!store.ui_state().show_qr);
            assert!(!store.ui_state().copied);

            // Paste from clipboard populates ticket input and focuses ConnectAction.
            store.set_mode(SyncMode::Connect);
            store.paste_ticket();
            port.drain_tasks();
            assert_eq!(store.ticket_input(), "patina-sync:v1:synthetic");
            assert_eq!(store.focus(), SyncFocus::ConnectAction);
            assert_eq!(store.notice(), Some(SyncNotice::CodePasted));

            // Empty clipboard reports ClipboardEmpty.
            port.clipboard.borrow_mut().clear();
            store.paste_ticket();
            port.drain_tasks();
            assert_eq!(store.notice(), Some(SyncNotice::ClipboardEmpty));

            // Scanning a QR code populates ticket_input even if user switched tabs mid-scan.
            *port.scan_result.borrow_mut() =
                QrScanResult::Code("patina-sync:v1:from-qr".to_owned());
            store.scan_qr();
            assert!(store.ui_state().scanning_qr);
            // Re-entrant scan_qr while busy is ignored.
            store.scan_qr();
            store.set_mode(SyncMode::Share);
            port.drain_tasks();
            assert!(!store.ui_state().scanning_qr);
            assert_eq!(store.mode(), SyncMode::Connect);
            assert_eq!(store.focus(), SyncFocus::ConnectAction);
            assert_eq!(store.ticket_input(), "patina-sync:v1:from-qr");
            assert_eq!(store.notice(), Some(SyncNotice::CodeScanned));

            *port.scan_result.borrow_mut() = QrScanResult::Canceled;
            store.scan_qr();
            port.drain_tasks();
            assert_eq!(store.notice(), None);

            *port.scan_result.borrow_mut() = QrScanResult::Failed;
            store.scan_qr();
            port.drain_tasks();
            assert_eq!(store.notice(), Some(SyncNotice::QrScanFailed));

            *port.scan_result.borrow_mut() = QrScanResult::InvalidCode;
            store.scan_qr();
            port.drain_tasks();
            assert_eq!(store.notice(), Some(SyncNotice::QrNoCodeFound));

            *port.scan_result.borrow_mut() = QrScanResult::PermissionDenied;
            store.scan_qr();
            port.drain_tasks();
            assert_eq!(store.notice(), Some(SyncNotice::QrCameraDenied));

            *port.scan_result.borrow_mut() = QrScanResult::Unavailable;
            store.scan_qr();
            port.drain_tasks();
            assert!(!store.ui_state().camera_available);
            assert_eq!(store.notice(), Some(SyncNotice::QrCameraUnavailable));

            // Closing before an in-flight paste or scan completes drops the stale result.
            *port.clipboard.borrow_mut() = "patina-sync:v1:stale".to_owned();
            store.paste_ticket();
            *port.scan_result.borrow_mut() =
                QrScanResult::Code("patina-sync:v1:stale-qr".to_owned());
            store.scan_qr();
            store.close();
            port.drain_tasks();
            assert_eq!(store.ticket_input(), "patina-sync:v1:from-qr");
        });
        owner.dispose();
    }
}
