//! Synthetic launcher for the actual Patina App, including its guide/context menu.
//! Its storage is the isolated `HOME` (`LOCALAPPDATA` on Windows) the
//! launcher gives it, with a test database key: never the viewer's own.
//! On Windows it keeps its console, where its log and any panic show.

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[path = "support/preview_source.rs"]
mod preview_source;

/// The isolated home the launcher passes (`LOCALAPPDATA` on Windows).
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn home() -> std::path::PathBuf {
    let var = if cfg!(windows) {
        "LOCALAPPDATA"
    } else {
        "HOME"
    };
    std::path::PathBuf::from(std::env::var_os(var).expect("an isolated home"))
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn main() -> impl std::process::Termination {
    iptv_app::install_test_key([0x54; 32]);
    if std::env::args().any(|a| a == "seed") {
        use iptv_providers::{
            SecretUrl,
            model::{M3uSourceConfig, Source, SourceConfig},
        };
        use iptv_store_sqlite::{DatabaseKey, SourcePolicy, Store};
        let root = home().join(if cfg!(windows) {
            "Patina"
        } else if cfg!(target_os = "macos") {
            "Library/Application Support/iptv-rs"
        } else {
            ".local/share/iptv-rs"
        });
        std::fs::create_dir_all(&root).unwrap();
        // Where the launcher serves the synthetic streams; tools/ui-shot.py
        // picks a free port so several previews can run at once.
        let port = std::env::var("PATINA_PREVIEW_PORT").unwrap_or_else(|_| "18091".into());
        let origin = format!("http://127.0.0.1:{port}");
        let mut store = Store::open_encrypted(
            root.join("iptv.sqlite"),
            &DatabaseKey::from_bytes([0x54; 32]),
        )
        .unwrap();
        let source = store
            .add_source(&Source {
                name: "Generated demo".into(),
                config: SourceConfig::M3u(M3uSourceConfig {
                    location: SecretUrl::new(format!("{origin}/generated.m3u")),
                    user_agent: None,
                    referrer: None,
                    origin: None,
                }),
            })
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
        let sports = std::env::var_os("PATINA_SPORTS_PREVIEW").is_some();
        let mut text = String::from("#EXTM3U\n");
        let channels = if sports {
            ["Local A", "Local B", "Local C"]
        } else {
            ["Synthetic One", "Synthetic Two", "Synthetic Three"]
        };
        for (i, name) in channels.iter().enumerate() {
            let station = if sports {
                let id = ["a", "b", "c"][i];
                format!(" tvg-id=\"{id}\"")
            } else {
                String::new()
            };
            text.push_str(&format!(
                "#EXTINF:-1{station} group-title=\"Generated\",{name}\n{origin}/ch{i}/index.m3u8\n"
            ));
        }
        for (group_index, group) in ["Documentaries", "Music", "Sports"].iter().enumerate() {
            for index in 0..12 {
                let stream = index % 3;
                let channel = index + 1;
                text.push_str(&format!(
                    "#EXTINF:-1 group-title=\"{group}\",{group} {channel:02}\n\
                     {origin}/ch{stream}/index.m3u8?group={group_index}&channel={channel}\n"
                ));
            }
        }
        let parsed = iptv_providers::m3u::parse_m3u(&text);
        store
            .replace_catalog(source, &parsed.groups, &parsed.channels.items, &[], &[])
            .unwrap();
        let sample_time = 1_791_000_000;
        for group in &parsed.groups {
            let members = parsed
                .channels
                .items
                .iter()
                .filter(|channel| channel.groups.contains(&group.id));
            for (index, (channel, minutes)) in members.zip([45, 15, 90]).enumerate() {
                store
                    .add_channel_watch_time(source, &channel.id, minutes * 60_000)
                    .unwrap();
                store
                    .record_watch(
                        source,
                        &channel.id,
                        iptv_providers::model::ContentKind::Live,
                        sample_time + index as i64,
                        None,
                    )
                    .unwrap();
            }
        }
        if sports {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("the preview clock is after the Unix epoch")
                .as_secs() as i64;
            let guide = home().join("sports.xml");
            let mut xml = iptv_app::generated_sports_guide(now);
            if std::env::var_os("PATINA_PREVIEW_STYLIZED").is_some() {
                xml = xml.replace(
                    "Northport vs Lake City</title><category>NBA</category><live/>",
                    "Northport vs Lake City ᴸᶦᵛᵉ</title><category>NBA</category>",
                );
            }
            std::fs::write(&guide, xml).unwrap();
            store
                .set_guide_sources(
                    source,
                    &[iptv_store_sqlite::GuideSource {
                        feed: iptv_epg::FeedId(408),
                        provider_index: None,
                        url: SecretUrl::new(guide.to_string_lossy()),
                        name: Some("Generated Sports guide".into()),
                        enabled: true,
                        shift_minutes: 0,
                    }],
                )
                .unwrap();
        }
        store.set_active_source(source).unwrap();
        let keys: Vec<_> = parsed
            .channels
            .items
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        std::fs::write(
            home().join("demo-channel-keys.json"),
            serde_json::to_vec(&keys).unwrap(),
        )
        .unwrap();

        let mut settings = iptv_settings::Settings::new();
        // One stream per player window and the main player: the synthetic
        // playlist allows three at once, as the scenarios' fixtures do.
        // Streams at once is one global setting (#482).
        settings
            .set("playlists.max_connections", iptv_settings::Value::Int(3))
            .unwrap();
        if std::env::var_os("PATINA_GUIDE_WINDOW_WALKTHROUGH").is_none() {
            settings
                .set(
                    iptv_settings::keys::RESUME_LAST_CHANNEL.as_str(),
                    iptv_settings::Value::Bool(false),
                )
                .unwrap();
        }
        // A picture of a state the defaults do not show (`tools/ui-shot.py`
        // passes the environment through): `PATINA_PREVIEW_SETTINGS` holds
        // comma-separated `key=value` pairs (`true` and `false` are
        // switches, anything else a choice), and `PATINA_PREVIEW_FAVORITES`
        // makes that many channels favorites, every third from the first.
        if let Ok(pairs) = std::env::var("PATINA_PREVIEW_SETTINGS") {
            for pair in pairs.split(',').filter(|pair| !pair.trim().is_empty()) {
                let (key, value) = pair.split_once('=').expect("key=value");
                let value = match value.trim() {
                    "true" => iptv_settings::Value::Bool(true),
                    "false" => iptv_settings::Value::Bool(false),
                    other => iptv_settings::Value::choice(other),
                };
                settings.set(key.trim(), value).unwrap();
            }
        }
        let favorites = std::env::var("PATINA_PREVIEW_FAVORITES")
            .ok()
            .and_then(|count| count.parse::<usize>().ok())
            .unwrap_or(0);
        for channel in parsed.channels.items.iter().step_by(3).take(favorites) {
            store.set_favorite(source, &channel.id, true).unwrap();
        }
        std::fs::write(root.join("settings.json"), settings.to_json_string()).unwrap();
        std::fs::write(
            root.join(format!("last_channel-{}", source.0)),
            parsed.channels.items[0].id.as_str(),
        )
        .unwrap();
        // tools/ui-shot.py reads this: a preview built before it could be
        // told its port would play from whatever listens on the old one.
        println!("seeded {origin}");
        std::process::exit(0);
    }
    env_logger::init();
    // A scripted capture (tools/ui-shot.py) must not look for cast devices
    // on the viewer's network, nor picture their names.
    if std::env::var_os("PATINA_PREVIEW_NO_CAST").is_some() {
        iptv_app::remove_test_network_cast_port();
    }
    #[cfg(target_os = "linux")]
    use nsh_platform_linux as platform;
    #[cfg(target_os = "macos")]
    use nsh_platform_macos as platform;
    #[cfg(windows)]
    use nsh_platform_windows as platform;
    platform::set_components(iptv_app::components);
    let source = match preview_source::app_source(|| platform::Root::of::<iptv_app::App>()) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };
    platform::run_app(
        source,
        platform::AppOptions {
            title: "Patina · Guide window prototype".into(),
            app_id: "com.hantekllc.iptvrs.guidepreview".into(),
            size: (1280, 850),
            ..Default::default()
        },
    )
}
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn main() {
    eprintln!("This prototype runs on Linux, macOS and Windows.");
}
