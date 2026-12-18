//! #1231: playback started from the Sports hub belongs to the hub.
//!
//! Leaving that playback returns to the hub, also after the viewer switched
//! channel inside the player, and however the hub was closed over it. Only
//! choosing Live TV in the hub's left panel hands the video to Live TV, and a
//! channel started from the Live TV guide returns to the guide. Teams,
//! channels and the guide are synthetic.

use std::time::Duration;

use nsh_core::platform::{Idiom, Os};
use nsh_core::{Size, prelude::px};
use nsh_tv::RemoteKey;

use super::*;
use crate::AppHeadlessExt;

/// How the viewer leaves the video.
#[derive(Clone, Copy)]
enum Leave {
    /// The platform's Back (a TV remote, an Android phone's gesture).
    Back,
    /// A desktop's Escape.
    Escape,
}

impl Leave {
    fn step(self, app: &mut Headless) {
        match self {
            Leave::Back => step(app.back()),
            Leave::Escape => step(app.press_key("escape")),
        }
        step(app.run_for(DELAY));
    }
}

fn fixture(
    home: crate::isolated::Home,
    server: &Server,
    configure: impl FnOnce(&mut nsh_engine::EngineConfig),
) -> Fixture {
    launch_prepared(
        home,
        server,
        false,
        two_live_games(crate::support::now(), true),
        |_, _| {},
        configure,
    )
}

fn hub_shown(app: &Headless) -> bool {
    app.screen().matches("id:sports-screen").unwrap()
}

/// The Sports section with its own view: the hub's screen with its left
/// panel on Sports, not the Live TV channel guide (#1231).
fn assert_the_hubs_own_view(app: &Headless) {
    assert!(hub_shown(app), "the Sports hub's own view is on screen");
    assert!(
        app.screen()
            .accessibility_state("id:sports-navigation-rail >> role:tab[Sports hub]")
            .unwrap()
            .selected,
        "the left panel is on Sports"
    );
}

/// Starts Northport – Lake City from the hub (the preview), opens the Live
/// TV guide by leaving the hub with Back, as the viewer does to browse
/// while the game plays, then makes the video full screen. The hub is
/// closed now and the video is the hub's.
fn start_in_the_hub_then_leave_it(app: &mut Headless, leave: Leave) {
    let before = iptv_app::player_opens(0);
    open_rail_item(app, "Sports hub");
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    wait_preferences(app);
    select(app);
    wait_open(app, before);
    step(app.wait_for("id:sports-preview"));
    leave.step(app);
    assert!(
        !hub_shown(app),
        "Back leaves the hub, the game keeps playing"
    );
    step(app.wait_for("id:guide-preview"));
    step(app.press("id:guide-preview"));
    step(app.run_for(DELAY));
}

/// Channel up on the remote, once the new channel plays.
fn zap(app: &mut Headless) {
    iptv_app::use_remote_key_phases();
    let opens = iptv_app::player_opens(0);
    step(app.remote_tap(RemoteKey::ChannelUp));
    step(app.run_for(DELAY));
    wait_open(app, opens);
}

/// Leaves the full-screen video until the hub or the guide shows. Returns
/// whether the hub did. The panels the video shows first are dismissed by
/// the first Back, so the viewer lets them go before leaving.
fn leave_the_video(app: &mut Headless, leave: Leave) -> bool {
    step(app.run_for(Duration::from_secs(12)));
    leave.step(app);
    hub_shown(app)
}

macro_rules! back_returns_to_the_hub_after_a_zap {
    ($name:ident, $idiom:expr, $leave:expr) => {
        #[test]
        fn $name() {
            let Some(home) = sports_home!() else { return };
            let server = streams();
            let mut fixture = fixture(home, &server, |config| config.environment.idiom = $idiom);
            let app = &mut fixture.app;
            start_in_the_hub_then_leave_it(app, $leave);
            zap(app);
            assert!(
                leave_the_video(app, $leave),
                "Back from a game started in the hub returns to the hub after a channel switch"
            );
            assert_the_hubs_own_view(app);
        }
    };
}

back_returns_to_the_hub_after_a_zap!(
    a_tv_remotes_back_returns_to_the_hub_after_a_channel_switch,
    Idiom::Tv,
    Leave::Back
);
back_returns_to_the_hub_after_a_zap!(
    a_desktops_escape_returns_to_the_hub_after_a_channel_switch,
    Idiom::Desktop,
    Leave::Escape
);

