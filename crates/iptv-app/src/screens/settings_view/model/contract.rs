//! Versioned display data. Action indices are scoped to a single projection.
//! Keep row identity (including playlist incarnation) private on the Rust side.
use super::{Action, Model, PlaylistControl, SettingsStore};
use crate::kit::{
    i18n::{tr, trf},
    settings_words as words,
};
use crate::stores::settings_screen::{
    EditorAction, RowId, SettingsRowKind, VpnAction, VpnEditorView,
};
use crate::theme::SETTINGS_FOOTER_HEIGHT;

use nsh_core::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlockedVpnAction {
    SwitchServer,
    Retry,
    TurnOff,
    OpenSettings,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Edit {
    Cancel,
    Commit,
    CommitText,
    SetText(String),
    Step(i64),
    Pick(usize),
    VpnCancel,
    VpnLink,
    VpnPickServer(usize),
    VpnSaveImport { turn_on: bool },
    VpnBlocked(BlockedVpnAction),
}
impl Edit {
    pub(super) fn apply(self, store: SettingsStore) {
        let action = match self {
            Self::CommitText | Self::VpnLink => return,
            Self::SetText(input) => EditorAction::SetText(input),

            Self::Commit => EditorAction::Commit,
            Self::Cancel => EditorAction::Cancel,
            Self::Step(n) => EditorAction::Step(n),
            Self::Pick(i) => EditorAction::Pick(i),
            Self::VpnCancel => EditorAction::Vpn(VpnAction::Cancel),
            Self::VpnPickServer(i) => EditorAction::Vpn(VpnAction::PickServer(i)),
            Self::VpnSaveImport { turn_on } => EditorAction::Vpn(VpnAction::SaveImport { turn_on }),
            Self::VpnBlocked(BlockedVpnAction::SwitchServer) => {
                EditorAction::Vpn(VpnAction::OpenBlockedSwitchServer)
            }
            Self::VpnBlocked(BlockedVpnAction::Retry) => EditorAction::Vpn(VpnAction::RetryNow),
            Self::VpnBlocked(BlockedVpnAction::TurnOff) => EditorAction::Vpn(VpnAction::TurnOffVpn),
            Self::VpnBlocked(BlockedVpnAction::OpenSettings) => {
                EditorAction::Vpn(VpnAction::OpenVpnSettings)
            }
        };
        store.editor_action(action);
    }
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    pub(crate) frame: Frame,
    actions: Vec<Action>,
    editor_conflict_revision: u64,
    pub(crate) interactive: bool,
}

impl Projection {
    pub(crate) fn resolve(&self, index: u32, input: String) -> Option<impl FnOnce(Model) + use<>> {
        if !self.interactive {
            return None;
        }
        let action = self.actions.get(index.checked_sub(1)? as usize)?.clone();
        Some(move |model: Model| {
            if model.is_covered_untracked() {
                return;
            }
            match action {
                Action::Editor(Edit::CommitText) => {
                    model.apply(Action::Editor(Edit::SetText(input)));
                    model.apply(Action::Editor(Edit::Commit));
                }
                Action::Editor(Edit::VpnLink) => {
                    if model.store.is_open_untracked() {
                        model
                            .store
                            .editor_action(EditorAction::Vpn(VpnAction::SetLinkText(input)));
                        model
                            .store
                            .editor_action(EditorAction::Vpn(VpnAction::SubmitLink));
                    }
                }
                Action::Editor(Edit::VpnBlocked(blocked)) => {
                    if !model.store.is_open_untracked() && model.store.vpn_overlay().1.is_some() {
                        Edit::VpnBlocked(blocked).apply(model.store);
                    }
                }
                other => model.apply(other),
            }
        })
    }
}
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub value: String,
    pub note: String,
    pub swatch: String,
    pub label: String,
    pub more_label: String,
    pub delete_label: String,
    pub active: bool,
    pub focused: bool,
    pub focused_more: bool,
    pub focused_delete: bool,
    pub heading: bool,
    pub disabled: bool,
    pub playlist: bool,
    pub toggle: bool,
    pub action: u32,
    pub hold: u32,
    pub more: u32,
    pub delete: u32,
}
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct Frame {
    pub panel_bg: String,
    pub alt_bg: String,
    pub accent_light: String,
    pub accent_main: String,
    pub text_factor: f32,
    pub footer_height: f32,
    pub surface: u32,
    pub version: u32,
    pub close: u32,
    pub commit: u32,
    pub commit_request: u32,
    pub dismiss: u32,
    pub plus: u32,
    pub minus: u32,
    pub mount: u32,
    pub pages: Vec<Item>,
    pub rows: Vec<Item>,
    pub options: Vec<Item>,
    pub title: String,
    pub hint: String,
    pub close_label: String,
    pub subject: String,
    pub cancel: String,
    pub amount: String,
    pub form: String,
    pub initial: String,
    pub message: String,
    pub range: String,
    pub save: String,
    /// The keys are on the UI update control below the pages and rows.
    pub updates_focused: bool,
    /// Changes when OK presses that control.
    pub updates_request: u32,
    /// Counts picks in General → Layout. The bundle applies `layoutChoice`
    /// once for each new count. 0 before the first pick.
    pub layout_request: u32,
    /// The layout picked last: `builtin`, `cinema` or `uhf`.
    pub layout_choice: String,
}

