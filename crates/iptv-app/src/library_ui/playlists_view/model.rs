//! Feature-local model and versioned projection for the Playlists `mixed-screens`
//! header, main action group, and ordinary contextual sheets (actions, delete
//! confirmation, and masked provider details).
//!
//! Keeps source IDs, credentials, file paths, and text-entry inputs private on
//! the Rust side. Action indices are scoped to a single projection.

use iptv_library::SourceId;
use iptv_presentation::library::details::Param;
use iptv_presentation::library::playlists::{Act, Item, Layer, Only};
use nsh_core::prelude::*;

use super::yes_no;
use crate::kit::facts::Kit;
use crate::kit::guide_source::LinkDisplay;
use crate::kit::i18n::{tr, trf};
use crate::kit::playlists_words::{self as words, PlaylistActivity};
use crate::kit::wizard_words;
use crate::stores::playlists::PlaylistsStore;

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: PlaylistsStore,
    kit: Kit,
    covered: Memo<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Close,
    Add,
    RefreshAll,
    AllPlaylists,
    DismissActions(SourceId),
    DismissConfirm(SourceId),
    Act(SourceId, Act),
    Confirm(SourceId, bool),
    EditParam(SourceId, Param),
    CheckDetails(SourceId),
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    pub(crate) frame: PlaylistsFrame,
    actions: Vec<Action>,
    interactive: bool,
}