#[test]
fn back_returns_to_the_hub_after_a_switch_through_the_guide_over_the_video() {
    let Some(home) = sports_home!() else { return };
    let server = streams();
    let mut fixture = fixture(home, &server, |config| config.environment.idiom = Idiom::Tv);
    let app = &mut fixture.app;
    start_in_the_hub_then_leave_it(app, Leave::Back);
    iptv_app::use_remote_key_phases();
    step(app.remote_tap(RemoteKey::Guide));
    step(app.wait_for("id:guide-row >> label:Local C"));
    let opens = iptv_app::player_opens(0);
    step(app.press("id:guide-row >> label:Local C"));
    select(app);
    wait_open(app, opens);
    assert!(leave_the_video(app, Leave::Back), "the hub shows");
    assert_the_hubs_own_view(app);
}

#[test]
fn a_phones_back_returns_to_the_hub_after_a_channel_switch() {
    let Some(home) = sports_home!() else { return };
    let server = streams();
    let mut fixture = fixture(home, &server, |config| {
        config.environment.idiom = Idiom::Phone;
        config.environment.os = Os::Android;
    });
    let app = &mut fixture.app;
    step(app.set_viewport(Size::new(px(390.0), px(740.0))));
    let before = iptv_app::player_opens(0);
    open_rail_item(app, "Sports hub");
    let game = "id:sports-agenda-events >> role:button[Northport – Lake City]";
    step(app.wait_for(game));
    wait_preferences(app);
    step(app.press(game));
    step(app.run_for(DELAY));
    wait_open(app, before);
    step(app.back());
    step(app.wait_for_gone("id:sports-screen", WAIT));
    step(app.wait_for("id:guide-preview"));
    step(app.press("id:guide-preview"));
    step(app.run_for(DELAY));
    zap(app);
    assert!(leave_the_video(app, Leave::Back), "the hub shows");
    assert_the_hubs_own_view(app);
}

#[test]
fn a_tablets_back_button_returns_to_the_hub_after_a_channel_switch() {
    let Some(home) = sports_home!() else { return };
    let server = streams();
    let mut fixture = fixture(home, &server, |config| {
        config.environment.idiom = Idiom::Pad;
        config.viewport = Size::new(px(1180.0), px(820.0));
    });
    let app = &mut fixture.app;
    start_in_the_hub_then_leave_it(app, Leave::Back);
    zap(app);
    if !app.screen().matches("id:play-bar-back").unwrap() {
        step(app.press("id:video"));
    }
    step(app.wait_for("id:play-bar-back"));
    crate::tablet_journey::back_says(app, "Sports");
    step(app.press("id:play-bar-back"));
    step(app.wait_for("id:sports-screen"));
    assert_the_hubs_own_view(app);
}

#[test]
fn choosing_live_tv_in_the_left_panel_hands_the_video_to_live_tv() {
    let Some(home) = sports_home!() else { return };
    let server = streams();
    let mut fixture = fixture(home, &server, |config| config.environment.idiom = Idiom::Tv);
    let app = &mut fixture.app;
    let before = iptv_app::player_opens(0);
    open_rail_item(app, "Sports hub");
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    wait_preferences(app);
    select(app);
    wait_open(app, before);
    step(app.wait_for("id:sports-preview"));
    step(app.press("id:sports-navigation-rail >> role:tab[Live TV]"));
    step(app.wait_for_gone("id:sports-screen", WAIT));
    step(app.wait_for("id:guide-preview"));
    step(app.press("id:guide-preview"));
    step(app.run_for(DELAY));
    assert!(
        !leave_the_video(app, Leave::Back),
        "after choosing Live TV, leaving the video returns to the Live TV guide"
    );
    step(app.wait_for("id:guide-preview"));
}

