//! Root NSH application component, persistent video layer, and top-level UI
//! layer stack.

use std::rc::Rc;
use std::time::Duration;

use nsh_core::prelude::*;

use crate::guide::{fav_editor, favorites, grid, guide_clock, header, lists, panels, rail};
use crate::host;
use crate::kit::facts::TouchHook;
use crate::kit::i18n::{self, tr, trf};
use crate::kit::playlists_words::PlaylistActivity;
use crate::kit::{fonts, keyboard, overlay::Overlay, startup, toast};
use crate::library_ui::{
    backup, custom_groups, epg_sources_view, guide_inspect_view, guide_repair_view,
    organization_view, playlists_view, wizard_view,
};
use crate::playback::{
    browse_playback, interruption, multiview, multiview_view, pip, pip_window, play_bar, player,
    player_panels, player_windows, touch_zap, video,
};
use crate::screens::channels_view;
use crate::screens::{cast_pairing, parental_view, search_view, settings_view};
#[cfg(not(feature = "mixed-screens"))]
use crate::screens::{recordings_view, vod_view};
use crate::shell::back::{bind_back, go_back};
use crate::shell::ports::{
    LiveClipboardPort, LiveKeyboardPort, LiveNoticePort, LiveTaskPort,
    backup::LiveBackupPort,
    custom_groups::LiveCustomGroupsPort,
    epg_sources::LiveEpgSourcesPort,
    guide_assign::LiveGuideAssignPort,
    guide_inspect::LiveGuideInspectPort,
    guide_repair::LiveGuideRepairPort,
    organization::LiveOrganizationPort,
    parental::LiveParentalPort,
    playlists::{LivePlaylistsPort, map_activity},
    vod::LiveVodPort,
    wizard::LiveWizardPort,
};
use crate::shell::{
    chooser, desktop, exit_confirmation, input, menu_view, remote_editor, startup_recovery_view,
    startup_view,
};
use crate::stores::backup::{BackupHooks, BackupStore};
use crate::stores::custom_groups::{CustomGroupsHooks, CustomGroupsStore};
use crate::stores::device_sync::{DeviceSyncStore, LiveDeviceSyncPort, SyncPhase};
use crate::stores::epg_sources::{EpgSourcesHooks, EpgSourcesStore};
use crate::stores::guide_assign::GuideAssignStore;
use crate::stores::guide_inspect::{GuideInspectHooks, GuideInspectStore};
use crate::stores::guide_repair::{GuideRepairHooks, GuideRepairStore};
use crate::stores::organization::OrganizationStore;
use crate::stores::parental::{ParentalHooks, ParentalStore};
use crate::stores::playlists::{LibrarySync, PlaylistsHooks, PlaylistsOrgRequest, PlaylistsStore};
use crate::stores::vod::{VodHooks, VodStore};
use crate::stores::window::WindowSet;
use crate::stores::wizard::{WizardHooks, WizardStore};
use crate::wiring::runtime_owner::{self, runtime};
use crate::wiring::{data, device_wiring, runtime_wiring, settings, settings_wiring};
#[cfg(feature = "test-support")]
use crate::wiring::{guide_window_walkthrough, performance_probe};
use crate::{IOS, Input, ViewMode};
use crate::{library_ui::guide_assign_view, playback::multiview_picker};

#[component]
pub fn App() -> impl IntoElement {
    app_content()
}

#[cfg(feature = "test-support")]
#[derive(Clone, Copy)]
struct NativePlayerJourney;

// Keep the real startup, stores, player and input paths in the GTK journeys.
// Only this root opts out of the unrelated Settings presentation.
#[cfg(feature = "test-support")]
#[component]
pub fn NativePlayerApp() -> impl IntoElement {
    provide_context(NativePlayerJourney);
    app_content()
}

// NSH resolves named slots against the nearest component host.
pub(crate) fn app_content() -> impl IntoElement {
    if desktop::DESKTOP {
        nsh_core::element::desktop::set_quit_mode(nsh_core::desktop::QuitMode::LastWindowClosed);
    }
    host::diagnostics::install();
    startup::mark("rust root");
    host::log_library_base();
    fonts::register();
    let directory = match host::initialize() {
        Ok(directory) => directory,
        Err(error) => {
            log::error!("iptv storage initialization failed: {error}");
            return nsh_core::element::desktop::window()
                .id("main")
                .content(move || {
                    view()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .child(text(i18n::tr("Private app storage is unavailable")))
                        .child(text(i18n::tr(
                            "Check your home directory and file permissions, then reopen Patina.",
                        )))
                })
                .into_element();
        }
    };
    let owner = Rc::new(runtime_owner::new_runtime(directory.clone()));
    let host_owner = owner.host_handle();
    runtime_owner::install_root(Rc::clone(&owner));
    if let Err(error) = owner.lock_storage() {
        let message = error.message();
        return nsh_core::element::desktop::window()
            .id("main")
            .content(move || {
                view()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .child(text(i18n::tr(message)))
            })
            .into_element();
    }
    // The host stop callback can flush this root as soon as it owns storage.
    cleanup(host::register_host_stop(host_owner));
    host::diagnostics::seed_roots(&directory);
    if !owner.restore_is_pending() {
        host::diagnostics::set_panic_dir(&directory);
    }
    // Restore validation can decrypt/migrate SQLite and copied documents. It
    // must finish off the UI thread before settings or the live store open.
    let outcome = signal(None::<Result<(), &'static str>>);
    let (tx, rx) = futures_channel::oneshot::channel();
    let started = host::background("iptv-bootstrap", {
        let activate = owner.restore_activation();
        move || {
            let result = match activate() {
                Ok(()) => Ok(()),
                Err(error) => {
                    log::warn!("iptv backup: {}", error.error);
                    if error.fatal {
                        Err(error.error.message())
                    } else {
                        Ok(())
                    }
                }
            };
            let _ = tx.send(result);
        }
    });
    if started.is_err() {
        outcome.set(Some(Err(i18n::key(
            "The startup task could not be started",
        ))));
    } else {
        // Detach under this root owner; disposing the root cancels the reply
        // task, while recovery itself safely completes on its worker.
        drop(spawn(async move {
            let stopped = Err(i18n::key("The startup task stopped"));
            outcome.set(Some(rx.await.unwrap_or(stopped)));
        }));
    }
    // Keep the splash over the persistent player until the initial screen is ready.
    let startup_pending = signal(true);
    let _splash_timer = set_timeout(Duration::from_secs(5), move || {
        startup_pending.set(false);
    });
    let splash = move || startup_pending.get() && !matches!(outcome.get(), Some(Err(_)));
    effect(move || {
        if !splash() {
            startup::mark("splash hidden");
        }
    });
    let main_ui = signal(None::<nsh_core::prelude::Owner>);
    let main_window = nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            let input = stored(None);
            let root = view().flex_1().test_id("remote-input-root");
            let root = if host::ANDROID {
                root.font_family(fonts::SANS)
            } else {
                root
            };
            input::window(root, input)
                .child(
                    view()
                        .flex_1()
                        .accessibility_elements_hidden(splash)
                        .child(dynamic(move || {
                            let result = outcome.get();
                            // Only the one-shot outcome controls this branch. Reads while building
                            // ReadyApp must not subscribe the branch and recreate its video surface.
                            untracked(move || match result {
                                None => view()
                                    .flex_1()
                                    .items_center()
                                    .justify_center()
                                    .child(text(i18n::tr("Loading…")))
                                    .into_element(),
                                Some(Err(message)) => view()
                                    .flex_1()
                                    .items_center()
                                    .justify_center()
                                    .child(text(i18n::tr("Saved data could not be recovered")))
                                    .child(text(i18n::tr(message)))
                                    .child(text(i18n::tr("Close Patina and try opening it again.")))
                                    .into_element(),
                                Some(Ok(())) => {
                                    ready_app(input, main_ui, startup_pending).into_element()
                                }
                            })
                        })),
                )
                .child(when(splash, startup_view::splash))
        });
    if desktop::DESKTOP {
        // Desktop secondary player windows are sibling top-level scenes under
        // the hidden app host so hiding the main window never hides them (#2307).
        view()
            .flex_1()
            .child(main_window)
            .child(when(
                move || main_ui.get().is_some(),
                move || {
                    let ui = main_ui.get_untracked().expect("main UI owner");
                    player_windows::windows(ui, go_back, install_secondary_window_stores)
                },
            ))
            .into_element()
    } else {
        main_window.into_element()
    }
}

#[derive(Debug, PartialEq)]
enum FirstLibraryStep {
    Wait,
    Guide,
    Playlists,
}

fn first_library_step(channels: bool, activity: &[PlaylistActivity]) -> FirstLibraryStep {
    if channels {
        FirstLibraryStep::Guide
    } else if activity.is_empty()
        || activity.iter().any(|status| {
            matches!(
                status,
                PlaylistActivity::Running(_) | PlaylistActivity::Checking(_)
            )
        })
    {
        FirstLibraryStep::Wait
    } else if activity
        .iter()
        .any(|status| *status != PlaylistActivity::Succeeded)
    {
        // The shown playlist may have failed while another succeeded.
        FirstLibraryStep::Playlists
    } else {
        FirstLibraryStep::Guide
    }
}

