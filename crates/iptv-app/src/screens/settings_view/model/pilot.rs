//! Versioned display data. Action indices are scoped to a single projection.
//! Keep row identity (including playlist incarnation) private on the Rust side.
use super::{Action, Model, PlaylistControl, SettingsStore};
use crate::kit::{i18n::tr, settings_words as words};
use crate::stores::settings_screen::RowId;
use crate::stores::settings_screen::{EditorAction, SettingsRowKind};
use nsh_core::prelude::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Edit {
    Cancel,
    Commit,
    Text,
    Submit(String),
    Step(i64),
    Pick(usize),
}
impl Edit {
    pub(super) fn apply(self, store: SettingsStore) {
        let action = match self {
            Self::Text => return,
            Self::Submit(input) => {
                store.editor_action(EditorAction::SetText(input));
                EditorAction::Commit
            }
            Self::Commit => EditorAction::Commit,
            Self::Cancel => EditorAction::Cancel,
            Self::Step(n) => EditorAction::Step(n),
            Self::Pick(i) => EditorAction::Pick(i),
        };
        store.editor_action(action);
    }
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    pub(crate) frame: Frame,
    actions: Vec<Action>,
}

impl Projection {
    pub(crate) fn resolve(&self, index: u32, input: String) -> Option<impl FnOnce(Model) + use<>> {
        let mut action = self.actions.get(index.checked_sub(1)? as usize)?.clone();
        if action == Action::Editor(Edit::Text) {
            action = Action::Editor(Edit::Submit(input));
        }
        Some(move |model: Model| model.apply(action))
    }
}
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub active: bool,
    pub disabled: bool,
    pub playlist: bool,
    pub toggle: bool,
    pub action: u32,
    pub more: u32,
    pub delete: u32,
}
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct Frame {
    pub surface: u32,
    pub version: u32,
    pub close: u32,
    pub commit: u32,
    pub dismiss: u32,
    pub plus: u32,
    pub minus: u32,
    pub mount: u32,
    pub pages: Vec<Item>,
    pub rows: Vec<Item>,
    pub options: Vec<Item>,
    pub subject: String,
    pub cancel: String,
    pub amount: String,
    pub form: String,
    pub initial: String,
    pub message: String,
    pub range: String,
    pub save: String,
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
impl Model {
    pub(crate) fn visible(self) -> bool {
        self.store.is_open() && self.store.vpn_overlay().2.is_none()
    }
    pub(crate) fn project(self) -> Projection {
        let store = self.store;
        let mut actions = Vec::new();
        let mut register = |action| {
            actions.push(action);
            u32::try_from(actions.len()).expect("settings action count fits in u32")
        };
        let mut f = Frame {
            cancel: tr("Cancel").into(),
            save: tr("Done").into(),
            ..Frame::default()
        };
        if let Some(e) = store.text_editor() {
            f.form = "text".into();
            f.commit = register(Action::Editor(Edit::Text));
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
            f.form = "number".into();
            f.commit = register(Action::Editor(Edit::Commit));
            f.plus = register(Action::Editor(Edit::Step(1)));
            f.minus = register(Action::Editor(Edit::Step(-1)));
            f.subject = e.subject.into();
            f.amount = e.shown;
            f.range = e.range;
        } else if let Some(e) = store.choice_editor() {
            f.form = "choice".into();
            f.subject = e.subject.into();
            f.options = e
                .options
                .into_iter()
                .enumerate()
                .map(|(i, (title, _))| Item {
                    action: register(Action::Editor(Edit::Pick(i))),
                    ..Item::new(format!("option-{i}"), title, i == e.selected)
                })
                .collect();
        } else {
            f.form = "pages".into();
            f.close = register(Action::Close);
            let (pages, selected, _) = self.pages.get();
            for (i, p) in pages.iter().enumerate() {
                f.pages.push(Item {
                    action: register(Action::Page(i)),
                    ..Item::new(
                        format!("page-{}", p.key),
                        words::page(p.key),
                        Some(i) == selected,
                    )
                });
            }
            f.message = store.footer_text();
            for (i, row) in self.rows.get().into_iter().enumerate() {
                let id = row
                    .id
                    .map(row_key)
                    .unwrap_or_else(|| format!("heading-{i}"));
                let mut item = Item::new(
                    id,
                    [row.title.as_str(), row.value.as_str(), row.note.as_str()]
                        .into_iter()
                        .filter(|v| !v.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · "),
                    matches!(
                        row.kind,
                        SettingsRowKind::Switch { on: true }
                            | SettingsRowKind::Playlist { enabled: true, .. }
                    ),
                );
                item.disabled = !row.lit || row.id.is_none();
                item.playlist = matches!(row.kind, SettingsRowKind::Playlist { .. });
                item.toggle = matches!(row.kind, SettingsRowKind::Switch { .. });
                if !item.disabled {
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
        Projection { frame: f, actions }
    }
}
