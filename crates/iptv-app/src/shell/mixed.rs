//! Desktop UI integration. The Rust root still owns windows and player surfaces.
#[cfg(feature = "mixed-screens")]
use std::rc::Rc;
#[cfg(feature = "mixed-screens")]
mod backup;
#[cfg(feature = "mixed-screens")]
mod cast_pairing;
#[cfg(feature = "mixed-screens")]
mod game_check;
#[cfg(feature = "mixed-screens")]
mod guide_inspect;
#[cfg(feature = "mixed-screens")]
mod guide_repair;
#[cfg(feature = "mixed-screens")]
mod guide_sources;
#[cfg(feature = "mixed-screens")]
mod multiview;
#[cfg(feature = "mixed-screens")]
mod notifications;
#[cfg(feature = "mixed-screens")]
mod parental;
#[cfg(feature = "mixed-screens")]
mod play_bar;
#[cfg(feature = "mixed-screens")]
mod player_panels;
#[cfg(feature = "mixed-screens")]
mod playlists;
#[cfg(feature = "mixed-screens")]
mod rate_match;
#[cfg(feature = "mixed-screens")]
mod recordings;
#[cfg(feature = "mixed-screens")]
mod search;
mod session;
mod settings;
#[cfg(feature = "mixed-screens")]
mod sports;
#[cfg(feature = "mixed-screens")]
mod updates;
#[cfg(feature = "mixed-screens")]
mod vod;
#[cfg(feature = "mixed-screens")]
mod wizard;

use settings::SettingsBridge;

use nsh_core::prelude::*;

const _: () = assert!(
    crate::playback::player::SURFACES == 4,
    "update MixedRootProps and desktop slot mappings when MAX_SURFACES changes"
);

#[derive(Debug, Clone, PartialEq, Props)]
pub struct MixedRootProps {
    #[cfg(feature = "mixed-screens")]
    pub guide: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub channels: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub sports: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub guide_inspect: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_guide_inspect: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_guide_inspect_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_guide_inspect_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub guide_sources: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub guide_sources_modal: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_guide_sources: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_guide_sources_modal: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_guide_sources_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_guide_sources_modal_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_guide_sources_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_guide_sources_modal_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub multiview_menu: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub recordings: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_recordings: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_recordings_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_recordings_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub play_bar: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_play_bar: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_play_bar_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_play_bar_3: Prop<Option<Slot>>,
    pub settings: Prop<Option<Slot>>,
    pub peer_settings: Prop<Option<Slot>>,
    pub peer_settings_2: Prop<Option<Slot>>,
    pub peer_settings_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub backup: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub search_title: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub search_controls: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub search_hint: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub search_history: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub search_results: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_title: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_controls: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_hint: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_history: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_results: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_title_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_controls_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_hint_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_history_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_results_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_title_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_controls_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_hint_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_history_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_search_results_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub updates: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_updates: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_updates_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_updates_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub vod_detail: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub guide_repair: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub playlists: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub wizard: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub cast_pairing: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub parental: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub player_panel: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_player_panel: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_player_panel_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_player_panel_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub game_check: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub toast: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_toast: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_toast_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_toast_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub rate_match_warning: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub picture_mode_trial: Prop<Option<Slot>>,
}

#[component]
pub fn MixedRoot(props: MixedRootProps) -> impl IntoElement {
    #[cfg(feature = "mixed-screens")]
    provide_context(crate::screens::cast_pairing::CastPairingSlot(
        |model, touch, render_input, fallback| {
            cast_pairing_pin(
                nsh_core::element::desktop::current_window().id() == "main",
                model,
                touch,
                render_input,
                fallback,
            )
        },
    ));
    #[cfg(feature = "mixed-screens")]
    provide_context(crate::screens::parental_view::ParentalChromeSlot(
        |model, touch, render_body, fallback| {
            parental_chrome(
                nsh_core::element::desktop::current_window().id() == "main",
                model,
                touch,
                render_body,
                fallback,
            )
        },
    ));
    global::<Option<MixedRootProps>>().set(Some(props));
    cleanup(|| global::<Option<MixedRootProps>>().set(None));
    crate::shell::app::app_content()
}

// TSX slots run outside the window's reactive context. Register only a
// factory for each primary surface. A late cleanup must keep its successor.
#[cfg(feature = "mixed-screens")]
#[derive(Clone)]
struct Channels;
#[cfg(feature = "mixed-screens")]
#[derive(Clone)]
struct Guide;
#[cfg(feature = "mixed-screens")]
#[derive(Clone)]
struct CastPinInput;
#[cfg(feature = "mixed-screens")]
#[derive(Clone)]
struct ParentalBody;
#[cfg(feature = "mixed-screens")]
type Native<T> = (T, Rc<dyn Fn() -> AnyElement>);

