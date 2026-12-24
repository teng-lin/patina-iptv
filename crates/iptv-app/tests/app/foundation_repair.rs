//! Existing UI preview/apply/verify/undo with actual durable results.
use crate::AppHeadlessExt;
use crate::recorded::Recorded;
use crate::support::{self, Server, T};
use iptv_epg::FeedId;
use iptv_providers::{
    SecretUrl,
    model::{M3uSourceConfig, Source, SourceConfig},
};
use iptv_store_sqlite::{GuideSource, SourcePolicy};
use nsh_core::{
    EventKind, EventPayload, MountItem, NodeId, Size, ViewProps, element::Root, prelude::*,
};
use std::collections::HashMap;
#[derive(Clone, Debug, Default)]
struct PlaybackObserved {
    views: HashMap<NodeId, ViewProps>,
    commands: Vec<NodeId>,
    structural: Vec<NodeId>,
    hidden: Vec<NodeId>,
}

fn assert_playback_unchanged(
    t: &mut T,
    observed: &Recorded<PlaybackObserved>,
    player: NodeId,
    ancestry: &[NodeId],
    baseline: &PlaybackObserved,
    opens: u64,
) {
    observed.wait_with_screen(
        &mut t.app,
        "focus retains the same viewer channel with clean channel name",
        std::time::Duration::from_secs(5),
        |screen, state| {
            screen.layout_nodes().iter().any(|node| {
                state.views.get(&node.id).is_some_and(|props| {
                    props.accessibility.label.as_deref() == Some("Synthetic Viewer")
                        && props.accessibility.state.selected
                })
            })
        },
    );
    observed.never("repair sends no player commands", |state| {
        state.commands[baseline.commands.len()..].contains(&player)
    });
    observed.never(
        "repair never detaches, replaces or reparents the primary surface or its ancestors",
        |state| {
            state.structural[baseline.structural.len()..]
                .iter()
                .any(|id| ancestry.contains(id))
        },
    );
    observed.never(
        "repair never hides the primary surface or its ancestors",
        |state| {
            state.hidden[baseline.hidden.len()..]
                .iter()
                .any(|id| ancestry.contains(id))
        },
    );
    assert_eq!(
        iptv_app::player_opens(0),
        opens,
        "repair opens no additional stream"
    );
    assert!(iptv_app::player_has_source(0));
    let nodes = t.app.screen().layout_nodes();
    let players: Vec<_> = nodes
        .iter()
        .filter(|node| node.test_id.as_deref() == Some("video-player"))
        .collect();
    assert_eq!(players.len(), 1);
    assert_eq!(players[0].id, player);
    assert!(!players[0].hidden);
}

use nsh_engine::EngineConfig;

#[test]
fn inspected_candidate_applies_verifies_and_undoes_during_uninterrupted_viewer_playback() {
    let Some(home) = isolated!() else {
        return;
    };
    repair_journey(home, false);
}

#[test]
fn protected_repair_apply_and_history_undo_recheck_pin_after_preview() {
    let Some(home) = isolated!() else { return };
    repair_journey(home, true);
}

fn pin(t: &mut T, digits: &str) {
    for digit in digits.chars() {
        t.key(&digit.to_string());
    }
    t.press("id:parental-layer >> text:Continue");
}

fn repair_action(mixed: bool, action: &str, label: &str) -> String {
    if mixed {
        format!(
            "id:guide-repair-screen >> id:tsx-guide-repair >> id:guide-repair-pilot-panel >> id:guide-repair-action-{action}"
        )
    } else {
        format!("id:guide-repair-screen >> id:guide-repair-row >> text:{label}")
    }
}

fn repair_mounted(t: &mut T, mixed: bool) {
    t.wait("id:guide-repair-screen", 5);
    let panel = "id:guide-repair-screen >> id:tsx-guide-repair >> id:guide-repair-pilot-panel";
    if mixed {
        t.wait(panel, 5);
    } else {
        assert!(!t.shows(panel));
    }
}

/// "Preview guide changes", until its preview is on screen. A preview
/// shown already keeps "Apply guide changes" there while the new one is
/// made, and the screen ignores presses until it is ("Loading…").
fn previewed(t: &mut T, mixed: bool) {
    t.press(&repair_action(mixed, "preview", "Preview guide changes"));
    t.gone("id:guide-repair-screen >> text:Loading…", 10);
    t.wait(&repair_action(mixed, "apply", "Apply guide changes"), 10);
}

