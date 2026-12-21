//! Desktop UI integration. The Rust root still owns windows and player surfaces.
use std::rc::Rc;
mod recordings;
mod search;
mod session;
mod settings;
mod sports;

use settings::SettingsBridge;

use nsh_core::prelude::*;

const _: () = assert!(
    crate::playback::player::SURFACES == 4,
    "update MixedRootProps and settings_slot when MAX_SURFACES changes"
);

#[derive(Debug, Clone, PartialEq, Props)]
pub struct MixedRootProps {
    pub guide: Prop<Option<Slot>>,
    pub channels: Prop<Option<Slot>>,
    pub sports: Prop<Option<Slot>>,
    pub recordings: Prop<Option<Slot>>,
    pub peer_recordings: Prop<Option<Slot>>,
    pub settings: Prop<Option<Slot>>,
    pub peer_settings: Prop<Option<Slot>>,
    pub peer_settings_2: Prop<Option<Slot>>,
    pub peer_settings_3: Prop<Option<Slot>>,
    pub search_clear: Prop<Option<Slot>>,
}

#[component]
pub fn MixedRoot(props: MixedRootProps) -> impl IntoElement {
    global::<Option<MixedRootProps>>().set(Some(props));
    cleanup(|| global::<Option<MixedRootProps>>().set(None));
    crate::shell::app::app_content()
}

// TSX slots run outside the window's reactive context. Register only a
// factory for each primary surface. A late cleanup must keep its successor.
#[derive(Clone)]
struct Channels;
#[derive(Clone)]
struct Guide;
type Native<T> = (T, Rc<dyn Fn() -> AnyElement>);

fn install<T: Clone + 'static>(kind: T, render: impl Fn() -> AnyElement + 'static) {
    let host = global::<Option<Native<T>>>();
    let binding: Native<T> = (kind, Rc::new(render));
    host.set(Some(binding.clone()));
    cleanup(move || {
        if host
            .get_untracked()
            .is_some_and(|(_, current)| Rc::ptr_eq(&current, &binding.1))
        {
            host.set(None);
        }
    });
}

#[component]
pub fn NativeChannelList() -> impl IntoElement {
    let (_, render) = global::<Option<Native<Channels>>>()
        .get_untracked()
        .expect("channel slot placed under app");
    view()
        .absolute()
        .inset_0()
        .test_id("native-channel-host")
        .pointer_events(PointerEvents::BoxNone)
        .child(render())
}
#[component]
pub fn NativeGuideGrid() -> impl IntoElement {
    let (_, render) = global::<Option<Native<Guide>>>()
        .get_untracked()
        .expect("guide slot placed under app");
    view().flex_1().test_id("native-guide-host").child(render())
}

pub(crate) fn channels(primary: bool, render: impl Fn() -> AnyElement + 'static) -> AnyElement {
    if primary
        && let Some(props) = global::<Option<MixedRootProps>>().get_untracked()
        && props.channels.get_untracked().is_some()
    {
        install(Channels, render);
        return props.channels.place(|s| {
            s.absolute()
                .inset_0()
                .pointer_events(PointerEvents::BoxNone)
        });
    }
    render()
}

pub(crate) fn guide(primary: bool, render: impl Fn() -> AnyElement + 'static) -> AnyElement {
    if primary
        && let Some(props) = global::<Option<MixedRootProps>>().get_untracked()
        && props.guide.get_untracked().is_some()
    {
        install(Guide, render);
        return props.guide.place(|s| s.flex_1());
    }
    render()
}

pub fn registry() -> Registry {
    let mut r = Registry::ui_set("patina/desktop");
    r.register::<MixedRoot>()
        .register::<NativeChannelList>()
        .register::<NativeGuideGrid>()
        .module::<search::SearchPilot>()
        .module::<sports::SportsPilot>()
        .module::<recordings::RecordingsPilot>()
        .module::<SettingsBridge>();
    r
}

pub(crate) use search::bind as bind_search_clear;
pub(crate) use settings::{bind, forward_text_ok};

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
            2 => Some(props.peer_settings_2),
            3 => Some(props.peer_settings_3),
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