#[cfg(feature = "mixed-screens")]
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

#[cfg(feature = "mixed-screens")]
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
#[cfg(feature = "mixed-screens")]
#[component]
pub fn NativeGuideGrid() -> impl IntoElement {
    let (_, render) = global::<Option<Native<Guide>>>()
        .get_untracked()
        .expect("guide slot placed under app");
    view().flex_1().test_id("native-guide-host").child(render())
}
#[cfg(feature = "mixed-screens")]
#[component]
pub fn NativeCastPinInput() -> impl IntoElement {
    let (_, render) = global::<Option<Native<CastPinInput>>>()
        .get_untracked()
        .expect("cast pairing PIN input slot placed under app");
    view().test_id("native-cast-pin-host").child(render())
}
#[cfg(feature = "mixed-screens")]
#[component]
pub fn NativeParentalBody() -> impl IntoElement {
    let (_, render) = global::<Option<Native<ParentalBody>>>()
        .get_untracked()
        .expect("parental body slot placed under app");
    view()
        .flex_1()
        .test_id("native-parental-body-host")
        .child(render())
}

#[cfg(feature = "mixed-screens")]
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

#[cfg(feature = "mixed-screens")]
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

#[cfg(feature = "mixed-screens")]
pub(crate) fn cast_pairing_pin(
    primary: bool,
    model: crate::screens::cast_pairing::PinChromeModel,
    touch: crate::kit::facts::TouchHook,
    render_input: impl Fn() -> AnyElement + 'static,
    fallback: impl FnOnce() -> View,
) -> AnyElement {
    if primary
        && let Some(props) = global::<Option<MixedRootProps>>().get_untracked()
        && props.cast_pairing.get_untracked().is_some()
    {
        install(CastPinInput, render_input);
        cast_pairing::bind(model, touch);
        return props.cast_pairing.place(|s| s);
    }
    fallback().into_element()
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn parental_chrome(
    primary: bool,
    model: crate::screens::parental_view::ParentalChromeModel,
    touch: crate::kit::facts::TouchHook,
    render_body: impl Fn() -> AnyElement + 'static,
    fallback: impl FnOnce() -> View,
) -> AnyElement {
    if primary
        && let Some(props) = global::<Option<MixedRootProps>>().get_untracked()
        && props.parental.get_untracked().is_some()
    {
        install(ParentalBody, render_body);
        parental::bind(model, touch);
        return props.parental.place(|s| s.flex_1());
    }
    fallback().into_element()
}

pub fn registry() -> Registry {
    let mut r = Registry::ui_set("patina/desktop");
    r.register::<MixedRoot>().module::<SettingsBridge>();
    #[cfg(feature = "mixed-screens")]
    r.register::<NativeCastPinInput>()
        .register::<NativeChannelList>()
        .register::<NativeGuideGrid>()
        .register::<NativeParentalBody>()
        .register::<updates::NativeUpdatesScroll>()
        .module::<backup::BackupPilot>()
        .module::<cast_pairing::CastPairingPilot>()
        .module::<guide_inspect::GuideInspectPilot>()
        .module::<guide_repair::GuideRepairPilot>()
        .module::<guide_sources::GuideSourcesPilot>()
        .module::<parental::ParentalPilot>()
        .module::<player_panels::PlayerPanelsPilot>()
        .module::<playlists::PlaylistsPilot>()
        .module::<game_check::GameCheckPilot>()
        .module::<search::SearchPilot>()
        .module::<sports::SportsPilot>()
        .module::<multiview::MultiviewPilot>()
        .module::<recordings::RecordingsPilot>()
        .module::<updates::UpdatesPilot>()
        .module::<vod::VodPilot>()
        .module::<wizard::WizardPilot>()
        .module::<notifications::NotificationsPilot>()
        .module::<play_bar::PlayBarPilot>()
        .register::<play_bar::NativePlayBarVolume>();
    r
}

#[cfg(feature = "mixed-screens")]
pub(crate) use multiview::rows as multiview_rows;
#[cfg(feature = "mixed-screens")]
pub(crate) use play_bar::bind as bind_play_bar;

#[cfg(feature = "mixed-screens")]
pub(crate) fn play_bar_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    let props = global::<Option<MixedRootProps>>().get_untracked()?;
    match surface {
        0 => Some(props.play_bar),
        1 => Some(props.peer_play_bar),
        2 => Some(props.peer_play_bar_2),
        3 => Some(props.peer_play_bar_3),
        _ => None,
    }
}

#[cfg(feature = "mixed-screens")]
pub(crate) use player_panels::actions as player_panel_actions;
#[cfg(feature = "mixed-screens")]
pub(crate) use search::{SearchSlots, bind as bind_search};
pub(crate) use settings::{bind, forward_text_ok};

