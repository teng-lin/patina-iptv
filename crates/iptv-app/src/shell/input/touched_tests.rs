//! Focused tests and negative controls for `shell::input::touched`.

#[cfg(test)]
mod tests {
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    use iptv_presentation::browse_playback::{Surface as BrowseSurface, Target as ZapTarget};
    use iptv_presentation::lists::{ChannelList, Opening};
    use nsh_core::prelude::*;

    use super::super::touched;
    use crate::Input;
    use crate::kit::overlay::Overlay;
    use crate::kit::play_signal::PlaySignal;
    use crate::stores::fakes::parental::{FakeParentalPort, FakeParentalState};
    use crate::stores::guide::{GuideCommand, GuideHooks, GuideStore};
    use crate::stores::parental::{ParentalHooks, ParentalStore};
    use crate::stores::player::{PlayerCommand, PlayerHooks, PlayerListener, PlayerStore};
    use crate::stores::ports::{BoxFuture, KeyboardPort, NoticePort, StoreNotice, TaskPort};
    use crate::stores::window::FixtureStores;

    struct TouchFixture {
        owner: Owner,
        guide: GuideStore,
        player: PlayerStore,
        parental: ParentalStore,
    }

    struct ReadyTasks;
    impl TaskPort for ReadyTasks {
        fn spawn(&self, mut task: BoxFuture<()>) {
            assert!(matches!(
                task.as_mut().poll(&mut Context::from_waker(Waker::noop())),
                Poll::Ready(())
            ));
        }
    }

    struct NoopNotices;
    impl NoticePort for NoopNotices {
        fn notify(&self, _notice: StoreNotice) {}
    }

    struct NoopKeyboard;
    impl KeyboardPort for NoopKeyboard {
        fn dismiss_keyboard(&self) {}
    }

    fn make_touch_fixture() -> TouchFixture {
        let parental_state = Rc::new(FakeParentalState::default());
        parental_state.has_pin.set(true);
        let (owner, (guide, player, parental)) = nsh_core::element::create_root(|| {
            let shared = crate::stores::shared::SharedStore::new();
            let chrome =
                crate::root::chrome::build_chrome_store(Owner::current(), shared.settings_facts());
            let guide = GuideStore::new(
                Rc::new(ChannelList::new(0, vec![0, 1])),
                GuideHooks::default(),
            );
            let player = PlayerStore::new(
                0,
                PlaySignal::new(),
                signal(None),
                signal(None),
                signal(None),
                signal(None),
                signal(None),
                PlayerHooks {
                    surface_rect: Rc::new(|_| (0.0, 0.0, 0.0, 0.0)),
                    source_prop: Rc::new(|_| None),
                    surface_paused: Rc::new(|_| false),
                    surface_seek: Rc::new(|_| None),
                    picture_size: Rc::new(|_| String::new()),
                    video_track: Rc::new(|_| String::new()),
                    audio_track: Rc::new(|_| String::new()),
                    text_track: Rc::new(|_| String::new()),
                    surface_volume: Rc::new(|_| 100),
                    surface_muted: Rc::new(|_| false),
                    surface_audio_delay: Rc::new(|_| 0),
                    surface_pip: Rc::new(|_| None),
                    on_native_event: Rc::new(|_, _| {}),
                    listener: PlayerListener::default(),
                },
            );
            let parental = ParentalStore::new(
                FakeParentalPort {
                    state: Rc::clone(&parental_state),
                },
                ReadyTasks,
                NoopNotices,
                NoopKeyboard,
                ParentalHooks::default(),
            );
            FixtureStores::default()
                .with(chrome)
                .with(guide)
                .with(player)
                .with(parental)
                .with(crate::root::external_player::build_external_player_store())
                .with(shared)
                .provide();
            (guide, player, parental)
        });

        crate::root::chrome::apply(
            owner,
            crate::root::chrome::ChromeCommand::SetExitDeadline(Some(5_000)),
        );
        crate::root::chrome::apply(
            owner,
            crate::root::chrome::ChromeCommand::SetInput(Input::Keys),
        );
        crate::root::chrome::apply(
            owner,
            crate::root::chrome::ChromeCommand::SetLastPress(Input::Touch),
        );
        guide.command(GuideCommand::RestoreCatalog {
            list: Rc::new(ChannelList::new(0, vec![0, 1])),
            focus: Default::default(),
            default_row: false,
            opening: Opening::Favorites,
        });
        player.command(PlayerCommand::SchedulePendingZap {
            target: ZapTarget {
                channel: iptv_core::live::ChannelTarget {
                    key: "ch-1".to_owned(),
                    identity: None,
                },
                source: Some(1),
                surface: BrowseSurface::Player,
            },
            touch: false,
        });

        TouchFixture {
            owner,
            guide,
            player,
            parental,
        }
    }