/// Constructed once after recovery; all player surfaces belong to this owner.
fn ready_app(
    input: Stored<Option<input::InputScope>>,
    main_ui: Signal<Option<nsh_core::prelude::Owner>>,
    startup_pending: Signal<bool>,
) -> impl IntoElement {
    let diagnostics = host::diagnostics::activate_storage(&data::data_dir());
    settings::load();
    startup::mark("settings loaded");
    // Establish host-report signals before eager feature bindings subscribe.
    let device_bridge = device_wiring::bridge();
    let ui = nsh_core::prelude::Owner::current();
    main_ui.set(Some(ui));
    cleanup(move || {
        main_ui.try_set(None);
    });
    let (stores, main_player) = regular_window_stores(ui, None, 0);
    let crate::stores::window::WindowStores {
        backup,
        cast,
        chrome,
        guide: guide_store,
        player: player_store,
        shared,
        settings: settings_store,
        rate_match,
        pip,
        search,
        updates,
        ..
    } = *stores;
    let controls = crate::wiring::playback_chrome::PlaybackChrome::new(chrome);
    let touch = TouchHook::new(move || crate::shell::input::touched(ui));
    let playback_diagnostics = settings_wiring::bind(ui);
    let desktop_buffer = settings_wiring::bind_player_buffer(ui);
    browse_playback::bind(ui);
    let desktop_refresh = crate::root::rate_match::bind(ui, rate_match);
    crate::root::multiview::bind_picker(ui);
    interruption::bind(ui);
    desktop::bind(ui);
    desktop::menus(ui);
    // Leaving full screen closes the panels and any fullscreen-only search.
    effect(move || {
        if !controls.fullscreen_controls() {
            log::info!("iptv panels hidden: left full screen");
            crate::root::panels::command(ui, crate::root::panels::PanelCommand::Hide);
            search.on_left_fullscreen();
        } else if startup_pending.get_untracked() && main_player.startup_channel().is_some() {
            startup_pending.set(false);
        }
    });
    // A cast firewall prompt still waiting to continue has nothing to send once playback ends.
    effect(move || {
        let facts = crate::root::player::facts(ui);
        if facts.is_some_and(|facts| facts.has_active_playback()) {
            cast.clear_interruption();
        }
        if facts.and_then(|facts| facts.playing_channel()).is_none() {
            cast.pairing_action(crate::stores::cast::PairingAction::PlayingEnded);
        }
    });
    favorites::reset();
    input.replace(Some(input::bind(ui)));
    #[cfg(feature = "test-support")]
    performance_probe::bind(ui);
    runtime_wiring::start(ui, diagnostics, startup_pending, settings_store);
    guide_clock::start(ui);
    updates.bind();
    player::bind(ui);
    player::watch_time::bind(ui);
    data::pages::bind(ui);
    crate::root::play_bar::bind(ui);
    lists::bind(ui);
    multiview::bind(ui);
    pip::bind(ui);
    pip_window::bind_main(pip);
    player_windows::bind(ui);
    bind_back(ui);
    #[cfg(feature = "test-support")]
    guide_window_walkthrough::bind(ui);

    view()
        .flex_1()
        .test_id("main-ui")
        .bg(move || {
            shared
                .theme_facts()
                .with(|theme| rgb(theme.background.window))
        })
        // A moving mouse over full-screen video shows the player panels.
        .on_mouse_move(move |e: &MouseEvent| pointer_moved(ui, e))
        // The mouse's back button goes back as Escape does (`bind_back`).
        .on_mouse_up(move |e: &MouseEvent| {
            if desktop::DESKTOP
                && e.button == Some(nsh_core::MouseButton::Back)
                && !input::swallow_back(ui)
            {
                go_back(ui);
            }
        })
        .on_mouse_enter(move |e: &MouseEvent| {
            if let Some(surface) = crate::root::player::surface(ui) {
                desktop::pointer_entered(surface, e.page_position.x.0, e.page_position.y.0);
            }
        })
        // Which pointer presses the controls: touch or pointer mode.
        .on_touch(move |e: &nsh_core::TouchEvent| {
            // What a press here says shows here (not in a player window).
            if e.phase == nsh_core::TouchPhase::Start {
                toast::set_active(0);
            }
            controls.pointer_down(e)
        })
        // Layers, bottom to top: opaque backdrop, video (multiview's other
        // surfaces while their tiles play), UI, full-screen tap catcher.
        // The picture-in-picture window shows only the video (`pip.rs`).
        .child(host::backup_documents::layer(move |create, open| {
            if let Some((found, restore)) = backup.report_pickers(create, open) {
                if let Some(wizard) = ui.run(WindowSet::lookup).regular(|main| main.wizard) {
                    wizard.set_pickers(found.open, restore);
                }
                if let Some(playlists) = ui.run(WindowSet::lookup).regular(|main| main.playlists) {
                    playlists.set_files(found.open);
                }
                crate::wiring::navigation::set_restore_available(
                    ui,
                    crate::host::HAS_WORKERS && found.open,
                );
            }
        }))
        .child(keyboard::bridge())
        .child(device_bridge)
        .child(panels::backdrop(
            guide_store,
            crate::kit::facts::Kit::new(shared.theme_facts(), chrome.input_facts()),
        ))
        .child(video::layer(
            player_store,
            0,
            playback_diagnostics,
            desktop_refresh,
            desktop_buffer,
        ))
        .children((1..player::SURFACES).map(move |s| {
            when(
                move || multiview::mounted(ui, s) || player_windows::mounted(ui, s),
                move || {
                    video::layer(
                        player_store,
                        s,
                        playback_diagnostics,
                        desktop_refresh,
                        desktop_buffer,
                    )
                },
            )
        }))
        .child(ui_layers(ui, stores, touch))
        // The iPad's picture in picture: the video plays in the system's
        // window only; the app shows where it went.
        .child(when(
            move || pip::beside_app(ui),
            move || {
                pip_placeholder(crate::kit::facts::Kit::new(
                    shared.theme_facts(),
                    chrome.input_facts(),
                ))
            },
        ))
        // A desktop's picture in picture: this window made compact, its
        // controls over the video (the UI above is hidden meanwhile).
        .child(when(
            move || pip::in_window(ui),
            move || {
                view()
                    .test_id("main-pip")
                    .absolute()
                    .inset_0()
                    .child(pip_window::chrome(0, pip, touch))
            },
        ))
}

#[cfg(test)]
pub(crate) use window_test::{
    dispose_main_windows_for_window_test, install_main_for_window_test,
    install_secondary_for_window_test,
};

fn install_secondary_window_stores(
    local: nsh_core::prelude::Owner,
    parent: nsh_core::prelude::Owner,
    surface: usize,
) -> crate::playback::player_windows::InstalledWindow {
    let (stores, _) = regular_window_stores(local, Some(parent), surface);
    let crate::stores::window::WindowStores { chrome, search, .. } = *stores;
    effect(move || {
        if !chrome.fullscreen_controls() {
            search.on_left_fullscreen();
        }
    });
    settings_wiring::bind_window(local);
    crate::root::recordings::bind(local);
    (stores, player_window_layers)
}

