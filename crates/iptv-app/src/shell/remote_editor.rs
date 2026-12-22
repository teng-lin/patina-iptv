//! Pure view for the remote/keyboard bindings editor (`RemoteEditorStore`).

use iptv_nav::Press;
use iptv_nav::remap::{Confirm, Field};
use iptv_presentation::capabilities::Keys;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
#[cfg(feature = "mixed-screens")]
use crate::kit::fonts::{CAPTION as CAPTION_SIZE, LIST_ITEM, LIST_SECONDARY, TITLE};
use crate::kit::i18n::{tr, trf};
use crate::kit::remote_keys::{action_name, context_name, key_name};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::remote_editor::{RemoteEditorStore, RemoteSnapshot, RemoteStatus};

/// Under the screen's title: how the rows are used.
const CAPTION: &str = crate::kit::i18n::key(
    "Up/Down chooses a row; Left/Right or tap changes it. \
     Save applies immediately. Back remains available.",
);

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProjectedRow {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) focused: bool,
    pub(crate) field: Field,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RemoteEditorProjection {
    pub(crate) covered: bool,
    pub(crate) title: &'static str,
    pub(crate) close_label: &'static str,
    pub(crate) caption: &'static str,
    pub(crate) status: String,
    pub(crate) rows: Vec<ProjectedRow>,
    pub(crate) confirm: Option<Confirm>,
    pub(crate) confirm_question: &'static str,
    pub(crate) confirm_cancel_label: &'static str,
    pub(crate) confirm_accept_label: &'static str,
    pub(crate) accept: bool,
    pub(crate) scale: f32,
    pub(crate) title_text_size: f32,
    pub(crate) body_text_size: f32,
    pub(crate) caption_text_size: f32,
    pub(crate) row_text_size: f32,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RemoteEditorAction {
    Close,
    Field(Field),
    ConfirmCancel,
    ConfirmAccept,
}

#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct RemoteEditorModel {
    store: RemoteEditorStore,
    scale: Scale,
    covered: Memo<bool>,
}

#[cfg(feature = "mixed-screens")]
impl RemoteEditorModel {
    pub(crate) fn new(store: RemoteEditorStore, scale: Scale, covered: Memo<bool>) -> Self {
        Self {
            store,
            scale,
            covered,
        }
    }

    pub(crate) fn visible(self) -> bool {
        self.store.is_open()
    }

    pub(crate) fn project(self) -> Option<RemoteEditorProjection> {
        let snapshot = self.store.snapshot()?;
        let covered = self.covered.get();
        let rows = self
            .store
            .fields()
            .into_iter()
            .map(|field| ProjectedRow {
                id: format!("remote-{field:?}"),
                label: field_label(&snapshot, field),
                focused: snapshot.focus == field,
                field,
            })
            .collect();
        let confirm_question = match snapshot.confirm {
            Some(Confirm::Replace) => tr("Replace the existing binding?"),
            Some(Confirm::Reset) => tr("Restore all defaults?"),
            None => "",
        };
        Some(RemoteEditorProjection {
            covered,
            title: title(self.store),
            close_label: tr("Close"),
            caption: tr(CAPTION),
            status: status_text(self.store),
            rows,
            confirm: snapshot.confirm,
            confirm_question,
            confirm_cancel_label: tr("Cancel"),
            confirm_accept_label: tr("Confirm"),
            accept: snapshot.accept,
            scale: self.scale.get(),
            title_text_size: self.scale.text_scaled(TITLE),
            body_text_size: self.scale.text_scaled(LIST_SECONDARY),
            caption_text_size: self.scale.text_scaled(CAPTION_SIZE),
            row_text_size: self.scale.text_scaled(LIST_ITEM),
        })
    }

    pub(crate) fn dispatch(self, action: RemoteEditorAction) -> bool {
        if self.covered.get_untracked() || !untracked(|| self.store.is_open()) {
            return false;
        }
        let confirm_open = untracked(|| self.store.confirm()).is_some();
        match (confirm_open, action) {
            (true, RemoteEditorAction::ConfirmCancel) => {
                self.store.cancel_confirm();
                true
            }
            (true, RemoteEditorAction::ConfirmAccept) => {
                self.store.confirm_accept();
                true
            }
            (false, RemoteEditorAction::Close) => {
                self.store.close();
                true
            }
            (false, RemoteEditorAction::Field(field)) => {
                self.store.activate(field);
                true
            }
            _ => false,
        }
    }
}

fn field_label(s: &RemoteSnapshot, field: Field) -> String {
    match field {
        Field::Context => trf(
            "Context: {context}",
            &[("context", context_name(s.context).into())],
        ),
        Field::Key => trf("Key: {key}", &[("key", (&key_name(s.key)).into())]),
        Field::Press => {
            let press = if s.press == Press::Long {
                tr("Hold")
            } else {
                tr("Short")
            };
            trf("Press: {press}", &[("press", press.into())])
        }
        Field::Action => trf(
            "Action: {action}",
            &[("action", action_name(s.action).into())],
        ),
        Field::Capture => tr("Capture next remote key").into(),
        Field::Save => {
            if s.can_save {
                tr("Save binding").into()
            } else {
                tr("Choose an allowed action (short Back is reserved)").into()
            }
        }
        Field::Clear => tr("Clear this override / use default").into(),
        Field::Reset => tr("Restore all default bindings").into(),
    }
}

