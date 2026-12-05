//! Root NSH application component, persistent video layer, and top-level UI
//! layer stack.

use std::rc::Rc;
use std::time::Duration;

use nsh_core::prelude::*;

use crate::guide::{fav_editor, favorites, grid, guide_clock, header, lists, panels, rail};
use crate::host;
use crate::kit::facts::TouchHook;
use crate::kit::i18n::{self, tr};
use crate::kit::{fonts, keyboard, overlay::Overlay, startup, toast};
use crate::library_ui::{
    backup, custom_groups, epg_sources_view, guide_assign_view, guide_inspect_view,
    guide_repair_view, organization_view, playlists_view, wizard_view,
};
use crate::playback::{
    browse_playback, interruption, multiview, multiview_picker, multiview_view, pip, pip_window,
    play_bar, player, player_panels, player_windows, touch_zap, video,
};
use crate::root::live_tune::LiveTuneEpoch;
use crate::screens::{
    cast_pairing, channels_view, parental_view, recordings_view, search_view, settings_view,
    vod_view,
};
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
use crate::stores::epg_sources::{EpgSourcesHooks, EpgSourcesStore};
use crate::stores::guide_assign::GuideAssignStore;
use crate::stores::guide_inspect::{GuideInspectHooks, GuideInspectStore};
use crate::stores::guide_repair::{GuideRepairHooks, GuideRepairStore};
use crate::stores::organization::OrganizationStore;
use crate::stores::parental::{ParentalHooks, ParentalStore};
use crate::stores::playlists::{LibrarySync, PlaylistsHooks, PlaylistsOrgRequest, PlaylistsStore};
use crate::stores::vod::{VodHooks, VodStore};
use crate::stores::window::WindowStores;
use crate::stores::wizard::{WizardHooks, WizardStore};
use crate::wiring::runtime_owner::{self, runtime};
use crate::wiring::{data, device_wiring, runtime_wiring, settings, settings_wiring};
#[cfg(feature = "test-support")]
use crate::wiring::{guide_window_walkthrough, performance_probe};
use crate::{IOS, Input, ViewMode};

#[component]
pub fn App() -> impl IntoElement {
    host::diagnostics::install();
    startup::mark("rust root");
    host::log_library_base();
    fonts::register();
    let directory = match host::initialize() {
        Ok(directory) => directory,
        Err(error) => {
            log::error!("iptv storage initialization failed: {error}");
            return view()
                .flex_1()
                .items_center()
                .justify_center()
                .child(text(i18n::tr("Private app storage is unavailable")))
                .child(text(i18n::tr(
                    "Check your home directory and file permissions, then reopen Patina.",
                )));
        }
    };
    let owner = Rc::new(runtime_owner::new_runtime(directory.clone()));
    let host_owner = owner.host_handle();
    runtime_owner::install_root(owner);
    if let Err(error) = runtime().lock_storage() {
        let message = error.message();
        return view()
            .flex_1()
            .items_center()
            .justify_center()
            .child(text(i18n::tr(message)));
    }
    // The host stop callback can flush this root as soon as it owns storage.
    cleanup(host::register_host_stop(host_owner));
    host::diagnostics::seed_roots(&directory);
    if !runtime().restore_is_pending() {
        host::diagnostics::set_panic_dir(&directory);
    }
    // Restore validation can decrypt/migrate SQLite and copied documents. It
    // must finish off the UI thread before settings or the live store open.
    let outcome = signal(None::<Result<(), &'static str>>);
    let (tx, rx) = futures_channel::oneshot::channel();
    let started = host::background("iptv-bootstrap", {
        let activate = runtime().restore_activation();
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
    // Keep startup branding above the app while its library and player start.
    // Removing this sibling overlay never remounts or hides a player surface.
    let minimum_elapsed = signal(false);
    let _splash_timer = set_timeout(Duration::from_millis(1500), move || {
        minimum_elapsed.set(true);
    });
    let splash = move || match outcome.get() {
        None => true,
        Some(Ok(())) => !minimum_elapsed.get(),
        Some(Err(_)) => false,
    };
    let input = stored(None);
    input::window(view().flex_1(), input)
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
                            .into_element(),
                        Some(Err(message)) => view()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .child(text(i18n::tr("Saved data could not be recovered")))
                            .child(text(i18n::tr(message)))
                            .child(text(i18n::tr("Close Patina and try opening it again.")))
                            .into_element(),
                        Some(Ok(())) => ready_app(input).into_element(),
                    })
                })),
        )
        .child(when(splash, startup_view::splash))
}

