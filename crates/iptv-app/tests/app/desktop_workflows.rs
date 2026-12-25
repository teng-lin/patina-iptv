//! The desktop's everyday viewing workflows (#89, `docs/interaction.md`):
//! the wheel and right-click over the guide, the channel list, the poster
//! grid and recordings; context menus for guide actions and visible ⋯ controls in lists; keyboard
//! shortcuts that never reach into a text field or another window's
//! player; presentation changes (window full screen, resizing, display
//! scale) that open no stream; and one contract for closing the main
//! window while players and the recorder run.
//!
//! Synthetic data only: a generated 40-channel playlist, a generated
//! on-demand catalog on a local mock server and generated recordings.

use crate::AppHeadlessExt;
use crate::recorded::Recorded;
use std::collections::HashMap;
use std::time::Duration;

use crate::headless::Headless;
use crate::personalization::step;
use crate::support::Server;
use iptv_providers::{
    HttpResponse, Secret,
    model::{Source, SourceConfig, XtreamCredentials},
};
use iptv_settings::Value as Setting;
use nsh_core::{
    Command, EventKind, EventPayload, MountItem, NodeId, Point, PointerEvents, Size,
    desktop::DesktopCommand,
    element::Root,
    platform::{Idiom, Os},
    prelude::*,
};
use nsh_engine::EngineConfig;
use serde_json::{Value, json};

const SWITCH_DELAY: Duration = Duration::from_millis(500);
const CHANNELS: usize = 40;
const MOVIES: usize = 48;
const RECORDINGS: usize = 36;

pub(crate) fn channel(i: usize) -> String {
    format!("Desk {i:02}")
}

/// Player props, window titles and quit requests from the same batch.
#[derive(Clone, Default, Debug)]
pub(crate) struct Desktop {
    props: HashMap<NodeId, HashMap<String, Value>>,
    // Retain the history even if a later batch restores the original source.
    source_changes: HashMap<NodeId, usize>,
    pub(crate) badge_accessibility: [Option<bool>; 3],
    pub(crate) pip_pointer: HashMap<NodeId, (PointerEvents, Option<bool>)>,
    titles: HashMap<String, String>,
    quit: bool,
    list_text_icons: std::collections::HashSet<NodeId>,
}

pub(crate) type Observed = Recorded<Desktop>;

impl Desktop {
    /// Surface `surface`'s player, named by its `popupSurface` routing
    /// prop (`video.rs`), which the player windows need.
    pub(crate) fn player(&self, surface: usize) -> Option<NodeId> {
        self.props
            .iter()
            .find(|(_, v)| v.get("popupSurface") == Some(&json!(surface)))
            .map(|(id, _)| *id)
    }

    pub(crate) fn prop(&self, surface: usize, name: &str) -> Value {
        let Some(id) = self.player(surface) else {
            return Value::Null;
        };
        self.props[&id].get(name).cloned().unwrap_or(Value::Null)
    }

    pub(crate) fn has_published_source(&self, surface: usize) -> bool {
        self.player(surface).is_some_and(|id| {
            self.props
                .get(&id)
                .and_then(|values| values.get("source"))
                .is_some_and(|source| !source.is_null())
        })
    }

    pub(crate) fn title(&self, window: &str) -> String {
        self.titles.get(window).cloned().unwrap_or_default()
    }
}

/// Set to minimize the main window from inside the engine thread.
static MINIMIZE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The app, with a way to minimize its main window in headless tests.
#[component]
fn WindowHarness() -> impl IntoElement {
    let _timer = set_interval(Duration::from_millis(10), move || {
        if MINIMIZE.swap(false, std::sync::atomic::Ordering::SeqCst) {
            iptv_app::minimize_main_window_for_test();
        }
    });
    <iptv_app::App as nsh_core::element::Component>::element(())
}

/// Waits until the main window reaches `visible`.
fn wait_main_visible(app: &mut Headless, visible: bool) {
    let deadline =
        std::time::Instant::now() + crate::isolated::scaled_duration(Duration::from_secs(5));
    while app
        .window_state("main")
        .unwrap()
        .is_none_or(|window| window.visible != visible)
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the main window did not become visible={visible}"
        );
        app.settle();
        step(app.wait(Duration::from_millis(5)));
    }
}

/// Shows the hidden main window again via `WindowEvent::Reopen` and waits until it is visible.
fn reopen(app: &mut Headless) {
    step(app.reopen());
    wait_main_visible(app, true);
}

pub(crate) struct Fixture {
    pub(crate) app: Headless,
    pub(crate) seen: Observed,
    _server: Server,
    // Dropped last: it stops the scenario's recorder.
    _home: crate::isolated::Home,
}

/// A desktop window on Linux with a generated Xtream playlist: 40 live
/// channels in two groups, 48 movies, and 36 scheduled recordings.
pub(crate) fn start(
    home: crate::isolated::Home,
    settings: impl FnOnce(&mut iptv_settings::Settings),
) -> Fixture {
    start_with(home, settings, 3, RECORDINGS)
}

/// Search filters require an indexed program, even if the query has no hits.
#[cfg(feature = "mixed-pilot")]
pub(crate) fn start_with_search_guide(home: crate::isolated::Home) -> Fixture {
    let xml = crate::support::guide(
        crate::support::now(),
        &[("desk", "Desk 01", "Generated bulletin")],
    );
    start_with_desk_guide(home, xml)
}

#[cfg(feature = "mixed-pilot")]
pub(crate) fn start_with_desk_guide(home: crate::isolated::Home, xml: String) -> Fixture {
    let guide = home.path().join("desktop-search-guide.xml");
    std::fs::write(&guide, xml).unwrap();
    let mut fixture = start_with_store(
        home,
        |_| {},
        3,
        0,
        Os::Linux,
        move |store| {
            let source = store.active_source().unwrap().unwrap();
            store
                .set_guide_sources(
                    source,
                    &[iptv_store_sqlite::GuideSource {
                        feed: iptv_epg::FeedId(1001),
                        provider_index: None,
                        url: iptv_providers::SecretUrl::new(guide.to_string_lossy()),
                        name: None,
                        enabled: true,
                        shift_minutes: 0,
                    }],
                )
                .unwrap();
        },
    );
    step(fixture.app.wait_for_import("text:/^Generated bulletin/"));
    fixture
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn guide_lookahead_keeps_the_playing_stream() {
    let Some(home) = isolated!() else { return };
    check_guide_lookahead(home, None);
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_guide_lookahead_keeps_the_playing_stream() {
    let Ok(design) = std::env::var("PATINA_TEST_VIEW") else {
        return;
    };
    let Some(home) = isolated!() else { return };
    check_guide_lookahead(home, Some(&design));
}

#[cfg(feature = "mixed-pilot")]
fn row_of(prefix: &str) -> String {
    format!("id:{prefix}-guide-0")
}

#[cfg(feature = "mixed-pilot")]
fn check_guide_lookahead(home: crate::isolated::Home, design: Option<&str>) {
    // A 30-minute step must land inside the second listing even when the
    // guide rounds the cursor down to a whole minute.
    let now = crate::support::now() - 15 * 60;
    let current = crate::support::guide(now, &[("desk", "Desk 01", "Generated bulletin")]);
    // Keep the extra hour step in Built-in inside Later bulletin.
    let later_hours = if design.is_none() { 2 } else { 1 };
    let xml = format!(
        "{}<programme channel=\"desk\" start=\"{}\" stop=\"{}\"><title>Later bulletin</title></programme></tv>",
        current.strip_suffix("</tv>").unwrap(),
        iptv_epg::format_xmltv_time(now + 1800),
        iptv_epg::format_xmltv_time(now + 1800 + later_hours * 3600),
    );
    let mut fixture = start_with_desk_guide(home, xml);
    let app = &mut fixture.app;
    let seen = &fixture.seen;
    // Both listings can already be visible. Match the primary programme in
    // the station button, never a title in the trailing "Next" description.
    let later = if let Some(prefix) = design {
        let row = format!("id:{prefix}-guide-0");
        step(
            app.wait_outside("stored guide adopted", Duration::from_secs(20), || {
                iptv_app::startup::marked("guide window shown")
            }),
        );
        step(app.wait_for(&row));
        let button = crate::personalization::first_row_button(app, prefix);
        click(app, &button);
        step(app.run_for(SWITCH_DELAY));
        seen.wait(app, "selected channel plays", Duration::from_secs(5), |s| {
            iptv_app::player_has_source(0) && main_stream(s).ends_with("/1.m3u8")
        });
        if video_full_screen(app) {
            step(app.back());
        }
        step(app.wait_for(&row));
        // Back can restore Home. Its preview and the guide share programme
        // labels, so require the actual timeline before navigating.
        let open = format!("id:{prefix}-home-guide");
        if app.screen().matches(&open).unwrap() {
            click(app, &open);
        }
        step(app.wait_for(&format!("id:{prefix}-home-open")));
        step(app.wait_for(&format!("{row} >> text:Generated bulletin")));
        "role:button[/^Desk 01[ ,·]+Later bulletin/]"
    } else {
        play_then_guide(app, seen, 1);
        step(app.wait_for("id:guide-header >> text:Generated bulletin"));
        "id:guide-header >> text:Later bulletin"
    };
    let playing = seen.wait(app, "live preview", Duration::from_secs(5), |s| {
        iptv_app::player_has_source(0) && main_stream(s).ends_with("/1.m3u8")
    });
    let player = playing.player(0).unwrap();
    let changes = playing.source_changes[&player];
    let opens = iptv_app::player_opens(0);
    let tunes = iptv_app::tune_requests(0);

    if let Some(prefix) = design {
        // A timeline without step buttons moves by key or wheel, as here.
        let button = format!("id:{prefix}-guide-later");
        if app.screen().matches(&button).unwrap() {
            step(app.press(&button));
        } else {
            step(app.wheel(&row_of(prefix), Point::new(px(50.0), px(0.0))));
        }
    } else {
        step(app.press_key("right"));
    }
    step(app.wait_for(later));
    // Cross the pending switch deadline after the new focus is acknowledged.
    step(app.run_for(SWITCH_DELAY));
    assert!(app.screen().matches(later).unwrap());
    if design.is_none() {
        assert!(
            app.screen()
                .matches("id:guide-header >> text:Desk 01")
                .unwrap()
        );
    }
    assert!(!video_full_screen(app));
    let assert_stream = || {
        assert!(iptv_app::player_has_source(0));
        assert_eq!(iptv_app::tune_requests(0), tunes);
        assert_eq!(iptv_app::player_opens(0), opens);
        seen.never("lookahead replaced or interrupted the stream", |s| {
            s.player(0) != Some(player)
                || s.source_changes.get(&player) != Some(&changes)
                || main_stream(s) != main_stream(&playing)
        });
    };
    assert_stream();

    if design.is_none() {
        // Right can change the programme without moving the ruler far
        // enough to offer Now. Shift the window by an hour as well.
        step(app.press_key("shift+right"));
        let now_button = "id:guide-ui >> role:button[Now]";
        let current_title = "id:guide-header >> text:Generated bulletin";
        step(app.wait_for(now_button));
        assert!(app.screen().matches(later).unwrap());
        step(app.press(now_button));
        step(app.wait_for(current_title));
        step(app.wait_for_gone(now_button, Duration::from_secs(5)));
        step(app.run_for(SWITCH_DELAY));
        assert!(app.screen().matches(current_title).unwrap());
        assert!(!video_full_screen(app));
        assert_stream();

        // A stale future selection would open details instead of the live preview.
        step(app.press_key("enter"));
        assert!(video_full_screen(app), "Enter expands the playing channel");
        assert_stream();
    }
}

/// A controlled desktop fixture with an explicit account stream allowance.
pub(crate) fn start_controlled(
    home: crate::isolated::Home,
    streams: i64,
    settings: impl FnOnce(&mut iptv_settings::Settings),
) -> Fixture {
    start_with(home, settings, streams, RECORDINGS)
}

/// The same synthetic fixture with no recordings: closing its last window
/// quits.
fn start_without_recordings(home: crate::isolated::Home) -> Fixture {
    start_with(home, |_| {}, 3, 0)
}

fn start_with(
    home: crate::isolated::Home,
    settings: impl FnOnce(&mut iptv_settings::Settings),
    streams: i64,
    recordings: usize,
) -> Fixture {
    start_with_store(home, settings, streams, recordings, Os::Linux, |_| {})
}

fn start_with_store(
    home: crate::isolated::Home,
    settings: impl FnOnce(&mut iptv_settings::Settings),
    streams: i64,
    recordings: usize,
    os: Os,
    prepare_store: impl FnOnce(&mut iptv_store_sqlite::Store),
) -> Fixture {
    let server = Server::start(&[(
        "/player_api.php",
        r#"{"info": {"name": "Generated Voyage"}, "episodes": {}}"#.into(),
    )]);
    let root = home.data_dir();
    std::fs::create_dir_all(&root).unwrap();
    let mut values = iptv_settings::Settings::new();
    values
        .set("general.resume_last_channel", Setting::Bool(false))
        .unwrap();
    values.set("guide.autoplay", Setting::Bool(false)).unwrap();
    settings(&mut values);
    let mut store = crate::isolated::open_database(root.join("iptv.sqlite")).unwrap();
    let source = store
        .add_source(&Source {
            name: "Generated desktop playlist".into(),
            config: SourceConfig::Xtream(XtreamCredentials {
                server_url: server.base.clone(),
                username: Secret::new("generated-user"),
                password: Secret::new("generated-pass"),
                user_agent: None,
            }),
        })
        .unwrap();
    values
        .set("playlists.max_connections", Setting::Int(streams))
        .unwrap();
    std::fs::write(root.join("settings.json"), values.to_json_string()).unwrap();
    let mut m3u = String::from("#EXTM3U\n");
    for i in 1..=CHANNELS {
        let group = if i <= CHANNELS / 2 {
            "Generated news"
        } else {
            "Generated sport"
        };
        m3u.push_str(&format!(
            "#EXTINF:-1 group-title=\"{group}\",{}\nhttp://stream.example.test/{i}.m3u8\n",
            channel(i)
        ));
    }
    let parsed = iptv_providers::m3u::parse_m3u(&m3u);
    let movies: Vec<String> = (1..=MOVIES)
        .map(|i| {
            format!(
                r#"{{"stream_id": {i}, "name": "Generated film {i:02}", "container_extension": "mp4"}}"#
            )
        })
        .collect();
    let movies = iptv_providers::xtream::parse_vod_streams(&HttpResponse::ok(format!(
        "[{}]",
        movies.join(",")
    )))
    .unwrap();
    store
        .replace_catalog(
            source,
            &parsed.groups,
            &parsed.channels.items,
            &movies.items,
            &[],
        )
        .unwrap();
    store
        .set_source_policy(
            source,
            iptv_store_sqlite::SourcePolicy {
                refresh_on_start: false,
                ..Default::default()
            },
        )
        .unwrap();
    store.set_active_source(source).unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    for (i, item) in parsed.channels.items.iter().enumerate().take(recordings) {
        let start = now + 3600 * (i as i64 + 1);
        store
            .schedule_recording(
                iptv_core::recording::JobId(890 + i as i64),
                &iptv_core::recording::Request {
                    source: source.0,
                    channel: item.id.as_str().into(),
                    channel_name: channel(i + 1),
                    title: format!("Generated recording {:02}", i + 1),
                    start,
                    end: start + 1800,
                },
                now,
            )
            .unwrap();
    }
    prepare_store(&mut store);
    drop(store);

    #[cfg(feature = "mixed-pilot")]
    let pilot_start = std::time::Instant::now();
    let mut config = EngineConfig::new(Root::of::<WindowHarness>());
    #[cfg(feature = "mixed-pilot")]
    if !crate::headless::mount_mixed_bundle(&mut config)
        && std::env::var_os("PATINA_PILOT_CONTROL").is_some()
    {
        config.app = Root::of::<iptv_app::App>().into();
    }
    config.viewport = Size::new(px(1280.0), px(720.0));
    config.environment.os = os;
    config.environment.idiom = Idiom::Desktop;
    if std::env::var_os("PATINA_SCREENS_GATE_TEST").is_some() {
        crate::headless::configure_mobile_editor(&mut config);
    }
    let mut app = Headless::start_controlled(config).unwrap();
    let seen = Observed::default();
    let observed = seen.clone();
    let control = app.engine().control().clone();
    let mut windows = HashMap::<NodeId, String>::new();
    let mut players = Vec::new();
    let icon_color = format!("#{:06X}", iptv_app::theme::LIST_TEXT);
    let encoded_color = icon_color.replace('#', "%23");
    app.observe(move |_, batch| {
        let mut ready = Vec::new();
        observed.record(|observed| {
            let props = &mut observed.props;
            for item in &batch.items {
                match item {
                    MountItem::Component { id, name } if name.as_ref() == "tv.player" => {
                        players.push(*id);
                    }
                    MountItem::ComponentProps { id, props: changed } => {
                        let entry = props.entry(*id).or_default();
                        for (name, value) in changed {
                            let value = value.clone().unwrap_or(Value::Null);
                            if name.as_ref() == "source"
                                && players.contains(id)
                                && entry.get("source").unwrap_or(&Value::Null) != &value
                            {
                                *observed.source_changes.entry(*id).or_default() += 1;
                            }
                            entry.insert(name.to_string(), value);
                        }
                        // Generated playback: acknowledge each load as a host would.
                        if players.contains(id)
                            && changed.iter().any(|(name, value)| {
                                name.as_ref() == "source"
                                    && value.as_ref().is_some_and(|v| !v.is_null())
                            })
                        {
                            ready.push(*id);
                        }
                    }
                    MountItem::Delete { id } => {
                        props.remove(id);
                        players.retain(|player| player != id);
                        observed.list_text_icons.remove(id);
                        observed.pip_pointer.remove(id);
                    }
                    MountItem::Image { id, source, .. } => {
                        if source.as_ref().is_some_and(|image| {
                            image.uri.contains(&encoded_color)
                                || image.data.as_ref().is_some_and(|data| {
                                    data.bytes()
                                        .windows(icon_color.len())
                                        .any(|part| part == icon_color.as_bytes())
                                })
                        }) {
                            observed.list_text_icons.insert(*id);
                        } else {
                            observed.list_text_icons.remove(id);
                        }
                    }
                    MountItem::ViewProps { id, props } => {
                        if matches!(
                            props.test_id.as_deref(),
                            Some("pip-heard" | "pip-muted" | "pip-video")
                        ) {
                            observed
                                .pip_pointer
                                .insert(*id, (props.pointer_events, props.window_drag));
                        }
                        if let Some(index) = props
                            .test_id
                            .as_deref()
                            .and_then(|id| id.strip_prefix("player-info-badge-"))
                            .and_then(|index| index.parse::<usize>().ok())
                            .filter(|&index| index < observed.badge_accessibility.len())
                        {
                            observed.badge_accessibility[index] = Some(props.accessibility.hidden);
                        }
                    }
                    MountItem::Command {
                        id,
                        command: Command::Desktop(command),
                    } => {
                        if matches!(&**command, DesktopCommand::Quit) {
                            observed.quit = true;
                        }
                        let title = match &**command {
                            DesktopCommand::OpenWindow(open) => {
                                windows.insert(*id, open.options.id.clone());
                                open.options.attributes.title.clone()
                            }
                            DesktopCommand::SetAttributes(attributes) => attributes.title.clone(),
                            _ => None,
                        };
                        if let (Some(title), Some(window)) = (title, windows.get(id)) {
                            observed.titles.insert(window.clone(), title);
                        }
                    }
                    _ => {}
                }
            }
        });
        for id in ready {
            control.dispatch_event(
                id,
                EventKind::NativeEvent,
                EventPayload::Native {
                    name: "state".into(),
                    data: json!({ "state": "ready" }),
                },
            );
        }
    });
    let initial = std::env::var("PATINA_TEST_VIEW").map_or_else(
        |_| format!("id:guide-ui >> text:{}", channel(1)),
        |view| match view.as_str() {
            "news" => "id:trial-row-0 >> text:/^Desk 01/".to_owned(),
            _ => format!("id:{view}-guide-0 >> text:/^Desk 01/"),
        },
    );
    step(app.wait_for_within(&initial, Duration::from_secs(20)));
    #[cfg(feature = "mixed-pilot")]
    eprintln!("PILOT guide {}", pilot_start.elapsed().as_micros());
    Fixture {
        app,
        seen,
        _server: server,
        _home: home,
    }
}

/// The names starting with `prefix` the screen holds now, in order. A
/// virtual list mounts the rows around its viewport only, so scrolling
/// shows as a change of names.
fn names(app: &Headless, prefix: &str) -> Vec<String> {
    screen_names(app.screen(), prefix)
}

fn screen_names(screen: &nsh_testing::Screen, prefix: &str) -> Vec<String> {
    let mut names: Vec<String> = screen
        .layout_nodes()
        .into_iter()
        .filter(|n| !n.hidden)
        .filter_map(|n| {
            let text = n.text.as_ref()?.text.text.to_string();
            text.starts_with(prefix).then_some(text)
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The program and channel menu closed (it stays mounted, see-through).
#[track_caller]
fn menu_closed(app: &mut Headless) {
    step(
        app.wait_until("the menu closed", Duration::from_secs(3), |screen| {
            screen
                .view_style("id:menu-panel")
                .ok()
                .flatten()
                .is_none_or(|s| s.effective_opacity == 0.0)
        }),
    );
}

#[test]
fn the_wheel_right_click_and_hover_never_tune_and_context_menus_target_their_rows() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_controlled(home, 3, |_| {});
    let app = &mut fixture.app;
    let opens = iptv_app::player_opens(0);

    // Hover alone never changes the channel or opens a stream.
    for i in [2, 3, 5] {
        step(app.hover(&format!("id:guide-ui >> text:{}", channel(i))));
    }
    assert_eq!(iptv_app::player_opens(0), opens, "hover tunes nothing");
    assert!(!iptv_app::player_has_source(0));

    // Either wheel over the guide tunes nothing. What each moves (the
    // channels; the time, as `guide_nav` checks with listings) is checked
    // in a real window: the headless screen does not model the rows'
    // `sticky` place inside the timeline's sideways scroll view, and this
    // playlist has no listings to pan through.
    for delta in [(0.0, 600.0), (-900.0, 0.0), (900.0, 0.0), (0.0, -600.0)] {
        step(app.wheel("id:guide-timeline", Point::new(px(delta.0), px(delta.1))));
    }
    app.assert_quiet(Duration::from_millis(50));
    assert_eq!(iptv_app::player_opens(0), opens, "the wheel tunes nothing");
    assert!(!iptv_app::player_has_source(0));

    // Right-click on a channel opens its menu without tuning; Escape closes
    // it. The key itself, not `app.back()`: the desktop platforms send no
    // Back press from a declared window, so the app binds Escape.
    step(app.right_click(&format!("id:guide-ui >> text:{}", channel(3))));
    step(app.wait_for("id:menu-panel >> text:Add to favorites"));
    step(app.press_key("escape"));
    menu_closed(app);
    assert_eq!(iptv_app::player_opens(0), opens, "a menu tunes nothing");
    // So does the platforms' other Back key.
    step(app.right_click(&format!("id:guide-ui >> text:{}", channel(4))));
    step(app.wait_for("id:menu-panel >> text:Add to favorites"));
    step(app.press_key("alt+left"));
    menu_closed(app);
    assert_eq!(iptv_app::player_opens(0), opens, "a menu tunes nothing");
    // And the mouse's back button, which the platforms report released to
    // the views under it that listen.
    step(app.right_click(&format!("id:guide-ui >> text:{}", channel(5))));
    step(app.wait_for("id:menu-panel >> text:Add to favorites"));
    let main = app.screen().id("id:main-ui").unwrap();
    let at = Point::new(px(300.0), px(300.0));
    app.engine().control().dispatch_event(
        main,
        nsh_core::EventKind::MouseUp,
        nsh_core::EventPayload::Mouse(nsh_core::MouseEvent::released(
            at,
            at,
            Default::default(),
            nsh_core::MouseButton::Back,
        )),
    );
    menu_closed(app);
    assert_eq!(iptv_app::player_opens(0), opens, "a menu tunes nothing");

    // The guide's groups column retains group options through right-click.
    step(app.open_guide_groups());
    step(app.wait_for("id:guide-groups >> text:Generated news"));
    step(app.press("id:guide-groups >> text:Generated news"));
    step(app.open_guide_groups());
    step(app.right_click("id:guide-groups >> text:Generated news"));
    step(app.wait_for("text:Reorder channel"));
    step(app.back());
    menu_closed(app);
    step(app.press_key("up"));
    assert_eq!(iptv_app::player_opens(0), opens);

    // Recordings: the wheel scrolls the list, each row has a ⋯ for touch
    // and a pointer, and right-click opens the same actions.
    step(app.press("id:navigation-rail >> label:Recordings"));
    step(app.wait_for("id:recording-job >> nth=1"));
    if cfg!(feature = "mixed-pilot") && std::env::var_os("PATINA_LAB_SLOTS").is_some() {
        step(app.wait_for("id:tsx-recordings >> id:recordings-status-summary"));
    } else {
        step(app.wait_for("id:recordings-screen >> text:Recordings"));
        step(app.wait_for_gone("id:tsx-recordings", Duration::ZERO));
    }
    let list = "id:recordings-screen >> id:recordings-list";
    let before = names(app, "Generated recording ");
    step(app.wheel("id:recordings-screen", Point::new(px(0.0), px(3000.0))));
    let scrolled = names(app, "Generated recording ");
    assert_ne!(scrolled, before, "the wheel scrolls recordings");
    let list_node = app.screen().id(list).unwrap();

    // Change a job in the scrolled viewport without changing the list order.
    // Only a published reload can show the new status.
    let title = &scrolled[scrolled.len() / 2];
    {
        use iptv_core::recording::Status;
        let mut store =
            crate::isolated::open_database(fixture._home.data_dir().join("iptv.sqlite")).unwrap();
        let job = store
            .recording_jobs()
            .unwrap()
            .into_iter()
            .find(|job| &job.request.title == title)
            .unwrap();
        assert!(
            store
                .transition_recording(job.id, Status::Scheduled, Status::Canceled, 0, "")
                .unwrap()
        );
    }
    step(app.run_for(Duration::from_secs(1)));
    step(app.wait_for(&format!("label:/^Canceled · {title} ·/")));
    assert_eq!(
        names(app, "Generated recording "),
        scrolled,
        "reload preserves scroll"
    );
    assert_eq!(
        app.screen().id(list).unwrap(),
        list_node,
        "publishing a new frame keeps the native virtual list mounted"
    );
    let more = "role:button[/^More options for Generated recording/] >> nth=0";
    // After keys, moving the mouse over the list shows the ⋯ again.
    step(app.press_key("down"));
    step(app.wait_for_gone(more, Duration::from_secs(3)));
    step(app.hover("id:recording-job >> nth=0"));
    step(app.hover("id:recording-job >> nth=1"));
    step(app.wait_for(more));
    step(app.press(more));
    step(app.wait_for("text:Cancel recording >> nth=0"));
    // A scheduled job is canceled, not edited (#273).
    assert!(!app.screen().matches("text:Edit recording").unwrap());
    step(app.back());
    step(app.wait_for_gone("text:Cancel recording", Duration::from_secs(3)));
    let row = "id:recording-job >> nth=1";
    step(app.right_click(row));
    step(app.wait_for("text:Cancel recording >> nth=0"));
    step(app.back());
    step(app.wait_for_gone("text:Cancel recording", Duration::from_secs(3)));
    assert_eq!(iptv_app::player_opens(0), opens);
}

#[test]
fn the_wheel_scrolls_posters_and_a_right_click_on_one_plays_nothing() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let opens = iptv_app::player_opens(0);
    step(app.press("id:navigation-rail >> label:Movies"));
    step(app.wait_for("id:vod-title >> nth=1"));
    let before = names(app, "Generated film ");
    step(app.wheel("id:vod-title >> nth=1", Point::new(px(0.0), px(2000.0))));
    step(app.wait_until(
        "the wheel scrolls the poster grid",
        Duration::from_secs(3),
        |screen| {
            screen_names(screen, "Generated film ")
                .iter()
                .any(|name| !before.contains(name))
        },
    ));
    // A sideways wheel over posters has no time to move: nothing plays.
    step(app.wheel("id:vod-title >> nth=1", Point::new(px(600.0), px(0.0))));
    step(app.right_click("id:vod-title >> nth=1"));
    app.assert_quiet(Duration::from_millis(50));
    assert_eq!(iptv_app::player_opens(0), opens, "nothing plays");
    assert!(!iptv_app::player_has_source(0));
}

/// The channel list's rows on screen ("12  Desk 12").
fn list_rows(screen: &nsh_testing::Screen) -> Vec<String> {
    let nodes = screen.layout_nodes();
    let viewport = nodes
        .iter()
        .find(|n| n.test_id.as_deref() == Some("channel-list"))
        .map(|n| {
            (
                n.bounds.origin.y.0,
                n.bounds.origin.y.0 + n.bounds.size.height.0,
            )
        });
    let mut rows: Vec<String> = nodes
        .into_iter()
        .filter(|n| !n.hidden)
        .filter(|n| {
            viewport.is_none_or(|(top, bottom)| {
                let y = n.bounds.origin.y.0;
                y + n.bounds.size.height.0 > top && y < bottom
            })
        })
        .filter_map(|n| {
            let text = n.text.as_ref()?.text.text.to_string();
            text.contains("  Desk ").then_some(text)
        })
        .collect();
    rows.sort();
    rows.dedup();
    rows
}

/// Whether the video fills the window (the guide drawn see-through over
/// it): Patina's full screen, not the operating system's.
pub(crate) fn video_full_screen(app: &Headless) -> bool {
    app.screen()
        .view_style("id:guide-ui")
        .ok()
        .flatten()
        .is_some_and(|s| s.effective_opacity == 0.0)
}

pub(crate) fn show_controls(app: &mut Headless, control: &str) {
    step(app.hover("id:app-ui >> label:Video"));
    if !app.screen().matches(control).unwrap() {
        step(app.press("id:app-ui >> label:Video"));
    }
    step(app.wait_for(control));
}

#[test]
fn window_full_screen_resizing_and_display_scale_keep_the_stream_and_the_channel() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();

    // Click the channel to play its preview, then click again to expand it.
    play_then_guide(app, &fixture.seen, 3);
    step(app.press("id:guide-ui >> text:Desk 03"));
    assert!(video_full_screen(app), "the preview is expanded");
    let opens = iptv_app::player_opens(0);
    let playing = seen.wait(app, "main player source", Duration::from_secs(5), |s| {
        s.has_published_source(0)
    });
    let player = playing.player(0).expect("the persistent player");
    let source = playing.prop(0, "source");
    assert_eq!(
        app.window_state("main").unwrap().unwrap().mode,
        nsh_core::desktop::WindowMode::Normal,
        "choosing a channel never resizes the operating system's window"
    );

    // Full-screen button: the operating system's full screen, and no second play.
    step(app.hover("id:app-ui >> label:Video"));
    step(app.wait_for("id:app-ui >> id:play-bar-fullscreen"));
    step(app.press("id:app-ui >> id:play-bar-fullscreen"));
    assert_eq!(
        app.window_state("main").unwrap().unwrap().mode,
        nsh_core::desktop::WindowMode::FullScreen
    );

    // Live resizing, a narrow side-by-side window, display scale and
    // large text: presentation only.
    let same_stream = |app: &Headless, what: &str| {
        assert_eq!(iptv_app::player_opens(0), opens, "no open: {what}");
        seen.never(&format!("player changed: {what}"), |s| {
            s.player(0) != Some(player)
        });
        seen.never(&format!("source changed: {what}"), |s| {
            s.prop(0, "source") != source
        });
        assert!(
            video_full_screen(app),
            "still full screen in the window: {what}"
        );
    };
    for (w, h) in [
        (1920.0, 1080.0),
        (480.0, 800.0),
        (400.0, 600.0),
        (1280.0, 720.0),
    ] {
        step(app.set_viewport(Size::new(px(w), px(h))));
        app.settle();
        same_stream(app, &format!("{w}x{h}"));
    }
    for ratio in [2.0, 1.25, 1.0] {
        step(app.set_environment("display scale", move |env| env.pixel_ratio = ratio));
        app.settle();
        same_stream(app, &format!("scale {ratio}"));
    }
    step(app.set_environment("large text", |env| env.font_scale = 1.6));
    app.settle();
    same_stream(app, "large text");
    step(app.set_environment("normal text", |env| env.font_scale = 1.0));

    // Back first leaves the operating system's full screen, then the
    // video; the guide is on the same channel and the stream plays on.
    step(app.back());
    assert_eq!(
        app.window_state("main").unwrap().unwrap().mode,
        nsh_core::desktop::WindowMode::Normal
    );
    same_stream(app, "leaving window full screen");
    for _ in 0..3 {
        if app.screen().matches("id:guide-ui >> text:Desk 03").unwrap() && !video_full_screen(app) {
            break;
        }
        step(app.back());
    }
    step(app.wait_for("id:guide-ui >> text:Desk 03"));
    assert!(
        app.screen()
            .accessibility_state("id:guide-ui >> label:Desk 03")
            .is_ok_and(|s| s.selected),
        "the guide comes back on the chosen channel"
    );
    assert_eq!(iptv_app::player_opens(0), opens);
    seen.never("player changed", |s| s.player(0) != Some(player));

    // The channel already playing: back to full screen, no new stream.
    step(app.press(&format!("id:guide-ui >> text:{}", channel(3))));
    assert!(video_full_screen(app));
    assert_eq!(
        iptv_app::player_opens(0),
        opens,
        "returning plays nothing new"
    );

    // The channel list over the video: the wheel scrolls it, hover and
    // right-click change nothing, its groups column has a ⋯.
    show_controls(app, "id:app-ui >> label:Channel list");
    #[cfg(feature = "mixed-pilot")]
    let pilot_start = std::time::Instant::now();
    step(app.press("id:app-ui >> label:Channel list"));
    step(app.wait_for("id:channel-list >> text:/Desk 03/"));
    #[cfg(feature = "mixed-pilot")]
    eprintln!("PILOT list {}", pilot_start.elapsed().as_micros());
    #[cfg(feature = "mixed-pilot")]
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_some() {
        // The desktop entry only replaces Settings. Lab.tsx also places
        // experimental slots and must demonstrate their actual mount.
        if std::env::var_os("PATINA_LAB_SLOTS").is_some() {
            step(app.wait_for("id:native-channel-host >> id:channel-list >> text:/Desk 03/"));
        } else {
            assert!(!app.screen().matches("id:native-channel-host").unwrap());
        }
    }
    let before = list_rows(app.screen());
    #[cfg(feature = "mixed-pilot")]
    let pilot_start = std::time::Instant::now();
    step(app.wheel(
        "id:channel-list >> text:/Desk 02/",
        Point::new(px(0.0), px(2400.0)),
    ));
    step(app.wait_until(
        "the wheel scrolls the channel list",
        Duration::from_secs(3),
        |screen| list_rows(screen).iter().any(|row| !before.contains(row)),
    ));
    #[cfg(feature = "mixed-pilot")]
    eprintln!("PILOT wheel {}", pilot_start.elapsed().as_micros());
    let shown = list_rows(app.screen());
    let row = format!("id:channel-list >> text:{}", shown[shown.len() / 2]);
    step(app.hover(&row));
    step(app.right_click(&row));
    step(app.wait_for("id:menu-panel >> text:Add to favorites"));
    step(app.back());
    menu_closed(app);
    assert_eq!(iptv_app::player_opens(0), opens, "the list tunes nothing");
    step(app.press("id:channel-list >> text:/^◂/"));
    step(app.wait_for("id:channel-list-groups >> id:group-more"));
    step(app.press("id:channel-list-groups >> id:group-more"));
    step(app.wait_for("id:menu-panel >> text:Reorder channel"));
    step(app.back());
    menu_closed(app);
    assert_eq!(iptv_app::player_opens(0), opens);
    seen.never("player changed", |s| s.player(0) != Some(player));
}

/// Plays `n` from the guide, then comes back to the guide with it playing
/// in the preview.
pub(crate) fn play_then_guide(app: &mut Headless, seen: &Observed, n: usize) {
    step(app.press(&format!("id:guide-ui >> text:{}", channel(n))));
    step(app.run_for(SWITCH_DELAY));
    let suffix = format!("/{n}.m3u8");
    seen.wait(app, "the channel plays", Duration::from_secs(5), |seen| {
        iptv_app::player_has_source(0) && main_stream(seen).ends_with(&suffix)
    });
    for _ in 0..3 {
        if !video_full_screen(app) {
            break;
        }
        step(app.back());
    }
    assert!(!video_full_screen(app), "back in the guide");
}

#[test]
fn typing_shortcut_characters_in_a_field_edits_it_and_controls_no_player() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    play_then_guide(app, &fixture.seen, 3);
    let opens = iptv_app::player_opens(0);
    let volume = seen
        .wait(app, "volume", Duration::from_secs(5), |s| {
            !s.prop(0, "volume").is_null()
        })
        .prop(0, "volume");

    step(app.press_key("mod+f"));
    step(app.wait_for("id:search-field"));
    // Every key the guide and the player bind, typed into the query.
    let typed = [
        "m", "g", "i", "=", "-", "space", "p", "n", "[", "]", "/", "f", "o", "1", "2",
    ];
    for key in typed {
        step(app.press_key(key));
    }
    let field = |app: &Headless| {
        app.screen()
            .input_text("id:search-field")
            .ok()
            .flatten()
            .unwrap_or_default()
            .to_owned()
    };
    assert_eq!(
        field(app),
        "mgi=- pn[]/fo12",
        "the field took every character"
    );
    // Backspace edits the query rather than going back; arrows move in it.
    step(app.press_key("backspace"));
    assert_eq!(field(app), "mgi=- pn[]/fo1");
    for key in ["left", "right", "home", "shift+left"] {
        step(app.press_key(key));
    }
    assert!(
        app.screen().matches("id:search-field").unwrap(),
        "still searching"
    );
    // Paste reaches the field.
    step(app.paste(
        "id:search-field",
        &nsh_core::PasteEvent::new("  synthetic paste"),
    ));
    assert!(field(app).ends_with("synthetic paste"), "{}", field(app));
    step(app.run_for(Duration::from_millis(1_500))); // Numeric channel entry timeout.
    assert_eq!(iptv_app::player_opens(0), opens, "typing zapped nothing");
    assert!(iptv_app::player_has_source(0), "typing stopped nothing");
    seen.never("typing changed the volume", |s| {
        s.prop(0, "volume") != volume
    });
    seen.never("typing changed playback", |s| {
        s.prop(0, "paused") != json!(false)
    });
    assert!(
        app.screen().matches("id:search-screen").unwrap(),
        "typing closed nothing"
    );
    assert!(
        !video_full_screen(app),
        "f typed into the field is no full screen key"
    );
    // Escape first only leaves the field; the next one goes back.
    step(app.press_key("escape"));
    app.settle();
    assert!(
        app.screen().matches("id:search-screen").unwrap(),
        "Escape in a field closes nothing"
    );
    step(app.press_key("escape"));
    step(app.wait_for_gone("id:search-screen", Duration::from_secs(3)));
}

fn wait_for_muted_window(app: &mut Headless, seen: &Observed) {
    seen.wait(
        app,
        "Desk 05 plays muted in its window",
        Duration::from_secs(5),
        |seen| {
            iptv_app::player_has_source(1)
                && surface_stream(seen, 1).ends_with("/5.m3u8")
                && seen.prop(1, "muted") == json!(true)
                && seen.title("player-window-1") == "Desk 05 · muted"
        },
    );
}

#[test]
fn keys_follow_the_focused_window_and_focus_never_moves_the_sound() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    play_then_guide(app, &fixture.seen, 3);
    let main_opens = iptv_app::player_opens(0);

    step(app.right_click(&format!("id:guide-ui >> text:{}", channel(5))));
    step(app.wait_for("id:menu-panel >> text:Open in new window"));
    step(app.press("id:menu-panel >> text:Open in new window"));
    wait_for_muted_window(app, &seen);
    assert!(app.window_state("player-window-1").unwrap().is_some());
    // The main player keeps the sound; the new window says it has none.
    app.settle();
    seen.wait(app, "surface 0 muted false", Duration::from_secs(5), |s| {
        s.prop(0, "muted") == json!(false)
    });
    seen.wait(app, "surface 1 muted true", Duration::from_secs(5), |s| {
        s.prop(1, "muted") == json!(true)
    });
    seen.wait(app, "Desk 05 · muted", Duration::from_secs(5), |s| {
        s.title("player-window-1") == "Desk 05 · muted"
    });

    // Keys go to the window a click focused, and only to its player.
    let aux = "id:auxiliary-player-1 >> label:Video";
    step(app.hover(aux));
    step(app.press(aux));
    assert!(
        app.window_state("player-window-1")
            .unwrap()
            .unwrap()
            .focused
    );
    step(app.press_key("space"));
    app.settle();
    seen.wait(app, "surface 1 paused true", Duration::from_secs(5), |s| {
        s.prop(1, "paused") == json!(true)
    });
    seen.wait(app, "surface 0 paused false", Duration::from_secs(5), |s| {
        s.prop(0, "paused") == json!(false)
    });
    step(app.press_key("space"));
    // The view keys act on this window only: F shows its own guide and
    // brings its video back full screen.
    step(app.press_key("f"));
    step(app.wait_for("id:auxiliary-player-1 >> id:guide-ui"));
    step(app.press_key("f"));
    step(app.wait_for(aux));
    assert!(
        !app.screen()
            .matches("id:auxiliary-player-1 >> id:guide-ui")
            .unwrap()
    );
    assert!(
        app.screen()
            .matches("id:app-ui >> id:guide-ui >> text:Desk 03")
            .unwrap(),
        "the main window stayed on its guide"
    );
    assert!(app.window_state("player-window-1").unwrap().is_some());
    assert_eq!(iptv_app::player_opens(0), main_opens);
    seen.wait(app, "focus moved no sound", Duration::from_secs(5), |s| {
        s.prop(0, "muted") == json!(false)
    });
    seen.wait(app, "surface 1 muted true", Duration::from_secs(5), |s| {
        s.prop(1, "muted") == json!(true)
    });

    // Focusing the main window moves no sound either; its keys are its own.
    step(app.open_guide_groups());
    assert!(app.window_state("main").unwrap().unwrap().focused);
    step(app.press_key("space"));
    app.settle();
    seen.wait(
        app,
        "space paused the focused window's player",
        Duration::from_secs(5),
        |s| s.prop(0, "paused") == json!(true),
    );
    seen.wait(app, "surface 1 paused false", Duration::from_secs(5), |s| {
        s.prop(1, "paused") == json!(false)
    });
    step(app.press_key("space"));
    seen.wait(app, "surface 0 muted false", Duration::from_secs(5), |s| {
        s.prop(0, "muted") == json!(false)
    });
    seen.wait(app, "surface 1 muted true", Duration::from_secs(5), |s| {
        s.prop(1, "muted") == json!(true)
    });
    seen.wait(app, "Desk 05 · muted", Duration::from_secs(5), |s| {
        s.title("player-window-1") == "Desk 05 · muted"
    });

    // Only an explicit sound control changes a sound: this window's Mute
    // turns its sound on, the main player's unchanged.
    step(app.hover(aux));
    if !app
        .screen()
        .matches("id:auxiliary-player-1 >> label:Mute")
        .unwrap()
    {
        step(app.press(aux));
    }
    step(app.press("id:auxiliary-player-1 >> label:Mute"));
    app.settle();
    seen.wait(app, "surface 1 muted false", Duration::from_secs(5), |s| {
        s.prop(1, "muted") == json!(false)
    });
    seen.wait(
        app,
        "the main player stays heard beside the window",
        Duration::from_secs(5),
        |s| s.prop(0, "muted") == json!(false),
    );
    seen.wait(app, "Desk 05", Duration::from_secs(5), |s| {
        s.title("player-window-1") == "Desk 05"
    });
    step(app.open_guide_groups());
    assert!(app.window_state("main").unwrap().unwrap().focused);
    seen.wait(
        app,
        "focus kept the sound there",
        Duration::from_secs(5),
        |s| s.prop(1, "muted") == json!(false),
    );
    assert_eq!(iptv_app::player_opens(0), main_opens);
}

