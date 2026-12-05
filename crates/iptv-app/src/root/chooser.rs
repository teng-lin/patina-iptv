//! Root wiring for [`ChooserStore`].

use std::rc::Rc;

use iptv_core::cast::Receiver;
use iptv_presentation::chooser::Kind;
use iptv_presentation::play_bar::Control;
use iptv_runtime::Runtime;
use iptv_runtime::model::SourceId;
use nsh_core::element::desktop::WindowRef;
use nsh_core::prelude::*;

use crate::Ui;
use crate::shell::ports::LiveTaskPort;
use crate::shell::ports::chooser::LiveChooserPort;
use crate::stores::chooser::{CastAction, CastQuery, ChooserHooks, ChooserStore};
use crate::stores::window::WindowStores;

fn store(owner: Owner) -> Option<ChooserStore> {
    WindowStores::of(owner).chooser
}

/// Creates a window's [`ChooserStore`] with its live port and hooks.
pub(crate) fn build_chooser_store(ui: Ui, rt: Rc<Runtime>) -> ChooserStore {
    let hooks = ChooserHooks {
        picture_size: Rc::new(move |ch| {
            crate::root::shared::picture_for_channel_untracked(ui.owner, ch)
        }),
        set_picture_size: Rc::new(move |ch, size| match size {
            Some(size) => crate::root::shared::apply(
                ui.owner,
                crate::root::shared::SharedCommand::SetChannelPicture {
                    channel: ch.map(str::to_owned),
                    size,
                },
            ),
            None => crate::root::shared::apply(
                ui.owner,
                crate::root::shared::SharedCommand::ApplyPictureToAll {
                    channel: ch.map(str::to_owned),
                },
            ),
        }),
        stream_key: Rc::new(move || {
            crate::root::player::facts(ui.owner).and_then(|f| f.stream_key())
        }),
        main_stream_key: Rc::new(move || {
            crate::root::player::facts(ui.owner).and_then(|f| f.main_stream_key_untracked())
        }),
        tracks: Rc::new(move || {
            crate::root::player::try_player(ui.owner)
                .map(|p| p.main().tracks.get_untracked())
                .unwrap_or_default()
        }),
        choose_track: Rc::new(move |k, value| crate::playback::media::choose(ui.owner, k, value)),
        sleep_minutes: Rc::new(move || crate::root::media::sleep_minutes_untracked(ui.owner)),
        set_sleep: Rc::new(move |minutes| crate::root::media::set_sleep(ui.owner, minutes)),
        audio_delay_ms: Rc::new(move || crate::root::media::delay_ms_untracked(ui.owner)),
        set_audio_delay_ms: Rc::new(move |ms| crate::root::media::set_delay_ms(ui.owner, ms)),
        audible_volume: Rc::new(move || crate::root::media::audible_volume(ui.owner)),
        set_volume: Rc::new(move |v| crate::root::media::set_volume(ui.owner, v)),
        playing_channel: Rc::new(move || crate::root::player::playing_untracked(ui.owner)),
        resume_after_cast: Rc::new(move |channel| {
            crate::root::live_tune::cast_end(ui, Some(channel), None);
        }),
        play_recent: Rc::new(move |channel| crate::root::live_tune::play_recent(ui, channel)),
        guide_now: Rc::new(move || crate::root::guide::focus_now_untracked(ui.owner)),
        channel_number: Rc::new(move |ch| {
            let schedule = crate::wiring::runtime_owner::schedule();
            crate::root::guide::facts(ui.owner).map_or(0, |f| f.channel_number(ch, &*schedule))
        }),
        play_bar_label: Rc::new(move |control| crate::playback::play_bar::label(ui, control)),
        play_bar_activate: Rc::new(move |control, window| {
            crate::playback::play_bar::activate(ui, control, window);
        }),
        play_bar_overflow: Rc::new(move |width| crate::playback::play_bar::overflow(ui, width)),
        cast_state: Rc::new(move |query| match query {
            CastQuery::IsBusy => crate::root::cast::is_busy(ui.owner),
            CastQuery::DestinationSelected(value) => {
                crate::root::cast::destination_selected(ui.owner, &value)
            }
        }),
        cast_action: Rc::new(move |action| match action {
            CastAction::PlayHere => crate::root::cast::play_here(ui.owner),
            CastAction::Select(receiver) => crate::root::cast::select(ui.owner, receiver),
        }),
        touch_zap: Rc::new(move || crate::playback::touch_zap::touched(ui)),
    };
    ChooserStore::new(LiveChooserPort::new(rt), LiveTaskPort, hooks)
}

pub(crate) fn is_open(owner: Owner, leave: bool) -> bool {
    store(owner).is_some_and(|s| s.is_open(leave))
}

pub(crate) fn is_any_open(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.is_any_open())
}

pub(crate) fn is_any_open_untracked(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.is_any_open_untracked())
}

pub(crate) fn open_kind(owner: Owner) -> Option<Kind> {
    store(owner).and_then(|s| s.open_kind())
}

pub(crate) fn open_kind_untracked(owner: Owner) -> Option<Kind> {
    store(owner).and_then(|s| s.open_kind_untracked())
}

pub(crate) fn open(owner: Owner, kind: Kind) {
    if let Some(s) = store(owner) {
        s.open(kind);
    }
}

pub(crate) fn open_more(owner: Owner, controls: Vec<Control>, window: Option<WindowRef>) {
    if let Some(s) = store(owner) {
        s.open_more(controls, window);
    }
}

pub(crate) fn open_remove_missing(
    owner: Owner,
    heading: String,
    labels: Vec<String>,
    keys: Vec<(SourceId, String)>,
) {
    if let Some(s) = store(owner) {
        s.open_remove_missing(heading, labels, keys);
    }
}

pub(crate) fn show_receivers(owner: Owner, receivers: Vec<Receiver>) {
    if let Some(s) = store(owner) {
        s.show_receivers(receivers);
    }
}

pub(crate) fn close(owner: Owner) {
    if let Some(s) = store(owner) {
        s.close();
    }
}

pub(crate) fn close_silent(owner: Owner) {
    if let Some(s) = store(owner) {
        s.close_silent();
    }
}

pub(crate) fn close_if_cast_or_airplay(owner: Owner) {
    if let Some(s) = store(owner) {
        s.close_if_cast_or_airplay();
    }
}

pub(crate) fn close_if_cast_or_ended(owner: Owner) {
    if let Some(s) = store(owner) {
        s.close_if_cast_or_ended();
    }
}

pub(crate) fn ask_to_leave(owner: Owner) -> bool {
    open(owner, Kind::Leave);
    true
}