fn regular_window_stores(
    ui: nsh_core::prelude::Owner,
    parent: Option<nsh_core::prelude::Owner>,
    surface: usize,
) -> (
    Rc<crate::stores::window::WindowStores>,
    crate::playback::player::Player,
) {
    let shared = if let Some(parent) = parent {
        WindowSet::begin_secondary(ui);
        crate::root::shared::share_from(parent)
    } else {
        crate::root::shared::build_shared_store()
    };
    let chrome = crate::root::chrome::build_chrome_store(ui, shared.settings_facts());
    let tune_store = crate::stores::tune::TuneStore::new(surface);
    let listener = crate::root::window_wiring::player_listener(ui);
    let (player_store, main_player) = match parent {
        Some(parent) => {
            crate::root::player::build_secondary_player_store_with(parent, surface, listener)
        }
        None => crate::root::player::build_player_store_with(listener),
    };
    let guide_store = match parent {
        Some(parent) => crate::root::guide::build_secondary_guide_store(parent, ui),
        None => crate::root::guide::build_guide_store(ui),
    };
    let external_player_store = crate::root::external_player::build_external_player_store();
    let rt = runtime();
    let guide_assign = GuideAssignStore::new(
        LiveGuideAssignPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        LiveKeyboardPort,
    );
    let parental = ParentalStore::new(
        LiveParentalPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        LiveKeyboardPort,
        ParentalHooks {
            on_abort: Some(std::rc::Rc::new(move || {
                crate::playback::external_player::cancel_pending(ui);
            })),
            on_policy_changed: Some(std::rc::Rc::new(move || {
                crate::root::live_tune::enforce(ui);
            })),
            on_settings_changed: Some(std::rc::Rc::new(move || {
                settings_wiring::refresh(ui);
            })),
        },
    );
    let parental = match parent.and_then(|parent| parent.run(WindowSet::lookup).parental()) {
        Some(fallback) => parental.with_fallback(fallback),
        None => parental,
    };
    let vod = VodStore::new(
        surface,
        LiveVodPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        VodHooks {
            request_parental: std::rc::Rc::new(move |target, current, done| {
                parental.request_if(target, current, done);
            }),
            block_parental: std::rc::Rc::new(move |target, blocked| {
                parental.block(target, blocked);
            }),
            enforce_parental: std::rc::Rc::new(move || {
                crate::root::live_tune::enforce(ui);
            }),
            vod_playing_none: std::rc::Rc::new(move || {
                main_player.vod.with_untracked(Option::is_none)
            }),
            vod_playing_item_is: std::rc::Rc::new(move |key| {
                main_player.vod.with_untracked(|p| {
                    p.as_ref()
                        .is_some_and(|(p, _)| p.parent.as_ref().unwrap_or(&p.key) == key)
                })
            }),
            vod_playing_key_is: std::rc::Rc::new(move |key| {
                main_player
                    .vod
                    .with_untracked(|p| p.as_ref().is_some_and(|(p, _)| &p.key == key))
            }),
            vod_playing_ended_is: std::rc::Rc::new(move |key| {
                main_player
                    .vod
                    .with_untracked(|p| p.as_ref().is_some_and(|(p, _)| p.ended && &p.key == key))
            }),
            where_watched: std::rc::Rc::new(move |series| {
                crate::root::vod::where_watched(ui, series)
            }),
            play_vod: std::rc::Rc::new(move |playing, source, full_screen| {
                if ui.is_live() {
                    crate::playback::on_demand::flush(
                        ui,
                        main_player,
                        crate::playback::on_demand::Flush::Checkpoint,
                    );
                    player::play_vod(ui, playing, source, full_screen);
                }
            }),
            stop_playback: std::rc::Rc::new(move || {
                crate::playback::player_keys::stopped(ui);
            }),
            sports_offered: std::rc::Rc::new(move || crate::root::sports::offered(ui)),
            open_sports: std::rc::Rc::new(move || crate::root::sports::open(ui)),
            open_live: std::rc::Rc::new(move || crate::root::sports::live_tv_chosen(ui)),
            open_recordings: std::rc::Rc::new(move || {
                crate::root::recordings::open(ui);
            }),
            open_add_playlist: std::rc::Rc::new(move || {
                crate::root::wizard::open_add(ui);
            }),
            open_playlist_on_demand: std::rc::Rc::new(move |source| {
                if let Some(store) = ui.run(WindowSet::lookup).regular(|main| main.playlists) {
                    store.open_on_demand(source);
                }
            }),
            source_vods: std::rc::Rc::new(move |kind| {
                crate::root::vod::source_vods(ui, shared, kind)
            }),
            navigation_offered: std::rc::Rc::new(move || {
                crate::root::shared::library_version(ui);
                (
                    !lists::live_only(),
                    crate::wiring::capabilities::recordings_library(ui),
                )
            }),
            #[cfg(feature = "mixed-screens")]
            full_page: std::rc::Rc::new(crate::shell::screen_host::full_library),
            #[cfg(not(feature = "mixed-screens"))]
            full_page: std::rc::Rc::new(|_| false),
        },
    );
    let recordings = crate::stores::recordings::RecordingsStore::new(
        crate::shell::ports::recordings::LiveRecordingsPort::new(Rc::clone(&rt), surface),
        LiveTaskPort,
        LiveNoticePort,
        crate::root::recordings::hooks(ui, main_player),
    );
    let surfaces = crate::stores::surfaces::SurfacesStore::new();
    let parent_vod = parent.and_then(|p| p.run(WindowSet::lookup).regular(|main| main.vod));
    let search = crate::stores::search::SearchStore::new(
        player_store.surface(),
        parent
            .and_then(|p| p.run(WindowSet::lookup).search())
            .map(|s| s.registry())
            .unwrap_or_default(),
        crate::shell::ports::search::LiveSearchPort::new(Rc::clone(&rt)).with_vod(
            Rc::new(move || vod.is_open() || parent_vod.is_some_and(|v| v.is_open())),
            Rc::new(move |key: iptv_core::vod::Key| {
                if !matches!(
                    key.kind,
                    iptv_core::vod::Kind::Movie | iptv_core::vod::Kind::Series
                ) {
                    return;
                }
                if vod.is_live() {
                    vod.open(key.kind);
                    vod.select(key);
                }
            }),
        ),
        LiveTaskPort,
        LiveNoticePort,
        LiveKeyboardPort,
        surfaces,
        crate::root::search::hooks(ui),
    );
    let cast = crate::stores::cast::CastStore::new(
        player_store.surface() == 0,
        crate::shell::ports::cast::LiveCastPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        LiveKeyboardPort,
        crate::root::cast::hooks(ui, player_store.facts()),
    );
    let updates = crate::stores::updates::UpdatesStore::new(
        crate::shell::ports::updates::LiveUpdatesPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        crate::root::updates::hooks(ui),
    );
    #[cfg(feature = "mixed-screens")]
    let updates = if crate::mixed::updates_lab_enabled()
        && let Some(main) =
            parent.and_then(|parent| parent.run(WindowSet::lookup).regular(|main| main.updates))
    {
        updates.share_discovery_from(main)
    } else {
        updates
    };
    #[derive(Clone, PartialEq)]
    enum FirstLibrary {
        Device(String),
        Backup,
    }
    let first_library = signal(None::<FirstLibrary>);
    let backup = BackupStore::new(
        LiveBackupPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        BackupHooks {
            on_imported: Rc::new(move || {
                if let Some(wizard) = ui.run(WindowSet::lookup).regular(|main| main.wizard)
                    && wizard.is_open_untracked()
                {
                    first_library.set(Some(FirstLibrary::Backup));
                }
            }),
            request_settings_access: std::rc::Rc::new(move |done| {
                parental.request(iptv_core::parental::Target::settings(), done);
            }),
            on_settings_changed: std::rc::Rc::new(move || {
                settings_wiring::refresh(ui);
            }),
        },
    );
    let organization = OrganizationStore::new(
        LiveOrganizationPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        LiveKeyboardPort,
        crate::root::organization::hooks(ui),
    );
    effect(move || {
        shared.library_version();
        shared.settings_version();
        untracked(|| organization.reload());
    });
    let custom_groups = CustomGroupsStore::new(
        LiveCustomGroupsPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveKeyboardPort,
        CustomGroupsHooks {
            protected_settings_if: std::rc::Rc::new(move |current, done| {
                parental.protected_settings_if(current, done);
            }),
            open_reorder: std::rc::Rc::new(move |source, group| {
                organization.open_mode(
                    source,
                    iptv_library::OrganizationScope::CustomChannels(group),
                    None,
                    iptv_presentation::organization::Mode::Reorder,
                );
            }),
        },
    );
    let guide_inspect = GuideInspectStore::new(
        LiveGuideInspectPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveKeyboardPort,
        GuideInspectHooks {
            add_repair: std::rc::Rc::new(move |channel, target, window| {
                if let Some(repair) = ui.run(WindowSet::lookup).regular(|main| main.guide_repair) {
                    repair.add(channel, target, window);
                }
            }),
            reopen_repair: std::rc::Rc::new(move || {
                if let Some(repair) = ui.run(WindowSet::lookup).regular(|main| main.guide_repair) {
                    repair.reopen();
                }
            }),
            open_repair_history: std::rc::Rc::new(move |source, window| {
                if let Some(repair) = ui.run(WindowSet::lookup).regular(|main| main.guide_repair) {
                    repair.history(source, window);
                }
            }),
        },
    );
    let guide_repair = GuideRepairStore::new(
        LiveGuideRepairPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        GuideRepairHooks {
            protected_settings_if: std::rc::Rc::new(move |current, done| {
                parental.protected_settings_if(current, done);
            }),
            dismiss_inspection_input: std::rc::Rc::new(move || {
                guide_inspect.dismiss_typing();
            }),
            inspection_cancel_token: std::rc::Rc::new(move || guide_inspect.cancel_token()),
        },
    );
    effect(move || {
        let count = guide_repair.pending_repairs();
        untracked(|| guide_inspect.set_pending_repairs(count));
    });
    let epg_sources = EpgSourcesStore::new(
        LiveEpgSourcesPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        LiveKeyboardPort,
        EpgSourcesHooks {
            retire_parental_gate: std::rc::Rc::new(move || parental.retire_gate()),
            protected_settings_if: std::rc::Rc::new(move |current, done| {
                parental.protected_settings_if(current, done);
            }),
            settings_is_open: std::rc::Rc::new(move || crate::root::settings_screen::is_open(ui)),
            open_inspect: std::rc::Rc::new(move |playlist| {
                guide_inspect.open(playlist);
            }),
        },
    );
    let wizard = WizardStore::new(
        LiveWizardPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        LiveKeyboardPort,
        LiveClipboardPort,
        WizardHooks {
            request_settings_access: std::rc::Rc::new(move |done| {
                parental.request(iptv_core::parental::Target::settings(), done);
            }),
            restore_availability: std::rc::Rc::new(move || {
                (backup.picks_files(), backup.offered("general.restore"))
            }),
            request_restore: std::rc::Rc::new(move || {
                backup.request_restore();
            }),
            sports_available: std::rc::Rc::new(move || {
                crate::root::sports::fixture_explore_offered(ui)
            }),
            explore_sports: std::rc::Rc::new(move || crate::root::sports::explore(ui)),
            request_sync: std::rc::Rc::new(move || {
                if let Some(store) = ui.run(WindowSet::lookup).regular(|main| main.device_sync) {
                    store.open_import();
                }
            }),
            on_playlist_added: std::rc::Rc::new(move |browse| {
                if let Some(playlists) = ui.run(WindowSet::lookup).regular(|main| main.playlists) {
                    playlists.close();
                }
                crate::root::settings_screen::close(ui);
                if let Some(kind) = browse
                    && let Some(vod) = ui.run(WindowSet::lookup).regular(|main| main.vod)
                {
                    vod.open(kind);
                }
            }),
            ask_before_leaving: std::rc::Rc::new(move || {
                crate::wiring::navigation::ask_before_leaving(ui)
            }),
        },
    );
    let playlists = PlaylistsStore::new(
        LivePlaylistsPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveKeyboardPort,
        PlaylistsHooks {
            request_settings_access: std::rc::Rc::new(move |done| {
                parental.request(iptv_core::parental::Target::settings(), done);
            }),
            settings_guarded: std::rc::Rc::new(move |done| {
                crate::wiring::navigation::settings_guarded(ui, done);
            }),
            picks_files: std::rc::Rc::new(move || backup.picks_files()),
            wizard_is_open: std::rc::Rc::new(move || wizard.is_open()),
            open_add_wizard: std::rc::Rc::new(move || wizard.open_add()),
            open_custom_groups: std::rc::Rc::new(move |id| custom_groups.open(id)),
            open_epg_sources: std::rc::Rc::new(move |id| epg_sources.open(id)),
            open_organization: std::rc::Rc::new(move |req| match req {
                PlaylistsOrgRequest::ReorderPlaylists(id) => {
                    organization.open_playlist_reorder(Some(id));
                }
                PlaylistsOrgRequest::ReorderGroups(id) => {
                    let list =
                        iptv_presentation::lists::ListId::Group(format!("playlist:{}", id.0));
                    organization.open_group_reorder(id, None, list);
                }
                PlaylistsOrgRequest::SortGroups(id) => {
                    let list =
                        iptv_presentation::lists::ListId::Group(format!("playlist:{}", id.0));
                    organization.open_sort(id, iptv_library::OrganizationScope::Groups, Some(list));
                }
                PlaylistsOrgRequest::Organize { id, groups } => {
                    organization.open(
                        id,
                        if groups {
                            iptv_library::OrganizationScope::Groups
                        } else {
                            iptv_library::OrganizationScope::Channels
                        },
                        None,
                    );
                }
            }),
            open_playlist_order: std::rc::Rc::new(move |id| {
                crate::wiring::navigation::open_playlist_order(ui, id);
            }),
            return_to_browse: std::rc::Rc::new(move || {
                crate::root::chrome::return_to_browse_from_fullscreen(ui, || {});
            }),
        },
    );
    effect(move || {
        shared.library_version();
        shared.settings_version();
        untracked(|| playlists.reload());
    });
    effect(move || {
        let shown = shared.library_shown();
        let all = shared.library_all();
        let activity = shared
            .library_activity()
            .into_iter()
            .map(|(id, act)| (id, map_activity(&act)))
            .collect();
        untracked(|| {
            playlists.sync_library(LibrarySync {
                shown,
                all,
                activity,
            })
        });
    });
    effect(move || {
        shared.library_version();
        untracked(|| custom_groups.reload());
    });
    effect(move || {
        shared.library_version();
        shared.settings_version();
        shared.data_version();
        untracked(|| epg_sources.reload());
    });
    let favorites_editor =
        crate::root::favorites_editor::build_favorites_editor_store(ui, Rc::clone(&rt));
    let media = crate::root::media::build_media_store(ui, player_store.surface(), shared.epoch());
    let multiview = crate::root::multiview::build_multiview_store(ui);
    let panels = crate::root::panels::build_panels_store(shared.epoch());
    let pip = crate::root::pip::build_pip_store(ui, parent.is_none());
    let play_bar = crate::root::play_bar::build_play_bar_store(ui, shared.epoch());
    let player_windows = parent
        .and_then(|p| p.run(WindowSet::lookup).player_windows())
        .unwrap_or_else(crate::root::player_windows::build_player_windows_store);
    let rate_match = crate::root::rate_match::build_rate_match_store(ui, shared.epoch());
    let channels_list = crate::root::channels_list::build_channels_list_store(ui, chrome);
    let chooser = crate::root::chooser::build_chooser_store(ui, Rc::clone(&rt));
    let picker = crate::playback::picker::Picker::new(
        main_player.main(),
        player_store.facts(),
        media,
        chooser,
        shared,
        Rc::new(crate::shell::ports::picker::LivePickerPort(Rc::clone(&rt))),
    );
    let remote_editor = crate::root::remote_editor::build_remote_editor_store(Rc::clone(&rt));
    let settings_store = crate::root::settings_screen::build_settings_store(
        ui,
        Rc::clone(&rt),
        playlists,
        main_player,
    );
    let menu = crate::root::menu::build_menu_store(ui, Rc::clone(&rt), surfaces);
    effect(move || {
        shared.settings_version();
        untracked(|| {
            remote_editor.on_settings_changed();
            updates.on_settings_changed();
        });
    });
    let remote_keys = computed(crate::shell::input::keys_now);
    effect(move || {
        remote_keys.with(|_| ());
        untracked(|| {
            if remote_editor.is_open() {
                remote_editor.close();
            }
        });
    });
    #[cfg(feature = "test-support")]
    if parent.is_none() {
        rt.set_sync_network_for_test(
            std::env::var("IPTV_TEST_SYNC_NETWORK")
                .ok()
                .map(|tag| iptv_sync::nearby::NearbyNetwork::loopback(&tag)),
        );
    }
    let device_sync = DeviceSyncStore::new(
        parent.and_then(|p| p.run(WindowSet::lookup).regular(|m| m.device_sync)),
        Rc::new(LiveDeviceSyncPort::new(Rc::clone(&rt))),
    );
    if parent.is_none() {
        rt.on_sync_status(Rc::new(move |status| {
            if let SyncPhase::Imported {
                device_name,
                counts,
            } = &status.phase
                && counts.playlists > 0
                && wizard.is_open_untracked()
            {
                first_library.set(Some(FirstLibrary::Device(device_name.clone())));
                device_sync.wait_for_channels();
            }
            device_sync.on_runtime_status(status);
        }));
    }
    // A first run is over with its first channels: go and watch. Without any,
    // the playlists say what went wrong.
    let catalog = Rc::clone(&rt);
    effect(move || {
        let Some(origin) = first_library.get() else {
            return;
        };
        shared.data_version();
        let shown = shared.library_shown().is_some() || shared.library_all();
        let channels = shown && catalog.schedule().channel_count() > 0;
        let activity: Vec<_> = shared
            .library_activity()
            .values()
            .map(map_activity)
            .collect();
        let step = first_library_step(channels, &activity);
        if matches!(origin, FirstLibrary::Backup) && !wizard.is_open() {
            first_library.set(None);
            return;
        }
        if step == FirstLibraryStep::Wait
            && (matches!(origin, FirstLibrary::Backup) || device_sync.is_open())
        {
            return;
        }
        untracked(|| {
            first_library.set(None);
            if matches!(origin, FirstLibrary::Device(_)) {
                device_sync.close();
            }
            wizard.close_after_external_import();
            if step == FirstLibraryStep::Playlists {
                playlists.open();
            }
            if let FirstLibrary::Device(device) = origin {
                toast::notify(&trf(
                    "Library imported from {device}",
                    &[("device", (&device).into())],
                ));
            }
        });
    });
    let stores = Rc::new(crate::stores::window::WindowStores {
        backup,
        cast,
        channels_list,
        chooser,
        chrome,
        custom_groups,
        device_sync,
        epg_sources,
        external_player: external_player_store,
        favorites_editor,
        guide: guide_store,
        guide_assign,
        guide_inspect,
        guide_repair,
        media,
        menu,
        multiview,
        organization,
        panels,
        parental,
        picker,
        pip,
        play_bar,
        player: player_store,
        player_windows,
        playlists,
        rate_match,
        recordings,
        remote_editor,
        search,
        settings: settings_store,
        shared,
        surfaces,
        tune: tune_store,
        updates,
        vod,
        wizard,
    });
    #[cfg(test)]
    if parent.is_some() {
        window_test::before_publish(ui);
    }
    WindowSet::Regular(Rc::clone(&stores)).provide(ui);
    bind_window(ui, menu, search);
    #[cfg(feature = "mixed-screens")]
    super::services::media_catalog::watch_library(move || vod.is_open() || search.is_open());
    crate::root::sports::install(ui, parent, Rc::clone(&rt));
    // Sports is for a wide window on every device that can turn (owner,
    // 2026-12-16): ask the host for landscape while the hub is on screen.
    effect(move || crate::wiring::device::request_landscape(crate::root::sports::visible(ui)));
    effect(move || wizard.refresh_sports_availability());
    (stores, main_player)
}

