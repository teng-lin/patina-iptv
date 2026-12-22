//! Desktop UI integration. The Rust root still owns windows and player surfaces.
#[cfg(feature = "mixed-screens")]
mod chooser;
#[cfg(feature = "mixed-screens")]
mod confirmation;
#[cfg(feature = "mixed-screens")]
mod custom_groups;
#[cfg(feature = "mixed-screens")]
use std::rc::Rc;
#[cfg(feature = "mixed-screens")]
mod backup;
#[cfg(feature = "mixed-screens")]
mod cast_pairing;
#[cfg(feature = "mixed-screens")]
mod device_sync;
#[cfg(feature = "mixed-screens")]
mod favorites;
#[cfg(feature = "mixed-screens")]
mod game_check;
#[cfg(feature = "mixed-screens")]
mod guide_header;
#[cfg(feature = "mixed-screens")]
mod guide_inspect;
#[cfg(feature = "mixed-screens")]
mod guide_repair;
#[cfg(feature = "mixed-screens")]
mod guide_sources;
#[cfg(feature = "mixed-screens")]
mod menu;
#[cfg(feature = "mixed-screens")]
mod missing_favorites;
#[cfg(feature = "mixed-screens")]
mod multiview;
#[cfg(feature = "mixed-screens")]
mod notifications;
#[cfg(feature = "mixed-screens")]
mod organization;
#[cfg(feature = "mixed-screens")]
mod parental;
#[cfg(feature = "mixed-screens")]
mod pickers;
#[cfg(feature = "mixed-screens")]
mod pip_controls;
#[cfg(feature = "mixed-screens")]
mod play_bar;
#[cfg(feature = "mixed-screens")]
mod player_panels;
#[cfg(feature = "mixed-screens")]
mod playlists;
#[cfg(feature = "mixed-screens")]
mod rail;
#[cfg(feature = "mixed-screens")]
mod rate_match;
#[cfg(feature = "mixed-screens")]
mod recordings;
#[cfg(feature = "mixed-screens")]
mod recovery;
#[cfg(feature = "mixed-screens")]
mod remote_editor;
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

#[cfg(feature = "mixed-screens")]
use crate::library_ui::{backup as backup_view, wizard_view};
use settings::SettingsBridge;

use nsh_core::prelude::*;

const _: () = assert!(
    crate::playback::player::SURFACES == 4,
    "update MixedRootProps and desktop slot mappings when MAX_SURFACES changes"
);

#[derive(Debug, Clone, PartialEq, Props)]
pub struct MixedRootProps {
    #[cfg(feature = "mixed-screens")]
    pub render_custom_groups: Prop<Option<Renderer<custom_groups::Frame>>>,
    #[cfg(feature = "mixed-screens")]
    pub guide: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub render_guide_header: Prop<Option<Renderer<guide_header::GuideSurface>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_guide_ruler: Prop<Option<Renderer<guide_header::GuideSurface>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_guide_empty: Prop<Option<Renderer<guide_header::GuideSurface>>>,
    #[cfg(feature = "mixed-screens")]
    pub channels: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub rail: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_rail: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_rail_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_rail_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    // Older bundles expose the header callback but cannot draw the full screen.
    pub supports_sports_schedule: Prop<Option<bool>>,
    #[cfg(feature = "mixed-screens")]
    pub supports_sports_dialogs: Prop<Option<bool>>,
    #[cfg(feature = "mixed-screens")]
    pub render_sports: Prop<Option<Renderer<sports::SportsFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_sports_preview: Prop<Option<Renderer<sports::SportsFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_sports_rail: Prop<Option<Renderer<sports::SportsFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_guide_inspect: Prop<Option<Renderer<guide_inspect::Frame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_missing_favorites_banner:
        Prop<Option<Renderer<missing_favorites::MissingFavoritesBannerFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_exit_confirmation: Prop<Option<Renderer<crate::kit::toast::PassiveToastFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_player_status: Prop<Option<Renderer<player_panels::PlayerStatusFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_channel_preview:
        Prop<Option<Renderer<crate::kit::channel_preview::ChannelPreviewFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_player_info: Prop<Option<Renderer<player_panels::PlayerInfoFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_pip_controls: Prop<Option<Renderer<pip_controls::PipControlsFrame>>>,
    /// The renderer handles passive badge frames while the hover controls are closed.
    #[cfg(feature = "mixed-screens")]
    pub supports_pip_sound_badge: Prop<Option<bool>>,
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
    pub render_multiview_controls: Prop<
        Option<Renderer<crate::playback::multiview_view::mixed_controls::MultiviewControlsFrame>>,
    >,
    #[cfg(feature = "mixed-screens")]
    // Older bundles expose the header callback but cannot draw the full screen.
    pub supports_recording_sections: Prop<Option<bool>>,
    #[cfg(feature = "mixed-screens")]
    pub render_recordings: Prop<Option<Renderer<recordings::Frame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_guide_assign_title:
        Prop<Option<Renderer<crate::kit::picker_chrome::PickerChromeFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_guide_assign_actions:
        Prop<Option<Renderer<crate::kit::picker_chrome::PickerChromeFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_channel_picker_title:
        Prop<Option<Renderer<crate::kit::picker_chrome::PickerChromeFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_channel_picker_actions:
        Prop<Option<Renderer<crate::kit::picker_chrome::PickerChromeFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub play_bar: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_play_bar: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_play_bar_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_play_bar_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub render_play_bar_header:
        Prop<Option<Renderer<crate::playback::play_bar::info::PlayBarHeaderFrame>>>,
    pub render_settings: Prop<Option<Renderer<SettingsSurface>>>,
    /// Mobile entries bind Settings and surface-indexed slots only on the primary surface.
    pub primary_settings_only: Prop<Option<bool>>,
    #[cfg(feature = "mixed-screens")]
    pub render_backup: Prop<Option<Renderer<backup_view::model::BackupFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub device_sync: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub favorites_header: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub favorites_menu: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_favorites_header: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_favorites_menu: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_favorites_header_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_favorites_menu_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_favorites_header_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_favorites_menu_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub render_search_title: Prop<Option<Renderer<search::SearchHeaderFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_search_controls: Prop<Option<Renderer<search::SearchHeaderFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_search_hint: Prop<Option<Renderer<search::SearchHeaderFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_search_history: Prop<Option<Renderer<search::SearchHeaderFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_search_results: Prop<Option<Renderer<search::SearchHeaderFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub chooser_items: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub leave_items: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_chooser_items: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_leave_items: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_chooser_items_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_leave_items_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_chooser_items_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_leave_items_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub updates: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_updates: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_updates_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_updates_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub render_vod_detail: Prop<Option<Renderer<crate::screens::vod_view::model::VodFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_vod_browse: Prop<Option<Renderer<vod::VodBrowseFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_guide_repair: Prop<Option<Renderer<guide_repair::Frame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_playlists: Prop<Option<Renderer<playlists::Frame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_playlists_modal: Prop<Option<Renderer<playlists::Frame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_remote_editor: Prop<Option<Renderer<remote_editor::RemoteEditorFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_wizard: Prop<Option<Renderer<wizard_view::model::WizardFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub quit_dialog: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub recovery_dialog: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub render_startup_recovery: Prop<Option<Renderer<recovery::RecoveryFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub organization_header: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub organization_controls: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub organization_modal: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_organization_header: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_organization_controls: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_organization_modal: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_organization_header_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_organization_controls_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_organization_modal_2: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_organization_header_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_organization_controls_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub peer_organization_modal_3: Prop<Option<Slot>>,
    #[cfg(feature = "mixed-screens")]
    pub render_menu: Prop<Option<Renderer<crate::shell::menu_view::MenuFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_playlist_menu: Prop<Option<Renderer<crate::shell::menu_view::MenuFrame>>>,
    #[cfg(feature = "mixed-screens")]
    pub render_description: Prop<Option<Renderer<crate::shell::menu_view::DescriptionFrame>>>,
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
    mount_root(props)
}

