//! Projection for the controls inside the Rust-owned grid chrome.

use std::ops::Range;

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
    Size { index: usize, enlarged: bool },
    Remove(usize),
}

impl Action {
    fn apply(self, store: MultiviewStore) {
        let hooks = store.hooks();
        match self {
            Self::Add => (hooks.add)(),
            Self::Exit => (hooks.exit)(),
            Self::Listen(index) => (hooks.listen)(index),
            Self::Size { index, .. } => (hooks.toggle_enlarge)(index),
            Self::Remove(index) => (hooks.remove)(index),
        }
    }

    fn paint(self, code: usize, names: &[String]) -> MultiviewControlButton {
        let (id, label, text, icon) = match self {
            Self::Add => {
                let label = tr("Add screen");
                (
                    "multiview-add",
                    label.to_owned(),
                    format!("+  {label}"),
                    None,
                )
            }
            Self::Exit => {
                let label = tr("Exit multiview");
                ("multiview-exit", label.to_owned(), label.to_owned(), None)
            }
            Self::Listen(index) => (
                "multiview-listen",
                format!("{}: {}", tr("Listen to this"), names[index]),
                String::new(),
                Some(Icon::Volume),
            ),
            Self::Size { index, enlarged } => {
                let (label, icon) = size_action(enlarged);
                (
                    "multiview-size",
                    format!("{label}: {}", names[index]),
                    String::new(),
                    Some(icon),
                )
            }
            Self::Remove(index) => (
                "multiview-remove",
                format!("{}: {}", tr("Remove screen"), names[index]),
                String::new(),
                Some(Icon::Close),
            ),
        };
        MultiviewControlButton {
            id: id.into(),
            label,
            text,
            icon: icon.map_or_else(String::new, |icon| {
                icons::markup(icon).replace("currentColor", "#ffffff")
            }),
            action: code as u32,
        }
    }
}

// This equality defines command validity. Captions are read only in paint.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Projection {
    tiles: Vec<(u32, usize, usize)>,
    active: usize,
    toolbar: Range<usize>,
    tile_buttons: Vec<Range<usize>>,
    actions: Vec<Action>,
}

impl Projection {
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
        self.renderer.get().is_some() && self.store.is_open() && !(self.store.hooks().covered)()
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
        if !(store.hooks().chrome_shows)() {
            return projection;
        }

        if state.can_add() {
            projection.actions.push(Action::Add);
        }
        projection.actions.push(Action::Exit);
        projection.toolbar = 0..projection.actions.len();

        if state.tiles().len() > 1 {
            for (index, tile) in state.tiles().iter().enumerate() {
                let start = projection.actions.len();
                if !heard_alone(store, tile.id()) {
                    projection.actions.push(Action::Listen(index));
                }
                projection.actions.push(Action::Size {
                    index,
                    enlarged: state.enlarged() == Some(index),
                });
                projection.actions.push(Action::Remove(index));
                projection
                    .tile_buttons
                    .push(start..projection.actions.len());
            }
        }
        projection
    }
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Snapshot {
    mount: u32,
    version: u32,
    projection: Projection,
    buttons: Vec<MultiviewControlButton>,
    limit: String,
    hint: String,
}

impl Snapshot {
    pub(crate) fn new(mount: u32, version: u32, projection: &Projection) -> Self {
        Self {
            mount,
            version,
            projection: projection.clone(),
            ..Self::default()
        }
    }

    pub(crate) fn paint(&mut self, store: MultiviewStore) {
        let commands = &self.projection;
        if hint_shown(store) {
            self.hint = hint_label().to_owned();
        }
        if commands.toolbar.is_empty() {
            return;
        }
        self.limit = with_state(store, device_limit)
            .flatten()
            .unwrap_or_default();
        let names: Vec<_> = if commands.tile_buttons.is_empty() {
            Vec::new()
        } else {
            commands
                .tiles
                .iter()
                .map(|&(_, _, channel)| tile_name(store, channel))
                .collect()
        };
        self.buttons = commands
            .actions
            .iter()
            .enumerate()
            .map(|(code, action)| action.paint(code, &names))
            .collect();
    }

    fn part(&self, part: Part, kit: Kit) -> Option<MultiviewControlsFrame> {
        let values = &self.projection;
        let (buttons, limit, hint, size) = match part {
            Part::Toolbar if !values.toolbar.is_empty() => (
                self.buttons[values.toolbar.clone()].to_vec(),
                self.limit.clone(),
                String::new(),
                0.0,
            ),
            Part::Hint if !self.hint.is_empty() => {
                (Vec::new(), String::new(), self.hint.clone(), 0.0)
            }
            Part::Tile(index) => (
                self.buttons[values.tile_buttons.get(index)?.clone()].to_vec(),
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
