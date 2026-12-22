//! Favorites editor chrome transport. Each window owns its own mounted model.

use super::session::{Panel, Sessions, Stamp};
use crate::guide::fav_editor::model::{
    Control,
    pilot::{Actions, Button, Model, Paint},
};
use nsh_core::prelude::*;

const CONTROLS: [Control; 5] = [
    Control::AddAll,
    Control::AskRemove,
    Control::Done,
    Control::Cancel,
    Control::ConfirmRemove,
];

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct FavoritesButton {
    pub action: u32,
    pub label: String,
    pub focused: bool,
}

impl From<Button> for FavoritesButton {
    fn from(button: Button) -> Self {
        Self {
            action: CONTROLS
                .iter()
                .position(|&control| control == button.control)
                .expect("each Favorites control has an action ID") as u32,
            label: button.label.to_owned(),
            focused: button.focused,
        }
    }
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct FavoritesConfirmation {
    pub title: String,
    pub message: String,
    pub buttons: Vec<FavoritesButton>,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct FavoritesFrame {
    pub surface: u32,
    pub mount: u32,
    pub revision: u32,
    pub title: String,
    pub hint: String,
    pub toolbar: Vec<FavoritesButton>,
    pub confirmation: Option<FavoritesConfirmation>,
    pub scale: f32,
    pub title_size: f32,
    pub body_size: f32,
    pub caption_size: f32,
    pub button_size: f32,
}

impl Panel for Model {
    type Projection = Option<Paint>;
    type Frame = FavoritesFrame;

    fn visible(self) -> bool {
        Model::visible(self)
    }

    fn project(self) -> Self::Projection {
        self.paint()
    }

    fn frame(paint: &Self::Projection, _stamp: Stamp) -> Self::Frame {
        let Some(paint) = paint else {
            return Self::Frame::default();
        };
        FavoritesFrame {
            title: paint.title.clone(),
            hint: paint.hint.to_owned(),
            toolbar: paint
                .toolbar
                .iter()
                .copied()
                .map(FavoritesButton::from)
                .collect(),
            confirmation: paint
                .confirmation
                .as_ref()
                .map(|menu| FavoritesConfirmation {
                    title: menu.title.to_owned(),
                    message: menu.message.to_owned(),
                    buttons: menu
                        .buttons
                        .iter()
                        .copied()
                        .map(FavoritesButton::from)
                        .collect(),
                }),
            scale: paint.layout.scale,
            title_size: paint.layout.title,
            body_size: paint.layout.body,
            caption_size: paint.layout.caption,
            button_size: paint.layout.button,
            ..FavoritesFrame::default()
        }
    }
}

// Keyboard/pointer paint changes do not change the interaction represented by a button.
#[derive(Clone, Copy)]
struct Input(Model);

impl Panel for Input {
    type Projection = Option<Actions>;
    type Frame = Option<Stamp>;

    fn visible(self) -> bool {
        self.0.visible()
    }

    fn project(self) -> Self::Projection {
        self.0.actions()
    }

    fn frame(actions: &Self::Projection, stamp: Stamp) -> Self::Frame {
        actions.map(|_| stamp)
    }
}

pub(crate) fn bind(surface: usize, model: Model) {
    Sessions::bind(surface, model, None);
    Sessions::bind(surface, Input(model), None);
}

fn frame(surface: u32) -> Memo<FavoritesFrame> {
    let visual = Sessions::<Model>::frame(surface);
    let action = Sessions::<Input>::frame(surface);
    computed(move || {
        let mut frame = visual.get();
        if let Some(stamp) = action.get() {
            frame.surface = stamp.surface;
            frame.mount = stamp.mount;
            frame.revision = stamp.version;
        }
        frame
    })
}

#[derive(JsObject)]
pub struct FavoritesCommand {
    pub surface: u32,
    pub mount: u32,
    pub revision: u32,
    pub action: u32,
}

fn send(command: FavoritesCommand) {
    let Some(&control) = CONTROLS.get(command.action as usize) else {
        return;
    };
    Sessions::<Input>::send(
        Stamp {
            surface: command.surface,
            mount: command.mount,
            version: command.revision,
        },
        |actions| {
            let actions = actions.filter(|actions| actions.offers(control))?;
            Some(move |input: Input| input.0.dispatch(control, actions))
        },
    );
}

#[module]
pub struct FavoritesPilot;
#[module]
impl FavoritesPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<FavoritesFrame> {
        frame(surface)
    }

    pub fn send(command: FavoritesCommand, _cx: &mut ModuleCx) {
        send(command);
    }
}

#[cfg(all(test, feature = "mixed-pilot"))]
mod tests {
    use super::*;
    use crate::guide::fav_editor::model::pilot::Layout;
    use crate::kit::facts::TouchHook;
    use crate::stores::{
        fakes::favorites_editor::{FakeFavoritesEditorPort, FakeFavoritesEditorState},
        favorites_editor::{FavoritesEditorHooks, FavoritesEditorStore},
    };
    use iptv_presentation::lists::{ALL, ChannelList, ListId};
    use nsh_core::element::create_root;
    use std::rc::Rc;

