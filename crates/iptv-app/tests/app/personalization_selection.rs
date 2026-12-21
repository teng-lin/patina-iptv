use crate::personalization;
use crate::recorded::Recorded;
use iptv_settings::Settings;
use nsh_core::MountItem;
use personalization::*;
use std::time::Duration;
fn full(app: &crate::headless::Headless) -> bool {
    app.screen()
        .layout_nodes()
        .iter()
        .find(|n| n.test_id.as_deref() == Some("video-player"))
        .unwrap()
        .bounds
        .size
        .width
        .0
        > 1900.0
}
#[test]
fn explicit_guide_and_list_choices_debounce_and_cancel_when_focus_leaves() {
    let Some(home) = isolated!() else { return };
    let mut f = start(home, Settings::new());
    let app = &mut f.app;
    let opened = Recorded::<Vec<String>>::default();
    let seen = opened.clone();
    app.observe(move |_, b| {
        for item in &b.items {
            if let MountItem::ComponentProps { props, .. } = item {
                for (k, v) in props {
                    if k.as_ref() == "source"
                        && let Some(source) = v.as_ref().map(crate::support::upstream_source)
                        && let Some(url) = source["url"].as_str()
                    {
                        seen.record(|urls| urls.push(url.into()));
                    }
                }
            }
        }
    });
    assert!(!full(app));
    let requests = iptv_app::main_tune_requests();
    step(app.press_key("enter"));
    step(app.run_for(Duration::from_millis(499)));
    observe_native_workers(app);
    assert_eq!(
        iptv_app::main_tune_requests(),
        requests,
        "unexpected main tune request"
    );
    opened.never("no tune expected", |urls| !urls.is_empty());
    step(app.run_for(Duration::from_millis(1)));
    assert!(!full(app));
    assert_eq!(
        loaded_stream(app, &opened, "http://example.test/a"),
        ["http://example.test/a"]
    );
    step(app.press_key("enter"));
    assert!(full(app));
    step(app.back());
    step(app.back());
    assert!(!full(app));
    let requests = iptv_app::main_tune_requests();
    step(app.press_key("down"));
    step(app.press_key("enter"));
    step(app.press_key("up"));
    step(app.run_for(Duration::from_secs(1)));
    observe_native_workers(app);
    assert!(!full(app));
    assert_eq!(
        iptv_app::main_tune_requests(),
        requests,
        "unexpected main tune request"
    );
    opened.never(
        "navigation canceled an explicit tune even with autoplay off",
        |urls| urls.len() != 1,
    );
    step(app.press_key("down"));
    step(app.press_key("enter"));
    step(app.run_for(Duration::from_millis(500)));
    assert!(!full(app));
    let chosen = loaded_stream(app, &opened, "http://example.test/b");
    let requests = iptv_app::main_tune_requests();
    step(app.press_key("enter"));
    assert!(full(app));
    assert_eq!(
        iptv_app::main_tune_requests(),
        requests,
        "unexpected main tune request"
    );
    opened.never("enter kept the chosen channel", |urls| urls != &chosen);
    step(app.press_key("left"));
    step(app.press_key("down"));
    step(app.press_key("enter"));
    step(app.run_for(Duration::from_millis(500)));
    let selected = loaded_stream(app, &opened, "http://example.test/c");
    let requests = iptv_app::main_tune_requests();
    // The list is closed: OK now opens the player's card, not another selection.
    step(app.press_key("enter"));
    step(app.wait_for("id:player-card"));
    step(app.press_key("left"));
    step(app.press_key("up"));
    step(app.press_key("enter"));
    step(app.back());
    step(app.run_for(Duration::from_secs(1)));
    observe_native_workers(app);
    assert_eq!(
        iptv_app::main_tune_requests(),
        requests,
        "unexpected main tune request"
    );
    opened.never("no more selections", |urls| urls != &selected);
}
