//! Root wiring for [`ChannelsListStore`].

use std::rc::Rc;
use std::time::Duration;

use iptv_nav::Action;
use iptv_presentation::channel_list::{ChannelList, ListMode, ListPane};
use iptv_presentation::lists::{ChannelList as Rows, FAVORITES, VisibleEntries};
use nsh_core::prelude::*;

use crate::stores::channels_list::{
    ChannelRowFact, ChannelsListHooks, ChannelsListPort, ChannelsListStore, PreviewInfoFact,
};
use crate::stores::window::WindowStores;
use crate::{Ui, ViewMode, clock};

struct LiveChannelsListPort {
    ui: Ui,
}

impl ChannelsListPort for LiveChannelsListPort {
    fn browse_mode_is_preview(&self) -> bool {
        crate::wiring::settings::choice(iptv_settings::keys::GUIDE_LIST_BROWSE_MODE) == "preview"
    }

    fn window_is_compact(&self) -> bool {
        crate::wiring::device::window_class() == crate::kit::layout::Class::Compact
    }

    fn show_channel_logos(&self) -> bool {
        crate::guide::grid::show_channel_logos(self.ui.owner)
    }

    fn group_rest_delay(&self) -> Duration {
        crate::guide::lists::GROUP_REST
    }

    fn schedule_timeout(&self, duration: Duration, on_fire: Box<dyn FnOnce()>) {
        drop(set_timeout(duration, on_fire));
    }

    fn visible_entries(&self) -> VisibleEntries {
        crate::guide::lists::visible_entries(self.ui.owner)
    }

    fn entry_name(&self, entry: usize) -> String {
        crate::guide::lists::browser_entry_name(entry, &*crate::wiring::runtime_owner::schedule())
    }

    fn list_name(&self) -> String {
        crate::guide::lists::list_name(self.ui)
    }

    fn list_len(&self) -> usize {
        crate::root::guide::list_len(self.ui.owner)
    }

    fn empty_text(&self) -> String {
        let list = crate::root::guide::list_rc(self.ui.owner);
        match (list.is_empty(), list.entry()) {
            (false, _) => String::new(),
            (true, FAVORITES) => crate::guide::missing_favorites::empty_list_text()
                .unwrap_or_else(|| crate::kit::i18n::tr("No favorites yet").to_owned()),
            (true, _) => crate::kit::i18n::tr("No channels here").to_owned(),
        }
    }

    fn current_entry(&self) -> usize {
        crate::root::guide::list_entry(self.ui.owner)
    }

    fn current_list_untracked(&self) -> Rc<Rows> {
        crate::root::guide::list_rc_untracked(self.ui.owner)
    }

    fn channel_row(&self, row: usize) -> Option<ChannelRowFact> {
        crate::root::shared::data_version(self.ui.owner);
        let ch = crate::root::guide::list_channel(self.ui.owner, row)?;
        let s = crate::wiring::runtime_owner::schedule();
        let now = crate::root::guide::focus_now(self.ui.owner);
        let playing = if crate::root::player::playing(self.ui.owner) == Some(ch) {
            "  ▶"
        } else {
            ""
        };
        let p = s.program_at(ch, now);
        let channel_name = s.channel_name(ch).to_owned();
        let logo = crate::guide::grid::channel_logo(self.ui.owner, Some(ch));
        Some(ChannelRowFact {
            heading: format!("{}  {}{playing}", Rows::number(row), channel_name),
            detail: format!(
                "{}  {}",
                clock(p.start),
                crate::guide::listing_labels::listing(s.listing(ch, p))
            ),
            channel_name,
            logo,
        })
    }

    fn preview_info(&self, row: usize) -> Option<PreviewInfoFact> {
        crate::root::shared::data_version(self.ui.owner);
        let ch = crate::root::guide::list_channel(self.ui.owner, row)?;
        let s = crate::wiring::runtime_owner::schedule();
        let now = crate::root::guide::focus_now(self.ui.owner);
        let p = s.program_at(ch, now);
        Some(PreviewInfoFact {
            channel_line: format!("{}  {}", Rows::number(row), s.channel_name(ch)),
            title: crate::guide::listing_labels::listing(s.listing(ch, p)),
            times: format!("{}–{}", clock(p.start), clock(p.end)),
        })
    }
}

fn store(owner: Owner) -> Option<ChannelsListStore> {
    WindowStores::of(owner).channels_list
}

