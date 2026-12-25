//! A phone (#168), run headless as Android reports one (`Idiom::Phone`):
//! a small and a large phone held upright and on their side, at the
//! default text size and at large ones, the guide drawn at the phone's scale
//! (0.7). Upright, the guide's header stacks
//! a preview as wide as the window over the focused program
//! (`iptv_app::layout::GuideHeader::stacked`); on its side it keeps the
//! preview beside the program. The player's channel list stays inside an
//! upright window, a strip beside it for a tap, and in the preview layout
//! the video stays full screen under it until the window has room for it
//! beside the list. The guide keeps its focus and the channel playing, and
//! the one `tv.player` is never hidden, detached or re-parented. On its
//! side the play bar shows every control it has room for, Multiview
//! included, and More only when one does not fit; upright it offers no
//! Multiview (#279), as the device observer reports a phone (`device.rs`).
//!
//! Synthetic data only: the personalization playlist (M3U).

use std::time::Duration;

use crate::AppHeadlessExt;
use crate::ipad_windows::{BAR_CONTROLS, channel_selected, header_fits_as, player, present};
use crate::personalization::step;
use crate::tv_shared_controls::{persistent, preview_fixture_with};
use iptv_app::layout::{LIST_BESIDE_MIN, PREVIEW_MARGIN};
use iptv_settings::Value;
use nsh_core::platform::{Idiom, Os};

const WAIT: Duration = Duration::from_secs(5);
/// A small phone (360 × 792 points, a 1080 × 2376 screen at 480 dpi) and a
/// large one (412 × 915), upright.
const UPRIGHT: [(f32, f32); 2] = [(360.0, 792.0), (412.0, 915.0)];
/// The same phones on their side.
const SIDEWAYS: [(f32, f32); 2] = [(792.0, 360.0), (915.0, 412.0)];
/// Android's font scale: the default, a common user setting, and two
/// large ones.
const TEXT: [f32; 4] = [1.0, 1.15, 1.5, 2.0];

/// The header a phone's window gets: the guide at the phone's scale.
fn policy(size: (f32, f32), text: f32) -> iptv_app::layout::GuideHeader {
    iptv_app::phone_guide_header(size.0, size.1, text)
}

fn phone(env: &mut nsh_core::platform::Environment) {
    env.idiom = Idiom::Phone;
    env.os = Os::Android;
}

/// The bounds of the first shown view whose test id is `id`.
fn bounds(app: &crate::headless::Headless, id: &str) -> Option<[f32; 4]> {
    app.screen()
        .layout_nodes()
        .into_iter()
        .find(|n| !n.hidden && n.test_id.as_deref() == Some(id))
        .map(|n| {
            let b = n.bounds;
            [b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0]
        })
}

fn video(app: &crate::headless::Headless, surface: nsh_core::NodeId) -> [f32; 4] {
    let node = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|n| n.id == surface)
        .expect("the video laid out");
    let b = node.bounds;
    [b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0]
}

#[test]
fn phone_guide_stacks_upright_and_keeps_the_preview_beside_on_its_side() {
    let Some(home) = isolated!() else { return };
    // No autoplay: moving the focus must not tune, so any open is a fault.
    let (mut fixture, lifetime) = preview_fixture_with(home, |settings| {
        settings.set("guide.autoplay", Value::Bool(false)).unwrap();
    });
    let app = &mut fixture.app;
    step(app.set_environment("phone", phone));
    present(app, SIDEWAYS[1], 1.0);
    let surface = player(app);
    // Play B in the preview, then focus C.
    step(app.press_key("down"));
    step(app.press_key("enter"));
    step(app.run_until("B plays in the preview", WAIT, |_| {
        iptv_app::player_has_source(0)
    }));
    step(app.press_key("down"));
    assert!(channel_selected(app, "Local C"));
    let opens = iptv_app::player_opens(0);

    // At the phone's guide scale every size keeps the program's title and
    // times whole, the largest text on its side too.
    for text in TEXT {
        for size in UPRIGHT.into_iter().chain(SIDEWAYS) {
            present(app, size, text);
            let what = format!("{size:?} at text {text:.2}");
            assert!(channel_selected(app, "Local C"), "focus kept: {what}");
            assert!(iptv_app::player_has_source(0), "B plays on: {what}");
            assert_eq!(iptv_app::player_opens(0), opens, "no open: {what}");
            header_fits_as(app, surface, size, text, policy(size, text));
            persistent(app, &lifetime, surface);
            let want = policy(size, text);
            if want.stacked() {
                let v = video(app, surface);
                assert_eq!(
                    v[2],
                    (size.0 - 2.0 * PREVIEW_MARGIN).floor(),
                    "the preview spans the window: {what}"
                );
                let details = bounds(app, "guide-header-details").expect("details");
                assert!(
                    details[1] >= v[1] + v[3],
                    "the program {details:?} under the preview {v:?}: {what}"
                );
            }
        }
    }
    // Upright at the default text and the common 1.15 both stack; on its
    // side a phone never does.
    for text in [1.0, 1.15] {
        for size in UPRIGHT {
            assert!(policy(size, text).stacked(), "{size:?} at {text}");
        }
        for size in SIDEWAYS {
            assert!(!policy(size, text).stacked(), "{size:?} at {text}");
        }
    }
}

