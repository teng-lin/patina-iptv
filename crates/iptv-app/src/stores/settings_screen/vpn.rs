//! In-app VPN setup, server picker, DNS presets, and TV phone-handoff state for [`SettingsStore`].

use std::net::{IpAddr, Ipv4Addr};
use std::rc::Rc;

use futures_util::StreamExt;

use crate::host::qr_scan::ScannerEvent;
use crate::host::vpn::{ImportResult, PendingImport, VpnCommand, VpnReply};
use crate::host::vpn_handoff::HandoffSession;
use crate::kit::i18n::{tr, trf};
use crate::kit::qr_scanner::QrCameraState;

use super::{Key, SettingsStore};

pub(super) const DNS_PRESETS: &[(IpAddr, &str)] = &[
    (IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), "1.1.1.1"),
    (IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), "8.8.8.8"),
    (IpAddr::V4(Ipv4Addr::new(9, 9, 9, 9)), "9.9.9.9"),
];

/// Consolidated VPN UI snapshot projected to `screens/settings_view/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VpnUiView {
    /// Focused button (`0..=3`) when the VPN is `Blocked`, else `None`.
    pub(crate) blocked: Option<u8>,
    pub(crate) editor: Option<VpnEditorView>,
}

/// Active VPN editor overlay state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum VpnEditorView {
    Link {
        title: String,
        placeholder: &'static str,
        text: String,
        note: String,
    },
    PhoneSetup {
        short_url: String,
        qr_svg: String,
        expired: bool,
        error: Option<String>,
        focus: usize,
    },
    ScanQr {
        camera: QrCameraState,
        asks: u64,
        checking: bool,
        error: Option<String>,
        focus: usize,
    },
    ServerPicker {
        title: String,
        subtitle: String,
        options: Vec<(String, String)>,
        selected: usize,
        focus: usize,
        /// When `is_import`, `Some(0)` = Cancel, `Some(1)` = Save, `Some(2)` = Save and turn on.
        footer_focus: Option<usize>,
        is_import: bool,
    },
}

/// Actions dispatched from the VPN editors and blocked banner via `EditorAction::Vpn`.
pub(crate) enum VpnAction {
    Cancel,
    SetLinkText(String),
    SubmitLink,
    ExtendPhoneSetup,
    RestartPhoneSetup,
    ScannerEvent(ScannerEvent),
    AllowCamera,
    RescanQr,
    FallbackEnterLink,
    PickServer(usize),
    SaveImport { turn_on: bool },
    RetryNow,
    TurnOffVpn,
    OpenVpnSettings,
    OpenBlockedSwitchServer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LinkMode {
    Import,
    CustomDns,
    CertPin,
}

fn parse_cert_pin_hex(text: &str) -> Option<[u8; 32]> {
    let mut hex = [0u8; 64];
    let mut len = 0usize;
    for b in text.bytes() {
        if b == b':' {
            continue;
        }
        if !b.is_ascii_hexdigit() || len >= 64 {
            return None;
        }
        hex[len] = b;
        len += 1;
    }
    if len != 64 {
        return None;
    }
    let hex_str = std::str::from_utf8(&hex).ok()?;
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex_str[i * 2..i * 2 + 2], 16).ok()?;
    }
    (out != [0; 32]).then_some(out)
}

pub(super) enum VpnFlow {
    EnterLink {
        text: String,
        error: Option<String>,
        busy: bool,
        mode: LinkMode,
    },
    PhoneSetup {
        short_url: String,
        qr_svg: String,
        expired: bool,
        error: Option<String>,
        focus: usize,
        session: Option<HandoffSession>,
    },
    ScanQr {
        camera: QrCameraState,
        asks: u64,
        checking: bool,
        error: Option<String>,
        focus: usize,
    },
    ServerPicker {
        pending: Option<PendingImport>,
        servers: Vec<(String, &'static str)>,
        selected: usize,
        focus: usize,
        footer_focus: Option<usize>,
        skipped: usize,
        replace: bool,
    },
    DnsPicker {
        current: Option<IpAddr>,
        focus: usize,
    },
}

pub(super) trait VpnControls {
    fn vpn_ui_inner(&self) -> VpnUiView;
    fn refresh_vpn_summary(&self);
    fn vpn_flow_active(&self) -> bool;
    fn vpn_editing_text(&self) -> bool;
    fn clear_vpn_flow(&self);
    fn open_vpn_enter_link(&self, custom_dns: bool);
    fn open_vpn_cert_pin(&self);
    fn open_vpn_server_picker_cached(&self);
    fn open_vpn_dns_picker(&self);
    fn open_vpn_phone_setup(&self);
    fn open_vpn_scan_qr(&self);
    fn present_pending_import(&self, pending: PendingImport);
    fn vpn_action_inner(&self, action: VpnAction);
    fn vpn_key(&self, key: Key);
    fn vpn_banner_key(&self, key: Key) -> bool;
}

impl SettingsStore {
    fn set_vpn_flow(&self, flow: Option<VpnFlow>) {
        self.vpn_flow.with(|f| *f.borrow_mut() = flow);
        self.next_vpn_flow();
        self.redraw_vpn();
    }

    /// Redraws the VPN overlay without retiring pending work.
    fn redraw_vpn(&self) {
        self.vpn_version.update(|v| *v = v.wrapping_add(1));
    }

    pub(super) fn next_vpn_flow(&self) {
        self.vpn_flow_epoch.try_with(|e| *e = e.wrapping_add(1));
    }

    /// True only when `ticket` is still current, Settings is still on the same
    /// page (`page`), and the original editor kind still matches.
    fn can_open_vpn_overlay(
        &self,
        ticket: super::VpnTicket,
        page: Option<&str>,
        editor: Option<super::EditorKind>,
    ) -> bool {
        self.vpn_ticket_current(ticket)
            && self.current_page_key() == page
            && self.vpn_overlay().0 == editor
    }
}

impl VpnControls for SettingsStore {
    fn vpn_ui_inner(&self) -> VpnUiView {
        self.revision.get();
        self.vpn_version.get();
        let blocked = (self.port().vpn_state() == iptv_core::vpn::VpnState::Blocked)
            .then(|| self.vpn_banner_focus.get().min(3));
        let editor = self.vpn_flow.with(|f| match &*f.borrow() {
            Some(VpnFlow::EnterLink {
                text,
                error,
                busy,
                mode,
            }) => Some(VpnEditorView::Link {
                title: match mode {
                    LinkMode::CustomDns => tr("Custom DNS server").to_owned(),
                    LinkMode::CertPin => tr("Certificate pin (SHA-256)").to_owned(),
                    LinkMode::Import => tr("Enter VPN link").to_owned(),
                },
                placeholder: match mode {
                    LinkMode::CustomDns => "1.1.1.1",
                    LinkMode::CertPin => tr("64-character hex SHA-256 (leave blank to clear)"),
                    LinkMode::Import => tr("https://… or vless:// / ss:// / hy2://"),
                },
                text: text.clone(),
                note: if *busy {
                    tr("Checking link…").to_owned()
                } else {
                    error.clone().unwrap_or_default()
                },
            }),
            Some(VpnFlow::PhoneSetup {
                short_url,
                qr_svg,
                expired,
                error,
                focus,
                ..
            }) => Some(VpnEditorView::PhoneSetup {
                short_url: short_url.clone(),
                qr_svg: qr_svg.clone(),
                expired: *expired,
                error: error.clone(),
                focus: *focus,
            }),
            Some(VpnFlow::ScanQr {
                camera,
                asks,
                checking,
                error,
                focus,
            }) => Some(VpnEditorView::ScanQr {
                camera: *camera,
                asks: *asks,
                checking: *checking,
                error: error.clone(),
                focus: *focus,
            }),
            Some(VpnFlow::ServerPicker {
                pending,
                servers,
                selected,
                focus,
                footer_focus,
                skipped,
                ..
            }) => {
                let is_import = pending.is_some();
                let title = if is_import && servers.len() <= 1 {
                    tr("Save VPN profile").to_owned()
                } else {
                    tr("Choose server").to_owned()
                };
                let subtitle = if is_import {
                    let count = servers.len().to_string();
                    if *skipped > 0 {
                        let skipped_str = skipped.to_string();
                        trf(
                            "{count} servers ready ({skipped} unsupported skipped)",
                            &[
                                ("count", count.as_str().into()),
                                ("skipped", skipped_str.as_str().into()),
                            ],
                        )
                    } else if servers.len() == 1 {
                        tr("Ready to save on this device.").to_owned()
                    } else {
                        trf("{count} servers ready", &[("count", count.as_str().into())])
                    }
                } else {
                    tr("Select a server to switch.").to_owned()
                };
                Some(VpnEditorView::ServerPicker {
                    title,
                    subtitle,
                    options: servers
                        .iter()
                        .map(|(label, proto)| (label.clone(), (*proto).to_owned()))
                        .collect(),
                    selected: *selected,
                    focus: *focus,
                    footer_focus: *footer_focus,
                    is_import,
                })
            }
            Some(VpnFlow::DnsPicker { current, focus }) => {
                let mut options: Vec<(String, String)> = DNS_PRESETS
                    .iter()
                    .map(|(_, label)| ((*label).to_owned(), String::new()))
                    .collect();
                options.push((tr("Custom IP…").to_owned(), String::new()));
                let selected = current
                    .and_then(|ip| DNS_PRESETS.iter().position(|(p, _)| *p == ip))
                    .unwrap_or(DNS_PRESETS.len());
                Some(VpnEditorView::ServerPicker {
                    title: tr("DNS server").to_owned(),
                    subtitle: tr("Used inside the VPN tunnel.").to_owned(),
                    options,
                    selected,
                    focus: *focus,
                    footer_focus: None,
                    is_import: false,
                })
            }
            None => None,
        });
        VpnUiView { blocked, editor }
    }

