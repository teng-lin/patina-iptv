//! Read-only guide inspection uses off-screen sources and retained feed samples.
use crate::AppHeadlessExt;
use crate::support::{self, Server, T};
use iptv_epg::FeedId;
use iptv_providers::{
    SecretUrl,
    model::{M3uSourceConfig, Source, SourceConfig},
};
use iptv_store_sqlite::{GuideSource, SourcePolicy};
use nsh_core::{Size, element::Root, prelude::*};
use nsh_engine::EngineConfig;

#[test]
fn inspect_offscreen_source_and_unmatched_samples_without_changing_saved_choices() {
    let Some(home) = isolated!() else {
        return;
    };
    let directory = crate::isolated::data_dir(home.path());
    std::fs::create_dir_all(&directory).unwrap();
    let extra_names: Vec<_> = (0..60)
        .map(|index| {
            (
                format!("extra.{index:03}"),
                format!("Synthetic Extra {index:03}"),
            )
        })
        .collect();
    let mut extra: Vec<_> = extra_names
        .iter()
        .map(|(id, name)| (id.as_str(), name.as_str(), "Synthetic Extra Page Program"))
        .collect();
    extra.push(("extra.north", "Synthetic Extra", "Synthetic Extra Program"));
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
                ],
            ),
        ),
        ("/extra.xml", support::guide(support::now(), &extra)),
    ]);
    let mut store = crate::isolated::open_database(directory.join("iptv.sqlite")).unwrap();
    let mut sources = Vec::new();
    for (name, channel) in [
        ("Synthetic viewer", "Synthetic Viewer"),
        ("Synthetic inspection", "Synthetic Amber"),
    ] {
        let playlist = format!(
            "#EXTM3U\n#EXTINF:-1 tvg-id=\"amber.main\" group-title=\"Generated\",{channel}\nhttp://stream.example.test/generated\n"
        );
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
        .set("epg.update", iptv_settings::Value::choice("on_request"))
        .unwrap();
    std::fs::write(directory.join("settings.json"), settings.to_json_string()).unwrap();
    let mut t = T::new_controlled(EngineConfig {
        viewport: Size::new(px(1920.0), px(1080.0)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    });
    t.wait("text:/Synthetic Viewer/", 10);
    let opened = t.app.open_playlist_actions("Synthetic viewer");
    t.ok("Synthetic viewer's actions", opened);
    t.press("text:Show this playlist");
    let closed = t.app.close_settings();
    t.ok("settings closed", closed);
    t.gone("id:guide-row >> text:Synthetic Amber", 10);
    t.wait("text:Synthetic Viewer", 10);
    let opened = t.app.open_playlist_actions("Synthetic inspection");
    t.ok("Synthetic inspection's actions", opened);
    t.press("text:Guide data");
    t.wait("text:Guide data · Synthetic inspection", 5);
    t.press("text:Update the guide now");
    t.wait("text:Guide updated", 15);
    t.press("text:Inspect guide coverage");
    t.wait("id:guide-inspection-screen", 5);
    t.gone("id:guide-inspection-screen >> text:Loading…", 10);
    t.wait("id:guide-inspection-screen >> text:Synthetic Amber", 10);
    t.press("id:guide-inspection-screen >> text:Synthetic Amber >> nth=0");
    t.gone("id:guide-inspection-screen >> text:Loading…", 10);
    t.wait(
        "id:guide-inspection-screen >> text:Synthetic Amber East",
        10,
    );
    t.press("id:guide-inspection-screen >> text:Synthetic Amber East");
    t.wait(
        "id:guide-inspection-screen >> text:/Synthetic Unmatched Program/",
        10,
    );
    server.set(
        "/guide.xml",
        support::guide(
            support::now(),
            &[("amber.east", "Synthetic Amber East", "Changed After Probe")],
        ),
    );
    t.key("backspace");
    t.gone("id:guide-inspection-screen >> text:Loading…", 10);
    t.wait(
        "id:guide-inspection-screen >> text:Synthetic Amber East",
        10,
    );
    t.press("id:guide-inspection-screen >> text:Synthetic Amber East");
    t.wait(
        "id:guide-inspection-screen >> text:/Synthetic Unmatched Program/",
        10,
    );
    assert!(!t.shows("text:/Changed After Probe/"));
    // Close returns to the original source screen; reopening starts a fresh request namespace.
    for _ in 0..3 {
        t.key("backspace");
    }
    t.gone("id:guide-inspection-screen", 5);
    t.press("text:Inspect guide coverage");
    t.gone("id:guide-inspection-screen >> text:Loading…", 10);
    t.wait(
        "id:guide-inspection-screen >> text:Inspect a guide link",
        10,
    );
    t.enter("Amber");
    t.gone("id:guide-inspection-screen >> text:Loading…", 10);
    t.wait("id:guide-inspection-screen >> text:Synthetic Amber", 10);
    t.press("id:guide-inspection-screen >> text:Inspect a guide link");
    t.enter(&server.url("/extra.xml"));
    t.gone("id:guide-inspection-screen >> text:Loading…", 10);
    t.wait("id:guide-inspection-screen >> text:Synthetic Extra 000", 10);
    // The previous audit's filter must not poison the staged continuation cursor.
    for _ in 0..6 {
        t.key("pagedown");
    }
    for _ in 0..3 {
        t.key("down");
    }
    // Focused actions must actually be mounted inside the list viewport;
    // activating an offscreen row by its retained identity alone is not enough.
    let nodes = t.app.screen().layout_nodes();
    let next = nodes
        .iter()
        .find(|node| {
            !node.hidden
                && node
                    .text
                    .as_ref()
                    .is_some_and(|text| text.text.text == "Next")
        })
        .expect("keyboard focus reveals the Next row");
    let mut parent = next.parent;
    let viewport = loop {
        let node = nodes.iter().find(|node| node.id == parent).unwrap();
        if node.scroll.is_some() {
            break node.bounds;
        }
        assert_ne!(node.parent, parent, "Next belongs to a scrolling list");
        parent = node.parent;
    };
    assert!(
        next.bounds.origin.y.0 >= viewport.origin.y.0
            && next.bounds.origin.y.0 + next.bounds.size.height.0
                <= viewport.origin.y.0 + viewport.size.height.0,
        "the focused Next row is visible inside its viewport"
    );
    t.key("return");
    t.wait("text:Synthetic Extra 050", 10);
    assert!(!t.shows("text:Guide evidence changed; inspect again"));
    t.press("text:Synthetic Extra >> nth=0");
    t.wait("text:/Synthetic Extra Program/", 10);
    let store = crate::isolated::open_database(directory.join("iptv.sqlite")).unwrap();
    assert_eq!(store.active_source().unwrap(), Some(sources[0]));
    assert!(store.epg_overrides(sources[1]).unwrap().is_empty());
    assert_eq!(
        store.guide_sources(sources[1]).unwrap().len(),
        1,
        "supplied feed remains a probe"
    );
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_guide_inspect_renders_tsx_info_navigation_covered_and_remount() {
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_none() {
        assert!(
            std::env::var_os("PATINA_LAB_SLOTS").is_none(),
            "PATINA_LAB_SLOTS=1 requires PATINA_MIXED_BUNDLE; refusing silent skip"
        );
        return;
    }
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
    let mut sources = Vec::new();
    for (name, channel) in [
        ("Synthetic viewer", "Synthetic Viewer"),
        ("Synthetic inspection", "Synthetic Amber"),
    ] {
        let playlist = format!(
            "#EXTM3U\n#EXTINF:-1 tvg-id=\"amber.main\" group-title=\"Generated\",{channel}\nhttp://stream.example.test/generated\n"
        );
        let path = home.path().join(format!("mixed_{}.m3u", sources.len()));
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
        .set("epg.update", iptv_settings::Value::choice("on_request"))
        .unwrap();
    std::fs::write(directory.join("settings.json"), settings.to_json_string()).unwrap();

    let mut config = EngineConfig {
        viewport: Size::new(px(1920.0), px(1080.0)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    assert!(
        crate::headless::mount_mixed_bundle(&mut config),
        "PATINA_MIXED_BUNDLE must be mounted"
    );
    let mut t = T::new_controlled(config);
    t.wait("text:/Synthetic Viewer/", 10);

    // Inspect the offscreen source while keeping Synthetic Viewer active.
    let opened = t.app.open_playlist_actions("Synthetic inspection");
    t.ok("Synthetic inspection's actions", opened);
    t.press("text:Guide data");
    t.wait("text:Guide data · Synthetic inspection", 5);
    t.press("text:Update the guide now");
    t.wait("text:Guide updated", 15);
    t.press("text:Inspect guide coverage");

    // TSX panel mounts inside guide-inspection-screen with read-only info and Close button.
    t.wait(
        "id:guide-inspection-screen >> id:tsx-guide-inspect >> id:guide-inspect-title",
        5,
    );
    t.gone("id:tsx-guide-inspect >> id:guide-inspect-busy", 10);
    t.wait("id:tsx-guide-inspect >> id:guide-inspect-window", 5);
    t.wait("id:tsx-guide-inspect >> id:guide-inspect-disclaimer", 5);
    t.wait("id:tsx-guide-inspect >> id:guide-inspect-close", 5);
    assert!(
        !t.shows("id:tsx-guide-inspect >> id:guide-inspect-back"),
        "Audit root must not show Back button"
    );

    // Native virtualized list rows remain interactive and navigate into Candidates.
    t.wait("id:guide-inspection-screen >> text:Synthetic Amber", 10);
    t.press("id:guide-inspection-screen >> text:Synthetic Amber >> nth=0");
    t.gone("id:tsx-guide-inspect >> id:guide-inspect-busy", 10);
    t.wait("id:tsx-guide-inspect >> id:guide-inspect-current", 10);
    t.wait(
        "id:tsx-guide-inspect >> text:/Current: Synthetic Main Program/",
        10,
    );
    t.wait("id:tsx-guide-inspect >> id:guide-inspect-back", 5);

    // Navigate back via the TSX Back affordance.
    t.press("id:tsx-guide-inspect >> id:guide-inspect-back");
    t.gone("id:tsx-guide-inspect >> id:guide-inspect-back", 5);
    t.wait(
        "id:guide-inspection-screen >> text:Inspect a guide link",
        10,
    );

    // Entering a link with a secret query parameter must not leak into TSX.
    t.press("id:guide-inspection-screen >> text:Inspect a guide link");
    t.wait("id:guide-inspection-link", 5);
    let typed = t.app.type_text(
        "id:guide-inspection-link",
        "https://acct:secret@example.test/epg.xml?token=confidential-tok",
    );
    t.ok("typed confidential link", typed);
    t.wait("id:tsx-guide-inspect >> id:guide-inspect-back", 5);
    assert!(!t.shows("id:tsx-guide-inspect >> text:/confidential-tok/"));
    assert!(!t.shows("id:tsx-guide-inspect >> text:/example\\.test/"));
    t.press("id:tsx-guide-inspect >> id:guide-inspect-back");
    // First back from Link dismisses typing; second back returns to Audit.
    t.press("id:tsx-guide-inspect >> id:guide-inspect-back");
    t.gone("id:tsx-guide-inspect >> id:guide-inspect-back", 5);

    // Covering overlay (GuideRepair history) keeps TSX header mounted (no layout jump)
    // while fencing interactive Close/Back controls; closing it restores Close.
    t.press("id:guide-inspection-screen >> text:Recent guide repairs");
    t.wait("id:tsx-guide-inspect >> id:guide-inspect-pilot-header", 5);
    t.gone("id:tsx-guide-inspect >> id:guide-inspect-close", 5);
    t.key("backspace");
    t.wait("id:tsx-guide-inspect >> id:guide-inspect-close", 5);

    // Close via TSX Close affordance and remount cleanly.
    t.press("id:tsx-guide-inspect >> id:guide-inspect-close");
    t.gone("id:guide-inspection-screen", 5);
    t.press("text:Inspect guide coverage");
    t.wait("id:tsx-guide-inspect >> id:guide-inspect-title", 5);
    t.gone("id:tsx-guide-inspect >> id:guide-inspect-busy", 10);
    t.press("id:tsx-guide-inspect >> id:guide-inspect-close");
    t.gone("id:guide-inspection-screen", 5);

    let store = crate::isolated::open_database(directory.join("iptv.sqlite")).unwrap();
    assert_eq!(store.active_source().unwrap(), Some(sources[0]));
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_guide_sources_renders_tsx_header_actions_modal_cover_and_dismissal() {
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_none() {
        assert!(
            std::env::var_os("PATINA_LAB_SLOTS").is_none(),
            "PATINA_LAB_SLOTS=1 requires PATINA_MIXED_BUNDLE; refusing silent skip"
        );
        return;
    }
    let Some(home) = isolated!() else {
        return;
    };
    let directory = crate::isolated::data_dir(home.path());
    std::fs::create_dir_all(&directory).unwrap();
    let server = Server::start(&[(
        "/guide.xml",
        support::guide(
            support::now(),
            &[("amber.main", "Synthetic Amber", "Synthetic Main Program")],
        ),
    )]);
    let mut store = crate::isolated::open_database(directory.join("iptv.sqlite")).unwrap();
    let playlist = "#EXTM3U\n#EXTINF:-1 tvg-id=\"amber.main\" group-title=\"Generated\",Synthetic Amber\nhttp://stream.example.test/generated\n";
    let path = home.path().join("sources_mixed.m3u");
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
                url: SecretUrl::new(format!(
                    "{}?token=secret-query-tok",
                    server.url("/guide.xml")
                )),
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
    assert!(
        crate::headless::mount_mixed_bundle(&mut config),
        "PATINA_MIXED_BUNDLE must be mounted"
    );
    let mut t = T::new_controlled(config);
    t.wait("text:/Synthetic Amber/", 10);

    let opened = t.app.open_playlist_actions("Synthetic inspection");
    t.ok("Synthetic inspection's actions", opened);
    t.press("text:Guide data");

    // TSX header mounts inside guide-sources-screen with title, hint, and Close.
    t.wait(
        "id:app-ui >> id:guide-sources-screen >> id:tsx-guide-sources >> id:guide-sources-title",
        5,
    );
    t.wait(
        "id:app-ui >> id:tsx-guide-sources >> id:guide-sources-hint",
        5,
    );
    t.wait(
        "id:app-ui >> id:tsx-guide-sources >> id:guide-sources-close",
        5,
    );

    // Native edit sheet (+ Add a guide source) keeps TSX header mounted while fencing Close.
    t.press("id:app-ui >> id:guide-data-list >> text:+ Add a guide source");
    t.wait(
        "id:app-ui >> id:tsx-guide-sources >> id:guide-sources-pilot-header",
        5,
    );
    t.gone(
        "id:app-ui >> id:tsx-guide-sources >> id:guide-sources-close",
        5,
    );
    t.press("id:app-ui >> id:guide-sources-screen >> text:Cancel");
    t.wait(
        "id:app-ui >> id:tsx-guide-sources >> id:guide-sources-close",
        5,
    );

    // Tapping a native source row opens the TSX Actions modal with minimized URL (no path/query leakage).
    t.press("id:guide-data-list >> text:1.  Synthetic guide");
    t.wait("id:tsx-guide-sources-modal >> id:guide-source-actions", 5);
    t.wait(
        "id:tsx-guide-sources-modal >> text:/127\\.0\\.0\\.1:\\d+\\/…/",
        5,
    );
    assert!(
        !t.shows("id:tsx-guide-sources-modal >> text:/secret-query-tok/")
            && !t.shows("id:tsx-guide-sources-modal >> text:/guide\\.xml/")
            && !t.shows("id:tsx-guide-sources-modal >> text:/token=/"),
        "TSX modal must never leak URL path or query parameters"
    );
    t.gone("id:tsx-guide-sources >> id:guide-sources-close", 5);

    // Switch off via TSX modal action and dismiss via backdrop.
    t.press("id:guide-source-actions >> text:Switch off");
    t.wait("id:guide-source-actions >> text:Switch on", 5);
    let dismissed = t.app.press_at(
        "id:guide-sources-backdrop",
        nsh_core::Point::new(px(12.0), px(12.0)),
    );
    t.ok("dismiss modal via backdrop", dismissed);
    t.gone("id:guide-source-actions", 5);
    t.wait("id:tsx-guide-sources >> id:guide-sources-close", 5);
    t.wait("id:guide-data-list >> text:Off", 5);

    // Clear modal opens in TSX and Cancel returns cleanly to list.
    t.press("id:guide-data-list >> text:Delete stored guide data");
    t.wait("id:tsx-guide-sources-modal >> id:guide-source-clear", 5);
    t.press("id:guide-source-clear-cancel");
    t.gone("id:guide-source-clear", 5);
    t.wait("id:tsx-guide-sources >> id:guide-sources-close", 5);

    // Opening Guide Inspection covers Guide Sources: TSX header stays mounted (no layout jump)
    // while Close is fenced; closing Guide Inspection restores Close.
    t.press("id:guide-data-list >> text:Inspect guide coverage");
    t.wait("id:tsx-guide-inspect >> id:guide-inspect-title", 5);
    t.wait("id:tsx-guide-sources >> id:guide-sources-pilot-header", 5);
    t.gone("id:tsx-guide-sources >> id:guide-sources-close", 5);
    t.press("id:tsx-guide-inspect >> id:guide-inspect-close");
    t.gone("id:guide-inspection-screen", 5);
    t.wait("id:tsx-guide-sources >> id:guide-sources-close", 5);

    // Close Guide Sources via TSX Close.
    t.press("id:app-ui >> id:tsx-guide-sources >> id:guide-sources-close");
    t.gone("id:app-ui >> id:guide-sources-screen", 5);
}