/// Creates a window's [`ChannelsListStore`] with its live port and hooks.
pub(crate) fn build_channels_list_store(ui: Ui) -> ChannelsListStore {
    let hooks = ChannelsListHooks {
        is_fullscreen: Rc::new(move || crate::root::chrome::mode(ui.owner) == ViewMode::Fullscreen),
        is_accessibility_hidden: Rc::new(move || {
            crate::kit::overlay::Overlay::ChannelList.accessibility_hidden(ui)
        }),
        hide_panels: Rc::new(move || {
            crate::root::panels::command(ui.owner, crate::root::panels::PanelCommand::Hide);
        }),
        pick_from: Rc::new(move || crate::playback::multiview::pick_from(ui.owner)),
        playing_channel: Rc::new(move || crate::root::player::playing_untracked(ui.owner)),
        is_picking_multiview: Rc::new(move || crate::playback::multiview::picking(ui.owner)),
        on_list_closed: Rc::new(move || crate::playback::multiview::list_closed(ui.owner)),
        on_multiview_picked: Rc::new(move |channel| {
            crate::playback::multiview::picked(ui, channel)
        }),
        preview_group: Rc::new(move |entry| crate::guide::lists::preview(ui, entry)),
        play_channel: Rc::new(move |channel| {
            crate::guide::lists::show_channel(ui, channel);
            crate::playback::browse_playback::select(ui);
        }),
        zap: Rc::new(move |by| crate::playback::player_keys::zap(ui, by)),
        toggle_pause: Rc::new(move || {
            crate::root::player::command(ui.owner, crate::root::player::PlayerCommand::TogglePaused)
        }),
        has_group_options: Rc::new(move |entry| {
            crate::wiring::navigation::has_group_options(ui.owner, entry)
        }),
        open_group_options: Rc::new(move |entry| {
            crate::wiring::navigation::open_group_options(ui.owner, entry);
        }),
        open_channel_menu: Rc::new(move |channel| {
            crate::root::player::command(
                ui.owner,
                crate::root::player::PlayerCommand::SetPendingZap(None),
            );
            crate::playback::browse_playback::hold(ui);
            crate::wiring::navigation::open_channel_menu(ui.owner, channel);
        }),
        on_drag: Rc::new(move || crate::playback::browse_playback::dragged(ui)),
    };
    let store = ChannelsListStore::new(LiveChannelsListPort { ui }, hooks);
    effect(move || {
        let fullscreen = crate::root::chrome::mode(ui.owner) == ViewMode::Fullscreen;
        untracked(|| store.on_fullscreen_changed(fullscreen));
    });
    effect(move || {
        store.on_visible_entries_changed();
    });
    store
}

pub(crate) fn is_open(owner: Owner) -> bool {
    store(owner).is_some_and(ChannelsListStore::is_open)
}

pub(crate) fn is_open_untracked(owner: Owner) -> bool {
    store(owner).is_some_and(ChannelsListStore::is_open_untracked)
}

pub(crate) fn state(owner: Owner) -> Option<ChannelList> {
    store(owner).and_then(ChannelsListStore::state)
}

pub(crate) fn state_untracked(owner: Owner) -> Option<ChannelList> {
    store(owner).and_then(ChannelsListStore::state_untracked)
}

pub(crate) fn set_state(owner: Owner, state: Option<ChannelList>) {
    if let Some(s) = store(owner) {
        s.set_state(state);
    }
}

pub(crate) fn pane(owner: Owner) -> Option<ListPane> {
    store(owner).and_then(|s| s.state().map(|c| c.pane))
}

pub(crate) fn preview_rect(owner: Owner, width: f32, _height: f32) -> Option<(f32, f32, f32, f32)> {
    let scale = crate::kit::scale::now();
    store(owner).and_then(|s| s.preview_rect(width, scale))
}

pub(crate) fn open(owner: Owner, mode: ListMode) {
    if let Some(s) = store(owner) {
        s.open(mode);
    }
}

pub(crate) fn close(owner: Owner) {
    if let Some(s) = store(owner) {
        s.close();
    }
}

pub(crate) fn key(owner: Owner, action: Action) {
    if let Some(s) = store(owner) {
        s.key(action);
    }
}

pub(crate) fn back(owner: Owner) {
    if let Some(s) = store(owner) {
        s.back();
    }
}

pub(crate) fn follow(owner: Owner, channel: usize, list: &Rows) {
    if let Some(s) = store(owner) {
        s.follow(channel, list);
    }
}
