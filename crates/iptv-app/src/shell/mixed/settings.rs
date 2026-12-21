//! NSH transport only. One slot per supported surface, one lease per opening.
use crate::kit::facts::TouchHook;
use crate::screens::settings_view::model::{
    Model,
    contract::{Frame, Projection},
};
use nsh_core::prelude::*;

use super::session::{InputSource, Panel, Sessions, Stamp};
impl Panel for Model {
    type Projection = Projection;
    type Frame = Frame;
    fn visible(self) -> bool {
        Model::visible(self)
    }
    fn project(self) -> Projection {
        Model::project(self)
    }
    fn frame(p: &Projection, stamp: Stamp) -> Frame {
        Frame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..p.frame.clone()
        }
    }
}

pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) {
    Sessions::bind(surface, model, Some(touch))
}
#[derive(JsObject)]
pub struct Command {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
    pub input: String,
}

#[module]
pub struct SettingsBridge;
#[module]
impl SettingsBridge {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<Frame> {
        Sessions::<Model>::frame(surface)
    }
    pub fn send(command: Command, _cx: &mut ModuleCx) {
        command.dispatch(InputSource::Press);
    }
    // Input submission (Enter or IME) is not a pointer gesture.
    pub fn submit(command: Command, _cx: &mut ModuleCx) {
        command.dispatch(InputSource::Submit);
    }
}

impl Command {
    fn dispatch(self, source: InputSource) {
        let Command {
            surface,
            mount,
            version,
            action,
            input,
        } = self;
        Sessions::<Model>::dispatch(
            Stamp {
                surface,
                mount,
                version,
            },
            source,
            |p| p.resolve(action, input),
        );
    }
}
