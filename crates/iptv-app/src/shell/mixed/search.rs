//! The Clear command belongs to one precise query in the primary Search window.
use super::session::{Panel, Sessions, Stamp};
use crate::screens::search_view::model::{ClearModel, ClearQuery};
use nsh_core::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct SearchClearFrame {
    pub mount: u32,
    pub revision: u32,
    pub label: String,
}

impl Panel for ClearModel {
    type Projection = Option<(ClearQuery, &'static str)>;
    type Frame = SearchClearFrame;
    fn visible(self) -> bool {
        self.control().is_some()
    }
    fn project(self) -> Self::Projection {
        self.control()
    }
    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        p.map_or_else(Self::Frame::default, |(_, label)| SearchClearFrame {
            mount: stamp.mount,
            revision: stamp.version,
            label: label.to_owned(),
        })
    }
}

pub(crate) fn bind(model: ClearModel) {
    // ClearModel notifies touch after verifying the current query revision.
    Sessions::bind(0, model, None)
}

#[module]
pub struct SearchPilot;
#[module]
impl SearchPilot {
    pub fn frame(_cx: &mut ModuleCx) -> Memo<SearchClearFrame> {
        Sessions::<ClearModel>::frame(0)
    }
    pub fn clear(mount: u32, revision: u32, _cx: &mut ModuleCx) {
        Sessions::<ClearModel>::send(
            Stamp {
                surface: 0,
                mount,
                version: revision,
            },
            |p| {
                let (action, _) = (*p)?;
                Some(move |model: ClearModel| model.dispatch(action))
            },
        );
    }
}
