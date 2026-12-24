//! Private endpoints for resolved catalog offers. Sessions owns membership,
//! stamp and visibility. Check playback policy again at the point of use.
use std::{cell::Cell, rc::Rc};

use iptv_core::{parental::Target, recording::AiringTarget, vod::Kind};
use iptv_presentation::menu::{MenuItem, Origin};
use nsh_core::prelude::{Owner, global};

use super::media_catalog::Media;
use crate::kit::tune_ticket::{TuneGroup, TuneIntent};
use crate::playback::player::{SURFACES, surface_session};
use crate::stores::recordings::RecordingAction;
use crate::stores::window::WindowSet;
use crate::wiring::{runtime_owner, viewing};
use crate::{Playback, ViewMode};

fn surface(ui: Owner) -> Option<usize> {
    if !ui.is_live() || !runtime_owner::has_runtime() {
        return None;
    }
    let id = crate::root::player::surface(ui)?;
    crate::root::player::try_player(ui)?;
    (id < SURFACES && crate::root::live_tune::LiveTuneEpoch::of(ui)?.surface == id).then_some(id)
}

// Only the latest SDK viewing request on a surface may finish. A normal
// player replacement also invalidates it, even if the catalog hasn't moved.
#[derive(Default)]
struct Requests([Cell<u64>; SURFACES]);

fn supersede(id: usize) -> u64 {
    global::<Requests>().with_untracked(|requests| {
        let slot = &requests.0[id];
        slot.set(
            slot.get()
                .checked_add(1)
                .expect("playback request exhausted"),
        );
        slot.get()
    })
}

fn permitted(target: &Target) -> bool {
    let runtime = runtime_owner::runtime();
    runtime.parental_allowed(target) && !runtime.parental_is_blocked(target)
}

pub(super) fn can_tune(ui: Owner, channel: usize) -> bool {
    if surface(ui).is_none() {
        return false;
    }
    let schedule = runtime_owner::schedule();
    channel < schedule.channel_count()
        && schedule.channel_usable(channel)
        && viewing::live_target(ui, channel)
            .as_ref()
            .is_some_and(permitted)
}

pub(super) fn can_preview(ui: Owner, channel: usize) -> bool {
    can_tune(ui, channel)
        && crate::root::chrome::mode(ui) == ViewMode::Guide
        && !crate::root::player::surface_play(ui).plays_live(channel)
}

fn start(ui: Owner, channel: usize) -> bool {
    let Some(id) = surface(ui) else { return false };
    supersede(id);
    crate::root::live_tune::enter(
        ui,
        TuneIntent::Channel {
            channel,
            playback: Playback::Live,
            group: TuneGroup::Zap,
        },
    )
}

pub(super) fn preview(ui: Owner, channel: usize) -> bool {
    can_preview(ui, channel) && start(ui, channel)
}

pub(super) fn tune(ui: Owner, channel: usize) -> bool {
    if !can_tune(ui, channel) {
        return false;
    }
    if crate::root::player::surface_play_untracked(ui).plays_live(channel) {
        let Some(id) = surface(ui) else { return false };
        supersede(id);
    } else if !start(ui, channel) {
        return false;
    }
    crate::root::panels::present_started(ui, crate::root::panels::Started::Watch);
    true
}

fn airing(ui: Owner, channel: usize, program_start: i32) -> Option<AiringTarget> {
    if !can_tune(ui, channel) {
        return None;
    }
    let schedule = runtime_owner::schedule();
    let now = crate::kit::clock::now_minute_in(&*schedule);
    let origin = Origin {
        channel,
        program_start,
    };
    if schedule.program_at(channel, now).start != program_start
        || !crate::root::recordings::details_can_record(ui, origin, now)
        || crate::root::recordings::channel_menu_action(ui, origin) != Some(MenuItem::RecordNow)
        || ui
            .run(WindowSet::lookup)
            .regular(|w| w.recordings)?
            .read_screen(|s| s.starting.is_some())
    {
        return None;
    }
    let target = iptv_guide::combined::recording_target(
        &*schedule,
        channel,
        program_start,
        crate::kit::i18n::tr("No information"),
    )?;
    (target.original.start..target.original.end)
        .contains(&crate::kit::clock::wall_unix())
        .then_some(target)
}

pub(super) fn can_record(ui: Owner, channel: usize, program_start: i32) -> bool {
    airing(ui, channel, program_start).is_some()
}

pub(super) fn record(
    ui: Owner,
    channel: usize,
    program_start: i32,
    current: impl Fn() -> bool + 'static,
) -> bool {
    let Some(target) = airing(ui, channel, program_start) else {
        return false;
    };
    if !current() {
        return false;
    }
    crate::root::recordings::record_airing(
        ui,
        target.clone(),
        Rc::new(move || {
            ui.is_live()
                && current()
                && airing(ui, channel, program_start).as_ref() == Some(&target)
        }),
    );
    true
}

fn playable(ui: Owner, media: &Media) -> bool {
    match media {
        Media::Movie(key) => {
            key.kind == Kind::Movie
                && permitted(&Target::vod(key))
                && ui
                    .run(WindowSet::lookup)
                    .regular(|w| w.vod)
                    .is_some_and(|vod| vod.catalog_allowed(key))
        }
        Media::Recording(id, target) => {
            permitted(target)
                && ui
                    .run(WindowSet::lookup)
                    .regular(|w| w.recordings)
                    .is_some_and(|store| {
                        if !store.library_offered() {
                            return false;
                        }
                        let job = store.read_screen(|s| {
                            s.jobs
                                .iter()
                                .find(|j| {
                                    j.id == *id
                                        && j.source_current
                                        && s.pending_change(*id).is_none()
                                })
                                .cloned()
                        });
                        job.is_some_and(|job| {
                            Target::recording(&job.request) == *target
                                && matches!(
                                    store.actions_for(&job).first(),
                                    Some(RecordingAction::Play | RecordingAction::Resume)
                                )
                        })
                    })
        }
        Media::Show(_) => false,
    }
}

pub(super) fn can_play_media(ui: Owner, media: &Media) -> bool {
    surface(ui).and_then(|id| surface_session(ui, id)).is_some()
        && playable(ui, media)
        && match media {
            Media::Recording(job, _) => ui
                .run(WindowSet::lookup)
                .regular(|w| w.recordings)
                .is_some_and(|store| store.read_screen(|s| !s.row_busy(*job))),
            _ => true,
        }
}

pub(super) fn play_media(ui: Owner, media: Media, current: impl Fn() -> bool + 'static) -> bool {
    let Some(id) = surface(ui) else { return false };
    let Some(session) = surface_session(ui, id) else {
        return false;
    };
    if !current() || !can_play_media(ui, &media) {
        return false;
    }
    let request = supersede(id);
    let expected = media.clone();
    let valid = Rc::new(move || {
        surface(ui) == Some(id)
            && surface_session(ui, id) == Some(session)
            && global::<Requests>().with_untracked(|r| r.0[id].get() == request)
            && current()
            && playable(ui, &expected)
    });
    let lookup = ui.run(WindowSet::lookup);
    match media {
        Media::Movie(key) => lookup
            .regular(|w| w.vod)
            .is_some_and(|vod| vod.play_catalog(key, valid)),
        Media::Recording(job, _) => lookup
            .regular(|w| w.recordings)
            .is_some_and(|store| store.play_catalog(job, valid)),
        Media::Show(_) => false,
    }
}
