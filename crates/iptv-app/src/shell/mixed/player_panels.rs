//! NSH transport for a window's mounted player Info action panel.

use crate::kit::facts::TouchHook;
use crate::playback::player_panels::pilot::{Model, PlayerPanelFrame, Projection};
use nsh_core::prelude::*;

use super::session::{Panel, Sessions, Stamp};

#[derive(JsObject)]
pub struct PlayerPanelCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl Panel for Model {
    type Projection = Projection;
    type Frame = PlayerPanelFrame;

    fn visible(self) -> bool {
        Model::visible(self)
    }

    fn project(self) -> Projection {
        Model::project(self)
    }

    fn frame(projection: &Projection, stamp: Stamp) -> PlayerPanelFrame {
        PlayerPanelFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..projection.frame.clone()
        }
    }
}

pub(crate) fn actions(surface: usize, model: Model, touch: TouchHook) -> AnyElement {
    let native = move || model.native(touch);
    let Some(slot) = super::player_panel_slot(surface) else {
        return native();
    };
    when(
        move || slot.get().is_some(),
        move || {
            // The visible info card owns this bind, including its cleanup.
            Sessions::bind(surface, model, Some(touch));
            model.row().child(slot.place(|host| host))
        },
    )
    .otherwise(native)
    .into_element()
}

#[module]
pub struct PlayerPanelsPilot;

#[module]
impl PlayerPanelsPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<PlayerPanelFrame> {
        Sessions::<Model>::frame(surface)
    }

    pub fn send(command: PlayerPanelCommand, _cx: &mut ModuleCx) -> bool {
        let stamp = Stamp {
            surface: command.surface,
            mount: command.mount,
            version: command.version,
        };
        Sessions::<Model>::send(stamp, |projection| projection.resolve(command.action))
    }
}
