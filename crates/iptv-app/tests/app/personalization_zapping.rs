use crate::personalization;
use crate::recorded::Recorded;
use iptv_settings::Settings;
use nsh_core::MountItem;
use personalization::*;
use std::time::Duration;
#[test]
fn repeated_player_zaps_skip_intermediate_streams_and_menu_cancels_the_last() {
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
    step(app.press_key("enter"));
    step(app.run_for(Duration::from_millis(500)));
    loaded_stream(app, &opened, "http://example.test/a");
    step(app.press_key("enter"));
    let requests = iptv_app::main_tune_requests();
    opened.record(Vec::clear);
    step(app.press_key("up"));
    step(app.run_for(Duration::from_millis(150)));
    step(app.press_key("up"));
    step(app.run_for(Duration::from_millis(499)));
    observe_native_workers(app);
    assert_eq!(
        iptv_app::main_tune_requests(),
        requests,
        "unexpected main tune request"
    );
    opened.never("no tune expected", |urls| !urls.is_empty());
    step(app.run_for(Duration::from_millis(1)));
    assert_eq!(
        loaded_stream(app, &opened, "http://example.test/c"),
        ["http://example.test/c"]
    );
    let requests = iptv_app::main_tune_requests();
    step(app.press_key("down"));
    step(app.press_key("m"));
    step(app.run_for(Duration::from_secs(1)));
    observe_native_workers(app);
    assert_eq!(
        iptv_app::main_tune_requests(),
        requests,
        "unexpected main tune request"
    );
    opened.never("menu canceled the tune", |urls| {
        urls != &["http://example.test/c"]
    });
}