/// The height of the first shown text that reads `label`.
#[track_caller]
fn text_height(app: &crate::headless::Headless, selector: &str) -> f32 {
    let screen = app.screen();
    let id = screen.id(selector).unwrap();
    let node = screen.layout_nodes().into_iter().find(|n| n.id == id);
    node.expect("a text laid out").bounds.size.height.0
}

/// Settings once applied the system's text size on top of the platform, and
/// not the phone's scale: at 1.3 its text was twice the guide's.
#[test]
fn phone_settings_draw_as_large_as_the_guide_at_every_text_size() {
    let Some(home) = isolated!() else { return };
    let (mut fixture, _lifetime) = preview_fixture_with(home, |settings| {
        settings.set("guide.autoplay", Value::Bool(false)).unwrap();
    });
    let app = &mut fixture.app;
    step(app.set_environment("phone", phone));
    present(app, SIDEWAYS[0], 1.0);
    step(app.open_guide_groups());
    step(app.press("id:navigation-rail >> role:tab[Settings]"));
    step(app.wait_for_settings_renderer());
    step(app.wait_for_within("id:settings-content >> role:tab[General]", WAIT));
    for size in SIDEWAYS {
        for text in [1.0, 1.15, 1.3, 2.0] {
            present(app, size, text);
            let what = format!("{size:?} at text {text}");
            let page = text_height(
                app,
                "id:settings-content >> role:tab[General] >> text:General",
            );
            let guide = text_height(app, "id:guide-channel-name >> nth=0");
            assert!(
                (page - guide).abs() <= 1.5,
                "Settings {page}, the guide {guide}: {what}"
            );
        }
    }
}

#[test]
fn phone_channel_list_stays_inside_an_upright_window() {
    let Some(home) = isolated!() else { return };
    // The preview layout, the one that puts the video beside the list.
    let (mut fixture, lifetime) = preview_fixture_with(home, |settings| {
        settings.set("guide.autoplay", Value::Bool(false)).unwrap();
        settings
            .set("guide.list_browse_mode", Value::choice("preview"))
            .unwrap();
    });
    let app = &mut fixture.app;
    step(app.set_environment("phone", phone));
    present(app, UPRIGHT[1], 1.0);
    let surface = player(app);
    step(app.press_key("down"));
    step(app.press_key("enter"));
    step(app.run_until("B plays", WAIT, |_| iptv_app::player_has_source(0)));
    // Full screen (the video fills the window), then the channel list
    // over it.
    step(app.press("id:guide-preview"));
    let full = UPRIGHT[1].0;
    step(app.wait_until("full screen", WAIT, |s| {
        s.layout_nodes()
            .iter()
            .any(|n| n.id == surface && n.bounds.size.width.0 >= full)
    }));
    step(app.press_key("left"));
    step(app.wait_for("id:channel-list"));
    let opens = iptv_app::player_opens(0);

    for size in UPRIGHT.into_iter().chain(SIDEWAYS) {
        present(app, size, 1.0);
        let (w, h) = size;
        let what = format!("{size:?}");
        let list = bounds(app, "channel-list").expect("the list shown");
        assert!(
            list[0] >= -0.5 && list[0] + list[2] <= w - LIST_BESIDE_MIN + 0.5,
            "the list {list:?} inside the window, a strip beside it: {what}"
        );
        let beside = bounds(app, "channel-list-beside").expect("beside");
        assert!(
            beside[2] >= LIST_BESIDE_MIN - 0.5,
            "room to tap beside {beside:?}: {what}"
        );
        let v = video(app, surface);
        if w < 500.0 {
            assert_eq!(v, [0.0, 0.0, w, h], "the video stays full screen: {what}");
        } else {
            assert!(
                v[0] >= list[0] + list[2] && v[0] + v[2] <= w + 0.5,
                "the video {v:?} beside the list {list:?}: {what}"
            );
        }
        assert_eq!(iptv_app::player_opens(0), opens, "no open: {what}");
        persistent(app, &lifetime, surface);
    }
    // A tap on the strip beside the list closes it, upright too. (The
    // layer stays mounted, unseen, while closed: on its side again, a list
    // still open would put the video beside it.)
    present(app, UPRIGHT[0], 1.0);
    step(app.press("id:channel-list-beside"));
    app.settle();
    present(app, SIDEWAYS[1], 1.0);
    assert_eq!(
        video(app, surface),
        [0.0, 0.0, SIDEWAYS[1].0, SIDEWAYS[1].1],
        "the list closed: the video full screen on its side"
    );
    assert_eq!(iptv_app::player_opens(0), opens);
    persistent(app, &lifetime, surface);
}