    #[test]
    fn touched_runs_full_cleanup_outside_pin_and_preserves_handoff_and_row_under_pin() {
        crate::stores::fakes::playback_controllers_tests::run_headless_async(|_| {
            Box::pin(async {
                // PIN overlay active: exit deadline, pending zap, and input mode still update,
                // while pending external handoff and unclaimed guide row are preserved.
                let pin_fx = make_touch_fixture();
                pin_fx.parental.manage();
                assert_eq!(
                    crate::wiring::navigation::top_overlay(pin_fx.owner),
                    Some(Overlay::Parental)
                );
                let req_before = crate::root::external_player::request(pin_fx.owner);
                touched(pin_fx.owner);
                assert_eq!(
                    crate::root::chrome::exit_deadline_untracked(pin_fx.owner),
                    None
                );
                assert_eq!(pin_fx.player.pending_zap_untracked(), None);
                assert_eq!(
                    crate::root::chrome::input_untracked(pin_fx.owner),
                    Input::Touch
                );
                assert_eq!(
                    crate::root::external_player::request(pin_fx.owner),
                    req_before,
                    "touch under PIN overlay must not cancel pending external handoff"
                );
                assert_eq!(
                    pin_fx.guide.defaults().1,
                    Opening::Favorites,
                    "touch under PIN overlay must not claim the guide row"
                );
                pin_fx.owner.dispose();

                // Negative control (no PIN overlay): all cleanup effects run including
                // external handoff cancellation and guide row claim.
                let normal_fx = make_touch_fixture();
                assert_eq!(
                    crate::wiring::navigation::top_overlay(normal_fx.owner),
                    None
                );
                let req_before = crate::root::external_player::request(normal_fx.owner);
                touched(normal_fx.owner);
                assert_eq!(
                    crate::root::chrome::exit_deadline_untracked(normal_fx.owner),
                    None
                );
                assert_eq!(normal_fx.player.pending_zap_untracked(), None);
                assert_eq!(
                    crate::root::chrome::input_untracked(normal_fx.owner),
                    Input::Touch
                );
                assert_eq!(
                    crate::root::external_player::request(normal_fx.owner),
                    req_before + 1,
                    "normal touch must cancel pending external handoff"
                );
                assert_eq!(
                    normal_fx.guide.defaults().1,
                    Opening::Settled,
                    "normal touch must claim the guide row"
                );
                normal_fx.owner.dispose();
            })
        });
    }

    #[test]
    fn touched_isolates_independent_windows_and_tolerates_missing_or_disposed_owners() {
        crate::stores::fakes::playback_controllers_tests::run_headless_async(|_| {
            Box::pin(async {
                let win1 = make_touch_fixture();
                let win2 = make_touch_fixture();
                let req1 = crate::root::external_player::request(win1.owner);
                let req2 = crate::root::external_player::request(win2.owner);

                touched(win2.owner);

                // win2 updated.
                assert_eq!(
                    crate::root::chrome::exit_deadline_untracked(win2.owner),
                    None
                );
                assert_eq!(win2.player.pending_zap_untracked(), None);
                assert_eq!(
                    crate::root::chrome::input_untracked(win2.owner),
                    Input::Touch
                );
                assert_eq!(crate::root::external_player::request(win2.owner), req2 + 1);
                assert_eq!(win2.guide.defaults().1, Opening::Settled);

                // win1 completely untouched.
                assert_eq!(
                    crate::root::chrome::exit_deadline_untracked(win1.owner),
                    Some(5_000)
                );
                assert!(win1.player.pending_zap_untracked().is_some());
                assert_eq!(
                    crate::root::chrome::input_untracked(win1.owner),
                    Input::Keys
                );
                assert_eq!(crate::root::external_player::request(win1.owner), req1);
                assert_eq!(win1.guide.defaults().1, Opening::Favorites);

                // Disposed and empty owners are safe no-ops.
                win2.owner.dispose();
                touched(win2.owner);
                win1.owner.dispose();

                let (empty, ()) = nsh_core::element::create_root(|| {
                    FixtureStores::default().provide();
                });
                touched(empty);
                empty.dispose();
            })
        });
    }
}