#[test]
fn closing_main_while_the_new_play_bar_window_is_still_on_its_guide() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    play_then_guide(app, &fixture.seen, 3);
    step(app.press(&format!("id:guide-ui >> text:{}", channel(3))));
    step(app.hover("id:app-ui >> label:Video"));
    step(app.play_bar_option("New window"));
    step(app.wait_for("id:auxiliary-player-1 >> id:guide-ui"));

    step(app.press_window_close("main"));
    wait_main_visible(app, false);
    step(app.wait_outside(
        "main playback stopped on close",
        Duration::from_secs(5),
        || !iptv_app::player_has_source(0),
    ));
    let row = format!(
        "id:auxiliary-player-1 >> id:guide-row >> text:{}",
        channel(6)
    );
    step(app.wait_for(&row));
    step(app.press(&row));
    step(app.run_for(SWITCH_DELAY));
    fixture.seen.wait(
        app,
        "the surviving window starts playback after the main window closes",
        Duration::from_secs(5),
        |state| iptv_app::player_has_source(1) && state.has_published_source(1),
    );
    assert!(!main_visible(app));
    fixture
        .seen
        .never("no quit while the guide survives", |s| s.quit);
    step(app.press_window_close("player-window-1"));
    fixture
        .seen
        .wait(app, "last window quits", Duration::from_secs(15), |s| {
            s.quit
        });
}

#[test]
fn new_window_opens_a_window_on_its_own_guide_playing_nothing() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    play_then_guide(app, &fixture.seen, 3);
    let main_opens = iptv_app::player_opens(0);
    // The playing channel again: full screen, then its play bar's New window.
    step(app.press(&format!("id:guide-ui >> text:{}", channel(3))));
    step(app.hover("id:app-ui >> label:Video"));
    step(app.play_bar_option("New window"));
    step(app.wait_for("id:auxiliary-player-1 >> id:guide-ui"));
    assert!(app.window_state("player-window-1").unwrap().is_some());
    // Its own guide, on the channel the main window plays; no stream opens.
    step(app.wait_for(&format!(
        "id:auxiliary-player-1 >> id:guide-header >> text:{}",
        channel(3)
    )));
    seen.wait(app, "empty window title", Duration::from_secs(5), |seen| {
        seen.title("player-window-1") == "Patina"
    });
    assert!(!iptv_app::player_has_source(1), "it plays nothing yet");
    seen.wait(app, "Patina", Duration::from_secs(5), |s| {
        s.title("player-window-1") == "Patina"
    });
    assert_eq!(iptv_app::player_opens(0), main_opens);
    seen.wait(app, "the sound stays", Duration::from_secs(5), |s| {
        s.prop(0, "muted") == json!(false)
    });
    // A channel picked in its guide plays there only, without the sound.
    step(app.press(&format!(
        "id:auxiliary-player-1 >> id:guide-row >> text:{}",
        channel(5)
    )));
    step(app.run_for(SWITCH_DELAY));
    wait_for_muted_window(app, &seen);
    assert_eq!(iptv_app::player_opens(0), main_opens);
    seen.wait(app, "surface 0 muted false", Duration::from_secs(5), |s| {
        s.prop(0, "muted") == json!(false)
    });
    seen.wait(app, "surface 1 muted true", Duration::from_secs(5), |s| {
        s.prop(1, "muted") == json!(true)
    });
    seen.wait(app, "Desk 05 · muted", Duration::from_secs(5), |s| {
        s.title("player-window-1") == "Desk 05 · muted"
    });
    // The shortcut opens from the window it is pressed in (Ctrl+N; on
    // macOS Cmd+N, the File menu's, one menu for the whole app): first the
    // player window playing Desk 05, then the main window playing Desk 03.
    let new_window = "mod+n";
    step(app.press("id:auxiliary-player-1 >> id:guide-preview"));
    step(app.wait_for("id:auxiliary-player-1 >> label:Video"));
    assert!(
        app.window_state("player-window-1")
            .unwrap()
            .unwrap()
            .focused
    );
    step(app.press_key(new_window));
    step(app.wait_for(&format!(
        "id:auxiliary-player-2 >> id:guide-header >> text:{}",
        channel(5)
    )));
    assert!(!iptv_app::player_has_source(2));
    step(app.press("id:app-ui >> label:Video"));
    assert!(app.window_state("main").unwrap().unwrap().focused);
    step(app.press_key(new_window));
    step(app.wait_for(&format!(
        "id:auxiliary-player-3 >> id:guide-header >> text:{}",
        channel(3)
    )));
    assert!(!iptv_app::player_has_source(3));
    assert_eq!(iptv_app::player_opens(0), main_opens);
    // A compact window takes only the transport keys and Back: the shortcut
    // opens nothing from it, though a player surface is free again.
    step(app.press_window_close("player-window-3"));
    step(app.wait_for_gone("id:auxiliary-player-3", Duration::from_secs(5)));
    assert!(app.window_state("player-window-3").unwrap().is_none());
    let pip = "id:auxiliary-player-1 >> label:Picture in picture";
    step(app.hover("id:auxiliary-player-1 >> label:Video"));
    if !app.screen().matches(pip).unwrap() {
        step(app.press("id:auxiliary-player-1 >> label:Video"));
    }
    step(app.press(pip));
    step(app.wait_for("id:auxiliary-player-1 >> id:pip-video"));
    step(app.press("id:auxiliary-player-1 >> id:pip-video"));
    step(app.press_key(new_window));
    app.assert_quiet(Duration::from_millis(50));
    assert!(app.window_state("player-window-4").unwrap().is_none());
}

#[test]
fn closing_the_main_window_during_recordings_hides_it_while_player_windows_play_on() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    play_then_guide(app, &fixture.seen, 3);
    let opens = iptv_app::player_opens(0);
    step(app.right_click(&format!("id:guide-ui >> text:{}", channel(6))));
    step(app.press("id:menu-panel >> text:Open in new window"));
    step(
        app.wait_outside("the second player plays", Duration::from_secs(5), || {
            iptv_app::player_has_source(1)
        }),
    );
    assert!(app.window_state("player-window-1").unwrap().is_some());
    // The main window in picture in picture too: it is the compact window.
    let requests = iptv_app::main_tune_requests();
    step(app.press(&format!("id:guide-ui >> text:{}", channel(3))));
    assert_eq!(
        iptv_app::player_opens(0),
        opens,
        "the channel already plays"
    );
    show_controls(app, "id:app-ui >> label:Picture in picture");
    step(app.press("id:app-ui >> label:Picture in picture"));
    step(app.wait_for("id:pip-video"));
    // Cross the switch deadline before either window is closed. A delayed
    // choice or reopen can still be pending when the compact view mounts.
    step(app.run_for(SWITCH_DELAY));
    step(app.wait_for_clock_work());
    assert_eq!(
        iptv_app::main_tune_requests(),
        requests,
        "choosing the playing channel and entering compact playback dispatch no tune"
    );
    assert_eq!(
        iptv_app::player_opens(0),
        opens,
        "no reopen through compact playback"
    );
    assert!(
        app.window_state("pip").unwrap().is_none(),
        "no window of its own"
    );

    // The system closing the compact window does what its ✕ does: its
    // playback stops and the window comes back on its guide; nothing hides
    // and the player window plays on.
    step(app.press_window_close("main"));
    step(app.wait_outside(
        "compact main playback stopped on close",
        Duration::from_secs(5),
        || !iptv_app::player_has_source(0),
    ));
    step(app.wait_for_gone("id:pip-video", Duration::from_secs(5)));
    assert!(app.window_state("main").unwrap().unwrap().visible);
    assert!(!app.screen().matches("id:pip-video").unwrap());
    assert!(!iptv_app::player_has_source(0));
    assert!(app.window_state("player-window-1").unwrap().is_some());

    // Closing a window affects that window only (#475): the main window
    // hides with its own playback stopped, and the player window plays on.
    step(app.press_window_close("main"));
    wait_main_visible(app, false);
    assert!(!app.window_state("main").unwrap().unwrap().visible);
    assert!(!iptv_app::player_has_source(0));
    assert!(app.window_state("player-window-1").unwrap().is_some());
    assert!(iptv_app::player_has_source(1), "the player window plays on");
    // Its last window closed, Patina keeps recording with the main window
    // hidden (macOS: the Dock icon).
    step(app.press_window_close("player-window-1"));
    fixture.seen.wait(
        app,
        "player-window-1 closed and unmounted",
        Duration::from_secs(5),
        |seen| !iptv_app::player_has_source(1) && seen.player(1).is_none(),
    );
    assert!(app.window_state("player-window-1").unwrap().is_none());
    fixture
        .seen
        .never("second player returned", |s| s.player(1).is_some());
    assert!(
        !app.window_state("main").unwrap().unwrap().visible,
        "still hidden"
    );
    fixture
        .seen
        .never("still running: the recorder goes on", |s| s.quit);

    // Opening Patina again plays nothing by itself, and choosing the same
    // channel plays it again (it no longer counts as playing).
    reopen(app);
    step(app.run_for(SWITCH_DELAY));
    assert!(!iptv_app::player_has_source(0), "reopening plays nothing");
    assert!(app.window_state("pip").unwrap().is_none());
    assert!(app.window_state("player-window-1").unwrap().is_none());
    step(app.wait_for(&format!("id:guide-ui >> text:{}", channel(3))));
    let before = iptv_app::player_opens(0);
    play_then_guide(app, &fixture.seen, 3);
    step(app.press("id:guide-ui >> text:Desk 03"));
    assert!(iptv_app::player_opens(0) > before);
    assert!(video_full_screen(app));

    // The same without picture-in-picture: the main player alone, back in
    // the guide's preview when the window closes.
    for _ in 0..3 {
        if !video_full_screen(app) {
            break;
        }
        step(app.back());
    }
    assert!(iptv_app::player_has_source(0));
    step(app.press_window_close("main"));
    step(app.wait_outside(
        "main playback stopped on close",
        Duration::from_secs(5),
        || !iptv_app::player_has_source(0),
    ));
    assert!(!iptv_app::player_has_source(0));
    reopen(app);
    step(app.run_for(SWITCH_DELAY));
    assert!(!iptv_app::player_has_source(0), "reopening plays nothing");
    let before = iptv_app::player_opens(0);
    step(app.press(&format!("id:guide-ui >> text:{}", channel(3))));
    step(app.run_for(SWITCH_DELAY));
    step(app.wait_outside(
        "the same channel plays again",
        Duration::from_secs(5),
        || iptv_app::player_has_source(0),
    ));
    assert!(
        iptv_app::player_opens(0) > before,
        "a new stream, not a stale one"
    );
}

/// Windows and Linux (#275): closing the main window while recordings run
/// asks whether to stop recording and quit, so no recorder runs without a
/// window. Keep recording, or Back, leaves everything as it was; Stop and
/// quit ends every recording, keeping what it holds, and quits.
#[test]
fn closing_the_main_window_during_a_capture_asks_whether_to_stop_and_quit() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_CLOSE_ASKS", "1")],
    ) else {
        return;
    };
    let database = home.data_dir().join("iptv.sqlite");
    let active = || {
        crate::isolated::open_database(&database)
            .unwrap()
            .recording_jobs()
            .unwrap()
            .iter()
            .filter(|job| job.status.active())
            .count()
    };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    play_then_guide(app, &fixture.seen, 3);
    let mixed = std::env::var_os("PATINA_LAB_SLOTS").is_some();
    let dialog = if mixed {
        "id:quit-confirm >> id:tsx-confirmation"
    } else {
        "id:quit-confirm"
    };
    let keep_recording = format!("{dialog} >> id:quit-confirm-keep");
    let stop = format!("{dialog} >> id:quit-confirm-stop");
    for keep in [keep_recording.as_str(), "back"] {
        step(app.press_window_close("main"));
        step(app.wait_for(&keep_recording));
        assert!(
            app.window_state("main").unwrap().unwrap().visible,
            "the window stays while the viewer decides"
        );
        if keep == "back" {
            step(app.back());
        } else {
            step(app.press(keep));
        }
        step(app.wait_for_gone("id:quit-confirm", Duration::from_secs(5)));
        assert!(app.window_state("main").unwrap().unwrap().visible);
        assert!(iptv_app::player_has_source(0), "playback goes on");
        assert_eq!(active(), RECORDINGS, "the recordings go on");
    }
    step(app.press_window_close("main"));
    step(app.wait_for(&stop));
    assert!(app.screen().matches("id:app-ui").unwrap());
    step(app.press(&stop));
    // The database changes before the recorder's snapshot observes the stop.
    // Wait for the window to close too, within the original quit budget.
    step(
        app.wait_outside("all recordings stopped", Duration::from_secs(15), || {
            active() == 0
        }),
    );
    // After the durable stops, the quit task polls the recorder snapshot
    // every 200 ms of app time until the host is idle.
    step(
        app.run_until("Patina quits", Duration::from_secs(10), |screen| {
            !screen.matches("id:app-ui").unwrap()
        }),
    );
    assert!(
        app.window_state("main")
            .ok()
            .flatten()
            .is_none_or(|window| !window.visible),
        "the window closed"
    );
}

/// Opens channel `n` in a player window from the main window's guide and
/// waits until it plays there.
fn open_in_new_window(app: &mut Headless, n: usize, surface: usize) {
    step(app.right_click(&format!("id:guide-ui >> text:{}", channel(n))));
    step(app.press("id:menu-panel >> text:Open in new window"));
    step(
        app.wait_outside("the player window plays", Duration::from_secs(5), || {
            iptv_app::player_has_source(surface)
        }),
    );
}

fn main_visible(app: &mut Headless) -> bool {
    app.window_state("main")
        .unwrap()
        .is_some_and(|window| window.visible)
}

/// Rule 3 of #459 (#475): with nothing recording, closing the main window
/// while a player window is open hides it instead of quitting, and the
/// player window plays on. New window starts a fresh guide. Patina quits with its last window.
#[test]
fn closing_the_main_window_keeps_player_windows_and_the_last_window_quits() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    play_then_guide(app, &fixture.seen, 3);
    open_in_new_window(app, 6, 1);
    let opens = iptv_app::player_opens(1);

    step(app.press_window_close("main"));
    step(app.wait_outside(
        "main playback stopped on close",
        Duration::from_secs(5),
        || !iptv_app::player_has_source(0),
    ));
    wait_main_visible(app, false);
    assert!(!main_visible(app), "the main window hides");
    assert!(
        app.window_state("main").unwrap().is_some(),
        "Patina goes on: the main window is hidden, not closed"
    );
    assert!(
        !iptv_app::player_has_source(0),
        "nothing plays out of sight"
    );
    assert!(iptv_app::player_has_source(1), "the player window plays on");
    assert_eq!(iptv_app::player_opens(1), opens, "without reopening");

    // New window opens a fresh guide without restoring the closed session.
    step(app.press("id:auxiliary-player-1 >> label:Video"));
    assert!(
        app.window_state("player-window-1")
            .unwrap()
            .unwrap()
            .focused
    );
    step(app.press_key("mod+n"));
    step(app.wait_for("id:auxiliary-player-2 >> id:guide-ui"));
    assert!(!main_visible(app));
    assert!(!iptv_app::player_has_source(0));
    assert!(!iptv_app::player_has_source(2));
    assert!(iptv_app::player_has_source(1));
    assert_eq!(iptv_app::player_opens(1), opens);
    step(app.press_window_close("player-window-2"));
    step(app.wait_for_gone("id:auxiliary-player-2", Duration::from_secs(5)));
    assert!(!main_visible(app));
    fixture.seen.never("hiding is no quit", |s| s.quit);
    step(app.press_window_close("player-window-1"));
    let seen = fixture.seen.clone();
    seen.wait(app, "Patina quits", Duration::from_secs(15), |seen| {
        seen.quit
    });
    assert!(app.window_state("player-window-1").unwrap().is_none());
}

/// A minimized main window is not one closing hid (#475): New window in a
/// player window opens another player window, and closing the player
/// windows leaves Patina running with the main window still playing.
#[test]
fn a_minimized_main_window_is_not_hidden_by_closing() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    play_then_guide(app, &fixture.seen, 3);
    open_in_new_window(app, 6, 1);
    MINIMIZE.store(true, std::sync::atomic::Ordering::SeqCst);
    step(app.run_for(Duration::from_millis(10))); // WindowHarness polls MINIMIZE.
    assert!(
        app.window_state("main")
            .unwrap()
            .is_some_and(|window| window.minimized),
        "minimized"
    );
    assert!(iptv_app::player_has_source(0), "minimized, it plays on");

    step(app.press("id:auxiliary-player-1 >> label:Video"));
    step(app.press_key("mod+n"));
    step(app.wait_for("id:auxiliary-player-2 >> id:guide-ui"));
    assert!(
        app.window_state("main").unwrap().unwrap().minimized,
        "New window opened a player window; the main window stays minimized"
    );

    step(app.press_window_close("player-window-2"));
    step(app.press_window_close("player-window-1"));
    step(app.wait_for_gone("id:auxiliary-player-2", Duration::from_secs(5)));
    fixture.seen.wait(
        app,
        "player-window-1 surface freed and unmounted",
        Duration::from_secs(5),
        |s| !iptv_app::player_has_source(1) && s.player(1).is_none(),
    );
    fixture.seen.never("Patina goes on", |s| s.quit);
    assert!(app.window_state("main").unwrap().is_some());
    assert!(iptv_app::player_has_source(0), "the main window plays on");
}

/// Windows and Linux (#275, #475): closing the main window during a capture
/// while a player window is open hides it without asking, since a window
/// remains; closing that last window asks, in the main window shown again.
#[test]
fn with_a_player_window_open_the_recording_question_waits_for_the_last_window() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_CLOSE_ASKS", "1")],
    ) else {
        return;
    };
    let mut fixture = start(home, |_| {});
    let app = &mut fixture.app;
    play_then_guide(app, &fixture.seen, 3);
    open_in_new_window(app, 6, 1);

    step(app.press_window_close("main"));
    step(app.wait_outside(
        "main playback stopped on close",
        Duration::from_secs(5),
        || !iptv_app::player_has_source(0),
    ));
    wait_main_visible(app, false);
    assert!(!main_visible(app), "hidden: a player window remains");
    assert!(!app.screen().matches("id:quit-confirm").unwrap());
    assert!(iptv_app::player_has_source(1), "the player window plays on");

    step(app.press_window_close("player-window-1"));
    step(app.wait_for("id:quit-confirm"));
    assert!(main_visible(app), "the question shows in the main window");
    step(app.press("id:quit-confirm-keep"));
    step(app.wait_for_gone("id:quit-confirm", Duration::from_secs(5)));
    assert!(!app.screen().matches("id:quit-confirm").unwrap());
    assert!(main_visible(app), "keep recording: the main window stays");
    assert!(app.screen().matches("id:app-ui").unwrap());
    fixture.seen.never("unexpected quit", |s| s.quit);
}

#[test]
fn with_autoplay_closing_the_main_window_plays_nothing_until_the_viewer_moves() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |settings| {
        settings.set("guide.autoplay", Setting::Bool(true)).unwrap();
    });
    let app = &mut fixture.app;
    play_then_guide(app, &fixture.seen, 3);
    // Closed from full screen: the guide comes back under the hidden
    // window with a live channel focused, which autoplay would tune.
    step(app.press(&format!("id:guide-ui >> text:{}", channel(3))));
    assert!(video_full_screen(app));
    let opens = iptv_app::player_opens(0);
    step(app.press_window_close("main"));
    step(app.wait_outside(
        "main playback stopped on close",
        Duration::from_secs(5),
        || !iptv_app::player_has_source(0),
    ));
    wait_main_visible(app, false);
    step(app.run_for(SWITCH_DELAY));
    assert!(!app.window_state("main").unwrap().unwrap().visible);
    assert!(!iptv_app::player_has_source(0), "nothing plays hidden");
    assert_eq!(iptv_app::player_opens(0), opens, "nothing was tuned hidden");

    reopen(app);
    step(app.run_for(SWITCH_DELAY));
    assert!(!iptv_app::player_has_source(0), "nor on showing again");
    assert_eq!(iptv_app::player_opens(0), opens);

    // Moving to another channel is the viewer's own: autoplay again.
    step(app.press_key("down"));
    step(app.run_for(SWITCH_DELAY));
    fixture.seen.wait(
        app,
        "autoplay tunes the next channel",
        Duration::from_secs(5),
        |seen| main_stream(seen).ends_with("/4.m3u8"),
    );
}

/// How many movies the store lists under Continue watching.
fn continuing(home: &crate::isolated::Home) -> usize {
    let path = crate::isolated::data_dir(home.path()).join("iptv.sqlite");
    crate::isolated::open_database(&path)
        .unwrap()
        .vod_page(
            &iptv_core::vod::Query {
                kind: iptv_core::vod::Kind::Movie,
                continue_watching: true,
                ..Default::default()
            },
            0,
            20,
        )
        .unwrap()
        .0
        .len()
}

/// Tells surface 0 what its native player reports.
fn native(app: &mut Headless, seen: &Observed, name: &str, data: Value) {
    let player = seen
        .wait(app, "persistent player", Duration::from_secs(5), |s| {
            s.player(0).is_some()
        })
        .player(0)
        .expect("the persistent player");
    app.engine().control().dispatch_event(
        player,
        EventKind::NativeEvent,
        EventPayload::Native {
            name: name.into(),
            data,
        },
    );
    app.settle();
}

/// Whether the poster `card` is selected and drawn inside the poster grid's
/// viewport: a recycled row can still be mounted outside it.
fn card_shown_and_selected(s: &nsh_testing::Screen, card: &str) -> bool {
    if !s
        .accessibility_state(card)
        .is_ok_and(|state| state.selected)
    {
        return false;
    }
    let (Ok(card), Ok(grid)) = (s.id(card), s.id("id:vod-poster-grid")) else {
        return false;
    };
    let nodes = s.layout_nodes();
    let bounds = |id| {
        nodes
            .iter()
            .find(|n| n.id == id && !n.hidden)
            .map(|n| n.bounds)
    };
    let (Some(card), Some(grid)) = (bounds(card), bounds(grid)) else {
        return false;
    };
    let top = card.origin.y.0;
    let grid_top = grid.origin.y.0;
    top >= grid_top - 0.5 && top + card.size.height.0 <= grid_top + grid.size.height.0 + 0.5
}

/// Back from a movie playing full screen, the bar hidden first if shown.
fn back_to_details(app: &mut Headless) {
    for _ in 0..2 {
        if app.screen().matches("id:vod-screen").unwrap() {
            break;
        }
        step(app.press_key("backspace"));
    }
    step(app.wait_for("text:Play from beginning"));
}

/// A movie in the operating system's full screen: Backspace first restores
/// the window, then returns to the movie's details (#147), opening
/// nothing. Chosen again from the Continue watching category and watched
/// to its end, Back twice returns to that category read again: the
/// finished movie has left it.
#[test]
fn back_from_a_movie_restores_the_window_then_its_details_and_continue_watching() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let seen = fixture.seen.clone();
    let app = &mut fixture.app;
    step(app.press("id:navigation-rail >> label:Movies"));
    step(app.wait_for("label:/^Generated film 01 ·/"));
    step(app.press("label:/^Generated film 01 ·/"));
    step(app.wait_for("text:Play from beginning"));
    step(app.press("text:Play"));
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));
    let playing = seen.wait(app, "the movie plays", Duration::from_secs(5), |seen| {
        iptv_app::player_has_source(0) && seen.has_published_source(0)
    });
    let opens = iptv_app::player_opens(0);
    let player = playing.player(0);
    let token = playing.prop(0, "source")["token"].clone();
    native(
        app,
        &seen,
        "timeline",
        json!({"token": token, "seekId": 0, "ms": 37_000, "durationMs": 120_000, "seekable": true}),
    );
    step(
        app.wait_outside("progress saved", Duration::from_secs(5), || {
            continuing(&fixture._home) == 1
        }),
    );

    // Full-screen button: the operating system's full screen.
    step(app.hover("id:app-ui >> label:Video"));
    step(app.wait_for("id:app-ui >> id:play-bar-fullscreen"));
    step(app.press("id:app-ui >> id:play-bar-fullscreen"));
    assert_eq!(
        app.window_state("main").unwrap().unwrap().mode,
        nsh_core::desktop::WindowMode::FullScreen
    );
    // Backspace restores the window first; the video stays full screen in it.
    step(app.press_key("backspace"));
    assert_eq!(
        app.window_state("main").unwrap().unwrap().mode,
        nsh_core::desktop::WindowMode::Normal
    );
    assert_eq!(app.screen().count("id:vod-screen").unwrap(), 0);
    assert!(video_full_screen(app), "still full screen in the window");
    // Then Backspace returns to the movie's details.
    back_to_details(app);
    assert!(
        app.screen()
            .accessibility_state("label:Resume")
            .is_ok_and(|s| s.selected),
        "the movie's details, on Resume"
    );
    assert_eq!(iptv_app::player_opens(0), opens, "Back opens nothing");
    seen.never("player changed", |s| s.player(0) != player);

    // The Continue watching category: the movie, chosen and watched to
    // its end.
    step(app.back());
    step(app.wait_for_gone("text:Play from beginning", Duration::from_secs(5)));
    step(app.press("id:vod-continue"));
    step(app.wait_until(
        "Continue watching lists the movie",
        Duration::from_secs(5),
        |s| s.count("id:vod-title").unwrap() == 1,
    ));
    step(app.press("label:/^Generated film 01 ·/"));
    step(app.wait_for("text:Play from beginning"));
    step(app.press("text:Resume"));
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));
    let playing = seen.wait(
        app,
        "the movie plays again",
        Duration::from_secs(5),
        |seen| {
            iptv_app::player_opens(0) > opens
                && seen.has_published_source(0)
                && seen.prop(0, "source")["token"] != token
        },
    );
    let opens = iptv_app::player_opens(0);
    let token = playing.prop(0, "source")["token"].clone();
    native(
        app,
        &seen,
        "timeline",
        json!({"token": token, "seekId": 0, "ms": 120_000, "durationMs": 120_000, "seekable": true}),
    );
    native(app, &seen, "state", json!({"state": "ended"}));
    step(
        app.wait_outside("the end saved", Duration::from_secs(5), || {
            continuing(&fixture._home) == 0
        }),
    );
    back_to_details(app);
    step(app.back());
    step(app.wait_for_gone("text:Play from beginning", Duration::from_secs(5)));
    step(app.wait_until(
        "Continue watching read again: the finished movie left it",
        Duration::from_secs(5),
        |s| s.count("id:vod-title").unwrap() == 0,
    ));
    assert!(app.screen().matches("id:vod-screen").unwrap());
    assert_eq!(iptv_app::player_opens(0), opens, "Back opens nothing");
    seen.never("player changed", |s| s.player(0) != player);
}