#[test]
fn a_channel_started_from_the_live_tv_guide_returns_to_the_guide_after_a_hub_game() {
    let Some(home) = sports_home!() else { return };
    let server = streams();
    let mut fixture = fixture(home, &server, |config| config.environment.idiom = Idiom::Tv);
    let app = &mut fixture.app;
    let before = iptv_app::player_opens(0);
    open_rail_item(app, "Sports hub");
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    wait_preferences(app);
    select(app);
    wait_open(app, before);
    step(app.wait_for("id:sports-preview"));
    // Leave the hub, then start another channel from the guide.
    step(app.back());
    step(app.wait_for_gone("id:sports-screen", WAIT));
    let opens = iptv_app::player_opens(0);
    step(app.press("id:guide-row >> label:Local C"));
    select(app);
    wait_open(app, opens);
    step(app.press("id:guide-preview"));
    step(app.run_for(DELAY));
    assert!(
        !leave_the_video(app, Leave::Back),
        "a channel started from Live TV returns to the Live TV guide"
    );
    step(app.wait_for("id:guide-preview"));
}

#[test]
fn back_returns_to_the_hub_on_the_game_that_was_played() {
    let Some(home) = sports_home!() else { return };
    let server = streams();
    let mut fixture = fixture(home, &server, |config| config.environment.idiom = Idiom::Tv);
    let app = &mut fixture.app;
    start_in_the_hub_then_leave_it(app, Leave::Back);
    assert!(leave_the_video(app, Leave::Back), "the hub shows");
    assert_the_hubs_own_view(app);
    wait_text(app, "sports-focused-event", CURRENT_GAME);
}

/// The owner's steps with the hub open under the video: play a live game
/// from the hub, Back, Back again. The first Back leaves the playing panel;
/// the second shows the hub's own view, on the game played, with the left
/// panel on Sports (the Live TV channel guide is not what shows).
macro_rules! owner_steps {
    ($name:ident, $idiom:expr) => {
        #[test]
        fn $name() {
            let Some(home) = sports_home!() else { return };
            let server = streams();
            let mut fixture = fixture(home, &server, |config| config.environment.idiom = $idiom);
            let app = &mut fixture.app;
            let before = iptv_app::player_opens(0);
            open_rail_item(app, "Sports hub");
            wait_text(app, "sports-focused-event", CURRENT_GAME);
            wait_preferences(app);
            select(app);
            wait_open(app, before);
            step(app.wait_for("id:sports-preview"));
            select(app);
            step(app.wait_for_gone("id:sports-screen", WAIT));
            step(app.back());
            step(app.run_for(DELAY));
            assert!(!hub_shown(app), "the first Back leaves the playing panel");
            step(app.back());
            step(app.run_for(DELAY));
            assert_the_hubs_own_view(app);
            wait_text(app, "sports-focused-event", CURRENT_GAME);
            assert!(
                iptv_app::player_has_source(0),
                "the game plays in the preview"
            );
        }
    };
}
owner_steps!(
    the_owners_two_backs_end_in_the_hubs_own_view_on_a_tv,
    Idiom::Tv
);
owner_steps!(
    the_owners_two_backs_end_in_the_hubs_own_view_on_a_desktop,
    Idiom::Desktop
);

/// The four device classes the hub runs on.
#[derive(Clone, Copy)]
enum Device {
    Tv,
    Desktop,
    Phone,
    Tablet,
}

impl Device {
    fn fixture(self, home: crate::isolated::Home, server: &Server) -> Fixture {
        let mut fixture = fixture(home, server, |config| match self {
            Device::Tv => config.environment.idiom = Idiom::Tv,
            Device::Desktop => config.environment.idiom = Idiom::Desktop,
            Device::Phone => {
                config.environment.idiom = Idiom::Phone;
                config.environment.os = Os::Android;
            }
            Device::Tablet => {
                config.environment.idiom = Idiom::Pad;
                config.viewport = Size::new(px(1180.0), px(820.0));
            }
        });
        if matches!(self, Device::Phone) {
            step(fixture.app.set_viewport(Size::new(px(390.0), px(740.0))));
        }
        fixture
    }

    /// Plays Northport – Lake City from the open hub.
    fn play(self, app: &mut Headless) {
        let before = iptv_app::player_opens(0);
        match self {
            Device::Phone => {
                let game = "id:sports-agenda-events >> role:button[Northport – Lake City]";
                step(app.wait_for(game));
                wait_preferences(app);
                step(app.press(game));
                step(app.run_for(DELAY));
            }
            _ => {
                wait_text(app, "sports-focused-event", CURRENT_GAME);
                wait_preferences(app);
                select(app);
            }
        }
        wait_open(app, before);
    }
}