    fn refresh_vpn_summary(&self) {
        let store = *self;
        let port = self.port();
        let task = port.vpn_command(VpnCommand::InspectSummary);
        self.tasks().spawn(Box::pin(async move {
            if let VpnReply::Summary(summary) = task.await
                && store.owner.is_live()
            {
                store.vpn_summary.set(summary);
                store.on_external_changed();
            }
        }));
    }

    fn vpn_flow_active(&self) -> bool {
        self.vpn_flow.with(|f| f.borrow().is_some())
    }

    fn vpn_editing_text(&self) -> bool {
        self.vpn_flow
            .with(|f| matches!(&*f.borrow(), Some(VpnFlow::EnterLink { .. })))
    }

    fn clear_vpn_flow(&self) {
        let had = self.vpn_flow.with(|f| f.borrow_mut().take().is_some());
        self.next_vpn_flow();
        if had {
            self.redraw_vpn();
        }
    }

    fn open_vpn_enter_link(&self, custom_dns: bool) {
        self.set_vpn_flow(Some(VpnFlow::EnterLink {
            text: String::new(),
            error: None,
            busy: false,
            mode: if custom_dns {
                LinkMode::CustomDns
            } else {
                LinkMode::Import
            },
        }));
    }

    fn open_vpn_cert_pin(&self) {
        let current = self
            .vpn_summary
            .get_untracked()
            .cert_pin
            .map(|pin| {
                use std::fmt::Write as _;
                let mut hex = String::with_capacity(64);
                for byte in pin {
                    let _ = write!(hex, "{byte:02x}");
                }
                hex
            })
            .unwrap_or_default();
        self.set_vpn_flow(Some(VpnFlow::EnterLink {
            text: current,
            error: None,
            busy: false,
            mode: LinkMode::CertPin,
        }));
    }

    fn open_vpn_server_picker_cached(&self) {
        let summary = self.vpn_summary.get_untracked();
        if summary.servers.is_empty() {
            self.port().notify_raw(tr("No cached servers to switch."));
            return;
        }
        let selected = summary
            .selected_server
            .unwrap_or(0)
            .min(summary.servers.len() - 1);
        self.set_vpn_flow(Some(VpnFlow::ServerPicker {
            pending: None,
            servers: summary.servers,
            selected,
            focus: selected,
            footer_focus: None,
            skipped: 0,
            replace: true,
        }));
    }

    fn open_vpn_dns_picker(&self) {
        let current = self.vpn_summary.get_untracked().dns;
        let focus = current
            .and_then(|ip| DNS_PRESETS.iter().position(|(p, _)| *p == ip))
            .unwrap_or(0);
        self.set_vpn_flow(Some(VpnFlow::DnsPicker { current, focus }));
    }

    fn open_vpn_phone_setup(&self) {
        let store = *self;
        let port = self.port();
        self.next_vpn_flow();
        let start = self.vpn_ticket();
        let start_page = self.current_page_key();
        let start_editor = self.vpn_overlay().0;
        let task = port.vpn_command(VpnCommand::StartPhoneHandoff);
        self.tasks().spawn(Box::pin(async move {
            let VpnReply::Handoff(Some(mut session)) = task.await else {
                if store.can_open_vpn_overlay(start, start_page, start_editor) {
                    port.notify_raw(tr("Could not start local Wi-Fi setup."));
                }
                return;
            };
            if !store.can_open_vpn_overlay(start, start_page, start_editor) {
                return;
            }
            let short_url = session.short_url.clone();
            let qr_svg = session.qr_svg.clone();
            let mut incoming =
                std::mem::replace(&mut session.incoming, futures_channel::mpsc::unbounded().1);
            let expired =
                std::mem::replace(&mut session.expired, futures_channel::oneshot::channel().1);
            store.set_vpn_flow(Some(VpnFlow::PhoneSetup {
                short_url,
                qr_svg,
                expired: false,
                error: None,
                focus: 0,
                session: Some(session),
            }));
            let handoff = store.vpn_ticket();

            let port_rx = Rc::clone(&port);
            store.tasks().spawn(Box::pin(async move {
                let mut expired = std::pin::pin!(expired);
                loop {
                    let next = futures_util::future::select(incoming.next(), &mut expired).await;
                    match next {
                        futures_util::future::Either::Left((Some(mut sub), _)) => {
                            if !store.vpn_ticket_current(handoff) {
                                sub.respond(Err(tr("Setup was closed.").to_owned()));
                                break;
                            }
                            let payload = std::mem::take(&mut sub.payload);
                            let VpnReply::Import(res) =
                                port_rx.vpn_command(VpnCommand::ImportRaw(payload)).await
                            else {
                                sub.respond(Err(tr("Setup failed.").to_owned()));
                                break;
                            };
                            if !store.vpn_ticket_current(handoff) {
                                sub.respond(Err(tr("Setup was closed.").to_owned()));
                                break;
                            }
                            match res {
                                ImportResult::Ready(pending) => {
                                    sub.respond(Ok(()));
                                    store.present_pending_import(pending);
                                    break;
                                }
                                ImportResult::Failed(msg) => {
                                    sub.respond(Err(msg.clone()));
                                    store.vpn_flow.with(|f| {
                                        if let Some(VpnFlow::PhoneSetup { error, .. }) =
                                            &mut *f.borrow_mut()
                                        {
                                            *error = Some(msg);
                                        }
                                    });
                                    store.redraw_vpn();
                                }
                                ImportResult::Canceled => {
                                    sub.respond(Err(tr("Canceled.").to_owned()));
                                }
                            }
                        }
                        futures_util::future::Either::Left((None, _)) => break,
                        futures_util::future::Either::Right((Ok(()), _)) => {
                            if store.vpn_ticket_current(handoff) {
                                store.vpn_flow.with(|f| {
                                    if let Some(VpnFlow::PhoneSetup {
                                        expired, session, ..
                                    }) = &mut *f.borrow_mut()
                                    {
                                        *expired = true;
                                        *session = None;
                                    }
                                });
                                store.redraw_vpn();
                            }
                            break;
                        }
                        futures_util::future::Either::Right((Err(_), _)) => break,
                    }
                }
            }));
        }));
    }

    fn open_vpn_scan_qr(&self) {
        self.set_vpn_flow(Some(VpnFlow::ScanQr {
            camera: QrCameraState::Live,
            asks: 0,
            checking: false,
            error: None,
            focus: 0,
        }));
    }

    fn present_pending_import(&self, pending: PendingImport) {
        let servers = pending.servers();
        let skipped = pending.skipped();
        let replace = self.vpn_summary.get_untracked().has_profile
            || self.port().vpn_state() != iptv_core::vpn::VpnState::MissingProfile;
        let footer_focus = (servers.len() <= 1).then_some(2);
        self.set_vpn_flow(Some(VpnFlow::ServerPicker {
            pending: Some(pending),
            servers,
            selected: 0,
            focus: 0,
            footer_focus,
            skipped,
            replace,
        }));
    }