#[test]
fn phone_play_bar_keeps_transport_centered_on_its_side_where_it_can() {
    fn here() {}
    let Some(home) = crate::isolated::run_with_env(
        std::any::type_name_of_val(&here),
        &[("IPTV_TEST_DEVICE_SIGNALS", "1")],
    ) else {
        return;
    };
    let (mut fixture, lifetime) = preview_fixture_with(home, |settings| {
        settings.set("guide.autoplay", Value::Bool(false)).unwrap();
    });
    let app = &mut fixture.app;
    step(app.set_environment("phone", phone));
    crate::device_signals::report(app, "phone", false, false);
    present(app, SIDEWAYS[1], 1.0);
    let surface = player(app);
    step(app.press_key("down"));
    step(app.press_key("enter"));
    step(app.run_until("B plays", WAIT, |_| iptv_app::player_has_source(0)));
    step(app.press("id:guide-preview"));
    let full = SIDEWAYS[1].0;
    step(app.wait_until("full screen", WAIT, |s| {
        s.layout_nodes()
            .iter()
            .any(|n| n.id == surface && n.bounds.size.width.0 >= full)
    }));
    // The smallest phones on their side (740 points), the small phone and
    // the large one, at the default text and the common 1.15.
    for size in [(740.0, 360.0), SIDEWAYS[0], SIDEWAYS[1]] {
        for text in [1.0, 1.15] {
            present(app, size, text);
            if bounds(app, "play-bar-back").is_none() {
                step(app.press("id:video"));
            }
            step(app.wait_for("id:play-bar-back"));
            let what = format!("{size:?} at text {text}");
            let direct = BAR_CONTROLS;
            let rows: Vec<[f32; 4]> = direct.iter().filter_map(|id| bounds(app, id)).collect();
            assert_eq!(rows.len(), direct.len(), "every control in the row: {what}");
            assert!(
                bounds(app, "play-bar-more").is_none(),
                "no More while everything fits: {what}"
            );
            let pause = bounds(app, "play-bar-play-pause").expect("play/pause");
            let offset = pause[0] + pause[2] / 2.0 - size.0 / 2.0;
            crate::ipad_windows::assert_clusters(app, size.0, &what);
            // From the small phone up both sides fit in half the row.
            assert!(
                size.0 < SIDEWAYS[0].0 || offset.abs() <= 0.5,
                "the transport is centered: {pause:?}, {what}"
            );
            if offset.abs() > 0.5 {
                // A side too wide for half the row moves the transport
                // toward the other only as far as it needs: its buttons
                // are packed, no room spared between them.
                let mut heavy: Vec<[f32; 4]> = rows
                    .iter()
                    .copied()
                    .filter(|b| (b[0] > pause[0]) == (offset < 0.0))
                    .collect();
                heavy.sort_by(|a, b| a[0].total_cmp(&b[0]));
                assert!(
                    heavy
                        .windows(2)
                        .all(|pair| pair[1][0] - (pair[0][0] + pair[0][2]) <= 6.5),
                    "the transport is centered or its heavier side packed: \
                     {pause:?}, {heavy:?}, {what}"
                );
            }
            let top = rows.iter().map(|b| b[1]).fold(f32::MAX, f32::min);
            for b in &rows {
                assert!(
                    b[0] >= -0.5
                        && b[0] + b[2] <= size.0 + 0.5
                        && b[1] >= -0.5
                        && b[1] + b[3] <= size.1 + 0.5,
                    "{b:?} inside: {what}"
                );
                assert!(
                    (b[1] + b[3] / 2.0 - pause[1] - pause[3] / 2.0).abs() <= 0.5,
                    "single row: {b:?}, {pause:?}, {what}"
                );
                assert!(b[2] >= 44.0 - 0.5, "a 44-point target {b:?}: {what}");
            }
            // The program title sits above the transport and auxiliary actions,
            // and Ch− / Ch+ flank Play/Pause in the transport row.
            let title = bounds(app, "bar-title").expect("the title line");
            assert!(title[2] > 0.0, "{title:?} keeps visible width: {what}");
            assert!(title[1] + title[3] <= top + 0.5, "{title:?} above: {what}");
            assert!(
                title[0] + title[2] <= size.0 + 0.5,
                "{title:?} inside: {what}"
            );
            let prev_ch = bounds(app, "play-bar-previous-channel").expect("previous channel");
            let next_ch = bounds(app, "play-bar-next-channel").expect("next channel");
            let left_gap = pause[0] - (prev_ch[0] + prev_ch[2]);
            let right_gap = next_ch[0] - (pause[0] + pause[2]);
            assert!(
                left_gap >= -0.5 && right_gap >= -0.5 && (left_gap - right_gap).abs() <= 0.5,
                "Ch± ({prev_ch:?}, {next_ch:?}) symmetrically flank play/pause ({pause:?}): {what}"
            );
            // Live playback uses the slim two-row bar without a timeline or
            // top hairline progress cue.
            assert!(
                bounds(app, "live-progress-hairline").is_none(),
                "live playback omits the top hairline progress cue: {what}"
            );
            assert!(
                bounds(app, "play-bar-time-line").is_none(),
                "live playback omits the non-interactive timeline row: {what}"
            );
            persistent(app, &lifetime, surface);
        }
    }
    // All fourteen controls (Cast too) fit at this width only by using
    // spare space on the left.
    present(app, (706.0, 280.0), 1.0);
    let direct: Vec<_> = BAR_CONTROLS
        .into_iter()
        .chain(["play-bar-cast"])
        .map(|id| bounds(app, id).expect(id))
        .collect();
    assert!(bounds(app, "play-bar-more").is_none());
    assert!(direct.iter().all(|b| b[0] >= 0.0 && b[0] + b[2] <= 706.5));
    let mut ordered = direct.clone();
    ordered.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert!(
        ordered
            .windows(2)
            .all(|pair| pair[0][0] + pair[0][2] <= pair[1][0] + 0.5),
        "adjacent targets do not intersect: {direct:?}"
    );

    // A narrower landscape player keeps Ch±, Guide and Favorite as the
    // ways to watch, Display and Record move to More.
    present(app, (370.0, 260.0), 1.0);
    let guide = bounds(app, "play-bar-guide").expect("Guide remains direct");
    let prev_ch = bounds(app, "play-bar-previous-channel").expect("Ch− remains direct");
    let next_ch = bounds(app, "play-bar-next-channel").expect("Ch+ remains direct");
    let favorite = bounds(app, "play-bar-favorite").expect("Favorite remains direct");
    let more = bounds(app, "play-bar-more").expect("overflow remains direct");
    crate::ipad_windows::assert_clusters(app, 370.0, "a narrow landscape player");
    assert!(
        guide[0] + guide[2] <= prev_ch[0]
            && next_ch[0] + next_ch[2] <= favorite[0]
            && favorite[0] + favorite[2] <= more[0]
    );
    for id in ["play-bar-pip", "play-bar-multiview", "play-bar-record"] {
        assert!(bounds(app, id).is_none(), "{id} under More");
    }
    step(app.press("id:play-bar-more"));
    step(app.wait_for("id:chooser-items >> text:Multiview"));
    step(app.wait_for("id:chooser-items >> text:Display"));
    step(app.wait_for("id:chooser-items >> text:Picture in picture"));
    // The short window gives the chooser its rows: the bar steps aside.
    assert!(bounds(app, "play-bar-favorite").is_none());
    // Tap the backdrop beside the centered chooser panel.
    step(app.press_at(
        "label:Close the chooser",
        nsh_core::prelude::point(nsh_core::prelude::px(4.0), nsh_core::prelude::px(4.0)),
    ));
    step(app.wait_for("id:play-bar-favorite"));

    // More keeps the current list open across a resize, and closes once the
    // row has room for everything it held.
    step(app.press("id:play-bar-more"));
    present(app, (371.0, 260.0), 1.0);
    step(app.wait_for("id:chooser-items >> text:Display"));
    present(app, (706.0, 280.0), 1.0);
    // The short window shows the bar again only once the chooser closed.
    step(app.wait_for("id:play-bar-picture"));
    step(app.wait_for("id:play-bar-multiview"));
    assert!(bounds(app, "play-bar-more").is_none());

    // Upright, a phone offers no Multiview: More no longer lists it, and
    // Previous/Next channel overflow together as a pair (never split).
    present(app, UPRIGHT[1], 1.0);
    if bounds(app, "play-bar-back").is_none() {
        step(app.press("id:video"));
    }
    step(app.wait_for("id:play-bar-more"));
    assert_eq!(
        bounds(app, "play-bar-previous-channel").is_some(),
        bounds(app, "play-bar-next-channel").is_some(),
        "Ch± never split between the bar and More"
    );
    step(app.press("id:play-bar-more"));
    step(app.wait_for("id:chooser-items >> text:Display"));
    if bounds(app, "play-bar-previous-channel").is_none() {
        step(app.wait_for("id:chooser-items >> text:Previous channel"));
        step(app.wait_for("id:chooser-items >> text:Next channel"));
    }
    assert!(
        !app.screen()
            .matches("id:chooser-items >> text:Multiview")
            .unwrap(),
        "no Multiview upright"
    );
    step(app.press("id:play-bar-more"));
    present(app, (612.0, 280.0), 1.0);

    // A control that moves into More after a press must still extend the
    // bar's idle deadline, and that deadline must survive the resize.
    step(app.run_for(Duration::from_millis(750)));
    step(app.press("id:play-bar-favorite"));
    present(app, (180.0, 260.0), 1.0);
    assert!(bounds(app, "play-bar-favorite").is_none());
    step(app.run_for(Duration::from_millis(2_500)));
    assert!(bounds(app, "play-bar-more").is_some());
    step(app.run_for(Duration::from_millis(600)));
    assert!(bounds(app, "play-bar-more").is_none());
}

