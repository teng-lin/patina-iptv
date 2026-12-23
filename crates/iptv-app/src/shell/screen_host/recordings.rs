use crate::screens::recordings_view;
use crate::shell::mixed::{custom_surface, recordings::bind};
use crate::stores::recordings::RecordingsStore;
use nsh_core::prelude::*;

impl super::ScreenHost {
    pub(crate) fn recordings(
        self,
        store: RecordingsStore,
        covered: impl Fn() -> bool + Copy + 'static,
    ) -> impl IntoElement {
        let render = Self::renderers(|props| {
            (props.supports_recording_sections.get_untracked() == Some(true))
                .then_some(props.render_recordings)
        })
        .flatten();
        recordings_view::mixed_layer(
            recordings_view::Layouts {
                custom_list: || custom_surface("recordings"),
                full_screen: || custom_surface("full-recordings"),
            },
            render,
            self.binder(bind),
            covered,
            store,
            self.kit,
            self.touch,
        )
    }
}
