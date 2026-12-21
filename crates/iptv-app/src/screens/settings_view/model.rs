//! One mounted Settings session. Both renderers use the same page and row
//! projections, refresh lifetime and typed actions. The store owns policy.
use crate::stores::settings_screen::{
    PlaylistControl, SettingsPageView, SettingsRowView, SettingsStore,
};
use nsh_core::prelude::*;

#[cfg(feature = "mixed-pilot")]
pub(crate) mod pilot;

#[derive(Clone, Copy)]
pub(crate) struct Model {
    store: SettingsStore,
    #[cfg(feature = "mixed-pilot")]
    kit: Option<crate::kit::facts::Kit>,
    pub(super) rows: Memo<Vec<SettingsRowView>>,
    pub(super) pages: Memo<(Vec<SettingsPageView>, Option<usize>, bool)>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Action {
    Page(usize),
    Row(SettingsRowView, Option<PlaylistControl>),
    Close,
    #[cfg(feature = "mixed-pilot")]
    Editor(pilot::Edit),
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
            #[cfg(feature = "mixed-pilot")]
            kit: None,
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
            Action::Close => self.store.close(),
            #[cfg(feature = "mixed-pilot")]
            Action::Editor(edit) => edit.apply(self.store),
        }
    }
}