// Only display data crosses the runtime. Commands are resolved against the same
// version of the store that produced the visible controls.

fn row_key(id: RowId) -> String {
    match id {
        RowId::Key(k) => format!("row-{k}"),
        RowId::Mapping(i) => format!("mapping-{i}"),
        RowId::Playlist(i) => format!("playlist-{i}"),
    }
}
impl Item {
    fn new(id: impl Into<String>, title: impl Into<String>, active: bool) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            active,
            ..Self::default()
        }
    }
}
/// Whether the TSX renderer handles the current Settings / VPN state.
///
/// Platform-specific QR flows (`PhoneSetup` with inline SVG QR + local Wi-Fi
/// handoff token, and `ScanQr` with the native camera viewfinder) fall back
/// safely to the native Rust renderer so no camera surface or handoff token
/// crosses into JS.
pub(crate) fn supports_mixed(store: SettingsStore) -> bool {
    let (_, blocked, editor) = store.vpn_overlay();
    if store.is_open() {
        !matches!(
            editor,
            Some(VpnEditorView::PhoneSetup { .. } | VpnEditorView::ScanQr { .. })
        )
    } else {
        blocked.is_some()
    }
}

impl Model {
    pub(crate) fn with_kit(mut self, kit: crate::kit::facts::Kit) -> Self {
        self.kit = Some(kit);
        self
    }

    pub(crate) fn with_cover(mut self, covered: impl Fn() -> bool + 'static) -> Self {
        self.covered = Some(computed(covered));
        self
    }

    fn is_covered(self) -> bool {
        self.covered.is_some_and(|covered| covered.get())
    }

    fn is_covered_untracked(self) -> bool {
        self.covered.is_some_and(|covered| covered.get_untracked())
    }

