//! Opt-in integration pilot. The Rust root still owns windows and player surfaces.
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::i18n::tr;
use crate::screens::{channels_view, settings_view};
use crate::stores::settings_screen::EditorAction;
use crate::stores::{channels_list::ChannelsListStore, settings_screen::SettingsStore};
use iptv_presentation::settings::screen::RowId;
use nsh_core::prelude::*;

#[derive(Debug, Clone, PartialEq, Props)]
pub struct MixedRootProps {
    pub channels: Prop<Option<Slot>>,
    pub settings: Prop<Option<Slot>>,
}

#[component]
pub fn MixedRoot(props: MixedRootProps) -> impl IntoElement {
    global::<Option<MixedRootProps>>().set(Some(props));
    cleanup(|| global::<Option<MixedRootProps>>().set(None));
    crate::shell::app::app_content()
}

#[derive(Clone, Copy)]
struct Channels(ChannelsListStore, Kit, TouchHook);

#[component]
pub fn NativeChannelList() -> impl IntoElement {
    let Channels(store, kit, touch) = global::<Option<Channels>>()
        .get_untracked()
        .expect("channel slot placed under app");
    view()
        .absolute()
        .inset_0()
        .test_id("native-channel-host")
        .pointer_events(PointerEvents::BoxNone)
        .child(channels_view::layer(store, kit, touch))
}

pub(crate) fn channels(
    primary: bool,
    store: ChannelsListStore,
    kit: Kit,
    touch: TouchHook,
) -> impl IntoElement {
    if primary && let Some(props) = global::<Option<MixedRootProps>>().get_untracked() {
        global::<Option<Channels>>().set(Some(Channels(store, kit, touch)));
        cleanup(|| global::<Option<Channels>>().set(None));
        return props.channels.place(|s| {
            s.absolute()
                .inset_0()
                .pointer_events(PointerEvents::BoxNone)
        });
    }
    channels_view::layer(store, kit, touch).into_element()
}

#[derive(Clone, Copy)]
struct Binding {
    owner: Owner,
    store: SettingsStore,
    touch: TouchHook,
    mount: u32,
}

struct Bridge {
    active: Signal<Option<Binding>>,
    frame: Memo<Frame>,
    next: std::cell::Cell<u32>,
}
impl Default for Bridge {
    fn default() -> Self {
        let active =
            nsh_core::element::signal_with(None::<Binding>, nsh_core::element::SignalEquals::Never);
        let visible = computed(move || {
            let Some(b) = active.get().filter(|b| b.owner.is_live()) else {
                return Frame::default();
            };
            if !b.store.is_open() || b.store.vpn_overlay().2.is_some() {
                return Frame::default();
            }
            let mut f = project(b.store, 0);
            f.mount = b.mount;
            f
        });
        let version = std::cell::Cell::new(0u32);
        let frame = computed(move || {
            let mut f = visible.get();
            version.set(version.get().checked_add(1).unwrap());
            f.version = version.get();
            f
        });
        Self {
            active,
            frame,
            next: std::cell::Cell::new(0),
        }
    }
}

pub(crate) fn settings(
    primary: bool,
    covered: impl Fn() -> bool + Copy + 'static,
    store: SettingsStore,
    kit: Kit,
    touch: TouchHook,
) -> impl IntoElement {
    if primary && let Some(props) = global::<Option<MixedRootProps>>().get_untracked() {
        return when(
            move || store.is_open() && store.vpn_overlay().2.is_none(),
            move || {
                let (active, mount) = global::<Bridge>().with_untracked(|b| {
                    b.next.set(b.next.get().checked_add(1).unwrap());
                    (b.active, b.next.get())
                });
                let shown = computed(move || store.shown_pages());
                effect(move || {
                    shown.with(|_| ());
                    untracked(|| store.refresh_screen());
                });
                active.set(Some(Binding {
                    owner: Owner::current(),
                    store,
                    touch,
                    mount,
                }));
                cleanup(move || {
                    if active.get_untracked().is_some_and(|a| a.mount == mount) {
                        active.set(None)
                    }
                });
                view()
                    .absolute()
                    .inset_0()
                    .test_id("settings-screen")
                    .accessibility_elements_hidden(covered)
                    .child(props.settings.place(|s| s.absolute().inset_0()))
            },
        )
        .otherwise(move || settings_view::layer(store, kit, touch, covered))
        .into_element();
    }
    settings_view::layer(store, kit, touch, covered).into_element()
}