/// Constructed once after recovery; all player surfaces belong to this owner.
fn ready_app(input: Stored<Option<input::InputScope>>) -> impl IntoElement {
    let diagnostics = host::diagnostics::activate_storage(&data::data_dir());
    settings::load();
    startup::mark("settings loaded");
    // Establish host-report signals before eager feature bindings subscribe.
    let device_bridge = device_wiring::bridge();
    let shared = crate::root::shared::build_shared_store();
    let chrome = crate::root::chrome::build_chrome_store(shared.settings_facts());
    let ui = nsh_core::prelude::Owner::current();
    let (player_store, main_player) = crate::root::player::build_player_store();
    let guide_store = crate::root::guide::build_guide_store(ui);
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
    let vod = VodStore::new(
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
                crate::playback::on_demand::flush(ui, false);
                player::play_vod(ui, playing, source, full_screen);
            }),
            stop_playback: std::rc::Rc::new(move || {
                crate::playback::player_keys::stopped(ui);
            }),
            open_recordings: std::rc::Rc::new(move || {
                crate::root::recordings::open(ui);
            }),
            open_add_playlist: std::rc::Rc::new(move || {
                crate::root::wizard::open_add(ui);
            }),
            open_playlist_on_demand: std::rc::Rc::new(move |source| {
                if let Some(store) = WindowStores::of(ui).playlists {
                    store.open_on_demand(source);
                }
            }),
            source_vods: std::rc::Rc::new(move |kind| crate::root::vod::source_vods(ui, kind)),
            navigation_offered: std::rc::Rc::new(move || {
                crate::root::shared::library_version(ui);
                (
                    !lists::live_only(),
                    crate::wiring::capabilities::recordings_library(ui),
                )
            }),
        },
    );
    let recordings = crate::stores::recordings::RecordingsStore::new(
        crate::shell::ports::recordings::LiveRecordingsPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        crate::root::recordings::hooks(ui),
    );
    let search = crate::stores::search::SearchStore::new(
        player_store.surface(),
        crate::stores::search::SearchRegistry::new(),
        crate::shell::ports::search::LiveSearchPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        LiveKeyboardPort,
        crate::root::search::hooks(ui),
    );
    let cast = crate::stores::cast::CastStore::new(
        player_store.surface() == 0,
        crate::shell::ports::cast::LiveCastPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        LiveKeyboardPort,
        crate::root::cast::hooks(ui),
    );
    let updates = crate::stores::updates::UpdatesStore::new(
        crate::shell::ports::updates::LiveUpdatesPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        crate::root::updates::hooks(ui),
    );
    let backup = BackupStore::new(
        LiveBackupPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        BackupHooks {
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
            protected_settings: std::rc::Rc::new(move |done| {
                parental.protected_settings(done);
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
                if let Some(repair) = WindowStores::of(ui).guide_repair {
                    repair.add(channel, target, window);
                }
            }),
            reopen_repair: std::rc::Rc::new(move || {
                if let Some(repair) = WindowStores::of(ui).guide_repair {
                    repair.reopen();
                }
            }),
            open_repair_history: std::rc::Rc::new(move |source, window| {
                if let Some(repair) = WindowStores::of(ui).guide_repair {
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
            protected_settings: std::rc::Rc::new(move |done| {
                parental.protected_settings(done);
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
            on_playlist_added: std::rc::Rc::new(move || {
                if let Some(playlists) = WindowStores::of(ui).playlists {
                    playlists.close();
                }
                crate::root::settings_screen::close(ui);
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
                if crate::root::chrome::mode_untracked(ui) == ViewMode::Fullscreen {
                    crate::root::chrome::apply(
                        ui,
                        crate::root::chrome::ChromeCommand::ApplyMode(
                            crate::kit::mode::Action::ReturnToBrowse,
                        ),
                    );
                }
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
    let pip = crate::root::pip::build_pip_store(ui, true);
    let play_bar = crate::root::play_bar::build_play_bar_store(ui, shared.epoch());
    let player_windows = crate::root::player_windows::build_player_windows_store();
    let rate_match = crate::root::rate_match::build_rate_match_store(ui, shared.epoch());
    let channels_list = crate::root::channels_list::build_channels_list_store(ui);
    let chooser = crate::root::chooser::build_chooser_store(ui, Rc::clone(&rt));
    effect(move || {
        let live = main_player.main().tracks.get();
        untracked(|| chooser.sync_tracks(live));
    });
    let remote_editor = crate::root::remote_editor::build_remote_editor_store(Rc::clone(&rt));
    let settings_store = crate::root::settings_screen::build_settings_store(ui, Rc::clone(&rt));
    let menu = crate::root::menu::build_menu_store(ui, Rc::clone(&rt), player_store.surface());
    effect(move || {
        shared.settings_version();
        untracked(|| remote_editor.on_settings_changed());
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
    WindowStores {
        backup: Some(backup),
        cast: Some(cast),
        channels_list: Some(channels_list),
        chooser: Some(chooser),
        chrome: Some(chrome),
        custom_groups: Some(custom_groups),
        epg_sources: Some(epg_sources),
        external_player: Some(external_player_store),
        favorites_editor: Some(favorites_editor),
        guide: Some(guide_store),
        guide_assign: Some(guide_assign),
        guide_inspect: Some(guide_inspect),
        guide_repair: Some(guide_repair),
        media: Some(media),
        menu: Some(menu),
        multiview: Some(multiview),
        organization: Some(organization),
        panels: Some(panels),
        parental: Some(parental),
        pip: Some(pip),
        play_bar: Some(play_bar),
        player: Some(player_store),
        player_windows: Some(player_windows),
        playlists: Some(playlists),
        rate_match: Some(rate_match),
        recordings: Some(recordings),
        remote_editor: Some(remote_editor),
        search: Some(search),
        settings: Some(settings_store),
        shared: Some(shared),
        updates: Some(updates),
        vod: Some(vod),
        wizard: Some(wizard),
    }
    .provide();
    crate::root::menu::bind(ui, menu);
    LiveTuneEpoch::new().provide();
    let touch = TouchHook::new(move || crate::root::chrome::touched(ui));
    settings_wiring::bind(ui);
    browse_playback::bind(ui);
    crate::root::rate_match::bind(ui, rate_match);
    crate::root::multiview::bind_picker(ui);
    crate::root::panels::bind_offered(ui);
    interruption::bind(ui);
    desktop::bind(ui);
    desktop::menus(ui);
    // Leaving full screen closes the panels and any fullscreen-only search.
    effect(move || {
        if crate::root::chrome::mode(ui) != ViewMode::Fullscreen {
            log::info!("iptv panels hidden: left full screen");
            crate::root::panels::command(ui, crate::root::panels::PanelCommand::Hide);
            search.on_left_fullscreen();
        }
    });
    effect(move || {
        let _ = crate::root::shared::data_version(ui);
        search.on_data_changed();
    });
    // A cast firewall prompt still waiting to continue has nothing to send once playback ends.
    effect(move || {
        if crate::root::player::playing(ui).is_none() {
            cast.pairing_action(crate::stores::cast::PairingAction::PlayingEnded);
        }
    });
    favorites::reset();
    input.replace(Some(input::bind(ui)));
    #[cfg(feature = "test-support")]
    performance_probe::bind(ui);
    runtime_wiring::start(ui, diagnostics);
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
        .bg(move || {
            if crate::root::player::backdrop_clear(ui) {
                rgba(0)
            } else {
                rgb(crate::root::shared::theme(ui).background.window)
            }
        })
        // A moving mouse over full-screen video shows the player panels.
        .on_mouse_move(move |e: &MouseEvent| pointer_moved(ui, e))
        .on_mouse_enter(move |e: &MouseEvent| {
            desktop::pointer_entered(
                crate::root::player::surface(ui),
                e.page_position.x.0,
                e.page_position.y.0,
            )
        })
        // Which pointer presses the controls: touch or pointer mode.
        .on_touch(move |e: &nsh_core::TouchEvent| {
            // What a press here says shows here (not in a player window).
            if e.phase == nsh_core::TouchPhase::Start {
                toast::set_active(0);
            }
            crate::root::chrome::pointer_down(ui, e)
        })
        // Layers, bottom to top: opaque backdrop, video (multiview's other
        // surfaces while their tiles play), UI, full-screen tap catcher.
        // The picture-in-picture window shows only the video (`pip.rs`).
        .child(host::backup_documents::layer(move |create, open| {
            if let Some((found, restore)) = backup.report_pickers(create, open) {
                if let Some(wizard) = WindowStores::of(ui).wizard {
                    wizard.set_pickers(found.open, restore);
                }
                if let Some(playlists) = WindowStores::of(ui).playlists {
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
        .child(video::layer(player_store, 0))
        .children((1..player::SURFACES).map(move |s| {
            when(
                move || multiview::mounted(ui, s) || player_windows::mounted(ui, s),
                move || video::layer(player_store, s),
            )
        }))
        .child(ui_layers(
            ui,
            MainStores {
                backup,
                cast,
                channels_list,
                chooser,
                chrome,
                custom_groups,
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
                settings: settings_store,
                updates,
                vod,
                wizard,
            },
            touch,
        ))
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
                    .child(pip_window::chrome(pip, touch))
            },
        ))
        .child(player_windows::windows(
            ui,
            go_back,
            install_secondary_window_stores,
        ))
}

fn install_secondary_window_stores(
    local: nsh_core::prelude::Owner,
    parent: nsh_core::prelude::Owner,
    surface: usize,
) -> crate::stores::window::SecondaryStores {
    let rt = runtime();
    let local_shared = crate::root::shared::share_from(parent);
    let local_chrome = crate::root::chrome::build_chrome_store(local_shared.settings_facts());
    let (local_player, local_native_player) =
        crate::root::player::build_secondary_player_store(parent, surface);
    let local_guide = crate::root::guide::build_secondary_guide_store(parent, local);
    let mut local_parental = ParentalStore::new(
        LiveParentalPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        LiveKeyboardPort,
        ParentalHooks {
            on_abort: Some(std::rc::Rc::new(move || {
                crate::playback::external_player::cancel_pending(local);
            })),
            on_policy_changed: Some(std::rc::Rc::new(move || {
                crate::root::live_tune::enforce(parent);
            })),
            on_settings_changed: Some(std::rc::Rc::new(move || {
                settings_wiring::refresh(parent);
            })),
        },
    );
    if let Some(main_parental) = WindowStores::of(parent).parental {
        local_parental = local_parental.with_fallback(main_parental);
    }
    let local_organization = OrganizationStore::new(
        LiveOrganizationPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        LiveKeyboardPort,
        crate::root::organization::hooks(local),
    );
    effect(move || {
        local_shared.library_version();
        local_shared.settings_version();
        untracked(|| local_organization.reload());
    });
    let search_registry = WindowStores::of(parent)
        .search
        .map(|s| s.registry())
        .unwrap_or_default();
    let local_search = crate::stores::search::SearchStore::new(
        local_player.surface(),
        search_registry,
        crate::shell::ports::search::LiveSearchPort::new(Rc::clone(&rt)),
        LiveTaskPort,
        LiveNoticePort,
        LiveKeyboardPort,
        crate::root::search::hooks(local),
    );
    let local_media =
        crate::root::media::build_media_store(local, local_player.surface(), local_shared.epoch());
    let local_panels = crate::root::panels::build_panels_store(local_shared.epoch());
    let local_pip = crate::root::pip::build_pip_store(local, false);
    let local_play_bar = crate::root::play_bar::build_play_bar_store(local, local_shared.epoch());
    let local_player_windows = WindowStores::of(parent)
        .player_windows
        .unwrap_or_else(crate::root::player_windows::build_player_windows_store);
    let local_channels_list = crate::root::channels_list::build_channels_list_store(local);
    let local_chooser = crate::root::chooser::build_chooser_store(local, Rc::clone(&rt));
    let local_menu = crate::root::menu::build_menu_store(local, rt, local_player.surface());
    effect(move || {
        let live = local_native_player.main().tracks.get();
        untracked(|| local_chooser.sync_tracks(live));
    });
    WindowStores {
        backup: None,
        cast: None,
        channels_list: Some(local_channels_list),
        chooser: Some(local_chooser),
        chrome: Some(local_chrome),
        custom_groups: None,
        epg_sources: None,
        external_player: None,
        favorites_editor: None,
        guide: Some(local_guide),
        guide_assign: None,
        guide_inspect: None,
        guide_repair: None,
        media: Some(local_media),
        menu: Some(local_menu),
        multiview: None,
        organization: Some(local_organization),
        panels: Some(local_panels),
        parental: Some(local_parental),
        pip: Some(local_pip),
        play_bar: Some(local_play_bar),
        player: Some(local_player),
        player_windows: Some(local_player_windows),
        playlists: None,
        rate_match: None,
        recordings: None,
        remote_editor: None,
        search: Some(local_search),
        settings: None,
        shared: Some(local_shared),
        updates: None,
        vod: None,
        wizard: None,
    }
    .provide();
    crate::root::menu::bind(local, local_menu);
    crate::root::panels::bind_offered(local);
    LiveTuneEpoch::new().provide();
    effect(move || {
        if crate::root::chrome::mode(local) != ViewMode::Fullscreen {
            local_search.on_left_fullscreen();
        }
    });
    effect(move || {
        let _ = crate::root::shared::data_version(local);
        local_search.on_data_changed();
    });
    crate::stores::window::SecondaryStores {
        channels_list: local_channels_list,
        chooser: local_chooser,
        chrome: local_chrome,
        guide: local_guide,
        media: local_media,
        menu: local_menu,
        organization: local_organization,
        panels: local_panels,
        parental: local_parental,
        pip: local_pip,
        play_bar: local_play_bar,
        player: local_player,
        player_windows: local_player_windows,
        search: local_search,
        shared: local_shared,
    }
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

#[derive(Clone, Copy)]
struct MainStores {
    backup: BackupStore,
    cast: crate::stores::cast::CastStore,
    channels_list: crate::stores::channels_list::ChannelsListStore,
    chooser: crate::stores::chooser::ChooserStore,
    chrome: crate::stores::chrome::ChromeStore,
    custom_groups: CustomGroupsStore,
    epg_sources: EpgSourcesStore,
    favorites_editor: crate::stores::favorites_editor::FavoritesEditorStore,
    guide_assign: GuideAssignStore,
    guide_inspect: GuideInspectStore,
    guide_repair: GuideRepairStore,
    menu: crate::stores::menu::MenuStore,
    multiview: crate::stores::multiview::MultiviewStore,
    organization: OrganizationStore,
    panels: crate::stores::panels::PanelsStore,
    parental: ParentalStore,
    play_bar: crate::stores::play_bar::PlayBarStore,
    playlists: PlaylistsStore,
    rate_match: crate::stores::rate_match::RateMatchStore,
    recordings: crate::stores::recordings::RecordingsStore,
    remote_editor: crate::stores::remote_editor::RemoteEditorStore,
    search: crate::stores::search::SearchStore,
    settings: crate::stores::settings_screen::SettingsStore,
    updates: crate::stores::updates::UpdatesStore,
    vod: VodStore,
    wizard: WizardStore,
}

fn ui_layers(ui: nsh_core::prelude::Owner, stores: MainStores, touch: TouchHook) -> View {
    let MainStores {
        backup,
        cast,
        channels_list,
        chooser,
        chrome,
        custom_groups,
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
    } = stores;
    let kit = crate::root::chrome::kit(ui);
    let bar_bottom = move |pad: f32| {
        if crate::root::play_bar::shows(ui) {
            crate::root::play_bar::height(ui) + pad
        } else {
            40.0
        }
    };
    let shown = move || pip::ui_shown(ui);
    let gesture = touch_zap::Gesture::new();
    view()
        .test_id("app-ui")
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
        .child(guide_layer(ui))
        .child(
            // Made again when live video turns into a replay or back: only
            // live video has the channel actions (`touch_zap.rs`).
            when(
                move || crate::root::panels::touch_zap_changes_channel(ui),
                move || video_catcher(ui, panels, true, gesture),
            )
            .otherwise(move || video_catcher(ui, panels, false, gesture)),
        )
        .child(touch_zap::layer(panels, kit))
        .child(player_panels::status(panels, kit, touch))
        .child(player_panels::layer(panels, kit, touch))
        .child(multiview_view::layer(multiview, kit, touch))
        .child(channels_view::layer(channels_list, kit, touch))
        .child(multiview_picker::layer(multiview, kit, touch, move || {
            Overlay::ChannelPicker.accessibility_covered(ui)
        }))
        .child(search_view::layer(search, kit, touch, move || {
            Overlay::Search.accessibility_covered(ui)
        }))
        .child(menu_view::layer(
            menu,
            kit,
            touch,
            move || Overlay::Menu.accessibility_hidden(ui),
            move || Overlay::Description.accessibility_covered(ui),
            move || Overlay::Description.accessibility_hidden(ui),
            move || bar_bottom(8.0),
        ))
        .child(chooser::layer(
            chooser,
            kit,
            touch,
            false,
            move || bar_bottom(16.0),
            move || Overlay::Chooser.accessibility_hidden(ui),
            move || crate::root::cast::airplay_picker(ui, touch),
        ))
        // Over the popups it opens (choosers, program details), so its
        // buttons stay usable and toggle them.
        .child(play_bar::layer(play_bar, kit, touch, move || go_back(ui)))
        .child(fav_editor::layer(favorites_editor, kit, touch, move || {
            Overlay::FavoritesEditor.accessibility_hidden(ui)
        }))
        .child(settings_view::layer(settings, kit, touch, move || {
            crate::root::settings_screen::accessibility_covered(ui)
        }))
        .child(menu_view::playlist_layer(
            menu,
            kit,
            touch,
            move || Overlay::PlaylistMenu.accessibility_hidden(ui),
            move || Overlay::PlaylistMenu.accessibility_covered(ui),
            move || Overlay::Description.accessibility_hidden(ui),
            move || bar_bottom(8.0),
        ))
        .child(vod_view::layer(vod, kit, touch, move || {
            Overlay::Vod.accessibility_covered(ui)
        }))
        .child(recordings_view::layer(recordings, kit, touch, move || {
            Overlay::Recordings.accessibility_covered(ui)
        }))
        .child(guide_assign_view::layer(
            guide_assign,
            kit,
            touch,
            move || Overlay::GuideAssign.accessibility_covered(ui),
        ))
        // The playlists screen opens over settings, a guide sources screen
        // over both.
        .child(playlists_view::layer(playlists, kit, touch, move || {
            Overlay::Playlists.accessibility_covered(ui)
        }))
        .child(remote_editor::layer(remote_editor, kit, touch, move || {
            Overlay::RemoteEditor.accessibility_covered(ui)
        }))
        .child(custom_groups::layer(custom_groups, kit, touch, move || {
            Overlay::CustomGroups.accessibility_covered(ui)
        }))
        .child(organization_view::layer(
            organization,
            crate::root::chrome::kit(ui),
            touch,
            move || Overlay::Organization.accessibility_covered(ui),
            move || crate::root::organization::inline_layout(ui),
        ))
        .child(epg_sources_view::layer(
            epg_sources,
            crate::root::chrome::kit(ui),
            touch,
            move || Overlay::GuideSources.accessibility_covered(ui),
        ))
        .child(guide_inspect_view::layer(
            guide_inspect,
            kit,
            touch,
            move || Overlay::GuideInspection.accessibility_covered(ui),
        ))
        .child(guide_repair_view::layer(
            guide_repair,
            kit,
            touch,
            move || Overlay::GuideRepair.accessibility_covered(ui),
        ))
        .child(wizard_view::layer(wizard, kit, touch, move || {
            Overlay::Wizard.accessibility_covered(ui)
        }))
        .child(backup::layer(backup, kit, touch, move || {
            Overlay::RestoreReview.accessibility_covered(ui)
        }))
        .child(crate::screens::updates_view::layer(
            updates,
            kit,
            touch,
            move || Overlay::AppUpdate.accessibility_covered(ui),
        ))
        .child(cast_pairing::layer(cast, kit, touch, move || {
            Overlay::CastPairing.accessibility_hidden(ui)
        }))
        .child(parental_view::layer(parental, kit, touch))
        .child(startup_recovery_view::store_failure_layer(
            chrome,
            kit,
            touch,
            startup_recovery_view::RecoveryCallbacks {
                activate: Rc::new(move |action| startup_view::activate_action(ui, action)),
                cancel_fresh: Rc::new(move || startup_view::cancel_fresh(ui)),
                confirm_fresh: Rc::new(move || startup_view::confirm_fresh(ui)),
                covered: Rc::new(move || Overlay::StoreStartupFailure.accessibility_covered(ui)),
            },
        ))
        .child(desktop::quit_confirm_view::layer(
            chrome,
            kit,
            touch,
            Rc::new(move |choice| desktop::quit_confirm::choose(ui, choice)),
        ))
        // Frame-rate matching's notice and its trial prompt, under the
        // question before leaving (`Overlay::ALL`'s order).
        .child(crate::playback::rate_match::layer(rate_match, kit, touch))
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
                    true,
                    move || bar_bottom(16.0),
                    move || Overlay::Leave.accessibility_hidden(ui),
                    view,
                )
            },
        ))
        .child(toast::layer(move || {
            if updates.overlay_open() || updates.notice_open() {
                toast::Placement::Top
            } else if crate::root::play_bar::shows(ui) {
                toast::Placement::BottomAbove(crate::root::play_bar::height(ui))
            } else {
                toast::Placement::Bottom
            }
        }))
        .child(exit_confirmation::layer(chrome))
}

/// The guide: header with the preview, rail, groups and channel rows. It
/// is clear where the video shows through (the preview) and hidden in full
/// screen. Every window's guide is this, over its own player.
pub(crate) fn guide_layer(ui: nsh_core::prelude::Owner) -> View {
    let stores = WindowStores::of(ui);
    let guide_store = stores
        .guide
        .expect("guide store provided before guide_layer");
    let shared = stores
        .shared
        .expect("shared store provided before guide_layer");
    let chrome = stores
        .chrome
        .expect("chrome store provided before guide_layer");
    let kit = crate::kit::facts::Kit::new(shared.theme_facts(), chrome.input_facts());
    let touch = TouchHook::new(move || crate::root::chrome::touched(ui));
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
    let fullscreen = move || crate::root::chrome::mode(ui) == ViewMode::Fullscreen;
    view()
        .test_id("guide-ui")
        .flex_1()
        .accessibility_elements_hidden(move || {
            fullscreen()
                || (crate::wiring::navigation::any_overlay_open(ui)
                    && !crate::root::organization::guide_order_accessible(ui))
        })
        .opacity(move || if fullscreen() { 0.0_f32 } else { 1.0 })
        .pointer_events(move || {
            if fullscreen()
                || (crate::root::organization::is_open(ui)
                    && !(crate::root::organization::guide_order_accessible(ui)
                        && crate::drag_editing()))
            {
                PointerEvents::None
            } else {
                PointerEvents::Auto
            }
        })
        .child(header::header(guide_store, kit, touch))
        .child(
            view()
                .flex_1()
                .flex_row()
                .child(rail::column(guide_store, kit, touch))
                .child(
                    when(
                        move || crate::root::organization::group_column_order_open(ui),
                        move || view().w(move || px(panels::groups_width(guide_store))),
                    )
                    .otherwise(move || panels::group_column(guide_store, kit, touch, groups)),
                )
                .child(grid::guide(guide_store, kit, touch, rows)),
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
            !fullscreen()
                || crate::wiring::navigation::any_overlay_open(ui)
                || multiview::is_open(ui)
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
            crate::root::chrome::touched(ui);
            toggle_panels(ui);
            // A double click on the desktop: window full screen (the
            // first click's panels go again).
            if e.clicks == 2 && desktop::DESKTOP {
                desktop::toggle_fullscreen();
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
    if untracked(|| crate::wiring::navigation::overlay_open(ui, Overlay::covers_video)) {
        return;
    }
    // An iPad's tap on the video beside the channel list closes it.
    if IOS && untracked(|| crate::root::channels_list::is_open(ui)) {
        crate::root::channels_list::close(ui);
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
    let open = untracked(|| {
        crate::wiring::navigation::overlay_open(ui, Overlay::keeps_pointer_from_play_bar)
    });
    let (x, y) = (e.page_position.x.0, e.page_position.y.0);
    // Anywhere else (the guide, lists, Recordings), a mouse that really
    // moved after keys switches to Pointer, so the ⋯ controls show: no
    // focus moves and no playback is scheduled or canceled.
    if desktop::pointer_traveled(crate::root::player::surface(ui), x, y) {
        crate::root::chrome::pointer_input(ui);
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
        crate::root::chrome::touched(ui);
    }
    crate::root::play_bar::pointer_moved(ui);
}