#[cfg(feature = "mixed-screens")]
fn player_panel_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    let props = global::<Option<MixedRootProps>>().get_untracked()?;
    [
        props.player_panel,
        props.peer_player_panel,
        props.peer_player_panel_2,
        props.peer_player_panel_3,
    ]
    .get(surface)
    .copied()
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn search_slots(surface: usize) -> Option<SearchSlots> {
    let props = global::<Option<MixedRootProps>>().get_untracked()?;
    Some(match surface {
        0 => SearchSlots {
            title: props.search_title,
            controls: props.search_controls,
            hint: props.search_hint,
            history: props.search_history,
            results: props.search_results,
        },
        1 => SearchSlots {
            title: props.peer_search_title,
            controls: props.peer_search_controls,
            hint: props.peer_search_hint,
            history: props.peer_search_history,
            results: props.peer_search_results,
        },
        2 => SearchSlots {
            title: props.peer_search_title_2,
            controls: props.peer_search_controls_2,
            hint: props.peer_search_hint_2,
            history: props.peer_search_history_2,
            results: props.peer_search_results_2,
        },
        3 => SearchSlots {
            title: props.peer_search_title_3,
            controls: props.peer_search_controls_3,
            hint: props.peer_search_hint_3,
            history: props.peer_search_history_3,
            results: props.peer_search_results_3,
        },
        _ => return None,
    })
}

#[cfg(feature = "mixed-screens")]
fn primary_slot(
    surface: usize,
    pick: impl FnOnce(MixedRootProps) -> Prop<Option<Slot>>,
) -> Option<Prop<Option<Slot>>> {
    (surface == 0)
        .then(|| global::<Option<MixedRootProps>>().get_untracked().map(pick))
        .flatten()
}

fn surface_slot<T>(surface: usize, pick: impl FnOnce(MixedRootProps) -> [T; 4]) -> Option<T> {
    let slots = pick(global::<Option<MixedRootProps>>().get_untracked()?);
    slots.into_iter().nth(surface)
}

pub(crate) fn settings_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    surface_slot(surface, |p| {
        [
            p.settings,
            p.peer_settings,
            p.peer_settings_2,
            p.peer_settings_3,
        ]
    })
}
#[cfg(feature = "mixed-screens")]
pub(crate) use sports::bind as bind_sports;
#[cfg(feature = "mixed-screens")]
pub(crate) fn sports_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    primary_slot(surface, |p| p.sports)
}
#[cfg(feature = "mixed-screens")]
pub(crate) use playlists::bind as bind_playlists;
#[cfg(feature = "mixed-screens")]
pub(crate) fn playlists_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    primary_slot(surface, |p| p.playlists)
}
#[cfg(feature = "mixed-screens")]
pub(crate) use guide_inspect::bind as bind_guide_inspect;
#[cfg(feature = "mixed-screens")]
pub(crate) fn guide_inspect_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    surface_slot(surface, |p| {
        [
            p.guide_inspect,
            p.peer_guide_inspect,
            p.peer_guide_inspect_2,
            p.peer_guide_inspect_3,
        ]
    })
}
#[cfg(feature = "mixed-screens")]
pub(crate) use guide_repair::bind as bind_guide_repair;
#[cfg(feature = "mixed-screens")]
pub(crate) fn guide_repair_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    primary_slot(surface, |p| p.guide_repair)
}
#[cfg(feature = "mixed-screens")]
pub(crate) type GuideSourcesSlots = (Prop<Option<Slot>>, Prop<Option<Slot>>);
#[cfg(feature = "mixed-screens")]
pub(crate) use guide_sources::bind as bind_guide_sources;
#[cfg(feature = "mixed-screens")]
pub(crate) fn guide_sources_slots(surface: usize) -> Option<GuideSourcesSlots> {
    surface_slot(surface, |p| {
        [
            (p.guide_sources, p.guide_sources_modal),
            (p.peer_guide_sources, p.peer_guide_sources_modal),
            (p.peer_guide_sources_2, p.peer_guide_sources_modal_2),
            (p.peer_guide_sources_3, p.peer_guide_sources_modal_3),
        ]
    })
}
#[cfg(feature = "mixed-screens")]
pub(crate) use game_check::bind as bind_game_check;
#[cfg(feature = "mixed-screens")]
pub(crate) fn game_check_slot(primary: bool) -> Option<Prop<Option<Slot>>> {
    primary
        .then(|| global::<Option<MixedRootProps>>().get_untracked())
        .flatten()
        .map(|props| props.game_check)
}
#[cfg(feature = "mixed-screens")]
pub(crate) use recordings::bind as bind_recordings;
#[cfg(feature = "mixed-screens")]
pub(crate) fn recordings_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    surface_slot(surface, |p| {
        [
            p.recordings,
            p.peer_recordings,
            p.peer_recordings_2,
            p.peer_recordings_3,
        ]
    })
}

