//! Root coordinator for [`MultiviewStore`].

use std::rc::Rc;

use iptv_core::guide::Schedule;
use iptv_core::multiview::MAX_SURFACES;
use iptv_presentation::channel_picker::ChannelPicker;
use iptv_presentation::lists::VisibleEntries;
use iptv_presentation::multiview::Layout;
use nsh_core::prelude::*;

pub(crate) use crate::stores::multiview::{
    MultiviewCommand, MultiviewHooks, MultiviewStep, MultiviewStore, PickerCommand, RetainResult,
    State, StepResult, SurfaceStatusFact,
};
use crate::stores::window::WindowStores;

pub(crate) fn build_multiview_store(owner: Owner) -> MultiviewStore {
    MultiviewStore::new(MultiviewHooks {
        data_version: Rc::new(move || crate::root::shared::data_version(owner)),
        guide_data: Rc::new(move || crate::root::shared::guide_data(owner)),
        any_overlay_open: Rc::new(move || crate::wiring::navigation::any_overlay_open(owner)),
        other_window_audible: Rc::new(move || {
            crate::root::player_windows::audible(owner).is_some()
        }),
        is_local_muted: Rc::new(move || crate::root::media::is_local_muted(owner)),
        channel_number: Rc::new(move |ch| crate::guide::lists::number(owner, ch).to_string()),
        channel_name: Rc::new(crate::channel_name),
        surface_status: Rc::new(move |surface| {
            let now = crate::root::shared::now_ms(owner);
            crate::root::player::try_player(owner).map_or(SurfaceStatusFact::Playing, |p| {
                p.stream(surface).health.with(|h| match h.failure() {
                    Some(f) => SurfaceStatusFact::Failed {
                        kind: f.kind.clone(),
                        account_limit: crate::playback::multiview::account_limit(),
                    },
                    None => h
                        .indicator(now)
                        .map_or(SurfaceStatusFact::Playing, SurfaceStatusFact::Waiting),
                })
            })
        }),
        retry_surface: Rc::new(move |surface| {
            crate::playback::player::retry_surface(owner, surface)
        }),
        play_bar_hover: Rc::new(move |over| crate::playback::play_bar::hover(owner, over)),
        chrome_shows: Rc::new(move || crate::playback::multiview::chrome_shows(owner)),
        keys_shown: Rc::new(move || crate::root::chrome::keys_shown(owner)),
        tile_rect: Rc::new(move |index| crate::playback::multiview::tile_rect(owner, index)),
        tap: Rc::new(move |index| crate::playback::multiview::tap(owner, index)),
        long_press: Rc::new(move |index| crate::playback::multiview::long_press(owner, index)),
        choose: Rc::new(move |index| crate::playback::multiview::choose(owner, index)),
        add: Rc::new(move || crate::playback::multiview::add(owner)),
        exit: Rc::new(move || crate::playback::multiview::exit(owner)),
        listen: Rc::new(move |index| crate::playback::multiview::listen(owner, index)),
        toggle_enlarge: Rc::new(move |index| {
            crate::playback::multiview::toggle_enlarge(owner, index)
        }),
        remove: Rc::new(move |index| crate::playback::multiview::remove(owner, index)),
    })
}

fn store(owner: Owner) -> Option<MultiviewStore> {
    WindowStores::of(owner).multiview
}

pub(crate) fn subscribe(owner: Owner) {
    if let Some(store) = store(owner) {
        store.subscribe();
    }
}

pub(crate) fn session(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.session())
}

pub(crate) fn is_open(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.is_open())
}

pub(crate) fn detour(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.detour())
}

pub(crate) fn picking(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.picking())
}

pub(crate) fn picking_tracked(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.picking_tracked())
}

pub(crate) fn pick_from(owner: Owner) -> Option<usize> {
    store(owner).and_then(|s| s.pick_from())
}

pub(crate) fn pick_is_replace(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.pick_is_replace())
}

pub(crate) fn replacing_surface(owner: Owner) -> Option<usize> {
    store(owner).and_then(|s| s.replacing_surface())
}

pub(crate) fn audible_surface(owner: Owner) -> Option<usize> {
    store(owner).and_then(|s| s.audible_surface())
}

pub(crate) fn tile_on(owner: Owner, surface: usize) -> Option<usize> {
    store(owner).and_then(|s| s.tile_on(surface))
}

pub(crate) fn tile_paused(owner: Owner, surface: usize) -> bool {
    store(owner).is_some_and(|s| s.tile_paused(surface))
}

pub(crate) fn tile_surfaces_untracked(owner: Owner) -> Vec<usize> {
    store(owner)
        .map(|s| s.tile_surfaces_untracked())
        .unwrap_or_default()
}

pub(crate) fn layout_for(owner: Owner, index: usize) -> Option<Layout> {
    store(owner).and_then(|s| s.layout_for(index))
}

pub(crate) fn state(owner: Owner) -> Option<State> {
    store(owner).and_then(|s| s.state())
}

pub(crate) fn state_untracked(owner: Owner) -> Option<State> {
    store(owner).and_then(|s| s.state_untracked())
}

pub(crate) fn command(owner: Owner, cmd: MultiviewCommand) {
    if let Some(store) = store(owner) {
        store.command(cmd);
    }
}

pub(crate) fn step(
    owner: Owner,
    follows: bool,
    elsewhere: bool,
    failed: [bool; MAX_SURFACES],
    step: MultiviewStep,
) -> Option<StepResult> {
    store(owner).and_then(|s| s.step(follows, elsewhere, failed, step))
}

pub(crate) fn retain_surfaces(
    owner: Owner,
    resolved: [Option<usize>; MAX_SURFACES],
) -> RetainResult {
    store(owner)
        .map(|s| s.retain_surfaces(resolved))
        .unwrap_or(RetainResult {
            moved: Vec::new(),
            gone: Vec::new(),
            any: true,
        })
}

pub(crate) fn picker_is_open(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.picker_is_open())
}

pub(crate) fn picker_is_open_untracked(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.picker_is_open_untracked())
}

pub(crate) fn picker_catalog(owner: Owner) -> Option<Rc<dyn Schedule>> {
    store(owner).and_then(|s| s.picker_catalog())
}

pub(crate) fn picker_state(owner: Owner) -> Option<ChannelPicker> {
    store(owner).and_then(|s| s.picker_state())
}

pub(crate) fn picker_command(owner: Owner, cmd: PickerCommand) {
    if let Some(store) = store(owner) {
        store.picker_command(cmd);
    }
}

pub(crate) fn picker_back(
    owner: Owner,
    favorites: &[usize],
    recent: &[usize],
    entries: VisibleEntries,
) -> bool {
    store(owner).is_some_and(|s| s.picker_back(favorites, recent, entries))
}
