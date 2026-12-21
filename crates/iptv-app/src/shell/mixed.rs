//! Opt-in integration pilot. The Rust root still owns windows and player surfaces.
use crate::kit::facts::{Kit, TouchHook};
mod recordings;
mod search;
mod session;
mod settings;
mod sports;

use crate::screens::channels_view;
use settings::SettingsPilot;

use crate::stores::channels_list::ChannelsListStore;

use nsh_core::prelude::*;

#[derive(Debug, Clone, PartialEq, Props)]
pub struct MixedRootProps {
    pub channels: Prop<Option<Slot>>,
    pub sports: Prop<Option<Slot>>,
    pub recordings: Prop<Option<Slot>>,
    pub peer_recordings: Prop<Option<Slot>>,
    pub settings: Prop<Option<Slot>>,
    pub peer_settings: Prop<Option<Slot>>,
    pub search_clear: Prop<Option<Slot>>,
}

#[component]
pub fn MixedRoot(props: MixedRootProps) -> impl IntoElement {
    global::<Option<MixedRootProps>>().set(Some(props));
    cleanup(|| global::<Option<MixedRootProps>>().set(None));
    crate::shell::app::app_content()
}

#[derive(Clone, Copy)]
struct Channels(ChannelsListStore, Kit, TouchHook);

#[component]
pub fn NativeChannelList() -> impl IntoElement {
    let Channels(store, kit, touch) = global::<Option<Channels>>()
        .get_untracked()
        .expect("channel slot placed under app");
    view()
        .absolute()
        .inset_0()
        .test_id("native-channel-host")
        .pointer_events(PointerEvents::BoxNone)
        .child(channels_view::layer(store, kit, touch))
}

pub(crate) fn channels(
    primary: bool,
    store: ChannelsListStore,
    kit: Kit,
    touch: TouchHook,
) -> impl IntoElement {
    if primary && let Some(props) = global::<Option<MixedRootProps>>().get_untracked() {
        global::<Option<Channels>>().set(Some(Channels(store, kit, touch)));
        cleanup(|| global::<Option<Channels>>().set(None));
        return props.channels.place(|s| {
            s.absolute()
                .inset_0()
                .pointer_events(PointerEvents::BoxNone)
        });
    }
    channels_view::layer(store, kit, touch).into_element()
}

pub fn registry() -> Registry {
    let mut r = Registry::ui_set("patina/pilot");
    r.register::<MixedRoot>()
        .register::<NativeChannelList>()
        .module::<search::SearchPilot>()
        .module::<sports::SportsPilot>()
        .module::<recordings::RecordingsPilot>()
        .module::<SettingsPilot>();
    r
}

pub(crate) use search::bind as bind_search_clear;
pub(crate) use settings::bind;

pub(crate) fn search_clear_slot(primary: bool) -> Option<Prop<Option<Slot>>> {
    primary
        .then(|| global::<Option<MixedRootProps>>().get_untracked())
        .flatten()
        .map(|props| props.search_clear)
}

pub(crate) fn settings_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    global::<Option<MixedRootProps>>()
        .get_untracked()
        .and_then(|props| match surface {
            0 => Some(props.settings),
            1 => Some(props.peer_settings),
            _ => None,
        })
}
pub(crate) use sports::bind as bind_sports;
pub(crate) fn sports_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    global::<Option<MixedRootProps>>()
        .get_untracked()
        .and_then(|props| (surface == 0).then_some(props.sports))
}
pub(crate) use recordings::bind as bind_recordings;
pub(crate) fn recordings_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    global::<Option<MixedRootProps>>()
        .get_untracked()
        .and_then(|props| match surface {
            0 => Some(props.recordings),
            1 => Some(props.peer_recordings),
            _ => None,
        })
}
