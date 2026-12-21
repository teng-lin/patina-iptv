//! Search chrome state for the lab. The store owns the query and close lifecycle.

use iptv_presentation::search::SearchAction;
use nsh_core::prelude::*;

use crate::{
    kit::{facts::TouchHook, i18n::tr},
    stores::search::SearchStore,
};

#[derive(Clone, Copy)]
pub(crate) struct HeaderModel {
    search: SearchStore,
    touch: TouchHook,
    covered: Memo<bool>,
    controls: Memo<bool>,
    back_controls: Memo<bool>,
    layout: Memo<HeaderLayout>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Header {
    pub(crate) query_revision: u32,
    pub(crate) clear: Option<&'static str>,
    pub(crate) close: Option<&'static str>,
    pub(crate) status: String,
    pub(crate) layout: HeaderLayout,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HeaderLayout {
    pub(crate) scale: f32,
    pub(crate) button_text_size: f32,
    pub(crate) caption_text_size: f32,
    pub(crate) compact: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Control {
    Clear,
    Close,
}

impl HeaderModel {
    pub(crate) fn new(
        search: SearchStore,
        touch: TouchHook,
        covered: Memo<bool>,
        controls: Memo<bool>,
        back_controls: Memo<bool>,
        layout: Memo<HeaderLayout>,
    ) -> Self {
        Self {
            search,
            touch,
            covered,
            controls,
            back_controls,
            layout,
        }
    }

    pub(crate) fn visible(self) -> bool {
        !self.covered.get() && self.search.is_open()
    }

    pub(crate) fn header(self) -> Option<Header> {
        if !self.visible() {
            return None;
        }
        let query_revision = self.search.read_screen(|screen| screen.clear_revision)?;
        let controls = self.controls.get();
        Some(Header {
            query_revision,
            clear: controls.then(|| tr("Clear")),
            close: (controls && self.back_controls.get()).then(|| tr("Close")),
            status: super::status(self.search),
            layout: self.layout.get(),
        })
    }

    pub(crate) fn dispatch(self, control: Control, query_revision: u32) {
        // Recheck before the touch hook or either action can affect the window.
        if !untracked(|| {
            self.visible()
                && self.controls.get()
                && (!matches!(control, Control::Close) || self.back_controls.get())
                && self.search.read_screen(|screen| screen.clear_revision) == Some(query_revision)
        }) {
            return;
        }
        self.touch.notify();
        match control {
            Control::Clear => self.search.apply(SearchAction::Clear),
            Control::Close => self.search.close(),
        }
    }
}