    pub(crate) fn visible(self) -> bool {
        supports_mixed(self.store)
    }
    pub(crate) fn project(self) -> Projection {
        let store = self.store;
        let interactive = !self.is_covered();
        let (_, blocked, vpn_editor) = store.vpn_overlay();
        let mut actions = Vec::new();
        let mut register = |action| {
            actions.push(action);
            u32::try_from(actions.len()).expect("settings action count fits in u32")
        };
        let mut f = Frame {
            title: tr("Settings").into(),
            close_label: tr("Close").into(),
            cancel: tr("Cancel").into(),
            save: tr("Done").into(),
            ..Frame::default()
        };
        if let Some(kit) = self.kit {
            kit.with_theme(|theme| {
                f.panel_bg = format!("#{:06X}", theme.background.panel);
                f.alt_bg = format!("#{:06X}", theme.background.alt);
                f.accent_main = format!("#{:06X}", theme.accent.main);
                f.accent_light = format!("#{:06X}", theme.accent.light);
            });
            let text = store.text_factor();
            let (type_factor, footer) = if crate::kit::scale::phone() {
                // The platform applies the system's text size to the panel's
                // text: here it would count twice.
                let own = text / font_scale().max(f32::EPSILON);
                (
                    own * crate::kit::scale::panel_type(),
                    crate::kit::scale::PHONE,
                )
            } else {
                (text, 1.0)
            };
            f.text_factor = type_factor;
            f.footer_height = SETTINGS_FOOTER_HEIGHT * footer * text.max(1.0);
        }
        if !store.is_open() {
            let Some(focus) = blocked else {
                return Projection::default();
            };
            f.form = "vpn-blocked".into();
            f.subject = tr("✕ Playback paused — VPN disconnected").into();
            f.message = tr("Traffic is paused to prevent leaks.").into();
            for (idx, (id, label, act)) in [
                (
                    "vpn-blocked-switch",
                    tr("Switch server"),
                    BlockedVpnAction::SwitchServer,
                ),
                ("vpn-blocked-retry", tr("Retry"), BlockedVpnAction::Retry),
                (
                    "vpn-blocked-off",
                    tr("Turn off VPN"),
                    BlockedVpnAction::TurnOff,
                ),
                (
                    "vpn-blocked-settings",
                    tr("VPN settings"),
                    BlockedVpnAction::OpenSettings,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                f.options.push(Item {
                    action: register(Action::Editor(Edit::VpnBlocked(act))),
                    label: label.into(),
                    focused: focus as usize == idx,
                    ..Item::new(id, label, focus as usize == idx)
                });
            }
            return Projection {
                frame: f,
                actions,
                interactive,
                ..Projection::default()
            };
        }
        if let Some(vpn) = vpn_editor {
            match vpn {
                VpnEditorView::Link {
                    title,
                    placeholder,
                    text,
                    note,
                } => {
                    let busy = note == tr("Checking link…");
                    f.form = "vpn-link".into();
                    if !busy {
                        f.commit = register(Action::Editor(Edit::VpnLink));
                    }
                    f.dismiss = register(Action::Editor(Edit::VpnCancel));
                    // Never echo VPN import URIs (which may contain credentials
                    // or tokens) back across the JS projection boundary.
                    let is_import_link = title == tr("Enter VPN link");
                    f.subject = title;
                    f.range = placeholder.into();
                    f.message = note;
                    f.initial = if is_import_link { String::new() } else { text };
                    return Projection {
                        frame: f,
                        actions,
                        interactive,
                        ..Projection::default()
                    };
                }
                VpnEditorView::ServerPicker {
                    title,
                    subtitle,
                    options,
                    selected,
                    focus,
                    footer_focus,
                    is_import,
                } => {
                    f.form = "vpn-server-picker".into();
                    f.dismiss = register(Action::Editor(Edit::VpnCancel));
                    f.subject = title;
                    f.message = subtitle;
                    f.options = options
                        .into_iter()
                        .enumerate()
                        .map(|(i, (name, proto))| {
                            let label = if proto.is_empty() {
                                name.clone()
                            } else {
                                format!("{name}  ·  {proto}")
                            };
                            let spoken = if proto.is_empty() {
                                name
                            } else {
                                format!("{name}, {proto}")
                            };
                            Item {
                                action: register(Action::Editor(Edit::VpnPickServer(i))),
                                label: spoken,
                                focused: footer_focus.is_none() && focus == i,
                                ..Item::new(format!("vpn-server-{i}"), label, i == selected)
                            }
                        })
                        .collect();
                    f.rows.push(Item {
                        action: f.dismiss,
                        label: f.cancel.clone(),
                        focused: footer_focus == Some(0),
                        ..Item::new("vpn-picker-cancel", &f.cancel, false)
                    });
                    if is_import {
                        f.rows.push(Item {
                            action: register(Action::Editor(Edit::VpnSaveImport {
                                turn_on: false,
                            })),
                            label: tr("Save").into(),
                            focused: footer_focus == Some(1),
                            ..Item::new("vpn-save", tr("Save"), false)
                        });
                        f.rows.push(Item {
                            action: register(Action::Editor(Edit::VpnSaveImport { turn_on: true })),
                            label: tr("Save and turn on").into(),
                            focused: footer_focus == Some(2),
                            ..Item::new("vpn-save-on", tr("Save and turn on"), false)
                        });
                    }
                    return Projection {
                        frame: f,
                        actions,
                        interactive,
                        ..Projection::default()
                    };
                }
                VpnEditorView::PhoneSetup { .. } | VpnEditorView::ScanQr { .. } => {
                    return Projection::default();
                }
            }
        }
        let mut editor_conflict_revision = 0;
        if let Some(e) = store.text_editor() {
            editor_conflict_revision = e.conflict_revision;
            f.form = "text".into();
            f.commit = register(Action::Editor(Edit::CommitText));
            f.subject = e.subject.into();
            f.initial = e.text;
            if e.invalid {
                f.message = tr("That is not a valid value here").into();
            }
        } else if let Some(e) = store.confirm_editor() {
            f.form = "confirm".into();
            f.commit = register(Action::Editor(Edit::Commit));
            f.subject = e.subject.into();
            f.message = e.question.into();
            f.save = e.subject.into();
        } else if let Some(e) = store.number_editor() {
            editor_conflict_revision = e.conflict_revision;
            f.form = "number".into();
            f.save = tr("Keep").into();
            f.commit = register(Action::Editor(Edit::Commit));
            f.plus = register(Action::Editor(Edit::Step(1)));
            f.minus = register(Action::Editor(Edit::Step(-1)));
            f.subject = e.subject.into();
            f.amount = e.shown;
            f.range = e.range;
        } else if let Some(e) = store.choice_editor() {
            editor_conflict_revision = e.conflict_revision;
            f.form = "choice".into();
            f.subject = e.subject.into();
            f.options = e
                .options
                .into_iter()
                .enumerate()
                .map(|(i, (title, swatch))| Item {
                    focused: i == e.focus,
                    swatch: swatch.map(|c| format!("#{c:06X}")).unwrap_or_default(),
                    action: register(Action::Editor(Edit::Pick(i))),
                    ..Item::new(format!("option-{i}"), title, i == e.selected)
                })
                .collect();
        } else {
            f.form = "pages".into();
            f.close = register(Action::Close);
            let (pages, selected, pane_focused) = self.pages.get();
            for (i, p) in pages.iter().enumerate() {
                let page_title = words::page(p.key);
                let is_selected = Some(i) == selected;
                f.pages.push(Item {
                    action: register(Action::Page(i)),
                    label: page_title.into(),
                    focused: pane_focused && is_selected,
                    disabled: !p.lit,
                    ..Item::new(format!("page-{}", p.key), page_title, is_selected)
                });
            }
            f.message = store.footer_text();
            let layout;
            (f.updates_focused, f.updates_request, layout) = store.controls();
            f.layout_request = layout.request;
            f.layout_choice = layout.choice.into();
            let focused_row = store.focused_row();
            for (i, row) in self.rows.get().into_iter().enumerate() {
                let is_heading = row.kind == SettingsRowKind::Heading;
                let row_focused = row
                    .id
                    .is_some_and(|id| focused_row.is_some_and(|(fid, _)| fid == id));
                let focused_control = focused_row.and_then(|(_, control)| control);
                let id = row
                    .id
                    .map(row_key)
                    .unwrap_or_else(|| format!("heading-{i}"));
                let accessible_label = [row.title.as_str(), row.value.as_str(), row.note.as_str()]
                    .into_iter()
                    .filter(|v| !v.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                let mut item = Item::new(
                    id,
                    row.title.clone(),
                    matches!(
                        row.kind,
                        SettingsRowKind::Switch { on: true }
                            | SettingsRowKind::Playlist { enabled: true, .. }
                    ),
                );
                item.value = row.value.clone();
                item.note = row.note.clone();
                item.swatch = row.swatch.map(|c| format!("#{c:06X}")).unwrap_or_default();
                item.label = accessible_label;
                item.heading = is_heading;
                item.disabled = !row.lit || row.id.is_none();
                item.playlist = matches!(row.kind, SettingsRowKind::Playlist { .. });
                item.toggle = matches!(row.kind, SettingsRowKind::Switch { .. });
                item.focused = row_focused
                    && matches!(focused_control, None | Some(PlaylistControl::Visibility));
                item.focused_more = row_focused && focused_control == Some(PlaylistControl::More);
                item.focused_delete =
                    row_focused && focused_control == Some(PlaylistControl::Delete);
                if item.playlist {
                    item.more_label = trf(
                        "More options for {name}",
                        &[("name", row.title.as_str().into())],
                    );
                    item.delete_label =
                        trf("Delete “{name}”", &[("name", row.title.as_str().into())]);
                }
                if !item.disabled {
                    item.hold = register(Action::Hold(row.clone()));
                    if item.playlist {
                        item.more = register(Action::Row(row.clone(), Some(PlaylistControl::More)));
                        item.delete =
                            register(Action::Row(row.clone(), Some(PlaylistControl::Delete)));
                    }
                    item.action = register(Action::Row(
                        row,
                        item.playlist.then_some(PlaylistControl::Visibility),
                    ));
                }
                f.rows.push(item);
            }
        }
        if f.close == 0 {
            f.dismiss = register(Action::Editor(Edit::Cancel));
        }
        Projection {
            frame: f,
            actions,
            editor_conflict_revision,
            interactive,
        }
    }

    pub(crate) fn paint_focus(self, frame: &mut Frame) {
        let keys_shown = self.kit.is_none_or(|kit| kit.keys_shown());
        match frame.form.as_str() {
            "vpn-blocked" => {
                if !keys_shown {
                    for item in &mut frame.options {
                        item.focused = false;
                    }
                }
            }
            "vpn-server-picker" => {
                if !keys_shown {
                    for item in &mut frame.options {
                        item.focused = false;
                    }
                    for item in &mut frame.rows {
                        item.focused = false;
                    }
                }
            }
            "number" | "choice" => {
                frame.message = self.store.hint(keys_shown).into();
            }
            "pages" => {
                frame.hint = self.store.hint(keys_shown).into();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::net::{IpAddr, Ipv4Addr};
    use std::rc::Rc;
    use std::sync::Arc;
    use std::task::{Context, Poll, Waker};

    use iptv_core::vpn::VpnState;
    use iptv_presentation::settings::screen::Offer;
    use iptv_settings::Settings;
    use zeroize::Zeroizing;

    use super::*;
    use crate::host::vpn::{CachedNode, ImportResult, PendingImport, VpnCommand, VpnReply};
    use crate::host::vpn_handoff::{HandoffSession, IncomingSubmission};
    use crate::stores::fakes::settings::{self as fake_settings, FakeSettingsPort};
    use crate::stores::ports::{BoxFuture, KeyboardPort, NoticePort, StoreNotice, TaskPort};
    use crate::stores::settings_screen::SettingsPort;

    #[derive(Clone, Default)]
    struct Tasks(Rc<RefCell<Vec<BoxFuture<()>>>>);
    impl Tasks {
        fn poll(mut task: BoxFuture<()>) -> Option<BoxFuture<()>> {
            match task.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                Poll::Ready(()) => None,
                Poll::Pending => Some(task),
            }
        }
    }
    impl TaskPort for Tasks {
        fn spawn(&self, task: BoxFuture<()>) {
            if let Some(task) = Self::poll(task) {
                self.0.borrow_mut().push(task);
            }
        }
    }

    struct Quiet;
    impl NoticePort for Quiet {
        fn notify(&self, _notice: StoreNotice) {}
    }
    impl KeyboardPort for Quiet {
        fn dismiss_keyboard(&self) {}
    }

    struct Rig {
        store: SettingsStore,
        port: FakeSettingsPort,
        model: Model,
        sent: Signal<Vec<String>>,
    }

    impl Rig {
        fn new(vpn: VpnState, open: bool) -> Self {
            let port = FakeSettingsPort::new(signal(Arc::new(Settings::default())));
            port.vpn.set(vpn);
            let store =
                SettingsStore::new(port, Tasks::default(), Quiet, Quiet, fake_settings::hooks());
            if open {
                store.open();
            }
            let model = Model::mount(store);
            Self {
                store,
                port,
                model,
                sent: signal(Vec::new()),
            }
        }

        fn script(&self, answer: impl Fn(&VpnCommand) -> Option<(String, VpnReply)> + 'static) {
            let sent = self.sent;
            let answer = Rc::new(RefCell::new(answer));
            self.port.vpn_script.with(move |script| {
                *script = Some(Rc::new(move |command: &VpnCommand| {
                    let (said, reply) = (answer.borrow())(command)?;
                    sent.update(|log| log.push(said));
                    Some(Box::pin(async move { reply }) as BoxFuture<VpnReply>)
                }));
            });
        }

        fn tap_vpn(&self, key: &'static str) {
            if self.port.platform_offer(key) == Offer::Hidden {
                self.port
                    .offered
                    .with(|offered| offered.push((key, Offer::Active)));
                self.store.refresh_screen();
            }
            let at = self
                .store
                .pages_view()
                .0
                .iter()
                .position(|p| p.key == "vpn")
                .expect("vpn page exists");
            self.store.tap_page(at);
            let row = self
                .store
                .rows_view()
                .into_iter()
                .find(|r| r.id == Some(RowId::Key(key)))
                .expect("vpn row exists");
            self.store.press_row(&row, None);
        }
    }

    fn synthetic_feed(names: &[(&str, &'static str)]) -> PendingImport {
        PendingImport::Feed {
            url: None,
            nodes: names
                .iter()
                .map(|(label, protocol)| CachedNode {
                    label: (*label).to_owned(),
                    protocol,
                    body: Zeroizing::new(String::new()),
                })
                .collect(),
            skipped: 0,
            dns: IpAddr::V4(Ipv4Addr::new(192, 0, 2, 53)),
        }
    }

    #[test]
    fn vpn_blocked_banner_projects_actions_and_rejects_stale_dispatch() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (_owner, ()) = nsh_core::element::create_root(|| {
            let rig = Rig::new(VpnState::Blocked, false);
            rig.script(|cmd| match cmd {
                VpnCommand::Retry => Some(("Retry".into(), VpnReply::Done)),
                VpnCommand::SetEnabled(false) => Some(("SetEnabled(false)".into(), VpnReply::Done)),
                _ => None,
            });

            assert!(supports_mixed(rig.store));
            assert!(rig.model.visible());

            let proj = rig.model.project();
            assert_eq!(proj.frame.form, "vpn-blocked");
            assert_eq!(proj.frame.dismiss, 0);
            let ids: Vec<&str> = proj.frame.options.iter().map(|i| i.id.as_str()).collect();
            assert_eq!(
                ids,
                vec![
                    "vpn-blocked-switch",
                    "vpn-blocked-retry",
                    "vpn-blocked-off",
                    "vpn-blocked-settings",
                ]
            );

            // Positive: Retry and Turn off VPN dispatch expected store commands.
            let retry = proj.frame.options[1].action;
            proj.resolve(retry, String::new()).unwrap()(rig.model);
            let off = proj.frame.options[2].action;
            proj.resolve(off, String::new()).unwrap()(rig.model);
            assert_eq!(rig.sent.get(), vec!["Retry", "SetEnabled(false)"]);

            // Positive: Open VPN settings opens Settings.
            let open_settings = proj.frame.options[3].action;
            proj.resolve(open_settings, String::new()).unwrap()(rig.model);
            assert!(rig.store.is_open());

            // Negative: stale blocked-banner action is ignored once Settings is open.
            let before = rig.sent.get().len();
            proj.resolve(retry, String::new()).unwrap()(rig.model);
            assert_eq!(rig.sent.get().len(), before);

            // Negative: when closed and not blocked, TSX is inactive and projection is empty.
            rig.store.close();
            rig.port.vpn.set(VpnState::Connected);
            assert!(!supports_mixed(rig.store));
            assert!(!rig.model.visible());
            assert_eq!(rig.model.project().frame.form, "");
        });
    }

    #[test]
    fn vpn_link_editor_submits_without_leaking_secret_uri_and_imports_server_picker() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (_owner, ()) = nsh_core::element::create_root(|| {
            let rig = Rig::new(VpnState::MissingProfile, true);
            let secret_uri = "vless://synthetic-secret-token-999@example.invalid:443#Lab";
            rig.script(move |cmd| match cmd {
                VpnCommand::ImportText(text) if text == secret_uri => Some((
                    "ImportText(bad-secret)".into(),
                    VpnReply::Import(ImportResult::Failed("Synthetic invalid link".into())),
                )),
                VpnCommand::ImportText(text) if text == "vless://ok@example.invalid:443" => Some((
                    "ImportText(ok)".into(),
                    VpnReply::Import(ImportResult::Ready(synthetic_feed(&[
                        ("Synthetic Tokyo", "VLESS"),
                        ("Synthetic Frankfurt", "VLESS"),
                    ]))),
                )),
                VpnCommand::SavePending {
                    selected, turn_on, ..
                } => Some((
                    format!("SavePending({selected},{turn_on})"),
                    VpnReply::Ok(true),
                )),
                _ => None,
            });

            rig.tap_vpn("vpn.enter_link");
            assert!(supports_mixed(rig.store));
            let link_proj = rig.model.project();
            assert_eq!(link_proj.frame.form, "vpn-link");
            assert_ne!(link_proj.frame.commit, 0);
            assert_ne!(link_proj.frame.dismiss, 0);

            // Negative: invalid submit with synthetic credential URI must not echo secret back in Frame.
            link_proj
                .resolve(link_proj.frame.commit, secret_uri.to_owned())
                .unwrap()(rig.model);
            let err_proj = rig.model.project();
            assert_eq!(err_proj.frame.form, "vpn-link");
            assert_eq!(err_proj.frame.message, "Synthetic invalid link");
            assert!(err_proj.frame.initial.is_empty());
            assert!(!format!("{:?}", err_proj.frame).contains("synthetic-secret-token-999"));

            // Positive: valid submit transitions to vpn-server-picker.
            err_proj
                .resolve(
                    err_proj.frame.commit,
                    "vless://ok@example.invalid:443".to_owned(),
                )
                .unwrap()(rig.model);
            let picker = rig.model.project();
            assert_eq!(picker.frame.form, "vpn-server-picker");
            assert_eq!(picker.frame.options.len(), 2);
            assert_eq!(picker.frame.options[0].title, "Synthetic Tokyo  ·  VLESS");
            assert_eq!(picker.frame.options[0].label, "Synthetic Tokyo, VLESS");
            assert!(picker.frame.options[0].focused);
            assert!(!picker.frame.options[1].focused);
            assert_eq!(picker.frame.rows.len(), 3);
            assert_eq!(picker.frame.rows[0].action, picker.frame.dismiss);
            assert!(picker.resolve(0, String::new()).is_none());
            assert!(picker.resolve(999, String::new()).is_none());

            // Pick second server and save + turn on.
            picker
                .resolve(picker.frame.options[1].action, String::new())
                .unwrap()(rig.model);
            let after_pick = rig.model.project();
            assert!(after_pick.frame.options[1].active);
            let save_on = after_pick
                .frame
                .rows
                .iter()
                .find(|r| r.id == "vpn-save-on")
                .unwrap()
                .action;
            after_pick.resolve(save_on, String::new()).unwrap()(rig.model);
            assert!(
                rig.sent
                    .get()
                    .iter()
                    .any(|entry| entry == "SavePending(1,true)")
            );
            assert_eq!(rig.model.project().frame.form, "pages");
        });
    }

    #[test]
    fn qr_and_phone_setup_fall_back_to_native_without_leaking_handoff_tokens() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (_owner, ()) = nsh_core::element::create_root(|| {
            let rig = Rig::new(VpnState::MissingProfile, true);
            rig.script(|cmd| match cmd {
                VpnCommand::StartPhoneHandoff => {
                    let (_tx, rx) = futures_channel::mpsc::unbounded::<IncomingSubmission>();
                    let (_exp_tx, exp_rx) = futures_channel::oneshot::channel();
                    let session = HandoffSession::for_test(rx, exp_rx);
                    Some(("StartPhoneHandoff".into(), VpnReply::Handoff(Some(session))))
                }
                _ => None,
            });

            // PhoneSetup (SVG QR + local Wi-Fi handoff token) -> native fallback, empty projection.
            rig.tap_vpn("vpn.setup_phone");
            assert!(!supports_mixed(rig.store));
            assert!(!rig.model.visible());
            let phone_proj = rig.model.project();
            assert_eq!(phone_proj.frame.form, "");
            assert!(!format!("{:?}", phone_proj.frame).contains("<svg"));

            // Cancel phone setup and open ScanQr -> native fallback, empty projection.
            rig.store
                .editor_action(EditorAction::Vpn(VpnAction::Cancel));
            assert!(supports_mixed(rig.store));
            rig.tap_vpn("vpn.scan_qr");
            assert!(!supports_mixed(rig.store));
            assert!(!rig.model.visible());
            assert_eq!(rig.model.project().frame.form, "");
        });
    }

    #[test]
    fn primary_and_peer_models_keep_independent_vpn_and_settings_lifetimes() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (_owner, ()) = nsh_core::element::create_root(|| {
            let primary = Rig::new(VpnState::Blocked, false);
            let peer = Rig::new(VpnState::Connected, true);

            assert_eq!(primary.model.project().frame.form, "vpn-blocked");
            assert_eq!(peer.model.project().frame.form, "pages");

            // Closing peer leaves primary's blocked banner untouched.
            peer.store.close();
            assert!(!peer.model.visible());
            assert!(primary.model.visible());
            assert_eq!(primary.model.project().frame.form, "vpn-blocked");
        });
    }

    #[test]
    fn text_editor_projects_validation_error_clear_and_commit() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (_owner, ()) = nsh_core::element::create_root(|| {
            let rig = Rig::new(VpnState::Off, true);
            rig.port
                .offered
                .with(|offered| offered.push(("general.udp_proxy", Offer::Advanced)));
            rig.store.refresh_screen();
            let at = rig
                .store
                .pages_view()
                .0
                .iter()
                .position(|p| p.key == "advanced")
                .expect("advanced page exists");
            rig.store.tap_page(at);
            let row = rig
                .store
                .rows_view()
                .into_iter()
                .find(|r| r.id == Some(RowId::Key("general.udp_proxy")))
                .expect("udp_proxy row exists");
            rig.store.press_row(&row, None);

            let open = rig.model.project();
            assert_eq!(open.frame.form, "text");
            assert_eq!(open.frame.message, "");
            assert_ne!(open.frame.commit, 0);
            assert_ne!(open.frame.dismiss, 0);

            // Single commit with full draft: invalid value keeps editor open with error.
            open.resolve(open.frame.commit, "not-a-host".into())
                .unwrap()(rig.model);
            let invalid = rig.model.project();
            assert_eq!(invalid.frame.form, "text");
            assert_eq!(invalid.frame.initial, "not-a-host");
            assert_eq!(invalid.frame.message, tr("That is not a valid value here"));

            // Repeated identical invalid submit (no-op frame) must not wedge retry or cancel.
            invalid
                .resolve(invalid.frame.commit, "not-a-host".into())
                .unwrap()(rig.model);
            let repeated = rig.model.project();
            assert_eq!(repeated.frame, invalid.frame);

            // Retry with another invalid value, then cancel cleanly.
            repeated
                .resolve(repeated.frame.commit, "still-bad".into())
                .unwrap()(rig.model);
            let retried = rig.model.project();
            assert_eq!(retried.frame.form, "text");
            assert_eq!(retried.frame.initial, "still-bad");
            assert_eq!(retried.frame.message, tr("That is not a valid value here"));
            retried
                .resolve(retried.frame.dismiss, String::new())
                .unwrap()(rig.model);
            assert_eq!(rig.model.project().frame.form, "pages");
            assert_eq!(
                rig.port
                    .settings()
                    .stored("general.udp_proxy", &iptv_settings::Target::Global),
                None
            );

            // Reopen, fail validation twice, then commit a valid host:port in a single draft commit.
            rig.store.press_row(&row, None);
            let reopened = rig.model.project();
            reopened
                .resolve(reopened.frame.commit, "bad-again".into())
                .unwrap()(rig.model);
            let invalid2 = rig.model.project();
            assert_eq!(invalid2.frame.message, tr("That is not a valid value here"));
            invalid2
                .resolve(invalid2.frame.commit, "bad-again".into())
                .unwrap()(rig.model);
            invalid2
                .resolve(invalid2.frame.commit, "127.0.0.1:8080".into())
                .unwrap()(rig.model);
            assert_eq!(rig.model.project().frame.form, "pages");
            assert_eq!(
                rig.port
                    .settings()
                    .stored("general.udp_proxy", &iptv_settings::Target::Global),
                Some(&iptv_settings::Value::text("127.0.0.1:8080"))
            );
        });
    }

    #[test]
    fn covered_vpn_blocked_banner_retains_frame_and_fences_actions() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (_owner, ()) = nsh_core::element::create_root(|| {
            let rig = Rig::new(VpnState::Blocked, false);
            rig.script(|cmd| match cmd {
                VpnCommand::Retry => Some(("Retry".into(), VpnReply::Done)),
                _ => None,
            });
            let covered = signal(false);
            let model = rig.model.with_cover(move || covered.get());

            let before = model.project();
            assert_eq!(before.frame.form, "vpn-blocked");
            assert!(before.interactive);
            let retry_action = before
                .frame
                .options
                .iter()
                .find(|o| o.id == "vpn-blocked-retry")
                .expect("retry option")
                .action;

            // Covering (e.g. Parental/QuitConfirm/Leave) retains vpn-blocked frame
            // while fencing both while-covered projections and batched pre-cover resolve.
            covered.set(true);
            let while_covered = model.project();
            assert_eq!(while_covered.frame.form, "vpn-blocked");
            assert_eq!(
                while_covered.frame.options.len(),
                before.frame.options.len()
            );
            assert!(!while_covered.interactive);
            assert!(while_covered.resolve(retry_action, String::new()).is_none());
            // Even a pre-cover projection closure checks is_covered_untracked().
            before.resolve(retry_action, String::new()).unwrap()(model);
            assert!(
                rig.sent.get().is_empty(),
                "covered vpn-blocked must not dispatch Retry"
            );

            // Uncovering restores interactivity for fresh projections.
            covered.set(false);
            let after = model.project();
            assert!(after.interactive);
            after.resolve(retry_action, String::new()).unwrap()(model);
            assert_eq!(rig.sent.get(), vec!["Retry"]);
        });
    }
}