/// The left panel and the page agree (#1231): the Sports hub's page has the
/// hub's own panel on Sports, and every other page has the main panel on Live
/// TV, so Sports is never selected over the Live TV channel guide. Returns
/// whether the hub's page is shown.
fn panel_and_page_agree(app: &Headless, when: &str) -> bool {
    let screen = app.screen();
    let selected = |tab: &str| {
        screen
            .accessibility_state(tab)
            .ok()
            .map(|state| state.selected)
    };
    let hub = screen.matches("id:sports-screen").unwrap();
    let main_sports = selected("id:navigation-rail >> role:tab[Sports hub]");
    let main_live = selected("id:navigation-rail >> role:tab[Live TV]");
    assert_ne!(
        main_sports,
        Some(true),
        "{when}: the main panel selects Sports (hub page shown: {hub})"
    );
    if hub {
        if let Some(own) = selected("id:sports-navigation-rail >> role:tab[Sports hub]") {
            assert!(own, "{when}: the hub's own panel is not on Sports");
        }
    } else if let Some(live) = main_live {
        assert!(live, "{when}: the guide shows with the panel off Live TV");
    }
    hub
}

/// One Back, then whether the hub's page shows; `None` once there is
/// nothing left to go back from.
fn back_once(app: &mut Headless, when: &str, press: usize) -> Option<bool> {
    app.back().ok()?;
    step(app.run_for(DELAY));
    Some(panel_and_page_agree(
        app,
        &format!("{when}, after Back #{press}"),
    ))
}

/// Backs out until the app has nowhere to go; whether the hub showed on the
/// way. Panel and page are checked after every press.
fn back_until_the_end(app: &mut Headless, when: &str) -> bool {
    (1..=6)
        .map_while(|press| back_once(app, when, press))
        .collect::<Vec<_>>()
        .contains(&true)
}

macro_rules! panel_and_page {
    ($name:ident, $device:expr) => {
        mod $name {
            use super::*;

            /// The hub with no video: Back out of it, press by press.
            #[test]
            fn leaving_the_hub_without_video_keeps_panel_and_page_in_step() {
                let Some(home) = sports_home!() else { return };
                let server = streams();
                let mut fixture = $device.fixture(home, &server);
                let app = &mut fixture.app;
                open_rail_item(app, "Sports hub");
                step(app.wait_for("id:sports-screen"));
                assert!(panel_and_page_agree(app, "the hub opened"));
                back_until_the_end(app, "no video");
                assert!(!hub_shown(app), "Back left the hub");
            }

            /// The owner's flow: a live game from the hub (here in its
            /// preview), Back until the left panel.
            #[test]
            fn backs_from_a_hub_preview_keep_panel_and_page_in_step() {
                let Some(home) = sports_home!() else { return };
                let server = streams();
                let mut fixture = $device.fixture(home, &server);
                let app = &mut fixture.app;
                open_rail_item(app, "Sports hub");
                $device.play(app);
                step(app.wait_for("id:sports-preview"));
                assert!(panel_and_page_agree(app, "the game plays"));
                back_until_the_end(app, "preview");
                assert!(!hub_shown(app), "Back left the hub");
            }

            /// The same, with the game full screen first: the hub is
            /// reached on the way, and the press that leaves it is checked.
            #[test]
            fn backs_from_a_full_screen_hub_game_keep_panel_and_page_in_step() {
                let Some(home) = sports_home!() else { return };
                let server = streams();
                let mut fixture = $device.fixture(home, &server);
                let app = &mut fixture.app;
                open_rail_item(app, "Sports hub");
                $device.play(app);
                step(app.wait_for("id:sports-preview"));
                step(app.press("id:sports-preview"));
                step(app.run_for(DELAY));
                step(app.run_for(Duration::from_secs(12)));
                assert!(
                    back_until_the_end(app, "full screen"),
                    "Back passes through the hub on the way out"
                );
                assert!(!hub_shown(app), "Back left the hub");
            }
        }
    };
}
panel_and_page!(on_a_tv, Device::Tv);
panel_and_page!(on_a_desktop, Device::Desktop);
panel_and_page!(on_a_phone, Device::Phone);
panel_and_page!(on_a_tablet, Device::Tablet);
