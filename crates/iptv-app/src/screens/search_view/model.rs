//! The Search header's localized Clear control and its current query identity.

use iptv_presentation::search::SearchAction;
use nsh_core::prelude::*;

use crate::{kit::facts::TouchHook, kit::i18n::tr, stores::search::SearchStore};

#[derive(Clone, Copy)]
pub(crate) struct ClearModel {
    search: SearchStore,
    touch: TouchHook,
    covered: Memo<bool>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ClearQuery {
    pub(crate) revision: u32,
}

impl ClearModel {
    pub(crate) fn new(search: SearchStore, touch: TouchHook, covered: Memo<bool>) -> Self {
        Self {
            search,
            touch,
            covered,
        }
    }

    pub(crate) fn control(self) -> Option<(ClearQuery, &'static str)> {
        if self.covered.get() || !self.search.is_open() {
            return None;
        }
        let revision = self.search.read_screen(|screen| screen.clear_revision)?;
        Some((ClearQuery { revision }, tr("Clear")))
    }

    pub(crate) fn dispatch(self, action: ClearQuery) {
        if !untracked(|| {
            self.control()
                .is_some_and(|(current, _)| current.revision == action.revision)
        }) {
            return;
        }
        self.touch.notify();
        self.search.apply(SearchAction::Clear);
    }
}