    fn vpn_action_inner(&self, action: VpnAction) {
        let store = *self;
        match action {
            VpnAction::Cancel => {
                let typing = self.vpn_editing_text();
                self.clear_vpn_flow();
                if typing {
                    self.keyboard().dismiss_keyboard();
                }
            }
            VpnAction::SetLinkText(new_text) => {
                let was_checking = self.vpn_flow.with(|f| {
                    if let Some(VpnFlow::EnterLink {
                        text, error, busy, ..
                    }) = &mut *f.borrow_mut()
                    {
                        *text = new_text;
                        *error = None;
                        std::mem::replace(busy, false)
                    } else {
                        false
                    }
                });
                if was_checking {
                    // Editing the link abandons the check of the old text.
                    self.next_vpn_flow();
                }
                self.redraw_vpn();
            }
            VpnAction::SubmitLink => {
                let (text, mode, busy) = self.vpn_flow.with(|f| match &*f.borrow() {
                    Some(VpnFlow::EnterLink {
                        text, mode, busy, ..
                    }) => (text.clone(), *mode, *busy),
                    _ => (String::new(), LinkMode::Import, true),
                });
                if busy {
                    return;
                }
                if mode == LinkMode::CustomDns {
                    match text.trim().parse::<IpAddr>() {
                        Ok(ip) => {
                            self.keyboard().dismiss_keyboard();
                            self.clear_vpn_flow();
                            let port = self.port();
                            let task = port.vpn_command(VpnCommand::SetDns(ip));
                            self.tasks().spawn(Box::pin(async move {
                                if matches!(task.await, VpnReply::Ok(true)) && store.owner.is_live()
                                {
                                    store.refresh_vpn_summary();
                                }
                            }));
                        }
                        Err(_) => {
                            self.vpn_flow.with(|f| {
                                if let Some(VpnFlow::EnterLink { error, .. }) = &mut *f.borrow_mut()
                                {
                                    *error = Some(
                                        tr("Enter a valid IPv4 or IPv6 address (for example 1.1.1.1).")
                                            .to_owned(),
                                    );
                                }
                            });
                            self.redraw_vpn();
                        }
                    }
                    return;
                }
                if mode == LinkMode::CertPin {
                    let trimmed = text.trim();
                    let parsed = if trimmed.is_empty() {
                        Ok(None)
                    } else {
                        parse_cert_pin_hex(trimmed).map(Some).ok_or(())
                    };
                    match parsed {
                        Ok(pin) => {
                            self.keyboard().dismiss_keyboard();
                            self.clear_vpn_flow();
                            let port = self.port();
                            let task = port.vpn_command(VpnCommand::SetCertPin(pin));
                            self.tasks().spawn(Box::pin(async move {
                                if matches!(task.await, VpnReply::Ok(true)) && store.owner.is_live()
                                {
                                    store.refresh_vpn_summary();
                                }
                            }));
                        }
                        Err(()) => {
                            self.vpn_flow.with(|f| {
                                if let Some(VpnFlow::EnterLink { error, .. }) = &mut *f.borrow_mut()
                                {
                                    *error = Some(
                                        tr("Enter a 64-character hex SHA-256 fingerprint, or leave blank to clear.")
                                            .to_owned(),
                                    );
                                }
                            });
                            self.redraw_vpn();
                        }
                    }
                    return;
                }
                self.vpn_flow.with(|f| {
                    if let Some(VpnFlow::EnterLink { busy, error, .. }) = &mut *f.borrow_mut() {
                        *busy = true;
                        *error = None;
                    }
                });
                self.redraw_vpn();
                let submit = self.vpn_ticket();
                let port = self.port();
                let task = port.vpn_command(VpnCommand::ImportText(text));
                self.tasks().spawn(Box::pin(async move {
                    let VpnReply::Import(res) = task.await else {
                        return;
                    };
                    if !store.vpn_ticket_current(submit) {
                        return;
                    }
                    match res {
                        ImportResult::Ready(pending) => {
                            store.keyboard().dismiss_keyboard();
                            store.present_pending_import(pending);
                        }
                        ImportResult::Failed(msg) => {
                            store.vpn_flow.with(|f| {
                                if let Some(VpnFlow::EnterLink { busy, error, .. }) =
                                    &mut *f.borrow_mut()
                                {
                                    *busy = false;
                                    *error = Some(msg);
                                }
                            });
                            store.redraw_vpn();
                        }
                        ImportResult::Canceled => {
                            store.keyboard().dismiss_keyboard();
                            store.clear_vpn_flow();
                        }
                    }
                }));
            }
            VpnAction::ExtendPhoneSetup => {
                let extended = self.vpn_flow.with(|f| {
                    if let Some(VpnFlow::PhoneSetup { session, error, .. }) = &mut *f.borrow_mut()
                        && let Some(s) = session.as_ref()
                    {
                        s.extend();
                        *error = None;
                        true
                    } else {
                        false
                    }
                });
                if extended {
                    self.port().notify_raw(tr("Extended for 5 more minutes."));
                }
                self.redraw_vpn();
            }
            VpnAction::RestartPhoneSetup => {
                self.clear_vpn_flow();
                self.open_vpn_phone_setup();
            }
            VpnAction::ScannerEvent(event) => {
                enum Outcome {
                    Ignore,
                    Redraw,
                    Import(String),
                }
                let outcome = self.vpn_flow.with(|f| {
                    let Some(VpnFlow::ScanQr {
                        camera,
                        checking,
                        error,
                        focus,
                        ..
                    }) = &mut *f.borrow_mut()
                    else {
                        return Outcome::Ignore;
                    };
                    if *checking || error.is_some() {
                        return Outcome::Ignore;
                    }
                    match camera.apply(event) {
                        Some(code) => {
                            *checking = true;
                            *error = None;
                            *focus = 0;
                            Outcome::Import(code)
                        }
                        None => {
                            let max_focus = if *camera == QrCameraState::Denied {
                                2
                            } else {
                                1
                            };
                            *focus = (*focus).min(max_focus);
                            Outcome::Redraw
                        }
                    }
                });
                match outcome {
                    Outcome::Ignore => {}
                    Outcome::Redraw => self.redraw_vpn(),
                    Outcome::Import(code) => {
                        self.redraw_vpn();
                        let scan = self.vpn_ticket();
                        let port = self.port();
                        let task = port.vpn_command(VpnCommand::ImportText(code));
                        self.tasks().spawn(Box::pin(async move {
                            let VpnReply::Import(res) = task.await else {
                                return;
                            };
                            if !store.vpn_ticket_current(scan) {
                                return;
                            }
                            match res {
                                ImportResult::Ready(pending) => {
                                    store.present_pending_import(pending);
                                }
                                ImportResult::Failed(msg) => {
                                    store.vpn_flow.with(|f| {
                                        if let Some(VpnFlow::ScanQr {
                                            checking,
                                            error,
                                            focus,
                                            ..
                                        }) = &mut *f.borrow_mut()
                                        {
                                            *checking = false;
                                            *error = Some(msg);
                                            *focus = 0;
                                        }
                                    });
                                    store.redraw_vpn();
                                }
                                ImportResult::Canceled => {
                                    store.clear_vpn_flow();
                                }
                            }
                        }));
                    }
                }
            }
            VpnAction::AllowCamera => {
                let updated = self.vpn_flow.with(|f| {
                    if let Some(VpnFlow::ScanQr { asks, .. }) = &mut *f.borrow_mut() {
                        *asks = asks.wrapping_add(1);
                        true
                    } else {
                        false
                    }
                });
                if updated {
                    self.redraw_vpn();
                }
            }
            VpnAction::RescanQr => {
                let updated = self.vpn_flow.with(|f| {
                    if let Some(VpnFlow::ScanQr {
                        camera,
                        checking,
                        error,
                        focus,
                        ..
                    }) = &mut *f.borrow_mut()
                    {
                        *camera = QrCameraState::Live;
                        *checking = false;
                        *error = None;
                        *focus = 0;
                        true
                    } else {
                        false
                    }
                });
                if updated {
                    self.next_vpn_flow();
                    self.redraw_vpn();
                }
            }
            VpnAction::FallbackEnterLink => {
                self.clear_vpn_flow();
                self.open_vpn_enter_link(false);
            }
            VpnAction::PickServer(index) => {
                enum Outcome {
                    None,
                    SelectCached(usize),
                    SetDnsPreset(IpAddr),
                    OpenCustomDns,
                }
                let outcome = self.vpn_flow.with(|f| match &mut *f.borrow_mut() {
                    Some(VpnFlow::ServerPicker {
                        pending: Some(_),
                        servers,
                        selected,
                        focus,
                        ..
                    }) if index < servers.len() => {
                        *selected = index;
                        *focus = index;
                        Outcome::None
                    }
                    Some(VpnFlow::ServerPicker {
                        pending: None,
                        servers,
                        ..
                    }) if index < servers.len() => Outcome::SelectCached(index),
                    Some(VpnFlow::DnsPicker { .. }) => {
                        if let Some((ip, _)) = DNS_PRESETS.get(index) {
                            Outcome::SetDnsPreset(*ip)
                        } else {
                            Outcome::OpenCustomDns
                        }
                    }
                    _ => Outcome::None,
                });
                match outcome {
                    Outcome::None => self.redraw_vpn(),
                    Outcome::SelectCached(idx) => {
                        self.clear_vpn_flow();
                        let port = self.port();
                        let task = port.vpn_command(VpnCommand::SelectServer(idx));
                        self.tasks().spawn(Box::pin(async move {
                            if matches!(task.await, VpnReply::Ok(true)) && store.owner.is_live() {
                                store.refresh_vpn_summary();
                            }
                        }));
                    }
                    Outcome::SetDnsPreset(ip) => {
                        self.clear_vpn_flow();
                        let port = self.port();
                        let task = port.vpn_command(VpnCommand::SetDns(ip));
                        self.tasks().spawn(Box::pin(async move {
                            if matches!(task.await, VpnReply::Ok(true)) && store.owner.is_live() {
                                store.refresh_vpn_summary();
                            }
                        }));
                    }
                    Outcome::OpenCustomDns => {
                        self.open_vpn_enter_link(true);
                    }
                }
            }
            VpnAction::SaveImport { turn_on } => {
                let taken = self.vpn_flow.with(|f| {
                    let mut guard = f.borrow_mut();
                    match guard.take() {
                        Some(VpnFlow::ServerPicker {
                            pending: Some(pending),
                            selected,
                            replace,
                            ..
                        }) => Some((pending, selected, replace)),
                        other => {
                            *guard = other;
                            None
                        }
                    }
                });
                let Some((pending, selected, replace)) = taken else {
                    self.redraw_vpn();
                    return;
                };
                self.next_vpn_flow();
                self.redraw_vpn();
                let port = self.port();
                let task = port.vpn_command(VpnCommand::SavePending {
                    pending,
                    selected,
                    turn_on,
                    replace,
                });
                self.tasks().spawn(Box::pin(async move {
                    if matches!(task.await, VpnReply::Ok(true)) && store.owner.is_live() {
                        store.refresh_vpn_summary();
                    }
                }));
            }
            VpnAction::RetryNow => {
                let port = self.port();
                let task = port.vpn_command(VpnCommand::Retry);
                self.tasks().spawn(Box::pin(async move {
                    task.await;
                    if store.owner.is_live() {
                        store.on_external_changed();
                    }
                }));
            }
            VpnAction::TurnOffVpn => {
                let run = move || {
                    let port = store.port();
                    let task = port.vpn_command(VpnCommand::SetEnabled(false));
                    store.tasks().spawn(Box::pin(async move {
                        task.await;
                        if store.owner.is_live() {
                            store.on_external_changed();
                            store.refresh_vpn_summary();
                        }
                    }));
                };
                if self.needs_settings_pin() {
                    (self.hooks().protected_settings_if)(
                        Box::new(move || {
                            store.owner.is_live()
                                && store.port().vpn_state() == iptv_core::vpn::VpnState::Blocked
                        }),
                        Box::new(run),
                    );
                } else {
                    run();
                }
            }
            VpnAction::OpenVpnSettings => {
                self.last_page.set("vpn");
                self.open();
            }
            VpnAction::OpenBlockedSwitchServer => {
                self.last_page.set("vpn");
                self.open();
                if !self.is_open_untracked() {
                    // Parental PIN prompt is pending; let the user unlock Settings first.
                    return;
                }
                self.next_vpn_flow();
                let ticket = self.vpn_ticket();
                let start_page = self.current_page_key();
                let start_editor = self.vpn_overlay().0;
                let port = self.port();
                let task = port.vpn_command(VpnCommand::InspectSummary);
                self.tasks().spawn(Box::pin(async move {
                    if let VpnReply::Summary(summary) = task.await
                        && store.vpn_ticket_current(ticket)
                    {
                        let has_servers = !summary.servers.is_empty();
                        store.vpn_summary.set(summary);
                        store.on_external_changed();
                        if has_servers
                            && store.can_open_vpn_overlay(ticket, start_page, start_editor)
                        {
                            store.open_vpn_server_picker_cached();
                        }
                    }
                }));
            }
        }
    }