#[cfg(feature = "mixed-screens")]
#[path = "../../screens_renderers.rs"]
mod screens_renderers;

#[cfg(feature = "mixed-screens")]
mod screens {
    use super::*;

    const REQUIRE_DESKTOP_PIP: bool = cfg!(patina_embedded_ui) && crate::host::DESKTOP;

    pub(super) fn missing_bindings(
        props: &MixedRootProps,
        require_desktop_pip: bool,
    ) -> Vec<&'static str> {
        macro_rules! collect_missing {
            ($( $group:ident { $( $field:ident => ($prop:literal, $marker:literal), )* })*) => {
                [
                    (props.render_settings.get_untracked().is_none(), "renderSettings"),
                    $($((props.$field.get_untracked().is_none(), $prop),)*)*
                ]
                    .into_iter()
                    .filter_map(|(missing, prop)| missing.then_some(prop))
                    .collect::<Vec<_>>()
            };
        }

        let mut missing = screens_renderers::required_screens_renderers!(collect_missing);
        if require_desktop_pip {
            if props.render_pip_controls.get_untracked().is_none() {
                missing.push("renderPipControls");
            }
            if props.supports_pip_sound_badge.get_untracked() != Some(true) {
                missing.push("supportsPipSoundBadge");
            }
        }
        missing
    }

    #[component]
    pub(super) fn MixedRoot(props: MixedRootProps) -> impl IntoElement {
        let missing = missing_bindings(&props, REQUIRE_DESKTOP_PIP);
        if missing.is_empty() {
            return mount_root(props).into_element();
        }

        let missing = missing.join(", ");
        crate::install_diagnostics();
        log::error!(
            "Screens startup rejected: missing {missing}. Rebuild the matching Screens bundle."
        );
        nsh_core::element::desktop::window()
            .id("main")
            .content(move || {
                let foreground = rgb(crate::theme::LIST_TEXT);
                view()
                    .test_id("screens-startup-rejected")
                    .role(AccessibilityRole::Alert)
                    .bg(rgb(crate::theme::Theme::default().background.window))
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .gap(px(12.0))
                    .px(px(24.0))
                    .child(
                        text(crate::kit::i18n::tr(
                            "Patina’s interface is incomplete. Reinstall Patina or rebuild its Screens bundle.",
                        ))
                        .text_color(foreground)
                        .max_w(percentage(100.0))
                        .number_of_lines(0),
                    )
                    .child(
                        text(missing.clone())
                            .text_color(foreground)
                            .max_w(percentage(100.0))
                            .number_of_lines(0),
                    )
            })
            .into_element()
    }
}