fn status_text(store: RemoteEditorStore) -> String {
    match store.status() {
        Some(RemoteStatus::Capturing) => tr("Press a key now. Back cancels capture.").into(),
        Some(RemoteStatus::Binding { effective, custom }) => {
            let effective = effective.map_or(tr("Nothing"), action_name);
            let action = [("action", effective.into())];
            if custom {
                trf("Currently: {action} · custom binding", &action)
            } else {
                trf("Currently: {action} · default binding", &action)
            }
        }
        None => String::new(),
    }
}

fn title(store: RemoteEditorStore) -> &'static str {
    match store.keys_kind() {
        Keys::Keyboard => tr("Keyboard shortcuts"),
        Keys::Remote => tr("Remote bindings"),
    }
}

fn field_row(
    store: RemoteEditorStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    field: Field,
) -> impl IntoElement {
    ui_kit::action_kit(
        kit,
        touch,
        size,
        move || {
            store
                .snapshot()
                .map(|s| field_label(&s, field))
                .unwrap_or_default()
        },
        move || store.snapshot().is_some_and(|s| s.focus == field),
        0xFFFFFF,
        move || store.activate(field),
    )
    .test_id(&format!("remote-{field:?}"))
    .accessibility_elements_hidden(move || store.confirm().is_some())
}

fn confirm_sheet(
    store: RemoteEditorStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) -> impl IntoElement {
    let question = move || {
        if store.confirm() == Some(Confirm::Replace) {
            tr("Replace the existing binding?")
        } else {
            tr("Restore all defaults?")
        }
    };
    view()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .bg(crate::tint(0, 190))
        .child(
            ui_kit::card_kit(kit, size, 600.0)
                .child(ui_kit::title(size, question))
                .child(ui_kit::action_kit(
                    kit,
                    touch,
                    size,
                    move || tr("Cancel"),
                    move || !store.accept(),
                    0xFFFFFF,
                    move || store.cancel_confirm(),
                ))
                .child(ui_kit::action_kit(
                    kit,
                    touch,
                    size,
                    move || tr("Confirm"),
                    move || store.accept(),
                    0xFFFFFF,
                    move || store.confirm_accept(),
                )),
        )
}

fn native_contents(store: RemoteEditorStore, kit: Kit, touch: TouchHook, size: Scale) -> View {
    view()
        .flex_1()
        .gap(move || size.px(12.0))
        .child(
            ui_kit::header_kit(kit, touch, size, title(store), move || store.close())
                .accessibility_elements_hidden(move || store.confirm().is_some()),
        )
        .child(
            ui_kit::caption(size, tr(CAPTION))
                .accessibility_elements_hidden(move || store.confirm().is_some()),
        )
        .child(
            ui_kit::body(size, move || status_text(store))
                .accessibility_elements_hidden(move || store.confirm().is_some()),
        )
        .children(
            store
                .fields()
                .into_iter()
                .map(move |field| field_row(store, kit, touch, size, field)),
        )
        .child(when(
            move || store.confirm().is_some(),
            move || confirm_sheet(store, kit, touch, size),
        ))
}

pub(crate) fn layer(
    store: RemoteEditorStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let size = Scale::new();
    when(
        move || store.is_open(),
        move || {
            ui_kit::screen_kit(kit, size)
                .test_id("remote-editor-screen")
                .accessibility_elements_hidden(covered)
                .child(native_contents(store, kit, touch, size))
        },
    )
}

#[cfg(feature = "mixed-screens")]
pub(crate) type RemoteEditorRenderer = Prop<Option<Renderer<crate::mixed::RemoteEditorFrame>>>;

#[cfg(feature = "mixed-screens")]
pub(crate) fn mixed_layer(
    render: Option<RemoteEditorRenderer>,
    bind: impl Fn(RemoteEditorModel) -> Memo<crate::mixed::RemoteEditorFrame> + Copy + 'static,
    store: RemoteEditorStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> AnyElement {
    let Some(render) = render else {
        return layer(store, kit, touch, covered).into_element();
    };
    let size = Scale::new();
    when(
        move || store.is_open(),
        move || {
            let screen = ui_kit::screen_kit(kit, size)
                .test_id("remote-editor-screen")
                .accessibility_elements_hidden(covered);
            let is_covered = computed(covered);
            screen.child(
                when(
                    move || render.get().is_some(),
                    move || {
                        let frame = bind(RemoteEditorModel::new(store, size, is_covered));
                        dynamic(move || {
                            let render = render.get()?;
                            let frame = frame.get();
                            (frame.open && frame.mount > 0).then(|| {
                                let key = format!("{}:{}", frame.surface, frame.mount);
                                render.render(key, frame).flex_1()
                            })
                        })
                    },
                )
                .otherwise(move || native_contents(store, kit, touch, size)),
            )
        },
    )
    .into_element()
}