fn lock(t: &mut T, player: NodeId) {
    t.app.engine().control().dispatch_event(
        player,
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "test.parental.lock".into(),
            data: serde_json::Value::Null,
        },
    );
    t.app.settle();
}

/// The rail's Settings under "protect settings": the PIN is asked first;
/// entered (`unlock`), they open; cancelled, they stay closed.
fn settings_unlocked(t: &mut T, unlock: bool) {
    let settings = "id:navigation-rail >> label:Settings";
    if !t.shows(settings) {
        t.app.open_guide_groups().unwrap();
        t.wait(settings, 5);
    }
    t.press(settings);
    t.wait("id:parental-layer >> text:Enter parental PIN", 20);
    if unlock {
        pin(t, "2468");
        t.wait("id:settings-screen", 20);
    } else {
        t.press("id:parental-cancel");
        t.gone("id:parental-layer >> text:Enter parental PIN", 5);
        assert!(!t.shows("id:settings-screen"), "cancelled: still closed");
    }
}

fn repair_journey(home: crate::isolated::Home, protected: bool) {
    let directory = crate::isolated::data_dir(home.path());
    std::fs::create_dir_all(&directory).unwrap();
    let server = Server::start(&[
        (
            "/guide.xml",
            support::guide(
                support::now(),
                &[
                    ("amber.main", "Synthetic Amber", "Synthetic Main Program"),
                    (
                        "amber.east",
                        "Synthetic Amber East",
                        "Synthetic Unmatched Program",
                    ),
                    (
                        "birch.east",
                        "Synthetic Birch East",
                        "Synthetic Birch Program",
                    ),
                ],
            ),
        ),
        (
            "/extra.xml",
            support::guide(
                support::now(),
                &[("extra.north", "Synthetic Extra", "Synthetic Extra Program")],
            ),
        ),
    ]);
    let mut store = crate::isolated::open_database(directory.join("iptv.sqlite")).unwrap();
    let mut sources = Vec::new();
    for (name, channel) in [
        ("Synthetic viewer", "Synthetic Viewer"),
        ("Synthetic inspection", "Synthetic Amber"),
    ] {
        let mut playlist = format!(
            "#EXTM3U\n#EXTINF:-1 tvg-id=\"amber.main\" group-title=\"Generated\",{channel}\nhttp://stream.example.test/generated\n"
        );
        if name == "Synthetic inspection" {
            playlist.push_str("#EXTINF:-1 tvg-id=\"birch.main\" group-title=\"Generated\",Synthetic Birch\nhttp://stream.example.test/birch\n");
        }
        let path = home.path().join(format!("{}.m3u", sources.len()));
        std::fs::write(&path, &playlist).unwrap();
        let source = store
            .add_source(&Source {
                name: name.into(),
                config: SourceConfig::M3u(M3uSourceConfig {
                    location: SecretUrl::new(path.to_string_lossy()),
                    user_agent: None,
                    referrer: None,
                    origin: None,
                }),
            })
            .unwrap();
        let parsed = iptv_providers::m3u::parse_m3u(&playlist);
        store
            .replace_catalog(source, &parsed.groups, &parsed.channels.items, &[], &[])
            .unwrap();
        store
            .set_source_policy(
                source,
                SourcePolicy {
                    refresh_on_start: false,
                    ..Default::default()
                },
            )
            .unwrap();
        store
            .set_guide_sources(
                source,
                &[GuideSource {
                    feed: FeedId(1),
                    provider_index: None,
                    url: SecretUrl::new(server.url("/guide.xml")),
                    name: Some("Synthetic guide".into()),
                    enabled: true,
                    shift_minutes: 0,
                }],
            )
            .unwrap();
        sources.push(source);
    }
    store.set_active_source(sources[0]).unwrap();
    store.set_all_playlists(false).unwrap();
    drop(store);
    let mut settings = iptv_settings::Settings::new();
    settings
        .set("guide.switch_delay", iptv_settings::Value::ms(0))
        .unwrap();
    settings
        .set("guide.stay_on_guide", iptv_settings::Value::Bool(true))
        .unwrap();
    settings
        .set("epg.update", iptv_settings::Value::choice("on_request"))
        .unwrap();
    if protected {
        settings
            .set(
                "parental.require_pin_for",
                iptv_settings::Value::choice("blocked_content_and_settings"),
            )
            .unwrap();
        settings
            .set(
                "parental.unlock_window",
                iptv_settings::Value::choice("every_time"),
            )
            .unwrap();
    }
    std::fs::write(directory.join("settings.json"), settings.to_json_string()).unwrap();
    let config = EngineConfig {
        viewport: Size::new(px(1920.0), px(1080.0)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    #[cfg(feature = "mixed-pilot")]
    let (config, mixed) = {
        let mut config = config;
        let lab = std::env::var_os("PATINA_LAB_SLOTS").is_some();
        let mounted = crate::headless::mount_mixed_bundle(&mut config);
        assert!(!lab || mounted, "Lab requires PATINA_MIXED_BUNDLE");
        (config, lab)
    };
    #[cfg(not(feature = "mixed-pilot"))]
    let mixed = false;
    let mut t = T::new_controlled(config);
    let observed = Recorded::<PlaybackObserved>::default();
    let changes = observed.clone();
    t.app.observe(move |_, batch| {
        changes.record(|state| {
            for item in &batch.items {
                match item {
                    MountItem::ViewProps { id, props } => {
                        state.views.insert(*id, (**props).clone());
                    }
                    MountItem::AccessibilityLabel { id, label } => {
                        state.views.entry(*id).or_default().accessibility.label = label.clone();
                    }
                    MountItem::ComponentProps { id, .. } => state.commands.push(*id),
                    MountItem::Insert { child, .. } => state.structural.push(*child),
                    MountItem::Remove { id } | MountItem::Delete { id } => {
                        state.structural.push(*id)
                    }
                    MountItem::ViewStyle { id, style } if style.hidden => state.hidden.push(*id),
                    _ => {}
                }
            }
        });
    });
    t.wait("text:/Synthetic Viewer/", 10);
    if protected {
        t.app.open_guide_groups().unwrap();
        t.key("left");
        t.key("left");
        t.press("text:Settings >> nth=0");
        t.wait("id:settings-screen", 5);
        t.press("text:Parental control >> nth=0");
        t.press("text:Set the PIN");
        t.wait("id:parental-layer >> text:Choose a new PIN", 20);
        pin(&mut t, "2468");
        t.wait("id:parental-layer >> text:Confirm new PIN", 20);
        pin(&mut t, "2468");
        t.wait("id:parental-layer >> text:Save your recovery code", 20);
        t.press("id:parental-layer >> text:I saved the code");
        t.wait("id:settings-screen", 5);
        t.press("id:settings-screen >> role:button[Close]");
        t.gone("id:settings-screen", 5);
    }
    if protected {
        // The playlists are in the protected settings: the PIN is asked
        // as they open; cancelled, they stay closed.
        settings_unlocked(&mut t, false);
        settings_unlocked(&mut t, true);
    }
    let opened = t.app.open_playlist_actions("Synthetic viewer");
    t.ok("Synthetic viewer's actions", opened);
    t.press("text:Show this playlist");
    let closed = t.app.close_settings();
    t.ok("settings closed", closed);
    // Settings close on the combined guide, which lists the viewer's
    // channel too; play it once the switch shows the viewer alone.
    t.gone("id:guide-row >> text:Synthetic Amber", 10);
    t.wait("id:guide-row >> text:Synthetic Viewer", 10);
    t.press("id:guide-row >> text:Synthetic Viewer");
    let active = t.app.wait_outside(
        "generated viewer stream active",
        std::time::Duration::from_secs(10),
        || iptv_app::player_has_source(0),
    );
    t.ok("generated viewer stream active", active);
    let nodes = t.app.screen().layout_nodes();
    let player = nodes
        .iter()
        .find(|node| node.test_id.as_deref() == Some("video-player"))
        .unwrap()
        .id;
    t.app.engine().control().dispatch_event(
        player,
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "state".into(),
            data: serde_json::json!({"state":"ready"}),
        },
    );
    t.app.settle();
    // Keep the viewer's guide open while a different source is repaired.
    if t.shows("id:player-banner") {
        t.key("backspace");
    }
    let nodes = t.app.screen().layout_nodes();
    let mut ancestry = vec![player];
    let mut parent = nodes.iter().find(|node| node.id == player).unwrap().parent;
    while let Some(node) = nodes.iter().find(|node| node.id == parent) {
        ancestry.push(node.id);
        parent = node.parent;
    }
    let opens = iptv_app::player_opens(0);
    let baseline = observed.wait(
        &mut t.app,
        "initial player commands",
        std::time::Duration::from_secs(10),
        |state| state.commands.contains(&player),
    );
    assert_playback_unchanged(&mut t, &observed, player, &ancestry, &baseline, opens);
    if protected {
        // Every use asks: closed since, the settings ask again.
        settings_unlocked(&mut t, true);
    }
    let opened = t.app.open_playlist_actions("Synthetic inspection");
    t.ok("Synthetic inspection's actions", opened);
    t.press("text:Guide data");
    t.wait("text:Guide data · Synthetic inspection", 5);
    // The settings' grant covers the update made there.
    t.press("text:Update the guide now");
    t.wait("text:Guide updated", 15);
    assert!(!t.shows("id:parental-layer >> text:Enter parental PIN"));
    t.press("text:Inspect guide coverage");
    t.wait("id:guide-inspection-screen", 5);
    t.wait("text:Synthetic Amber", 10);
    t.press("text:Synthetic Amber >> nth=0");
    t.wait("text:Synthetic Amber East", 10);
    t.press("text:Synthetic Amber East");
    t.wait("text:/Synthetic Unmatched Program/", 10);
    t.press("text:Add this guide choice");
    repair_mounted(&mut t, mixed);
    let select_more = repair_action(mixed, "select-more", "Keep selecting channels");
    #[cfg(feature = "mixed-pilot")]
    if mixed {
        t.key("up");
        let preview = repair_action(true, "preview", "Preview guide changes");
        let keyboard_paint =
            t.app
                .wait_until(&preview, std::time::Duration::from_secs(5), |screen| {
                    screen
                        .accessibility_state(&preview)
                        .is_ok_and(|state| state.selected)
                });
        t.ok("repair preview has keyboard focus paint", keyboard_paint);
        crate::headless::press_with_queued_mouse_move(&mut t.app, &select_more);
    } else {
        t.press(&select_more);
    }
    #[cfg(not(feature = "mixed-pilot"))]
    t.press(&select_more);
    t.gone("id:guide-repair-screen", 5);
    t.key("backspace");
    t.key("backspace");
    t.press("text:Synthetic Birch >> nth=0");
    t.gone("id:guide-inspection-screen >> text:Loading…", 10);
    t.press("text:Reuse inspected guide");
    t.gone("id:guide-inspection-screen >> text:Loading…", 10);
    t.wait("text:Synthetic Birch East", 10);
    t.press("text:Synthetic Birch East");
    t.wait("text:/Synthetic Birch Program/", 10);
    t.press("text:Add this guide choice");
    repair_mounted(&mut t, mixed);
    previewed(&mut t, mixed);
    if mixed {
        t.wait(
            "id:guide-repair-screen >> id:tsx-guide-repair >> id:guide-repair-pilot-panel >> id:guide-repair-preview",
            5,
        );
    } else {
        t.wait("id:guide-repair-screen >> id:guide-repair-preview", 5);
        assert!(!t.shows("id:tsx-guide-repair"));
    }
    assert_playback_unchanged(&mut t, &observed, player, &ancestry, &baseline, opens);
    assert!(
        crate::isolated::open_database(directory.join("iptv.sqlite"))
            .unwrap()
            .epg_overrides(sources[1])
            .unwrap()
            .is_empty(),
        "preview does not mutate saved choices"
    );
    let durable = || {
        let store = crate::isolated::open_database(directory.join("iptv.sqlite")).unwrap();
        (
            store.epg_overrides(sources[1]).unwrap(),
            store.recent_guide_repairs(sources[1], 20).unwrap(),
        )
    };
    if protected {
        let before = durable();
        assert!(before.0.is_empty() && before.1.is_empty());
        // Preview grants no authority: revoke the earlier source-update
        // grant after the immutable plan has already been produced.
        lock(&mut t, player);
        t.press(&repair_action(mixed, "apply", "Apply guide changes"));
        t.wait("id:parental-layer >> text:Enter parental PIN", 20);
        t.press("id:parental-cancel");
        assert_eq!(durable(), before);
        // Re-preview is still read-only and available while locked.
        previewed(&mut t, mixed);
        assert!(!t.shows("id:parental-layer >> text:Enter parental PIN"));
        t.press(&repair_action(mixed, "apply", "Apply guide changes"));
        t.wait("id:parental-layer >> text:Enter parental PIN", 20);
        pin(&mut t, "2469");
        t.wait(
            "id:parental-layer >> text:Incorrect PIN or recovery code",
            20,
        );
        assert_eq!(durable(), before);
        pin(&mut t, "2468");
    } else {
        t.press(&repair_action(mixed, "apply", "Apply guide changes"));
    }
    t.wait("text:Guide choices saved; verification pending", 10);
    // The runtime checks edited guide sources once the edits settle
    // (`iptv_runtime`'s `GUIDE_EDIT_SETTLE`, two seconds of app time); that
    // check is an import. Its result no longer waits for a progress frame,
    // but the settle delay before it is app time.
    let settled = t.app.run_for(std::time::Duration::from_secs(2));
    t.ok("guide edits settled", settled);
    let refreshed = t.app.run_until(
        "configured staged repair refresh",
        std::time::Duration::from_secs(15),
        |_| {
            let store = crate::isolated::open_database(directory.join("iptv.sqlite")).unwrap();
            store
                .load_epg(
                    sources[1],
                    &iptv_store_sqlite::EpgWindow::from(support::now(), 1),
                )
                .unwrap()
                .bindings()
                .any(|(_, reference)| reference.epg_id == "amber.east")
        },
    );
    t.ok("configured staged repair refresh", refreshed);
    t.press(&repair_action(mixed, "verify", "Verify guide changes"));
    t.wait("text:Guide coverage verified", 10);
    assert_playback_unchanged(&mut t, &observed, player, &ancestry, &baseline, opens);
    let store = crate::isolated::open_database(directory.join("iptv.sqlite")).unwrap();
    assert_eq!(store.epg_overrides(sources[1]).unwrap().len(), 2);
    assert_eq!(store.active_source().unwrap(), Some(sources[0]));
    drop(store);
    if protected {
        // Re-open a durable history entry instead of relying on the
        // just-applied screen's retained outcome or authorization.
        t.key("backspace");
        t.press("text:Recent guide repairs");
        t.wait("text:/^History · /", 10);
        t.press("text:/^History · /");
        repair_mounted(&mut t, mixed);
        t.wait(&repair_action(mixed, "undo", "Undo guide changes"), 10);
        let before = durable();
        assert_eq!(before.0.len(), 2);
        assert_eq!(before.1.len(), 1);
        assert!(!before.1[0].undone);
        lock(&mut t, player);
        t.press(&repair_action(mixed, "undo", "Undo guide changes"));
        t.wait("id:parental-layer >> text:Enter parental PIN", 20);
        t.press("id:parental-cancel");
        assert_eq!(durable(), before);
        t.press(&repair_action(mixed, "undo", "Undo guide changes"));
        t.wait("id:parental-layer >> text:Enter parental PIN", 20);
        pin(&mut t, "2469");
        t.wait(
            "id:parental-layer >> text:Incorrect PIN or recovery code",
            20,
        );
        assert_eq!(durable(), before);
        pin(&mut t, "2468");
    } else {
        t.press(&repair_action(mixed, "undo", "Undo guide changes"));
    }
    t.wait("text:Guide changes undone", 10);
    assert_playback_unchanged(&mut t, &observed, player, &ancestry, &baseline, opens);
    assert!(
        crate::isolated::open_database(directory.join("iptv.sqlite"))
            .unwrap()
            .epg_overrides(sources[1])
            .unwrap()
            .is_empty()
    );
    assert!(
        durable().1[0].undone,
        "Undo updates the durable history entry"
    );
}

#[test]
fn playlists_and_guide_repair_composition_is_window_local_and_survives_surface_reuse() {
    let Some(home) = isolated!() else {
        return;
    };
    let directory = crate::isolated::data_dir(home.path());
    std::fs::create_dir_all(&directory).unwrap();
    let server = Server::start(&[(
        "/guide.xml",
        support::guide(
            support::now(),
            &[
                ("amber.main", "Synthetic Amber", "Synthetic Main Program"),
                (
                    "amber.east",
                    "Synthetic Amber East",
                    "Synthetic Unmatched Program",
                ),
            ],
        ),
    )]);
    let mut store = crate::isolated::open_database(directory.join("iptv.sqlite")).unwrap();
    let playlist = "#EXTM3U\n#EXTINF:-1 tvg-id=\"amber.main\" group-title=\"Generated\",Synthetic Amber\nhttp://stream.example.test/generated\n";
    let path = home.path().join("0.m3u");
    std::fs::write(&path, playlist).unwrap();
    let source = store
        .add_source(&Source {
            name: "Synthetic inspection".into(),
            config: SourceConfig::M3u(M3uSourceConfig {
                location: SecretUrl::new(path.to_string_lossy()),
                user_agent: None,
                referrer: None,
                origin: None,
            }),
        })
        .unwrap();
    let parsed = iptv_providers::m3u::parse_m3u(playlist);
    store
        .replace_catalog(source, &parsed.groups, &parsed.channels.items, &[], &[])
        .unwrap();
    store
        .set_source_policy(
            source,
            SourcePolicy {
                refresh_on_start: false,
                ..Default::default()
            },
        )
        .unwrap();
    store
        .set_guide_sources(
            source,
            &[GuideSource {
                feed: FeedId(1),
                provider_index: None,
                url: SecretUrl::new(server.url("/guide.xml")),
                name: Some("Synthetic guide".into()),
                enabled: true,
                shift_minutes: 0,
            }],
        )
        .unwrap();
    store.set_active_source(source).unwrap();
    store.set_all_playlists(false).unwrap();
    drop(store);

    let mut settings = iptv_settings::Settings::new();
    settings
        .set("epg.update", iptv_settings::Value::choice("on_request"))
        .unwrap();
    std::fs::write(directory.join("settings.json"), settings.to_json_string()).unwrap();

    let mut config = EngineConfig {
        viewport: Size::new(px(1920.0), px(1080.0)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    config.environment.os = nsh_core::platform::Os::Linux;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    #[cfg(feature = "mixed-pilot")]
    let projected = {
        let lab = std::env::var_os("PATINA_LAB_SLOTS").is_some();
        let mounted = crate::headless::mount_mixed_bundle(&mut config);
        assert!(!lab || mounted, "Lab requires PATINA_MIXED_BUNDLE");
        lab
    };
    #[cfg(not(feature = "mixed-pilot"))]
    let projected = false;

    let mut t = T::new_controlled(config);
    t.wait("text:/Synthetic Amber/", 10);

    const MAIN: &str = "id:app-ui";
    const PEER1: &str = "id:auxiliary-player-1";
    const PEER2: &str = "id:auxiliary-player-2";

    let open_playlists = |t: &mut T, window: &str| {
        let back = format!("{window} >> id:guide-corner-back >> label:Groups");
        if t.shows(&back) {
            t.press(&back);
        }
        t.press(&format!("{window} >> id:navigation-rail >> label:Settings"));
        t.press(&format!(
            "{window} >> id:settings-content >> role:tab[Playlists]"
        ));
        t.press(&format!(
            "{window} >> id:settings-content >> text:Manage playlists"
        ));
        t.wait(&format!("{window} >> id:playlists-screen"), 5);
        if projected {
            t.wait(
                &format!(
                    "{window} >> id:playlists-screen >> id:tsx-playlists >> id:playlists-pilot-header"
                ),
                5,
            );
        } else {
            t.gone(
                &format!("{window} >> id:playlists-screen >> id:tsx-playlists"),
                5,
            );
        }
    };

    let open_modal = |t: &mut T, window: &str| {
        t.press(&format!(
            "{window} >> id:playlists-list >> text:Synthetic inspection"
        ));
        if projected {
            t.wait(
                &format!(
                    "{window} >> id:playlists-task >> id:tsx-playlists-modal >> id:playlist-actions-list"
                ),
                5,
            );
        } else {
            t.wait(&format!("{window} >> id:playlist-actions-list"), 5);
        }
    };

    let open_repair = |t: &mut T, window: &str, update_guide: bool| {
        t.press(&format!(
            "{window} >> id:playlist-actions-list >> text:Guide data"
        ));
        t.wait(
            &format!("{window} >> text:Guide data · Synthetic inspection"),
            5,
        );
        if update_guide {
            t.press(&format!("{window} >> text:Update the guide now"));
            t.wait(&format!("{window} >> text:Guide updated"), 15);
        }
        t.press(&format!("{window} >> text:Inspect guide coverage"));
        t.wait(&format!("{window} >> id:guide-inspection-screen"), 5);
        t.wait(
            &format!("{window} >> id:guide-inspection-screen >> text:Synthetic Amber"),
            10,
        );
        t.press(&format!(
            "{window} >> id:guide-inspection-screen >> text:Synthetic Amber >> nth=0"
        ));
        t.wait(
            &format!("{window} >> id:guide-inspection-screen >> text:Synthetic Amber East"),
            10,
        );
        t.press(&format!(
            "{window} >> id:guide-inspection-screen >> text:Synthetic Amber East"
        ));
        t.wait(
            &format!(
                "{window} >> id:guide-inspection-screen >> text:/Synthetic Unmatched Program/"
            ),
            10,
        );
        t.press(&format!(
            "{window} >> id:guide-inspection-screen >> text:Add this guide choice"
        ));
        t.wait(&format!("{window} >> id:guide-repair-screen"), 5);
        if projected {
            t.wait(
                &format!(
                    "{window} >> id:guide-repair-screen >> id:tsx-guide-repair >> id:guide-repair-pilot-panel"
                ),
                5,
            );
        } else {
            t.gone(
                &format!("{window} >> id:guide-repair-screen >> id:tsx-guide-repair"),
                5,
            );
        }
    };

    let window_repair_action = |window: &str, action: &str, label: &str| {
        format!("{window} >> {}", repair_action(projected, action, label))
    };

    // Open peer desktop window (surface 1) while main Guide is focused.
    t.key("mod+n");
    t.wait(&format!("{PEER1} >> id:guide-ui"), 5);

    // Playlists header mounts in both main and peer 1; opening the modal on
    // peer 1 must leave main's modal closed and its header interactive.
    open_playlists(&mut t, MAIN);
    open_playlists(&mut t, PEER1);
    open_modal(&mut t, PEER1);
    t.gone(&format!("{MAIN} >> id:playlist-actions-list"), 5);
    if projected {
        t.wait(
            &format!(
                "{MAIN} >> id:tsx-playlists >> id:playlists-pilot-header >> role:button[Close]"
            ),
            5,
        );
    }

    // Open the same source's modal in main too: both modals coexist independently.
    open_modal(&mut t, MAIN);
    t.wait(&format!("{PEER1} >> id:playlist-actions-list"), 5);

    // Open Guide Repair in both main and peer 1 on the same SourceId.
    open_repair(&mut t, MAIN, true);
    open_repair(&mut t, PEER1, false);

    // Previewing in peer 1 must route ONLY to peer 1; main must remain un-previewed.
    t.press(&window_repair_action(
        PEER1,
        "preview",
        "Preview guide changes",
    ));
    t.gone(
        &format!("{PEER1} >> id:guide-repair-screen >> text:Loading…"),
        10,
    );
    t.wait(
        &window_repair_action(PEER1, "apply", "Apply guide changes"),
        10,
    );
    t.gone(
        &window_repair_action(MAIN, "apply", "Apply guide changes"),
        5,
    );
    t.wait(
        &window_repair_action(MAIN, "preview", "Preview guide changes"),
        5,
    );

    // Teardown peer 1 while Guide Repair is mounted: main stays alive and can
    // still preview independently.
    let closed = t.app.press_window_close("player-window-1");
    t.ok("close peer window while Guide Repair is mounted", closed);
    t.gone(PEER1, 5);
    t.press(&window_repair_action(
        MAIN,
        "preview",
        "Preview guide changes",
    ));
    t.gone(
        &format!("{MAIN} >> id:guide-repair-screen >> text:Loading…"),
        10,
    );
    t.wait(
        &window_repair_action(MAIN, "apply", "Apply guide changes"),
        10,
    );

    // Return main to Guide, open replacement peer window reusing freed surface 1,
    // and verify Playlists, Playlists Modal, and Guide Repair mount and act cleanly.
    let back = t
        .app
        .back_until("main Guide reachable for surface reuse", 8, |screen| {
            screen.matches(&format!("{MAIN} >> id:guide-ui")) == Ok(true)
                && screen.matches(&format!("{MAIN} >> id:settings-screen")) == Ok(false)
        });
    t.ok("back to main Guide", back);
    t.key("mod+n");
    t.wait(&format!("{PEER2} >> id:guide-ui"), 5);
    open_playlists(&mut t, PEER2);
    open_modal(&mut t, PEER2);
    open_repair(&mut t, PEER2, false);
    t.press(&window_repair_action(
        PEER2,
        "preview",
        "Preview guide changes",
    ));
    t.gone(
        &format!("{PEER2} >> id:guide-repair-screen >> text:Loading…"),
        10,
    );
    t.wait(
        &window_repair_action(PEER2, "apply", "Apply guide changes"),
        10,
    );
    let _ = &server;
}
