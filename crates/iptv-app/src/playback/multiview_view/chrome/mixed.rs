//! Projection for the controls inside the Rust-owned grid chrome.

use super::*;

pub(crate) type ControlRenderer = Prop<Option<Renderer<MultiviewControlsFrame>>>;

#[derive(Clone, PartialEq, JsObject)]
pub struct MultiviewControlButton {
    id: String,
    label: String,
    text: String,
    icon: String,
    action: u32,
}

#[derive(Clone, PartialEq, JsObject)]
pub struct MultiviewControlsFrame {
    mount: u32,
    version: u32,
    buttons: Vec<MultiviewControlButton>,
    limit: String,
    hint: String,
    size: f32,
    text_size: f32,
    radius: f32,
    background: String,
    muted_text: String,
}

#[derive(Clone, Copy)]
pub(crate) struct Model {
    pub(crate) store: MultiviewStore,
    pub(crate) renderer: ControlRenderer,
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Add,
    Exit,
    Listen(usize),
    ToggleSize(usize),
    Remove(usize),
}

impl Action {
    fn apply(self, store: MultiviewStore) {
        let hooks = store.hooks();
        match self {
            Self::Add => (hooks.add)(),
            Self::Exit => (hooks.exit)(),
            Self::Listen(index) => (hooks.listen)(index),
            Self::ToggleSize(index) => (hooks.toggle_enlarge)(index),
            Self::Remove(index) => (hooks.remove)(index),
        }
    }
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    tiles: Vec<(u32, usize, usize)>,
    active: usize,
    toolbar: Vec<MultiviewControlButton>,
    tile_buttons: Vec<Vec<MultiviewControlButton>>,
    actions: Vec<Action>,
    limit: String,
    hint: String,
}

impl Projection {
    fn button(
        &mut self,
        id: &str,
        label: String,
        text: String,
        icon: Option<Icon>,
        action: Action,
    ) -> MultiviewControlButton {
        let code = self.actions.len() as u32;
        self.actions.push(action);
        MultiviewControlButton {
            id: id.into(),
            label,
            text,
            icon: icon.map_or_else(String::new, |icon| {
                icons::markup(icon).replace("currentColor", "#ffffff")
            }),
            action: code,
        }
    }

    pub(crate) fn resolve(&self, action: usize) -> Option<impl FnOnce(Model) -> bool + use<>> {
        let action = *self.actions.get(action)?;
        Some(move |model: Model| {
            action.apply(model.store);
            true
        })
    }
}

impl Model {
    pub(crate) fn visible(self) -> bool {
        self.renderer.get().is_some()
            && self.store.is_open()
            && !(self.store.hooks().any_overlay_open)()
    }

    pub(crate) fn project(self) -> Projection {
        let store = self.store;
        let Some(state) = store.state() else {
            return Projection::default();
        };
        let mut projection = Projection {
            tiles: state
                .tiles()
                .iter()
                .map(|t| (t.id(), t.surface, t.channel))
                .collect(),
            active: state.active_index(),
            ..Projection::default()
        };
        if hint_shown(store) {
            projection.hint = hint_label().into();
        }
        if !(store.hooks().chrome_shows)() {
            return projection;
        }

        if let Some(limit) = device_limit(&state) {
            projection.limit = limit;
        } else {
            let label = tr("Add screen").to_owned();
            let button = projection.button(
                "multiview-add",
                label.clone(),
                format!("+  {label}"),
                None,
                Action::Add,
            );
            projection.toolbar.push(button);
        }
        let label = tr("Exit multiview").to_owned();
        let exit = projection.button("multiview-exit", label.clone(), label, None, Action::Exit);
        projection.toolbar.push(exit);

        if state.tiles().len() > 1 {
            for (index, tile) in state.tiles().iter().enumerate() {
                let name = tile_name(store, tile.channel);
                let mut buttons = Vec::new();
                if !heard_alone(store, tile.id()) {
                    buttons.push(projection.button(
                        "multiview-listen",
                        format!("{}: {name}", tr("Listen to this")),
                        String::new(),
                        Some(Icon::Volume),
                        Action::Listen(index),
                    ));
                }
                let (size_label, icon) = size_action(state.enlarged() == Some(index));
                buttons.push(projection.button(
                    "multiview-size",
                    format!("{size_label}: {name}"),
                    String::new(),
                    Some(icon),
                    Action::ToggleSize(index),
                ));
                buttons.push(projection.button(
                    "multiview-remove",
                    format!("{}: {name}", tr("Remove screen")),
                    String::new(),
                    Some(Icon::Close),
                    Action::Remove(index),
                ));
                projection.tile_buttons.push(buttons);
            }
        }
        projection
    }
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Snapshot {
    pub(crate) mount: u32,
    pub(crate) version: u32,
    pub(crate) projection: Projection,
}

impl Snapshot {
    fn part(&self, part: Part, kit: Kit) -> Option<MultiviewControlsFrame> {
        let values = &self.projection;
        let (buttons, limit, hint, size) = match part {
            Part::Toolbar if !values.toolbar.is_empty() => (
                values.toolbar.clone(),
                values.limit.clone(),
                String::new(),
                0.0,
            ),
            Part::Hint if !values.hint.is_empty() => {
                (Vec::new(), String::new(), values.hint.clone(), 0.0)
            }
            Part::Tile(index) => (
                values.tile_buttons.get(index)?.clone(),
                String::new(),
                String::new(),
                target(),
            ),
            _ => return None,
        };
        Some(MultiviewControlsFrame {
            mount: self.mount,
            version: self.version,
            buttons,
            limit,
            hint,
            size,
            text_size: if matches!(part, Part::Hint) {
                OSD_BADGE
            } else {
                OSD_DETAIL
            },
            radius: RADIUS_LARGE,
            background: format!("#{:08x}", u32::from(panel(kit))),
            muted_text: format!("#{:08x}", u32::from(tint(WHITE, TEXT_SECONDARY_ALPHA))),
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Mounted {
    pub(super) renderer: ControlRenderer,
    pub(super) frame: Memo<Snapshot>,
}

impl Mounted {
    pub(super) fn body(
        self,
        part: Part,
        kit: Kit,
        native: impl Fn() -> AnyElement + 'static,
    ) -> AnyElement {
        let key = match part {
            Part::Toolbar => "multiview-toolbar".into(),
            Part::Hint => "multiview-hint".into(),
            Part::Tile(index) => format!("multiview-tile-actions:{index}"),
        };
        when(
            move || self.renderer.get().is_some(),
            move || {
                let key = key.clone();
                dynamic(move || {
                    let render = self.renderer.get()?;
                    let frame = self.frame.with(|snapshot| snapshot.part(part, kit))?;
                    Some(
                        render
                            .render(key.clone(), frame)
                            .pointer_events(PointerEvents::BoxNone),
                    )
                })
            },
        )
        .otherwise(native)
        .into_element()
    }
}