#[module]
pub struct SettingsPilot;
#[module]
impl SettingsPilot {
    pub fn frame(_cx: &mut ModuleCx) -> Memo<Frame> {
        global::<Bridge>().with_untracked(|b| b.frame)
    }
    pub fn send(mount: u32, version: u32, command: String, input: String, _cx: &mut ModuleCx) {
        let (active, frame) = global::<Bridge>().with_untracked(|b| (b.active, b.frame));
        let Some(b) = active.get_untracked() else {
            return;
        };
        if b.mount != mount
            || !b.owner.is_live()
            || !b.store.is_open_untracked()
            || frame.get_untracked().version != version
        {
            return;
        }
        b.owner.run(|| {
            b.touch.notify();
            if command == "close" {
                b.store.close()
            } else {
                dispatch(b.store, frame, version, &command, &input)
            }
        })
    }
}

pub fn registry() -> Registry {
    let mut r = Registry::ui_set("patina/pilot");
    r.register::<MixedRoot>()
        .register::<NativeChannelList>()
        .module::<SettingsPilot>();
    r
}

use crate::kit::settings_words as words;
use crate::stores::settings_screen::SettingsRowKind;

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub active: bool,
    pub disabled: bool,
    pub playlist: bool,
    pub toggle: bool,
}
#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct Frame {
    pub version: u32,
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
use crate::stores::settings_screen::{PlaylistControl, SettingsRowView};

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
fn project(store: SettingsStore, version: u32) -> Frame {
    let mut f = Frame {
        version,
        cancel: tr("Cancel").into(),
        save: tr("Done").into(),
        ..Frame::default()
    };
    if let Some(e) = store.text_editor() {
        f.form = "text".into();
        f.subject = e.subject.into();
        f.initial = e.text;
        if e.invalid {
            f.message = tr("That is not a valid value here").into();
        }
    } else if let Some(e) = store.confirm_editor() {
        f.form = "confirm".into();
        f.subject = e.subject.into();
        f.message = e.question.into();
        f.save = e.subject.into();
    } else if let Some(e) = store.number_editor() {
        f.form = "number".into();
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
            .map(|(i, (title, _))| Item::new(format!("option-{i}"), title, i == e.selected))
            .collect();
    } else {
        f.form = "pages".into();
        let (pages, selected, _) = store.pages_view();
        for (i, p) in pages.iter().enumerate() {
            f.pages.push(Item::new(
                format!("page-{}", p.key),
                words::page(p.key),
                Some(i) == selected,
            ));
        }
        f.message = store.footer_text();
        for (i, row) in store.rows_view().into_iter().enumerate() {
            let id = row
                .id
                .map(row_key)
                .unwrap_or_else(|| format!("heading-{i}"));
            let mut item = Item::new(
                id,
                [row.title, row.value, row.note]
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
            f.rows.push(item);
        }
    }
    f
}

fn dispatch(store: SettingsStore, view: Memo<Frame>, version: u32, command: &str, input: &str) {
    let f = view.get_untracked();
    if f.version != version {
        return;
    }
    let option = || f.options.iter().position(|item| item.id == command);
    match (f.form.as_str(), command) {
        ("text" | "confirm" | "number" | "choice", "cancel") => {
            store.editor_action(EditorAction::Cancel)
        }
        ("text", "save") => {
            store.editor_action(EditorAction::SetText(input.into()));
            store.editor_action(EditorAction::Commit);
        }
        ("confirm" | "number", "save") => store.editor_action(EditorAction::Commit),
        ("number", "minus" | "plus") => {
            store.editor_action(EditorAction::Step(if command == "plus" { 1 } else { -1 }))
        }
        ("choice", _) => {
            if let Some(i) = option() {
                store.editor_action(EditorAction::Pick(i))
            }
        }
        ("pages", _) => {
            if let Some(i) = f.pages.iter().position(|item| item.id == command) {
                store.tap_page(i)
            } else {
                let (id, control) = if let Some(k) = command.strip_prefix("more-") {
                    (k, Some(PlaylistControl::More))
                } else if let Some(k) = command.strip_prefix("delete-") {
                    (k, Some(PlaylistControl::Delete))
                } else {
                    (command, None)
                };
                let Some(item) = f.rows.iter().find(|r| r.id == id && !r.disabled) else {
                    return;
                };
                if control.is_some() && !item.playlist {
                    return;
                }
                let matches = |row: &&SettingsRowView| row.id.is_some_and(|r| row_key(r) == id);
                if let Some(row) = store.rows_view().iter().find(matches) {
                    store.press_row(
                        row,
                        control.or_else(|| item.playlist.then_some(PlaylistControl::Visibility)),
                    );
                }
            }
        }
        _ => (),
    }
}