fn install_root_props(props: MixedRootProps) {
    let host = global::<Option<MixedRootProps>>();
    let installed = props.clone();
    host.set(Some(props));
    cleanup(move || {
        if host.with_untracked(|current| current.as_ref() == Some(&installed)) {
            host.set(None);
        }
    });
}

fn mount_root(props: MixedRootProps) -> impl IntoElement {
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
    install_root_props(props);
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
pub(crate) use custom_groups::bind as bind_custom_groups;
#[cfg(feature = "mixed-screens")]
pub(crate) fn custom_groups_renderer()
-> Option<crate::library_ui::custom_groups::CustomGroupsRenderer> {
    global::<Option<MixedRootProps>>()
        .with_untracked(|config| config.as_ref().map(|props| props.render_custom_groups))
}

#[cfg(feature = "mixed-screens")]
pub(crate) use remote_editor::{RemoteEditorFrame, bind as bind_remote_editor};
#[cfg(feature = "mixed-screens")]
pub(crate) fn remote_editor_renderer() -> Option<crate::shell::remote_editor::RemoteEditorRenderer>
{
    global::<Option<MixedRootProps>>()
        .with_untracked(|config| config.as_ref().map(|props| props.render_remote_editor))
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
    registry_with_root::<MixedRoot>()
}

/// The registry selected by the production Screens host. The JS export is
/// still MixedRoot, including for bundles built before this check existed.
#[cfg(feature = "mixed-screens")]
pub fn screens_registry() -> Registry {
    registry_with_root::<screens::MixedRoot>()
}

fn registry_with_root<C: Component>() -> Registry {
    let mut r = Registry::ui_set("patina/desktop");
    r.register::<C>().module::<SettingsBridge>();
    #[cfg(feature = "mixed-screens")]
    r.register::<NativeCastPinInput>()
        .register::<NativeChannelList>()
        .register::<NativeGuideGrid>()
        .register::<NativeParentalBody>()
        .register::<updates::NativeUpdatesScroll>()
        .module::<backup::BackupPilot>()
        .module::<cast_pairing::CastPairingPilot>()
        .module::<custom_groups::CustomGroupsPilot>()
        .module::<device_sync::DeviceSyncPilot>()
        .module::<game_check::GameCheckPilot>()
        .module::<guide_inspect::GuideInspectPilot>()
        .module::<guide_repair::GuideRepairPilot>()
        .module::<guide_sources::GuideSourcesPilot>()
        .module::<menu::MenuPilot>()
        .module::<multiview::MultiviewPilot>()
        .module::<parental::ParentalPilot>()
        .module::<pickers::PickerChrome>()
        .module::<pip_controls::PipControlsPilot>()
        .module::<player_panels::PlayerPanelsPilot>()
        .module::<playlists::PlaylistsPilot>()
        .module::<rail::RailPilot>()
        .module::<recordings::RecordingsPilot>()
        .module::<remote_editor::RemoteEditorPilot>()
        .module::<favorites::FavoritesPilot>()
        .module::<guide_header::GuideHeaderPilot>()
        .module::<missing_favorites::MissingFavoritesPilot>()
        .module::<search::SearchPilot>()
        .module::<sports::SportsPilot>()
        .module::<updates::UpdatesPilot>()
        .module::<chooser::ChooserPilot>()
        .module::<organization::OrganizationPilot>()
        .module::<vod::VodPilot>()
        .module::<vod::VodBrowsePilot>()
        .module::<wizard::WizardPilot>()
        .module::<confirmation::DialogPilot>()
        .module::<notifications::NotificationsPilot>()
        .module::<play_bar::PlayBarPilot>()
        .module::<recovery::RecoveryPilot>()
        .register::<play_bar::NativePlayBarVolume>();
    r
}

#[cfg(feature = "mixed-screens")]
pub(crate) use confirmation::bind as bind_confirmation;

#[cfg(feature = "mixed-screens")]
pub(crate) use recovery::bind as bind_startup_recovery;

#[cfg(feature = "mixed-screens")]
pub(crate) fn startup_recovery_renderer() -> Option<Prop<Option<Renderer<recovery::RecoveryFrame>>>>
{
    if nsh_core::element::desktop::current_window().id() != "main" {
        return None;
    }
    global::<Option<MixedRootProps>>()
        .with_untracked(|config| config.as_ref().map(|props| props.render_startup_recovery))
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn confirmation_slot(kind: super::confirmation::Kind) -> Option<Prop<Option<Slot>>> {
    use super::confirmation::Kind;

    if nsh_core::element::desktop::current_window().id() != "main" {
        return None;
    }
    let props = global::<Option<MixedRootProps>>().get_untracked()?;
    let slot = match kind {
        Kind::Quit => props.quit_dialog,
        Kind::Recovery => props.recovery_dialog,
    };
    slot.get_untracked().is_some().then_some(slot)
}

#[cfg(feature = "mixed-screens")]
pub(crate) use favorites::bind as bind_favorites;

#[cfg(feature = "mixed-screens")]
pub(crate) fn favorites_slots(surface: usize) -> Option<crate::guide::fav_editor::FavoritesSlots> {
    use crate::guide::fav_editor::FavoritesSlots;
    surface_slot(surface, |p| {
        [
            FavoritesSlots {
                header: p.favorites_header,
                menu: p.favorites_menu,
            },
            FavoritesSlots {
                header: p.peer_favorites_header,
                menu: p.peer_favorites_menu,
            },
            FavoritesSlots {
                header: p.peer_favorites_header_2,
                menu: p.peer_favorites_menu_2,
            },
            FavoritesSlots {
                header: p.peer_favorites_header_3,
                menu: p.peer_favorites_menu_3,
            },
        ]
    })
}

#[cfg(feature = "mixed-screens")]
pub(crate) use menu::{bind_description, bind_menu, bind_playlist_menu};
#[cfg(feature = "mixed-screens")]
pub(crate) fn menu_renderers() -> Option<crate::shell::menu_view::MenuRenderers> {
    global::<Option<MixedRootProps>>().with_untracked(|config| {
        config
            .as_ref()
            .map(|props| crate::shell::menu_view::MenuRenderers {
                menu: props.render_menu,
                playlist_menu: props.render_playlist_menu,
                description: props.render_description,
            })
    })
}

#[cfg(feature = "mixed-screens")]
pub(crate) use chooser::bind as bind_chooser;

#[cfg(feature = "mixed-screens")]
pub(crate) fn chooser_slot(surface: usize, leave: bool) -> Option<Prop<Option<Slot>>> {
    surface_slot(surface, |p| {
        if leave {
            [
                p.leave_items,
                p.peer_leave_items,
                p.peer_leave_items_2,
                p.peer_leave_items_3,
            ]
        } else {
            [
                p.chooser_items,
                p.peer_chooser_items,
                p.peer_chooser_items_2,
                p.peer_chooser_items_3,
            ]
        }
    })
}

#[cfg(feature = "mixed-screens")]
pub(crate) use guide_header::bind as bind_guide_header;
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct GuideRenderers {
    pub(crate) header: Prop<Option<Renderer<guide_header::GuideSurface>>>,
    pub(crate) ruler: Prop<Option<Renderer<guide_header::GuideSurface>>>,
    pub(crate) empty: Prop<Option<Renderer<guide_header::GuideSurface>>>,
}
#[cfg(feature = "mixed-screens")]
pub(crate) fn guide_renderers(surface: usize) -> Option<GuideRenderers> {
    surface_route(surface, |props| GuideRenderers {
        header: props.render_guide_header,
        ruler: props.render_guide_ruler,
        empty: props.render_guide_empty,
    })
}
#[cfg(feature = "mixed-screens")]
pub(crate) use rail::bind as bind_rail;

#[cfg(feature = "mixed-screens")]
pub(crate) fn rail_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    surface_slot(surface, |p| {
        [p.rail, p.peer_rail, p.peer_rail_2, p.peer_rail_3]
    })
}

use crate::screens::settings_view::SettingsSurface;
#[cfg(feature = "mixed-screens")]
pub(crate) use multiview::rows as multiview_rows;

#[cfg(feature = "mixed-screens")]
pub(crate) fn multiview_controls(primary: bool) -> crate::playback::multiview_view::Controls {
    use crate::playback::multiview_view::Controls;
    if !primary {
        return Controls::default();
    }
    global::<Option<MixedRootProps>>().with_untracked(|props| {
        props.as_ref().map_or_else(Controls::default, |props| {
            Controls::mixed(props.render_multiview_controls, multiview::bind_controls)
        })
    })
}
#[cfg(feature = "mixed-screens")]
pub(crate) use play_bar::bind as bind_play_bar;

#[cfg(feature = "mixed-screens")]
pub(crate) fn play_bar_controls(
    surface: usize,
) -> Option<crate::playback::play_bar::MixedControls> {
    surface_slot(surface, |p| {
        [
            (p.play_bar, p.render_play_bar_header),
            (p.peer_play_bar, p.render_play_bar_header),
            (p.peer_play_bar_2, p.render_play_bar_header),
            (p.peer_play_bar_3, p.render_play_bar_header),
        ]
    })
    .map(
        |(actions, header)| crate::playback::play_bar::MixedControls {
            surface,
            actions,
            header,
        },
    )
}

#[cfg(feature = "mixed-screens")]
pub(crate) use player_panels::actions as player_panel_actions;

#[cfg(feature = "mixed-screens")]
pub(crate) use player_panels::bind_status as bind_player_status;

#[cfg(feature = "mixed-screens")]
pub(crate) fn player_status_renderer(
    surface: usize,
) -> Option<crate::playback::player_panels::PlayerStatusRenderer> {
    surface_route(surface, |props| props.render_player_status)
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn channel_preview_body(surface: usize) -> crate::kit::channel_preview::PreviewBody {
    surface_route(surface, |props| {
        crate::kit::channel_preview::PreviewBody::mixed(surface, props.render_channel_preview)
    })
    .unwrap_or_default()
}

#[cfg(feature = "mixed-screens")]
pub(crate) use pip_controls::bind as bind_pip_controls;

#[cfg(feature = "mixed-screens")]
pub(crate) fn pip_controls_renderer() -> Option<crate::playback::pip_window::PipControlsRenderer> {
    global::<Option<MixedRootProps>>().with_untracked(|config| {
        config
            .as_ref()
            .filter(|props| props.supports_pip_sound_badge.get_untracked() == Some(true))
            .map(|props| props.render_pip_controls)
    })
}
#[cfg(feature = "mixed-screens")]
pub(crate) fn player_info_body(surface: usize) -> crate::playback::player_panels::InfoBody {
    use crate::playback::player_panels::InfoBody;
    surface_route(surface, |props| {
        InfoBody::mixed(surface, props.render_player_info)
    })
    .unwrap_or_default()
}
#[cfg(feature = "mixed-screens")]
pub(crate) use search::{SearchRenderers, bind as bind_search};
pub(crate) use settings::{bind, forward_text_ok};

#[cfg(feature = "mixed-screens")]
fn player_panel_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    surface_slot(surface, |p| {
        [
            p.player_panel,
            p.peer_player_panel,
            p.peer_player_panel_2,
            p.peer_player_panel_3,
        ]
    })
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn search_renderers() -> Option<SearchRenderers> {
    global::<Option<MixedRootProps>>().with_untracked(|config| {
        config.as_ref().map(|props| SearchRenderers {
            title: props.render_search_title,
            controls: props.render_search_controls,
            hint: props.render_search_hint,
            history: props.render_search_history,
            results: props.render_search_results,
        })
    })
}

// Settings follows live renderer replacement. Other projections take a
// snapshot at mount and subscribe only to their own slot after selection.
fn tracked_surface_route<T>(surface: usize, pick: impl FnOnce(&MixedRootProps) -> T) -> Option<T> {
    if surface >= crate::playback::player::SURFACES {
        return None;
    }
    global::<Option<MixedRootProps>>().with(|config| {
        let props = config.as_ref()?;
        (surface == 0 || props.primary_settings_only.get() != Some(true)).then(|| pick(props))
    })
}

#[cfg(any(feature = "mixed-screens", test))]
fn surface_route<T>(surface: usize, pick: impl FnOnce(&MixedRootProps) -> T) -> Option<T> {
    untracked(|| tracked_surface_route(surface, pick))
}

#[cfg(feature = "mixed-screens")]
fn primary_slot(
    surface: usize,
    pick: impl FnOnce(&MixedRootProps) -> Prop<Option<Slot>>,
) -> Option<Prop<Option<Slot>>> {
    (surface == 0).then(|| surface_route(0, pick)).flatten()
}

#[cfg(feature = "mixed-screens")]
fn surface_slot<T>(
    surface: usize,
    pick: impl FnOnce(&MixedRootProps) -> [T; crate::playback::player::SURFACES],
) -> Option<T> {
    surface_route(surface, pick)?.into_iter().nth(surface)
}

pub(crate) fn tracked_settings_renderer(
    surface: usize,
) -> Option<Prop<Option<Renderer<SettingsSurface>>>> {
    tracked_surface_route(surface, |props| props.render_settings)
}
#[cfg(feature = "mixed-screens")]
pub(crate) use sports::bind as bind_sports;
#[cfg(feature = "mixed-screens")]
pub(crate) fn sports_renderers() -> Option<crate::screens::sports_view::SportsRenderers> {
    global::<Option<MixedRootProps>>().with_untracked(|config| {
        config
            .as_ref()
            .filter(|props| props.supports_sports_schedule.get_untracked() == Some(true))
            .map(|props| crate::screens::sports_view::SportsRenderers {
                header: props.render_sports,
                dialogs: props.supports_sports_dialogs,
                preview: props.render_sports_preview,
                rail: props.render_sports_rail,
            })
    })
}
#[cfg(feature = "mixed-screens")]
pub(crate) use device_sync::bind as bind_device_sync;
#[cfg(feature = "mixed-screens")]
pub(crate) fn device_sync_slot(surface: usize) -> Option<Prop<Option<Slot>>> {
    primary_slot(surface, |p| p.device_sync)
}
#[cfg(feature = "mixed-screens")]
pub(crate) use playlists::bind as bind_playlists;
#[cfg(feature = "mixed-screens")]
pub(crate) fn playlists_renderers() -> Option<crate::library_ui::playlists_view::PlaylistsRenderers>
{
    global::<Option<MixedRootProps>>().with_untracked(|config| {
        config
            .as_ref()
            .map(|props| (props.render_playlists, props.render_playlists_modal))
    })
}
#[cfg(feature = "mixed-screens")]
pub(crate) use guide_inspect::bind as bind_guide_inspect;
#[cfg(feature = "mixed-screens")]
pub(crate) fn guide_inspect_renderer()
-> Option<crate::library_ui::guide_inspect_view::GuideInspectRenderer> {
    global::<Option<MixedRootProps>>()
        .with_untracked(|config| config.as_ref().map(|props| props.render_guide_inspect))
}
#[cfg(feature = "mixed-screens")]
pub(crate) use missing_favorites::bind as bind_missing_favorites;
#[cfg(feature = "mixed-screens")]
pub(crate) fn missing_favorites_renderer()
-> Option<crate::guide::grid::missing_favorites::BannerRenderer> {
    global::<Option<MixedRootProps>>().with_untracked(|config| {
        config
            .as_ref()
            .map(|props| props.render_missing_favorites_banner)
    })
}
#[cfg(feature = "mixed-screens")]
pub(crate) fn exit_confirmation_renderer() -> Option<crate::kit::toast::PassiveToastRenderer> {
    global::<Option<MixedRootProps>>()
        .with_untracked(|config| config.as_ref().map(|props| props.render_exit_confirmation))
}
#[cfg(feature = "mixed-screens")]
pub(crate) use guide_repair::bind as bind_guide_repair;
#[cfg(feature = "mixed-screens")]
pub(crate) fn guide_repair_renderer()
-> Option<crate::library_ui::guide_repair_view::GuideRepairRenderer> {
    global::<Option<MixedRootProps>>()
        .with_untracked(|config| config.as_ref().map(|props| props.render_guide_repair))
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
pub(crate) fn recordings_renderer() -> Option<Prop<Option<Renderer<recordings::Frame>>>> {
    global::<Option<MixedRootProps>>().with_untracked(|config| {
        config
            .as_ref()
            .filter(|props| props.supports_recording_sections.get_untracked() == Some(true))
            .map(|props| props.render_recordings)
    })
}

#[cfg(feature = "mixed-screens")]
pub(crate) use backup::bind as bind_backup;
#[cfg(feature = "mixed-screens")]
pub(crate) fn backup_renderer() -> Option<crate::library_ui::backup::BackupRenderer> {
    global::<Option<MixedRootProps>>()
        .with_untracked(|config| config.as_ref().map(|props| props.render_backup))
}

#[cfg(feature = "mixed-screens")]
pub(crate) use wizard::bind as bind_wizard;
#[cfg(feature = "mixed-screens")]
pub(crate) fn wizard_renderer() -> Option<crate::library_ui::wizard_view::WizardRenderer> {
    global::<Option<MixedRootProps>>()
        .with_untracked(|config| config.as_ref().map(|props| props.render_wizard))
}
#[cfg(feature = "mixed-screens")]
pub(crate) use vod::{bind as bind_vod, bind_browse as bind_vod_browse};
#[cfg(feature = "mixed-screens")]
pub(crate) fn vod_detail_renderer() -> Option<crate::screens::vod_view::VodDetailRenderer> {
    global::<Option<MixedRootProps>>()
        .with_untracked(|config| config.as_ref().map(|props| props.render_vod_detail))
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn vod_browse_renderer() -> Option<Prop<Option<Renderer<vod::VodBrowseFrame>>>> {
    global::<Option<MixedRootProps>>()
        .with_untracked(|config| config.as_ref().map(|props| props.render_vod_browse))
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn updates_lab_enabled() -> bool {
    (0..crate::playback::player::SURFACES)
        .filter_map(updates_slot)
        .any(|updates| updates.slot.get_untracked().is_some())
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn updates_slot(surface: usize) -> Option<crate::screens::updates_view::UpdatesSlot> {
    surface_slot(surface, |p| {
        [
            p.updates,
            p.peer_updates,
            p.peer_updates_2,
            p.peer_updates_3,
        ]
    })
    .map(|slot| crate::screens::updates_view::UpdatesSlot {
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
    let slot = surface_slot(surface, |p| {
        [p.toast, p.peer_toast, p.peer_toast_2, p.peer_toast_3]
    })?;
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

#[cfg(feature = "mixed-screens")]
pub(crate) use pickers::{bind_channel as bind_channel_picker, bind_guide as bind_guide_assign};

#[cfg(feature = "mixed-screens")]
pub(crate) fn picker_renderers(guide: bool) -> Option<crate::kit::picker_chrome::Renderers> {
    global::<Option<MixedRootProps>>().with_untracked(|config| {
        let props = config.as_ref()?;
        let (title, actions) = if guide {
            (
                props.render_guide_assign_title,
                props.render_guide_assign_actions,
            )
        } else {
            (
                props.render_channel_picker_title,
                props.render_channel_picker_actions,
            )
        };
        Some(crate::kit::picker_chrome::Renderers { title, actions })
    })
}

#[cfg(feature = "mixed-screens")]
pub(crate) use organization::{bind as bind_organization, forward_name_ok};
#[cfg(feature = "mixed-screens")]
pub(crate) fn organization_slots(
    surface: usize,
) -> Option<crate::library_ui::organization_view::OrganizationSlots> {
    use crate::library_ui::organization_view::OrganizationSlots;
    surface_slot(surface, |p| {
        [
            OrganizationSlots {
                header: p.organization_header,
                controls: p.organization_controls,
                modal: p.organization_modal,
            },
            OrganizationSlots {
                header: p.peer_organization_header,
                controls: p.peer_organization_controls,
                modal: p.peer_organization_modal,
            },
            OrganizationSlots {
                header: p.peer_organization_header_2,
                controls: p.peer_organization_controls_2,
                modal: p.peer_organization_modal_2,
            },
            OrganizationSlots {
                header: p.peer_organization_header_3,
                controls: p.peer_organization_controls_3,
                modal: p.peer_organization_modal_3,
            },
        ]
    })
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
                    "ChooserPilot",
                    "CustomGroupsPilot",
                    "DeviceSyncPilot",
                    "DialogPilot",
                    "FavoritesPilot",
                    "GameCheckPilot",
                    "GuideHeaderPilot",
                    "GuideInspectPilot",
                    "GuideRepairPilot",
                    "GuideSourcesPilot",
                    "MenuPilot",
                    "MissingFavoritesPilot",
                    "MultiviewPilot",
                    "NotificationsPilot",
                    "OrganizationPilot",
                    "ParentalPilot",
                    "PickerChrome",
                    "PipControlsPilot",
                    "PlayBarPilot",
                    "PlayerPanelsPilot",
                    "PlaylistsPilot",
                    "RailPilot",
                    "RecordingsPilot",
                    "RecoveryPilot",
                    "RemoteEditorPilot",
                    "SearchPilot",
                    "SettingsBridge",
                    "SportsPilot",
                    "UpdatesPilot",
                    "VodBrowsePilot",
                    "VodPilot",
                    "WizardPilot",
                ]
            );
        }
    }

    #[cfg(feature = "mixed-screens")]
    #[test]
    fn desktop_pip_gate_requires_renderer_and_sound_badge_only_when_strict_desktop() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = nsh_core::element::create_root(|| {
            let empty = MixedRootProps::default();
            let optional_missing = screens::missing_bindings(&empty, false);
            assert!(
                !optional_missing.contains(&"renderPipControls"),
                "mobile/optional hosts must not require renderPipControls"
            );
            assert!(
                !optional_missing.contains(&"supportsPipSoundBadge"),
                "mobile/optional hosts must not require supportsPipSoundBadge"
            );

            let strict_missing = screens::missing_bindings(&empty, true);
            assert!(strict_missing.contains(&"renderPipControls"));
            assert!(strict_missing.contains(&"supportsPipSoundBadge"));

            let badge_false = MixedRootProps {
                supports_pip_sound_badge: Prop::from(Some(false)),
                ..Default::default()
            };
            let false_missing = screens::missing_bindings(&badge_false, true);
            assert!(false_missing.contains(&"renderPipControls"));
            assert!(false_missing.contains(&"supportsPipSoundBadge"));

            let badge_true = MixedRootProps {
                supports_pip_sound_badge: Prop::from(Some(true)),
                ..Default::default()
            };
            let only_renderer_missing = screens::missing_bindings(&badge_true, true);
            assert!(only_renderer_missing.contains(&"renderPipControls"));
            assert!(!only_renderer_missing.contains(&"supportsPipSoundBadge"));
        });
        owner.dispose();
    }

    #[test]
    fn surface_route_enforces_bounds_and_primary_settings_only() {
        use crate::playback::player::SURFACES;
        use nsh_core::element::Runtime;

        let runtime = Runtime::default();
        let _entered = runtime.enter();

        // Unmounted root yields None for all surfaces.
        global::<Option<MixedRootProps>>().set(None);
        assert!(tracked_settings_renderer(0).is_none());
        #[cfg(feature = "mixed-screens")]
        {
            assert!(player_status_renderer(0).is_none());
            assert!(guide_renderers(0).is_none());
            assert!(rail_slot(0).is_none());
            assert!(favorites_slots(0).is_none());
            assert!(chooser_slot(0, false).is_none());
            assert!(play_bar_controls(0).is_none());
            assert!(player_panel_slot(0).is_none());
            assert!(guide_sources_slots(0).is_none());
            assert!(updates_slot(0).is_none());
            assert!(organization_slots(0).is_none());
            assert!(device_sync_slot(0).is_none());
        }

        // Desktop mode (primary_settings_only = None / Some(false)): 0..SURFACES allowed,
        // out-of-bounds rejected without panicking.
        for primary_only in [None, Some(false)] {
            global::<Option<MixedRootProps>>().set(Some(MixedRootProps {
                primary_settings_only: Prop::from(primary_only),
                ..Default::default()
            }));
            for surface in 0..SURFACES {
                assert!(tracked_settings_renderer(surface).is_some());
                #[cfg(feature = "mixed-screens")]
                {
                    assert!(player_status_renderer(surface).is_some());
                    assert!(guide_renderers(surface).is_some());
                    assert!(rail_slot(surface).is_some());
                    assert!(favorites_slots(surface).is_some());
                    assert!(chooser_slot(surface, false).is_some());
                    assert!(chooser_slot(surface, true).is_some());
                    assert!(play_bar_controls(surface).is_some());
                    assert!(player_panel_slot(surface).is_some());
                    assert!(guide_sources_slots(surface).is_some());
                    assert!(updates_slot(surface).is_some());
                    assert!(organization_slots(surface).is_some());
                    assert_eq!(device_sync_slot(surface).is_some(), surface == 0);
                }
            }
            for oob in [SURFACES, SURFACES + 1, usize::MAX] {
                assert!(tracked_settings_renderer(oob).is_none());
                #[cfg(feature = "mixed-screens")]
                {
                    assert!(player_status_renderer(oob).is_none());
                    assert!(guide_renderers(oob).is_none());
                    assert!(rail_slot(oob).is_none());
                    assert!(favorites_slots(oob).is_none());
                    assert!(chooser_slot(oob, false).is_none());
                    assert!(play_bar_controls(oob).is_none());
                    assert!(player_panel_slot(oob).is_none());
                    assert!(guide_sources_slots(oob).is_none());
                    assert!(updates_slot(oob).is_none());
                    assert!(organization_slots(oob).is_none());
                    assert!(device_sync_slot(oob).is_none());
                }
            }
        }

        // Primary-only mode (mobile): surface 0 allowed, peer surfaces 1..SURFACES rejected.
        global::<Option<MixedRootProps>>().set(Some(MixedRootProps {
            primary_settings_only: Prop::from(Some(true)),
            ..Default::default()
        }));
        assert!(tracked_settings_renderer(0).is_some());
        #[cfg(feature = "mixed-screens")]
        {
            assert!(player_status_renderer(0).is_some());
            assert!(guide_renderers(0).is_some());
            assert!(rail_slot(0).is_some());
            assert!(favorites_slots(0).is_some());
            assert!(chooser_slot(0, false).is_some());
            assert!(play_bar_controls(0).is_some());
            assert!(player_panel_slot(0).is_some());
            assert!(guide_sources_slots(0).is_some());
            assert!(updates_slot(0).is_some());
            assert!(organization_slots(0).is_some());
            assert!(device_sync_slot(0).is_some());
        }
        for peer in 1..=SURFACES {
            assert!(tracked_settings_renderer(peer).is_none());
            #[cfg(feature = "mixed-screens")]
            {
                assert!(player_status_renderer(peer).is_none());
                assert!(guide_renderers(peer).is_none());
                assert!(rail_slot(peer).is_none());
                assert!(favorites_slots(peer).is_none());
                assert!(chooser_slot(peer, false).is_none());
                assert!(play_bar_controls(peer).is_none());
                assert!(player_panel_slot(peer).is_none());
                assert!(guide_sources_slots(peer).is_none());
                assert!(updates_slot(peer).is_none());
                assert!(organization_slots(peer).is_none());
                assert!(device_sync_slot(peer).is_none());
            }
        }

        global::<Option<MixedRootProps>>().set(None);
    }

    #[test]
    fn surface_route_reads_untracked() {
        use nsh_core::element::{Runtime, create_root};
        use std::cell::Cell;
        use std::rc::Rc;

        let runtime = Runtime::default();
        let _entered = runtime.enter();
        global::<Option<MixedRootProps>>().set(Some(MixedRootProps::default()));

        let runs = Rc::new(Cell::new(0usize));
        let (owner, memo) = create_root({
            let runs = Rc::clone(&runs);
            move || {
                computed(move || {
                    runs.set(runs.get() + 1);
                    surface_route(1, |_| ()).is_some()
                })
            }
        });

        assert!(memo.get());
        assert_eq!(runs.get(), 1);

        // Mutating MixedRootProps must not re-trigger the untracked memo,
        // while a direct call immediately observes the updated route.
        global::<Option<MixedRootProps>>().set(Some(MixedRootProps {
            primary_settings_only: Prop::from(Some(true)),
            ..Default::default()
        }));
        assert!(memo.get());
        assert_eq!(runs.get(), 1);
        assert!(surface_route(1, |_| ()).is_none());

        global::<Option<MixedRootProps>>().set(None);
        owner.dispose();
    }

    #[test]
    fn mount_root_cleanup_clears_owned_props_on_dispose() {
        use nsh_core::element::{Runtime, create_root};

        let runtime = Runtime::default();
        let _entered = runtime.enter();

        let (owner, props) = create_root(|| {
            let props = MixedRootProps::default();
            install_root_props(props.clone());
            props
        });

        assert_eq!(tracked_settings_renderer(0), Some(props.render_settings));
        owner.dispose();
        assert!(global::<Option<MixedRootProps>>().get_untracked().is_none());
        assert!(tracked_settings_renderer(0).is_none());
    }

    #[test]
    fn mount_root_late_cleanup_keeps_overlapping_successor_props() {
        use nsh_core::element::{Runtime, create_root};

        let runtime = Runtime::default();
        let _entered = runtime.enter();

        let (owner_a, props_a) = create_root(|| {
            let props = MixedRootProps {
                primary_settings_only: Prop::from(Some(false)),
                ..Default::default()
            };
            install_root_props(props.clone());
            props
        });
        let (owner_b, props_b) = create_root(|| {
            let props = MixedRootProps {
                primary_settings_only: Prop::from(Some(true)),
                ..Default::default()
            };
            install_root_props(props.clone());
            props
        });

        assert_ne!(props_a, props_b);
        assert_eq!(tracked_settings_renderer(0), Some(props_b.render_settings));
        assert!(tracked_settings_renderer(1).is_none());

        // Disposing the superseded root must not clear the surviving successor.
        owner_a.dispose();
        assert_eq!(
            global::<Option<MixedRootProps>>().get_untracked(),
            Some(props_b.clone())
        );
        assert_eq!(tracked_settings_renderer(0), Some(props_b.render_settings));
        assert!(tracked_settings_renderer(1).is_none());

        // Disposing the active successor clears the global root props.
        owner_b.dispose();
        assert!(global::<Option<MixedRootProps>>().get_untracked().is_none());
        assert!(tracked_settings_renderer(0).is_none());
    }

    #[test]
    fn mount_root_successor_dispose_then_older_dispose_stays_clear() {
        use nsh_core::element::{Runtime, create_root};

        let runtime = Runtime::default();
        let _entered = runtime.enter();

        let (owner_a, _) = create_root(|| {
            install_root_props(MixedRootProps::default());
        });
        let (owner_b, props_b) = create_root(|| {
            let props = MixedRootProps::default();
            install_root_props(props.clone());
            props
        });

        assert_eq!(tracked_settings_renderer(0), Some(props_b.render_settings));
        owner_b.dispose();
        assert!(global::<Option<MixedRootProps>>().get_untracked().is_none());
        owner_a.dispose();
        assert!(global::<Option<MixedRootProps>>().get_untracked().is_none());
    }
}
