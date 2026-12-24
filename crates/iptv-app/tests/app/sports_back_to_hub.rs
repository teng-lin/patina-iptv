//! #1231: the Sports hub is a section with its own page, and playback started
//! from it belongs to it.
//!
//! Leaving that playback returns to the hub, also after the viewer switched
//! channel inside the player. Back out of the hub's content goes to the hub's
//! left panel with the hub's page still shown and Sports selected; the viewer
//! reaches Live TV by choosing it there (owner decision, 2026-12-18), and then
//! the video is Live TV's. A channel started from the Live TV guide returns to
//! the guide. The left panel and the page always agree. Teams, channels and
//! the guide are synthetic.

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
            watch_from_the_hub(app);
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
    watch_from_the_hub(app);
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
    open_rail_item(app, "Sports hub");
    Device::Phone.play(app);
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
    watch_from_the_hub(app);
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
    crate::sports_ui::back_to_the_hub(app);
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
    crate::sports_ui::back_to_the_hub(app);
    step(app.wait_for("id:sports-preview"));
    // Live TV chosen in the hub's panel, the game still playing: a channel
    // started in the guide is Live TV's.
    choose_in_the_panel(app, "Live TV");
    step(app.wait_for_gone("id:sports-screen", WAIT));
    step(app.wait_for("id:guide-preview"));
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
    watch_from_the_hub(app);
    assert!(leave_the_video(app, Leave::Back), "the hub shows");
    assert_the_hubs_own_view(app);
    wait_text(app, "sports-focused-event", CURRENT_GAME);
}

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

/// The left panel and the page agree (#1231): whenever Sports is selected the
/// hub's page shows, whenever the Live TV guide shows Live TV is selected, and
/// Sports is never selected over the guide. Returns whether the hub's page is
/// shown.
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
    let own_sports = selected("id:sports-navigation-rail >> role:tab[Sports hub]");
    if hub {
        assert_ne!(
            main_sports,
            Some(true),
            "{when}: the hub shows and the main panel selects Sports"
        );
        if let Some(own) = own_sports {
            assert!(own, "{when}: the hub's own panel is not on Sports");
        }
    } else {
        assert_ne!(
            main_sports,
            Some(true),
            "{when}: Sports is selected over the Live TV guide"
        );
        if let Some(live) = main_live {
            assert!(live, "{when}: the guide shows with the panel off Live TV");
        }
    }
    hub
}

/// One Back, then whether the hub's page shows; `None` once there is
/// nothing left to go back from (the app would leave or ask).
fn back_once(app: &mut Headless, when: &str, press: usize) -> Option<bool> {
    app.back().ok()?;
    step(app.run_for(DELAY));
    Some(panel_and_page_agree(
        app,
        &format!("{when}, after Back #{press}"),
    ))
}

/// Backs out until the app has nowhere to go; the hub's page after every
/// press. Panel and page are checked after each.
fn back_until_the_end(app: &mut Headless, when: &str) -> Vec<bool> {
    const MAX_BACKS: usize = 6;
    // Try one extra press past MAX_BACKS so a path that legitimately takes
    // exactly MAX_BACKS presses still reaches the end (back_once returns None).
    let backs: Vec<bool> = (1..=MAX_BACKS + 1)
        .map_while(|press| back_once(app, when, press))
        .collect();
    assert!(
        backs.len() <= MAX_BACKS,
        "{when}: Back did not reach the end within {MAX_BACKS} presses ({backs:?})"
    );
    backs
}

/// Every Back stops on the hub's page: the hub is a section, not a layer over
/// Live TV (owner decision, #1231).
fn assert_the_hub_stays(app: &Headless, backs: &[bool], when: &str) {
    assert!(
        backs.iter().any(|&hub| hub) && backs.iter().all(|&hub| hub),
        "{when}: Back out of the hub keeps its page ({backs:?})"
    );
    assert!(hub_shown(app), "{when}: the hub's page is shown at the end");
}

/// In the hub's panel, choose `tab`.
fn choose_in_the_panel(app: &mut Headless, tab: &str) {
    step(app.press(&format!("id:sports-navigation-rail >> role:tab[{tab}]")));
    step(app.run_for(DELAY));
}