    fn vpn_key(&self, key: Key) {
        enum Kind {
            Link,
            Phone {
                expired: bool,
                focus: usize,
            },
            ScanQr {
                camera: QrCameraState,
                checking: bool,
                has_error: bool,
                focus: usize,
            },
            Picker {
                len: usize,
                focus: usize,
                footer_focus: Option<usize>,
                is_import: bool,
            },
            None,
        }
        let kind = self.vpn_flow.with(|f| match &*f.borrow() {
            Some(VpnFlow::EnterLink { .. }) => Kind::Link,
            Some(VpnFlow::PhoneSetup { expired, focus, .. }) => Kind::Phone {
                expired: *expired,
                focus: *focus,
            },
            Some(VpnFlow::ScanQr {
                camera,
                checking,
                error,
                focus,
                ..
            }) => Kind::ScanQr {
                camera: *camera,
                checking: *checking,
                has_error: error.is_some(),
                focus: *focus,
            },
            Some(VpnFlow::ServerPicker {
                pending,
                servers,
                focus,
                footer_focus,
                ..
            }) => Kind::Picker {
                len: servers.len(),
                focus: *focus,
                footer_focus: *footer_focus,
                is_import: pending.is_some(),
            },
            Some(VpnFlow::DnsPicker { focus, .. }) => Kind::Picker {
                len: DNS_PRESETS.len() + 1,
                focus: *focus,
                footer_focus: None,
                is_import: false,
            },
            None => Kind::None,
        });
        match kind {
            Kind::None => {}
            Kind::Link => {
                if key == Key::Back {
                    self.vpn_action_inner(VpnAction::Cancel);
                }
            }
            Kind::Phone { expired, focus } => match key {
                Key::Back => self.vpn_action_inner(VpnAction::Cancel),
                Key::Left | Key::Up if focus > 0 => {
                    self.vpn_flow.with(|f| {
                        if let Some(VpnFlow::PhoneSetup { focus: cur, .. }) = &mut *f.borrow_mut() {
                            *cur = cur.saturating_sub(1);
                        }
                    });
                    self.redraw_vpn();
                }
                Key::Right | Key::Down if focus < 2 => {
                    self.vpn_flow.with(|f| {
                        if let Some(VpnFlow::PhoneSetup { focus: cur, .. }) = &mut *f.borrow_mut() {
                            *cur = (*cur + 1).min(2);
                        }
                    });
                    self.redraw_vpn();
                }
                Key::Ok => match focus {
                    0 if expired => self.vpn_action_inner(VpnAction::RestartPhoneSetup),
                    0 => self.vpn_action_inner(VpnAction::ExtendPhoneSetup),
                    1 => self.vpn_action_inner(VpnAction::FallbackEnterLink),
                    _ => self.vpn_action_inner(VpnAction::Cancel),
                },
                _ => {}
            },
            Kind::ScanQr {
                camera,
                checking,
                has_error,
                focus,
            } => {
                let primary = !checking && (has_error || camera == QrCameraState::Denied);
                let max_focus = if primary { 2 } else { 1 };
                match key {
                    Key::Back => self.vpn_action_inner(VpnAction::Cancel),
                    Key::Left | Key::Up if focus > 0 => {
                        self.vpn_flow.with(|f| {
                            if let Some(VpnFlow::ScanQr { focus: cur, .. }) = &mut *f.borrow_mut() {
                                *cur = cur.saturating_sub(1);
                            }
                        });
                        self.redraw_vpn();
                    }
                    Key::Right | Key::Down if focus < max_focus => {
                        self.vpn_flow.with(|f| {
                            if let Some(VpnFlow::ScanQr { focus: cur, .. }) = &mut *f.borrow_mut() {
                                *cur = (*cur + 1).min(max_focus);
                            }
                        });
                        self.redraw_vpn();
                    }
                    Key::Ok => match (primary, focus) {
                        (true, 0) if has_error => self.vpn_action_inner(VpnAction::RescanQr),
                        (true, 0) => self.vpn_action_inner(VpnAction::AllowCamera),
                        (true, 1) | (false, 0) => {
                            self.vpn_action_inner(VpnAction::FallbackEnterLink)
                        }
                        _ => self.vpn_action_inner(VpnAction::Cancel),
                    },
                    _ => {}
                }
            }
            Kind::Picker {
                len,
                focus,
                footer_focus,
                is_import,
            } => match key {
                Key::Back => self.vpn_action_inner(VpnAction::Cancel),
                Key::Up => {
                    self.vpn_flow.with(|f| match &mut *f.borrow_mut() {
                        Some(VpnFlow::ServerPicker {
                            focus: cur,
                            footer_focus: ff,
                            ..
                        }) => {
                            if ff.take().is_none() && *cur > 0 {
                                *cur = cur.saturating_sub(1);
                            }
                        }
                        Some(VpnFlow::DnsPicker { focus: cur, .. }) if *cur > 0 => {
                            *cur = cur.saturating_sub(1);
                        }
                        _ => {}
                    });
                    self.redraw_vpn();
                }
                Key::Down => {
                    self.vpn_flow.with(|f| match &mut *f.borrow_mut() {
                        Some(VpnFlow::ServerPicker {
                            focus: cur,
                            footer_focus: ff,
                            ..
                        }) => {
                            if ff.is_none() {
                                if *cur + 1 < len {
                                    *cur += 1;
                                } else if is_import {
                                    *ff = Some(2);
                                }
                            }
                        }
                        Some(VpnFlow::DnsPicker { focus: cur, .. }) if *cur + 1 < len => {
                            *cur += 1;
                        }
                        _ => {}
                    });
                    self.redraw_vpn();
                }
                Key::Left if is_import => {
                    if let Some(btn) = footer_focus
                        && btn > 0
                    {
                        self.vpn_flow.with(|f| {
                            if let Some(VpnFlow::ServerPicker {
                                footer_focus: ff, ..
                            }) = &mut *f.borrow_mut()
                            {
                                *ff = Some(btn - 1);
                            }
                        });
                        self.redraw_vpn();
                    }
                }
                Key::Right if is_import => {
                    if let Some(btn) = footer_focus
                        && btn < 2
                    {
                        self.vpn_flow.with(|f| {
                            if let Some(VpnFlow::ServerPicker {
                                footer_focus: ff, ..
                            }) = &mut *f.borrow_mut()
                            {
                                *ff = Some(btn + 1);
                            }
                        });
                        self.redraw_vpn();
                    }
                }
                Key::Ok => {
                    if is_import {
                        match footer_focus {
                            Some(0) => self.vpn_action_inner(VpnAction::Cancel),
                            Some(1) => {
                                self.vpn_action_inner(VpnAction::SaveImport { turn_on: false })
                            }
                            Some(2) => {
                                self.vpn_action_inner(VpnAction::SaveImport { turn_on: true })
                            }
                            None => {
                                // Select server and move D-pad focus to the action bar so the
                                // user can choose Save (VPN off), Save and turn on, or Cancel.
                                self.vpn_action_inner(VpnAction::PickServer(focus));
                                self.vpn_flow.with(|f| {
                                    if let Some(VpnFlow::ServerPicker {
                                        footer_focus: ff, ..
                                    }) = &mut *f.borrow_mut()
                                    {
                                        *ff = Some(2);
                                    }
                                });
                                self.redraw_vpn();
                            }
                            _ => {}
                        }
                    } else {
                        self.vpn_action_inner(VpnAction::PickServer(focus));
                    }
                }
                _ => {}
            },
        }
    }