/// The binds every window runs, in one order, right after its store set is
/// provided: they resolve the window's stores and features through it.
/// Leaving full screen stays with each installer: the main window also
/// hides its panels and ends the startup wait in that step.
fn bind_window(
    owner: nsh_core::prelude::Owner,
    menu: crate::stores::menu::MenuStore,
    search: crate::stores::search::SearchStore,
) {
    crate::root::menu::bind(owner, menu);
    crate::root::window_wiring::bind_sports(owner);
    crate::root::panels::bind_offered(owner);
    effect(move || {
        let _ = crate::root::shared::data_version(owner);
        search.on_data_changed();
    });
}

/// What covers the video while the iPad's picture-in-picture window plays
/// it: the window's background and a line saying so.
fn pip_placeholder(kit: crate::kit::facts::Kit) -> View {
    let size = crate::kit::scale::Scale::new();
    view()
        .test_id("pip-placeholder")
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .bg(move || rgb(kit.with_theme(|t| t.background.window)))
        .child(
            text(tr("Picture in picture is already open"))
                .text_size(move || size.text_px(fonts::TITLE))
                .text_color(crate::tint(0xFF_FFFF, crate::theme::TEXT_SECONDARY_ALPHA)),
        )
}

/// Everything over the video: the guide, the full-screen tap catcher,
/// the player panels and every screen and popup. None of it shows in the
/// picture-in-picture window.
pub(crate) fn guide_chrome_pointer_events() -> PointerEvents {
    if crate::root::organization::guide_order_open(Owner::current()) {
        PointerEvents::None
    } else {
        PointerEvents::Auto
    }
}

fn notice_layer(
    ui: nsh_core::prelude::Owner,
    surface: usize,
    menu: crate::stores::menu::MenuStore,
    updates: crate::stores::updates::UpdatesStore,
) -> View {
    let size = crate::kit::scale::Scale::new();

    let placement = move || {
        if updates.overlay_open() || updates.notice_open() || input::InputOwner::game_check(ui) {
            toast::Placement::Top
        } else if crate::kit::scale::tv() && menu.sports_panel().is_some() {
            toast::Placement::BottomBeside(menu_view::panel_width(size))
        } else if !pip::in_window(ui)
            && let Some(height) = crate::root::play_bar::visible_height(ui)
        {
            toast::Placement::BottomAbove(height)
        } else {
            toast::Placement::Bottom
        }
    };
    let allowed = move |sports_watch| {
        let top = crate::wiring::navigation::top_overlay(ui);
        !input::InputOwner::game_check(ui)
            && (top.is_none()
                || (sports_watch
                    && top == Some(Overlay::Sports)
                    && crate::root::sports::watch_notice_allowed(ui)))
    };
    let state = toast::mount(surface);
    let native = || toast::render(state, surface, placement, allowed).into_element();
    #[cfg(feature = "mixed-screens")]
    let line = crate::mixed::toast(surface, state, placement, allowed).unwrap_or_else(native);
    #[cfg(not(feature = "mixed-screens"))]
    let line = native();

    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .accessibility_elements_hidden(move || input::InputOwner::game_check(ui))
        .child(line)
}

fn player_window_layers(
    ui: nsh_core::prelude::Owner,
    stores: Rc<crate::stores::window::WindowStores>,
    touch: TouchHook,
) -> View {
    let notice = notice_layer(ui, stores.player.surface(), stores.menu, stores.updates);
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(when(
            move || !pip::in_window(ui),
            move || ui_layers(ui, Rc::clone(&stores), touch),
        ))
        .child(notice)
}

