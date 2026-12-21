//! Cross-feature root coordinator for application updates.

use std::rc::Rc;

use iptv_nav::Action;
use nsh_core::prelude::*;

use crate::kit::overlay::Overlay;
use crate::stores::updates::{UpdatesHooks, UpdatesStore};
use crate::stores::window::WindowSet;

fn store(owner: Owner) -> Option<UpdatesStore> {
    owner.run(WindowSet::lookup).regular(|main| main.updates)
}

pub(crate) fn open(owner: Owner) {
    if let Some(s) = store(owner) {
        s.open();
    }
}

pub(crate) fn overlay_open(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.overlay_open())
}

pub(crate) fn notice_open(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.notice_open())
}

pub(crate) fn back(owner: Owner) {
    if let Some(s) = store(owner) {
        s.back();
    }
}

pub(crate) fn key(owner: Owner, action: Action) {
    if let Some(s) = store(owner) {
        s.key(action);
    }
}

pub(crate) fn dismiss_notice(owner: Owner) {
    if let Some(s) = store(owner) {
        s.dismiss_notice();
    }
}

pub(crate) fn notice_key(owner: Owner, action: Action) {
    if let Some(s) = store(owner) {
        s.notice_key(action);
    }
}

pub(crate) fn hooks(ui: nsh_core::prelude::Owner) -> UpdatesHooks {
    UpdatesHooks {
        top_overlay_is_app_update: Rc::new(move || {
            crate::wiring::navigation::top_overlay(ui) == Some(Overlay::AppUpdate)
        }),
        no_other_overlay_open: Rc::new(move || {
            Overlay::ALL
                .into_iter()
                .filter(|overlay| *overlay != Overlay::AppUpdateNotice)
                .all(|overlay| !overlay.is_open(ui))
        }),
        back_controls: Rc::new(move || crate::root::chrome::back_controls(ui)),
        settings_guarded: Rc::new(move |then| {
            crate::wiring::navigation::settings_guarded(ui, then);
        }),
        close_after_shutdown: Rc::new(move || {
            crate::wiring::navigation::close_after_shutdown(ui);
        }),
        flush_bookmarks: Rc::new(move || {
            crate::playback::player::watch_time::flush(ui);
        }),
        format_timestamp: Rc::new(|time| {
            format!(
                "{} {}",
                crate::guide::clock::date_only(time),
                crate::guide::clock::time_only(time)
            )
        }),
    }
}