    fn vpn_banner_key(&self, key: Key) -> bool {
        if self.port().vpn_state() != iptv_core::vpn::VpnState::Blocked {
            return false;
        }
        match key {
            Key::Left => {
                self.vpn_banner_focus.update(|f| *f = f.saturating_sub(1));
                true
            }
            Key::Right => {
                self.vpn_banner_focus.update(|f| *f = (*f + 1).min(3));
                true
            }
            Key::Ok => {
                match self.vpn_banner_focus.get_untracked().min(3) {
                    0 => self.vpn_action_inner(VpnAction::OpenBlockedSwitchServer),
                    1 => self.vpn_action_inner(VpnAction::RetryNow),
                    2 => self.vpn_action_inner(VpnAction::TurnOffVpn),
                    _ => self.vpn_action_inner(VpnAction::OpenVpnSettings),
                }
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::sync::Arc;
    use std::task::{Context, Poll, Waker};

    use iptv_core::sports::mappings::{Entry, Priority, Subject, Target as MappingTarget};
    use iptv_core::vpn::VpnState;
    use iptv_library::{Playlist, SourceId};
    use iptv_presentation::settings::screen::Offer;
    use iptv_runtime::model::{GuideStatus, SaveError};
    use iptv_settings::{Settings, Value};
    use zeroize::Zeroizing;

    use crate::host::vpn::{CachedNode, VpnSummary};
    use crate::host::vpn_handoff::IncomingSubmission;
    use crate::stores::fakes::settings::FakeSettingsPort;
    use crate::stores::ports::{BoxFuture, KeyboardPort, NoticePort, StoreNotice, TaskPort};
    use crate::stores::settings_screen::SettingsPort;

    #[derive(Clone, Default)]
    struct TestTasks(Rc<RefCell<Vec<BoxFuture<()>>>>);
    impl TestTasks {
        fn run_until_stalled(&self) {
            let waker = Waker::noop();
            let mut cx = Context::from_waker(waker);
            for _ in 0..16 {
                let mut tasks = std::mem::take(&mut *self.0.borrow_mut());
                if tasks.is_empty() {
                    break;
                }
                let mut pending = Vec::new();
                for mut fut in tasks.drain(..) {
                    if matches!(fut.as_mut().poll(&mut cx), Poll::Pending) {
                        pending.push(fut);
                    }
                }
                self.0.borrow_mut().extend(pending);
            }
        }
    }
    impl TaskPort for TestTasks {
        fn spawn(&self, fut: BoxFuture<()>) {
            self.0.borrow_mut().push(fut);
        }
    }

    struct RecordingKeyboard(Rc<Cell<usize>>);
    impl KeyboardPort for RecordingKeyboard {
        fn dismiss_keyboard(&self) {
            self.0.set(self.0.get() + 1);
        }
    }

    struct NoNotices;
    impl NoticePort for NoNotices {
        fn notify(&self, _notice: StoreNotice) {}
    }

    type VpnHandler = Box<dyn Fn(VpnCommand) -> BoxFuture<VpnReply>>;

    struct VpnTestState {
        inner: FakeSettingsPort,
        handler: RefCell<VpnHandler>,
        notices: RefCell<Vec<String>>,
        commands: RefCell<Vec<String>>,
        pin_required: Cell<bool>,
    }

    struct VpnTestPort(Rc<VpnTestState>);

    impl SettingsPort for VpnTestPort {
        fn vpn_state(&self) -> VpnState {
            self.0.inner.vpn_state()
        }
        fn vpn_command(&self, cmd: VpnCommand) -> BoxFuture<VpnReply> {
            let tag = match &cmd {
                VpnCommand::InspectSummary => "InspectSummary".to_owned(),
                VpnCommand::SetEnabled(on) => format!("SetEnabled({on})"),
                VpnCommand::ImportText(t) => format!("ImportText({t})"),
                VpnCommand::ImportRaw(_) => "ImportRaw".to_owned(),
                VpnCommand::PasteClipboard => "PasteClipboard".to_owned(),
                VpnCommand::ImportFile => "ImportFile".to_owned(),
                VpnCommand::SavePending {
                    selected,
                    turn_on,
                    replace,
                    ..
                } => format!("SavePending({selected},{turn_on},{replace})"),
                VpnCommand::SelectServer(i) => format!("SelectServer({i})"),
                VpnCommand::UpdateServers => "UpdateServers".to_owned(),
                VpnCommand::SetDns(ip) => format!("SetDns({ip})"),
                VpnCommand::SetCertPin(pin) => match pin {
                    Some(_) => "SetCertPin(Some)".to_owned(),
                    None => "SetCertPin(None)".to_owned(),
                },
                VpnCommand::RemoveProfile => "RemoveProfile".to_owned(),
                VpnCommand::Retry => "Retry".to_owned(),
                VpnCommand::StartPhoneHandoff => "StartPhoneHandoff".to_owned(),
            };
            self.0.commands.borrow_mut().push(tag);
            (self.0.handler.borrow())(cmd)
        }
        fn mapping_catalog(&self) -> BoxFuture<Option<Vec<Entry>>> {
            self.0.inner.mapping_catalog()
        }
        fn set_mapping(
            &self,
            subject: Subject,
            target: MappingTarget,
            priority: Option<Priority>,
        ) -> BoxFuture<bool> {
            self.0.inner.set_mapping(subject, target, priority)
        }
        fn settings(&self) -> Arc<Settings> {
            self.0.inner.settings()
        }
        fn set_setting(&self, key: &str, value: Value) -> Result<(), SaveError> {
            self.0.inner.set_setting(key, value)
        }
        fn platform_offer(&self, key: &str) -> Offer {
            self.0.inner.platform_offer(key)
        }
        fn playlists(&self) -> Vec<Playlist> {
            self.0.inner.playlists()
        }
        fn toggle_playlist_enabled(&self, id: SourceId) -> BoxFuture<Result<(), bool>> {
            self.0.inner.toggle_playlist_enabled(id)
        }
        fn parental_settings_guard(
            &self,
            guard: iptv_runtime::parental::SettingsGuard<'_>,
        ) -> bool {
            let pin_required = self.0.pin_required.get();
            guard.requires_pin(
                iptv_runtime::parental::SettingsPinScope::from_settings(&self.settings()),
                pin_required,
                !pin_required,
            )
        }
        fn parental_content_closed(&self) {
            self.0.inner.parental_content_closed()
        }
        fn restore_is_pending(&self) -> bool {
            self.0.inner.restore_is_pending()
        }
        fn guide_status(&self) -> GuideStatus {
            self.0.inner.guide_status()
        }
        fn shown_source(&self) -> Option<SourceId> {
            self.0.inner.shown_source()
        }
        fn shown_sources(&self) -> Vec<SourceId> {
            self.0.inner.shown_sources()
        }
        fn shown_sources_summary(&self) -> Option<(usize, usize, usize)> {
            self.0.inner.shown_sources_summary()
        }
        fn clear_watch_history(&self) -> BoxFuture<bool> {
            self.0.inner.clear_watch_history()
        }
        fn refresh_watch_order(&self) {
            self.0.inner.refresh_watch_order()
        }
        fn update_guide_now(&self, on_done: Box<dyn FnOnce()>) -> bool {
            self.0.inner.update_guide_now(on_done)
        }
        fn clear_guide_data(&self, on_done: Box<dyn FnOnce(bool)>) -> bool {
            self.0.inner.clear_guide_data(on_done)
        }
        fn switch_all_playlists(&self) {
            self.0.inner.switch_all_playlists()
        }
        fn refresh_all_playlists(&self) {
            self.0.inner.refresh_all_playlists()
        }
        fn open_url(&self, url: &'static str) -> BoxFuture<bool> {
            self.0.inner.open_url(url)
        }
        fn run_diagnostics(&self, create_picker: bool, pacing: Vec<String>) {
            self.0.inner.run_diagnostics(create_picker, pacing)
        }
        fn system_never_matches_frame_rate(&self) -> bool {
            self.0.inner.system_never_matches_frame_rate()
        }
        fn is_linux(&self) -> bool {
            self.0.inner.is_linux()
        }
        fn text_factor(&self) -> f32 {
            self.0.inner.text_factor()
        }
        fn notify_raw(&self, message: &str) {
            self.0.notices.borrow_mut().push(message.to_owned());
        }
    }

    fn feed_pending(count: usize, skipped: usize) -> PendingImport {
        let nodes = (0..count)
            .map(|i| CachedNode {
                label: format!("Server {i}"),
                protocol: "VLESS",
                body: Zeroizing::new(format!("vless://node-{i}")),
            })
            .collect();
        PendingImport::Feed {
            url: None,
            nodes,
            skipped,
            dns: IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)),
        }
    }

    fn with_vpn_store(
        handler: impl Fn(VpnCommand) -> BoxFuture<VpnReply> + 'static,
        f: impl FnOnce(SettingsStore, Rc<VpnTestState>, Rc<Cell<usize>>, &TestTasks),
    ) {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let pool = TestTasks::default();
        let dismissed = Rc::new(Cell::new(0));
        let (owner, ()) = nsh_core::element::create_root(|| {
            let values = nsh_core::prelude::signal(Arc::new(Settings::default()));
            let inner = FakeSettingsPort::new(values);
            inner.vpn.set(VpnState::Off);
            let state = Rc::new(VpnTestState {
                inner,
                handler: RefCell::new(Box::new(handler)),
                notices: RefCell::new(Vec::new()),
                commands: RefCell::new(Vec::new()),
                pin_required: Cell::new(false),
            });
            let store = SettingsStore::new(
                VpnTestPort(Rc::clone(&state)),
                pool.clone(),
                NoNotices,
                RecordingKeyboard(Rc::clone(&dismissed)),
                crate::stores::fakes::settings::hooks(),
            );
            store.open();
            f(store, state, dismissed, &pool);
        });
        owner.dispose();
    }

    #[test]
    fn enter_link_and_custom_dns_flows_cover_validation_submit_and_cancel() {
        with_vpn_store(
            |cmd| match cmd {
                VpnCommand::ImportText(text) if text == "bad" => {
                    Box::pin(async { VpnReply::Import(ImportResult::Failed("Invalid".to_owned())) })
                }
                VpnCommand::ImportText(text) if text == "cancel" => {
                    Box::pin(async { VpnReply::Import(ImportResult::Canceled) })
                }
                VpnCommand::ImportText(_) => {
                    Box::pin(async { VpnReply::Import(ImportResult::Ready(feed_pending(2, 1))) })
                }
                VpnCommand::SetDns(_) => Box::pin(async { VpnReply::Ok(true) }),
                VpnCommand::InspectSummary => {
                    Box::pin(async { VpnReply::Summary(VpnSummary::default()) })
                }
                _ => Box::pin(async { VpnReply::Done }),
            },
            |store, state, dismissed, pool| {
                // Custom DNS validation error and success
                store.open_vpn_enter_link(true);
                assert!(store.vpn_flow_active());
                assert!(store.vpn_editing_text());
                store.vpn_action_inner(VpnAction::SetLinkText("not-an-ip".to_owned()));
                store.vpn_action_inner(VpnAction::SubmitLink);
                let Some(VpnEditorView::Link { note, .. }) = store.vpn_ui_inner().editor else {
                    panic!("expected Link editor");
                };
                assert!(note.contains("IPv4"), "{note}");

                store.vpn_action_inner(VpnAction::SetLinkText("8.8.8.8".to_owned()));
                store.vpn_action_inner(VpnAction::SubmitLink);
                pool.run_until_stalled();
                assert!(!store.vpn_flow_active());
                assert!(
                    state
                        .commands
                        .borrow()
                        .iter()
                        .any(|c| c == "SetDns(8.8.8.8)")
                );
                assert_eq!(dismissed.get(), 1);

                // Link import failure, cancel, and ready -> server picker
                store.open_vpn_enter_link(false);
                store.vpn_action_inner(VpnAction::SetLinkText("bad".to_owned()));
                store.vpn_action_inner(VpnAction::SubmitLink);
                pool.run_until_stalled();
                let Some(VpnEditorView::Link { note, .. }) = store.vpn_ui_inner().editor else {
                    panic!("expected Link editor after failure");
                };
                assert_eq!(note, "Invalid");

                store.vpn_action_inner(VpnAction::SetLinkText("cancel".to_owned()));
                store.vpn_action_inner(VpnAction::SubmitLink);
                pool.run_until_stalled();
                assert!(!store.vpn_flow_active());

                store.open_vpn_enter_link(false);
                store.vpn_action_inner(VpnAction::SetLinkText("vless://ok".to_owned()));
                store.vpn_action_inner(VpnAction::SubmitLink);
                pool.run_until_stalled();
                match store.vpn_ui_inner().editor {
                    Some(VpnEditorView::ServerPicker {
                        options,
                        is_import,
                        subtitle,
                        ..
                    }) => {
                        assert!(is_import);
                        assert_eq!(options.len(), 2);
                        assert!(subtitle.contains("2"));
                    }
                    other => panic!("expected ServerPicker, got {other:?}"),
                }

                // Back key on EnterLink cancels and dismisses keyboard
                store.open_vpn_enter_link(false);
                let before = dismissed.get();
                store.vpn_key(Key::Back);
                assert!(!store.vpn_flow_active());
                assert_eq!(dismissed.get(), before + 1);
            },
        );
    }

    #[test]
    fn server_picker_import_cached_and_dns_picker_dpad_navigation() {
        with_vpn_store(
            |cmd| match cmd {
                VpnCommand::SavePending { .. }
                | VpnCommand::SelectServer(_)
                | VpnCommand::SetDns(_) => Box::pin(async { VpnReply::Ok(true) }),
                VpnCommand::InspectSummary => Box::pin(async {
                    VpnReply::Summary(VpnSummary {
                        has_profile: true,
                        servers: vec![("Alpha".to_owned(), "VLESS"), ("Beta".to_owned(), "SS")],
                        selected_server: Some(1),
                        dns: Some(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))),
                        ..VpnSummary::default()
                    })
                }),
                _ => Box::pin(async { VpnReply::Done }),
            },
            |store, state, _dismissed, pool| {
                // Empty cached server picker emits notice
                store.open_vpn_server_picker_cached();
                assert!(!store.vpn_flow_active());
                assert!(!state.notices.borrow().is_empty());

                // Refresh summary, then open cached server picker & pick index 0
                store.refresh_vpn_summary();
                pool.run_until_stalled();
                store.open_vpn_server_picker_cached();
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::ServerPicker {
                        is_import: false,
                        selected: 1,
                        ..
                    })
                ));
                store.vpn_key(Key::Up);
                store.vpn_key(Key::Ok);
                pool.run_until_stalled();
                assert!(
                    state
                        .commands
                        .borrow()
                        .iter()
                        .any(|c| c == "SelectServer(0)")
                );

