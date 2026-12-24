//! Opt-in evidence for `mixed/row_bench.py`: one arm (native cells, or cells
//! painted by a TSX slot) of the guide's rows or of the channel list's rows,
//! on the same synthetic data and input. Without `PATINA_ROW_BENCH` (the file
//! to write) it does nothing: a time is evidence to read, not a gate.
//!
//! What must hold in every arm is asserted here: the keys move the focus one
//! row a press, no key, wheel or right-click tunes, and a click tunes once.
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, UNIX_EPOCH};

use iptv_providers::SecretUrl;
use iptv_providers::model::{M3uSourceConfig, Source, SourceConfig};
use iptv_settings::Value;
use iptv_store_sqlite::SourcePolicy;
use nsh_core::{Point, Size, element::Root, prelude::px};
use nsh_engine::EngineConfig;
use serde_json::json;

use crate::AppHeadlessExt;
use crate::guide_scroll_cost::{Counting, guide, kind, playlist};
use crate::headless::Headless;
use crate::recorded::Recorded;

const WARM: usize = 40;
const PRESSES: usize = 200;
const RIGHTS: usize = 8;
const WHEELS: usize = 60;
const GUIDE: &str = "native-guide-host";

#[derive(Clone, Default)]
struct Mounted {
    kinds: BTreeMap<String, usize>,
    last: Option<Instant>,
}

#[track_caller]
fn step(result: Result<(), String>) {
    result.unwrap_or_else(|error| panic!("{error}"));
}

/// Input to the last change it mounted, in microseconds, and to settled.
struct Timer<'a> {
    mounted: &'a Recorded<Mounted>,
    samples: Vec<[u64; 2]>,
}

impl Timer<'_> {
    fn time(&mut self, app: &mut Headless, input: impl FnOnce(&mut Headless)) {
        self.mounted.record(|m| m.last = None);
        let start = Instant::now();
        input(app);
        let settled = start.elapsed();
        let mut last = None;
        self.mounted.record(|m| last = m.last);
        let last = last.map_or(settled, |at| at - start);
        self.samples
            .push([last.as_micros() as u64, settled.as_micros() as u64]);
    }
}

/// Every text of a list that shows: its copy, style and box. In the guide
/// also the box around it, which is the program's cell in both arms; a list
/// row's text has a wrapper of its own in one arm only.
fn painted(app: &Headless, within: &str) -> Vec<String> {
    let nodes = app.screen().layout_nodes();
    let by_id: BTreeMap<_, _> = nodes.iter().map(|n| (n.id, n)).collect();
    let mut out: Vec<String> = nodes
        .iter()
        .filter(|n| !n.hidden)
        .filter_map(|n| {
            let text = n.text.as_ref()?;
            let mut up = by_id.get(&n.parent);
            let around = up?.bounds;
            while let Some(node) = up {
                if node.test_id.as_deref() == Some(within) {
                    let (top, bottom) =
                        (n.bounds.origin.y, n.bounds.origin.y + n.bounds.size.height);
                    let list = node.bounds;
                    let shows = bottom > list.origin.y && top < list.origin.y + list.size.height;
                    let mut line = format!("{:?} {:?}", text.text, n.bounds);
                    if within == GUIDE {
                        line.push_str(&format!(" in {around:?}"));
                    }
                    return shows.then_some(line);
                }
                up = by_id.get(&node.parent);
            }
            None
        })
        .collect();
    out.sort();
    out
}

fn launch(home: &crate::isolated::Home, now: i64) -> (Headless, Counting, Recorded<Mounted>) {
    let guide_path = home.path().join("guide.xml");
    std::fs::write(&guide_path, guide(now)).unwrap();
    let playlist_path = home.path().join("synthetic.m3u");
    let body = playlist(&guide_path.display().to_string());
    std::fs::write(&playlist_path, &body).unwrap();
    let data = crate::isolated::data_dir(home.path());
    std::fs::create_dir_all(&data).unwrap();
    let mut settings = iptv_settings::Settings::new();
    for (key, value) in [
        ("general.resume_last_channel", Value::Bool(false)),
        ("guide.autoplay", Value::Bool(false)),
        ("guide.switch_delay", Value::ms(0)),
    ] {
        settings.set(key, value).unwrap();
    }
    std::fs::write(data.join("settings.json"), settings.to_json_string()).unwrap();
    let mut store = crate::isolated::open_database(data.join("iptv.sqlite")).unwrap();
    let source = store
        .add_source(&Source {
            name: "Synthetic rows".into(),
            config: SourceConfig::M3u(M3uSourceConfig {
                location: SecretUrl::new(playlist_path.to_string_lossy()),
                user_agent: None,
                referrer: None,
                origin: None,
            }),
        })
        .unwrap();
    let parsed = iptv_providers::m3u::parse_m3u(&body);
    store
        .replace_catalog(source, &parsed.groups, &parsed.channels.items, &[], &[])
        .unwrap();
    store
        .set_guide_sources(
            source,
            &[iptv_store_sqlite::GuideSource {
                feed: iptv_epg::FeedId(336),
                provider_index: None,
                url: SecretUrl::new(guide_path.to_string_lossy()),
                name: Some("Synthetic guide".into()),
                enabled: true,
                shift_minutes: 0,
            }],
        )
        .unwrap();
    // An optimized build refuses the playlist's reserved `.test` hosts when it
    // imports it again: read the catalog stored above.
    store
        .set_source_policy(
            source,
            SourcePolicy {
                refresh_on_start: false,
                ..Default::default()
            },
        )
        .unwrap();
    store.set_active_source(source).unwrap();
    drop(store);

    let mut config = EngineConfig {
        viewport: Size::new(px(1280.0), px(720.0)),
        ..EngineConfig::new(Root::of::<iptv_app::App>())
    };
    config.clock = nsh_core::time::Clock::manual(UNIX_EPOCH + Duration::from_secs(now as u64));
    config.environment.os = nsh_core::platform::Os::Linux;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    assert!(crate::headless::mount_mixed_bundle(&mut config));
    let engine = Counting::default();
    let counts = engine.clone();
    let mut app = Headless::start_controlled_with_text_engine(config, move || engine).unwrap();
    let mounted = Recorded::<Mounted>::default();
    let into = mounted.clone();
    app.observe(move |_, batch| {
        into.record(|m| {
            m.last = Some(Instant::now());
            for item in &batch.items {
                *m.kinds.entry(kind(item)).or_default() += 1;
            }
        });
    });
    step(app.wait_for_within("text:Program 1-12", Duration::from_secs(30)));
    (app, counts, mounted)
}

