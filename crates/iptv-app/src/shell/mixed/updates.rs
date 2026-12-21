//! Read-only release notes for the mounted primary Updates panel.
use super::session::{Panel, Sessions, Stamp};
use nsh_core::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct UpdatesNotesFrame {
    pub mount: u32,
    pub revision: u32,
    pub notes: String,
    pub font_size: f32,
    pub font_family: String,
    pub color: String,
}

#[derive(Clone, Copy)]
struct Notes(Memo<(String, f32)>);

impl Panel for Notes {
    type Projection = (String, f32);
    type Frame = UpdatesNotesFrame;

    fn visible(self) -> bool {
        true
    }

    fn project(self) -> Self::Projection {
        self.0.get()
    }

    fn frame((notes, font_size): &Self::Projection, stamp: Stamp) -> Self::Frame {
        UpdatesNotesFrame {
            mount: stamp.mount,
            revision: stamp.version,
            notes: notes.clone(),
            font_size: *font_size,
            font_family: crate::kit::fonts::SANS.to_owned(),
            color: format!("#FFFFFF{:02X}", crate::theme::TEXT_SECONDARY_ALPHA),
        }
    }
}

pub(crate) fn bind(projection: Memo<(String, f32)>) {
    Sessions::bind(0, Notes(projection), None);
}

#[module]
pub struct UpdatesPilot;
#[module]
impl UpdatesPilot {
    pub fn frame(_cx: &mut ModuleCx) -> Memo<UpdatesNotesFrame> {
        Sessions::<Notes>::frame(0)
    }
}