                // Import picker with 2 servers: navigate down to footer, Left to Save, Ok
                store.present_pending_import(feed_pending(2, 0));
                store.vpn_key(Key::Down); // focus server 1
                store.vpn_key(Key::Ok); // selects server 1, moves footer_focus to Some(2)
                store.vpn_key(Key::Left); // footer_focus -> Some(1) (Save)
                store.vpn_key(Key::Left); // footer_focus -> Some(0) (Cancel)
                store.vpn_key(Key::Right); // footer_focus -> Some(1) (Save)
                store.vpn_key(Key::Ok); // SaveImport { turn_on: false }
                pool.run_until_stalled();
                assert!(
                    state
                        .commands
                        .borrow()
                        .iter()
                        .any(|c| c.starts_with("SavePending(1,false,"))
                );

                // Single-server import: footer starts at Some(2) (Save and turn on)
                store.present_pending_import(feed_pending(1, 0));
                store.vpn_key(Key::Up); // leaves footer
                store.vpn_key(Key::Down); // returns to footer Some(2)
                store.vpn_key(Key::Ok); // SaveImport { turn_on: true }
                pool.run_until_stalled();
                assert!(
                    state
                        .commands
                        .borrow()
                        .iter()
                        .any(|c| c.starts_with("SavePending(0,true,"))
                );