/// A foldable phone unfolded becomes a tablet (Android derives the idiom
/// from the window's smallest width) and folded a phone again: the guide's
/// rows take each one's size as the window changes.
#[test]
fn an_unfolded_phone_takes_the_tablets_sizes() {
    let Some(home) = isolated!() else { return };
    let (mut fixture, lifetime) = preview_fixture_with(home, |settings| {
        settings.set("guide.autoplay", Value::Bool(false)).unwrap();
    });
    let app = &mut fixture.app;
    step(app.set_environment("phone", phone));
    present(app, SIDEWAYS[1], 1.0);
    let surface = player(app);
    let row = |app: &crate::headless::Headless| bounds(app, "guide-row").expect("a row")[3];
    assert_eq!(row(app), 48.0, "a phone's rows");
    step(app.set_environment("unfolded", |e| e.idiom = Idiom::Pad));
    present(app, (1280.0, 800.0), 1.0);
    assert_eq!(row(app), 50.0, "the tablet's rows once unfolded");
    step(app.set_environment("folded", phone));
    present(app, SIDEWAYS[1], 1.0);
    assert_eq!(row(app), 48.0, "the phone's rows again");

    // Full screen with the bar up: its buttons follow too (the bar is made
    // again when the screen turns from a phone's into a tablet's).
    step(app.press_key("down"));
    step(app.press_key("enter"));
    step(app.run_until("B plays", WAIT, |_| iptv_app::player_has_source(0)));
    step(app.press("id:guide-preview"));
    let side = |app: &mut crate::headless::Headless| {
        if bounds(app, "play-bar-back").is_none() {
            step(app.press("id:video"));
        }
        step(app.wait_for("id:play-bar-mute"));
        bounds(app, "play-bar-mute").expect("mute")[2]
    };
    assert_eq!(side(app), 44.0, "a phone's buttons");
    step(app.set_environment("unfolded", |e| e.idiom = Idiom::Pad));
    present(app, (1280.0, 800.0), 1.0);
    assert_eq!(side(app), 48.0, "the tablet's buttons once unfolded");
    step(app.set_environment("folded", phone));
    present(app, SIDEWAYS[1], 1.0);
    assert_eq!(side(app), 44.0, "the phone's buttons again");
    persistent(app, &lifetime, surface);
}