fn ui_layers(
    ui: nsh_core::prelude::Owner,
    stores: Rc<crate::stores::window::WindowStores>,
    touch: TouchHook,
) -> View {
    let crate::stores::window::WindowStores {
        backup,
        cast,
        channels_list,
        chooser,
        chrome,
        custom_groups,
        device_sync,
        epg_sources,
        favorites_editor,
        guide_assign,
        guide_inspect,
        guide_repair,
        menu,
        multiview,
        organization,
        panels,
        parental,
        play_bar,
        playlists,
        rate_match,
        recordings,
        remote_editor,
        search,
        settings,
        updates,
        vod,
        wizard,
        ..
    } = *stores;
    let kit = crate::root::chrome::kit(ui);
    let bar_bottom = move |pad: f32| {
        crate::root::play_bar::visible_height(ui).map_or(40.0, |height| height + pad)
    };
    let surface = stores.player.surface();
    #[cfg(feature = "mixed-screens")]
    let screens = super::screen_host::ScreenHost::new(surface, kit, touch);
    #[cfg(feature = "test-support")]
    let mount_settings = use_context::<NativePlayerJourney>().is_none();
    #[cfg(not(feature = "test-support"))]
    let mount_settings = true;
    let primary_surface = surface == 0;
    #[cfg(feature = "mixed-screens")]
    let preview_body = crate::mixed::channel_preview_body(surface);
    #[cfg(not(feature = "mixed-screens"))]
    let preview_body = crate::kit::channel_preview::PreviewBody::default();
    #[cfg(feature = "mixed-screens")]
    let panel_actions = move || {
        let identity = computed(move || {
            let stream = ui.run(use_context::<player::Player>)?.main();
            Some((
                stream.health.with(|health| health.session()),
                stream.token.get(),
            ))
        });
        let model = player_panels::pilot::Model::mount(panels, kit, identity, move || {
            input::InputOwner::game_check(ui)
        });
        crate::mixed::player_panel_actions(surface, model, touch)
    };
    #[cfg(not(feature = "mixed-screens"))]
    let panel_actions = move || player_panels::quick_row(panels, kit, touch);
    let shown = move || pip::ui_shown(ui) && !pip::in_window(ui);
    let gesture = touch_zap::Gesture::new();
    view()
        .test_id(if primary_surface {
            "app-ui"
        } else {
            "window-ui"
        })
        .on_touch(move |event: &nsh_core::TouchEvent| gesture.observe(panels, event))
        .absolute()
        .inset_0()
        .accessibility_elements_hidden(move || !shown())
        .opacity(move || if shown() { 1.0_f32 } else { 0.0 })
        .pointer_events(move || {
            if shown() {
                PointerEvents::BoxNone
            } else {
                PointerEvents::None
            }
        })
        .child(when(
            move || primary_surface || !chrome.fullscreen_controls(),
            move || view().absolute().inset_0().child(guide_layer(ui)),
        ))
        .child(dynamic(move || {
            crate::root::sports::store(ui).map(|store| {
                when(
                    move || crate::root::sports::visible(ui),
                    move || {
                        let preview = crate::screens::sports_view::Preview {
                            layout: crate::root::guide::guide_header_now,
                            playing: move || crate::root::player::can_return(ui),
                            label: move || {
                                crate::root::player::playing(ui)
                                    .map(crate::channel_name)
                                    .unwrap_or_default()
                            },
                            fixture: None,
                            #[cfg(feature = "mixed-screens")]
                            target: Some(std::rc::Rc::new(move || {
                                crate::root::player::return_target(ui)
                            })),
                        };
                        let covered = move || Overlay::Sports.accessibility_covered(ui);
                        #[cfg(feature = "mixed-screens")]
                        {
                            crate::screens::sports_view::mixed_layer(
                                crate::mixed::sports_renderers(),
                                move |model| crate::mixed::bind_sports(surface, model, touch),
                                store,
                                kit,
                                touch,
                                preview,
                                covered,
                            )
                        }
                        #[cfg(not(feature = "mixed-screens"))]
                        {
                            crate::screens::sports_view::layer(store, kit, touch, preview, covered)
                        }
                    },
                )
            })
        }))
        .child(
            // Made again when live video turns into a replay or back: only
            // live video has the channel actions (`touch_zap.rs`).
            when(
                move || crate::root::panels::touch_zap_changes_channel(ui),
                move || video_catcher(ui, panels, true, gesture),
            )
            .otherwise(move || video_catcher(ui, panels, false, gesture)),
        )
        .child(
            view()
                .absolute()
                .inset_0()
                .pointer_events(PointerEvents::BoxNone)
                .accessibility_elements_hidden(move || input::InputOwner::game_check(ui))
                .child(touch_zap::layer(panels, kit, preview_body))
                .child({
                    #[cfg(feature = "mixed-screens")]
                    {
                        let status_identity = computed(move || {
                            let stream = ui.run(use_context::<player::Player>)?.stream(surface);
                            Some((
                                stream.health.with(|health| health.session()),
                                stream.token.get(),
                            ))
                        });
                        player_panels::mixed_status(
                            surface,
                            crate::mixed::player_status_renderer(surface),
                            move |model| crate::mixed::bind_player_status(surface, model, touch),
                            panels,
                            kit,
                            touch,
                            status_identity,
                            move || input::InputOwner::game_check(ui),
                            move || cast.interrupted() && !cast.is_busy(),
                            move || bar_bottom(8.0),
                        )
                    }
                    #[cfg(not(feature = "mixed-screens"))]
                    {
                        player_panels::status(
                            panels,
                            kit,
                            touch,
                            move || cast.interrupted() && !cast.is_busy(),
                            move || bar_bottom(8.0),
                        )
                    }
                })
                .child(player_panels::layer(
                    panels,
                    kit,
                    touch,
                    {
                        #[cfg(feature = "mixed-screens")]
                        {
                            crate::mixed::player_info_body(surface)
                        }
                        #[cfg(not(feature = "mixed-screens"))]
                        {
                            player_panels::InfoBody::default()
                        }
                    },
                    panel_actions,
                )),
        )
        .child({
            #[cfg(feature = "mixed-screens")]
            {
                crate::playback::game_check::mixed_layer(
                    crate::mixed::game_check_slot(primary_surface),
                    crate::mixed::bind_game_check,
                    ui,
                    kit,
                    touch,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                crate::playback::game_check::layer(ui, kit, touch)
            }
        })
        .child(multiview_view::layer(
            multiview,
            kit,
            touch,
            {
                #[cfg(feature = "mixed-screens")]
                {
                    crate::mixed::multiview_controls(primary_surface)
                }
                #[cfg(not(feature = "mixed-screens"))]
                {
                    multiview_view::Controls::default()
                }
            },
            move |scale| {
                let native = move || multiview_view::menu_rows(multiview, kit, scale);
                #[cfg(feature = "mixed-screens")]
                if primary_surface {
                    return crate::mixed::multiview_rows(
                        move || multiview_view::mixed_menu::Model::mount(multiview, kit, scale),
                        native,
                    );
                }
                native()
            },
        ))
        .child({
            #[cfg(feature = "mixed-screens")]
            {
                crate::mixed::channels(primary_surface, move || {
                    channels_view::mixed_layer(
                        channels_list,
                        kit,
                        touch,
                        preview_body,
                        crate::mixed::channel_rows(surface),
                    )
                    .into_element()
                })
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                channels_view::layer(channels_list, kit, touch, preview_body)
            }
        })
        .child({
            #[cfg(feature = "mixed-screens")]
            {
                let guide = stores.guide;
                let visible = computed(move || {
                    if !crate::mixed::group_browser::installed(surface) {
                        return false;
                    }
                    if let Some(s) = channels_list.state() {
                        return s.pane == iptv_presentation::channel_list::ListPane::Groups
                            && !channels_list.is_accessibility_hidden();
                    }
                    guide.focus().layout_pane() == iptv_presentation::guide::Pane::Groups
                        && (guide.hooks().mode)() != crate::ViewMode::Fullscreen
                        && !crate::root::sports::visible(ui)
                        && !crate::root::organization::is_open(ui)
                        && !crate::wiring::navigation::any_overlay_open(ui)
                });
                crate::mixed::group_browser::layer(surface, touch, visible, move || {
                    crate::shell::group_browser::Browser::new(guide, channels_list, visible)
                })
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                None::<AnyElement>
            }
        })
        .child({
            let covered = move || Overlay::ChannelPicker.accessibility_covered(ui);
            #[cfg(feature = "mixed-screens")]
            {
                multiview_picker::mixed::layer(
                    crate::mixed::picker_renderers(false),
                    move |model| crate::mixed::bind_channel_picker(surface, model, touch),
                    multiview,
                    kit,
                    touch,
                    covered,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                multiview_picker::layer(multiview, kit, touch, covered)
            }
        })
        .child({
            let covered = move || Overlay::Search.accessibility_covered(ui);
            #[cfg(feature = "mixed-screens")]
            {
                search_view::mixed_layer(
                    crate::mixed::search_renderers(),
                    move |model| crate::mixed::bind_search(surface, model),
                    search,
                    kit,
                    touch,
                    covered,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                search_view::layer(search, kit, touch, covered)
            }
        })
        .child({
            let menu_hidden = move || Overlay::Menu.accessibility_hidden(ui);
            let layer_covered = move || Overlay::Description.accessibility_covered(ui);
            let description_hidden = move || Overlay::Description.accessibility_hidden(ui);
            let description_bottom = move || bar_bottom(8.0);
            #[cfg(feature = "mixed-screens")]
            {
                menu_view::mixed_layer(
                    surface,
                    crate::mixed::menu_renderers(),
                    crate::mixed::bind_menu,
                    crate::mixed::bind_description,
                    menu,
                    kit,
                    touch,
                    menu_hidden,
                    layer_covered,
                    description_hidden,
                    description_bottom,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                menu_view::layer(
                    menu,
                    kit,
                    touch,
                    menu_hidden,
                    layer_covered,
                    description_hidden,
                    description_bottom,
                )
            }
        })
        .child(chooser::layer(
            chooser,
            kit,
            touch,
            chooser::Placement {
                leave: false,
                surface,
            },
            move || bar_bottom(16.0),
            move || Overlay::Chooser.accessibility_hidden(ui),
            move || crate::root::cast::airplay_picker(ui, touch),
        ))
        // Over the popups it opens (choosers, program details), so its
        // buttons stay usable and toggle them.
        .child({
            #[cfg(feature = "mixed-screens")]
            {
                play_bar::mixed_layer(
                    crate::mixed::play_bar_controls(surface),
                    move |model| crate::mixed::bind_play_bar(surface, model),
                    shown,
                    play_bar,
                    kit,
                    touch,
                    move || go_back(ui),
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            play_bar::layer(play_bar, kit, touch, move || go_back(ui))
        })
        .child({
            let covered = move || Overlay::FavoritesEditor.accessibility_hidden(ui);
            #[cfg(feature = "mixed-screens")]
            {
                fav_editor::mixed_layer(
                    crate::mixed::favorites_slots(surface),
                    move |model| crate::mixed::bind_favorites(surface, model),
                    favorites_editor,
                    kit,
                    touch,
                    covered,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                fav_editor::layer(favorites_editor, kit, touch, covered)
            }
        })
        .child(mount_settings.then(|| {
            let covered = move || crate::kit::overlay::Overlay::Settings.accessibility_covered(ui);
            #[cfg(feature = "mixed-screens")]
            {
                settings_route::mixed_settings_layer(surface, covered, settings, kit, touch)
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                settings_view::layer(settings, kit, touch, covered)
            }
        }))
        .child({
            let menu_hidden = move || Overlay::PlaylistMenu.accessibility_hidden(ui);
            let layer_covered = move || Overlay::PlaylistMenu.accessibility_covered(ui);
            let description_hidden = move || Overlay::Description.accessibility_hidden(ui);
            let description_bottom = move || bar_bottom(8.0);
            #[cfg(feature = "mixed-screens")]
            {
                menu_view::mixed_playlist_layer(
                    surface,
                    crate::mixed::menu_renderers(),
                    crate::mixed::bind_playlist_menu,
                    crate::mixed::bind_description,
                    menu,
                    kit,
                    touch,
                    menu_hidden,
                    layer_covered,
                    description_hidden,
                    description_bottom,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                menu_view::playlist_layer(
                    menu,
                    kit,
                    touch,
                    menu_hidden,
                    layer_covered,
                    description_hidden,
                    description_bottom,
                )
            }
        })
        .child({
            let covered = move || Overlay::Vod.accessibility_covered(ui);
            #[cfg(feature = "mixed-screens")]
            {
                screens.vod(vod, covered)
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                vod_view::layer(vod, kit, touch, covered)
            }
        })
        .child({
            let covered = move || Overlay::Recordings.accessibility_covered(ui);
            #[cfg(feature = "mixed-screens")]
            {
                screens.recordings(recordings, covered)
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                recordings_view::layer(recordings, kit, touch, covered)
            }
        })
        .child({
            let covered = move || Overlay::GuideAssign.accessibility_covered(ui);
            #[cfg(feature = "mixed-screens")]
            {
                guide_assign_view::mixed::layer(
                    crate::mixed::picker_renderers(true),
                    move |model| crate::mixed::bind_guide_assign(surface, model, touch),
                    guide_assign,
                    kit,
                    touch,
                    covered,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                guide_assign_view::layer(guide_assign, kit, touch, covered)
            }
        })
        // The playlists screen opens over settings, a guide sources screen
        // over both.
        .child({
            let covered = move || Overlay::Playlists.accessibility_covered(ui);
            #[cfg(feature = "mixed-screens")]
            {
                playlists_view::mixed_layer(
                    crate::mixed::playlists_renderers(),
                    move |model| crate::mixed::bind_playlists(surface, model, touch),
                    covered,
                    playlists,
                    kit,
                    touch,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                playlists_view::layer(playlists, kit, touch, covered)
            }
        })
        .child({
            let covered = move || Overlay::RemoteEditor.accessibility_covered(ui);
            #[cfg(feature = "mixed-screens")]
            {
                remote_editor::mixed_layer(
                    crate::mixed::remote_editor_renderer(),
                    move |model| crate::mixed::bind_remote_editor(surface, model, touch),
                    remote_editor,
                    kit,
                    touch,
                    covered,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                remote_editor::layer(remote_editor, kit, touch, covered)
            }
        })
        .child({
            let covered = move || Overlay::CustomGroups.accessibility_covered(ui);
            #[cfg(feature = "mixed-screens")]
            {
                custom_groups::mixed_layer(
                    crate::mixed::custom_groups_renderer(),
                    move |model| crate::mixed::bind_custom_groups(surface, model, touch),
                    custom_groups,
                    kit,
                    touch,
                    covered,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                custom_groups::layer(custom_groups, kit, touch, covered)
            }
        })
        .child(organization_view::layer(
            organization,
            crate::root::chrome::kit(ui),
            touch,
            move || Overlay::Organization.accessibility_covered(ui),
            move || crate::root::organization::inline_layout(ui),
            #[cfg(feature = "mixed-screens")]
            crate::mixed::organization_slots(surface),
            #[cfg(feature = "mixed-screens")]
            move || crate::mixed::organization_page(surface),
            #[cfg(feature = "mixed-screens")]
            move |model| crate::mixed::bind_organization(surface, model, touch),
        ))
        .child({
            let covered = move || Overlay::GuideSources.accessibility_covered(ui);
            let epg_kit = crate::root::chrome::kit(ui);
            #[cfg(feature = "mixed-screens")]
            {
                epg_sources_view::mixed_layer(
                    crate::mixed::guide_sources_slots(surface),
                    move |model| crate::mixed::bind_guide_sources(surface, model, touch),
                    epg_sources,
                    epg_kit,
                    touch,
                    covered,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                epg_sources_view::layer(epg_sources, epg_kit, touch, covered)
            }
        })
        .child({
            let covered = move || Overlay::GuideInspection.accessibility_covered(ui);
            #[cfg(feature = "mixed-screens")]
            {
                guide_inspect_view::mixed_layer(
                    crate::mixed::guide_inspect_renderer(),
                    move |model| crate::mixed::bind_guide_inspect(surface, model, touch),
                    guide_inspect,
                    kit,
                    touch,
                    covered,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                guide_inspect_view::layer(guide_inspect, kit, touch, covered)
            }
        })
        .child({
            let covered = move || Overlay::GuideRepair.accessibility_covered(ui);
            #[cfg(feature = "mixed-screens")]
            {
                guide_repair_view::mixed_layer(
                    crate::mixed::guide_repair_renderer(),
                    move |model| crate::mixed::bind_guide_repair(surface, model, touch),
                    covered,
                    guide_repair,
                    kit,
                    touch,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                guide_repair_view::layer(guide_repair, kit, touch, covered)
            }
        })
        .child({
            let covered = move || Overlay::Wizard.accessibility_covered(ui);
            let away_in_sports = move || crate::root::sports::exploring(ui);
            #[cfg(feature = "mixed-screens")]
            {
                wizard_view::mixed_layer(
                    crate::mixed::wizard_renderer(),
                    move |model| crate::mixed::bind_wizard(surface, model, touch),
                    wizard,
                    kit,
                    touch,
                    covered,
                    away_in_sports,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                wizard_view::layer(wizard, kit, touch, covered, away_in_sports)
            }
        })
        .child({
            let covered = move || Overlay::RestoreReview.accessibility_covered(ui);
            #[cfg(feature = "mixed-screens")]
            {
                backup::mixed_layer(
                    crate::mixed::backup_renderer(),
                    move |model| crate::mixed::bind_backup(surface, model, touch),
                    covered,
                    backup,
                    kit,
                    touch,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                backup::layer(backup, kit, touch, covered)
            }
        })
        .child({
            let covered = move || Overlay::DeviceSync.accessibility_covered(ui);
            #[cfg(feature = "mixed-screens")]
            {
                crate::library_ui::device_sync::mixed_layer(
                    crate::mixed::device_sync_slot(surface),
                    move |model| crate::mixed::bind_device_sync(surface, model, touch),
                    covered,
                    device_sync,
                    kit,
                    touch,
                )
            }
            #[cfg(not(feature = "mixed-screens"))]
            {
                crate::library_ui::device_sync::layer(device_sync, kit, touch, covered)
            }
        })
        .child(crate::screens::updates_view::layer(
            updates,
            kit,
            touch,
            move || Overlay::AppUpdate.accessibility_covered(ui),
            #[cfg(feature = "mixed-screens")]
            crate::mixed::updates_slot(surface),
        ))
        .child(cast_pairing::layer(cast, kit, touch, move || {
            Overlay::CastPairing.accessibility_hidden(ui)
        }))
        .child(parental_view::layer(parental, kit, touch, move || {
            Overlay::Parental.accessibility_covered(ui)
        }))
        .child(startup_recovery_view::store_failure_layer(
            chrome, kit, touch,
        ))
        .child(desktop::quit_confirm_view::layer(chrome, kit, touch))
        // Frame-rate matching's notice and its trial prompt, under the
        // question before leaving (`Overlay::ALL`'s order).
        .child({
            use crate::playback::rate_match;
            let messages = rate_match::Messages::new(rate_match);
            #[cfg(feature = "mixed-screens")]
            let (warning, trial) = if primary_surface {
                crate::mixed::rate_match(
                    messages,
                    kit,
                    touch,
                    computed(move || {
                        shown() && !Overlay::KeepPictureMode.accessibility_covered(ui)
                    }),
                )
            } else {
                (None, None)
            };
            #[cfg(not(feature = "mixed-screens"))]
            let (warning, trial): (Option<AnyElement>, Option<AnyElement>) = (None, None);
            rate_match::layer(
                warning.unwrap_or_else(|| messages.native_warning().into_element()),
                trial.unwrap_or_else(|| messages.native_trial(kit, touch).into_element()),
            )
        })
        // The question before leaving, over every screen it can be asked
        // from (the first run's welcome screen too); mounted only while it
        // is asked.
        .child(nsh_core::prelude::when(
            move || chooser.is_open(true),
            move || {
                chooser::layer(
                    chooser,
                    kit,
                    touch,
                    chooser::Placement {
                        leave: true,
                        surface,
                    },
                    move || bar_bottom(16.0),
                    move || Overlay::Leave.accessibility_hidden(ui),
                    view,
                )
            },
        ))
        .child(primary_surface.then(|| notice_layer(ui, surface, menu, updates)))
        .child(exit_confirmation::layer(chrome))
}

/// The guide: header with the preview, rail, groups and channel rows. It
/// is clear where the video shows through (the preview) and hidden in full
/// screen. Every window's guide is this, over its own player.
pub(crate) fn guide_layer(ui: nsh_core::prelude::Owner) -> View {
    let stores = WindowSet::of(ui).expect("window stores provided before guide_layer");
    #[cfg(feature = "mixed-screens")]
    let guide_surface = match &stores {
        WindowSet::Regular(stores) => Some(stores.player.surface()),
        #[cfg(test)]
        WindowSet::Secondary(_) => None,
    };
    #[cfg(feature = "mixed-screens")]
    let primary_surface = guide_surface == Some(0);
    #[cfg(feature = "mixed-screens")]
    let ruler_binding = {
        let mut binding = header::model::RulerBinding::new();
        binding.independent_order = Some(computed(move || {
            guide_surface.is_some_and(crate::mixed::organization_page)
        }));
        binding
    };
    let inline_drag = move || {
        #[cfg(feature = "mixed-screens")]
        if ruler_binding.independent_order.is_some_and(|own| own.get()) {
            return false;
        }
        crate::root::organization::guide_order_accessible(ui)
    };
    let (guide_store, shared, chrome) = match stores {
        WindowSet::Regular(stores) => (stores.guide, stores.shared, stores.chrome),
        #[cfg(test)]
        WindowSet::Secondary(stores) => (stores.guide, stores.shared, stores.chrome),
    };
    let kit = crate::kit::facts::Kit::new(shared.theme_facts(), chrome.input_facts());
    let touch = TouchHook::new(move || crate::shell::input::touched(ui));
    let rows = element_ref();
    let groups = element_ref();
    // The focused channel's row and the selected group stay in view.
    let channel = computed(move || crate::root::guide::focus_channel(ui));
    let group = computed(move || crate::root::guide::focus(ui).group);
    let shown = computed(move || lists::columns_shown(ui));
    // Keys scroll only when the focus comes within EDGE rows of the
    // viewport's edge (touch scrolls on its own).
    const EDGE: usize = 2;
    effect(move || {
        let ch = channel.get();
        if !crate::root::chrome::keys_shown(ui) {
            return;
        }
        let Some((first, last)) = crate::root::guide::visible_rows_untracked(ui) else {
            return;
        };
        if ch < first + EDGE {
            rows.scroll_to_index(
                ch.saturating_sub(EDGE) as u32,
                percentage(0.0),
                px(0.0),
                false,
            );
        } else if ch + EDGE > last {
            let len = crate::root::guide::list_rc_untracked(ui).len();
            let target = (ch + EDGE).min(len.saturating_sub(1));
            rows.scroll_to_index(target as u32, percentage(1.0), px(0.0), false);
        }
    });
    // The groups column shows the selected group when it opens or moves.
    effect(move || {
        if shown.get()
            && let Some(position) = lists::visible_entries(ui).position(group.get())
        {
            groups.scroll_to_index(position as u32, percentage(0.5), px(0.0), false);
        }
    });
    let hidden = move || {
        crate::root::chrome::mode(ui) == ViewMode::Fullscreen || crate::root::sports::visible(ui)
    };
    #[cfg(feature = "mixed-screens")]
    let (guide_header, guide_chrome) = {
        let covered = move || {
            crate::wiring::navigation::any_overlay_open(ui)
                || crate::root::organization::is_open(ui)
        };
        if let Some(surface) = guide_surface {
            super::services::bind_media_catalog(surface, ui, move || !hidden() && !covered());
        }
        if let Some(surface) = guide_surface {
            super::services::catalog::bind(
                surface,
                ui,
                guide_store,
                computed(move || {
                    crate::mixed::custom_surface("channel-catalog")
                        && !hidden()
                        && !covered()
                        && (!shown.get() || crate::mixed::destination_open(surface).is_some())
                        && guide_store.facts().game_guide.is_none()
                }),
            );
        }
        if let Some((surface, renderers)) = guide_surface
            .and_then(|surface| crate::mixed::guide_renderers(surface).map(|r| (surface, r)))
        {
            let (header, lease) = header::mixed_header(
                renderers.header,
                move |model| crate::mixed::bind_guide_header(surface, model, touch),
                ruler_binding,
                hidden,
                covered,
                guide_store,
                kit,
                touch,
            );
            (header, Some((renderers.ruler, renderers.empty, lease)))
        } else {
            (header::header(guide_store, kit, touch).into_element(), None)
        }
    };
    #[cfg(not(feature = "mixed-screens"))]
    let guide_header = header::header(guide_store, kit, touch);
    // A layout for the whole screen lies under the native header, columns and
    // grid. The header and the grid stay mounted for keys and scrolling, unseen
    // and out of reach. The rail and groups open over the layout: they have no
    // width until asked for.
    #[cfg(feature = "mixed-screens")]
    let full_slot = ruler_binding.lineup_slot();
    #[cfg(feature = "mixed-screens")]
    let full = computed(move || full_slot.is_some_and(|slot| slot.full.get()));
    // A backdrop layout opens on the lineup. Track entry, not the focus
    // itself, so explicitly opening a column still leaves it interactive.
    #[cfg(feature = "mixed-screens")]
    {
        // Reconcile both navigation modes once per ownership change.
        // A withdrawn renderer must never consume the next Back.
        let owner = computed(move || {
            (
                full.get(),
                full.get() && crate::mixed::custom_surface("guide-shelf"),
            )
        });
        effect(move || {
            let (active, shelf) = owner.get();
            // The player takes the layout off the screen. A television's Back from it
            // returns to the page the viewer came from.
            let kept = !active && crate::mixed::custom_surface("guide-controls");
            if (!active && !kept) || shelf {
                guide_store.command(crate::stores::guide::GuideCommand::Full(
                    crate::stores::guide::FullStep::Timeline(false),
                ));
            }
            guide_store.command(crate::stores::guide::GuideCommand::Shelf(
                shelf.then_some(crate::stores::guide::Shelf::Home),
            ));
            guide_store.command(crate::stores::guide::GuideCommand::Full(
                crate::stores::guide::FullStep::Leave,
            ));
        });
        let shown = computed(move || {
            full.get()
                && crate::wiring::navigation::guide_backdrop()
                && !hidden()
                && !crate::wiring::navigation::any_overlay_open(ui)
        });
        let entry = computed(move || {
            let loaded = (guide_store.hooks().catalog)().channel_count() > 0;
            crate::guide::remote::Entry {
                group: (shown.get() && loaded).then(|| guide_store.list_entry()),
                listed: guide_store.list_len() > 0,
            }
        });
        let last = stored(crate::guide::remote::Entry::default());
        effect(move || {
            let now = entry.get();
            if now.follows(
                last.replace(now),
                crate::wiring::navigation::guide_controls(),
            ) {
                guide_store
                    .command(crate::stores::guide::GuideCommand::CloseColumns { clear_hint: true });
            }
        });
    }
    #[cfg(feature = "mixed-screens")]
    let set_aside = move |native: View| {
        native
            // Preserve native scroll measurements while keeping descendant hit
            // targets outside the window, even on accessibility-driven presses.
            .left(move || percentage(if full.get() { 1.0 } else { 0.0 }))
            .opacity(move || if full.get() { 0.0_f32 } else { 1.0 })
            .accessibility_elements_hidden(move || full.get())
            .pointer_events(move || {
                if full.get() {
                    PointerEvents::None
                } else {
                    PointerEvents::Auto
                }
            })
    };
    #[cfg(feature = "mixed-screens")]
    let guide_header = set_aside(view().child(guide_header)).max_h(move || {
        px(if full.get() {
            0.0
        } else {
            crate::kit::viewport::size().height.0
        })
    });
    let browse = view().flex_1().flex_row();
    #[cfg(feature = "mixed-screens")]
    let browse = browse.pointer_events(move || {
        if full.get() {
            PointerEvents::BoxNone
        } else {
            PointerEvents::Auto
        }
    });
    // Keep the column bindings mounted. Only an open drawer shades the guide.
    #[cfg(feature = "mixed-screens")]
    let browse = browse.child(when(
        move || {
            full.get()
                && crate::wiring::navigation::guide_backdrop()
                && (rail::width(guide_store) > 0.0
                    || (panels::groups_width(guide_store) > 0.0
                        && !guide_surface.is_some_and(crate::mixed::group_browser::installed)))
        },
        move || {
            view()
                .absolute()
                .inset_0()
                .bg(rgba(0x030409bd))
                .accessibility_elements_hidden(true)
                .on_press(move || {
                    guide_store.command(crate::stores::guide::GuideCommand::CloseColumns {
                        clear_hint: true,
                    })
                })
                .child(
                    view()
                        .h_full()
                        .w(move || px(rail::width(guide_store) + panels::groups_width(guide_store)))
                        .bg(rgb(0x101117)),
                )
        },
    ));
    let guide_ui = view()
        .test_id("guide-ui")
        .flex_1()
        .accessibility_elements_hidden(move || {
            hidden() || (crate::wiring::navigation::any_overlay_open(ui) && !inline_drag())
        })
        .opacity(move || if hidden() { 0.0_f32 } else { 1.0 })
        .pointer_events(move || {
            if hidden()
                || (crate::root::organization::is_open(ui)
                    && !(inline_drag() && crate::drag_editing()))
            {
                PointerEvents::None
            } else {
                PointerEvents::Auto
            }
        });
    #[cfg(feature = "mixed-screens")]
    let guide_ui = guide_ui.child(when(
        move || full.get(),
        move || {
            view()
                .test_id("guide-full-layer")
                .absolute()
                .inset_0()
                .overflow_hidden()
                .pointer_events(move || (guide_store.hooks().guide_chrome_pointer_events)())
                .children(full_slot.map(|slot| slot.view()))
        },
    ));
    guide_ui.child(guide_header).child(
        browse
            .child({
                #[cfg(feature = "mixed-screens")]
                if let Some((surface, slot)) = guide_surface
                    .and_then(|surface| crate::mixed::rail_slot(surface).map(|s| (surface, s)))
                {
                    rail::mixed_column(
                        guide_store,
                        kit,
                        touch,
                        slot,
                        move || !hidden() && !crate::wiring::navigation::any_overlay_open(ui),
                        move || full.get(),
                        move |model| crate::mixed::bind_rail(surface, model, touch),
                    )
                    .into_element()
                } else {
                    rail::column(guide_store, kit, touch).into_element()
                }
                #[cfg(not(feature = "mixed-screens"))]
                rail::column(guide_store, kit, touch)
            })
            .child(
                when(
                    move || crate::root::organization::group_column_order_open(ui),
                    move || view().w(move || px(panels::groups_width(guide_store))),
                )
                .otherwise(move || {
                    let native = move || {
                        panels::group_column(
                            guide_store,
                            kit,
                            touch,
                            groups,
                            #[cfg(feature = "mixed-screens")]
                            guide_surface.and_then(crate::mixed::group_row_renderer),
                        )
                    };
                    #[cfg(feature = "mixed-screens")]
                    return when(
                        move || !guide_surface.is_some_and(crate::mixed::group_browser::installed),
                        native,
                    )
                    .into_element();
                    #[cfg(not(feature = "mixed-screens"))]
                    native().into_element()
                }),
            )
            .child({
                #[cfg(feature = "mixed-screens")]
                {
                    let (ruler, empty, lease) = guide_chrome
                        .map_or((None, None, None), |(r, e, lease)| {
                            (Some(r), Some(e), Some(lease))
                        });
                    let has_ruler =
                        computed(move || ruler.is_some_and(|prop| prop.get().is_some()));
                    let has_empty =
                        computed(move || empty.is_some_and(|prop| prop.get().is_some()));
                    let missing_banner = guide_surface.and_then(|surface| {
                        crate::mixed::missing_favorites_renderer().map(|renderer| {
                            grid::missing_favorites::BannerHost {
                                renderer,
                                surface,
                                bind: crate::mixed::bind_missing_favorites,
                                covered: computed(move || {
                                    hidden()
                                        || crate::wiring::navigation::any_overlay_open(ui)
                                        || crate::root::organization::is_open(ui)
                                }),
                            }
                        })
                    });
                    let size = crate::kit::scale::Scale::new();
                    let render = move || {
                        grid::mixed_guide(
                            has_ruler,
                            has_empty,
                            lease.is_some().then_some(ruler_binding),
                            missing_banner,
                            guide_store,
                            kit,
                            touch,
                            rows,
                        )
                        .into_element()
                    };
                    let grid_host = crate::mixed::guide(primary_surface, render);
                    let grid_area = if let Some((ruler, empty, lease)) =
                        ruler.zip(empty).zip(lease).map(|((r, e), l)| (r, e, l))
                    {
                        view()
                            .flex_1()
                            .child(grid_host)
                            .child(when(
                                move || ruler.get().is_some(),
                                move || {
                                    view()
                                        .test_id("guide-ruler-layer")
                                        .absolute()
                                        .top(px(0.0))
                                        .left(px(0.0))
                                        .w(move || px(grid::channel_width()))
                                        .h(move || {
                                            px(size.whole(crate::kit::guide_appearance::RULER_H))
                                        })
                                        .accessibility_elements_hidden(move || {
                                            (guide_store.hooks().guide_order_open)()
                                        })
                                        .pointer_events(move || {
                                            (guide_store.hooks().guide_chrome_pointer_events)()
                                        })
                                        .flex_row()
                                        .items_center()
                                        .px(move || size.px(16.0))
                                        .child(dynamic(move || {
                                            let render = ruler.get()?;
                                            let surface = lease.get()?;
                                            Some(
                                                render
                                                    .render(surface.key(), surface)
                                                    .flex_1()
                                                    .h_full()
                                                    .min_w(px(0.0)),
                                            )
                                        }))
                                },
                            ))
                            .child(when(
                                move || empty.get().is_some(),
                                move || {
                                    view()
                                        .test_id("guide-empty-layer")
                                        .absolute()
                                        .top(move || {
                                            px(size.whole(crate::kit::guide_appearance::RULER_H)
                                                + crate::kit::guide_appearance::SEPARATOR_H)
                                        })
                                        .bottom(px(0.0))
                                        .left(px(0.0))
                                        .right(px(0.0))
                                        .accessibility_elements_hidden(move || {
                                            (guide_store.hooks().guide_order_open)()
                                        })
                                        .pointer_events(PointerEvents::BoxNone)
                                        .child(dynamic(move || {
                                            if guide_store.list_len() != 0
                                                || guide_store.facts().game_guide.is_some()
                                            {
                                                return None;
                                            }
                                            let render = empty.get()?;
                                            let surface = lease.get()?;
                                            Some(
                                                render
                                                    .render(surface.key(), surface)
                                                    .absolute()
                                                    .inset_0()
                                                    .pointer_events(PointerEvents::BoxNone),
                                            )
                                        }))
                                },
                            ))
                            .into_element()
                    } else {
                        grid_host
                    };
                    set_aside(view().flex_1().child(grid_area))
                }
                #[cfg(not(feature = "mixed-screens"))]
                {
                    grid::guide(guide_store, kit, touch, rows).into_element()
                }
            }),
    )
}

/// Full screen: a tap toggles the play bar (the panels where there is no
/// pointer); over live video a vertical swipe and the accessibility
/// actions change channel (`touch_zap.rs`). It lies above the video, which
/// it never wraps.
fn video_catcher(
    ui: nsh_core::prelude::Owner,
    panels: crate::stores::panels::PanelsStore,
    live: bool,
    gesture: touch_zap::Gesture,
) -> View {
    let fullscreen = move || crate::root::chrome::mode(ui) == ViewMode::Fullscreen;
    let swiped = gesture.swiped;
    let catcher = view()
        .test_id("video")
        .accessibility_elements_hidden(move || {
            !fullscreen() || input::InputOwner::covers_video(ui, |_| true) || multiview::is_open(ui)
        })
        .absolute()
        .inset_0()
        .pointer_events(move || {
            if fullscreen() {
                PointerEvents::Auto
            } else {
                PointerEvents::None
            }
        })
        .label(move || tr("Video"))
        .on_press(move |e: &PressEvent| {
            // The finger swiped (`touch_zap.rs`): its lift is no tap. Only
            // a pointer's press is the swipe's (a keyboard's or a screen
            // reader's has no clicks), and only the first one after it.
            if e.clicks != 0 && swiped.with(std::mem::take) {
                return;
            }
            crate::shell::input::touched(ui);
            toggle_panels(ui);
            // A double click on the desktop: window full screen (the
            // first click's panels go again).
            if e.clicks == 2 && desktop::DESKTOP {
                if crate::root::player::surface(ui) == Some(0) {
                    desktop::toggle_fullscreen();
                } else {
                    let window = nsh_core::element::desktop::current_window();
                    use nsh_core::desktop::WindowMode;
                    window.set_mode(
                        if window
                            .state()
                            .is_some_and(|s| s.mode == WindowMode::FullScreen)
                        {
                            WindowMode::Normal
                        } else {
                            WindowMode::FullScreen
                        },
                    );
                }
            }
        });
    if !live {
        return catcher;
    }
    touch_zap::watch(catcher, panels, gesture)
        .accessibility_actions(touch_zap::actions())
        .on_accessibility_action(move |action: &str| crate::root::panels::touch_zap_act(ui, action))
}

/// A tap on full-screen video: the play bar on a device with a pointer,
/// else the card and its buttons; beside multiview's tiles, its pointer
/// chrome (the tiles take their own taps).
pub(crate) fn toggle_panels(ui: nsh_core::prelude::Owner) {
    // A screen of its own covers the video: a tap that fell through its
    // background is not one on the picture.
    if untracked(|| input::InputOwner::covers_video(ui, Overlay::covers_video)) {
        return;
    }
    // An iPad's tap on the video beside the channel list closes it.
    if IOS && crate::root::channels_list::close_if_open(ui) {
        return;
    }
    if untracked(|| multiview::is_open(ui)) {
        // Beside the tiles: the menu closes first.
        if multiview::dismiss(ui) {
            return;
        }
        if play_bar::pointer_available() {
            crate::root::play_bar::tapped(ui);
        }
        return;
    }
    if play_bar::pointer_available() {
        crate::root::play_bar::tapped(ui);
        return;
    }
    if crate::root::panels::shown(ui) == iptv_presentation::panels::Shown::Hidden {
        crate::root::panels::command(ui, crate::root::panels::PanelCommand::ShowCard);
    } else {
        log::info!("iptv panels hidden by a tap");
        crate::root::panels::command(ui, crate::root::panels::PanelCommand::Hide);
    }
}

/// The mouse moved: over full-screen video with nothing open above the
/// panels, it shows the play bar (multiview's pointer chrome over its
/// grid) and keeps it while it moves.
pub(crate) fn pointer_moved(ui: nsh_core::prelude::Owner, e: &MouseEvent) {
    let Some(surface) = crate::root::player::surface(ui) else {
        return;
    };
    let open = untracked(|| {
        crate::wiring::navigation::overlay_open(ui, Overlay::keeps_pointer_from_play_bar)
    });
    let (x, y) = (e.page_position.x.0, e.page_position.y.0);
    // Anywhere else (the guide, lists, Recordings), a mouse that really
    // moved after keys switches to Pointer, so the ⋯ controls show: no
    // focus moves and no playback is scheduled or canceled.
    if desktop::pointer_traveled(surface, x, y) {
        crate::root::chrome::apply(ui, crate::root::chrome::ChromeCommand::PointerInput);
    }
    // The compact window's own controls follow the pointer there
    // (`pip_window.rs`); the play bar stays as it was under them.
    if crate::root::chrome::mode_untracked(ui) != ViewMode::Fullscreen
        || open
        || untracked(|| pip::in_window(ui))
        || !desktop::pointer_moved(x, y, crate::root::shared::now_ms(ui))
    {
        return;
    }
    if crate::root::chrome::input_untracked(ui) != Input::Pointer {
        crate::root::chrome::apply(
            ui,
            crate::root::chrome::ChromeCommand::SetLastPress(Input::Pointer),
        );
        crate::shell::input::touched(ui);
    }
    crate::root::play_bar::pointer_moved(ui);
}

/// Consume only actions owned by unavailable Settings controls.
pub(crate) fn intercept_unavailable_settings(ui: Owner, action: iptv_nav::Action) -> bool {
    #[cfg(feature = "mixed-screens")]
    {
        ui.run(crate::stores::window::WindowSet::lookup)
            .regular(|main| {
                settings_route::intercept_unavailable(
                    main.player.surface(),
                    cfg!(patina_embedded_ui),
                    &main.settings,
                    action,
                )
            })
            .unwrap_or(false)
    }
    #[cfg(not(feature = "mixed-screens"))]
    {
        let _ = (ui, action);
        false
    }
}

#[cfg(feature = "mixed-screens")]
pub(crate) mod settings_route;

#[cfg(test)]
mod window_test {
    use super::*;

    #[test]
    fn first_library_waits_for_refresh_and_exposes_failures_without_channels() {
        use PlaylistActivity::{Failed, Running, Succeeded};
        use iptv_presentation::wizard::{FailureKind, ImportFailure};
        let failed = Failed(ImportFailure::new(FailureKind::Network));
        assert_eq!(first_library_step(false, &[]), FirstLibraryStep::Wait);
        assert_eq!(
            first_library_step(false, &[failed, Running(None)]),
            FirstLibraryStep::Wait
        );
        assert_eq!(
            first_library_step(false, &[failed, Succeeded]),
            FirstLibraryStep::Playlists
        );
        assert_eq!(
            first_library_step(true, &[failed, Running(None)]),
            FirstLibraryStep::Guide
        );
    }

    #[derive(Clone)]
    struct SecondaryConstructionProbe(Rc<dyn Fn(Owner)>);

    thread_local! {
        /// The main windows this thread's test installed, so the test's
        /// one-main-window lock can dispose them however the test ends.
        static MAIN_WINDOWS: std::cell::RefCell<Vec<Owner>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    pub(crate) fn install_main_for_window_test() {
        MAIN_WINDOWS.with(|windows| windows.borrow_mut().push(Owner::current()));
        let _ = ready_app(stored(None), signal(None), signal(false));
    }

    /// Disposes the main windows this thread installed and has not disposed
    /// (a failed test leaves them): each holds the process-wide diagnostics
    /// storage for its data directory until its owner is disposed.
    pub(crate) fn dispose_main_windows_for_window_test() {
        for window in MAIN_WINDOWS
            .with(|windows| windows.take())
            .into_iter()
            .rev()
        {
            if window.is_live() {
                window.dispose();
            }
        }
    }

    pub(crate) fn install_secondary_for_window_test(
        local: Owner,
        parent: Owner,
        surface: usize,
        probe: impl Fn(Owner) + 'static,
    ) {
        local.run(|| provide_context(SecondaryConstructionProbe(Rc::new(probe))));
        install_secondary_window_stores(local, parent, surface);
    }

    pub(super) fn before_publish(local: Owner) {
        if let Some(SecondaryConstructionProbe(probe)) =
            local.run(use_context::<SecondaryConstructionProbe>)
        {
            probe(local);
        }
    }
}