                // DNS picker: select preset 1.1.1.1, then select Custom IP
                store.open_vpn_dns_picker();
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::ServerPicker { selected: 1, .. })
                ));
                store.vpn_action_inner(VpnAction::PickServer(0));
                pool.run_until_stalled();
                assert!(
                    state
                        .commands
                        .borrow()
                        .iter()
                        .any(|c| c == "SetDns(1.1.1.1)")
                );

                store.open_vpn_dns_picker();
                store.vpn_action_inner(VpnAction::PickServer(DNS_PRESETS.len()));
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::Link { .. })
                ));
            },
        );
    }

    #[test]
    fn phone_setup_handles_start_failure_extend_fallback_incoming_and_expiry() {
        let sessions: Rc<RefCell<Vec<Option<HandoffSession>>>> = Rc::new(RefCell::new(Vec::new()));
        let sessions_for_handler = Rc::clone(&sessions);
        with_vpn_store(
            move |cmd| match cmd {
                VpnCommand::StartPhoneHandoff => {
                    let next = sessions_for_handler.borrow_mut().remove(0);
                    Box::pin(async move { VpnReply::Handoff(next) })
                }
                VpnCommand::ImportRaw(bytes) => {
                    let res = match bytes.as_slice() {
                        b"bad" => ImportResult::Failed("Bad payload".to_owned()),
                        b"cancel" => ImportResult::Canceled,
                        _ => ImportResult::Ready(feed_pending(1, 0)),
                    };
                    Box::pin(async move { VpnReply::Import(res) })
                }
                _ => Box::pin(async { VpnReply::Done }),
            },
            |store, state, _dismissed, pool| {
                // Failed start emits notice
                sessions.borrow_mut().push(None);
                store.open_vpn_phone_setup();
                pool.run_until_stalled();
                assert!(!store.vpn_flow_active());
                assert!(!state.notices.borrow().is_empty());

                // Live session: extend, failed submission, canceled submission, ready submission
                let (inc_tx, inc_rx) = futures_channel::mpsc::unbounded();
                let (_exp_tx, exp_rx) = futures_channel::oneshot::channel();
                sessions
                    .borrow_mut()
                    .push(Some(HandoffSession::for_test(inc_rx, exp_rx)));
                store.open_vpn_phone_setup();
                pool.run_until_stalled();
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::PhoneSetup { expired: false, .. })
                ));

                // D-pad Right/Left/Ok on PhoneSetup (Extend)
                store.vpn_key(Key::Right);
                store.vpn_key(Key::Left);
                store.vpn_key(Key::Ok); // ExtendPhoneSetup
                assert!(state.notices.borrow().iter().any(|n| n.contains("5")));

                let (bad_sub, mut bad_reply) = IncomingSubmission::for_test(b"bad");
                inc_tx.unbounded_send(bad_sub).unwrap();
                pool.run_until_stalled();
                assert_eq!(
                    bad_reply.try_recv(),
                    Ok(Some(Err("Bad payload".to_owned())))
                );

                let (cancel_sub, mut cancel_reply) = IncomingSubmission::for_test(b"cancel");
                inc_tx.unbounded_send(cancel_sub).unwrap();
                pool.run_until_stalled();
                assert!(matches!(cancel_reply.try_recv(), Ok(Some(Err(_)))));

                let (ok_sub, mut ok_reply) = IncomingSubmission::for_test(b"good");
                inc_tx.unbounded_send(ok_sub).unwrap();
                pool.run_until_stalled();
                assert_eq!(ok_reply.try_recv(), Ok(Some(Ok(()))));
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::ServerPicker {
                        is_import: true,
                        ..
                    })
                ));

                // Expiration path + RestartPhoneSetup + FallbackEnterLink
                let (_inc_tx2, inc_rx2) = futures_channel::mpsc::unbounded();
                let (exp_tx2, exp_rx2) = futures_channel::oneshot::channel();
                let (_inc_tx3, inc_rx3) = futures_channel::mpsc::unbounded();
                let (_exp_tx3, exp_rx3) = futures_channel::oneshot::channel();
                sessions
                    .borrow_mut()
                    .push(Some(HandoffSession::for_test(inc_rx2, exp_rx2)));
                sessions
                    .borrow_mut()
                    .push(Some(HandoffSession::for_test(inc_rx3, exp_rx3)));
                store.open_vpn_phone_setup();
                pool.run_until_stalled();
                exp_tx2.send(()).unwrap();
                pool.run_until_stalled();
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::PhoneSetup { expired: true, .. })
                ));
                // Ok on expired focus 0 triggers RestartPhoneSetup
                store.vpn_key(Key::Ok);
                pool.run_until_stalled();
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::PhoneSetup { expired: false, .. })
                ));
                // Focus 1 -> FallbackEnterLink
                store.vpn_key(Key::Right);
                store.vpn_key(Key::Ok);
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::Link { .. })
                ));
            },
        );
    }

    #[test]
    fn blocked_banner_keys_dispatch_switch_retry_turn_off_and_open_settings() {
        with_vpn_store(
            |cmd| match cmd {
                VpnCommand::InspectSummary => Box::pin(async {
                    VpnReply::Summary(VpnSummary {
                        has_profile: true,
                        servers: vec![("Alpha".to_owned(), "VLESS")],
                        selected_server: Some(0),
                        ..VpnSummary::default()
                    })
                }),
                VpnCommand::Retry => Box::pin(async { VpnReply::Done }),
                VpnCommand::SetEnabled(_) => Box::pin(async { VpnReply::State(VpnState::Off) }),
                _ => Box::pin(async { VpnReply::Done }),
            },
            |store, state, _dismissed, pool| {
                // Not blocked -> returns false
                assert!(!store.vpn_banner_key(Key::Ok));

                state.inner.vpn.set(VpnState::Blocked);
                assert_eq!(store.vpn_ui_inner().blocked, Some(0));

                // Leave the summary queued, then replace the opening before
                // delivering it. It must not open a picker on the new page.
                assert!(store.vpn_banner_key(Key::Ok));
                store.close();
                store.open();
                pool.run_until_stalled();
                assert!(store.vpn_ui_inner().editor.is_none(), "retired opening");
                store.close();

                // The same opening can also acquire a different editor.
                assert!(store.vpn_banner_key(Key::Ok));
                store.open_vpn_enter_link(false);
                pool.run_until_stalled();
                assert!(
                    matches!(
                        store.vpn_ui_inner().editor,
                        Some(VpnEditorView::Link { .. })
                    ),
                    "retired flow"
                );
                store.close();

                // Focus 0 -> OpenBlockedSwitchServer
                assert!(store.vpn_banner_key(Key::Ok));
                pool.run_until_stalled();
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::ServerPicker {
                        is_import: false,
                        ..
                    })
                ));
                store.clear_vpn_flow();

                // Focus 1 -> RetryNow
                assert!(store.vpn_banner_key(Key::Right));
                assert!(store.vpn_banner_key(Key::Ok));
                pool.run_until_stalled();
                assert!(state.commands.borrow().iter().any(|c| c == "Retry"));

                // Focus 2 -> TurnOffVpn
                assert!(store.vpn_banner_key(Key::Right));
                assert!(store.vpn_banner_key(Key::Ok));
                pool.run_until_stalled();
                assert!(
                    state
                        .commands
                        .borrow()
                        .iter()
                        .any(|c| c == "SetEnabled(false)")
                );

                // Focus 3 -> OpenVpnSettings, Left moves back
                assert!(store.vpn_banner_key(Key::Right));
                assert!(store.vpn_banner_key(Key::Ok));
                assert!(store.vpn_banner_key(Key::Left));
                assert!(!store.vpn_banner_key(Key::Up));
            },
        );
    }

    #[test]
    fn cert_pin_flow_validates_sets_and_clears() {
        with_vpn_store(
            |cmd| match cmd {
                VpnCommand::InspectSummary => Box::pin(async {
                    VpnReply::Summary(VpnSummary {
                        has_profile: true,
                        supports_cert_pin: true,
                        ..VpnSummary::default()
                    })
                }),
                VpnCommand::SetCertPin(_) => Box::pin(async { VpnReply::Ok(true) }),
                _ => Box::pin(async { VpnReply::Done }),
            },
            |store, state, _dismissed, pool| {
                store.open_vpn_cert_pin();
                // Invalid pin shows inline error and sends nothing.
                store.vpn_action_inner(VpnAction::SetLinkText("not-a-pin".to_owned()));
                store.vpn_action_inner(VpnAction::SubmitLink);
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::Link { ref note, .. }) if !note.is_empty()
                ));
                assert!(
                    !state
                        .commands
                        .borrow()
                        .iter()
                        .any(|c| c.starts_with("SetCertPin"))
                );

                // Valid 64-char hex pin sends SetCertPin(Some) and closes editor.
                let pin = "ab".repeat(32);
                store.vpn_action_inner(VpnAction::SetLinkText(pin));
                store.vpn_action_inner(VpnAction::SubmitLink);
                pool.run_until_stalled();
                assert!(store.vpn_ui_inner().editor.is_none());
                assert!(
                    state
                        .commands
                        .borrow()
                        .iter()
                        .any(|c| c == "SetCertPin(Some)")
                );

                // Blank submission clears the pin via SetCertPin(None).
                store.open_vpn_cert_pin();
                store.vpn_action_inner(VpnAction::SetLinkText(String::new()));
                store.vpn_action_inner(VpnAction::SubmitLink);
                pool.run_until_stalled();
                assert!(
                    state
                        .commands
                        .borrow()
                        .iter()
                        .any(|c| c == "SetCertPin(None)")
                );
            },
        );
    }

    #[test]
    fn scan_qr_flow_handles_live_code_error_rescan_denied_unavailable_and_cancel() {
        with_vpn_store(
            |cmd| match cmd {
                VpnCommand::ImportText(text) if text == "bad-qr" => Box::pin(async {
                    VpnReply::Import(ImportResult::Failed("Not a VPN link".into()))
                }),
                VpnCommand::ImportText(text) if text == "vless://synthetic@example.invalid:443" => {
                    Box::pin(async {
                        VpnReply::Import(ImportResult::Ready(PendingImport::Direct {
                            raw: zeroize::Zeroizing::new(
                                b"vless://synthetic@example.invalid:443".to_vec(),
                            ),
                            protocol: "VLESS",
                        }))
                    })
                }
                _ => Box::pin(async { VpnReply::Done }),
            },
            |store, state, _dismissed, pool| {
                store.open_vpn_scan_qr();
                assert_eq!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::ScanQr {
                        camera: QrCameraState::Live,
                        asks: 0,
                        checking: false,
                        error: None,
                        focus: 0,
                    })
                );

                // Denied -> AllowCamera increments asks -> Live.
                store.vpn_action_inner(VpnAction::ScannerEvent(ScannerEvent::Denied));
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::ScanQr {
                        camera: QrCameraState::Denied,
                        asks: 0,
                        ..
                    })
                ));
                store.vpn_key(Key::Ok); // focus 0 = Allow camera
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::ScanQr {
                        camera: QrCameraState::Denied,
                        asks: 1,
                        ..
                    })
                ));
                store.vpn_action_inner(VpnAction::ScannerEvent(ScannerEvent::Live));
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::ScanQr {
                        camera: QrCameraState::Live,
                        ..
                    })
                ));

                // Bad QR shows inline error, ignores further scanner events, then RescanQr resets.
                store.vpn_action_inner(VpnAction::ScannerEvent(ScannerEvent::Code(
                    "bad-qr".to_owned(),
                )));
                pool.run_until_stalled();
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::ScanQr {
                        checking: false,
                        error: Some(ref msg),
                        ..
                    }) if msg == "Not a VPN link"
                ));
                store.vpn_key(Key::Ok); // focus 0 = Scan again
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::ScanQr {
                        camera: QrCameraState::Live,
                        checking: false,
                        error: None,
                        ..
                    })
                ));

                // Valid QR transitions automatically to ServerPicker.
                store.vpn_action_inner(VpnAction::ScannerEvent(ScannerEvent::Code(
                    "vless://synthetic@example.invalid:443".to_owned(),
                )));
                pool.run_until_stalled();
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::ServerPicker {
                        is_import: true,
                        ..
                    })
                ));
                assert!(
                    state
                        .commands
                        .borrow()
                        .iter()
                        .any(|c| c == "ImportText(vless://synthetic@example.invalid:443)")
                );

                // Unavailable camera + FallbackEnterLink + Back cancel.
                store.open_vpn_scan_qr();
                store.vpn_action_inner(VpnAction::ScannerEvent(ScannerEvent::Unavailable));
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::ScanQr {
                        camera: QrCameraState::Unavailable,
                        ..
                    })
                ));
                store.vpn_key(Key::Ok); // focus 0 = Enter link when no primary action
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::Link { .. })
                ));
                store.vpn_key(Key::Back);
                assert!(store.vpn_ui_inner().editor.is_none());
            },
        );
    }

    #[test]
    fn stale_phone_handoff_and_blocked_switch_do_not_hijack_other_tabs_or_duplicate_starts() {
        let replies: Rc<RefCell<std::collections::VecDeque<VpnReply>>> =
            Rc::new(RefCell::new(std::collections::VecDeque::new()));
        let replies_cmd = Rc::clone(&replies);
        let handoff_txs: Rc<
            RefCell<std::collections::VecDeque<futures_channel::oneshot::Sender<VpnReply>>>,
        > = Rc::new(RefCell::new(std::collections::VecDeque::new()));
        let handoff_txs_cmd = Rc::clone(&handoff_txs);

        with_vpn_store(
            move |cmd| match cmd {
                VpnCommand::StartPhoneHandoff => {
                    let (tx, rx) = futures_channel::oneshot::channel();
                    handoff_txs_cmd.borrow_mut().push_back(tx);
                    Box::pin(async move { rx.await.unwrap_or(VpnReply::Handoff(None)) })
                }
                VpnCommand::InspectSummary => {
                    let reply = replies_cmd
                        .borrow_mut()
                        .pop_front()
                        .unwrap_or(VpnReply::Summary(VpnSummary {
                            has_profile: true,
                            servers: vec![("Alpha".to_owned(), "VLESS")],
                            selected_server: Some(0),
                            ..VpnSummary::default()
                        }));
                    Box::pin(async move { reply })
                }
                _ => Box::pin(async { VpnReply::Done }),
            },
            |store, state, _dismissed, pool| {
                // 1. Tap "Set up from phone" on VPN page, then switch to General before
                //    StartPhoneHandoff resolves. The delayed reply must NOT hijack General.
                let general_idx = store
                    .pages_view()
                    .0
                    .iter()
                    .position(|p| p.key == "general")
                    .expect("general page exists");
                let vpn_idx = store
                    .pages_view()
                    .0
                    .iter()
                    .position(|p| p.key == "vpn")
                    .expect("vpn page exists");
                store.tap_page(vpn_idx);
                assert_eq!(store.current_page_key(), Some("vpn"));
                store.open_vpn_phone_setup();
                store.tap_page(general_idx);
                assert_eq!(store.current_page_key(), Some("general"));

                // Even returning to the same tab must not revive the abandoned request.
                store.tap_page(vpn_idx);
                assert_eq!(store.current_page_key(), Some("vpn"));
                let tx = handoff_txs.borrow_mut().pop_front().expect("handoff 1");
                let (_sub_tx, sub_rx) = futures_channel::mpsc::unbounded();
                let (_exp_tx, exp_rx) = futures_channel::oneshot::channel();
                assert!(
                    tx.send(VpnReply::Handoff(Some(HandoffSession::for_test(
                        sub_rx, exp_rx,
                    ))))
                    .is_ok()
                );
                pool.run_until_stalled();
                assert!(
                    store.vpn_ui_inner().editor.is_none(),
                    "delayed PhoneSetup reply must not pop up after leaving the VPN tab"
                );

                // 2. Duplicate StartPhoneHandoff on VPN tab: first fails after second is
                //    started; the stale failure must NOT emit an error notice while #2 is live.
                let vpn_idx = store
                    .pages_view()
                    .0
                    .iter()
                    .position(|p| p.key == "vpn")
                    .expect("vpn page exists");
                store.tap_page(vpn_idx);
                assert_eq!(store.current_page_key(), Some("vpn"));
                state.notices.borrow_mut().clear();

                store.open_vpn_phone_setup();
                store.open_vpn_phone_setup();
                let tx1 = handoff_txs.borrow_mut().pop_front().expect("handoff 2a");
                let tx2 = handoff_txs.borrow_mut().pop_front().expect("handoff 2b");
                assert!(tx1.send(VpnReply::Handoff(None)).is_ok());
                pool.run_until_stalled();
                assert!(
                    state.notices.borrow().is_empty(),
                    "superseded StartPhoneHandoff failure must not notify"
                );
                let (_sub_tx2, sub_rx2) = futures_channel::mpsc::unbounded();
                let (_exp_tx2, exp_rx2) = futures_channel::oneshot::channel();
                assert!(
                    tx2.send(VpnReply::Handoff(Some(HandoffSession::for_test(
                        sub_rx2, exp_rx2,
                    ))))
                    .is_ok()
                );
                pool.run_until_stalled();
                assert!(matches!(
                    store.vpn_ui_inner().editor,
                    Some(VpnEditorView::PhoneSetup { .. })
                ));
                store.close();

                // 3. Delayed OpenBlockedSwitchServer summary must NOT open ServerPicker
                //    after the user leaves the VPN tab for General.
                state.inner.vpn.set(VpnState::Blocked);
                assert!(store.vpn_banner_key(Key::Ok));
                assert_eq!(store.current_page_key(), Some("vpn"));
                store.tap_page(general_idx);
                assert_eq!(store.current_page_key(), Some("general"));
                pool.run_until_stalled();
                assert!(
                    store.vpn_ui_inner().editor.is_none(),
                    "delayed blocked switch-server summary must not hijack another Settings tab"
                );
            },
        );
    }
}
