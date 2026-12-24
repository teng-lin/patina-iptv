//! Models and playback admission for independent catalog browsing.
use super::mixed::session;
use nsh_core::prelude::Owner;
use std::rc::Rc;
pub(crate) mod catalog;
pub(crate) mod media_catalog;
mod playback_service;

/// The read-only media service of the main window. `open` is false while the
/// window shows full screen video or anything covers it.
pub(crate) fn bind_media_catalog(surface: usize, ui: Owner, open: impl Fn() -> bool + 'static) {
    let Some((shared, recordings)) = ui
        .run(crate::stores::window::WindowSet::lookup)
        .regular(|window| (window.shared, window.recordings))
        .filter(|_| surface == 0)
    else {
        return;
    };
    let model = media_catalog::Model::new(
        super::ports::media_catalog::LiveMediaPort::new(crate::wiring::runtime_owner::runtime()),
        super::ports::LiveTaskPort,
        media_catalog::Window {
            wanted: Rc::new(move || super::mixed::custom_surface("media-catalog") && open()),
            lineup: Rc::new(move || (shared.data_version(), shared.library_version())),
            settings: Rc::new(move || shared.settings_version()),
            recordings: Rc::new(move || {
                recordings
                    .library_offered()
                    .then(|| recordings.read_screen(|s| s.jobs.clone()))
            }),
            privacy: Rc::new(move || crate::root::sports_watch::score_privacy(ui)),
            can_play: Rc::new(move |media| playback_service::can_play_media(ui, media)),
            play: Rc::new(move |media, current| {
                playback_service::play_media(ui, media, current);
            }),
        },
    );
    media_catalog::bind(surface, model);
}
