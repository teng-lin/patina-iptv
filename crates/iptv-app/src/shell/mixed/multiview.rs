//! NSH transport for the shared live and Sports tile menu.

use nsh_core::prelude::*;

use super::session::{Panel, Sessions, Stamp};
use crate::playback::multiview_view::mixed_menu::{Model, MultiviewMenuFrame, Projection};

#[derive(JsObject)]
pub struct MultiviewCommand {
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl Panel for Model {
    type Projection = Projection;
    type Frame = MultiviewMenuFrame;

    fn visible(self) -> bool {
        Model::visible(self)
    }

    fn project(self) -> Projection {
        Model::project(self)
    }

    fn frame(projected: &Projection, stamp: Stamp) -> MultiviewMenuFrame {
        MultiviewMenuFrame {
            mount: stamp.mount,
            version: stamp.version,
            ..projected.frame.clone()
        }
    }
}

pub(crate) fn rows(
    model: impl Fn() -> Model + 'static,
    native: impl Fn() -> Vec<AnyElement> + 'static,
) -> Vec<AnyElement> {
    let Some(props) = global::<Option<super::MixedRootProps>>().get_untracked() else {
        return native();
    };
    let slot = props.multiview_menu;
    vec![
        when(
            move || slot.get().is_some(),
            move || {
                Sessions::bind(0, model(), None);
                slot.place(|s| s)
            },
        )
        .otherwise(native)
        .into_element(),
    ]
}

#[module]
pub struct MultiviewPilot;

#[module]
impl MultiviewPilot {
    pub fn frame(_cx: &mut ModuleCx) -> Memo<MultiviewMenuFrame> {
        Sessions::<Model>::frame(0)
    }

    pub fn send(command: MultiviewCommand, _cx: &mut ModuleCx) -> bool {
        let MultiviewCommand {
            mount,
            version,
            action,
        } = command;
        Sessions::<Model>::send(
            Stamp {
                surface: 0,
                mount,
                version,
            },
            |p| p.resolve(action as usize),
        )
    }
}
