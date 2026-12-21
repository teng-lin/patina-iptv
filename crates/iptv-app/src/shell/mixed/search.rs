//! Search chrome is mounted only in the primary lab window.
use super::session::{Panel, Sessions, Stamp};
use crate::screens::search_view::model::{Control, Header, HeaderModel};
use nsh_core::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct SearchHeaderFrame {
    pub mount: u32,
    pub revision: u32,
    pub clear: Option<String>,
    pub close: Option<String>,
    pub status: String,
    pub scale: f32,
    pub button_text_size: f32,
    pub caption_text_size: f32,
    pub compact: bool,
}

impl Panel for HeaderModel {
    type Projection = Option<Header>;
    type Frame = SearchHeaderFrame;

    fn visible(self) -> bool {
        HeaderModel::visible(self)
    }

    fn project(self) -> Self::Projection {
        self.header()
    }

    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        let Some(p) = p else {
            return Self::Frame::default();
        };
        SearchHeaderFrame {
            mount: stamp.mount,
            revision: stamp.version,
            clear: p.clear.map(str::to_owned),
            close: p.close.map(str::to_owned),
            status: p.status.clone(),
            scale: p.layout.scale,
            button_text_size: p.layout.button_text_size,
            caption_text_size: p.layout.caption_text_size,
            compact: p.layout.compact,
        }
    }
}

pub(crate) fn bind(model: HeaderModel) {
    // The model notifies touch only after checking that the action is still live.
    Sessions::bind(0, model, None)
}

fn send(mount: u32, revision: u32, control: Control) {
    Sessions::<HeaderModel>::send(
        Stamp {
            surface: 0,
            mount,
            version: revision,
        },
        |p| {
            let query_revision = p.as_ref()?.query_revision;
            Some(move |model: HeaderModel| model.dispatch(control, query_revision))
        },
    );
}

#[module]
pub struct SearchPilot;
#[module]
impl SearchPilot {
    pub fn frame(_cx: &mut ModuleCx) -> Memo<SearchHeaderFrame> {
        Sessions::<HeaderModel>::frame(0)
    }

    pub fn clear(mount: u32, revision: u32, _cx: &mut ModuleCx) {
        send(mount, revision, Control::Clear);
    }

    pub fn close(mount: u32, revision: u32, _cx: &mut ModuleCx) {
        send(mount, revision, Control::Close);
    }
}