/// Continue watching under name order holds more titles than its first
/// page: a movie chosen pages down and played, Back twice returns to that
/// category read again with the focus still on the movie, by identity
/// (#147), and opens nothing.
#[test]
fn back_from_a_movie_keeps_a_deep_continue_watching_title_focused() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |_| {});
    let seen = fixture.seen.clone();
    // A second playlist's 40 films sort before the first one's 48; every
    // film is part watched, so Generated film 48 is the 88th, past the
    // first page of 80.
    let path = crate::isolated::data_dir(fixture._home.path()).join("iptv.sqlite");
    let mut store = crate::isolated::open_database(&path).unwrap();
    let extra = store
        .add_source(&Source {
            name: "Generated extra playlist".into(),
            config: SourceConfig::Xtream(XtreamCredentials {
                server_url: fixture._server.base.clone(),
                username: Secret::new("generated-extra"),
                password: Secret::new("generated-pass"),
                user_agent: None,
            }),
        })
        .unwrap();
    let films: Vec<String> = (1..=40)
        .map(|i| {
            format!(
                r#"{{"stream_id": {i}, "name": "Generated extra {i:02}", "container_extension": "mp4"}}"#
            )
        })
        .collect();
    let films = iptv_providers::xtream::parse_vod_streams(&HttpResponse::ok(format!(
        "[{}]",
        films.join(",")
    )))
    .unwrap();
    store
        .replace_catalog(extra, &[], &[], &films.items, &[])
        .unwrap();
    store
        .set_source_policy(
            extra,
            iptv_store_sqlite::SourcePolicy {
                refresh_on_start: false,
                ..Default::default()
            },
        )
        .unwrap();
    let all = iptv_core::vod::Query {
        kind: iptv_core::vod::Kind::Movie,
        ..Default::default()
    };
    let (cards, _) = store.vod_page(&all, 0, 200).unwrap();
    assert_eq!(cards.len(), MOVIES + 40);
    for card in &cards {
        store
            .save_vod_progress(
                &card.key,
                None,
                iptv_core::vod::Progress {
                    position_ms: 37_000,
                    duration_ms: Some(120_000),
                    completed: false,
                },
            )
            .unwrap();
    }
    drop(store);
    let app = &mut fixture.app;
    let deep = "label:/^Generated film 48 ·/";

    step(app.press("id:navigation-rail >> label:Movies"));
    // Let All movies populate first. Both categories show the same first
    // page, and Load more ignores presses while the replacement is loading.
    step(app.wait_for("text:1 / 80+"));
    step(app.press("id:vod-continue"));
    step(app.wait_until(
        "Continue watching has loaded its first page",
        Duration::from_secs(5),
        |s| {
            s.accessibility_state("id:vod-continue")
                .is_ok_and(|state| state.selected)
                && !s.matches("id:vod-screen >> text:Loading…").unwrap()
                && s.matches("text:1 / 80+").unwrap()
        },
    ));
    step(app.press("text:Load more"));
    let total = MOVIES + 40;
    step(app.wait_for(&format!("text:1 / {total}")));
    // The keyboard walks down to the deep film, the list scrolling with it.
    step(app.press_key("right"));
    for _ in 1..total {
        step(app.press_key("down"));
    }
    step(app.wait_for(&format!("text:{total} / {total}")));
    assert!(
        app.screen()
            .accessibility_state(deep)
            .is_ok_and(|state| state.selected),
        "the deep film focused"
    );
    step(app.press_key("enter"));
    step(app.wait_for("text:Play from beginning"));
    step(app.press("text:Resume"));
    step(app.wait_for_gone("id:vod-screen", Duration::from_secs(5)));
    let playing = seen.wait(app, "the movie plays", Duration::from_secs(5), |seen| {
        iptv_app::player_has_source(0) && seen.has_published_source(0)
    });
    let opens = iptv_app::player_opens(0);
    let player = playing.player(0);
    let token = playing.prop(0, "source")["token"].clone();
    native(
        app,
        &seen,
        "timeline",
        json!({"token": token, "seekId": 0, "ms": 50_000, "durationMs": 120_000, "seekable": true}),
    );
    back_to_details(app);
    step(app.back());
    step(app.wait_for_gone("text:Play from beginning", Duration::from_secs(5)));
    step(app.wait_until(
        "Continue watching read again, the deep movie focused",
        Duration::from_secs(5),
        |s| {
            s.matches(&format!("text:{total} / {total}")).unwrap()
                && s.matches("id:vod-focused-metadata >> text:Generated film 48")
                    .unwrap()
        },
    ));
    // The list scrolls to the film: its row is drawn and selected (#176).
    step(app.wait_until(
        "the deep film's row shown and selected",
        Duration::from_secs(5),
        |s| card_shown_and_selected(s, deep),
    ));
    assert_eq!(iptv_app::player_opens(0), opens, "Back opens nothing");
    seen.never("player changed", |s| s.player(0) != player);
    // A click on the row shown opens its details; a plain Back, with no
    // list read again, returns to it shown and selected.
    step(app.press(deep));
    step(app.wait_for("text:Play from beginning"));
    step(app.back());
    step(app.wait_for_gone("text:Play from beginning", Duration::from_secs(5)));
    step(app.wait_until(
        "the deep film's row shown and selected again",
        Duration::from_secs(5),
        |s| {
            s.matches(&format!("text:{total} / {total}")).unwrap()
                && card_shown_and_selected(s, deep)
        },
    ));
    assert_eq!(iptv_app::player_opens(0), opens, "details open nothing");
}

/// The stream `surface`'s player was given last.
fn surface_stream(seen: &Desktop, surface: usize) -> String {
    if seen.player(surface).is_none() {
        return String::new();
    }
    let source = seen.prop(surface, "source");
    crate::support::upstream_source(&source)["url"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// The stream surface 0's player was given last.
fn main_stream(seen: &Desktop) -> String {
    surface_stream(seen, 0)
}

/// #156: with autoplay on, a right-click on another channel focuses it
/// and opens its menu; dismissing the menu (Back, Backspace) tunes nothing
/// until the viewer moves the focus. A click on it still plays, and a
/// menu action that plays still does.
#[test]
fn with_autoplay_dismissing_a_right_clicked_menu_tunes_nothing() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_controlled(home, 3, |settings| {
        settings
            .set("guide.switch_delay", Setting::ms(500))
            .unwrap();
        settings.set("guide.autoplay", Setting::Bool(true)).unwrap();
    });
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    // Move focus deliberately so both the engine and the observer have a
    // known stream before sampling the baseline.
    let switch = Duration::from_millis(500);
    step(app.press(&format!("id:guide-ui >> text:{}", channel(2))));
    step(app.run_for(switch));
    let playing = seen.wait(app, "Desk 02 playing", Duration::from_secs(5), |seen| {
        main_stream(seen).ends_with("/2.m3u8")
    });
    let opens = iptv_app::player_opens(0);
    let before = main_stream(&playing);

    for (n, dismiss) in [(3, "Back"), (5, "Backspace")] {
        step(app.right_click(&format!("id:guide-ui >> text:{}", channel(n))));
        step(app.wait_for("id:menu-panel >> text:Add to favorites"));
        if dismiss == "Back" {
            step(app.back());
        } else {
            step(app.press_key("backspace"));
        }
        menu_closed(app);
        step(app.run_for(switch));
        crate::personalization::observe_native_workers(app);
        assert_eq!(
            iptv_app::player_opens(0),
            opens,
            "{dismiss} on Desk {n:02}'s menu tunes nothing"
        );
        seen.never("main stream changed", |s| main_stream(s) != before);
    }

    // A key moves the focus on from Desk 05: autoplay as before.
    step(app.press_key("down"));
    step(app.run_for(switch));
    seen.wait(
        app,
        "autoplay tunes the next channel",
        Duration::from_secs(5),
        |seen| main_stream(seen).ends_with("/6.m3u8"),
    );

    assert_eq!(iptv_app::player_opens(0), opens + 1, "only Desk 06 tuned");

    // A click on a right-clicked channel is a choice: it plays.
    step(app.right_click(&format!("id:guide-ui >> text:{}", channel(8))));
    step(app.wait_for("id:menu-panel >> text:Add to favorites"));
    step(app.back());
    menu_closed(app);
    step(app.press(&format!("id:guide-ui >> text:{}", channel(8))));
    step(app.run_for(switch));
    seen.wait(
        app,
        "the chosen channel plays",
        Duration::from_secs(5),
        |seen| main_stream(seen).ends_with("/8.m3u8"),
    );

    // A menu action that plays still plays: Open in new window.
    {
        for _ in 0..3 {
            if !video_full_screen(app) {
                break;
            }
            step(app.back());
        }
        step(app.right_click(&format!("id:guide-ui >> text:{}", channel(10))));
        step(app.wait_for("id:menu-panel >> text:Open in new window"));
        step(app.press("id:menu-panel >> text:Open in new window"));
        seen.wait(
            app,
            "the new window plays Desk 10",
            Duration::from_secs(5),
            |s| iptv_app::player_has_source(1) && surface_stream(s, 1).ends_with("/10.m3u8"),
        );
        seen.never("main stream changed", |s| {
            !main_stream(s).ends_with("/8.m3u8")
        });
    }
}

#[test]
fn a_secondary_chooser_reopens_its_child_and_applies_the_focused_choice() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();
    let lab = cfg!(feature = "mixed-pilot") && std::env::var_os("PATINA_LAB_SLOTS").is_some();
    play_then_guide(app, &seen, 3);
    step(app.right_click(&format!("id:guide-ui >> text:{}", channel(5))));
    step(app.press("id:menu-panel >> text:Open in new window"));
    let starting = seen.wait(app, "both players are ready", Duration::from_secs(5), |s| {
        surface_stream(s, 1).ends_with("/5.m3u8") && s.prop(0, "pictureSize") == json!("normal")
    });
    let video = "id:auxiliary-player-1 >> label:Video";
    let more = "id:auxiliary-player-1 >> id:play-bar-more";
    let child = "id:auxiliary-player-1 >> id:chooser-panel >> text:Picture size";
    let scope = "id:auxiliary-player-1 >> id:chooser-items";
    step(app.press(video));
    step(app.set_viewport(Size::new(px(490.0), px(620.0))));
    step(app.hover(video));
    step(app.wait_for(more));
    let open_child = |app: &mut Headless| {
        step(app.press(more));
        step(app.wait_for("id:auxiliary-player-1 >> id:chooser-panel >> text:More options"));
        if lab {
            step(app.wait_for("id:auxiliary-player-1 >> id:tsx-chooser-items"));
        }
        step(app.press(&format!("{scope} >> text:/Picture size|Display/")));
        step(app.wait_for(child));
        step(app.wait_for(&format!("{scope} >> text:/Normal/")));
    };

    open_child(app);
    let old_row = lab.then(|| {
        app.screen()
            .press_target(&format!("{scope} >> text:/Normal/"))
            .expect("unambiguous mounted picture size choice")
            .expect("enabled choice")
    });
    step(app.press_key("escape"));
    step(app.wait_for_gone(child, Duration::from_secs(5)));
    assert_eq!(
        seen.wait(
            app,
            "the peer keeps its picture size",
            Duration::from_secs(5),
            |s| { s.prop(1, "pictureSize") == json!("normal") }
        )
        .prop(0, "pictureSize"),
        starting.prop(0, "pictureSize")
    );

    open_child(app);
    if let Some(old_row) = old_row {
        let stale = format!("view:{old_row}");
        step(app.wait_for_gone(&stale, Duration::from_secs(5)));
        assert!(app.press_now(&stale).is_err());
        step(app.wait_for(child));
    }
    for _ in 0..7 {
        step(app.press_key("down"));
    }
    if lab {
        let focused = format!("{scope} >> id:tsx-chooser-focused");
        crate::personalization::wait_for_editor_focus(app, &focused, "2.35:1");
    }
    // The eighth choice starts below the visible rows. Press it after focus moves.
    step(app.press(&format!("{scope} >> text:2.35:1")));
    step(app.wait_for_gone(child, Duration::from_secs(5)));
    seen.wait(
        app,
        "only the peer changes picture size",
        Duration::from_secs(5),
        |s| {
            s.prop(1, "pictureSize") == json!("2.35:1")
                && s.prop(0, "pictureSize") == starting.prop(0, "pictureSize")
        },
    );
}

/// A secondary player window's play-bar channel zap with a nonzero
/// `guide.switch_delay` and `player.info_on_switch` off still shows its banner
/// when the stream opens (#285): `start_secondary_admitted` must not clear
/// `touch_zapped` before `browse_playback::run` reads it.
#[test]
fn a_secondary_window_touch_zap_keeps_its_banner_after_switch_delay() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start(home, |settings| {
        settings
            .set("guide.switch_delay", Setting::ms(5_000))
            .unwrap();
        settings
            .set("player.info_on_switch", Setting::Bool(false))
            .unwrap();
    });
    let app = &mut fixture.app;
    let seen = fixture.seen.clone();

    // Open a secondary player window playing Desk 05 in full screen.
    step(app.right_click(&format!("id:guide-ui >> text:{}", channel(5))));
    step(app.wait_for("id:menu-panel >> text:Open in new window"));
    step(app.press("id:menu-panel >> text:Open in new window"));
    seen.wait(
        app,
        "the secondary window plays",
        Duration::from_secs(5),
        |seen| surface_stream(seen, 1).ends_with("/5.m3u8"),
    );
    step(app.wait_for("id:auxiliary-player-1 >> label:Video"));

    // Show the play bar in the secondary window, tap Next channel (Desk 06),
    // and let the play bar auto-hide before the switch delay fires so the
    // banner path runs when the stream opens.
    step(app.hover("id:auxiliary-player-1 >> label:Video"));
    if !app
        .screen()
        .matches("id:auxiliary-player-1 >> id:play-bar-next-channel")
        .unwrap()
    {
        step(app.press("id:auxiliary-player-1 >> label:Video"));
    }
    let next = if std::env::var_os("PATINA_LAB_SLOTS").is_some() {
        "id:auxiliary-player-1 >> id:tsx-play-bar >> id:play-bar-next-channel"
    } else {
        "id:auxiliary-player-1 >> id:play-bar-next-channel"
    };
    step(app.wait_for(next));
    step(app.press(next));
    step(app.run_for(Duration::from_secs(5))); // Configured switch delay.
    step(app.wait_for_gone(
        "id:auxiliary-player-1 >> id:play-bar-next-channel",
        Duration::from_secs(5),
    ));

    // Once the switch delay elapses and Desk 06 opens, the banner must show
    // even though `player.info_on_switch` is off.
    seen.wait(
        app,
        "the secondary window switches to Desk 06",
        Duration::from_secs(5),
        |seen| surface_stream(seen, 1).ends_with("/6.m3u8"),
    );
    step(app.wait_for("id:auxiliary-player-1 >> id:player-banner >> text:/Desk 06/"));
}

/// Hold the recorder's first result for a library with one scheduled job.
fn start_with_recording_reply_held(
    home: crate::isolated::Home,
) -> (Fixture, iptv_runtime::boundary_delay::BoundaryHold) {
    let reply = iptv_runtime::boundary_delay::hold_next("recording_startup", "jobs");
    let mut fixture = start_with(home, |_| {}, 3, 1);
    step(fixture.app.wait_outside(
        "the recorder's first job result is held",
        Duration::from_secs(5),
        || reply.is_entered(),
    ));
    step(fixture.app.wait_for("id:guide-row >> text:Desk 03"));
    (fixture, reply)
}

#[test]
fn close_while_recorder_starts_asks_after_the_jobs_arrive() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_CLOSE_ASKS", "1")],
    ) else {
        return;
    };
    let (mut fixture, reply) = start_with_recording_reply_held(home);
    let app = &mut fixture.app;
    step(app.press_window_close("main"));
    assert!(main_visible(app));
    fixture.seen.never("unexpected quit", |s| s.quit);
    assert!(!app.screen().matches("id:quit-confirm").unwrap());

    reply.release();
    step(app.wait_for("id:quit-confirm"));
    assert!(main_visible(app));
}

#[test]
fn explicit_quit_replaces_the_window_close_while_the_recorder_starts() {
    let Some(home) = isolated!() else { return };
    let (mut fixture, reply) = start_with_recording_reply_held(home);
    let app = &mut fixture.app;
    step(app.press_window_close("main"));
    step(app.quit_request());
    assert!(main_visible(app));
    fixture.seen.never("unexpected quit", |s| s.quit);

    reply.release();
    let keep = if std::env::var_os("PATINA_LAB_SLOTS").is_some() {
        "id:quit-confirm >> id:tsx-confirmation >> id:quit-confirm-keep"
    } else {
        "id:quit-confirm >> id:quit-confirm-keep"
    };
    step(app.wait_for(keep));
    step(app.press(keep));
    step(app.wait_for_gone("id:quit-confirm", Duration::from_secs(5)));
    assert!(main_visible(app));
    fixture
        .seen
        .never("Keep recording did not quit", |s| s.quit);
}

#[test]
fn close_while_recorder_starts_quits_if_the_jobs_do_not_arrive() {
    let Some(home) = isolated!() else { return };
    let (mut fixture, reply) = start_with_recording_reply_held(home);
    let app = &mut fixture.app;
    let timeout = iptv_runtime::boundary_delay::hold_next("recording_startup", "timed_out");
    step(app.press_window_close("main"));
    // The recorder's timer fired, but its answer has not reached the close decision.
    step(
        app.wait_outside("job readiness timed out", Duration::from_secs(8), || {
            timeout.is_entered()
        }),
    );
    fixture
        .seen
        .never("give the recorder time to read its jobs", |s| s.quit);
    timeout.release();
    fixture
        .seen
        .wait(app, "Patina quits", Duration::from_secs(8), |seen| {
            seen.quit
        });
    assert!(!app.screen().matches("id:quit-confirm").unwrap());
    reply.release();
}

#[test]
fn close_while_recorder_starts_is_cancelled_by_a_new_window() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_CLOSE_ASKS", "1")],
    ) else {
        return;
    };
    let (mut fixture, reply) = start_with_recording_reply_held(home);
    let app = &mut fixture.app;
    step(app.press_window_close("main"));
    step(app.press_key("mod+n"));
    step(app.wait_for("id:auxiliary-player-1 >> id:guide-ui"));
    reply.release();

    step(app.press_window_close("player-window-1"));
    step(app.wait_for_gone("id:auxiliary-player-1", Duration::from_secs(5)));
    assert!(main_visible(app));
    fixture.seen.never("unexpected quit", |s| s.quit);
    assert!(!app.screen().matches("id:quit-confirm").unwrap());
    step(app.press_window_close("main"));
    step(app.wait_for("id:quit-confirm"));
}

#[test]
fn close_while_recorder_starts_yields_to_system_shutdown() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_SYSTEM_CLOSE", "1")],
    ) else {
        return;
    };
    let (mut fixture, reply) = start_with_recording_reply_held(home);
    let app = &mut fixture.app;
    // Park the native quit request before its timer can compete with system shutdown.
    let pending = iptv_runtime::boundary_delay::hold_next("recording_startup", "before_timeout");
    step(app.quit_request());
    step(app.wait_outside(
        "native quit awaiting recorder readiness",
        Duration::from_secs(5),
        || pending.is_entered(),
    ));
    fixture.seen.never("unexpected quit", |s| s.quit);
    step(app.press_window_close("main"));
    fixture.seen.wait(
        app,
        "system quit bypasses the job read",
        Duration::from_secs(1),
        |seen| seen.quit,
    );
    assert!(!app.screen().matches("id:quit-confirm").unwrap());
    pending.release();
    reply.release();
}

/// Clicks a control of a loaded design the way a mouse does: the pointer arrives
/// first. Designs still redraw their page just after startup, and a click sent
/// without that step can start on a control that is replaced before it ends.
fn click(app: &mut Headless, selector: &str) {
    step(app.wait_for(selector));
    step(app.hover(selector));
    step(app.press(selector));
}

/// Opens the guide's navigation rail in `root` (`id:app-ui` or
/// `id:auxiliary-player-1`) and presses `label` (`Settings`, `Movies`, ...).
pub(super) fn open_window_rail_item(app: &mut Headless, root: &str, label: &str) {
    if std::env::var_os("PATINA_TEST_TOP_NAV").is_some() {
        let view = std::env::var("PATINA_TEST_VIEW").unwrap();
        let item = format!("{root} >> id:{view}-top-navigation >> label:{label}");
        click(app, &item);
        return;
    }
    if let Ok(home) = std::env::var("PATINA_TEST_HOME") {
        let shortcut = format!("{root} >> id:{home}-guide >> role:button[{label}]");
        click(app, &shortcut);
        return;
    }
    if let Ok(view) = std::env::var("PATINA_TEST_VIEW") {
        let button = format!("{root} >> id:{view}-guide-open-rail");
        click(app, &button);
        let item = format!("{root} >> id:navigation-rail >> label:{label}");
        step(app.wait_for(&item));
        step(app.press(&item));
        return;
    }
    let back = format!("{root} >> id:guide-corner-back >> label:Groups");
    if app.screen().matches(&back).unwrap() {
        step(app.press(&back));
    }
    let item = format!("{root} >> id:navigation-rail >> label:{label}");
    step(app.wait_for(&item));
    step(app.press(&item));
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn navigation_rail_matches_rust_clicks_keys_and_selection_in_each_window() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    let mixed = std::env::var_os("PATINA_LAB_SLOTS").is_some();
    let rail = if mixed {
        "id:navigation-rail >> id:tsx-navigation-rail"
    } else {
        "id:navigation-rail"
    };
    let tab = |window: &str, label: &str| format!("{window} >> {rail} >> role:tab[{label}]");
    let main = "id:app-ui";
    let live = tab(main, "Live TV");
    let search = tab(main, "Search");
    step(app.wait_for(&live));

    for surface in 1..=3 {
        step(app.press_key("mod+n"));
        let peer = format!("id:auxiliary-player-{surface}");
        step(app.wait_for(&format!("{peer} >> id:guide-ui")));
        open_window_rail_item(app, &peer, "Live TV");
        let peer_live = tab(peer.as_str(), "Live TV");
        step(app.wait_for(&peer_live));
        assert!(
            app.screen()
                .accessibility_state(&peer_live)
                .unwrap()
                .selected
        );
    }

    // Moving the keyboard cursor onto Search leaves Live TV selected.
    // The click returns keyboard input to main after opening the peers.
    step(app.press(&live));
    step(app.press_key("left"));
    let focus_fill = (iptv_app::theme::FOCUSED_CELL << 8) | 0xff;
    step(app.wait_until(
        "the rail's Search tab takes keyboard focus",
        Duration::from_secs(5),
        |screen| {
            screen.view_style(&search).is_ok_and(|style| {
                style.and_then(|style| style.background_color) == Some(focus_fill)
            })
        },
    ));
    assert!(app.screen().accessibility_state(&live).unwrap().selected);
    assert!(!app.screen().accessibility_state(&search).unwrap().selected);
    step(app.press_key("enter"));
    step(app.wait_for("id:app-ui >> id:search-field"));
    step(app.back_until("Search closes", 3, |screen| {
        screen.matches("id:app-ui >> id:search-screen") == Ok(false)
            && screen.matches(&live) == Ok(true)
    }));

    // A peer can move and activate its rail cursor without driving the main window.
    let peer = "id:auxiliary-player-1";
    let peer_live = tab(peer, "Live TV");
    let peer_search = tab(peer, "Search");
    let main_search_paint = app.screen().view_style(&search).unwrap();
    step(app.press(&peer_live));
    step(app.press_key("left"));
    step(app.wait_until(
        "the peer's Search tab takes keyboard focus",
        Duration::from_secs(5),
        |screen| {
            screen.view_style(&peer_search).is_ok_and(|style| {
                style.and_then(|style| style.background_color) == Some(focus_fill)
            })
        },
    ));
    assert_eq!(app.screen().view_style(&search).unwrap(), main_search_paint);
    assert!(
        app.screen()
            .accessibility_state(&peer_live)
            .unwrap()
            .selected
    );
    assert!(
        !app.screen()
            .accessibility_state(&peer_search)
            .unwrap()
            .selected
    );
    step(app.press_key("enter"));
    step(app.wait_for("id:auxiliary-player-1 >> id:search-field"));
    assert!(
        !app.screen()
            .matches("id:app-ui >> id:search-screen")
            .unwrap()
    );
    step(app.press("id:auxiliary-player-1 >> id:search-screen >> role:button[Close]"));
    step(app.wait_for_gone(
        "id:auxiliary-player-1 >> id:search-screen",
        Duration::from_secs(5),
    ));

    // Each click is dispatched through the mounted row in its own window.
    for surface in 1..=3 {
        let peer = format!("id:auxiliary-player-{surface}");
        step(app.press(&tab(peer.as_str(), "Settings")));
        step(app.wait_for(&format!("{peer} >> id:settings-screen")));
        assert!(
            !app.screen()
                .matches("id:app-ui >> id:settings-screen")
                .unwrap()
        );
    }
    step(app.press(&tab(main, "Settings")));
    step(app.wait_for("id:app-ui >> id:settings-screen"));
}

/// Waits for `settings.json` under `home` to persist `key = expected`.
fn wait_for_saved_global_setting(
    app: &mut Headless,
    home: &crate::isolated::Home,
    key: &str,
    expected: Setting,
) {
    let path = home.data_dir().join("settings.json");
    step(app.wait_outside(
        &format!("settings.json persists {key}"),
        Duration::from_secs(10),
        || {
            std::fs::read_to_string(&path)
                .ok()
                .and_then(|json| iptv_settings::Settings::from_json(&json).ok())
                .is_some_and(|(settings, report)| {
                    report.is_clean()
                        && settings.stored(key, &iptv_settings::Target::Global) == Some(&expected)
                })
        },
    ));
}

/// Secondary regular desktop windows own an independent Settings editor
/// while sharing committed preferences with peer windows (`docs/window-symmetry.md`).
#[test]
fn secondary_window_opens_settings_and_syncs_preferences_independently() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;

    step(app.press_key("mod+n"));
    step(app.wait_for("id:auxiliary-player-1 >> id:guide-ui"));

    // Open Settings in the secondary window without opening it in main.
    open_window_rail_item(app, "id:auxiliary-player-1", "Settings");
    let secondary_screen = "id:auxiliary-player-1 >> id:settings-screen";
    let main_screen = "id:app-ui >> id:settings-screen";
    let secondary_switch = "id:auxiliary-player-1 >> id:settings-content >> role:switch[/Play the last channel on start/]";
    let main_switch =
        "id:app-ui >> id:settings-content >> role:switch[/Play the last channel on start/]";
    step(app.wait_for(secondary_screen));
    step(app.wait_for(secondary_switch));
    #[cfg(feature = "mixed-pilot")]
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_some() {
        step(app.wait_for("id:tsx-peer >> id:row-general.resume_last_channel"));
    }
    assert!(
        !app.screen().matches(main_screen).unwrap(),
        "opening Settings in the secondary window leaves main on its guide"
    );
    assert_eq!(
        app.screen()
            .accessibility_state(secondary_switch)
            .unwrap()
            .checked,
        Some(nsh_core::Checked::False)
    );

    // Toggle a preference in the secondary window and verify durable persistence.
    step(app.press(secondary_switch));
    step(app.wait_until(
        "secondary Settings switch reflects the new preference",
        Duration::from_secs(5),
        |screen| {
            screen
                .accessibility_state(secondary_switch)
                .is_ok_and(|state| state.checked == Some(nsh_core::Checked::True))
        },
    ));
    wait_for_saved_global_setting(
        app,
        &fixture._home,
        "general.resume_last_channel",
        Setting::Bool(true),
    );

    // Opening Settings in main reflects the committed value, and closing the
    // secondary editor leaves main's editor open.
    #[cfg(feature = "mixed-pilot")]
    let pilot_start = std::time::Instant::now();
    open_window_rail_item(app, "id:app-ui", "Settings");
    step(app.wait_for(main_screen));
    step(app.wait_for(main_switch));
    #[cfg(feature = "mixed-pilot")]
    eprintln!("PILOT settings {}", pilot_start.elapsed().as_micros());
    step(app.wait_until(
        "main Settings switch shows the preference saved from the secondary window",
        Duration::from_secs(5),
        |screen| {
            screen
                .accessibility_state(main_switch)
                .is_ok_and(|state| state.checked == Some(nsh_core::Checked::True))
        },
    ));

    #[cfg(feature = "mixed-pilot")]
    {
        if std::env::var_os("PATINA_MIXED_BUNDLE").is_some() {
            step(app.wait_for("id:tsx-settings >> id:row-general.resume_last_channel"));
        }
        if std::env::var_os("PATINA_STALE_PROBE").is_some() {
            step(app.press("id:tsx-settings >> id:probe"));
            step(app.wait_for("id:tsx-settings >> id:probed"));
            assert!(app.screen().matches(secondary_switch).unwrap());
        }
        step(app.press(main_switch));
        wait_for_saved_global_setting(
            app,
            &fixture._home,
            "general.resume_last_channel",
            Setting::Bool(false),
        );
        step(app.wait_until(
            "secondary switch reflects main save",
            Duration::from_secs(5),
            |screen| {
                screen
                    .accessibility_state(secondary_switch)
                    .is_ok_and(|state| state.checked == Some(nsh_core::Checked::False))
            },
        ));
    }
    step(app.press("id:auxiliary-player-1 >> id:settings-content >> role:button[Close]"));
    step(app.wait_for_gone(secondary_screen, Duration::from_secs(5)));
    assert!(
        app.screen().matches(main_screen).unwrap(),
        "closing the secondary Settings editor leaves main's editor open"
    );

    step(app.press("id:app-ui >> id:settings-content >> role:button[Close]"));
    step(app.wait_for_gone(main_screen, Duration::from_secs(5)));
    #[cfg(feature = "mixed-pilot")]
    {
        open_window_rail_item(app, "id:app-ui", "Settings");
        step(app.wait_for(main_switch));
        if std::env::var_os("PATINA_STALE_PROBE").is_some() {
            step(app.press("id:tsx-settings >> id:probe"));
            step(app.wait_for("id:tsx-settings >> id:probed"));
        }
        assert_eq!(
            app.screen()
                .accessibility_state(main_switch)
                .unwrap()
                .checked,
            Some(nsh_core::Checked::False)
        );
    }
}

/// Secondary regular desktop windows browse and play Movies independently
/// without disturbing the main window's guide or live preview.
#[test]
fn secondary_window_browses_movies_independently_of_main_window() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let seen = fixture.seen.clone();
    let app = &mut fixture.app;

    play_then_guide(app, &seen, 3);
    let main_opens = iptv_app::player_opens(0);

    step(app.press_key("mod+n"));
    step(app.wait_for("id:auxiliary-player-1 >> id:guide-ui"));

    // Open Movies in the secondary window; main stays on its guide and preview.
    open_window_rail_item(app, "id:auxiliary-player-1", "Movies");
    let secondary_vod = "id:auxiliary-player-1 >> id:vod-screen";
    let movie_card = "id:auxiliary-player-1 >> label:/^Generated film 01 ·/";
    step(app.wait_for(secondary_vod));
    step(app.wait_for(movie_card));
    assert!(
        !app.screen().matches("id:app-ui >> id:vod-screen").unwrap(),
        "opening Movies in the secondary window leaves main on its guide"
    );
    assert!(iptv_app::player_has_source(0));
    assert_eq!(iptv_app::player_opens(0), main_opens);

    // Start the movie in the secondary window and confirm surface 1 plays it
    // without reopening or stopping main's preview on surface 0.
    step(app.press(movie_card));
    step(app.wait_for("id:auxiliary-player-1 >> text:Play from beginning"));
    step(app.press("id:auxiliary-player-1 >> text:Play"));
    step(app.wait_for_gone(secondary_vod, Duration::from_secs(5)));
    seen.wait(
        app,
        "secondary window plays the selected movie",
        Duration::from_secs(5),
        |state| iptv_app::player_has_source(1) && state.has_published_source(1),
    );
    assert!(iptv_app::player_has_source(0));
    assert_eq!(iptv_app::player_opens(0), main_opens);
}

/// Wave 0 desktop window symmetry (`docs/window-symmetry.md`):
/// open B from A's play bar, play a different channel, close A, then from
/// surviving B open Settings, change a preference, browse and play Movies,
/// open C without reviving A, and quit only when the final regular window closes.
#[test]
fn closing_main_leaves_secondary_window_usable_for_settings_movies_and_new_window() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let seen = fixture.seen.clone();
    let app = &mut fixture.app;

    // Play Desk 03 in A, expand to full screen, and open B from A's play bar.
    play_then_guide(app, &seen, 3);
    step(app.press(&format!("id:guide-ui >> text:{}", channel(3))));
    step(app.hover("id:app-ui >> label:Video"));
    step(app.play_bar_option("New window"));
    step(app.wait_for("id:auxiliary-player-1 >> id:guide-ui"));

    // Play a different channel in B, then close A.
    step(app.press(&format!(
        "id:auxiliary-player-1 >> id:guide-row >> text:{}",
        channel(6)
    )));
    step(app.run_for(SWITCH_DELAY));
    seen.wait(
        app,
        "secondary window plays Desk 06",
        Duration::from_secs(5),
        |state| iptv_app::player_has_source(1) && state.has_published_source(1),
    );

    step(app.press_window_close("main"));
    step(app.wait_outside(
        "main playback stopped on close",
        Duration::from_secs(5),
        || !iptv_app::player_has_source(0),
    ));
    wait_main_visible(app, false);
    assert!(!main_visible(app));
    assert!(
        iptv_app::player_has_source(1),
        "B keeps playing after A closes"
    );
    seen.never("no quit while B survives", |s| s.quit);

    // From surviving B, open Settings and change a preference.
    open_window_rail_item(app, "id:auxiliary-player-1", "Settings");
    let secondary_settings = "id:auxiliary-player-1 >> id:settings-screen";
    let resume_switch = "id:auxiliary-player-1 >> id:settings-content >> role:switch[/Play the last channel on start/]";
    step(app.wait_for(secondary_settings));
    step(app.wait_for(resume_switch));
    step(app.press(resume_switch));
    wait_for_saved_global_setting(
        app,
        &fixture._home,
        "general.resume_last_channel",
        Setting::Bool(true),
    );
    step(app.press("id:auxiliary-player-1 >> id:settings-content >> role:button[Close]"));
    step(app.wait_for_gone(secondary_settings, Duration::from_secs(5)));

    // From surviving B, browse Movies and start a movie.
    let b_opens = iptv_app::player_opens(1);
    open_window_rail_item(app, "id:auxiliary-player-1", "Movies");
    let secondary_vod = "id:auxiliary-player-1 >> id:vod-screen";
    let movie_card = "id:auxiliary-player-1 >> label:/^Generated film 01 ·/";
    step(app.wait_for(secondary_vod));
    step(app.wait_for(movie_card));
    step(app.press(movie_card));
    step(app.wait_for("id:auxiliary-player-1 >> text:Play from beginning"));
    step(app.press("id:auxiliary-player-1 >> text:Play"));
    step(app.wait_for_gone(secondary_vod, Duration::from_secs(5)));
    seen.wait(
        app,
        "surviving B plays the movie",
        Duration::from_secs(5),
        |state| {
            iptv_app::player_opens(1) > b_opens
                && iptv_app::player_has_source(1)
                && state.has_published_source(1)
        },
    );

    // From surviving B, open C without reviving A's closed session.
    step(app.press("id:auxiliary-player-1 >> label:Video"));
    assert!(
        app.window_state("player-window-1")
            .unwrap()
            .unwrap()
            .focused
    );
    step(app.press_key("mod+n"));
    step(app.wait_for("id:auxiliary-player-2 >> id:guide-ui"));
    assert!(app.window_state("player-window-2").unwrap().is_some());
    assert!(
        !main_visible(app),
        "opening C from surviving B must not revive A's closed session"
    );

    // Closing C leaves B running; closing B (the last regular window) quits.
    step(app.press_window_close("player-window-2"));
    step(app.wait_for_gone("id:auxiliary-player-2", Duration::from_secs(5)));
    seen.never("no quit while B remains open", |s| s.quit);
    step(app.press_window_close("player-window-1"));
    seen.wait(
        app,
        "Patina quits when the last regular window closes",
        Duration::from_secs(15),
        |s| s.quit,
    );
}

#[test]
fn a_split_guide_can_open_a_peer_that_outlives_its_opener() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    play_then_guide(app, &fixture.seen, 3);
    let initial_opens = iptv_app::player_opens(0);
    step(app.press_key("mod+n"));
    let row = format!(
        "id:auxiliary-player-1 >> id:guide-ui >> text:{}",
        channel(6)
    );
    step(app.wait_for(&row));
    step(app.right_click(&row));
    step(app.press("id:auxiliary-player-1 >> id:menu-panel >> text:Open in new window"));
    fixture.seen.wait(
        app,
        "the third window owns playback",
        Duration::from_secs(5),
        |state| iptv_app::player_has_source(2) && state.has_published_source(2),
    );
    assert!(!iptv_app::player_has_source(1));
    let peer_opens = iptv_app::player_opens(2);
    step(app.press_window_close("player-window-1"));
    step(app.wait_for_gone("id:auxiliary-player-1", Duration::from_secs(5)));
    assert!(iptv_app::player_has_source(2));
    assert_eq!(iptv_app::player_opens(2), peer_opens);
    assert_eq!(iptv_app::player_opens(0), initial_opens);
    assert!(iptv_app::player_has_source(0));
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_settings_types_follow_registry() {
    let declarations = nsh_core::element::declarations(&iptv_app::mixed::registry(), &[]);
    assert!(!declarations.is_empty());
    assert_eq!(
        nsh_core::element::declarations(&iptv_app::mixed::screens_registry(), &[]),
        declarations,
    );
    let declarations = format!(
        "import type {{ ComponentHostProps, ImageAsset, JSX }} from \"nsh\";\n\n{declarations}"
    );
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mixed/native.d.ts");
    let declarations = format!("{}\n", declarations.trim_end());
    if std::env::var_os("PATINA_WRITE_TYPES").is_some() {
        std::fs::write(&path, &declarations).unwrap();
    }
    assert_eq!(std::fs::read_to_string(path).unwrap(), declarations);
}

