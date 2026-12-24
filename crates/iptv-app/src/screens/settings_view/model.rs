//! One mounted Settings session. Both renderers use the same page and row
//! projections, refresh lifetime and typed actions. The store owns policy.
use crate::stores::settings_screen::{
    PlaylistControl, SettingsPageView, SettingsRowView, SettingsStore,
};
use nsh_core::prelude::*;

#[cfg(feature = "mixed-screens")]
pub(crate) mod contract;

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: SettingsStore,
    #[cfg(feature = "mixed-screens")]
    kit: Option<crate::kit::facts::Kit>,
    #[cfg(feature = "mixed-screens")]
    covered: Option<Memo<bool>>,
    pub(super) rows: Memo<Vec<SettingsRowView>>,
    pub(super) pages: Memo<(Vec<SettingsPageView>, Option<usize>, bool)>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Action {
    Page(usize),
    Row(SettingsRowView, Option<PlaylistControl>),
    Hold(SettingsRowView),
    Close,
    #[cfg(feature = "mixed-screens")]
    Guides,
    #[cfg(feature = "mixed-screens")]
    Editor(contract::Edit),
}

impl Model {
    pub(crate) fn mount(store: SettingsStore) -> Self {
        let shown = computed(move || store.shown_pages());
        effect(move || {
            shown.with(|_| ());
            untracked(|| store.refresh_screen());
        });
        Self {
            store,
            #[cfg(feature = "mixed-screens")]
            kit: None,
            #[cfg(feature = "mixed-screens")]
            covered: None,
            rows: computed(move || store.rows_view()),
            pages: computed(move || store.pages_view()),
        }
    }

    pub(super) fn apply(self, action: Action) {
        if !self.store.is_open_untracked() {
            return;
        }
        match action {
            Action::Page(index) => self.store.tap_page(index),
            Action::Row(row, control) => self.store.press_row(&row, control),
            Action::Hold(row) => self.store.hold_row(&row),
            Action::Close => self.store.close(),
            #[cfg(feature = "mixed-screens")]
            Action::Guides => self.store.press_guides(),
            #[cfg(feature = "mixed-screens")]
            Action::Editor(edit) => edit.apply(self.store),
        }
    }
}