#[test]
fn one_arm_of_the_row_benchmark_moves_focus_and_tunes_only_on_a_click() {
    let Some(out) = std::env::var_os("PATINA_ROW_BENCH") else {
        return;
    };
    let Some(home) = isolated!() else { return };
    let list = std::env::var("PATINA_ROW_BENCH_ROWS").is_ok_and(|rows| rows == "list");
    let stray = std::env::var_os("PATINA_ROW_BENCH_STRAY").is_some();
    // One time for every arm and round, so that they show the same minutes.
    let now: i64 = std::env::var("PATINA_ROW_BENCH_NOW")
        .expect("the time all arms run at, in Unix seconds")
        .parse()
        .unwrap();
    let (mut app, counts, mounted) = launch(&home, now);
    let app = &mut app;
    let within = if list { "channel-list" } else { GUIDE };
    step(app.open_guide_groups());
    step(app.press_key("right"));
    if list {
        step(app.press("id:guide-ui >> text:Test Channel 001"));
        step(
            app.wait_outside("the channel plays", Duration::from_secs(5), || {
                iptv_app::player_has_source(0)
            }),
        );
        step(app.press("id:guide-ui >> text:Test Channel 001"));
        let open = "id:app-ui >> label:Channel list";
        crate::desktop_workflows::show_controls(app, open);
        step(app.press(open));
        step(app.wait_for("id:channel-list >> text:/Test Channel 002/"));
    }
    let mut pictures = vec![painted(app, within)];
    for _ in 0..WARM {
        step(app.press_key("down"));
    }
    let opens = iptv_app::player_opens(0);

    let mut kinds = BTreeMap::new();
    mounted.record(|m| kinds = std::mem::take(&mut m.kinds));
    let texts = || {
        (
            counts.prepared.load(Ordering::Relaxed),
            counts.laid_out.load(Ordering::Relaxed),
        )
    };
    let before = texts();
    let timer = || Timer {
        mounted: &mounted,
        samples: Vec::new(),
    };
    let mut down = timer();
    for press in 1..=PRESSES {
        down.time(app, |app| step(app.press_key("down")));
        if press % 50 == 0 {
            let row = format!("Test Channel {:03}", 1 + WARM + press);
            assert!(app.shows(&row) || list, "one row a press: {row}");
            pictures.push(painted(app, within));
        }
    }
    let after = texts();
    mounted.record(|m| kinds = m.kinds.clone());
    if stray {
        step(app.press_key("enter"));
        step(app.run_for(Duration::from_secs(1)));
    }

    let mut right = timer();
    if !list {
        for _ in 0..RIGHTS {
            right.time(app, |app| step(app.press_key("right")));
        }
        pictures.push(painted(app, within));
    }
    let mut wheel = timer();
    let at = if list {
        "id:channel-list"
    } else {
        "id:guide-ui >> id:native-guide-host"
    };
    for turn in 0..WHEELS {
        let dy = if turn < WHEELS / 2 { -120.0 } else { 120.0 };
        wheel.time(app, |app| {
            step(app.wheel(at, Point::new(px(0.0), px(dy))));
        });
    }
    pictures.push(painted(app, within));
    step(app.run_for(Duration::from_secs(1)));
    let shown = painted(app, within);
    let name = shown
        .iter()
        .filter_map(|line| line.find("Test Channel ").map(|at| &line[at..at + 16]))
        .nth(4)
        .expect("a channel on screen")
        .to_owned();
    let target = if list {
        format!("id:channel-list >> text:/{name}/")
    } else {
        format!("id:guide-ui >> text:{name}")
    };
    step(app.right_click(&target));
    step(app.wait_for("id:menu-panel"));
    step(app.back());
    step(app.run_for(Duration::from_secs(1)));
    assert_eq!(iptv_app::player_opens(0), opens, "unintended tune");
    step(app.press(&target));
    step(
        app.wait_outside("the clicked row tunes", Duration::from_secs(5), || {
            iptv_app::player_opens(0) == opens + 1
        }),
    );

    let per = |n: usize| n as f64 / PRESSES as f64;
    let report = json!({
        "build": if cfg!(debug_assertions) { "debug" } else { "release" },
        "presses": PRESSES,
        "prepared_per_press": per(after.0 - before.0),
        "laid_out_per_press": per(after.1 - before.1),
        "mounts_per_press": kinds.iter().map(|(k, n)| (k.clone(), per(*n))).collect::<BTreeMap<_, _>>(),
        "views": app.screen().layout_nodes().len(),
        "down_us": down.samples,
        "right_us": right.samples,
        "wheel_us": wheel.samples,
        "clicked": name,
        "pictures": pictures,
    });
    std::fs::write(out, serde_json::to_vec(&report).unwrap()).unwrap();
}