    fn confirm(frame: &FavoritesFrame) -> FavoritesCommand {
        FavoritesCommand {
            surface: frame.surface,
            mount: frame.mount,
            revision: frame.revision,
            action: frame.confirmation.as_ref().unwrap().buttons[1].action,
        }
    }

    #[test]
    fn favorites_confirmation_is_bound_to_its_request_opening_and_exposure() {
        let runtime = nsh_core::element::Runtime::default();
        let _guard = runtime.enter();
        let state = Rc::new(FakeFavoritesEditorState::default());
        state.favorites.borrow_mut().extend([0, 1, 2]);
        let (owner, (editor, covered, cover_on_touch, frame)) = create_root(|| {
            let shared = Rc::clone(&state);
            let editor = FavoritesEditorStore::new(
                FakeFavoritesEditorPort {
                    state: Rc::clone(&state),
                },
                FavoritesEditorHooks {
                    current_guide_list: Rc::new(|| Rc::new(ChannelList::new(ALL, vec![0, 1, 2]))),
                    with_favorites: Rc::new(move |f| f(&shared.favorites.borrow())),
                    score_privacy: Rc::new(crate::root::sports_watch::visible_privacy_for_tests),
                },
            );
            let covered = signal(false);
            let cover_on_touch = signal(false);
            bind(
                1,
                Model {
                    store: editor,
                    touch: TouchHook::new(move || {
                        if cover_on_touch.get_untracked() {
                            covered.set(true);
                        }
                    }),
                    covered: computed(move || covered.get()),
                    header: computed(|| true),
                    menu: computed(|| true),
                    layout: computed(|| Layout {
                        scale: 1.0,
                        keys_shown: true,
                        title: 22.0,
                        body: 16.0,
                        caption: 15.0,
                        button: 18.0,
                    }),
                },
            );
            (editor, covered, cover_on_touch, frame(1))
        });

        editor.open(&ListId::All, None);
        let original_row = editor.row_target(1).unwrap();
        editor.request_clear();
        let first = frame.get();
        editor.resolve_clear(false);
        editor.request_clear();
        let second = frame.get();
        assert_eq!(second.confirmation, first.confirmation);
        send(confirm(&first));
        assert!(editor.clear_confirmation().is_some());

        editor.close();
        editor.open(&ListId::All, None);
        assert_ne!(editor.row_target(1), Some(original_row));
        editor.request_clear();
        let reopened = frame.get();
        send(confirm(&second));
        assert!(editor.clear_confirmation().is_some());

        cover_on_touch.set(true);
        send(confirm(&reopened));
        let covered_frame = frame.get();
        send(confirm(&covered_frame));
        cover_on_touch.set(false);
        covered.set(false);
        let uncovered = frame.get();
        send(confirm(&reopened));
        assert_eq!(state.favorites.borrow().len(), 3);
        assert!(editor.clear_confirmation().is_some());

        send(confirm(&uncovered));
        assert!(state.favorites.borrow().is_empty());
        assert_eq!(editor.clear_confirmation(), None);
        owner.dispose();
    }
}
