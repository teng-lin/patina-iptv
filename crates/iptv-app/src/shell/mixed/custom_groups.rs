//! Transport for the primary window's mounted Custom Groups chrome.
use super::session::{Panel, Sessions, Stamp};
use crate::kit::facts::TouchHook;
use crate::library_ui::custom_groups::{
    CustomGroupsFrame, Model, OrdinaryAction, OrdinaryControls,
};
use nsh_core::prelude::*;

#[derive(JsObject)]
pub struct CustomGroupsCommand {
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl Panel for Model {
    type Projection = CustomGroupsFrame;
    type Frame = CustomGroupsFrame;

    fn visible(self) -> bool {
        true
    }

    fn project(self) -> Self::Projection {
        self.visual()
    }

    fn frame(projection: &Self::Projection, _: Stamp) -> Self::Frame {
        projection.clone()
    }
}

// Focus, status and theme repaint independently of command validity.
#[derive(Clone, Copy)]
struct Actions(Model);

impl Panel for Actions {
    type Projection = Option<OrdinaryControls>;
    type Frame = Option<Stamp>;

    fn visible(self) -> bool {
        self.0.interactive()
    }

    fn project(self) -> Self::Projection {
        self.0.actions()
    }

    fn frame(_: &Self::Projection, stamp: Stamp) -> Self::Frame {
        Some(stamp)
    }
}

pub(crate) fn bind(model: Model, touch: TouchHook) {
    Sessions::bind(0, model, None);
    Sessions::bind(0, Actions(model), Some(touch));
}

#[module]
pub struct CustomGroupsPilot;

#[module]
impl CustomGroupsPilot {
    pub fn frame(_cx: &mut ModuleCx) -> Memo<CustomGroupsFrame> {
        let visual = Sessions::<Model>::frame(0);
        let stamp = Sessions::<Actions>::frame(0);
        computed(move || {
            let mut frame = visual.get();
            if let Some(stamp) = stamp.get() {
                frame.mount = stamp.mount;
                frame.version = stamp.version;
            }
            frame
        })
    }

    pub fn send(command: CustomGroupsCommand, _cx: &mut ModuleCx) {
        Sessions::<Actions>::send(
            Stamp {
                surface: 0,
                mount: command.mount,
                version: command.version,
            },
            |current| {
                let current = current.as_ref()?;
                let action = match command.action.checked_sub(1) {
                    None => OrdinaryAction::Close,
                    Some(at) if (at as usize) < current.len => OrdinaryAction::Control(at as usize),
                    Some(_) => return None,
                };
                let expected = current.clone();
                Some(move |actions: Actions| actions.0.press(&expected, action))
            },
        );
    }
}