macro_rules! panel_and_page {
    ($name:ident, $device:expr) => {
        mod $name {
            use super::*;

            /// The hub with no video: Back stops on its page, in its panel.
            #[test]
            fn backs_out_of_the_hub_without_video_stay_on_its_page() {
                let Some(home) = sports_home!() else { return };
                let server = streams();
                let mut fixture = $device.fixture(home, &server);
                let app = &mut fixture.app;
                open_rail_item(app, "Sports hub");
                step(app.wait_for("id:sports-screen"));
                assert!(panel_and_page_agree(app, "the hub opened"));
                let backs = back_until_the_end(app, "no video");
                assert_the_hub_stays(app, &backs, "no video");
            }

            /// The owner's flow: play a live game from the hub (here in
            /// its preview), Back until the left panel.
            #[test]
            fn backs_from_a_hub_preview_stay_on_the_hub() {
                let Some(home) = sports_home!() else { return };
                let server = streams();
                let mut fixture = $device.fixture(home, &server);
                let app = &mut fixture.app;
                open_rail_item(app, "Sports hub");
                $device.play(app);
                crate::sports_ui::back_to_the_hub(app);
                step(app.wait_for("id:sports-preview"));
                assert!(panel_and_page_agree(app, "the game plays"));
                let backs = back_until_the_end(app, "preview");
                assert_the_hub_stays(app, &backs, "preview");
            }

            /// The same with the game full screen first: the first Back
            /// reaches the hub, the next ones its panel, none the guide.
            #[test]
            fn backs_from_a_full_screen_hub_game_stay_on_the_hub() {
                let Some(home) = sports_home!() else { return };
                let server = streams();
                let mut fixture = $device.fixture(home, &server);
                let app = &mut fixture.app;
                open_rail_item(app, "Sports hub");
                $device.play(app);
                step(app.run_for(DELAY));
                step(app.run_for(Duration::from_secs(12)));
                let backs = back_until_the_end(app, "full screen");
                assert_the_hub_stays(app, &backs, "full screen");
            }

            /// Then Live TV chosen in the panel shows the guide with Live TV
            /// selected, and Sports chosen again shows the hub.
            #[test]
            fn choosing_live_tv_in_the_panel_shows_the_guide_and_sports_again_the_hub() {
                let Some(home) = sports_home!() else { return };
                let server = streams();
                let mut fixture = $device.fixture(home, &server);
                let app = &mut fixture.app;
                open_rail_item(app, "Sports hub");
                $device.play(app);
                crate::sports_ui::back_to_the_hub(app);
                step(app.wait_for("id:sports-preview"));
                let backs = back_until_the_end(app, "before Live TV");
                assert_the_hub_stays(app, &backs, "before Live TV");
                choose_in_the_panel(app, "Live TV");
                step(app.wait_for_gone("id:sports-screen", WAIT));
                step(app.wait_for("id:guide-row"));
                assert!(!panel_and_page_agree(app, "Live TV chosen"));
                assert!(
                    app.screen()
                        .accessibility_state("id:navigation-rail >> role:tab[Live TV]")
                        .is_ok_and(|state| state.selected),
                    "Live TV is highlighted over the guide"
                );
                open_rail_item(app, "Sports hub");
                step(app.wait_for("id:sports-screen"));
                assert!(panel_and_page_agree(app, "Sports chosen again"));
            }
        }
    };
}
panel_and_page!(on_a_tv, Device::Tv);
panel_and_page!(on_a_desktop, Device::Desktop);
panel_and_page!(on_a_phone, Device::Phone);
panel_and_page!(on_a_tablet, Device::Tablet);

/// Choosing Sports again keeps the hub's place: the game that was played is
/// still the selected one, though it is not the first.
#[test]
fn choosing_sports_again_keeps_the_game_that_was_played() {
    let Some(home) = sports_home!() else { return };
    let server = streams();
    let mut fixture = Device::Phone.fixture(home, &server);
    let app = &mut fixture.app;
    let game = "id:sports-agenda-events >> role:button[Red Valley – Summit]";
    let before = iptv_app::player_opens(0);
    open_rail_item(app, "Sports hub");
    step(app.wait_for(game));
    wait_preferences(app);
    step(app.press(game));
    step(app.run_for(DELAY));
    wait_open(app, before);
    crate::sports_ui::back_to_the_hub(app);
    step(app.wait_for("id:sports-preview"));
    let backs = back_until_the_end(app, "second game");
    assert_the_hub_stays(app, &backs, "second game");
    choose_in_the_panel(app, "Live TV");
    step(app.wait_for_gone("id:sports-screen", WAIT));
    open_rail_item(app, "Sports hub");
    step(app.wait_for("id:sports-screen"));
    step(app.wait_for(game));
    assert!(
        app.screen().accessibility_state(game).unwrap().selected,
        "the game that was played is still the selected one"
    );
}

/// Moving the main panel's cursor onto Sports without choosing it keeps Live TV
/// the selected item, and the guide the page; choosing Sports shows the hub
/// with Sports selected in its own panel.
macro_rules! cursor_on_sports {
    ($name:ident, $device:expr) => {
        #[test]
        fn $name() {
            let Some(home) = sports_home!() else { return };
            let server = streams();
            let mut fixture = $device.fixture(home, &server);
            let app = &mut fixture.app;
            step(app.open_guide_groups());
            step(app.wait_for("id:navigation-rail >> role:tab[Live TV]"));
            step(app.press_key("left"));
            step(app.run_for(DELAY));
            let sports = "id:navigation-rail >> role:tab[Sports hub]";
            let live = "id:navigation-rail >> role:tab[Live TV]";
            // The cursor starts on Search; two steps down rest it on Sports.
            step(app.press_key("down"));
            step(app.run_for(DELAY));
            step(app.press_key("down"));
            step(app.run_for(DELAY));
            assert!(!panel_and_page_agree(app, "the cursor is on Sports"));
            assert!(!app.screen().accessibility_state(sports).unwrap().selected);
            assert!(app.screen().accessibility_state(live).unwrap().selected);
            assert!(app.screen().matches("id:guide-row").unwrap());
            step(app.press_key("enter"));
            step(app.wait_for("id:sports-screen"));
            assert!(panel_and_page_agree(app, "Sports chosen"));
            assert!(
                app.screen()
                    .accessibility_state("id:sports-navigation-rail >> role:tab[Sports hub]")
                    .unwrap()
                    .selected
            );
        }
    };
}
cursor_on_sports!(
    on_a_tv_the_cursor_on_sports_keeps_live_tv_selected,
    Device::Tv
);
cursor_on_sports!(
    on_a_desktop_the_cursor_on_sports_keeps_live_tv_selected,
    Device::Desktop
);