#[cfg(feature = "mixed-screens")]
pub(crate) use backup::bind as bind_backup;
#[cfg(feature = "mixed-screens")]
pub(crate) fn backup_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    primary_slot(surface, |p| p.backup)
}

#[cfg(feature = "mixed-screens")]
pub(crate) use wizard::bind as bind_wizard;
#[cfg(feature = "mixed-screens")]
pub(crate) fn wizard_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    primary_slot(surface, |p| p.wizard)
}
#[cfg(feature = "mixed-screens")]
pub(crate) use vod::bind as bind_vod;
#[cfg(feature = "mixed-screens")]
pub(crate) fn vod_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    global::<Option<MixedRootProps>>()
        .get_untracked()
        .and_then(|props| (surface == 0).then_some(props.vod_detail))
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn updates_lab_enabled() -> bool {
    global::<Option<MixedRootProps>>()
        .get_untracked()
        .is_some_and(|props| {
            [
                props.updates,
                props.peer_updates,
                props.peer_updates_2,
                props.peer_updates_3,
            ]
            .into_iter()
            .any(|slot| slot.get_untracked().is_some())
        })
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn updates_slot(surface: usize) -> Option<crate::screens::updates_view::UpdatesSlot> {
    let props = global::<Option<MixedRootProps>>().get_untracked()?;
    let slot = match surface {
        0 => props.updates,
        1 => props.peer_updates,
        2 => props.peer_updates_2,
        3 => props.peer_updates_3,
        _ => return None,
    };
    Some(crate::screens::updates_view::UpdatesSlot {
        surface,
        slot,
        bind: updates::bind,
    })
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn toast(
    surface: usize,
    state: crate::kit::toast::Notice,
    placement: impl Fn() -> crate::kit::toast::Placement + Copy + 'static,
    allowed: impl Fn(bool) -> bool + Copy + 'static,
) -> Option<AnyElement> {
    let props = global::<Option<MixedRootProps>>().get_untracked()?;
    let slot = match surface {
        0 => props.toast,
        1 => props.peer_toast,
        2 => props.peer_toast_2,
        3 => props.peer_toast_3,
        _ => return None,
    };
    slot.get_untracked()?;
    Some(notifications::toast(
        slot, surface, state, placement, allowed,
    ))
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn rate_match(
    messages: crate::playback::rate_match::Messages,
    kit: crate::kit::facts::Kit,
    touch: crate::kit::facts::TouchHook,
    shown: Memo<bool>,
) -> (Option<AnyElement>, Option<AnyElement>) {
    let Some(props) = global::<Option<MixedRootProps>>().get_untracked() else {
        return (None, None);
    };
    let warning = props
        .rate_match_warning
        .get_untracked()
        .map(|_| notifications::warning(props.rate_match_warning, messages));
    let trial = props
        .picture_mode_trial
        .get_untracked()
        .map(|_| notifications::trial(props.picture_mode_trial, messages, kit, touch, shown));
    (warning, trial)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_exports_match_feature_gate() {
        let r = registry();
        let components: Vec<String> = r.specs().iter().map(|s| s.export.clone()).collect();
        let modules: Vec<&str> = r.module_specs().iter().map(|m| m.name).collect();

        #[cfg(not(feature = "mixed-screens"))]
        {
            assert!(
                !cfg!(feature = "test-support"),
                "mixed-ui Settings-only build must not pull in test-support"
            );
            assert_eq!(components, vec!["MixedRoot"]);
            assert_eq!(modules, vec!["SettingsBridge"]);
        }

        #[cfg(feature = "mixed-screens")]
        {
            #[cfg(not(feature = "mixed-pilot"))]
            assert!(
                !cfg!(feature = "test-support"),
                "mixed-screens must not pull in test-support"
            );
            #[cfg(feature = "mixed-pilot")]
            const {
                assert!(cfg!(feature = "test-support"))
            };
            assert_eq!(
                components,
                vec![
                    "MixedRoot",
                    "NativeCastPinInput",
                    "NativeChannelList",
                    "NativeGuideGrid",
                    "NativeParentalBody",
                    "NativePlayBarVolume",
                    "NativeUpdatesScroll",
                ]
            );
            assert_eq!(
                modules,
                vec![
                    "BackupPilot",
                    "CastPairingPilot",
                    "GameCheckPilot",
                    "GuideInspectPilot",
                    "GuideRepairPilot",
                    "GuideSourcesPilot",
                    "MultiviewPilot",
                    "NotificationsPilot",
                    "ParentalPilot",
                    "PlayBarPilot",
                    "PlayerPanelsPilot",
                    "PlaylistsPilot",
                    "RecordingsPilot",
                    "SearchPilot",
                    "SettingsBridge",
                    "SportsPilot",
                    "UpdatesPilot",
                    "VodPilot",
                    "WizardPilot",
                ]
            );
        }
    }
}