#[cfg(feature = "mixed-pilot")]
fn start_mixed_player_info(home: crate::isolated::Home) -> Fixture {
    let os = if cfg!(target_os = "macos") {
        Os::MacOs
    } else {
        Os::Linux
    };
    start_with_store(
        home,
        |settings| {
            crate::browse_fixture::bind_ok_to_info_card(settings);
            settings
                .set("guide.after_choosing", Setting::choice("stay"))
                .unwrap();
            settings.set("guide.switch_delay", Setting::ms(0)).unwrap();
        },
        3,
        0,
        os,
        |_| {},
    )
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_player_info_actions_follow_focus_and_reject_retired_sessions() {
    if std::env::var_os("PATINA_LAB_SLOTS").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start_mixed_player_info(home);
    let app = &mut fixture.app;
    let seen = &fixture.seen;
    step(app.press("id:guide-ui >> text:Desk 01"));
    let initial = seen.wait(
        app,
        "Desk 01 plays in preview",
        Duration::from_secs(5),
        |s| main_stream(s).ends_with("/1.m3u8"),
    );
    step(app.press("id:guide-ui >> text:Desk 01"));
    step(app.wait_for("id:player-banner"));
    step(app.set_environment("a TV", |e| e.idiom = Idiom::Tv));
    step(app.press_key("enter"));

    let panel = "id:tsx-player-panel";
    let controls = "id:player-controls >> text:Picture size · Normal";
    let guide_action = "id:tsx-player-panel >> role:button[TV guide]";
    let more = "id:tsx-player-panel >> role:button[More controls]";
    step(app.wait_for(more));
    let info = "id:tsx-player-info-header";
    step(app.wait_for(&format!("{info} >> text:/Desk 01$/")));
    assert_eq!(app.screen().count(info).unwrap(), 1);
    assert_eq!(app.screen().count("id:player-actions").unwrap(), 1);
    assert_eq!(app.screen().count("id:player-time-line").unwrap(), 1);
    step(app.press_key("right"));
    step(app.run_until(
        "the info panel exposes the Rust cursor",
        Duration::from_secs(2),
        |screen| {
            screen
                .accessibility_state(guide_action)
                .is_ok_and(|state| state.selected)
        },
    ));

    let probe = std::env::var_os("PATINA_PLAYER_PANELS_PROBE").is_some();
    if probe {
        step(app.press("id:player-panel-save"));
        step(app.wait_for("id:player-panel-saved"));
    }
    step(app.press_key("up"));
    let replaced = seen.wait(
        app,
        "Desk 02 replaces the player source",
        Duration::from_secs(5),
        |s| main_stream(s).ends_with("/2.m3u8"),
    );
    assert_eq!(initial.player(0), replaced.player(0));
    step(app.wait_for(&format!("{info} >> text:/Desk 02$/")));
    step(app.wait_for(more));
    if probe {
        step(app.press("id:player-panel-replay"));
        step(app.wait_for("id:player-panel-stale-version"));
    }
    step(app.back());
    step(app.wait_for_gone(panel, Duration::from_secs(2)));
    step(app.press_key("enter"));
    step(app.wait_for(more));
    if probe {
        step(app.press("id:player-panel-replay"));
        step(app.wait_for("id:player-panel-stale-mount"));
    }

    // A fresh TSX press opens the native strip and routes into its native picker.
    step(app.press(more));
    step(app.wait_for_gone(panel, Duration::from_secs(2)));
    step(app.wait_for(controls));
    step(app.press(controls));
    step(app.wait_for("id:chooser-panel >> text:Picture size"));
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn secondary_info_panel_commands_follow_its_own_player() {
    if std::env::var_os("PATINA_LAB_SLOTS").is_none()
        || std::env::var_os("PATINA_PLAYER_PANELS_PROBE").is_none()
    {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start_mixed_player_info(home);
    let app = &mut fixture.app;
    let seen = &fixture.seen;
    play_then_guide(app, seen, 1);
    open_in_new_window(app, 6, 1);
    let initial = seen.wait(
        app,
        "Desk 06 plays in its window",
        Duration::from_secs(5),
        |s| surface_stream(s, 1).ends_with("/6.m3u8"),
    );
    step(app.set_environment("a TV", |e| e.idiom = Idiom::Tv));
    step(app.press_key("enter"));

    let panel = "id:auxiliary-player-1 >> id:tsx-player-panel";
    let more = format!("{panel} >> role:button[More controls]");
    let save = format!("{panel} >> id:player-panel-save");
    let replay = format!("{panel} >> id:player-panel-replay");
    let saved = format!("{panel} >> id:player-panel-saved");
    let controls = "id:auxiliary-player-1 >> id:player-controls >> text:Picture size · Normal";
    step(app.wait_for(&more));
    let body = "id:auxiliary-player-1 >> id:tsx-player-info-header";
    step(app.wait_for(&format!("{body} >> text:/Desk 06$/")));
    let timeline = "id:auxiliary-player-1 >> id:player-time-line";
    step(app.wait_for(timeline));
    let timeline_node = app.screen().id(timeline).unwrap();
    let main_opens = iptv_app::player_opens(0);
    step(app.press(&save));
    step(app.wait_for(&saved));

    step(app.press_key("up"));
    let peer_retune = seen.wait(
        app,
        "Desk 07 replaces the peer source",
        Duration::from_secs(5),
        |s| surface_stream(s, 1).ends_with("/7.m3u8"),
    );
    assert_eq!(initial.player(1), peer_retune.player(1));
    assert!(main_stream(&peer_retune).ends_with("/1.m3u8"));
    assert_eq!(initial.player(0), peer_retune.player(0));
    assert_eq!(iptv_app::player_opens(0), main_opens);
    step(app.wait_for(&format!("{body} >> text:/Desk 07$/")));
    assert_eq!(app.screen().id(timeline), Ok(timeline_node));
    step(app.press(&replay));
    step(app.wait_for(&format!("{panel} >> id:player-panel-stale-version")));

    step(app.press(&save));
    step(app.wait_for(&saved));
    let peer_opens = iptv_app::player_opens(1);
    step(app.press("id:app-ui >> id:guide-ui >> text:Desk 03"));
    let main_retune = seen.wait(
        app,
        "Desk 03 replaces the main source",
        Duration::from_secs(5),
        |s| main_stream(s).ends_with("/3.m3u8"),
    );
    assert_eq!(peer_retune.player(1), main_retune.player(1));
    assert!(surface_stream(&main_retune, 1).ends_with("/7.m3u8"));
    assert_eq!(iptv_app::player_opens(1), peer_opens);
    step(app.wait_for(&format!("{body} >> text:/Desk 07$/")));
    assert_eq!(app.screen().id(timeline), Ok(timeline_node));
    assert!(
        !app.screen()
            .matches(&format!("{body} >> text:/Desk 03$/"))
            .unwrap()
    );
    step(app.wait_for(&saved));
    step(app.press(&replay));
    step(app.wait_for(controls));
    step(app.press_key("escape"));
    step(app.wait_for_gone(controls, Duration::from_secs(2)));

    let main_opens = iptv_app::player_opens(0);
    app.engine().control().dispatch_event(
        main_retune.player(1).unwrap(),
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "error".into(),
            data: json!({ "code": "ERROR_CODE_HTTPS_DOWNGRADE" }),
        },
    );
    let peer_retry = "id:auxiliary-player-1 >> id:tsx-player-status >> id:player-retry";
    step(app.wait_for(peer_retry));
    assert_eq!(
        app.screen()
            .count("id:tsx-player-status >> id:player-retry")
            .unwrap(),
        1
    );
    step(app.press(peer_retry));
    step(app.wait_for_gone(peer_retry, Duration::from_secs(5)));
    step(app.wait_outside(
        "retry reopens only the peer player",
        Duration::from_secs(5),
        || iptv_app::player_opens(1) > peer_opens,
    ));
    assert_eq!(iptv_app::player_opens(0), main_opens);

    step(app.press_window_close("player-window-1"));
    step(app.wait_for_gone("id:auxiliary-player-1", Duration::from_secs(5)));
    seen.wait(
        app,
        "the peer window releases its player",
        Duration::from_secs(5),
        |s| s.player(1).is_none() && !iptv_app::player_has_source(1),
    );
    step(app.set_environment("a desktop", |e| e.idiom = Idiom::Desktop));
    open_in_new_window(app, 8, 1);
    let reopened = seen.wait(
        app,
        "Desk 08 plays in the reopened peer window",
        Duration::from_secs(5),
        |s| surface_stream(s, 1).ends_with("/8.m3u8"),
    );
    assert_ne!(initial.player(1).unwrap(), reopened.player(1).unwrap());

    // A peer's compact controls and the main Info card can coexist.
    step(app.press("id:app-ui >> id:guide-ui >> text:Desk 03"));
    step(app.press_key("i"));
    let main_info = "id:tsx-player-info-header >> text:/Desk 03$/";
    step(app.wait_for(main_info));

    step(app.press("id:auxiliary-player-2 >> label:Video"));
    step(app.press_key("m"));
    let enter_pip = "id:auxiliary-player-2 >> id:player-controls >> text:Picture in picture";
    step(app.wait_for(enter_pip));
    let main_opens = iptv_app::player_opens(0);
    let peer_opens = iptv_app::player_opens(1);
    step(app.press(enter_pip));
    let peer_video = "id:auxiliary-player-2 >> id:pip-video";
    step(app.wait_for(peer_video));
    step(app.hover(peer_video));
    let peer_back = "id:auxiliary-player-2 >> id:tsx-pip-controls >> id:pip-back";
    step(app.wait_for(peer_back));
    step(app.wait_for(main_info));
    assert_eq!(app.screen().count("id:tsx-pip-controls").unwrap(), 1);
    assert_eq!(app.screen().count("id:tsx-player-info-header").unwrap(), 1);
    step(app.press(peer_back));
    step(app.wait_for_gone(peer_video, Duration::from_secs(5)));
    step(app.wait_for(main_info));
    assert_eq!(iptv_app::player_opens(0), main_opens);
    assert_eq!(iptv_app::player_opens(1), peer_opens);
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_draft_survives_peer_change_and_commits_to_disk() {
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    step(app.press_key("mod+n"));
    step(app.wait_for("id:auxiliary-player-1 >> id:guide-ui"));
    open_window_rail_item(app, "id:auxiliary-player-1", "Settings");
    let peer = "id:tsx-peer >> id:row-general.resume_last_channel";
    step(app.wait_for(peer));
    open_window_rail_item(app, "id:app-ui", "Settings");
    step(app.press("id:tsx-settings >> id:page-appearance"));
    let row = "id:tsx-settings >> id:row-appearance.ui_transparency";
    step(app.wait_for(row));
    step(app.press(row));
    let plus = "id:tsx-settings >> id:plus";
    step(app.wait_for(plus));
    step(app.press(plus));
    step(app.press(peer));
    wait_for_saved_global_setting(
        app,
        &fixture._home,
        "general.resume_last_channel",
        Setting::Bool(true),
    );
    step(app.wait_for(plus));
    step(app.press(plus));
    step(app.press("id:tsx-settings >> id:save"));
    wait_for_saved_global_setting(
        app,
        &fixture._home,
        "appearance.ui_transparency",
        Setting::Int(30),
    );
    step(app.wait_for(row));
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_appearance_distinguishes_focused_and_saved_colors_across_windows() {
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    step(app.press_key("mod+n"));
    step(app.wait_for("id:auxiliary-player-1 >> id:guide-ui"));
    open_window_rail_item(app, "id:auxiliary-player-1", "Settings");
    step(app.press("id:tsx-peer >> id:page-appearance"));
    open_window_rail_item(app, "id:app-ui", "Settings");
    step(app.press("id:tsx-settings >> id:page-appearance"));
    let row = "id:tsx-settings >> id:row-appearance.accent";
    step(app.press(row));
    step(app.wait_for("id:tsx-settings >> id:active-option-2"));
    step(app.wait_for("id:tsx-settings >> id:swatch-option-0"));
    step(app.press_key("up"));
    step(app.wait_for("id:tsx-settings >> id:focused-option-1"));
    step(app.wait_for("id:tsx-settings >> id:active-option-2"));
    // Moving focus far enough to scroll must reveal the entire option.
    // A mounted option can still be outside the viewport.
    for _ in 1..15 {
        step(app.press_key("down"));
    }
    step(app.wait_until(
        "last accent visible after keyboard navigation",
        Duration::from_secs(5),
        |screen| {
            screen
                .layout("id:tsx-settings >> id:focused-option-15")
                .ok()
                .flatten()
                .is_some_and(|item| {
                    !item.hidden && !item.clipped && item.bounds.size.height.0 > 0.0
                })
        },
    ));
    step(app.press("id:tsx-settings >> id:editor-backdrop"));
    step(app.press(row));
    step(app.wait_for("id:tsx-settings >> id:active-option-2"));
    step(app.press("id:tsx-settings >> id:option-0"));
    wait_for_saved_global_setting(
        app,
        &fixture._home,
        "appearance.accent",
        Setting::Color("amber".into()),
    );
    let title = "id:tsx-settings >> id:row-appearance.accent >> text:Accent color";
    step(app.wait_for(title));
    let before = app.screen().span_style(title).unwrap().font_size.0;
    step(app.press("id:tsx-settings >> id:row-appearance.font_size"));
    step(app.press("id:tsx-settings >> id:option-2"));
    wait_for_saved_global_setting(
        app,
        &fixture._home,
        "appearance.font_size",
        Setting::choice("large"),
    );
    step(app.wait_until(
        "large type applied inside Settings",
        Duration::from_secs(5),
        |screen| {
            screen
                .span_style(title)
                .is_ok_and(|style| (style.font_size.0 / before - 1.15).abs() < 0.01)
        },
    ));
    step(app.press("id:tsx-settings >> id:row-appearance.background"));
    step(app.press("id:tsx-settings >> id:option-1"));
    wait_for_saved_global_setting(
        app,
        &fixture._home,
        "appearance.background",
        Setting::color("black"),
    );
    for panel in [
        "id:tsx-settings >> id:settings-content",
        "id:tsx-peer >> id:settings-content",
    ] {
        step(app.wait_until(
            "black theme applied to open Settings",
            Duration::from_secs(5),
            |screen| {
                screen
                    .view_style(panel)
                    .ok()
                    .flatten()
                    .is_some_and(|style| style.background_color == Some(0x171C20FF))
            },
        ));
    }
    step(app.press("id:tsx-peer >> id:row-appearance.accent"));
    step(app.wait_for("id:tsx-peer >> id:active-option-0"));
}

/// A package guide gets a few rows at a time. The wheel and the arrow keys
/// still reach every channel and come back, and neither of them tunes.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_package_guide_scrolls_to_both_ends_without_tuning() {
    let Ok(prefix) = std::env::var("PATINA_TEST_VIEW") else {
        return;
    };
    let Some(home) = isolated!() else { return };
    let mut fixture = start_controlled(home, 3, |_| {});
    let app = &mut fixture.app;
    let opens = iptv_app::player_opens(0);
    let tunes = iptv_app::tune_requests(0);
    let open = format!("id:{prefix}-home-guide");
    if app.screen().matches(&open).unwrap() {
        step(app.press(&open));
        step(app.wait_for(&format!("id:{prefix}-home-open")));
    }
    let rows = format!("id:{prefix}-guide");
    let station = |i| format!("{rows} >> text:/^{}$/", channel(i));
    step(app.wait_for(&station(1)));
    // A row in the middle, as the rows move under the pointer. At the end of
    // the list the first one can be mostly under the header.
    let row = format!("{rows} >> role:button[/^Desk [0-9]+/] >> nth=3");
    // Five rows of travel an event, and one event more than the list needs.
    for _ in 0..CHANNELS / 5 + 1 {
        step(app.wheel(&row, Point::new(px(0.0), px(140.0))));
    }
    step(app.wait_for(&station(CHANNELS)));
    assert!(!app.screen().matches(&station(1)).unwrap());
    for _ in 0..CHANNELS / 5 + 1 {
        step(app.wheel(&row, Point::new(px(0.0), px(-140.0))));
    }
    step(app.wait_for(&station(1)));
    for _ in 0..20 {
        step(app.press_key("down"));
    }
    step(app.wait_for(&station(21)));
    // A narrow window mounts another guide, and the wide one mounts mid-list.
    // Four rows stand above the focused one, so the first is at the page's top.
    if prefix == "cinema" {
        step(app.set_viewport(Size::new(px(1400.0), px(1020.0))));
        for width in [600.0, 1400.0] {
            step(app.set_viewport(Size::new(px(width), px(1020.0))));
            step(app.wait_for(&station(21)));
            let screen = app.screen();
            let bounds = |id| screen.layout(id).unwrap().expect(id).bounds;
            let ruler = bounds("id:cinema-ruler").bottom();
            let first = bounds("id:cinema-guide-0").top();
            let gap = (first - ruler).0;
            assert!((0.0..40.0).contains(&gap), "{width}: a blank band of {gap}");
        }
    }
    step(app.run_for(SWITCH_DELAY));
    assert_eq!(iptv_app::player_opens(0), opens);
    assert_eq!(iptv_app::tune_requests(0), tunes);
    assert!(!iptv_app::player_has_source(0));
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn native_guide_grid_mounted_from_tsx_preserves_focus_keys_scroll_and_player_identity() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    let seen = &fixture.seen;
    let mixed = std::env::var_os("PATINA_MIXED_BUNDLE").is_some();

    let host = if mixed {
        "id:guide-ui >> id:native-guide-host"
    } else {
        "id:guide-ui"
    };
    step(app.wait_for(&format!("{host} >> text:{}", channel(1))));

    // Capture initial player identity before keyboard navigation.
    let initial_player = seen
        .wait(app, "main player mounted", Duration::from_secs(5), |s| {
            s.player(0).is_some()
        })
        .player(0)
        .expect("main player mounted");

    // Move focus from Groups into the Guide grid, then navigate down 8 rows
    // (exercises keyboard focus + rows ElementRef scrolling).
    step(app.press_key("right"));
    for _ in 0..8 {
        step(app.press_key("down"));
    }
    let focused_row = format!("{host} >> text:{}", channel(8));
    step(app.wait_for(&focused_row));

    // Wheel scroll inside the native Guide grid and right-click context menu.
    step(app.wheel(&focused_row, Point::new(px(0.0), px(600.0))));
    step(app.wait_for(&format!("{host} >> text:{}", channel(15))));
    step(app.right_click(&format!("{host} >> text:{}", channel(15))));
    step(app.wait_for("id:menu-panel >> text:Add to favorites"));
    step(app.back());
    menu_closed(app);

    // Press Enter on the focused channel to tune; verify same player NodeId & single open.
    let opens_before = iptv_app::player_opens(0);
    step(app.press_key("enter"));
    step(app.run_for(SWITCH_DELAY));
    seen.wait(
        app,
        "Enter from TSX-selected native Guide grid tunes on the same player",
        Duration::from_secs(5),
        |state| {
            state.player(0) == Some(initial_player)
                && iptv_app::player_opens(0) == opens_before + 1
                && iptv_app::player_has_source(0)
                && state.has_published_source(0)
        },
    );

    // Return to Guide: player identity stays identical, no extra stream open, native host remains.
    let opens_after = iptv_app::player_opens(0);
    step(app.back());
    step(app.wait_for(&format!("{host} >> text:{}", channel(8))));
    seen.never("player identity changed", |s| {
        s.player(0) != Some(initial_player)
    });
    assert_eq!(iptv_app::player_opens(0), opens_after);
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_guide_header_ruler_and_empty_state_preserve_preview_grid_and_actions() {
    let Some(home) = isolated!() else { return };
    let projected = std::env::var_os("PATINA_LAB_SLOTS").is_some();
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    let detail = if projected {
        "id:guide-header >> id:tsx-guide-header-details"
    } else {
        "id:guide-header >> id:guide-header-details"
    };
    let title = format!("{detail} >> id:guide-header-program");
    let now = if projected {
        "id:tsx-guide-ruler-label >> id:guide-ruler-now"
    } else {
        "id:guide-ui >> role:button[Now]"
    };
    let empty = if projected {
        "id:tsx-guide-empty-state >> id:guide-empty-message"
    } else {
        "id:guide-ui >> text:/No favorite channels yet/"
    };
    let gone = Duration::from_secs(5);

    step(app.wait_for("id:guide-header >> id:guide-preview"));
    step(app.wait_for(&format!("{detail} >> id:guide-header-channel")));
    step(app.wait_for(&title));
    let title_id = app.screen().id(&title).unwrap();
    step(app.wait_for("id:guide-now-marker"));
    if projected {
        step(app.wait_for(&format!("{detail} >> id:guide-header-times")));
        step(app.wait_for("id:tsx-guide-ruler-label >> id:guide-ruler-datetime"));
        step(app.wait_for("id:native-guide-host >> id:guide-row"));
        if let Ok(design) = std::env::var("PATINA_TEST_SURFACE") {
            let marker = format!("id:{design}-guide");
            step(app.run_until(
                "the guide settles and renders the extension",
                Duration::from_secs(3),
                |screen| screen.matches(&marker).unwrap(),
            ));
        }
    }

    step(app.right_click(&title));
    step(app.wait_for("id:menu-panel >> text:Add to favorites"));
    step(app.back());
    menu_closed(app);

    let post_menu_title_id = app.screen().id(&title).unwrap();
    if projected {
        assert_ne!(
            post_menu_title_id, title_id,
            "covering menu transition must retire the pre-cover TSX program press target"
        );
    } else {
        assert_eq!(post_menu_title_id, title_id);
    }

    step(app.press_key("right"));
    step(app.press_key("shift+right"));
    step(app.press_key("shift+right"));
    step(app.wait_for(now));
    step(app.press(now));
    step(app.wait_for_gone(now, gone));

    // In TSX mode, changing airtime (MoveRight / HourForward / ToNow) rotates the
    // program press target so stale gestures cannot open a menu on a different program.
    // In native mode, the static view keeps its node id.
    let post_nav_title_id = app.screen().id(&title).unwrap();
    if projected {
        assert_ne!(
            post_nav_title_id, post_menu_title_id,
            "airtime navigation must retire the previous TSX program press target"
        );
    } else {
        assert_eq!(post_nav_title_id, title_id);
    }

    step(app.press_key("tab"));
    step(app.press("text:Favorites"));
    step(app.wait_for(empty));
    if projected {
        step(app.wait_for("id:tsx-guide-empty-state >> text:/No favorite channels yet/"));
    } else {
        for region in [
            "tsx-guide-header-details",
            "tsx-guide-ruler-label",
            "tsx-guide-empty-state",
        ] {
            step(app.wait_for_gone(&format!("id:{region}"), gone));
        }
    }

    step(app.set_viewport(Size::new(px(480.0), px(800.0))));
    step(app.wait_for("id:guide-header >> id:guide-preview"));
    step(app.wait_for(detail));
    if projected {
        step(app.wait_for("id:tsx-guide-ruler-label >> id:guide-ruler-datetime"));
    }
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_guide_header_stale_program_gestures_are_rejected_after_focus_change() {
    if std::env::var_os("PATINA_LAB_SLOTS").is_none()
        || std::env::var_os("PATINA_MIXED_BUNDLE").is_none()
    {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    let detail = "id:guide-header >> id:tsx-guide-header-details";
    let title = format!("{detail} >> id:guide-header-program");

    step(app.wait_for(&title));
    // Enter the Guide pane so `down` moves focus to the next channel.
    step(app.press_key("right"));
    step(app.wait_for(&format!("{detail} >> text:Desk 01")));
    let stale_id = app.screen().id(&title).unwrap();

    // Move focus to the next channel so the header now projects a different program target.
    step(app.press_key("down"));
    step(app.wait_for(&format!("{detail} >> text:Desk 02")));
    app.settle();

    let assert_stale_rejected = |app: &mut Headless, retired_id, context: &str| {
        for (label, kind, payload) in [
            (
                "LongPress",
                nsh_core::EventKind::LongPress,
                nsh_core::EventPayload::None,
            ),
            (
                "ContextMenu",
                nsh_core::EventKind::ContextMenu,
                nsh_core::EventPayload::None,
            ),
            (
                "AccessibilityAction(longpress)",
                nsh_core::EventKind::AccessibilityAction,
                nsh_core::EventPayload::Map(vec![(
                    "actionName",
                    nsh_core::PayloadValue::Str("longpress".into()),
                )]),
            ),
        ] {
            app.engine()
                .control()
                .dispatch_event(retired_id, kind, payload);
            app.settle();
            let open = app
                .screen()
                .view_style("id:menu-panel")
                .ok()
                .flatten()
                .is_some_and(|s| s.effective_opacity > 0.0);
            assert!(
                !open
                    && !app
                        .screen()
                        .matches("id:menu-panel >> text:Add to favorites")
                        .unwrap(),
                "stale {label} ({context}) must not open menu"
            );
        }
    };

    // Firing stale LongPress, ContextMenu, or AccessibilityAction("longpress") on the
    // pre-move node must NOT open the menu for the new channel.
    assert_stale_rejected(app, stale_id, "after focus change");

    // Positive control: fresh ContextMenu opens the menu cleanly, and the cover
    // transition (covered: false -> true -> false) retires that pre-cover node too.
    let fresh_id = app.screen().id(&title).unwrap();
    assert_ne!(
        fresh_id, stale_id,
        "moving to a different program target must mint a fresh guide-header-program press target"
    );
    app.engine().control().dispatch_event(
        fresh_id,
        nsh_core::EventKind::ContextMenu,
        nsh_core::EventPayload::None,
    );
    step(app.wait_for("id:menu-panel >> text:Add to favorites"));
    step(app.back());
    menu_closed(app);

    let post_cover_id = app.screen().id(&title).unwrap();
    assert_ne!(
        post_cover_id, fresh_id,
        "cover transition must mint a fresh guide-header-program press target"
    );
    assert_stale_rejected(app, fresh_id, "after cover transition");

    // Positive controls on the post-cover node: LongPress and AccessibilityAction("longpress").
    for (kind, payload) in [
        (nsh_core::EventKind::LongPress, nsh_core::EventPayload::None),
        (
            nsh_core::EventKind::AccessibilityAction,
            nsh_core::EventPayload::Map(vec![(
                "actionName",
                nsh_core::PayloadValue::Str("longpress".into()),
            )]),
        ),
    ] {
        let current_id = app.screen().id(&title).unwrap();
        app.engine()
            .control()
            .dispatch_event(current_id, kind, payload);
        step(app.wait_for("id:menu-panel >> text:Add to favorites"));
        step(app.back());
        menu_closed(app);
    }
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_guide_header_and_choosers_cover_all_four_desktop_surfaces() {
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;

    // Open all three secondary desktop windows (surfaces 1, 2, 3 beside main 0).
    for surface in 1..iptv_core::multiview::MAX_SURFACES {
        step(app.press_key("mod+n"));
        step(app.wait_for(&format!("id:auxiliary-player-{surface} >> id:guide-ui")));
    }

    // Verify TSX Guide Header details + TSX Ruler label mount on all 4 surfaces.
    for window in [
        "id:app-ui",
        "id:auxiliary-player-1",
        "id:auxiliary-player-2",
        "id:auxiliary-player-3",
    ] {
        step(app.wait_for(&format!(
            "{window} >> id:tsx-guide-header-details >> id:guide-header-channel"
        )));
        step(app.wait_for(&format!(
            "{window} >> id:tsx-guide-ruler-label >> id:guide-ruler-datetime"
        )));
    }

    // The latest window owns these keyboard actions. Removing its Now action
    // and selecting an empty group leave the other windows on their own Guide.
    let peer = "id:auxiliary-player-3";
    let peer_now = format!("{peer} >> id:tsx-guide-ruler-label >> role:button[Now]");
    step(app.press_key("right"));
    step(app.press_key("shift+right"));
    step(app.press_key("shift+right"));
    step(app.wait_for(&peer_now));
    for window in [
        "id:app-ui",
        "id:auxiliary-player-1",
        "id:auxiliary-player-2",
    ] {
        step(app.wait_for_gone(
            &format!("{window} >> id:tsx-guide-ruler-label >> role:button[Now]"),
            Duration::from_secs(5),
        ));
    }
    step(app.press(&peer_now));
    step(app.wait_for_gone(&peer_now, Duration::from_secs(5)));
    step(app.press_key("tab"));
    step(app.press(&format!("{peer} >> text:Favorites")));
    step(app.wait_for(&format!(
        "{peer} >> id:tsx-guide-empty-state >> id:guide-empty-message"
    )));
    for window in [
        "id:app-ui",
        "id:auxiliary-player-1",
        "id:auxiliary-player-2",
    ] {
        step(app.wait_for(&format!("{window} >> id:guide-row")));
        step(app.wait_for_gone(
            &format!("{window} >> id:tsx-guide-empty-state >> id:guide-empty-message"),
            Duration::from_secs(5),
        ));
    }

    // Close peer 2, then reopen a Guide on its freed surface.
    let retired = app
        .screen()
        .id("id:auxiliary-player-2 >> id:tsx-guide-header-details >> id:guide-header-program")
        .unwrap();
    step(app.press_window_close("player-window-2"));
    step(app.wait_for_gone("id:auxiliary-player-2", Duration::from_secs(5)));
    step(app.wait_for(
        "id:auxiliary-player-3 >> id:tsx-guide-header-details >> id:guide-header-channel",
    ));
    step(app.press_key("mod+n"));
    step(app.wait_for(
        "id:auxiliary-player-4 >> id:tsx-guide-header-details >> id:guide-header-channel",
    ));
    step(
        app.wait_for(
            "id:auxiliary-player-4 >> id:tsx-guide-ruler-label >> id:guide-ruler-datetime",
        ),
    );

    let replacement =
        "id:auxiliary-player-4 >> id:tsx-guide-header-details >> id:guide-header-program";
    step(app.wait_until(
        "the reused Guide has a fresh press target",
        Duration::from_secs(5),
        |screen| screen.id(replacement).is_ok_and(|node| node != retired),
    ));

    // Wait for the preview before expanding it on the reused surface.
    let row = format!(
        "id:auxiliary-player-4 >> id:guide-ui >> text:{}",
        channel(1)
    );
    step(app.press(&row));
    step(app.run_for(SWITCH_DELAY));
    fixture.seen.wait(
        app,
        "the replacement window plays Desk 01 on surface 2",
        Duration::from_secs(5),
        |s| surface_stream(s, 2).ends_with("/1.m3u8"),
    );
    step(app.press(&row));
    // Reveal the pointer bar. Its picture button may be an icon labelled Display.
    let video = "id:auxiliary-player-4 >> label:Video";
    let picture = "id:auxiliary-player-4 >> id:play-bar-picture";
    step(app.hover(video));
    if !app.screen().matches(picture).unwrap() {
        step(app.press(video));
    }
    step(app.wait_for(picture));
    step(app.press(picture));
    let chooser = "id:auxiliary-player-4 >> id:chooser-panel >> id:tsx-chooser-items";
    let normal = format!("{chooser} >> role:option[Normal]");
    step(app.wait_for(&normal));
    assert!(app.screen().accessibility_state(&normal).unwrap().selected);
    step(app.press_key("escape"));
    step(app.wait_for_gone(chooser, Duration::from_secs(5)));
}

#[test]
fn settings_secondary_click_opens_playlist_actions_without_toggling_visibility() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    open_window_rail_item(app, "id:app-ui", "Settings");
    step(app.press("id:settings-content >> role:tab[Playlists]"));
    let row = "id:settings-content >> role:checkbox[/^Generated desktop playlist/]";
    step(app.wait_for(row));
    step(app.right_click(row));
    step(app.wait_for("id:playlist-menu-panel >> text:Hide"));
    step(app.back());
    step(app.wait_for_gone("id:playlist-menu-panel", Duration::from_secs(5)));
    assert_eq!(
        app.screen().accessibility_state(row).unwrap().checked,
        Some(nsh_core::Checked::True)
    );
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_settings_pages_route_other_and_cancel_vpn_import() {
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_none() {
        return;
    }
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("PATINA_TEST_VPN", "1")],
    ) else {
        return;
    };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    open_window_rail_item(app, "id:app-ui", "Settings");
    for page in [
        "general",
        "playlists",
        "epg",
        "appearance",
        "playback",
        "remote",
        "parental",
        "advanced",
        "sports",
        "about",
        "other",
    ] {
        step(app.press(&format!("id:tsx-settings >> id:page-{page}")));
        step(app.wait_for(&format!("id:tsx-settings >> id:active-page-{page}")));
    }
    let history = "id:tsx-settings >> id:row-search.show_history";
    step(app.wait_for(history));
    let checked = app
        .screen()
        .accessibility_state(history)
        .unwrap()
        .checked
        .unwrap();
    step(app.press(history));
    wait_for_saved_global_setting(
        app,
        &fixture._home,
        "search.show_history",
        Setting::Bool(checked == nsh_core::Checked::False),
    );
    step(app.press("id:tsx-settings >> id:page-vpn"));
    step(app.wait_for("id:tsx-settings >> id:active-page-vpn"));
    step(app.press("id:tsx-settings >> id:row-vpn.enter_link"));
    step(app.wait_for("id:tsx-settings >> id:vpn-link-input"));
    step(app.press("id:tsx-settings >> id:vpn-link-cancel"));
    step(app.wait_for("id:tsx-settings >> id:row-vpn.enter_link"));
    // Phone setup must retire the TSX lease while its private modal is
    // present, then return to the same window's link editor and page.
    let probe = std::env::var_os("PATINA_STALE_PROBE").is_some();
    if probe {
        step(app.press("id:tsx-settings >> id:probe"));
        step(app.wait_for("id:tsx-settings >> id:probed"));
    }
    step(app.press("id:tsx-settings >> id:row-vpn.setup_phone"));
    step(app.wait_for("id:settings-screen >> id:vpn-phone-setup"));
    step(app.wait_for_gone(
        "id:tsx-settings >> id:row-vpn.enter_link",
        Duration::from_secs(5),
    ));
    step(app.press("id:vpn-phone-setup >> role:button[Enter link on TV]"));
    step(app.wait_for("id:tsx-settings >> id:vpn-link-input"));
    step(app.press("id:tsx-settings >> id:vpn-link-cancel"));
    step(app.wait_for("id:tsx-settings >> id:active-page-vpn"));
    if probe {
        // Replay the old close command, then require a fresh action.
        step(app.press("id:tsx-settings >> id:probe"));
        step(app.wait_for("id:tsx-settings >> id:probed"));
    }
    step(app.press("id:tsx-settings >> id:row-vpn.setup_phone"));
    step(app.press("id:vpn-phone-setup >> role:button[Cancel]"));
    step(app.wait_for("id:tsx-settings >> id:row-vpn.enter_link"));
}

/// The TSX banner belongs to the live recording in this window. The
/// native list survives confirmation and returning to the existing player.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_recording_return_banner_preserves_native_list_and_player() {
    if std::env::var_os("PATINA_LAB_SLOTS").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = recording_pair(home);
    let app = &mut fixture.app;
    let main = "id:app-ui";
    let library = "id:app-ui >> id:recordings-screen";
    let banner = format!("{library} >> id:tsx-recordings >> id:recording-return-to-player");
    let dialog = format!("{library} >> id:tsx-recordings >> id:recording-delete-confirmation");
    let deadline = Duration::from_secs(10);
    step(app.press_key("mod+n"));
    let peer = "id:auxiliary-player-1";
    step(app.wait_for(&format!("{peer} >> id:guide-ui")));
    open_window_rail_item(app, main, "Recordings");
    step(app.wait_for(&format!("{library} >> id:recording-job")));
    if let Ok(design) = std::env::var("PATINA_TEST_SURFACE") {
        step(app.wait_for(&format!("id:{design}-recordings")));
    }
    assert!(
        !app.screen()
            .matches("id:recording-return-to-player")
            .unwrap()
    );
    step(app.press(&format!(
        "{library} >> label:/^[^·]+ · Generated recording 01 ·/"
    )));
    step(app.wait_for_gone(library, deadline));
    let playing = fixture
        .seen
        .wait(app, "recording source published", deadline, |state| {
            state.has_published_source(0) && state.prop(0, "source")["live"] == false
        });
    let player = playing.player(0).expect("recorded source has a player");
    let source = playing.prop(0, "source");
    let changes = playing.source_changes[&player];
    let opens = iptv_app::player_opens(0);
    let tunes = iptv_app::tune_requests(0);
    step(app.press(&format!("{main} >> label:Video")));
    step(app.press(&format!("{main} >> id:play-bar-back")));
    step(app.wait_for(&format!("{banner} >> text:Generated recording 01")));
    assert_eq!(
        app.screen().count("id:recording-return-to-player").unwrap(),
        1
    );
    assert!(
        app.screen()
            .matches(&format!("{library} >> role:button[Return to playback]"))
            .unwrap()
    );
    let list_id = |app: &Headless| {
        let lists: Vec<_> = app
            .screen()
            .layout_nodes()
            .into_iter()
            .filter(|node| node.test_id.as_deref() == Some("recordings-list"))
            .collect();
        assert_eq!(lists.len(), 1);
        lists[0].id
    };
    let list = list_id(app);
    let row_bounds = app.screen().layout(&banner).unwrap().unwrap().bounds;
    let list_bounds = app
        .screen()
        .layout("id:recordings-list")
        .unwrap()
        .unwrap()
        .bounds;
    assert_eq!(row_bounds.origin.x, list_bounds.origin.x);
    assert_eq!(row_bounds.size.width, list_bounds.size.width);
    let replay = std::env::var_os("PATINA_RECORDINGS_REPLAY").is_some();
    if replay {
        step(app.press(&format!("{library} >> id:recordings-save-return")));
        step(app.wait_for(&format!("{library} >> id:recordings-return-saved")));
    }
    let label = format!("{banner} >> text:Return to playback");
    let title = format!("{banner} >> text:Generated recording 01");
    let icon = format!("{banner} >> id:recording-return-icon");
    let panel = app
        .screen()
        .view_style(&banner)
        .unwrap()
        .unwrap()
        .background_color
        .unwrap();
    assert_eq!(panel, 0x2B343EFF);
    assert!(iptv_app::theme::contrast(iptv_app::theme::LIST_TEXT, panel >> 8) >= 3.0);
    fixture.seen.wait_with_screen(
        app,
        "the return icon uses the native list text color",
        deadline,
        |screen, state| {
            screen.layout_nodes().iter().any(|node| {
                node.test_id.as_deref() == Some("recording-return-icon")
                    && state.list_text_icons.contains(&node.id)
            })
        },
    );
    assert_eq!(
        app.screen().span_style(&label).unwrap().color,
        nsh_core::Color((iptv_app::theme::LIST_TEXT << 8) | 0xff)
    );
    assert_eq!(
        app.screen().span_style(&title).unwrap().color,
        nsh_core::Color(0xFFFFFF00 | u32::from(iptv_app::theme::TEXT_SECONDARY_ALPHA))
    );
    let initial_text = app.screen().span_style(&label).unwrap().font_size.0;
    let initial_icon = app
        .screen()
        .layout(&icon)
        .unwrap()
        .unwrap()
        .bounds
        .size
        .width
        .0;
    let initial_height = app
        .screen()
        .layout(&banner)
        .unwrap()
        .unwrap()
        .bounds
        .size
        .height
        .0;
    assert!((initial_text - 14.0).abs() < 0.05);
    assert!((initial_icon - 21.0).abs() < 0.05);
    assert!((initial_height - 49.0).abs() < 0.05);

    step(app.set_viewport(Size::new(px(1920.0), px(1080.0))));
    step(
        app.wait_until("full-sized recording banner", deadline, |screen| {
            screen
                .span_style(&label)
                .is_ok_and(|style| (style.font_size.0 - 16.0).abs() < 0.05)
                && screen.layout(&icon).is_ok_and(|layout| {
                    layout.is_some_and(|item| (item.bounds.size.width.0 - 24.0).abs() < 0.05)
                })
                && screen.layout(&banner).is_ok_and(|layout| {
                    layout.is_some_and(|item| (item.bounds.size.height.0 - 56.0).abs() < 0.05)
                })
        }),
    );
    assert_eq!(list_id(app), list);
    if replay {
        step(app.wait_for(&format!("{library} >> id:recordings-return-stamp-stable")));
    }

    // Change the app's actual text preference in a peer while the main
    // Recordings mount stays live, so no close/reopen can mask a stale style.
    open_window_rail_item(app, peer, "Settings");
    step(app.press("id:tsx-peer >> id:page-appearance"));
    step(app.press("id:tsx-peer >> id:row-appearance.font_size"));
    step(app.press("id:tsx-peer >> id:option-2"));
    wait_for_saved_global_setting(
        app,
        &fixture._home,
        "appearance.font_size",
        Setting::choice("large"),
    );
    step(
        app.wait_until("large recording banner type", deadline, |screen| {
            screen
                .span_style(&label)
                .is_ok_and(|style| (style.font_size.0 - 18.4).abs() < 0.05)
                && screen
                    .span_style(&title)
                    .is_ok_and(|style| (style.font_size.0 - 18.4).abs() < 0.05)
        }),
    );
    assert_eq!(list_id(app), list);
    if replay {
        step(app.wait_for(&format!("{library} >> id:recordings-return-stamp-stable")));
    }
    step(app.press(&format!(
        "{library} >> label:/^Delete recording · Generated recording 02/"
    )));
    step(app.wait_for(&format!("{dialog} >> role:button[Cancel]")));
    assert!(
        app.screen()
            .layout_nodes()
            .iter()
            .all(|node| node.test_id.as_deref() != Some("recording-return-to-player"))
    );
    assert!(
        app.screen()
            .accessibility(Some(&format!("{library} >> id:recording-job >> nth=0")))
            .unwrap()
            .is_none()
    );
    assert_eq!(list_id(app), list);
    if replay {
        step(app.press(&format!("{library} >> id:recordings-replay-return")));
        step(app.wait_for(&format!("{library} >> id:recordings-return-replayed")));
        assert!(app.screen().matches(&dialog).unwrap());
        assert_eq!(list_id(app), list);
    }
    step(app.press(&format!("{dialog} >> role:button[Cancel]")));
    step(app.wait_for(&format!("{banner} >> text:Generated recording 01")));
    assert_eq!(list_id(app), list);
    let source_changed = |state: &Desktop| {
        state.player(0) != Some(player)
            || state.prop(0, "source") != source
            || state.source_changes.get(&player) != Some(&changes)
    };
    fixture
        .seen
        .never("recording source changed before Return", source_changed);
    step(app.press(&banner));
    step(app.wait_for_gone(library, deadline));
    step(app.wait_for(&format!(
        "{main} >> id:play-bar-panel >> text:Generated recording 01"
    )));
    // The returned player must accept a fresh native timeline for the original
    // token. Dismissing the list alone does not acknowledge the player.
    let token = source["token"].as_u64().expect("recording source token");
    let accepted = iptv_app::watch_playback_continuation(
        0,
        iptv_app::PlaybackContinuation::TimelineAccepted {
            token,
            seek_id: 0,
            ms: 1_000,
        },
    );
    app.engine().control().dispatch_event(
        player,
        EventKind::NativeEvent,
        EventPayload::Native {
            name: "timeline".into(),
            data: json!({"token": token, "seekId": 0, "ms": 1_000, "durationMs": 120_000, "seekable": true}),
        },
    );
    step(app.wait_outside(
        "original recording accepts the returned timeline",
        deadline,
        || accepted.load(std::sync::atomic::Ordering::Acquire),
    ));
    assert!(app.settle(), "apply the acknowledged timeline's batches");
    assert_eq!(iptv_app::tune_requests(0), tunes);
    assert_eq!(iptv_app::player_opens(0), opens);
    fixture.seen.never(
        "Return changed or replaced the recorded source",
        source_changed,
    );
}

/// The higher quit confirmation must remove the Recordings scrim as well as the card.
#[cfg(feature = "mixed-pilot")]
#[test]
fn quit_confirmation_covers_the_recording_delete_backdrop() {
    if std::env::var_os("PATINA_LAB_SLOTS").is_none() {
        return;
    }
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_CLOSE_ASKS", "1")],
    ) else {
        return;
    };
    let mut fixture = start_with_store(
        home,
        |_| {},
        3,
        2,
        Os::Linux,
        |store| {
            assert!(
                store
                    .transition_recording(
                        iptv_core::recording::JobId(891),
                        iptv_core::recording::Status::Scheduled,
                        iptv_core::recording::Status::Canceled,
                        0,
                        "",
                    )
                    .unwrap()
            );
        },
    );
    let app = &mut fixture.app;
    open_window_rail_item(app, "id:app-ui", "Recordings");
    let row = "id:recordings-screen >> label:/^Delete recording · Generated recording 02/";
    let confirm =
        "id:recording-delete-backdrop >> id:tsx-recordings >> id:recording-delete-confirmation";
    let cancel = format!("{confirm} >> role:button[Cancel]");
    step(app.press(row));
    step(app.wait_for(&cancel));

    step(app.press_window_close("main"));
    let keep = "id:quit-confirm >> id:quit-confirm-keep";
    step(app.wait_for(keep));
    // Inspect layout because covered accessibility can hide a still-mounted scrim.
    step(app.wait_until(
        "quit confirmation removes the Recordings delete backdrop",
        Duration::from_secs(5),
        |screen| {
            screen.matches(keep).unwrap()
                && screen
                    .layout_nodes()
                    .iter()
                    .all(|node| node.test_id.as_deref() != Some("recording-delete-backdrop"))
        },
    ));
    step(app.press(keep));
    step(app.wait_for_gone("id:quit-confirm", Duration::from_secs(5)));
    step(app.wait_for(&format!("{confirm} >> text:Generated recording 02")));
    step(app.press(&cancel));
    step(app.wait_for_gone(confirm, Duration::from_secs(5)));
    step(app.wait_for(row));
}

#[test]
fn secondary_window_recording_delete_preserves_new_playback() {
    let Some(home) = isolated!() else { return };
    use iptv_core::recording::{JobId, Status};

    let database = home.data_dir().join("iptv.sqlite");
    let media = iptv_runtime::recordings::media_directory(&home.data_dir());
    let mut fixture = start_with_store(
        home,
        |_| {},
        3,
        2,
        Os::Linux,
        |store| {
            std::fs::create_dir_all(&media).unwrap();
            for id in [JobId(890), JobId(891)] {
                assert!(
                    store
                        .transition_recording(id, Status::Scheduled, Status::Completed, 18800, "")
                        .unwrap()
                );
                std::fs::write(media.join(format!("{}.ts", id.0)), vec![0x47; 18800]).unwrap();
            }
        },
    );
    let app = &mut fixture.app;
    step(app.press_key("mod+n"));
    let window = "id:auxiliary-player-1";
    step(app.wait_for(&format!("{window} >> id:guide-ui")));
    open_window_rail_item(app, window, "Recordings");
    crate::recordings_transport::play_during_recording_delete(
        app,
        &database,
        1,
        [
            (JobId(890), "Generated recording 01"),
            (JobId(891), "Generated recording 02"),
        ],
        crate::recordings_transport::DeleteReplacement::Keep,
    );
}

#[test]
fn secondary_window_delete_retires_grant_after_replacement_is_canceled() {
    let Some(home) = isolated!() else { return };
    use iptv_core::recording::{JobId, Status};

    let database = home.data_dir().join("iptv.sqlite");
    let media = iptv_runtime::recordings::media_directory(&home.data_dir());
    let id = JobId(890);
    let mut fixture = start_with_store(
        home,
        |settings| {
            settings
                .set("parental.live_enabled", Setting::Bool(true))
                .unwrap();
        },
        3,
        1,
        Os::Linux,
        |store| {
            let job = store.recording_job(id).unwrap().unwrap();
            store
                .set_parental_credential(&crate::parental::pin_2468())
                .unwrap();
            store
                .set_parental_blocked(&iptv_core::parental::Target::recording(&job.request), true)
                .unwrap();
            assert!(
                store
                    .transition_recording(id, Status::Scheduled, Status::Completed, 18800, "")
                    .unwrap()
            );
            std::fs::create_dir_all(&media).unwrap();
            std::fs::write(media.join("890.ts"), vec![0x47; 18800]).unwrap();
        },
    );
    crate::recordings_transport::seed_other_recording(&database, id);
    let app = &mut fixture.app;
    step(app.press_key("mod+n"));
    let window = "id:auxiliary-player-1";
    step(app.wait_for(&format!("{window} >> id:guide-ui")));
    open_window_rail_item(app, window, "Recordings");
    crate::recordings_transport::play_during_recording_delete(
        app,
        &database,
        1,
        [
            (id, "Generated recording 01"),
            (JobId(98), "Generated other program"),
        ],
        crate::recordings_transport::DeleteReplacement::CancelBefore,
    );
}

#[test]
fn deleting_a_recording_preserves_the_matching_live_channel_grant() {
    let Some(home) = isolated!() else { return };
    use iptv_core::recording::{JobId, Status};

    let database = home.data_dir().join("iptv.sqlite");
    let media = iptv_runtime::recordings::media_directory(&home.data_dir());
    let id = JobId(890);
    let mut fixture = start_with_store(
        home,
        |settings| {
            settings
                .set("parental.live_enabled", Setting::Bool(true))
                .unwrap();
            settings
                .set("parental.unlock_window", Setting::Enum("every_time".into()))
                .unwrap();
            settings.set("guide.switch_delay", Setting::ms(0)).unwrap();
            settings
                .set("guide.stay_on_guide", Setting::Bool(false))
                .unwrap();
        },
        3,
        1,
        Os::Linux,
        |store| {
            let job = store.recording_job(id).unwrap().unwrap();
            store
                .set_parental_credential(&crate::parental::pin_2468())
                .unwrap();
            store
                .set_parental_blocked(&iptv_core::parental::Target::recording(&job.request), true)
                .unwrap();
            assert!(
                store
                    .transition_recording(id, Status::Scheduled, Status::Completed, 18800, "")
                    .unwrap()
            );
            std::fs::create_dir_all(&media).unwrap();
            std::fs::write(media.join("890.ts"), vec![0x47; 18800]).unwrap();
        },
    );
    let app = &mut fixture.app;
    let seen = &fixture.seen;
    let deadline = Duration::from_secs(10);
    let main = "id:app-ui";
    let peer = "id:auxiliary-player-1";
    step(app.press(&format!("{main} >> id:guide-row >> text:{}", channel(1))));
    let pin = format!("{main} >> id:parental-layer");
    step(app.wait_for(&format!("{pin} >> text:Continue")));
    for digit in ["2", "4", "6", "8"] {
        step(app.press(&format!("{pin} >> text:{digit}")));
    }
    step(app.press(&format!("{pin} >> text:Continue")));
    let first = seen.wait(app, "authorized main Live source", deadline, |state| {
        state.prop(0, "source")["live"] == true
    });
    let viewer = first.player(0).unwrap();
    let first_token = first.prop(0, "source")["token"].as_u64().unwrap();
    step(app.press_key("mod+n"));
    step(app.wait_for(&format!("{peer} >> id:guide-ui")));
    open_window_rail_item(app, peer, "Recordings");
    step(app.press(&format!(
        "{peer} >> label:/^[^·]+ · Generated recording 01 ·/"
    )));
    seen.wait(
        app,
        "the peer opens the protected recording under the Live grant",
        deadline,
        |state| {
            state.prop(1, "source")["live"] == false
                && state.prop(0, "source")["token"] == first_token
        },
    );

    step(app.press(&format!("{peer} >> label:Video")));
    step(app.press(&format!("{peer} >> id:play-bar-back")));
    step(app.wait_for(&format!(
        "{peer} >> id:recording-return-to-player >> text:Generated recording 01"
    )));
    let reconnect = |app: &mut Headless, token, delay, description| {
        app.engine().control().dispatch_event(
            viewer,
            EventKind::NativeEvent,
            EventPayload::Native {
                name: "firstRender".into(),
                data: json!({ "token": token }),
            },
        );
        app.engine().control().dispatch_event(
            viewer,
            EventKind::NativeEvent,
            EventPayload::Native {
                name: "error".into(),
                data: json!({ "code": "ERROR_CODE_IO_NETWORK_CONNECTION_FAILED" }),
            },
        );
        // The live retry timer belongs to the controlled app clock.
        step(app.run_for(delay));
        let updated = seen.wait(app, description, deadline, |state| {
            let source = state.prop(0, "source");
            source.is_null() || source["token"].as_u64().is_some_and(|new| new != token)
        });
        let source = updated.prop(0, "source");
        assert_eq!(
            source["live"], true,
            "the protected Live source must reconnect"
        );
        assert_eq!(source["reconnect"], true);
        let next = source["token"].as_u64().unwrap();
        assert_eq!(next, token + 1);
        next
    };
    let token = reconnect(
        app,
        first_token,
        Duration::from_millis(1100),
        "the Live peer reconnects before deletion",
    );

    step(app.press(&format!(
        "{peer} >> label:/^Delete recording · Generated recording 01/"
    )));
    step(app.press(&format!(
        "{peer} >> id:recording-delete-confirmation >> role:button[Delete recording]"
    )));
    step(app.wait_outside(
        "the recording is deleted and its relay cleared",
        deadline,
        || {
            !iptv_app::player_has_source(1)
                && !media.join("890.ts").exists()
                && crate::isolated::open_database(&database)
                    .unwrap()
                    .recording_job(id)
                    .unwrap()
                    .is_none()
        },
    ));
    reconnect(
        app,
        token,
        Duration::from_millis(2100),
        "the Live peer reconnects after deletion",
    );
}

/// A replacement window gets a fresh Recordings control bar in the freed
/// surface. Closing that bar must leave the other window's controls mounted.
#[cfg(feature = "mixed-pilot")]
#[test]
fn recordings_controls_follow_the_reused_surface_and_close_only_their_own_window_panel() {
    if std::env::var_os("PATINA_LAB_SLOTS").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start_with(home, |_| {}, 3, 2);
    let database = fixture._home.data_dir().join("iptv.sqlite");
    let app = &mut fixture.app;
    for surface in 1..iptv_core::multiview::MAX_SURFACES {
        step(app.press_key("mod+n"));
        step(app.wait_for(&format!("id:auxiliary-player-{surface} >> id:guide-ui")));
    }
    let controls =
        |id| format!("id:auxiliary-player-{id} >> id:tsx-recordings >> id:recordings-close");
    open_window_rail_item(app, "id:app-ui", "Recordings");
    step(app.wait_for("id:app-ui >> id:tsx-recordings >> id:recordings-close"));
    for id in [1, 2, 3] {
        open_window_rail_item(app, &format!("id:auxiliary-player-{id}"), "Recordings");
        step(app.wait_for(&controls(id)));
    }
    // Open the TSX action menu for a specific synthetic job, cancel its schedule,
    // then request deletion through the same mounted controls.
    let peer = "id:auxiliary-player-3 >> id:recordings-screen";
    let more = format!("{peer} >> role:button[/^More options for Generated recording 02/]");
    let header = format!("{peer} >> id:recordings-pilot-header");
    let dialog = format!("{peer} >> id:tsx-recordings >> id:recording-delete-confirmation");
    let cancel = format!("{dialog} >> role:button[Cancel]");
    let confirm = format!("{dialog} >> role:button[Delete recording]");
    let replay = std::env::var_os("PATINA_RECORDINGS_REPLAY").is_some();
    let probe = format!("{peer} >> id:recordings-confirm-probe");
    step(app.press(&more));
    step(app.press(&format!("{header} >> role:button[Cancel recording]")));
    step(app.wait_for(&format!(
        "{peer} >> label:/^Delete recording · Generated recording 02/"
    )));
    step(app.press(&more));
    step(app.press(&format!("{header} >> role:button[Delete recording]")));
    step(app.wait_for(&format!(
        "{dialog} >> text:Delete this recording permanently?"
    )));
    step(app.wait_for(&format!("{dialog} >> text:Generated recording 02")));
    step(app.wait_for(&cancel));
    step(app.wait_for(&confirm));
    assert_eq!(
        app.screen()
            .count(&format!("{peer} >> id:recording-delete-confirmation"))
            .unwrap(),
        1
    );
    assert!(
        app.screen()
            .accessibility(Some(&format!("{peer} >> id:recording-job >> nth=0")))
            .unwrap()
            .is_none()
    );
    assert!(!app.screen().matches(&controls(3)).unwrap());
    assert!(app.screen().matches(&controls(1)).unwrap());
    if replay {
        step(app.press(&format!("{probe} >> id:recordings-save-confirm")));
        step(app.wait_for(&format!("{probe} >> id:recordings-confirm-saved")));
    }
    step(app.press(&cancel));
    step(app.wait_for_gone(&dialog, Duration::from_secs(5)));
    step(app.wait_for(&header));
    // Reopening delete confirmation on the same row proves Cancel kept the job
    // non-busy and actionable rather than queuing an asynchronous delete.
    let delete_row = format!("{peer} >> label:/^Delete recording · Generated recording 02/");
    step(app.wait_for(&delete_row));
    step(app.press(&delete_row));
    step(app.wait_for(&dialog));
    step(app.wait_for(&format!("{dialog} >> text:Generated recording 02")));
    if replay {
        step(app.press(&format!("{probe} >> id:recordings-replay-confirm")));
        step(app.wait_for(&format!("{probe} >> id:recordings-confirm-replayed")));
    }
    step(app.press(&confirm));
    step(app.wait_for_gone(&dialog, Duration::from_secs(5)));
    step(app.wait_outside(
        "only the confirmed recording is deleted",
        Duration::from_secs(10),
        || {
            let store = crate::isolated::open_database(&database).unwrap();
            store
                .recording_job(iptv_core::recording::JobId(891))
                .unwrap()
                .is_none()
                && store
                    .recording_job(iptv_core::recording::JobId(890))
                    .unwrap()
                    .is_some()
        },
    ));
    step(app.wait_for_gone(
        &format!("{peer} >> label:/^Delete recording · Generated recording 02/"),
        Duration::from_secs(5),
    ));
    step(app.press_window_close("player-window-2"));
    step(app.wait_for_gone("id:auxiliary-player-2", Duration::from_secs(5)));
    step(app.press("id:app-ui >> id:recordings-close"));
    step(app.wait_for_gone("id:app-ui >> id:recordings-screen", Duration::from_secs(5)));
    step(app.press("id:app-ui >> text:All channels"));
    step(app.press_key("mod+n"));
    step(app.wait_for("id:auxiliary-player-4 >> id:guide-ui"));
    open_window_rail_item(app, "id:auxiliary-player-4", "Recordings");
    step(app.wait_for(&controls(4)));
    step(app.press(&controls(4)));
    step(app.wait_for("id:auxiliary-player-4 >> id:guide-ui"));
    step(app.wait_for_gone(
        "id:auxiliary-player-4 >> id:recordings-screen",
        Duration::from_secs(5),
    ));
    assert!(app.screen().matches(&controls(3)).unwrap());
    step(app.press(&controls(3)));
    step(app.wait_for_gone(
        "id:auxiliary-player-3 >> id:recordings-screen",
        Duration::from_secs(5),
    ));
    step(app.press(&controls(1)));
    step(app.wait_for_gone(
        "id:auxiliary-player-1 >> id:recordings-screen",
        Duration::from_secs(5),
    ));
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn recordings_replacement_window_rejects_the_retired_confirmation() {
    if std::env::var_os("PATINA_RECORDINGS_REPLAY").is_none() {
        return;
    }
    assert!(std::env::var_os("PATINA_LAB_SLOTS").is_some());
    let Some(home) = isolated!() else { return };
    use iptv_core::recording::{JobId, Status};

    let mut fixture = start_with_store(
        home,
        |_| {},
        3,
        2,
        Os::Linux,
        |store| {
            for job in [JobId(890), JobId(891)] {
                assert!(
                    store
                        .transition_recording(job, Status::Scheduled, Status::Canceled, 0, "")
                        .unwrap()
                );
            }
        },
    );
    let database = fixture._home.data_dir().join("iptv.sqlite");
    let app = &mut fixture.app;
    open_library_peers(app);
    let [main, retired, neighbor, _] = LIBRARY_WINDOWS;
    let close = |window| format!("{window} >> id:tsx-recordings >> id:recordings-close");
    let dialog =
        |window| format!("{window} >> id:tsx-recordings >> id:recording-delete-confirmation");
    let probe = |window| format!("{window} >> id:recordings-confirm-probe");
    let request_delete = |app: &mut Headless, window, title| {
        open_window_rail_item(app, window, "Recordings");
        step(app.press(&format!("{window} >> label:/^Delete recording · {title}/")));
        step(app.wait_for(&format!("{} >> text:{title}", dialog(window))));
    };
    for window in [main, neighbor] {
        open_window_rail_item(app, window, "Recordings");
        step(app.wait_for(&close(window)));
    }
    let main_close = app.screen().id(&close(main)).unwrap();
    let neighbor_close = app.screen().id(&close(neighbor)).unwrap();
    request_delete(app, retired, "Generated recording 01");
    let retired_probe = probe(retired);
    step(app.press(&format!("{retired_probe} >> id:recordings-save-confirm")));
    step(app.wait_for(&format!("{retired_probe} >> id:recordings-confirm-saved")));

    let replacement = replace_library_peer(app);
    request_delete(app, replacement, "Generated recording 02");
    let replacement_probe = probe(replacement);
    let confirm = format!("{} >> role:button[Delete recording]", dialog(replacement));
    step(app.wait_for(&confirm));
    let confirm_id = app.screen().id(&confirm).unwrap();

    // The probe offers replay only when the replacement is on the saved surface.
    step(app.press(&format!(
        "{replacement_probe} >> id:recordings-replay-confirm"
    )));
    step(app.wait_for(&format!(
        "{replacement_probe} >> id:recordings-confirm-replayed"
    )));
    assert_eq!(app.screen().id(&confirm).unwrap(), confirm_id);
    assert_eq!(app.screen().id(&close(main)).unwrap(), main_close);
    assert_eq!(app.screen().id(&close(neighbor)).unwrap(), neighbor_close);

    // The library's refresh must dismiss a prompt when its job is no longer deletable.
    let update_replacement = |from, to, bytes| {
        let mut store = crate::isolated::open_database(&database).unwrap();
        assert!(
            store
                .transition_recording(JobId(891), from, to, bytes, "")
                .unwrap()
        );
    };
    update_replacement(Status::Canceled, Status::Scheduled, 0);
    step(app.run_for(Duration::from_secs(1)));
    step(app.wait_for(&format!(
        "{replacement} >> label:/^Cancel recording · Generated recording 02/"
    )));
    step(app.wait_for_gone(&dialog(replacement), Duration::from_secs(5)));

    update_replacement(Status::Scheduled, Status::Canceled, 0);
    step(app.run_for(Duration::from_secs(1)));
    step(app.press(&format!(
        "{replacement} >> label:/^Delete recording · Generated recording 02/"
    )));
    step(app.wait_for(&format!(
        "{} >> text:Generated recording 02",
        dialog(replacement)
    )));
    update_replacement(Status::Canceled, Status::Canceled, 188);
    step(app.run_for(Duration::from_secs(1)));
    step(app.wait_for_gone(&dialog(replacement), Duration::from_secs(5)));
    step(app.press(&format!(
        "{replacement} >> label:/^Delete recording · Generated recording 02/"
    )));
    step(app.wait_for(&format!(
        "{} >> text:Generated recording 02",
        dialog(replacement)
    )));
    step(app.press(&confirm));
    step(app.wait_for_gone(&dialog(replacement), Duration::from_secs(5)));
    step(app.wait_outside(
        "the replacement deletes only its current recording",
        Duration::from_secs(10),
        || {
            let store = crate::isolated::open_database(&database).unwrap();
            store.recording_job(JobId(891)).unwrap().is_none()
                && store.recording_job(JobId(890)).unwrap().is_some()
        },
    ));
    step(app.wait_for(&format!(
        "{replacement} >> label:/^Delete recording · Generated recording 01/"
    )));
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn recordings_keyboard_action_cursor_highlights_target_and_isolates_windows() {
    if std::env::var_os("PATINA_LAB_SLOTS").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start_with_store(
        home,
        |_| {},
        3,
        2,
        Os::Linux,
        |store| {
            assert!(
                store
                    .transition_recording(
                        iptv_core::recording::JobId(891),
                        iptv_core::recording::Status::Scheduled,
                        iptv_core::recording::Status::Completed,
                        4096,
                        "",
                    )
                    .unwrap()
            );
        },
    );

    let app = &mut fixture.app;
    step(app.press_key("mod+n"));
    step(app.wait_for("id:auxiliary-player-1 >> id:guide-ui"));

    open_window_rail_item(app, "id:app-ui", "Recordings");
    step(app.wait_for("id:app-ui >> id:tsx-recordings >> id:recordings-close"));
    open_window_rail_item(app, "id:auxiliary-player-1", "Recordings");
    let peer = "id:auxiliary-player-1 >> id:recordings-screen";
    let header = format!("{peer} >> id:recordings-pilot-header");
    let dialog = format!("{peer} >> id:tsx-recordings >> id:recording-delete-confirmation");
    let cancel_btn = format!("{dialog} >> role:button[Cancel]");
    step(app.wait_for(&format!("{peer} >> id:recordings-close")));

    // Open the action strip for the completed recording in the peer window.
    let more = format!("{peer} >> role:button[/^More options for Generated recording 02/]");
    step(app.press(&more));

    let play_btn = format!("{header} >> role:button[Play recording]");
    let restart_btn = format!("{header} >> role:button[Play from beginning]");
    let delete_btn = format!("{header} >> role:button[Delete recording]");
    step(app.wait_for(&play_btn));
    step(app.wait_for(&restart_btn));
    step(app.wait_for(&delete_btn));

    let bg_of = |app: &Headless, sel: &str| {
        app.screen()
            .view_style(sel)
            .unwrap()
            .unwrap()
            .background_color
    };
    let selected_of =
        |app: &Headless, sel: &str| app.screen().accessibility_state(sel).unwrap().selected;
    let wait_selected = |app: &mut Headless, sel: &str| {
        step(app.wait_until(sel, Duration::from_secs(5), |screen| {
            screen
                .accessibility_state(sel)
                .is_ok_and(|state| state.selected)
        }));
    };

    // Initial keyboard cursor highlights Play (index 0); Restart and Delete are unselected.
    let play_selected_bg = bg_of(app, &play_btn);
    let restart_unselected_bg = bg_of(app, &restart_btn);
    let delete_unselected_bg = bg_of(app, &delete_btn);
    assert!(selected_of(app, &play_btn));
    assert!(!selected_of(app, &restart_btn));
    assert!(!selected_of(app, &delete_btn));
    assert_ne!(
        play_selected_bg, restart_unselected_bg,
        "selected keyboard action must have a visibly distinct highlight fill"
    );

    // Move keyboard cursor Down -> Play from beginning is visibly highlighted.
    step(app.press_key("down"));
    wait_selected(app, &restart_btn);
    assert!(!selected_of(app, &play_btn));
    assert!(!selected_of(app, &delete_btn));
    assert_eq!(bg_of(app, &play_btn), restart_unselected_bg);
    assert_eq!(bg_of(app, &restart_btn), play_selected_bg);

    // Move keyboard cursor Down again -> Delete recording is visibly highlighted
    // with a distinct destructive focus fill; main window Recordings stays isolated.
    step(app.press_key("down"));
    wait_selected(app, &delete_btn);
    assert!(!selected_of(app, &play_btn));
    assert!(!selected_of(app, &restart_btn));
    assert!(selected_of(app, &delete_btn));
    assert_ne!(
        bg_of(app, &delete_btn),
        delete_unselected_bg,
        "selected destructive action must visibly change fill"
    );
    assert!(
        app.screen()
            .matches("id:app-ui >> id:tsx-recordings >> id:recordings-close")
            .unwrap(),
        "main window Recordings panel remains isolated"
    );

    // Pressing Enter invokes the visibly highlighted Delete recording action and
    // opens the typed confirmation dialog only in the peer window.
    step(app.press_key("enter"));
    wait_selected(app, &cancel_btn);
    assert!(!app.screen().matches(&header).unwrap());
    assert!(
        app.screen()
            .matches("id:app-ui >> id:tsx-recordings >> id:recordings-close")
            .unwrap()
    );

    // Enter selects Cancel, restoring the Recordings header.
    // Re-opening actions via keyboard ("m") resets cursor to Play recording, and
    // pointer click on unselected Delete recording still opens confirmation.
    step(app.press_key("enter"));
    step(app.wait_for_gone(&dialog, Duration::from_secs(5)));
    step(app.wait_for(&header));
    step(app.press_key("m"));
    step(app.wait_for(&delete_btn));
    assert!(selected_of(app, &play_btn));
    assert!(!selected_of(app, &delete_btn));
    step(app.press(&delete_btn));
    step(app.wait_for(&dialog));
    step(app.press_key("enter"));
    step(app.wait_for_gone(&dialog, Duration::from_secs(5)));
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn search_chrome_is_independent_across_desktop_windows_and_surface_reuse() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_with_search_guide(home);
    let app = &mut fixture.app;
    let lab = std::env::var_os("PATINA_LAB_SLOTS").is_some();
    let main = "id:app-ui";
    let peer2 = "id:auxiliary-player-2";
    let peer3 = "id:auxiliary-player-3";
    let reused = "id:auxiliary-player-4";

    for surface in 1..iptv_core::multiview::MAX_SURFACES {
        step(app.press_key("mod+n"));
        step(app.wait_for(&format!("id:auxiliary-player-{surface} >> id:guide-ui")));
    }

    let scope = |window: &str, item: &str| format!("{window} >> id:search-screen >> {item}");
    let status = |window: &str, query: &str| {
        let status = if lab { "id:tsx-search-status >> " } else { "" };
        scope(window, &format!("{status}text:Nothing found for “{query}”"))
    };
    let open = |app: &mut Headless, window| {
        open_window_rail_item(app, window, "Search");
        let heading = if lab { "id:tsx-search-history >> " } else { "" };
        step(app.wait_for(&scope(
            window,
            &format!("{heading}text:/^(No recent searches yet|Recent searches)$/"),
        )));
        if lab {
            step(app.wait_for(&scope(window, "id:tsx-search-title >> text:Search")));
            step(app.wait_for(&scope(window, "id:tsx-search-hint")));
        }
    };
    let search = |app: &mut Headless, window, query| {
        step(app.type_text(&scope(window, "id:search-field"), query));
        step(app.run_for(Duration::from_millis(200)));
        step(app.wait_for(&status(window, query)));
    };
    let windows = [
        ("id:auxiliary-player-1", "absent first"),
        (peer2, "absent second"),
        (peer3, "absent third"),
        (main, "absent main"),
    ];
    for (window, query) in windows {
        open(app, window);
        search(app, window, query);
    }

    // Use an actionable switch even when the synthetic query has no hits.
    let filter = "role:switch[Finished programs without replay]";
    let peer3_filter = scope(peer3, filter);
    step(app.wait_for(&peer3_filter));
    step(app.press(&peer3_filter));
    step(app.wait_until(
        "peer 3 enables its filter",
        Duration::from_secs(5),
        |screen| {
            screen
                .accessibility_state(&peer3_filter)
                .is_ok_and(|state| state.checked == Some(nsh_core::Checked::True))
        },
    ));
    let peer2_filter = scope(peer2, filter);
    assert_eq!(
        app.screen()
            .accessibility_state(&peer2_filter)
            .unwrap()
            .checked,
        Some(nsh_core::Checked::False)
    );
    step(app.run_for(Duration::from_millis(200)));
    for (window, query) in windows {
        step(app.wait_for(&status(window, query)));
    }

    // Closing the host while Search is open must dispose only its own binding.
    step(app.press_window_close("player-window-2"));
    step(app.wait_for_gone(peer2, Duration::from_secs(5)));
    step(app.wait_for(&status(peer3, "absent third")));

    // Open from the main Guide, then exercise surface 2 under its new window ID.
    let close = if lab {
        "id:tsx-search-close"
    } else {
        "role:button[/^Close$/]"
    };
    step(app.press(&scope(main, close)));
    step(app.wait_for_gone(
        &format!("{main} >> id:search-screen"),
        Duration::from_secs(5),
    ));
    if std::env::var_os("PATINA_TEST_TOP_NAV").is_some() {
        // The selected All channels chip is intentionally disabled.
        let prefix = std::env::var("PATINA_TEST_HOME").expect("home fixture prefix");
        step(app.press(&format!("id:app-ui >> id:{prefix}-home-guide")));
        step(app.wait_for(&format!("id:app-ui >> id:{prefix}-home-open")));
    } else {
        step(app.press(&format!("{main} >> text:All channels")));
    }
    step(app.press_key("mod+n"));
    step(app.wait_for(&format!("{reused} >> id:guide-ui")));
    open(app, reused);
    search(app, reused, "absent replacement");
    step(app.press(&scope(reused, close)));
    step(app.wait_for_gone(
        &format!("{reused} >> id:search-screen"),
        Duration::from_secs(5),
    ));
    step(app.wait_for(&status(peer3, "absent third")));
}

/// Whether the bundle under test must paint the Search rows. A bundle built
/// before `renderSearchRow` existed leaves them native.
#[cfg(feature = "mixed-pilot")]
pub(crate) fn tsx_search_rows() -> bool {
    std::env::var_os("PATINA_LAB_SLOTS").is_some()
        && std::env::var_os("PATINA_NATIVE_SEARCH_ROWS").is_none()
}

/// The one look both renderers must produce for a live programme at 1280x720.
#[cfg(feature = "mixed-pilot")]
fn expected_search_row(fill: u32, title: u32, detail: u32, badge: u32) -> String {
    let sans = "Roboto, sans-serif";
    let condensed = format!("'Roboto Condensed', {sans}");
    format!(
        "Size {{ width: 1196pt, height: 45pt }} fill {fill:08X}\n\
         {title:08X} 17.5 Some(FontFamily(\"{condensed}\")) \
         at Point {{ x: 12pt, y: 4pt }} Size {{ width: 1112pt, height: 21pt }}\n\
         {detail:08X} 14 Some(FontFamily(\"{sans}\")) \
         at Point {{ x: 12pt, y: 25pt }} Size {{ width: 1112pt, height: 16pt }}\n\
         {badge:08X} 13.125 Some(FontFamily(\"{sans}\")) \
         at Point {{ x: 1140pt, y: 15pt }} Size {{ width: 44pt, height: 15pt }}"
    )
}

/// What a viewer sees of the one Search result in `window`, whichever side
/// draws it. Bounds are relative to the row, so two windows compare equal.
#[cfg(feature = "mixed-pilot")]
fn search_row_look(app: &Headless, window: &str, badge: &str) -> Option<String> {
    let screen = app.screen();
    let row = format!("{window} >> id:search-result");
    let paint = if tsx_search_rows() {
        format!("{row} >> id:tsx-search-row")
    } else {
        row.clone()
    };
    let origin = screen.layout(&row).ok()??.bounds;
    let fill = screen.view_style(&paint).ok()??.background_color;
    // TSX spells the resting fill as a transparent color, native as none.
    let fill = fill.unwrap_or(0);
    let fill = if fill & 0xFF == 0 { 0 } else { fill };
    let mut look = format!("{:?} fill {fill:08X}", origin.size);
    for text in ["Generated bulletin", "/^Desk 01 · /", badge] {
        let text = format!("{row} >> text:{text}");
        let style = screen.span_style(&text).ok()?;
        let at = screen.layout(&text).ok()??.bounds;
        look += &format!(
            "\n{:08X} {} {:?} at {:?} {:?}",
            style.color.0,
            style.font_size.0,
            style.font_family,
            at.origin - origin.origin,
            at.size,
        );
    }
    Some(look)
}

/// Two windows show the same live programme. The accent colors its badge, the
/// focused row takes the light pill, and only its own window follows a key.
/// Run without a bundle, the same expectations describe the native rows.
#[cfg(feature = "mixed-pilot")]
#[test]
fn search_rows_keep_native_styling_focus_and_presses_across_two_windows() {
    let Some(home) = isolated!() else { return };
    let mut fixture = start_with_search_guide(home);
    let app = &mut fixture.app;
    let lab = std::env::var_os("PATINA_LAB_SLOTS").is_some();
    let (main, peer, settings) = (
        "id:app-ui",
        "id:auxiliary-player-1",
        "id:auxiliary-player-2",
    );
    for window in [peer, settings] {
        step(app.press_key("mod+n"));
        step(app.wait_for(&format!("{window} >> id:guide-ui")));
    }
    let row = |window: &str| format!("{window} >> id:search-result");
    for window in [peer, main] {
        open_window_rail_item(app, window, "Search");
        step(app.type_text(&format!("{window} >> id:search-field"), "Generated"));
        step(app.run_for(Duration::from_millis(200)));
        let programs = format!("{window} >> id:search-screen >> role:tab[/^Programs · 1$/]");
        step(app.wait_for(&programs));
        step(app.press(&programs));
        step(app.wait_for(&format!("{} >> text:On now", row(window))));
        // The renderer is display only, and it is really the one on screen.
        assert_eq!(
            app.screen()
                .count(&format!("{} >> id:tsx-search-row", row(window)))
                .unwrap(),
            usize::from(tsx_search_rows()),
            "search row renderer admission in {window}"
        );
    }

    let badge_color = |app: &Headless, window: &str| {
        app.screen()
            .span_style(&format!("{} >> text:On now", row(window)))
            .map(|style| style.color.0)
    };
    let (blue, amber) = (0x9CCB_EBFF, 0xF2CE_8CFF);
    for window in [main, peer] {
        assert_eq!(
            badge_color(app, window),
            Ok(blue),
            "live badge color in {window}"
        );
    }
    let resting = search_row_look(app, main, "On now").expect("main row");
    assert_eq!(
        search_row_look(app, peer, "On now").as_ref(),
        Some(&resting)
    );
    assert_eq!(
        resting,
        expected_search_row(0, 0xE8ED_F0FF, 0xFFFF_FFC4, blue)
    );

    // Spoken once, by the native row, with the second line as its hint.
    let node = app
        .screen()
        .accessibility(Some(&row(main)))
        .unwrap()
        .expect("the row is on screen");
    assert!(
        node.children.is_empty(),
        "the paint is not read again: {node:?}"
    );
    step(app.wait_for(&format!(
        "{main} >> id:search-screen >> role:button[Generated bulletin]"
    )));

    let selected = |app: &Headless, window: &str| {
        app.screen()
            .accessibility_state(&row(window))
            .unwrap()
            .selected
    };
    // Keys move focus in the window that has it: past the filter, to the row.
    for _ in 0..2 {
        assert!(!selected(app, main));
        step(app.press_key("down"));
    }
    assert!(selected(app, main));
    assert!(!selected(app, peer));
    let focused = search_row_look(app, main, "On now").expect("focused row");
    // Near-black at the secondary alpha: the accent would vanish on the pill.
    assert_eq!(
        focused,
        expected_search_row(0xC8DD_EBFF, 0x171C_20FF, 0x171C_20C4, 0x171C_20C4)
    );
    assert_eq!(badge_color(app, main), Ok(0x171C_20C4));
    assert_eq!(search_row_look(app, peer, "On now"), Some(resting));

    // The accent changes under both open screens.
    open_window_rail_item(app, settings, "Settings");
    if lab {
        step(app.press("id:tsx-peer-2 >> id:page-appearance"));
        step(app.press("id:tsx-peer-2 >> id:row-appearance.accent"));
        step(app.press("id:tsx-peer-2 >> id:option-0"));
    } else {
        step(app.press("id:settings-screen >> role:tab[Appearance]"));
        step(app.press("id:settings-screen >> text:Accent color"));
        step(app.press("id:settings-editor >> text:Amber"));
    }
    step(
        app.wait_until("Amber badge", Duration::from_secs(5), |screen| {
            screen
                .span_style(&format!("{} >> text:On now", row(peer)))
                .is_ok_and(|style| style.color.0 == amber)
        }),
    );
    assert_eq!(badge_color(app, main), Ok(0x171C_20C4), "still focused");

    // The press belongs to the native row in either mode.
    step(app.press(&row(peer)));
    step(app.wait_for_gone(
        &format!("{peer} >> id:search-screen"),
        Duration::from_secs(5),
    ));
    assert!(app.screen().matches(&row(main)).unwrap());
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_settings_covers_all_desktop_window_slots_and_reuses_closed_peer_surface() {
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;

    // Open all three secondary desktop windows (surfaces 1, 2, 3 beside main 0).
    for surface in 1..iptv_core::multiview::MAX_SURFACES {
        step(app.press_key("mod+n"));
        step(app.wait_for(&format!("id:auxiliary-player-{surface} >> id:guide-ui")));
    }

    // Open TSX Settings on surfaces 2 and 3 simultaneously and verify both mount TSX slots.
    open_window_rail_item(app, "id:auxiliary-player-2", "Settings");
    let peer2_switch = "id:tsx-peer-2 >> id:row-general.resume_last_channel";
    step(app.wait_for(peer2_switch));

    open_window_rail_item(app, "id:auxiliary-player-3", "Settings");
    let peer3_switch = "id:tsx-peer-3 >> id:row-general.resume_last_channel";
    step(app.wait_for(peer3_switch));

    // Toggle preference from surface 3 and observe durable persistence + sync on surface 2.
    step(app.press(peer3_switch));
    wait_for_saved_global_setting(
        app,
        &fixture._home,
        "general.resume_last_channel",
        Setting::Bool(true),
    );
    step(app.wait_until(
        "surface 2 TSX Settings reflects preference saved from surface 3",
        Duration::from_secs(5),
        |screen| {
            screen
                .accessibility_state(peer2_switch)
                .is_ok_and(|state| state.checked == Some(nsh_core::Checked::True))
        },
    ));

    // Close peer 2 (surface 2), verify peer 3 remains open, then reopen a new window
    // that reuses surface 2 and mounts a fresh TSX Settings session.
    step(app.press_window_close("player-window-2"));
    step(app.wait_for_gone("id:auxiliary-player-2", Duration::from_secs(5)));
    assert!(app.screen().matches(peer3_switch).unwrap());

    // Focus main (whose guide is open, not Settings) before opening a replacement window.
    // The new window gets monotonic session ID 4 (`auxiliary-player-4`) while reusing
    // freed surface 2 (`tsx-peer-2`).
    if std::env::var_os("PATINA_TEST_TOP_NAV").is_some() {
        // The selected All channels chip is intentionally disabled.
        let prefix = std::env::var("PATINA_TEST_HOME").expect("home fixture prefix");
        step(app.press(&format!("id:app-ui >> id:{prefix}-home-guide")));
        step(app.wait_for(&format!("id:app-ui >> id:{prefix}-home-open")));
    } else {
        step(app.press("id:app-ui >> text:All channels"));
    }
    step(app.press_key("mod+n"));
    step(app.wait_for("id:auxiliary-player-4 >> id:guide-ui"));
    open_window_rail_item(app, "id:auxiliary-player-4", "Settings");
    let reused_peer2_switch =
        "id:auxiliary-player-4 >> id:tsx-peer-2 >> id:row-general.resume_last_channel";
    step(app.wait_for(reused_peer2_switch));
    step(app.wait_until(
        "reopened surface 2 TSX Settings shows committed preference",
        Duration::from_secs(5),
        |screen| {
            screen
                .accessibility_state(reused_peer2_switch)
                .is_ok_and(|state| state.checked == Some(nsh_core::Checked::True))
        },
    ));

    // Toggle back from the reopened surface 2 slot and verify durable sync on surface 3.
    step(app.press(reused_peer2_switch));
    wait_for_saved_global_setting(
        app,
        &fixture._home,
        "general.resume_last_channel",
        Setting::Bool(false),
    );
    step(app.wait_until(
        "surface 3 TSX Settings reflects preference saved from reopened surface 2",
        Duration::from_secs(5),
        |screen| {
            screen
                .accessibility_state(peer3_switch)
                .is_ok_and(|state| state.checked == Some(nsh_core::Checked::False))
        },
    ));
}

/// Reuse a single application and window so retired bindings can interfere
/// with subsequent openings. Each save must hit disk before the next cycle.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_settings_reopen_after_cancel_and_save() {
    if std::env::var_os("PATINA_MIXED_BUNDLE").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    let cycles = if std::env::var_os("PATINA_SETTINGS_STRESS").is_some() {
        100
    } else {
        2
    };
    let accent = "id:tsx-settings >> id:row-appearance.accent";
    let editor = "id:tsx-settings >> id:settings-editor";
    let mut selected = 2;
    for cycle in 0..cycles {
        open_window_rail_item(app, "id:app-ui", "Settings");
        step(app.wait_for("id:tsx-settings >> id:page-appearance"));
        step(app.press("id:tsx-settings >> id:page-appearance"));
        step(app.wait_for(accent));
        for cancel in [true, false] {
            step(app.press(accent));
            let previous = format!("id:tsx-settings >> id:option-{selected}");
            step(app.wait_for(&previous));
            assert_eq!(
                app.screen().accessibility_state(&previous).unwrap().checked,
                Some(nsh_core::Checked::True),
                "wrong saved selection on cycle {cycle}"
            );
            if cancel {
                step(app.press("id:tsx-settings >> id:editor-backdrop"));
            } else {
                selected = cycle % 2;
                step(app.press(&format!("id:tsx-settings >> id:option-{selected}")));
            }
            step(app.wait_for_gone(editor, Duration::from_secs(5)));
        }
        wait_for_saved_global_setting(
            app,
            &fixture._home,
            "appearance.accent",
            Setting::color(if selected == 0 { "amber" } else { "black" }),
        );
        step(app.press("id:tsx-settings >> role:button[Close]"));
        step(app.wait_for_gone("id:settings-screen", Duration::from_secs(5)));
    }
}

/// Exercises bounded Settings number editor stepping at upper/lower boundaries,
/// touch + keyboard paths, and commit/cancel on whichever production UI path is
/// active (Rust native `editors::stepper` by default, or TSX `mixed/Settings.tsx`
/// when `PATINA_MIXED_BUNDLE` is set under `--features mixed-pilot`).
#[test]
fn number_editor_boundary_stepping_commit_and_cancel_matches_in_rust_and_tsx() {
    let Some(home) = isolated!() else { return };
    let mixed = cfg!(feature = "mixed-pilot") && std::env::var_os("PATINA_MIXED_BUNDLE").is_some();
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;

    let (page_appearance, row_transparency, plus, minus, keep, cancel, scope) = if mixed {
        (
            "id:tsx-settings >> id:page-appearance",
            "id:tsx-settings >> id:row-appearance.ui_transparency",
            "id:tsx-settings >> id:plus",
            "id:tsx-settings >> id:minus",
            "id:tsx-settings >> id:save",
            "id:tsx-settings >> id:cancel",
            "id:tsx-settings",
        )
    } else {
        (
            "id:settings-screen >> role:tab[Appearance]",
            "id:settings-screen >> text:Video showing through screens",
            "id:settings-editor >> label:+",
            "id:settings-editor >> label:−",
            "id:settings-editor >> text:Keep",
            "id:settings-editor >> text:Cancel",
            "id:settings-editor",
        )
    };

    open_window_rail_item(app, "id:app-ui", "Settings");
    step(app.wait_for(page_appearance));
    step(app.press(page_appearance));
    step(app.wait_for(row_transparency));

    // 1. Step to upper bound (80%) via PageUp (+10 steps = 70%) + two '+' presses,
    //    then step past upper bound (+1) -> saturates at 80%; Cancel drops draft.
    step(app.press(row_transparency));
    step(app.wait_for(plus));
    step(app.wait_for(&format!("{scope} >> text:◀  20 %  ▶")));
    step(app.press_key("pageup"));
    step(app.wait_for(&format!("{scope} >> text:◀  70 %  ▶")));
    step(app.press(plus));
    step(app.wait_for(&format!("{scope} >> text:◀  75 %  ▶")));
    step(app.press(plus));
    step(app.wait_for(&format!("{scope} >> text:◀  80 %  ▶")));
    step(app.press(plus));
    step(app.wait_for(&format!("{scope} >> text:◀  80 %  ▶")));
    step(app.press(cancel));
    step(app.wait_for_gone(plus, Duration::from_secs(5)));

    // 2. Reopen (still at default 20 %), step to 80 % + one more '+' (saturates at 80 %),
    //    then Keep -> persists 80 to settings.json.
    step(app.press(row_transparency));
    step(app.wait_for(plus));
    step(app.wait_for(&format!("{scope} >> text:◀  20 %  ▶")));
    step(app.press_key("pageup"));
    step(app.press(plus));
    step(app.press(plus));
    step(app.wait_for(&format!("{scope} >> text:◀  80 %  ▶")));
    step(app.press(plus));
    step(app.wait_for(&format!("{scope} >> text:◀  80 %  ▶")));
    step(app.press(keep));
    step(app.wait_for_gone(plus, Duration::from_secs(5)));
    wait_for_saved_global_setting(
        app,
        &fixture._home,
        "appearance.ui_transparency",
        Setting::Int(80),
    );

    // 3. Reopen at 80 %: keyboard Right at upper bound also saturates at 80 %;
    //    PageDown to lower bound 0 % + '−' saturates at 0 %; Cancel restores the committed 80.
    step(app.press(row_transparency));
    step(app.wait_for(plus));
    step(app.wait_for(&format!("{scope} >> text:◀  80 %  ▶")));
    step(app.press_key("right"));
    step(app.wait_for(&format!("{scope} >> text:◀  80 %  ▶")));
    step(app.press_key("pagedown"));
    step(app.press_key("pagedown"));
    step(app.wait_for(&format!("{scope} >> text:◀  0 %  ▶")));
    step(app.press(minus));
    step(app.wait_for(&format!("{scope} >> text:◀  0 %  ▶")));
    step(app.press(cancel));
    step(app.wait_for_gone(plus, Duration::from_secs(5)));
    // An immediate disk read could still see 80 even if Cancel queued a save.
    // Reopen to observe the editor's committed state, then require a fresh write.
    step(app.press(row_transparency));
    step(app.wait_for(plus));
    step(app.wait_for(&format!("{scope} >> text:◀  80 %  ▶")));
    step(app.press(minus));
    step(app.wait_for(&format!("{scope} >> text:◀  75 %  ▶")));
    step(app.press(keep));
    step(app.wait_for_gone(plus, Duration::from_secs(5)));
    wait_for_saved_global_setting(
        app,
        &fixture._home,
        "appearance.ui_transparency",
        Setting::Int(75),
    );
}

#[cfg(feature = "mixed-pilot")]
const LIBRARY_WINDOWS: [&str; 4] = [
    "id:app-ui",
    "id:auxiliary-player-1",
    "id:auxiliary-player-2",
    "id:auxiliary-player-3",
];

#[cfg(feature = "mixed-pilot")]
fn open_library_peers(app: &mut Headless) {
    for window in &LIBRARY_WINDOWS[1..] {
        step(app.press_key("mod+n"));
        step(app.wait_for(&format!("{window} >> id:guide-ui")));
    }
}

#[cfg(feature = "mixed-pilot")]
fn replace_library_peer(app: &mut Headless) -> &'static str {
    step(app.press_window_close("player-window-1"));
    step(app.wait_for_gone(LIBRARY_WINDOWS[1], Duration::from_secs(5)));
    // New Window uses the only free surface while the other panels keep
    // their original window owners.
    step(app.press_key("mod+n"));
    let replacement = "id:auxiliary-player-4";
    step(app.wait_for(&format!("{replacement} >> id:guide-ui")));
    replacement
}

#[cfg(feature = "mixed-pilot")]
fn save_peer_library_action(app: &mut Headless, window: &str) {
    if std::env::var_os("PATINA_PEER_LIBRARY_REPLAY").is_some() {
        step(app.press(&format!("{window} >> id:save-library-action")));
        step(app.wait_for(&format!("{window} >> id:saved-library-action")));
    }
}

#[cfg(feature = "mixed-pilot")]
fn replay_peer_library_action(app: &mut Headless, replacement: &str) {
    if std::env::var_os("PATINA_PEER_LIBRARY_REPLAY").is_some() {
        step(app.press(&format!("{replacement} >> id:replay-library-action")));
        step(app.wait_for(&format!("{replacement} >> id:replayed-library-action")));
    }
}

#[cfg(feature = "mixed-pilot")]
fn peer_library_uses_lab() -> bool {
    let lab = std::env::var_os("PATINA_LAB_SLOTS").is_some();
    if lab || std::env::var_os("PATINA_PEER_LIBRARY_REPLAY").is_some() {
        assert!(
            lab && std::env::var_os("PATINA_MIXED_BUNDLE").is_some(),
            "peer Library replay and Lab checks require the Lab bundle"
        );
    }
    lab
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn peer_wizard_renderer_is_window_local_and_rejects_a_retired_mount() {
    let lab = peer_library_uses_lab();
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    open_library_peers(app);

    let picker = if lab {
        "id:tsx-wizard >> id:wizard-source-picker"
    } else {
        "id:wizard-source-picker"
    };
    let pick = |window: &str| format!("{window} >> {picker} >> id:wizard-source-back");
    let form = |window: &str| format!("{window} >> id:wizard-form >> id:wizard-source-type");
    let open = |app: &mut Headless, window: &str| {
        open_window_rail_item(app, window, "Settings");
        step(app.press(&format!(
            "{window} >> id:settings-content >> role:tab[Playlists]"
        )));
        step(app.press(&format!(
            "{window} >> id:settings-content >> text:Add a playlist"
        )));
        step(app.press(&form(window)));
        step(app.wait_for(&pick(window)));
        if !lab {
            step(app.wait_for_gone(
                &format!("{window} >> id:tsx-wizard"),
                Duration::from_secs(5),
            ));
        }
    };
    let [main, retired, neighbor, _] = LIBRARY_WINDOWS;
    for window in [main, retired, neighbor] {
        open(app, window);
    }
    save_peer_library_action(app, retired);
    let replacement = replace_library_peer(app);
    open(app, replacement);
    replay_peer_library_action(app, replacement);

    // A fresh action must still work on the replacement. The other pickers
    // retain both their screen and their original controls across that action.
    let main_back = app.screen().id(&pick(main)).unwrap();
    let neighbor_back = app.screen().id(&pick(neighbor)).unwrap();
    step(app.press(&pick(replacement)));
    step(app.wait_for(&form(replacement)));
    assert_eq!(app.screen().id(&pick(main)).unwrap(), main_back);
    assert_eq!(app.screen().id(&pick(neighbor)).unwrap(), neighbor_back);
    step(app.press(&pick(main)));
    step(app.wait_for(&form(main)));
    assert_eq!(app.screen().id(&pick(neighbor)).unwrap(), neighbor_back);
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn peer_backup_renderer_is_window_local_and_rejects_a_retired_mount() {
    let lab = peer_library_uses_lab();
    let Some(home) = isolated!() else { return };
    let archives = ["main", "retired", "neighbor", "replacement"]
        .map(|name| home.path().join(format!("{name}.patinabackup")));
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    open_library_peers(app);

    let [main, retired, neighbor, _] = LIBRARY_WINDOWS;
    let settings = |app: &mut Headless, window: &str| {
        open_window_rail_item(app, window, "Settings");
        step(app.wait_for(&format!(
            "{window} >> id:settings-content >> text:Restore a backup"
        )));
    };
    settings(app, main);
    step(app.on_pick_save_path(Some(archives[0].clone())));
    app.answer_dialogs_myself();
    step(app.press(&format!("{main} >> id:settings-content >> text:Back up")));
    step(app.wait_for_dialog("Back up Patina", Duration::from_secs(5)));
    step(app.answer_dialog(nsh_testing::DialogAnswer::Press("Choose file…".to_owned())));
    step(app.wait_for_within("text:Backup saved", Duration::from_secs(20)));
    for archive in &archives[1..] {
        std::fs::copy(&archives[0], archive).unwrap();
    }

    let (panel, cancel_button) = if lab {
        ("id:tsx-backup >> id:restore-review", "id:backup-cancel")
    } else {
        ("id:restore-review", "role:button[Cancel]")
    };
    let review = |window: &str| format!("{window} >> {panel}");
    let cancel = |window: &str| format!("{} >> {cancel_button}", review(window));
    let open = |app: &mut Headless, window: &str, index: usize| {
        step(app.on_pick_paths(vec![archives[index].clone()]));
        step(app.press(&format!(
            "{window} >> id:settings-content >> text:Restore a backup"
        )));
        step(app.wait_for(&format!("{window} >> id:settings-editor")));
        step(app.press_key("down"));
        step(app.press_key("enter"));
        step(app.wait_for(&cancel(window)));
        let name = archives[index].file_name().unwrap().to_str().unwrap();
        step(app.wait_for(&format!("{} >> text:{name}", review(window))));
        if !lab {
            step(app.wait_for_gone(
                &format!("{window} >> id:tsx-backup"),
                Duration::from_secs(5),
            ));
        }
    };

    open(app, main, 0);
    settings(app, retired);
    open(app, retired, 1);
    settings(app, neighbor);
    open(app, neighbor, 2);
    save_peer_library_action(app, retired);
    let replacement = replace_library_peer(app);
    settings(app, replacement);
    open(app, replacement, 3);
    replay_peer_library_action(app, replacement);

    let main_cancel = app.screen().id(&cancel(main)).unwrap();
    let neighbor_cancel = app.screen().id(&cancel(neighbor)).unwrap();
    step(app.press(&cancel(replacement)));
    step(app.wait_for_gone(&review(replacement), Duration::from_secs(5)));
    assert_eq!(app.screen().id(&cancel(main)).unwrap(), main_cancel);
    assert_eq!(app.screen().id(&cancel(neighbor)).unwrap(), neighbor_cancel);
    step(app.press(&cancel(main)));
    step(app.wait_for_gone(&review(main), Duration::from_secs(5)));
    assert_eq!(app.screen().id(&cancel(neighbor)).unwrap(), neighbor_cancel);
}

#[test]
fn wizard_entry_add_back_and_cancellation() {
    let Some(_home) = isolated!() else { return };
    let config = EngineConfig {
        viewport: Size::new(px(1280.), px(720.)),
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

    let mut app = Headless::start_controlled(config).unwrap();

    // 1. First-run Wizard Welcome mounts (TSX via LibraryPanel when Lab bundle active).
    let welcome = if mixed {
        "id:tsx-wizard >> id:wizard-welcome"
    } else {
        "id:wizard-welcome"
    };
    step(app.wait_for_first_run_wizard(welcome));
    assert_eq!(
        app.screen()
            .matches("id:tsx-wizard >> id:wizard-welcome")
            .unwrap(),
        mixed
    );

    // 2. Entry -> Add a playlist -> native Form fallback (URL/credentials/IME
    //    stay host-owned) -> Source type picker (TSX LibraryPanel) -> Back -> Form -> Back -> Welcome.
    step(app.press(&format!("{welcome} >> id:wizard-welcome-add")));
    step(app.wait_for_gone("id:wizard-welcome", Duration::from_secs(3)));
    let source_type = "id:wizard-form >> id:wizard-source-type";
    step(app.wait_for(source_type));
    step(app.wait_for_gone("id:tsx-wizard", Duration::from_secs(3)));
    step(app.press(source_type));
    let picker = if mixed {
        "id:tsx-wizard >> id:wizard-source-picker"
    } else {
        "id:wizard-source-picker"
    };
    step(app.wait_for(picker));
    assert_eq!(
        app.screen()
            .matches("id:tsx-wizard >> id:wizard-source-picker")
            .unwrap(),
        mixed
    );
    // On a short window, keyboard navigation down to Back must keep the
    // focused button visibly revealed inside the setup scroll viewport.
    let back_selector = if mixed {
        "id:tsx-wizard >> id:wizard-source-picker >> id:wizard-source-back"
    } else {
        "id:wizard-source-back"
    };
    let scroll_selector = "id:wizard-layer >> id:setup-scroll";
    let back_visible = |screen: &nsh_testing::Screen| {
        if mixed
            && !screen
                .accessibility_state(back_selector)
                .is_ok_and(|state| state.selected)
        {
            return false;
        }
        let Ok(scroll_id) = screen.id(scroll_selector) else {
            return false;
        };
        let nodes = screen.layout_nodes();
        let Some(back) = nodes
            .iter()
            .find(|node| node.test_id.as_deref() == Some("wizard-source-back"))
        else {
            return false;
        };
        let Some(scroll) = nodes.iter().find(|node| node.id == scroll_id) else {
            return false;
        };
        back.bounds.origin.y.0 >= scroll.bounds.origin.y.0
            && back.bounds.origin.y.0 + back.bounds.size.height.0
                <= scroll.bounds.origin.y.0 + scroll.bounds.size.height.0
    };
    step(app.set_viewport(Size::new(px(400.), px(280.))));
    for _ in 0..8 {
        step(app.press_key("down"));
        if back_visible(app.screen()) {
            break;
        }
    }
    step(app.wait_until(
        "focused wizard-source-back button visibly revealed on small window",
        Duration::from_secs(3),
        back_visible,
    ));
    step(app.press(back_selector));
    step(app.set_viewport(Size::new(px(1280.), px(720.))));
    step(app.wait_for_gone("id:wizard-source-picker", Duration::from_secs(3)));
    step(app.wait_for(source_type));
    step(app.wait_for_gone("id:tsx-wizard", Duration::from_secs(3)));
    step(app.back());
    step(app.wait_for(welcome));
    assert_eq!(
        app.screen()
            .matches("id:tsx-wizard >> id:wizard-welcome")
            .unwrap(),
        mixed
    );
}

/// Positive + covered negative control for the opt-in Playlists TSX header,
/// non-duplicated action group, and modal sheet overlay (`mixed/Playlists.tsx`,
/// `PlaylistsPilot`), plus native fallback when lab slots are omitted.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_playlists_header_mounts_acts_and_fences_when_covered_by_sheet() {
    let mixed_bundle = std::env::var_os("PATINA_MIXED_BUNDLE").is_some();
    let gate = std::env::var("PATINA_SCREENS_GATE_TEST").ok();
    let mixed = gate.is_some() || std::env::var_os("PATINA_LAB_SLOTS").is_some();
    let Some(home) = isolated!() else { return };

    if let Some(missing) = gate
        .as_deref()
        .and_then(|mode| mode.strip_prefix("missing:"))
    {
        let mut config = EngineConfig::new(Root::of::<iptv_app::App>());
        crate::headless::configure_mobile_editor(&mut config);
        assert!(crate::headless::mount_mixed_bundle(&mut config));
        let mut app = Headless::start_controlled(config).unwrap();
        step(app.wait_for("id:screens-startup-rejected >> text:/Reinstall Patina/"));
        step(app.wait_for(&format!("id:screens-startup-rejected >> text:{missing}")));
        assert!(!app.screen().matches("id:app-ui").unwrap());
        assert!(!iptv_app::mixed::root_mounted());
        assert!(!home.data_dir().join("iptv.sqlite").exists());
        return;
    }

    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;

    // Open Settings -> Playlists and disable the shown playlist so RuntimeEvent::OpenPlaylists
    // opens the full Playlists screen (Origin::Direct, with + Add playlist and All playlists).
    let checkbox = if mixed_bundle {
        open_window_rail_item(app, "id:app-ui", "Settings");
        step(app.press("id:tsx-settings >> id:page-playlists"));
        "id:tsx-settings >> role:checkbox[/^Generated desktop playlist/]"
    } else {
        step(app.open_settings_playlists());
        "id:settings-content >> role:checkbox[/^Generated desktop playlist/]"
    };
    step(app.wait_for(checkbox));
    step(app.press(checkbox));

    step(app.wait_for("id:playlists-screen"));
    step(app.wait_for("id:playlists-list >> id:playlist-row"));

    if !mixed {
        // Native fallback: no TSX Playlists slots mounted; native list owns Add & All playlists.
        assert_eq!(app.screen().count("id:tsx-playlists").unwrap(), 0);
        assert_eq!(app.screen().count("id:tsx-playlists-modal").unwrap(), 0);
        assert_eq!(
            app.screen()
                .count("id:playlists-list >> text:+ Add playlist")
                .unwrap(),
            1
        );
        assert_eq!(
            app.screen()
                .count("id:playlists-list >> id:playlists-all")
                .unwrap(),
            1
        );
        step(app.press("id:playlists-screen >> role:button[Close]"));
        step(app.wait_for_gone("id:playlists-screen", Duration::from_secs(5)));
        return;
    }

    // Positive: TSX header, status summary, hint, close button, and native scrolling list all mount.
    step(app.wait_for("id:tsx-playlists >> id:playlists-pilot-header"));
    if gate.as_deref() == Some("present") {
        // A UI update that gets this far is kept.
        assert!(iptv_app::mixed::root_mounted());
        return;
    }

    step(app.wait_for("id:tsx-playlists >> id:playlists-status-summary"));
    step(app.wait_for("id:tsx-playlists >> id:playlists-pilot-hint"));
    step(app.wait_for("id:tsx-playlists >> id:playlists-close"));

    // No duplicated controls: Add and All playlists live exclusively in the TSX header action
    // group (count == 1 across the screen, count == 0 inside the native playlists-list).
    assert_eq!(
        app.screen()
            .count("id:playlists-screen >> role:button[+ Add playlist]")
            .unwrap(),
        1,
        "Add playlist must have exactly one actionable button"
    );
    assert_eq!(
        app.screen()
            .count("id:tsx-playlists >> id:playlists-action-add")
            .unwrap(),
        1
    );
    assert_eq!(
        app.screen()
            .count("id:playlists-list >> text:+ Add playlist")
            .unwrap(),
        0,
        "native list must not duplicate + Add playlist in mixed mode"
    );
    assert_eq!(
        app.screen()
            .count("id:playlists-screen >> role:button[All playlists]")
            .unwrap(),
        1,
        "All playlists must have exactly one actionable button"
    );
    assert_eq!(
        app.screen()
            .count("id:tsx-playlists >> id:playlists-action-all")
            .unwrap(),
        1
    );
    assert_eq!(
        app.screen()
            .count("id:playlists-list >> id:playlists-all")
            .unwrap(),
        0,
        "native list must not duplicate All playlists in mixed mode"
    );

    // Record header and list vertical layout before opening a sheet.
    let list_y_before = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|n| n.test_id.as_deref() == Some("playlists-list"))
        .expect("playlists-list laid out")
        .bounds
        .origin
        .y
        .0;

    // Modal isolation + contextual sheets in mounted JS:
    // 1. Tapping a playlist row opens the TSX actions sheet in the dedicated modal slot;
    //    the header stays mounted so playlists-list does not jump upward, while header
    //    controls are covered and fenced from accessibility/presses.
    step(app.press("id:playlists-list >> id:playlist-row"));
    step(app.wait_for("id:tsx-playlists-modal >> id:playlist-actions-list"));

    if let Some(drop @ ("drop-header" | "drop-modal")) = gate.as_deref() {
        step(app.press(&format!("id:playlists-screen >> id:{drop}")));
        step(app.wait_for_gone("id:tsx-playlists-modal", Duration::from_secs(5)));
        let rename = "id:playlists-screen >> id:playlist-actions-list >> role:button[Rename]";
        step(app.wait_for(rename));
        assert!(!app.screen().matches("id:tsx-playlists").unwrap());
        step(app.press(rename));
        step(app.wait_for("text:Playlist name"));
        step(app.press("id:playlists-screen >> role:button[Cancel]"));
        step(app.wait_for_gone("text:Playlist name", Duration::from_secs(5)));
        step(app.wait_for(rename));
        return;
    }

    step(app.wait_for("id:tsx-playlists-modal >> id:playlist-actions-card"));
    let nodes_during_sheet = app.screen().layout_nodes();
    let header_during_sheet = nodes_during_sheet
        .iter()
        .find(|n| n.test_id.as_deref() == Some("playlists-pilot-header"))
        .expect("playlists-pilot-header must remain mounted behind the sheet scrim");
    assert!(
        header_during_sheet.bounds.size.height.0 > 0.0,
        "playlists-pilot-header must keep non-zero height behind the sheet scrim"
    );
    let list_y_during_sheet = nodes_during_sheet
        .iter()
        .find(|n| n.test_id.as_deref() == Some("playlists-list"))
        .expect("playlists-list remains laid out behind sheet")
        .bounds
        .origin
        .y
        .0;
    assert!(
        (list_y_during_sheet - list_y_before).abs() < 1.0,
        "playlists-list must not shift vertically when a sheet opens (before={list_y_before}, during={list_y_during_sheet})"
    );
    assert!(
        app.press_now("id:tsx-playlists >> id:playlists-close")
            .is_err(),
        "header Close must not be pressable while a contextual sheet is open"
    );
    assert!(
        app.press_now("id:tsx-playlists >> id:playlists-action-add")
            .is_err(),
        "header Add must not be pressable while a contextual sheet is open"
    );

    // 2. Delete opens the TSX confirmation sheet (not immediate deletion); Keep it returns to Actions.
    step(app.press("id:tsx-playlists-modal >> id:playlist-actions-list >> role:button[Delete]"));
    step(app.wait_for("id:tsx-playlists-modal >> id:playlist-delete-confirmation"));
    step(app.press("id:tsx-playlists-modal >> id:playlist-confirm-keep"));
    step(app.wait_for("id:tsx-playlists-modal >> id:playlist-actions-card"));

    // 3. Rename opens the native text-entry sheet (inputs stay native) and hides the TSX sheet behind it.
    step(app.press("id:tsx-playlists-modal >> id:playlist-actions-list >> role:button[Rename]"));
    step(app.wait_for("text:Playlist name"));
    assert!(
        app.press_now("id:tsx-playlists-modal >> id:playlist-actions-card")
            .is_err(),
        "TSX actions sheet must be covered/hidden while native text input is open"
    );
    step(app.press("id:playlists-screen >> role:button[Cancel]"));
    step(app.wait_for_gone("text:Playlist name", Duration::from_secs(5)));
    step(app.wait_for("id:tsx-playlists-modal >> id:playlist-actions-card"));

    // 4. Back dismisses the contextual sheet; then TSX header actions and Close work cleanly.
    step(app.back());
    step(app.wait_for_gone("id:playlist-actions-card", Duration::from_secs(5)));
    step(app.press_key("down"));
    step(app.wait_for("text:/OK actions   Back close/"));
    crate::headless::press_with_queued_mouse_move(
        app,
        "id:tsx-playlists >> id:playlists-action-add",
    );
    step(app.wait_for("text:Library setup"));
    step(app.back());
    step(app.wait_for_gone("text:Library setup", Duration::from_secs(5)));
    step(app.wait_for("id:tsx-playlists >> id:playlists-close"));
    step(app.press("id:tsx-playlists >> id:playlists-close"));
    step(app.wait_for_gone("id:playlists-screen", Duration::from_secs(5)));
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_menus_playlist_menu_and_description_route_across_windows_and_preserve_geometry() {
    let Some(home) = isolated!() else { return };
    let lab = std::env::var_os("PATINA_LAB_SLOTS").is_some();
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;

    // 1. Ordinary Menu on main window: verify mounted TSX body, native menu-panel width,
    //    action dispatch, and keyboard dismissal.
    let channel_target = |window: &str, number: usize, reopened: bool| {
        if std::env::var_os("PATINA_TEST_TOP_NAV").is_some() {
            // Home also shows the programme in its timeline. Target the card by identity.
            let prefix = std::env::var("PATINA_TEST_HOME").expect("home fixture prefix");
            format!(
                "{window} >> id:{prefix}-channel-{} >> text:{}",
                number - 1,
                channel(number)
            )
        } else {
            let qualifier = if reopened { " >> nth=1" } else { "" };
            format!(
                "{window} >> id:guide-ui >> text:{}{qualifier}",
                channel(number)
            )
        }
    };
    step(app.right_click(&channel_target("id:app-ui", 3, false)));
    step(app.wait_for("id:app-ui >> id:menu-panel >> text:Add to favorites"));
    if lab {
        step(app.wait_for("id:app-ui >> id:menu-panel >> id:tsx-menu >> id:menu-scroll-viewport"));
    } else {
        assert!(!app.screen().matches("id:tsx-menu").unwrap());
    }
    let panel_width = app
        .screen()
        .layout("id:app-ui >> id:menu-panel")
        .unwrap()
        .expect("menu-panel layout")
        .bounds
        .size
        .width
        .0;
    assert!(panel_width > 200.0, "native menu-panel geometry preserved");
    step(app.press_key("down"));
    step(app.wait_for("id:app-ui >> id:menu-panel >> text:Add to favorites"));
    step(app.press("id:app-ui >> id:menu-panel >> text:Add to favorites"));
    step(app.wait_for_gone(
        "id:app-ui >> id:menu-panel >> text:Add to favorites",
        Duration::from_secs(5),
    ));

    // Reopen ordinary menu and verify keyboard Escape closes it.
    step(app.right_click(&channel_target("id:app-ui", 3, true)));
    step(app.wait_for("id:app-ui >> id:menu-panel >> text:Remove from favorites"));
    step(app.press_key("escape"));
    step(app.wait_for_gone(
        "id:app-ui >> id:menu-panel >> text:Remove from favorites",
        Duration::from_secs(5),
    ));

    // 2. Secondary window Menu routing: independent TSX menu slot on surface 1.
    step(app.press_key("mod+n"));
    step(app.wait_for("id:auxiliary-player-1 >> id:guide-ui"));
    step(app.right_click(&channel_target("id:auxiliary-player-1", 4, false)));
    step(app.wait_for("id:auxiliary-player-1 >> id:menu-panel >> text:Add to favorites"));
    if lab {
        step(app.wait_for(
            "id:auxiliary-player-1 >> id:menu-panel >> id:tsx-menu >> id:menu-scroll-viewport",
        ));
    } else {
        assert!(!app.screen().matches("id:tsx-menu").unwrap());
    }
    step(app.press("id:auxiliary-player-1 >> id:menu-panel >> text:Add to favorites"));
    step(app.wait_for_gone(
        "id:auxiliary-player-1 >> id:menu-panel >> text:Add to favorites",
        Duration::from_secs(5),
    ));
}

/// Per-window typed renderers for Remote Editor and Custom Groups mount
/// simultaneously on main (`surface 0`) and peer (`surface 1`), stay isolated
/// across actions and closes, and reopen cleanly.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_peer_remote_editor_and_custom_groups_isolate_and_reopen() {
    if std::env::var_os("PATINA_LAB_SLOTS").is_none()
        || std::env::var_os("PATINA_MIXED_BUNDLE").is_none()
    {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;

    // Open a secondary desktop window (surface 1).
    step(app.press_key("mod+n"));
    step(app.wait_for("id:auxiliary-player-1 >> id:guide-ui"));

    // 1. Remote Editor: open simultaneously in main and peer windows.
    open_window_rail_item(app, "id:app-ui", "Settings");
    step(app.wait_for("id:tsx-settings >> id:page-remote"));
    step(app.press("id:tsx-settings >> id:page-remote"));
    step(app.wait_for("id:tsx-settings >> id:row-remote.customize"));
    step(app.press("id:tsx-settings >> id:row-remote.customize"));
    step(app.wait_for("id:app-ui >> id:tsx-remote-editor"));

    open_window_rail_item(app, "id:auxiliary-player-1", "Settings");
    step(app.wait_for("id:tsx-peer >> id:page-remote"));
    step(app.press("id:tsx-peer >> id:page-remote"));
    step(app.wait_for("id:tsx-peer >> id:row-remote.customize"));
    step(app.press("id:tsx-peer >> id:row-remote.customize"));
    step(app.wait_for("id:auxiliary-player-1 >> id:tsx-remote-editor"));

    // Both surfaces are mounted simultaneously.
    assert!(
        app.screen()
            .matches("id:app-ui >> id:tsx-remote-editor")
            .unwrap()
    );
    assert!(
        app.screen()
            .matches("id:auxiliary-player-1 >> id:tsx-remote-editor")
            .unwrap()
    );

    // Same-action modal isolation: opening Reset confirmation in peer Remote Editor
    // keeps main Remote Editor uncovered and interactive.
    step(app.press(
        "id:auxiliary-player-1 >> id:tsx-remote-editor >> text:Restore all default bindings",
    ));
    step(app.wait_for("id:auxiliary-player-1 >> id:tsx-remote-editor-confirm"));
    assert!(
        !app.screen()
            .matches("id:app-ui >> id:tsx-remote-editor-confirm")
            .unwrap()
    );
    assert!(
        app.screen()
            .matches("id:app-ui >> id:tsx-remote-editor >> text:Restore all default bindings")
            .unwrap()
    );
    step(app.press("id:auxiliary-player-1 >> id:tsx-remote-editor-confirm-cancel"));
    step(app.wait_for_gone(
        "id:auxiliary-player-1 >> id:tsx-remote-editor-confirm",
        Duration::from_secs(5),
    ));

    // Closing peer Remote Editor leaves main Remote Editor open; reopening peer works cleanly.
    step(app.press("id:auxiliary-player-1 >> id:tsx-remote-editor-close"));
    step(app.wait_for_gone(
        "id:auxiliary-player-1 >> id:tsx-remote-editor",
        Duration::from_secs(5),
    ));
    assert!(
        app.screen()
            .matches("id:app-ui >> id:tsx-remote-editor")
            .unwrap()
    );

    step(app.press("id:tsx-peer >> id:row-remote.customize"));
    step(app.wait_for("id:auxiliary-player-1 >> id:tsx-remote-editor"));
    step(app.press("id:auxiliary-player-1 >> id:tsx-remote-editor-close"));
    step(app.wait_for_gone(
        "id:auxiliary-player-1 >> id:tsx-remote-editor",
        Duration::from_secs(5),
    ));
    step(app.press("id:app-ui >> id:tsx-remote-editor-close"));
    step(app.wait_for_gone("id:app-ui >> id:tsx-remote-editor", Duration::from_secs(5)));

    // 2. Custom Groups: open simultaneously in main and peer windows via Settings -> Playlists -> Manage playlists.
    step(app.press("id:tsx-settings >> id:page-playlists"));
    step(app.wait_for("id:tsx-settings >> text:Manage playlists"));
    step(app.press("id:tsx-settings >> text:Manage playlists"));
    step(app.wait_for("id:app-ui >> id:playlists-list >> id:playlist-row"));
    step(app.press("id:app-ui >> id:playlists-list >> id:playlist-row"));
    step(app.wait_for("id:app-ui >> id:playlist-actions-list >> role:button[Custom groups]"));
    step(app.press("id:app-ui >> id:playlist-actions-list >> role:button[Custom groups]"));
    step(app.wait_for("id:app-ui >> id:tsx-custom-groups"));

    step(app.press("id:tsx-peer >> id:page-playlists"));
    step(app.wait_for("id:tsx-peer >> text:Manage playlists"));
    step(app.press("id:tsx-peer >> text:Manage playlists"));
    step(app.wait_for("id:auxiliary-player-1 >> id:playlists-list >> id:playlist-row"));
    step(app.press("id:auxiliary-player-1 >> id:playlists-list >> id:playlist-row"));
    step(app.wait_for(
        "id:auxiliary-player-1 >> id:playlist-actions-list >> role:button[Custom groups]",
    ));
    step(
        app.press(
            "id:auxiliary-player-1 >> id:playlist-actions-list >> role:button[Custom groups]",
        ),
    );
    step(app.wait_for("id:auxiliary-player-1 >> id:tsx-custom-groups"));

    // Both surfaces are mounted simultaneously.
    assert!(
        app.screen()
            .matches("id:app-ui >> id:tsx-custom-groups")
            .unwrap()
    );
    assert!(
        app.screen()
            .matches("id:auxiliary-player-1 >> id:tsx-custom-groups")
            .unwrap()
    );

    // Same-action modal isolation: opening New group entry sheet in peer Custom Groups
    // leaves main Custom Groups uncovered and interactive.
    step(app.press("id:auxiliary-player-1 >> id:tsx-custom-groups >> role:button[New group]"));
    step(app.wait_for("id:auxiliary-player-1 >> id:custom-groups-editor >> text:Group name"));
    assert!(
        !app.screen()
            .matches("id:app-ui >> id:custom-groups-editor")
            .unwrap()
    );
    assert!(
        app.screen()
            .matches("id:app-ui >> id:tsx-custom-groups >> role:button[New group]")
            .unwrap()
    );
    step(app.press("id:auxiliary-player-1 >> id:custom-groups-editor >> text:Cancel"));
    step(app.wait_for_gone(
        "id:auxiliary-player-1 >> id:custom-groups-editor",
        Duration::from_secs(5),
    ));

    // Closing peer Custom Groups leaves main Custom Groups open; reopening peer works cleanly.
    step(app.press("id:auxiliary-player-1 >> id:custom-groups-close"));
    step(app.wait_for_gone(
        "id:auxiliary-player-1 >> id:tsx-custom-groups",
        Duration::from_secs(5),
    ));
    assert!(
        app.screen()
            .matches("id:app-ui >> id:tsx-custom-groups")
            .unwrap()
    );

    step(
        app.press(
            "id:auxiliary-player-1 >> id:playlist-actions-list >> role:button[Custom groups]",
        ),
    );
    step(app.wait_for("id:auxiliary-player-1 >> id:tsx-custom-groups"));
    step(app.press("id:auxiliary-player-1 >> id:custom-groups-close"));
    step(app.wait_for_gone(
        "id:auxiliary-player-1 >> id:tsx-custom-groups",
        Duration::from_secs(5),
    ));
    step(app.press("id:app-ui >> id:custom-groups-close"));
    step(app.wait_for_gone("id:app-ui >> id:tsx-custom-groups", Duration::from_secs(5)));

    // Surface reuse: close auxiliary-player-1, open auxiliary-player-2 on reused surface 1,
    // and confirm both Remote Editor and Custom Groups mount cleanly.
    step(app.press_window_close("player-window-1"));
    step(app.wait_for_gone("id:auxiliary-player-1", Duration::from_secs(5)));
    step(app.press_key("mod+n"));
    step(app.wait_for("id:auxiliary-player-2 >> id:guide-ui"));

    open_window_rail_item(app, "id:auxiliary-player-2", "Settings");
    step(app.wait_for("id:tsx-peer >> id:page-remote"));
    step(app.press("id:tsx-peer >> id:page-remote"));
    step(app.wait_for("id:tsx-peer >> id:row-remote.customize"));
    step(app.press("id:tsx-peer >> id:row-remote.customize"));
    step(app.wait_for("id:auxiliary-player-2 >> id:tsx-remote-editor"));
    step(app.press("id:auxiliary-player-2 >> id:tsx-remote-editor-close"));
    step(app.wait_for_gone(
        "id:auxiliary-player-2 >> id:tsx-remote-editor",
        Duration::from_secs(5),
    ));

    step(app.press("id:tsx-peer >> id:page-playlists"));
    step(app.wait_for("id:tsx-peer >> text:Manage playlists"));
    step(app.press("id:tsx-peer >> text:Manage playlists"));
    step(app.wait_for("id:auxiliary-player-2 >> id:playlists-list >> id:playlist-row"));
    step(app.press("id:auxiliary-player-2 >> id:playlists-list >> id:playlist-row"));
    step(app.wait_for(
        "id:auxiliary-player-2 >> id:playlist-actions-list >> role:button[Custom groups]",
    ));
    step(
        app.press(
            "id:auxiliary-player-2 >> id:playlist-actions-list >> role:button[Custom groups]",
        ),
    );
    step(app.wait_for("id:auxiliary-player-2 >> id:tsx-custom-groups"));
    step(app.press("id:auxiliary-player-2 >> id:custom-groups-close"));
    step(app.wait_for_gone(
        "id:auxiliary-player-2 >> id:tsx-custom-groups",
        Duration::from_secs(5),
    ));
}

#[cfg(feature = "mixed-pilot")]
fn recording_pair(home: crate::isolated::Home) -> Fixture {
    use iptv_core::recording::{JobId, Status};
    let media = iptv_runtime::recordings::media_directory(&home.data_dir());
    start_with_store(
        home,
        |_| {},
        3,
        2,
        Os::Linux,
        |store| {
            let id = JobId(890);
            assert!(
                store
                    .transition_recording(id, Status::Scheduled, Status::Completed, 18800, "")
                    .unwrap()
            );
            std::fs::create_dir_all(&media).unwrap();
            std::fs::write(media.join("890.ts"), vec![0x47; 18800]).unwrap();
            assert!(
                store
                    .transition_recording(JobId(891), Status::Scheduled, Status::Canceled, 0, "")
                    .unwrap()
            );
        },
    )
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_collection_recording_opens_and_returns_to_the_same_list() {
    let view = std::env::var("PATINA_TEST_VIEW");
    let Ok(design) = view
        .clone()
        .or_else(|_| std::env::var("PATINA_TEST_COLLECTION"))
    else {
        return;
    };
    let Some(home) = isolated!() else { return };
    let mut fixture = recording_pair(home);
    let app = &mut fixture.app;
    let main = "id:app-ui";
    open_window_rail_item(app, main, "Recordings");
    let item = format!("id:{design}-recordings >> label:/^Generated recording 01/");
    step(app.wait_for(&item));
    assert_eq!(app.screen().count("id:recording-job").unwrap(), 0);
    step(app.press(&item));
    step(app.wait_for_gone("id:recordings-screen", Duration::from_secs(10)));
    fixture.seen.wait(
        app,
        "recorded source published",
        Duration::from_secs(10),
        |state| state.has_published_source(0) && state.prop(0, "source")["live"] == false,
    );
    step(app.press(&format!("{main} >> label:Video")));
    step(app.press(&format!("{main} >> id:play-bar-back")));
    if view.is_ok() {
        step(app.wait_for(&format!("id:{design}-recordings-return")));
        assert_eq!(app.screen().count("id:recordings-pilot-header").unwrap(), 0);
    } else {
        step(app.wait_for("id:recording-return-to-player >> text:Generated recording 01"));
    }
    step(app.wait_for(&item));
}

#[cfg(feature = "mixed-pilot")]
fn shelf_exit_from_home(app: &mut Headless, prefix: &str) {
    use nsh_tv::RemoteKey;
    let live = format!("id:{prefix}-nav-focus >> text:Live TV");
    let leave = "id:leave-panel >> text:Close Patina?";
    assert!(!iptv_app::player_has_source(0));
    assert!(!app.screen().matches(&live).unwrap());
    // One physical press delivers both raw phases and one platform Back.
    step(app.remote_tap(RemoteKey::Back));
    step(app.back());
    step(app.wait_for(&live));
    assert!(!app.screen().matches(leave).unwrap());
    step(app.remote_tap(RemoteKey::Back));
    step(app.back());
    // A second press must reach host policy, not Home or Groups again.
    step(app.wait_for(leave));
}

/// Optional API 5 contract for layouts with a Home shelf and guide switch.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_guide_shortcuts_return_to_the_focused_channel() {
    let case = std::env::var("PATINA_TEST_SHELF_CASE").ok();
    let shelf = std::env::var_os("PATINA_TEST_SHELF").is_some();
    if let Some(case) = case.as_deref() {
        assert!(
            matches!(case, "back" | "menu" | "red"),
            "unknown shelf case {case}"
        );
        assert!(shelf && std::env::var_os("PATINA_TEST_HOME").is_some());
    }
    let Ok(prefix) = std::env::var("PATINA_TEST_HOME") else {
        return;
    };
    let Some(home) = isolated!() else { return };
    iptv_app::use_remote_key_phases();
    if shelf {
        iptv_app::confirm_leaving(|| panic!("the journey never confirms exit"));
    }
    let mut fixture = start_with(
        home,
        |settings| {
            if shelf {
                use iptv_settings::{KeyBinding, PressKind, keys};
                settings
                    .set(
                        keys::KEY_OVERRIDES.as_str(),
                        Setting::KeyBindings(vec![KeyBinding::new(
                            Some("guide"),
                            "red",
                            PressKind::Short,
                            "show_menu",
                        )]),
                    )
                    .unwrap();
            }
        },
        3,
        0,
    );
    let app = &mut fixture.app;
    let tunes = iptv_app::tune_requests(0);
    let home_button = format!("id:{prefix}-home-open");
    let guide_button = format!("id:{prefix}-home-guide");
    let search = format!("id:{prefix}-guide >> role:button[Search]");
    let focused = format!("id:{prefix}-home-focus >> text:{}", channel(2));
    step(app.wait_for(&format!("id:{prefix}-guide-0")));
    step(app.wait_for(&guide_button));
    if shelf {
        use nsh_tv::RemoteKey;
        if case.as_deref() == Some("back") {
            shelf_exit_from_home(app, &prefix);
            assert_eq!(iptv_app::tune_requests(0), tunes);
            return;
        }
        let keys: &[RemoteKey] = match case.as_deref() {
            Some("menu") => &[RemoteKey::Menu],
            Some("red") => &[RemoteKey::Red],
            _ => &[RemoteKey::Menu, RemoteKey::Red],
        };
        // Positive control on the same eligible channel before moving Left.
        for &key in keys {
            step(app.remote_tap(key));
            step(app.wait_for("id:menu-panel >> text:Add to favorites"));
            step(app.back());
            menu_closed(app);
            step(app.wait_for_gone(
                "id:menu-panel >> text:Add to favorites",
                Duration::from_secs(5),
            ));
        }
        step(app.remote_tap(RemoteKey::Left));
        step(app.wait_for(&format!("id:{prefix}-nav-focus >> text:Live TV")));
        for &key in keys {
            step(app.remote_tap(key));
            app.settle();
            let menu = app.screen().view_style("id:menu-panel").unwrap();
            assert!(
                menu.is_none_or(|style| style.effective_opacity == 0.0)
                    && !app
                        .screen()
                        .matches("id:menu-panel >> text:Add to favorites")
                        .unwrap(),
                "{key:?} on Live TV opened the background channel menu"
            );
        }
        // OK must still activate the shortcut, even if menu animation has not started.
        step(app.remote_tap(RemoteKey::Ok));
        step(app.wait_for(&home_button));
        if case.is_some() {
            assert_eq!(iptv_app::tune_requests(0), tunes);
            return;
        }
        step(app.remote_tap(RemoteKey::Back));
        // The remote sends raw phases before the platform invokes Back.
        step(app.back());
        step(app.wait_for(&guide_button));
        step(app.remote_tap(RemoteKey::Right));
        step(app.wait_for(&focused));
    } else {
        step(app.remote_tap(nsh_tv::RemoteKey::Down));
        step(app.wait_for(&focused));
        step(app.run_for(SWITCH_DELAY));
        assert_eq!(
            iptv_app::tune_requests(0),
            tunes,
            "browsing must stay silent"
        );
    }
    step(app.hover(&search));
    step(app.press(&search));
    step(app.wait_for("id:app-ui >> id:search-field"));
    step(app.remote_tap(nsh_tv::RemoteKey::Back));
    step(app.back_until("guide shortcut closes Search", 2, |screen| {
        screen.matches("id:app-ui >> id:search-screen") == Ok(false)
    }));
    step(app.wait_for(&focused));
    step(app.press(&guide_button));
    step(app.wait_for(&home_button));
    if std::env::var_os("PATINA_TEST_SHELF").is_none() {
        step(app.remote_tap(nsh_tv::RemoteKey::Back));
        step(app.back());
        step(app.wait_for(&guide_button));
        step(app.wait_for(&focused));
        step(app.press(&guide_button));
        step(app.wait_for(&home_button));
    }
    step(app.press(&home_button));
    step(app.wait_for_gone(&home_button, Duration::from_secs(5)));
    step(app.wait_for(&focused));
    // A Home with channels may leave this button to Settings.
    let add = format!("id:{prefix}-add-playlist");
    if shelf && app.screen().matches(&add) == Ok(true) {
        step(app.press(&add));
        step(app.wait_for("id:wizard-form >> id:wizard-source-type"));
        step(app.back_until("cancel add playlist", 2, |screen| {
            screen.matches("id:wizard-form") == Ok(false)
        }));
        step(app.wait_for(&focused));
    }
    step(app.press(&format!("id:{prefix}-home-favorites")));
    step(app.wait_for(&format!(
        "id:{prefix}-guide >> text:/No favorite channels yet/"
    )));
    step(app.press(&format!("id:{prefix}-schedule-all")));
    step(app.wait_for(&guide_button));
    if shelf {
        step(app.wait_for(&format!("id:{prefix}-guide-0")));
        shelf_exit_from_home(app, &prefix);
    }
    assert_eq!(iptv_app::tune_requests(0), tunes);
}

/// A backdrop guide that asks for the preview corner keeps the one video view
/// inside it on its timeline. Its Home shows no picture and covers the same
/// view, which neither moves nor reopens. Full screen restores the plane.
/// The timeline moves by wheel and by keys, and neither tunes.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_corner_preview_fits_the_picture_and_scrolls_without_tuning() {
    if std::env::var_os("PATINA_TEST_CORNER").is_none() {
        return;
    }
    let prefix = std::env::var("PATINA_TEST_HOME").expect("home fixture prefix");
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    let row = format!("id:{prefix}-guide-0");
    // A row pressed before the stored guide is adopted belongs to a frame
    // that the adoption retires.
    step(
        app.wait_outside("stored guide adopted", Duration::from_secs(20), || {
            iptv_app::startup::marked("guide window shown")
        }),
    );
    click(app, &row);
    step(app.run_for(SWITCH_DELAY));
    fixture.seen.wait(
        app,
        "selected channel plays",
        Duration::from_secs(5),
        |seen| iptv_app::player_has_source(0) && main_stream(seen).ends_with("/1.m3u8"),
    );
    let bounds = |app: &Headless, selector: &str| {
        app.screen()
            .layout(selector)
            .unwrap()
            .unwrap_or_else(|| panic!("{selector} has no layout"))
            .bounds
    };
    let window = bounds(app, "id:app-ui");
    assert!(video_full_screen(app));
    let full = bounds(app, "id:video-player");
    assert_eq!(full, window, "full screen uses the whole window");
    let opens = iptv_app::player_opens(0);
    let tunes = iptv_app::tune_requests(0);

    let small = |app: &Headless| {
        let video = bounds(app, "id:video-player");
        assert!(
            video.size.width.0 < window.size.width.0 * 0.5
                && video.size.height.0 < window.size.height.0 * 0.5,
            "the picture stays in its corner: {video:?}"
        );
        assert!(video.origin.x.0 < 24.0 && video.origin.y.0 < 24.0);
        let ratio = video.size.width.0 / video.size.height.0;
        assert!((ratio - 16.0 / 9.0).abs() < 0.03, "aspect {ratio}");
    };
    let framed = |app: &Headless| {
        small(app);
        let video = bounds(app, "id:video-player");
        let slot = bounds(app, &format!("id:{prefix}-picture"));
        assert!((slot.origin.x.0 - video.origin.x.0).abs() < 1.0);
        assert!((slot.origin.y.0 - video.origin.y.0).abs() < 1.0);
        assert!((slot.size.width.0 - video.size.width.0).abs() < 1.0);
        assert!((slot.size.height.0 - video.size.height.0).abs() < 1.0);
    };
    step(app.back());
    let timeline = format!("id:{prefix}-home-guide");
    step(app.wait_for(&timeline));
    small(app);
    let picture = format!("id:{prefix}-picture");
    assert_eq!(
        app.screen().count(&picture).unwrap(),
        0,
        "a picture on Home"
    );
    click(app, &timeline);
    step(app.wait_for(&format!("id:{prefix}-ruler")));
    framed(app);

    // Keys move the focus, and so does the wheel, unless the rows are a list
    // that scrolls by itself. Neither may start another channel.
    let rows = format!("id:{prefix}-guide-0");
    let own_scroll = std::env::var_os("PATINA_TEST_LIST").is_some();
    step(app.wheel(&rows, Point::new(px(0.0), px(28.0))));
    let first = usize::from(!own_scroll);
    let focus = |row: usize| format!("id:{prefix}-guide-{row} >> id:{prefix}-guide-focus");
    app.settle();
    step(app.wait_for(&focus(first)));
    step(app.press_key("down"));
    step(app.wait_for(&focus(first + 1)));
    step(app.run_for(SWITCH_DELAY));
    framed(app);
    assert_eq!(iptv_app::tune_requests(0), tunes);
    assert_eq!(iptv_app::player_opens(0), opens);

    // The visible Back and the Back key reach the same page.
    step(app.press(&format!("id:{prefix}-home-open")));
    step(app.wait_for(&timeline));
    click(app, &timeline);
    step(app.wait_for(&format!("id:{prefix}-home-open")));
    step(app.press_key("escape"));
    step(app.wait_for(&timeline));

    // Leaving for the player restores the whole plane on the same surface.
    step(app.press(&format!("id:{prefix}-guide-preview")));
    app.settle();
    assert!(video_full_screen(app));
    assert_eq!(bounds(app, "id:video-player"), window);
    assert_eq!(iptv_app::player_opens(0), opens);
    assert_eq!(iptv_app::tune_requests(0), tunes);
}

/// A guide whose rows are a list scrolls through every channel. The focus and
/// the player stay, a press plays the channel under it, and a key brings the
/// focus back in sight.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_list_guide_scrolls_every_channel_and_plays_the_one_pressed() {
    if std::env::var_os("PATINA_TEST_LIST").is_none() {
        return;
    }
    let prefix = std::env::var("PATINA_TEST_HOME").expect("home fixture prefix");
    let Some(home) = isolated!() else { return };
    // More than Patina sends at once, so the rows must arrive with the scroll.
    let long = |store: &mut iptv_store_sqlite::Store| {
        let mut m3u = String::from("#EXTM3U\n");
        for i in 1..=120 {
            m3u.push_str(&format!(
                "#EXTINF:-1 group-title=\"Generated news\",{}\nhttp://stream.example.test/{i}.m3u8\n",
                channel(i)
            ));
        }
        let parsed = iptv_providers::m3u::parse_m3u(&m3u);
        let source = store.active_source().unwrap().unwrap();
        store
            .replace_catalog(source, &parsed.groups, &parsed.channels.items, &[], &[])
            .unwrap();
    };
    let mut fixture = start_with_store(home, |_| {}, 3, 0, Os::Linux, long);
    let app = &mut fixture.app;
    step(
        app.wait_outside("stored guide adopted", Duration::from_secs(20), || {
            iptv_app::startup::marked("guide window shown")
        }),
    );
    let timeline = format!("id:{prefix}-home-guide");
    step(app.wait_for(&timeline));
    click(app, &timeline);
    let rows = format!("id:{prefix}-rows");
    let row = |n: usize| format!("id:{prefix}-guide-{n}");
    step(app.wait_for(&row(0)));
    // A table has the channel in a cell of its own, beside its programmes.
    let cells = app
        .screen()
        .matches(&format!("id:{prefix}-station-0"))
        .unwrap();
    let station = |n: usize| {
        if cells {
            format!("id:{prefix}-station-{n}")
        } else {
            row(n)
        }
    };
    let named = |n: usize| format!("{} >> text:{}", station(n), channel(n + 1));
    step(app.wait_for(&named(0)));
    let tunes = iptv_app::tune_requests(0);
    let page = |app: &Headless| app.screen().layout(&rows).unwrap().unwrap().bounds;
    let shown = |app: &Headless| {
        let page = page(app);
        (0..120)
            .filter(|&n| {
                app.screen()
                    .layout(&row(n))
                    .ok()
                    .flatten()
                    .is_some_and(|l| {
                        // Whole rows: a name at the edge of a cut one is out of sight.
                        let (top, high) = (l.bounds.origin.y.0, l.bounds.size.height.0);
                        !l.hidden
                            && top >= page.origin.y.0 - 1.0
                            && top + high <= page.origin.y.0 + page.size.height.0 + 1.0
                    })
            })
            .collect::<Vec<_>>()
    };
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..60 {
        let here = shown(app);
        for &n in &here {
            step(app.wait_for(&named(n)));
        }
        seen.extend(here);
        if seen.contains(&119) {
            break;
        }
        step(app.wheel(&rows, Point::new(px(0.0), px(300.0))));
        app.settle();
    }
    assert_eq!(seen.len(), 120, "channels never shown: {seen:?}");
    assert_eq!(iptv_app::tune_requests(0), tunes, "scrolling tuned");
    step(app.press_key("down"));
    step(app.wait_for(&format!("{} >> id:{prefix}-guide-focus", row(1))));
    assert!(shown(app).contains(&1), "a key left the focus out of sight");
    for _ in 0..8 {
        step(app.wheel(&rows, Point::new(px(0.0), px(300.0))));
        app.settle();
    }
    let here = shown(app);
    let pick = here[here.len() / 2];
    step(app.wait_for(&named(pick)));
    click(
        app,
        &format!(
            "{} >> role:button[/^{}(,|$)/]",
            row(pick),
            channel(pick + 1)
        ),
    );
    step(app.run_for(SWITCH_DELAY));
    let stream = format!("/{}.m3u8", pick + 1);
    fixture.seen.wait(
        app,
        "the pressed channel plays",
        Duration::from_secs(5),
        |seen| iptv_app::player_has_source(0) && main_stream(seen).ends_with(&stream),
    );
}

/// A design that scrolls its own posters reaches every title, loads the rest on
/// the way and opens the one pressed.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_poster_grid_scrolls_every_title_and_opens_the_one_pressed() {
    if std::env::var_os("PATINA_TEST_POSTERS").is_none() {
        return;
    }
    let prefix = std::env::var("PATINA_TEST_HOME").expect("home fixture prefix");
    let Some(home) = isolated!() else { return };
    const TITLES: usize = 260;
    let many = |store: &mut iptv_store_sqlite::Store| {
        let films: Vec<String> = (1..=TITLES)
            .map(|i| format!(r#"{{"stream_id": {i}, "name": "Generated film {i:03}", "container_extension": "mp4"}}"#))
            .collect();
        let films = iptv_providers::xtream::parse_vod_streams(&HttpResponse::ok(format!(
            "[{}]",
            films.join(",")
        )))
        .unwrap();
        let channels = iptv_providers::m3u::parse_m3u(&format!(
            "#EXTM3U\n#EXTINF:-1 group-title=\"Generated news\",{}\nhttp://stream.example.test/1.m3u8\n",
            channel(1)
        ));
        let source = store.active_source().unwrap().unwrap();
        store
            .replace_catalog(
                source,
                &channels.groups,
                &channels.channels.items,
                &films.items,
                &[],
            )
            .unwrap();
    };
    let mut fixture = start_with_store(home, |_| {}, 3, 0, Os::Linux, many);
    let app = &mut fixture.app;
    step(
        app.wait_outside("stored guide adopted", Duration::from_secs(20), || {
            iptv_app::startup::marked("guide window shown")
        }),
    );
    step(app.wait_for("role:button[Movies]"));
    click(app, "role:button[Movies]");
    let wall = format!("id:{prefix}-posters");
    let title = |n: usize| format!("id:{prefix}-title-{n}");
    step(app.wait_for(&title(0)));
    let page = app.screen().layout(&wall).unwrap().unwrap().bounds;
    let shown = |app: &Headless, from: usize| {
        (from..(from + 60).min(TITLES))
            .filter(|&n| {
                let at = app.screen().layout(&title(n)).ok().flatten();
                at.is_some_and(|l| {
                    let y = l.bounds.origin.y.0 + l.bounds.size.height.0 / 2.0;
                    !l.hidden && y > page.origin.y.0 && y < page.origin.y.0 + page.size.height.0
                })
            })
            .collect::<Vec<_>>()
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut from = 0;
    for _ in 0..90 {
        let here = shown(app, from);
        from = *here.first().expect("a screen without titles");
        seen.extend(here);
        if seen.contains(&(TITLES - 1)) {
            break;
        }
        step(app.wheel(&wall, Point::new(px(0.0), px(280.0))));
        app.settle();
    }
    assert_eq!(seen.len(), TITLES, "titles never shown: {seen:?}");
    let pick = shown(app, from)[1];
    // Sorted by name, so its place gives the title.
    let label = format!("Generated film {:03}", pick + 1);
    click(app, &title(pick));
    step(app.wait_for(&format!("id:{prefix}-movies-detail >> text:{label}")));
}

/// A design with its own group list, menu and reorder page keeps every command
/// that Patina's have: keys, a group's options, dragging, saving and Back.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_popups_choose_a_group_and_change_the_channel_order() {
    if std::env::var_os("PATINA_TEST_POPUPS").is_none() {
        return;
    }
    let prefix = std::env::var("PATINA_TEST_HOME").expect("home fixture prefix");
    let Some(home) = isolated!() else { return };
    let two = |store: &mut iptv_store_sqlite::Store| {
        let mut m3u = String::from("#EXTM3U\n");
        for i in 1..=12 {
            let group = if i <= 6 {
                "Generated news"
            } else {
                "Generated films"
            };
            m3u.push_str(&format!(
                "#EXTINF:-1 group-title=\"{group}\",{}\nhttp://stream.example.test/{i}.m3u8\n",
                channel(i)
            ));
        }
        let parsed = iptv_providers::m3u::parse_m3u(&m3u);
        let source = store.active_source().unwrap().unwrap();
        store
            .replace_catalog(source, &parsed.groups, &parsed.channels.items, &[], &[])
            .unwrap();
    };
    let mut fixture = start_with_store(home, |_| {}, 3, 0, Os::Linux, two);
    let app = &mut fixture.app;
    step(
        app.wait_outside("stored guide adopted", Duration::from_secs(20), || {
            iptv_app::startup::marked("guide window shown")
        }),
    );
    let timeline = format!("id:{prefix}-home-guide");
    step(app.wait_for(&timeline));
    click(app, &timeline);
    let open = format!("id:{prefix}-guide-groups");
    let list = format!("id:{prefix}-groups");
    let menu = format!("id:{prefix}-menu");
    let gone = Duration::from_secs(3);
    let first = |n: usize| format!("id:{prefix}-guide-0 >> text:{}", channel(n));
    step(app.wait_for(&open));
    let opens = iptv_app::player_opens(0);

    // Every frame gives the design new commands. A viewer's pointer comes to
    // rest long after the one that its movement or the last key caused.
    let point = |app: &mut Headless, target: &str| {
        step(app.wait_for(target));
        step(app.hover(target));
        step(app.run_for(Duration::from_millis(300)));
    };
    let films = format!("{list} >> role:button[Generated films]");
    let order = format!("{menu} >> text:Reorder channel");

    // The design's list opens in place of Patina's column, and Back closes it.
    click(app, &open);
    step(app.wait_for(&films));
    let native = "id:guide-groups >> text:Generated films";
    assert!(!app.screen().matches(native).unwrap());
    step(app.back());
    step(app.wait_for_gone(&list, gone));
    // A press chooses a group, and the list closes over its channels.
    click(app, &open);
    click(app, &films);
    step(app.wait_for_gone(&list, gone));
    step(app.wait_for(&first(7)));
    // So do the keys: Left opens the list, and Up is the group before it.
    step(app.press_key("left"));
    step(app.wait_for(&films));
    step(app.press_key("up"));
    step(app.press_key("enter"));
    step(app.wait_for_gone(&list, gone));
    step(app.wait_for(&first(1)));
    // A press beside the list only closes it.
    point(app, &open);
    step(app.press(&open));
    step(app.wait_for(&films));
    let beside = format!("id:{prefix}-groups-away");
    step(app.press_at(&beside, Point::new(px(1200.0), px(650.0))));
    step(app.wait_for_gone(&list, gone));
    assert_eq!(iptv_app::player_opens(0), opens, "choosing a group tuned");

    // A group's own options open in the design's menu.
    point(app, &open);
    step(app.press(&open));
    step(app.wait_for(&films));
    step(app.right_click(&films));
    step(app.wait_for(&order));
    step(app.back());
    step(app.wait_for_gone(&menu, gone));
    if app.screen().matches(&list).unwrap() {
        step(app.back());
        step(app.wait_for_gone(&list, gone));
    }

    // From a channel's menu the order changes on a page of its own. Cancel
    // keeps the old order and Save the new one.
    for (leave, now) in [("Cancel", 1), ("Save", 2)] {
        let row = format!("id:{prefix}-guide-0 >> role:button[/^{}(,|$)/]", channel(1));
        point(app, &row);
        step(app.right_click(&row));
        step(app.wait_for(&order));
        step(app.press(&order));
        step(app.wait_for(&format!(
            "id:organization-page >> id:organization-row-0 >> text:{}",
            channel(1)
        )));
        step(app.drag("id:reorder-handle-1", Point::new(px(0.0), px(-55.0))));
        step(app.wait_for(&format!("id:organization-row-0 >> text:{}", channel(2))));
        step(app.press(&format!("id:organization-screen >> text:{leave}")));
        if leave == "Cancel" {
            step(app.wait_for("text:Save the new order?"));
            step(app.press("text:Discard changes"));
        }
        step(app.wait_for_gone("id:organization-screen", Duration::from_secs(5)));
        step(app.wait_for(&first(now)));
    }
    assert_eq!(iptv_app::player_opens(0), opens, "changing the order tuned");
}

/// A design that draws the whole library has no category pane or rail to step
/// through: one Back leaves, as its own Back button does. Search closes first.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_full_library_back_matches_its_back_button() {
    if std::env::var_os("PATINA_TEST_CORNER").is_none() {
        return;
    }
    let prefix = std::env::var("PATINA_TEST_HOME").expect("home fixture prefix");
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    step(app.wait_for(&format!("id:{prefix}-guide-0")));
    for (label, id) in [("Movies", "movies"), ("Shows", "shows")] {
        let close = format!("id:{prefix}-{id}-close");
        for escape in [false, true] {
            open_window_rail_item(app, "id:app-ui", label);
            step(app.wait_for(&close));
            if escape {
                step(app.press_key("escape"));
            } else {
                step(app.press(&close));
            }
            step(app.wait_for_gone("id:vod-screen", Duration::from_secs(3)));
            step(app.wait_for(&format!("id:{prefix}-guide-0")));
        }
    }
}

/// Back on a design with its own destinations ends at the player or at
/// Patina's exit question, and never opens the native panel over the page.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_shelf_back_never_opens_the_native_rail() {
    if std::env::var_os("PATINA_TEST_CORNER").is_none() {
        return;
    }
    let prefix = std::env::var("PATINA_TEST_HOME").expect("home fixture prefix");
    let Some(home) = isolated!() else { return };
    iptv_app::confirm_leaving(|| panic!("the journey never confirms exit"));
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    step(app.wait_for(&format!("id:{prefix}-guide-0")));
    let leave = "id:leave-panel >> text:Close Patina?";
    for press in 0..3 {
        step(app.press_key("escape"));
        app.settle();
        assert!(
            !app.screen().matches("id:press-close").unwrap()
                && bounds_width(app, "id:navigation-rail") < 1.0,
            "Back {press} opened the native panel"
        );
        if app.screen().matches(leave).unwrap() {
            return;
        }
    }
    panic!("Back never reached the exit question");
}

/// Every design that has its own Home keeps one contract. Whatever section is
/// open, and from Home or from TV Guide, Back closes it onto the design, more
/// presses end at that Home, and none lays Patina's panel over the page.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_back_ends_at_the_designs_home_from_every_section() {
    fn here() {}
    back_journey(std::any::type_name_of_val(&here), None);
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_back_gesture_ends_at_the_designs_home_on_a_phone() {
    fn here() {}
    let shape = (Idiom::Phone, 390.0, 844.0);
    back_journey(std::any::type_name_of_val(&here), Some(shape));
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_back_gesture_ends_at_the_designs_home_on_a_tablet() {
    fn here() {}
    let shape = (Idiom::Pad, 1280.0, 800.0);
    back_journey(std::any::type_name_of_val(&here), Some(shape));
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_back_button_ends_at_the_designs_home_on_a_tv() {
    fn here() {}
    let shape = (Idiom::Tv, 960.0, 540.0);
    back_journey(std::any::type_name_of_val(&here), Some(shape));
}

/// `shape` is a device with the platform's own Back. At Home it is handed back
/// to the platform. Without one, a desktop's Escape.
#[cfg(feature = "mixed-pilot")]
fn back_journey(name: &str, shape: Option<(Idiom, f32, f32)>) {
    let Ok(prefix) = std::env::var("PATINA_TEST_HOME") else {
        return;
    };
    let layout = [("PATINA_SPORTS_MATCHDAY", "1")];
    let Some(home) = crate::isolated::run_with_env(name, &layout) else {
        return;
    };
    let mut fixture = start_with(
        home,
        |settings| {
            let sports = iptv_settings::keys::SPORTS_ENABLED.as_str();
            settings.set(sports, Setting::Bool(true)).unwrap();
        },
        3,
        0,
    );
    let app = &mut fixture.app;
    if let Some((idiom, width, height)) = shape {
        step(app.set_environment("the device", |env| {
            env.idiom = idiom;
            env.os = Os::Android;
        }));
        step(app.set_viewport(Size::new(px(width), px(height))));
    }
    let home_page = format!("id:app-ui >> id:{prefix}-home-guide");
    let guide_page = format!("id:app-ui >> id:{prefix}-home-open");
    let shows = |app: &Headless, selector: &str| app.screen().matches(selector).unwrap();
    let back = |app: &mut Headless, place: &str| {
        if shape.is_none() {
            step(app.press_key("escape"));
        } else if app.back().is_err() {
            assert!(shows(app, &home_page), "Back left from {place}, not Home");
        }
        app.settle();
        let panel = bounds_width(app, "id:navigation-rail") + bounds_width(app, "id:guide-groups");
        assert!(panel < 1.0, "Back opened Patina's panel: {place}");
    };
    step(app.wait_for(&home_page));
    for from_guide in [false, true] {
        for (section, screen) in [
            ("Search", "id:search-screen"),
            ("Movies", "id:vod-screen"),
            ("Shows", "id:vod-screen"),
            ("Recordings", "id:recordings-screen"),
            ("Settings", "id:settings-screen"),
            ("Sports hub", "id:sports-screen"),
        ] {
            let place = format!("{section}, from TV Guide: {from_guide}");
            if from_guide {
                step(app.press(&home_page));
                step(app.wait_for(&guide_page));
            }
            let entry = format!("id:{prefix}-guide >> label:{section}");
            if from_guide && !shows(app, &entry) {
                // A narrow TV Guide offers its sections on Home.
                back(app, &place);
                step(app.wait_for(&home_page));
            }
            if shape.is_none() {
                click(app, &entry);
            } else {
                step(app.press(&entry));
            }
            let screen = format!("id:app-ui >> {screen}");
            step(app.wait_for(&screen));
            for _ in 0..3 {
                if shows(app, &screen) {
                    back(app, &place);
                }
            }
            assert!(!shows(app, &screen), "Back never closed {place}");
            for _ in 0..3 {
                back(app, &place);
            }
            assert!(
                shows(app, &home_page),
                "Back did not end at Home: {place}; {:?}",
                app.screen().texts()
            );
        }
    }
    if shape.is_some_and(|(idiom, ..)| idiom != Idiom::Tv) {
        return; // No arrow keys to open a drawer with.
    }
    // A drawer is one level of its own, over the same page.
    step(app.press(&home_page));
    step(app.wait_for(&guide_page));
    step(app.press_key("left"));
    step(
        app.wait_until("the groups open", Duration::from_secs(5), |screen| {
            // Patina's column, or the design's own list.
            screen.matches("id:group-browser").unwrap()
                || screen
                    .layout("id:guide-groups")
                    .ok()
                    .flatten()
                    .is_some_and(|groups| groups.bounds.size.width.0 > 1.0)
        }),
    );
    back(app, "Groups");
    assert!(!shows(app, "id:group-browser"));
    assert!(shows(app, &guide_page));
    back(app, "TV Guide");
    assert!(shows(app, &home_page));
}

/// A design that draws the sections itself never gets Patina's panel over it,
/// whichever keys are pressed and however often. A remote still reaches them.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_no_key_opens_the_panel_over_a_design_with_its_own_sections() {
    let Ok(prefix) = std::env::var("PATINA_TEST_HOME") else {
        return;
    };
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    let home_page = format!("id:app-ui >> id:{prefix}-home-guide");
    let guide_page = format!("id:app-ui >> id:{prefix}-home-open");
    step(app.wait_for(&home_page));
    for from_guide in [false, true] {
        for keys in [
            ["left"; 8].as_slice(),
            &["g", "left", "left", "left", "left"],
            &["left", "left", "left", "up", "up", "left", "left"],
            &["left", "left", "left", "down", "left", "escape", "left"],
        ] {
            if from_guide && app.screen().matches(&home_page).unwrap() {
                step(app.press(&home_page));
                step(app.wait_for(&guide_page));
            }
            for (n, key) in keys.iter().enumerate() {
                step(app.press_key(key));
                app.settle();
                assert!(
                    bounds_width(app, "id:navigation-rail") < 1.0,
                    "Patina's panel opened: {keys:?} at {n}, from TV Guide: {from_guide}"
                );
            }
            for _ in 0..4 {
                step(app.press_key("escape"));
                app.settle();
            }
            step(app.wait_for(&home_page));
        }
    }
    if std::env::var_os("PATINA_TEST_TOP_NAV").is_none() {
        return;
    }
    // Left goes to the earliest programme, the groups and the menu, and stops at
    // its first section. OK opens that.
    step(app.press(&home_page));
    step(app.wait_for(&guide_page));
    for _ in 0..12 {
        step(app.press_key("left"));
        app.settle();
    }
    step(app.press_key("enter"));
    step(app.wait_for("id:app-ui >> id:search-screen"));
}

/// Up opens the menu of a design's Home from any card, not only the first. Right
/// returns to the same card, and Back does too.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_up_opens_the_menu_of_the_designs_home() {
    if std::env::var_os("PATINA_TEST_SHELF").is_none() {
        return;
    }
    let prefix = std::env::var("PATINA_TEST_HOME").expect("home fixture prefix");
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    let menu = format!("id:{prefix}-nav-focus");
    let card = format!("id:{prefix}-home-focus >> text:{}", channel(4));
    step(app.wait_for(&format!("id:{prefix}-guide-0")));
    for _ in 0..3 {
        step(app.press_key("right"));
    }
    step(app.wait_for(&card));
    for leave in ["right", "escape"] {
        assert_eq!(app.screen().count(&menu).unwrap(), 0);
        step(app.press_key("up"));
        step(app.wait_for(&format!("{menu} >> text:Live TV")));
        step(app.press_key(leave));
        step(app.wait_for_gone(&menu, Duration::from_secs(3)));
        step(app.wait_for(&card));
    }
}

/// A Home with its sections across the top and its channels in a strip: Left
/// and Right move along either one, Up goes to the sections, and Down or Back
/// returns to the same channel. Nothing tunes.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_top_menu_and_strip_follow_left_and_right() {
    if std::env::var_os("PATINA_TEST_TOP_MENU").is_none() {
        return;
    }
    let prefix = std::env::var("PATINA_TEST_HOME").expect("home fixture prefix");
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    let tunes = iptv_app::tune_requests(0);
    let chosen = |i| format!("id:{prefix}-home-focus >> text:{}", channel(i));
    let home_button = format!("id:{prefix}-home-open");
    let items = format!("id:{prefix}-top-navigation");
    // The sections that show the keys' place, by their position.
    let lit = |app: &Headless| -> Vec<usize> {
        (0..12)
            .filter(|i| {
                let item = format!("id:{prefix}-nav-{i}");
                app.screen()
                    .view_style(&item)
                    .is_ok_and(|v| v.and_then(|v| v.background_color) == Some(0x68EFCBFF))
            })
            .collect()
    };
    step(app.wait_for(&format!("id:{prefix}-guide-0")));
    step(app.wait_for(&chosen(1)));
    for (key, at) in [("right", 2), ("right", 3), ("right", 4), ("left", 3)] {
        step(app.press_key(key));
        step(app.wait_for(&chosen(at)));
    }
    assert!(lit(app).is_empty());
    for leave in ["down", "escape"] {
        step(app.press_key("up"));
        app.settle();
        let live = lit(app);
        assert_eq!(live.len(), 1, "Up marks one section");
        let live = live[0];
        assert!(live > 0, "Search stands before Live TV");
        step(app.press_key("right"));
        app.settle();
        assert_eq!(lit(app), [live + 1]);
        for at in (0..=live).rev() {
            step(app.press_key("left"));
            app.settle();
            assert_eq!(lit(app), [at]);
        }
        // The first section is the end of the row.
        for key in ["left", "up"] {
            step(app.press_key(key));
            app.settle();
            assert_eq!(lit(app), [0]);
        }
        step(app.press_key(leave));
        app.settle();
        assert!(lit(app).is_empty(), "{leave} leaves the sections");
        step(app.wait_for(&chosen(3)));
    }
    // OK on Live TV opens TV Guide, on the same channel.
    step(app.press_key("up"));
    app.settle();
    step(app.wait_for(&items));
    step(app.press_key("enter"));
    step(app.wait_for(&home_button));
    // There Up and Down move along the channels, and Left and Right in time.
    let guide = format!("id:{prefix}-guide");
    // The half hours along the top, whatever the time is now.
    let hours = |app: &Headless| -> Vec<String> {
        let clock = |t: &&str| {
            t.len() == 5
                && t.as_bytes()[2] == b':'
                && t.bytes().filter(u8::is_ascii_digit).count() == 4
        };
        let screen = app.screen();
        screen
            .texts()
            .into_iter()
            .filter(clock)
            .map(str::to_owned)
            .collect()
    };
    // The chosen channel is named above the rows as well as in its own.
    let named = |app: &Headless, i| {
        let name = format!("{guide} >> text:{}", channel(i));
        app.screen().count(&name).unwrap()
    };
    step(app.wait_for(&guide));
    step(app.press_key("down"));
    app.settle();
    let before = hours(app);
    assert!(before.len() >= 2, "{before:?}");
    assert_eq!((named(app, 3), named(app, 4)), (1, 2));
    for _ in 0..4 {
        step(app.press_key("right"));
    }
    app.settle();
    assert_ne!(hours(app), before, "Right moves TV Guide in time");
    assert_eq!((named(app, 3), named(app, 4)), (1, 2));
    click(app, &home_button);
    step(app.wait_for(&chosen(4)));
    assert_eq!(iptv_app::tune_requests(0), tunes);
}

/// A design that draws the section rail itself never has Patina's panel laid
/// over it. The remote walks its rail on Live TV and in the Sports hub, and
/// Back leaves the rail for the page.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_section_rail_takes_the_place_of_the_native_panel() {
    if std::env::var_os("PATINA_TEST_SECTION_RAIL").is_none() {
        return;
    }
    let prefix = std::env::var("PATINA_TEST_HOME").expect("home fixture prefix");
    // The Sports layout of the shipped desktop build.
    fn here() {}
    let name = std::any::type_name_of_val(&here);
    let layout = [("PATINA_SPORTS_MATCHDAY", "1")];
    let Some(home) = crate::isolated::run_with_env(name, &layout) else {
        return;
    };
    let mut fixture = start_with(
        home,
        |settings| {
            let sports = iptv_settings::keys::SPORTS_ENABLED.as_str();
            settings.set(sports, Setting::Bool(true)).unwrap();
        },
        3,
        0,
    );
    let app = &mut fixture.app;
    let tunes = iptv_app::tune_requests(0);
    let focus = format!("id:{prefix}-rail-focus");
    let home_button = format!("id:{prefix}-home-open");
    step(app.wait_for(&format!("id:{prefix}-guide-0")));
    click(app, &format!("id:{prefix}-home-guide"));
    step(app.wait_for(&home_button));
    assert_eq!(app.screen().count(&focus).unwrap(), 0);

    // Left opens the groups as before. The next Left is the rail in the page.
    let to_rail = |app: &mut Headless| {
        step(app.press_key("left"));
        step(app.wait_for("role:button[Close]"));
        step(app.press_key("left"));
        step(app.wait_for(&focus));
        app.settle();
        assert!(bounds_width(app, "id:navigation-rail") < 1.0);
        assert!(bounds_width(app, "id:guide-groups") < 1.0);
    };
    to_rail(app);
    let place = |app: &Headless| {
        app.screen()
            .layout(&focus)
            .unwrap()
            .unwrap()
            .bounds
            .origin
            .y
            .0
    };
    let first = place(app);
    step(app.press_key("down"));
    app.settle();
    assert!(place(app) > first, "Down moves along the rail");
    step(app.press_key("escape"));
    step(app.wait_for_gone(&focus, Duration::from_secs(3)));
    step(app.wait_for(&home_button));

    // The remote opens a section from it, and Back returns to the page.
    to_rail(app);
    step(app.press_key("enter"));
    step(app.wait_for("id:app-ui >> id:search-field"));
    step(app.back_until("Search closes", 2, |screen| {
        screen.matches("id:app-ui >> id:search-screen") == Ok(false)
    }));
    step(app.wait_for(&home_button));

    // Sports has the same rail: beside its page at rest, unless the design hides
    // it there, and always with the focus.
    let sports = "id:sports-section-rail";
    let back = "id:sports-back";
    to_rail(app);
    step(app.press(&format!("id:{prefix}-guide >> role:tab[Sports hub]")));
    step(app.wait_for("id:sports-spotlight-strip"));
    app.settle();
    let rests = app.screen().count(sports).unwrap() == 1;
    assert_eq!(app.screen().count(back).unwrap(), usize::from(!rests));
    let native = "id:sports-navigation-rail";
    assert_eq!(app.screen().count(native).unwrap(), 0);
    assert_eq!(app.screen().count(&focus).unwrap(), 0);
    step(app.press_key("left"));
    step(app.wait_for("id:matchday-groups"));
    step(app.press_key("left"));
    step(app.wait_for(&focus));
    app.settle();
    assert_eq!(app.screen().count(native).unwrap(), 0);
    assert_eq!(bounds_width(app, sports), 76.0, "the rail stays slim");
    step(app.press_key("escape"));
    step(app.wait_for_gone(&focus, Duration::from_secs(3)));
    if rests {
        step(app.wait_for(sports));
        step(app.press(&format!("{sports} >> role:tab[Live TV]")));
    } else {
        step(app.wait_for_gone(sports, Duration::from_secs(3)));
        step(app.press(back));
    }
    step(app.wait_for(&format!("id:{prefix}-guide")));
    assert_eq!(iptv_app::tune_requests(0), tunes);
}

#[cfg(feature = "mixed-pilot")]
fn bounds_width(app: &Headless, selector: &str) -> f32 {
    app.screen()
        .layout(selector)
        .ok()
        .flatten()
        .filter(|layout| !layout.hidden)
        .map_or(0.0, |layout| layout.bounds.size.width.0)
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_channels_spotlight_returns_without_tuning() {
    if std::env::var("PATINA_TEST_VIEW").as_deref() != Ok("channels") {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    let tunes = iptv_app::tune_requests(0);
    step(app.wait_for("id:channels-current"));
    step(app.press("id:change-page"));
    step(app.wait_for("id:spotlight-current"));
    step(app.press_key("down"));
    step(app.wait_for("id:spotlight-current >> text:/Desk 02/"));
    step(app.back());
    step(app.wait_for("id:channels-current >> text:/Desk 02/"));
    step(app.wait_for_gone("id:spotlight-current", Duration::from_secs(2)));
    assert_eq!(iptv_app::tune_requests(0), tunes);
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_full_guide_routes_pointer_and_keeps_the_player() {
    let Ok(design) = std::env::var("PATINA_TEST_VIEW") else {
        return;
    };
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    let row = if design == "news" {
        "id:trial-select-0".to_owned()
    } else {
        format!("id:{design}-guide-0")
    };
    step(app.wait_for(&row));
    step(app.wait_for("id:guide-full-layer"));
    let opens = iptv_app::player_opens(0);
    let tunes = iptv_app::tune_requests(0);
    if design == "news" {
        // Pressroom plays directly from the visible list and has no Groups button.
        step(
            app.wait_outside("stored guide adopted", Duration::from_secs(20), || {
                iptv_app::startup::marked("guide window shown")
            }),
        );
        if app.screen().matches("id:press-close").unwrap() {
            click(app, "id:press-close");
        }
    } else {
        click(app, &format!("id:{design}-guide-groups"));
        step(app.wait_for("id:guide-groups >> text:Generated news"));
        step(app.press("id:guide-groups >> text:Generated news"));
    }
    step(app.wait_for(&row));
    assert_eq!(iptv_app::tune_requests(0), tunes);
    let button = if design == "news" {
        row.clone()
    } else {
        crate::personalization::first_row_button(app, &design)
    };
    step(app.press(&button));
    // The native guide schedules the same delayed switch as a grid tap.
    step(app.run_for(SWITCH_DELAY));
    fixture.seen.wait(
        app,
        "selected channel plays",
        Duration::from_secs(5),
        |seen| iptv_app::player_has_source(0) && main_stream(seen).ends_with("/1.m3u8"),
    );
    assert_eq!(iptv_app::tune_requests(0), tunes + 1);
    let playing = iptv_app::player_opens(0);
    assert!(playing > opens);
    if std::env::var_os("PATINA_TEST_HOME").is_some() {
        assert!(
            video_full_screen(app),
            "Watch should open the selected stream directly"
        );
    } else if !video_full_screen(app) {
        step(app.press(&format!("id:{design}-guide-preview")));
    }
    assert!(video_full_screen(app));
    let steps = if std::env::var_os("PATINA_TEST_DIRECT_RETURN").is_some() {
        1
    } else {
        3
    };
    step(app.back_until("custom guide returns", steps, |screen| {
        screen.matches(&row) == Ok(true)
    }));
    assert!(!video_full_screen(app));
    assert_eq!(iptv_app::player_opens(0), playing);
    assert_eq!(iptv_app::tune_requests(0), tunes + 1);
    if design == "news" {
        // A full-page guide can hide every other way to get back to Settings.
        for _ in 0..4 {
            step(app.press_key("escape"));
        }
        step(app.wait_for("id:press-close"));
        step(app.press("id:navigation-rail >> role:tab[Settings]"));
        step(app.wait_for("id:settings-content"));
        assert_eq!(iptv_app::player_opens(0), playing);
        assert_eq!(iptv_app::tune_requests(0), tunes + 1);
    }
}

#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_destinations_keep_external_handoff_separate_from_native_tune() {
    if std::env::var_os("PATINA_TEST_DESTINATIONS").is_none() {
        return;
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    let tunes = iptv_app::tune_requests(0);
    let open = |app: &mut Headless, name: &str| {
        let destination = format!("id:destination-{name}");
        step(app.wait_for(&destination));
        step(app.press(&destination));
        step(app.wait_for("id:music-page"));
    };
    if app.screen().matches("id:orbit-guide-open-rail").unwrap() {
        step(app.press("id:orbit-guide-open-rail"));
    }
    // Guide shortcuts cannot act through an extension, even on a repeated
    // opening. Every Back route must leave the rail usable by the next one.
    for back in ["escape", "backspace", "alt+left"] {
        open(app, "songs");
        for key in ["down", "enter", "right", "tab"] {
            step(app.press_key(key));
            assert!(app.screen().matches("id:music-page").unwrap(), "{key}");
        }
        step(app.press_key(back));
        step(app.wait_for_gone("id:music-page", Duration::from_secs(5)));
        step(app.wait_for("id:destination-songs"));
    }
    open(app, "songs");
    step(app.press("id:music-star-0"));
    step(app.press("id:music-filter"));
    step(app.wait_for("id:music-open-0"));
    step(app.press("id:music-open-0"));
    assert_eq!(
        app.screen().opened_urls(),
        ["https://example.invalid/song/123"]
    );
    step(app.back());
    step(app.wait_for_gone("id:music-page", Duration::from_secs(5)));
    open(app, "mixes");
    step(app.press("id:music-open-0"));
    assert_eq!(
        app.screen().opened_urls().last().unwrap(),
        "https://example.invalid/mix/456"
    );
    step(app.press("id:destination-close"));
    step(app.wait_for_gone("id:music-page", Duration::from_secs(5)));
    assert_eq!(iptv_app::tune_requests(0), tunes);
    open(app, "radio");
    step(app.press("id:music-open-0"));
    step(app.run_for(SWITCH_DELAY));
    fixture
        .seen
        .wait(app, "station plays", Duration::from_secs(5), |seen| {
            iptv_app::player_has_source(0) && main_stream(seen).ends_with("/1.m3u8")
        });
    assert_eq!(iptv_app::tune_requests(0), tunes + 1);
}

/// Use the same rail as the keyboard journey, in a separate process because
/// remote phases change input bindings for the lifetime of the engine.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_destination_release_shares_the_ordinary_back_guard() {
    use crate::headless::KeyPhase::{Down, Up};
    use nsh_core::platform::Lifecycle;
    use nsh_tv::RemoteKey::Back;

    if std::env::var_os("PATINA_TEST_DESTINATIONS").is_none() {
        eprintln!("requires the PATINA_TEST_DESTINATIONS music fixture");
        return;
    }
    let Some(home) = isolated!() else { return };
    iptv_app::use_remote_key_phases();
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    const SONGS: &str = "id:destination-songs";
    const PAGE: &str = "id:music-page";
    step(app.wait_for("id:remote-input-root"));
    if app.screen().matches("id:orbit-guide-open-rail").unwrap() {
        step(app.press("id:orbit-guide-open-rail"));
    }
    step(app.wait_for(SONGS));

    // No autoplay, exit prompt or overlay. An unguarded Back at this rail
    // belongs to the platform. Reject unrelated headless errors.
    let leaves = |app: &mut Headless| {
        assert!(app.screen().matches(SONGS).unwrap());
        assert!(!app.screen().matches(PAGE).unwrap());
        let error = app
            .back()
            .expect_err("unguarded Back must leave at the rail");
        assert!(error.contains("nothing to go back from"), "{error}");
    };
    let release = |app: &mut Headless, at| {
        step(app.press(SONGS));
        step(app.wait_for(PAGE));
        step(app.remote_phase_timed(Back, Down, at));
        assert!(app.screen().matches(PAGE).unwrap(), "Back acts on release");
        step(app.remote_phase_timed(Back, Up, at + 40));
        step(app.wait_for_gone(PAGE, Duration::from_secs(2)));
        step(app.wait_for(SONGS));
    };

    leaves(app);
    let start = app.clock().now();
    // A raw release closes the page. Only its platform callback is consumed.
    release(app, 1_000);
    step(app.back());
    leaves(app);

    // Omit that callback. A fresh ordinary press on the exposed rail must
    // disarm the destination guard and delegate its own short Back.
    release(app, 2_000);
    step(app.remote_phase_timed(Back, Down, 2_100));
    step(app.remote_phase_timed(Back, Up, 2_140));
    leaves(app);

    // Independently omit the callback again. No fresh Down can rescue a
    // missing lifecycle reset before this platform-only Back.
    release(app, 3_000);
    step(
        app.set_environment("leave Active with a pending Back", |env| {
            env.lifecycle = Lifecycle::Inactive;
        }),
    );
    step(app.set_environment("return to the rail", |env| {
        env.lifecycle = Lifecycle::Active;
    }));
    leaves(app);
    assert!(
        app.clock().now().saturating_duration_since(start)
            < Duration::from_millis(iptv_nav::BackGuard::TIMEOUT_MS),
        "guard expiry must not help"
    );
    eprintln!("P83 destination, ordinary and lifecycle Back verified");

    // Replace the page while Back is held. Waiting for the first page to
    // disappear prevents its identical test ID from satisfying the next wait.
    step(app.press(SONGS));
    step(app.wait_for(PAGE));
    step(app.remote_phase_timed(Back, Down, 4_000));
    step(app.press("id:destination-close"));
    step(app.wait_for_gone(PAGE, Duration::from_secs(2)));
    step(app.press("id:destination-mixes"));
    step(app.wait_for(PAGE));
    let before_up = app.clock().now();
    step(app.remote_phase_timed(Back, Up, 4_100));
    assert!(app.screen().matches(PAGE).unwrap(), "raw Up closed Mixes");

    // Deliver the platform callback through NSH, including overlay handling.
    // A second, independent gesture should be the one that closes Mixes.
    step(app.back());
    let survived = app.screen().matches(PAGE).unwrap();
    assert!(
        app.clock().now().saturating_duration_since(before_up)
            < Duration::from_millis(iptv_nav::BackGuard::TIMEOUT_MS),
        "the guard must not have timed out"
    );
    assert!(survived, "the previous page's platform Back closed Mixes");
    step(app.wait_for("id:music-open-0"));
    step(app.back());
    step(app.wait_for_gone(PAGE, Duration::from_secs(2)));
    leaves(app);
    eprintln!("F1 replacement survived the stale release");
}

/// A press that began on a destination page belongs to that page until its
/// release: closing the page mid-hold must not hand it to the guide.
#[cfg(feature = "mixed-pilot")]
#[test]
fn a_key_held_as_a_destination_closes_does_nothing_in_the_guide() {
    use crate::headless::KeyPhase::{Down, Repeat, Up};
    use nsh_tv::RemoteKey;

    if std::env::var_os("PATINA_TEST_DESTINATIONS").is_none() {
        eprintln!("requires the PATINA_TEST_DESTINATIONS music fixture");
        return;
    }
    let Some(home) = isolated!() else { return };
    iptv_app::use_remote_key_phases();
    let mut fixture = start_without_recordings(home);
    let app = &mut fixture.app;
    const SONGS: &str = "id:destination-songs";
    const PAGE: &str = "id:music-page";
    step(app.wait_for("id:remote-input-root"));
    if app.screen().matches("id:orbit-guide-open-rail").unwrap() {
        step(app.press("id:orbit-guide-open-rail"));
    }
    step(app.wait_for(SONGS));

    let look = |app: &Headless| app.screen().texts().join("|");
    // The key goes down on the page. Touch closes the page before the release.
    let hold = |app: &mut Headless, key, at| {
        step(app.press(SONGS));
        step(app.wait_for(PAGE));
        step(app.remote_phase_timed(key, Down, at));
        assert!(app.screen().matches(PAGE).unwrap(), "{key:?} left the page");
        step(app.press("id:destination-close"));
        step(app.wait_for_gone(PAGE, Duration::from_secs(2)));
        let exposed = look(app);
        step(app.remote_phase_timed(key, Repeat, at + 400));
        step(app.remote_phase_timed(key, Up, at + 450));
        assert_eq!(look(app), exposed, "a held {key:?} acted on the guide");
    };
    let tap = |app: &mut Headless, at| {
        step(app.remote_phase_timed(RemoteKey::Ok, Down, at));
        step(app.remote_phase_timed(RemoteKey::Ok, Up, at + 40));
    };

    // The rail is on Live TV. OK there enters the channels and closes it.
    let rail = look(app);
    hold(app, RemoteKey::Ok, 1_000);
    // Down has no text of its own: a fresh OK shows which row it left.
    hold(app, RemoteKey::Down, 2_000);
    tap(app, 3_000);
    assert_ne!(look(app), rail, "a fresh OK acts");
    assert!(
        app.screen().matches("text:Desk 01").unwrap(),
        "a held Down moved the rail"
    );
}

/// Private split Lab fixture. A normal view cannot send a forged pilot command.
#[cfg(feature = "mixed-pilot")]
#[test]
fn mixed_catalog_pages_reject_unknown_and_stale_grants_without_moving_guide() {
    if std::env::var("PATINA_TEST_VIEW").as_deref() != Ok("catalog") {
        return;
    }
    assert_eq!(std::env::var("PATINA_SHARE_CATALOG").as_deref(), Ok("1"));
    for key in ["PATINA_MIXED_BUNDLE", "PATINA_TEST_SPORTS_PLUGIN"] {
        assert!(std::env::var_os(key).is_some(), "missing {key}");
    }
    let Some(home) = isolated!() else { return };
    let mut fixture = start_with_store(
        home,
        |_| {},
        3,
        0,
        Os::Linux,
        |store| {
            let source = store.active_source().unwrap().unwrap();
            let mut playlist = String::from("#EXTM3U\n");
            for i in 1..=51 {
                let group = if i == 1 { "News" } else { "Sport" };
                playlist.push_str(&format!(
                    "#EXTINF:-1 group-title=\"{group}\",{}\nhttp://stream.example.test/{i}.m3u8\n",
                    channel(i)
                ));
            }
            let parsed = iptv_providers::m3u::parse_m3u(&playlist);
            store
                .replace_catalog(source, &parsed.groups, &parsed.channels.items, &[], &[])
                .unwrap();
        },
    );
    let app = &mut fixture.app;
    // The full stored schedule replaces the first screen and retires its
    // catalog grants, even when both show the very same group labels.
    step(
        app.wait_outside("stored guide adopted", Duration::from_secs(20), || {
            iptv_app::startup::marked("guide window shown")
        }),
    );
    // The preliminary schedule can already have painted identical groups.
    // Only this post-adoption press lets the mounted view publish its page.
    step(app.wait_for("id:catalog-start"));
    step(app.press("id:catalog-start"));
    let tunes = iptv_app::tune_requests(0);
    let opens = iptv_app::player_opens(0);
    let check = |app: &mut Headless, expected: &str| {
        step(app.wait_for(&format!("id:catalog-page >> text:{expected}")));
        step(app.wait_for("id:catalog-guide-0 >> text:Desk 01 / All channels"));
        assert_eq!(iptv_app::tune_requests(0), tunes);
        assert_eq!(iptv_app::player_opens(0), opens);
    };
    let groups = "News Sport";
    let first = "Sport 24 Desk 02 Desk 25 next";
    let middle = "Sport 24 Desk 26 Desk 49 previous next";
    check(app, groups);
    for (button, page) in [
        ("sport", first),
        ("save-next", middle),
        ("next", "Sport 2 Desk 50 Desk 51 previous"),
        ("previous", middle),
        ("previous", first),
        // Same page and action as the saved next, but a different grant.
        // Each invalid next is followed by back with the original live stamp.
        // If next succeeded, back is stale and the groups cannot appear.
        ("stale", groups),
        ("sport", first),
        ("unknown-mount", groups),
        ("sport", first),
        ("unknown-action", groups),
        ("sport", first),
        ("next", middle),
        ("back", groups),
    ] {
        step(app.press(&format!("id:catalog-{button}")));
        check(app, page);
    }
    step(app.run_for(SWITCH_DELAY));
    check(app, groups);
}