/// Live TV shows only when chosen in the left panel: a section chosen there
/// (here Settings) opens over the hub, and Back from it returns to the hub's
/// page with Sports selected, the game still playing.
macro_rules! section_from_the_panel {
    ($name:ident, $device:expr) => {
        #[test]
        fn $name() {
            let Some(home) = sports_home!() else { return };
            let server = streams();
            let mut fixture = $device.fixture(home, &server);
            let app = &mut fixture.app;
            open_rail_item(app, "Sports hub");
            $device.play(app);
            crate::sports_ui::back_to_the_hub(app);
            step(app.wait_for("id:sports-preview"));
            choose_in_the_panel(app, "Settings");
            step(app.wait_for("id:settings-content"));
            step(app.back());
            step(app.wait_for_gone("id:settings-content", WAIT));
            assert!(
                panel_and_page_agree(app, "back from Settings"),
                "Back from Settings returns to the hub's page"
            );
            assert!(iptv_app::player_has_source(0), "the game plays on");
        }
    };
}
section_from_the_panel!(
    on_a_tv_back_from_a_section_chosen_in_the_panel_returns_to_the_hub,
    Device::Tv
);
section_from_the_panel!(
    on_a_phone_back_from_a_section_chosen_in_the_panel_returns_to_the_hub,
    Device::Phone
);

/// The corner Back button is never a dead button: the first tap shows the
/// hub's panel and takes the button away, as the device's Back does.
macro_rules! corner_back {
    ($name:ident, $device:expr) => {
        #[test]
        fn $name() {
            let Some(home) = sports_home!() else { return };
            let server = streams();
            let mut fixture = $device.fixture(home, &server);
            let app = &mut fixture.app;
            open_rail_item(app, "Sports hub");
            $device.play(app);
            crate::sports_ui::back_to_the_hub(app);
            step(app.wait_for("id:sports-corner-back"));
            step(app.press("id:sports-corner-back"));
            step(app.wait_for_gone("id:sports-corner-back", WAIT));
            assert!(panel_and_page_agree(app, "after the corner Back"));
            assert!(
                app.screen()
                    .accessibility_state("id:sports-navigation-rail >> role:tab[Sports hub]")
                    .unwrap()
                    .selected
            );
        }
    };
}
corner_back!(
    on_a_phone_the_corner_back_is_not_a_dead_button,
    Device::Phone
);
corner_back!(
    on_a_tablet_the_corner_back_is_not_a_dead_button,
    Device::Tablet
);

/// A game still starting in the hub (the player has not said `ready`) when the
/// viewer chooses Live TV in the hub's panel: when `ready` arrives the video is
/// Live TV's, so Back from full screen lands on the guide, not the hub. The
/// late Started reply used to undo the release (#1231).
#[test]
fn a_late_ready_after_live_tv_is_chosen_does_not_give_the_video_back_to_the_hub() {
    let Some(home) = sports_home!() else { return };
    let server = streams();
    let mut fixture = fixture(home, &server, |config| config.environment.idiom = Idiom::Tv);
    let app = &mut fixture.app;
    let before = iptv_app::player_opens(0);
    open_rail_item(app, "Sports hub");
    wait_text(app, "sports-focused-event", CURRENT_GAME);
    wait_preferences(app);
    // From the menu, the hub stays until the game is ready.
    step(app.press_key("m"));
    step(app.press("id:menu-panel >> role:menuitem[/^Local B/]"));
    step(app.run_for(DELAY));
    step(app.wait_outside("the game's source opens", WAIT, || {
        iptv_app::player_opens(0) > before
    }));
    // No `ready` yet: the start is in flight.
    step(app.wait_for("id:sports-preview"));
    choose_in_the_panel(app, "Live TV");
    step(app.wait_for_gone("id:sports-screen", WAIT));
    step(app.wait_for("id:guide-preview"));
    // The late Started reply.
    crate::cov_data_player::send(app, "state", serde_json::json!({ "state": "ready" }));
    step(app.run_for(DELAY));
    assert!(
        !hub_shown(app),
        "the late ready does not bring the hub back"
    );
    step(app.press("id:guide-preview"));
    step(app.run_for(DELAY));
    assert!(
        !leave_the_video(app, Leave::Back),
        "after Live TV, a late ready must not make Back return to the hub"
    );
    step(app.wait_for("id:guide-preview"));
}