impl Projection {
    pub(crate) fn resolve(&self, index: u32) -> Option<impl FnOnce(Model) + use<>> {
        if !self.interactive {
            return None;
        }
        let action = *self.actions.get(index.checked_sub(1)? as usize)?;
        Some(move |model: Model| model.apply(action))
    }
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct PlaylistsActionItem {
    pub id: String,
    pub title: String,
    pub active: bool,
    pub focused: bool,
    pub destructive: bool,
    pub disabled: bool,
    pub action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct PlaylistsDetailField {
    pub id: String,
    pub label: String,
    pub value: String,
    pub error: String,
    pub focused: bool,
    pub action: u32,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct PlaylistsFrame {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub open: bool,
    pub covered: bool,
    pub title: String,
    pub status_summary: String,
    pub hint: String,
    pub close_label: String,
    pub close: u32,
    pub playlist_count: u32,
    pub refreshing_count: u32,
    pub actions: Vec<PlaylistsActionItem>,
    pub sheet_kind: String,
    pub sheet_test_id: String,
    pub sheet_side_panel: bool,
    pub sheet_title: String,
    pub sheet_subtitle: String,
    pub sheet_detail: String,
    pub sheet_notice: String,
    pub sheet_notice_error: bool,
    pub sheet_warning: String,
    pub sheet_dismiss: u32,
    pub sheet_fields: Vec<PlaylistsDetailField>,
    pub sheet_actions: Vec<PlaylistsActionItem>,
}

fn action_label(
    store: PlaylistsStore,
    id: SourceId,
    act: Act,
    guide: bool,
    running: bool,
) -> String {
    let playlist = store.read_screen(|s| s.row(id).cloned()).flatten();
    let shown = store.read_library(|lib| lib.shown == Some(id));
    let kind = playlist.as_ref().map(|p| p.kind);
    match (act, playlist) {
        (Act::Rename, _) if guide => tr("Rename playlist").to_owned(),
        (Act::Delete, _) if guide => tr("Delete playlist").to_owned(),
        (Act::Hide, _) if guide => tr("Hide playlist").to_owned(),
        (Act::Refresh, _) if guide && !running => tr("Refresh Now").to_owned(),
        (Act::ChooseFile, Some(p)) => {
            words::choose_file(p.linked, store.playlist_files_available()).to_owned()
        }
        (Act::RefreshInterval, Some(p)) => {
            let every = match p.policy.refresh_seconds {
                0 => tr("Off").to_owned(),
                n => trf(
                    "{count, plural, one {every hour} other {every # hours}}",
                    &[("count", (n / 3600).into())],
                ),
            };
            trf(
                "Automatic refresh: {interval}",
                &[("interval", (&every).into())],
            )
        }
        (Act::PlaylistOrder, _) => {
            let method = store.playlist_sort_label();
            trf("Playlist order: {method}", &[("method", (&method).into())])
        }
        (Act::GroupOrder, _) => store.group_order_label(id),
        (Act::RefreshOnStart, Some(p)) => trf(
            "Refresh on startup: {answer}",
            &[("answer", yes_no(p.policy.refresh_on_start).into())],
        ),
        (Act::OnDemand, Some(_)) => trf(
            "Movies and series: {answer}",
            &[("answer", yes_no(store.on_demand_enabled(id)).into())],
        ),
        _ => words::act(act, kind, shown, running).to_owned(),
    }
}

impl Model {
    pub(crate) fn mount(
        store: PlaylistsStore,
        kit: Kit,
        covered: impl Fn() -> bool + 'static,
    ) -> Self {
        Self {
            store,
            kit,
            covered: computed(covered),
        }
    }

    pub(crate) fn visible(self) -> bool {
        self.store.is_open()
    }

    pub(crate) fn paint_focus(self, frame: &mut PlaylistsFrame) {
        if !frame.open || frame.covered || !self.kit.keys_shown() {
            return;
        }
        if !frame.hint.is_empty() {
            frame.hint = words::hint(true, Layer::List).to_owned();
        }
        self.store.read_screen(|s| match s.layer() {
            Layer::List => {
                let target = match s.focus() {
                    Item::Add => Some("playlists-action-add"),
                    Item::RefreshAll => Some("playlists-action-refresh-all"),
                    Item::AllPlaylists => Some("playlists-action-all"),
                    Item::Playlist(_) => None,
                };
                if let Some(target) = target
                    && let Some(item) = frame.actions.iter_mut().find(|a| a.id == target)
                {
                    item.focused = true;
                }
            }
            Layer::Actions { id, focus } => {
                if let Some(idx) = s.acts(id).iter().position(|act| *act == focus)
                    && let Some(item) = frame.sheet_actions.get_mut(idx)
                {
                    item.focused = true;
                }
            }
            Layer::Confirm { delete, .. } => {
                let idx = usize::from(delete);
                if let Some(item) = frame.sheet_actions.get_mut(idx) {
                    item.focused = true;
                }
            }
            Layer::Details { .. } => {
                if let Some(f) = s.details() {
                    match f.focus {
                        Some(param) => {
                            if let Some(idx) = f.params().iter().position(|p| *p == param)
                                && let Some(field) = frame.sheet_fields.get_mut(idx)
                            {
                                field.focused = true;
                            }
                        }
                        None => {
                            if let Some(item) = frame.sheet_actions.first_mut() {
                                item.focused = true;
                            }
                        }
                    }
                }
            }
        });
    }

    pub(crate) fn project(self) -> Projection {
        if !self.visible() {
            return Projection::default();
        }
        let store = self.store;
        let covered_overlay = self.covered.get();
        let (layer, editing, task, playlist_count, has_add, has_refresh_all, has_all) = store
            .read_screen(|s| {
                let items = s.items();
                (
                    s.layer(),
                    s.editing().is_some(),
                    s.opened_for(),
                    s.rows().len() as u32,
                    items.contains(&Item::Add),
                    items.contains(&Item::RefreshAll),
                    items.contains(&Item::AllPlaylists),
                )
            })
            .unwrap_or((Layer::List, false, None, 0, false, false, false));

        let (refreshing_count, showing_all) = store.read_library(|lib| {
            let active = lib
                .activity
                .values()
                .filter(|act| {
                    matches!(
                        act,
                        PlaylistActivity::Running(_) | PlaylistActivity::Checking(_)
                    )
                })
                .count() as u32;
            (active, lib.all)
        });

        let covered = covered_overlay || editing;
        let interactive = !covered;

        let mut actions = Vec::new();
        let mut register = |action: Action| {
            actions.push(action);
            u32::try_from(actions.len()).expect("playlists action count fits in u32")
        };

        let mut frame = PlaylistsFrame {
            open: true,
            covered,
            playlist_count,
            refreshing_count,
            ..PlaylistsFrame::default()
        };

        let in_list = layer == Layer::List;
        if task.is_none() {
            let header_disabled = covered || !in_list;
            frame.close = if in_list { register(Action::Close) } else { 0 };
            frame.close_label = tr("Close").to_owned();
            frame.title = tr("Playlists").to_owned();
            frame.hint = words::hint(false, Layer::List).to_owned();

            let count_text = trf(
                "{count, plural, one {# playlist} other {# playlists}}",
                &[("count", playlist_count.into())],
            );
            let refreshing_text = words::refreshing(refreshing_count as usize);
            frame.status_summary = if refreshing_text.is_empty() {
                count_text
            } else {
                format!("{count_text} · {refreshing_text}")
            };

            if has_add {
                frame.actions.push(PlaylistsActionItem {
                    id: "playlists-action-add".to_owned(),
                    title: tr("+ Add playlist").to_owned(),
                    active: false,
                    focused: false,
                    destructive: false,
                    disabled: header_disabled,
                    action: if in_list { register(Action::Add) } else { 0 },
                });
            }
            if has_refresh_all {
                frame.actions.push(PlaylistsActionItem {
                    id: "playlists-action-refresh-all".to_owned(),
                    title: tr("Refresh all playlists").to_owned(),
                    active: refreshing_count > 0,
                    focused: false,
                    destructive: false,
                    disabled: header_disabled,
                    action: if in_list {
                        register(Action::RefreshAll)
                    } else {
                        0
                    },
                });
            }
            if has_all {
                frame.actions.push(PlaylistsActionItem {
                    id: "playlists-action-all".to_owned(),
                    title: tr("All playlists").to_owned(),
                    active: showing_all,
                    focused: false,
                    destructive: false,
                    disabled: header_disabled,
                    action: if in_list {
                        register(Action::AllPlaylists)
                    } else {
                        0
                    },
                });
            }
        }

        match layer {
            Layer::List => {}
            Layer::Actions { id, .. } => {
                let guide = task == Some(Only::GuideActions);
                let contextual = guide || matches!(task, Some(Only::Actions { .. }));
                let side_panel = contextual || task == Some(Only::Management);
                let running = matches!(
                    store.read_library(|lib| lib.activity.get(&id).copied()),
                    Some(PlaylistActivity::Running(_) | PlaylistActivity::Checking(_))
                );
                let (title, subtitle, detail, notice, acts) = store
                    .read_screen(|s| {
                        let p = s.row(id);
                        (
                            p.map(|p| p.name.clone()).unwrap_or_default(),
                            p.map(words::summary).unwrap_or_default(),
                            p.map(|p| words::guide_line_with(p, LinkDisplay::OriginOnly))
                                .unwrap_or_default(),
                            s.notice()
                                .map(|n| words::notice(n).to_owned())
                                .unwrap_or_default(),
                            s.acts(id),
                        )
                    })
                    .unwrap_or_default();

                frame.sheet_kind = "actions".to_owned();
                frame.sheet_test_id = if !side_panel {
                    "playlist-actions-card".to_owned()
                } else if contextual {
                    "playlist-menu-panel".to_owned()
                } else {
                    "playlist-management-panel".to_owned()
                };
                frame.sheet_side_panel = side_panel;
                frame.sheet_title = title;
                frame.sheet_subtitle = subtitle;
                frame.sheet_detail = detail;
                frame.sheet_notice = notice;
                frame.sheet_notice_error = !frame.sheet_notice.is_empty();
                frame.sheet_dismiss = register(Action::DismissActions(id));

                for (idx, act) in acts.into_iter().enumerate() {
                    frame.sheet_actions.push(PlaylistsActionItem {
                        id: format!("playlist-act-{idx}"),
                        title: action_label(store, id, act, guide, running),
                        active: false,
                        focused: false,
                        destructive: act == Act::Delete,
                        disabled: covered,
                        action: register(Action::Act(id, act)),
                    });
                }
            }
            Layer::Confirm { id, .. } => {
                let (title, message) = store
                    .read_screen(|s| {
                        let p = s.row(id)?;
                        let shown = store.read_library(|lib| !lib.all && lib.shown == Some(id));
                        let next = shown
                            .then(|| store.next_playlist_after_deletion(id))
                            .flatten();
                        Some((
                            trf("Delete “{name}”?", &[("name", (&p.name).into())]),
                            words::delete_consequences(
                                p,
                                next.as_deref(),
                                s.rows().iter().any(|row| row.id != id),
                            ),
                        ))
                    })
                    .flatten()
                    .unwrap_or_default();

                frame.sheet_kind = "confirm".to_owned();
                frame.sheet_test_id = "playlist-delete-confirmation".to_owned();
                frame.sheet_title = title;
                frame.sheet_subtitle = message;
                frame.sheet_dismiss = register(Action::DismissConfirm(id));
                frame.sheet_actions.push(PlaylistsActionItem {
                    id: "playlist-confirm-keep".to_owned(),
                    title: tr("Keep it").to_owned(),
                    active: false,
                    focused: false,
                    destructive: false,
                    disabled: covered,
                    action: register(Action::Confirm(id, false)),
                });
                frame.sheet_actions.push(PlaylistsActionItem {
                    id: "playlist-confirm-delete".to_owned(),
                    title: tr("Delete").to_owned(),
                    active: false,
                    focused: false,
                    destructive: true,
                    disabled: covered,
                    action: register(Action::Confirm(id, true)),
                });
            }
            Layer::Details { id } => {
                let details_data = store
                    .read_screen(|s| {
                        let f = s.details()?;
                        let kind = f.kind();
                        let checking = f.checking;
                        let http_warning = f.params().iter().any(|p| {
                            p.is_link()
                                && f.value(*p)
                                    .trim()
                                    .to_ascii_lowercase()
                                    .starts_with("http://")
                        });
                        let fields: Vec<(Param, String, String, String)> = f
                            .params()
                            .iter()
                            .copied()
                            .map(|p| {
                                let err = f
                                    .error
                                    .filter(|(at, _)| *at == p)
                                    .map(|(_, e)| wizard_words::field_error(e).to_owned())
                                    .unwrap_or_default();
                                (
                                    p,
                                    words::param(p).to_owned(),
                                    words::param_value_with(f, p, LinkDisplay::OriginOnly),
                                    err,
                                )
                            })
                            .collect();
                        let notice = s.notice();
                        Some((kind, checking, http_warning, fields, notice))
                    })
                    .flatten();

                if let Some((kind, checking, http_warning, fields, notice)) = details_data {
                    let (status_text, status_error) = if let Some(n) = notice {
                        (words::notice(n).to_owned(), true)
                    } else {
                        match store.read_library(|lib| lib.activity.get(&id).copied()) {
                            Some(PlaylistActivity::Checking(progress)) if checking => (
                                trf(
                                    "Checking: {stage}",
                                    &[("stage", (&wizard_words::stage(progress)).into())],
                                ),
                                false,
                            ),
                            Some(PlaylistActivity::Rejected(f)) if !checking => {
                                (words::rejected(f), true)
                            }
                            _ => (String::new(), false),
                        }
                    };

                    frame.sheet_kind = "details".to_owned();
                    frame.sheet_test_id = "playlist-details-sheet".to_owned();
                    frame.sheet_title = words::details_title(kind).to_owned();
                    frame.sheet_subtitle = tr(
                        "New details are tried first: the playlist keeps its old ones and its channels unless the new ones work.",
                    )
                    .to_owned();
                    frame.sheet_notice = status_text;
                    frame.sheet_notice_error = status_error;
                    if http_warning {
                        frame.sheet_warning =
                            tr("Not encrypted: HTTP can expose your login and viewing activity.")
                                .to_owned();
                    }
                    // Details intentionally refuses backdrop dismiss so edits are not lost.
                    frame.sheet_dismiss = 0;

                    for (idx, (param, label, value, error)) in fields.into_iter().enumerate() {
                        frame.sheet_fields.push(PlaylistsDetailField {
                            id: format!("playlist-detail-{idx}"),
                            label,
                            value,
                            error,
                            focused: false,
                            action: register(Action::EditParam(id, param)),
                        });
                    }
                    frame.sheet_actions.push(PlaylistsActionItem {
                        id: "playlist-details-check".to_owned(),
                        title: if checking {
                            tr("Checking…")
                        } else {
                            tr("Check and save")
                        }
                        .to_owned(),
                        active: false,
                        focused: false,
                        destructive: false,
                        disabled: covered,
                        action: register(Action::CheckDetails(id)),
                    });
                }
            }
        }

        Projection {
            frame,
            actions,
            interactive,
        }
    }

    pub(super) fn apply(self, action: Action) {
        if !self.visible() || self.covered.get_untracked() {
            return;
        }
        if self.store.editing_meta().is_some() {
            return;
        }
        let Some(layer) = self.store.read_screen(|s| s.layer()) else {
            return;
        };
        match action {
            Action::Close => {
                if layer == Layer::List {
                    self.store.close();
                }
            }
            Action::Add => {
                if layer == Layer::List {
                    self.store.tap(Item::Add);
                }
            }
            Action::RefreshAll => {
                if layer == Layer::List {
                    self.store.tap(Item::RefreshAll);
                }
            }
            Action::AllPlaylists => {
                if layer == Layer::List {
                    self.store.tap(Item::AllPlaylists);
                }
            }
            Action::DismissActions(id) => {
                if matches!(layer, Layer::Actions { id: active, .. } if active == id) {
                    self.store.dismiss();
                }
            }
            Action::DismissConfirm(id) => {
                if matches!(layer, Layer::Confirm { id: active, .. } if active == id) {
                    self.store.dismiss();
                }
            }
            Action::Act(id, act) => {
                if matches!(layer, Layer::Actions { id: active, .. } if active == id) {
                    self.store.act(id, act);
                }
            }
            Action::Confirm(id, delete) => {
                if matches!(layer, Layer::Confirm { id: active, .. } if active == id) {
                    self.store.confirm(id, delete);
                }
            }
            Action::EditParam(id, param) => {
                if matches!(layer, Layer::Details { id: active } if active == id) {
                    self.store.edit_param(param);
                }
            }
            Action::CheckDetails(id) => {
                if matches!(layer, Layer::Details { id: active } if active == id) {
                    self.store.check_details();
                }
            }
        }
    }
}
