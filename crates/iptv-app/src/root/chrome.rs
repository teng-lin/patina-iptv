//! Root coordinator for [`ChromeStore`].

use std::rc::Rc;

use nsh_core::prelude::*;

use crate::kit::facts::{InputFacts, Kit, SettingsFacts, ThemeFacts};
use crate::kit::overlay::Overlay;
use crate::kit::ui_kit;
use crate::shell::{desktop, startup_view};
pub(crate) use crate::stores::chrome::{ChromeCommand, ChromeHooks, ChromeStore};
use crate::stores::window::WindowSet;
use crate::theme::Theme;
#[cfg(feature = "test-support")]
use crate::wiring::performance_probe;
use crate::{Input, Stats, ViewMode};

pub(crate) fn build_chrome_store(owner: Owner, settings: SettingsFacts) -> ChromeStore {
    let hooks = ChromeHooks {
        quit_confirm_choose: Rc::new(move |choice| desktop::quit_confirm::choose(owner, choice)),
        recovery_activate: Rc::new(move |action| startup_view::activate_action(owner, action)),
        recovery_cancel_fresh: Rc::new(move || startup_view::cancel_fresh(owner)),
        recovery_confirm_fresh: Rc::new(move || startup_view::confirm_fresh(owner)),
        recovery_covered: Rc::new(move || {
            Overlay::StoreStartupFailure.accessibility_covered(owner)
        }),
    };
    ChromeStore::new(settings, hooks)
}

fn store(owner: Owner) -> Option<ChromeStore> {
    owner.run(WindowSet::lookup).chrome()
}

pub(crate) fn kit(owner: Owner) -> Kit {
    let theme = crate::root::shared::theme_facts(owner)
        .unwrap_or_else(|| ThemeFacts::new(signal(Theme::default())));
    let input = store(owner)
        .map(|s| s.input_facts())
        .unwrap_or_else(|| InputFacts::new(signal(Input::Keys)));
    Kit::new(theme, input)
}

pub(crate) fn input(owner: Owner) -> Input {
    store(owner).map_or(Input::Keys, |s| s.input())
}

pub(crate) fn input_untracked(owner: Owner) -> Input {
    store(owner).map_or(Input::Keys, |s| s.input_untracked())
}

pub(crate) fn keys_shown(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.keys_shown())
}

pub(crate) fn back_controls(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.back_controls())
}

pub(crate) fn mode(owner: Owner) -> ViewMode {
    store(owner).map_or(ViewMode::Guide, |s| s.mode())
}

/// Whether Back in the guide returns to the video playing behind it.
pub(crate) fn back_returns_to_video(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.back_returns_to_video())
        && crate::root::player::can_return(owner)
}

pub(crate) fn mode_untracked(owner: Owner) -> ViewMode {
    untracked(|| mode(owner))
}

pub(crate) fn stats(owner: Owner) -> Stats {
    store(owner).map(|s| s.stats()).unwrap_or_default()
}

pub(crate) fn is_alive(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.is_alive())
}

#[cfg(feature = "test-support")]
pub(crate) fn performance_untracked(owner: Owner) -> Option<performance_probe::Probe> {
    store(owner).and_then(|s| s.performance_untracked())
}

#[cfg(feature = "test-support")]
pub(crate) fn record_performance_render(owner: Owner, token: u64) -> bool {
    store(owner).is_some_and(|s| s.record_performance_render(token))
}

pub(crate) fn quit_confirm(owner: Owner) -> Option<desktop::quit_confirm::Choice> {
    store(owner).and_then(|s| s.quit_confirm())
}

pub(crate) fn quit_confirm_untracked(owner: Owner) -> Option<desktop::quit_confirm::Choice> {
    store(owner).and_then(|s| s.quit_confirm_untracked())
}

pub(crate) fn store_startup_failure(owner: Owner) -> Option<startup_view::StoreFailure> {
    store(owner).and_then(|s| s.store_startup_failure())
}

pub(crate) fn store_startup_failure_untracked(owner: Owner) -> Option<startup_view::StoreFailure> {
    store(owner).and_then(|s| s.store_startup_failure_untracked())
}

pub(crate) fn has_store_startup_failure(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.has_store_startup_failure())
}

pub(crate) fn store_failure_scroll(owner: Owner) -> ui_kit::FocusScroll {
    store(owner)
        .map(|s| s.store_failure_scroll())
        .unwrap_or_else(ui_kit::FocusScroll::new)
}

pub(crate) fn back_guard_armed(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.back_guard_armed())
}

pub(crate) fn back_guard_armed_reactive(owner: Owner) -> bool {
    store(owner).is_some_and(|s| s.back_guard_armed_reactive())
}

pub(crate) fn expire_back_guard(owner: Owner, now_ms: u64) -> bool {
    store(owner).is_some_and(|s| s.expire_back_guard(now_ms))
}

pub(crate) fn take_back_guard(owner: Owner, now_ms: u64) -> bool {
    store(owner).is_some_and(|s| s.take_back_guard(now_ms))
}

pub(crate) fn exit_deadline(owner: Owner) -> Option<u64> {
    store(owner).and_then(|s| s.exit_deadline())
}

pub(crate) fn exit_deadline_untracked(owner: Owner) -> Option<u64> {
    untracked(|| exit_deadline(owner))
}

pub(crate) fn apply(owner: Owner, cmd: ChromeCommand) {
    if let Some(store) = store(owner) {
        store.apply(cmd);
    }
}

/// A foreground UI surface color: clear in guide/full-screen modes, tinted
/// in overlay mode according to `appearance.ui_transparency`.
pub(crate) fn surface(owner: Owner, rgb_hex: u32) -> Rgba {
    let alpha = match mode(owner) {
        ViewMode::Overlay => {
            crate::theme::overlay_alpha(&crate::wiring::settings_wiring::read(owner))
        }
        ViewMode::Guide | ViewMode::Fullscreen => 0x00,
    };
    crate::tint(rgb_hex, alpha)
}

/// Run caller-specific cleanup while the player is still fullscreen.
/// Return whether this command was admitted without subscribing to the mode.
pub(crate) fn return_to_browse_from_fullscreen(owner: Owner, before: impl FnOnce()) -> bool {
    if mode_untracked(owner) != ViewMode::Fullscreen {
        return false;
    }
    before();
    apply(
        owner,
        ChromeCommand::ApplyMode(crate::kit::mode::Action::ReturnToBrowse),
    );
    true
}

/// Touch activity from a touch-zap control (swipe commit, play bar, or chooser
/// zap row): notes browse activity and applies `UseLastPress` without cancelling
/// pending zap or claiming a guide row.
pub(crate) fn touch_zap_touched(owner: Owner) {
    crate::playback::browse_playback::activity(owner);
    apply(owner, ChromeCommand::UseLastPress);
}

#[cfg(test)]
mod return_to_browse_tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;
    use crate::kit::mode::Action;
    use crate::stores::shared::SharedStore;
    use crate::stores::window::FixtureStores;

    #[test]
    fn return_to_browse_from_fullscreen_transitions_only_fullscreen_without_subscribing() {
        crate::stores::fakes::playback_controllers_tests::run_headless_async(|_| {
            Box::pin(async {
                let (owner, ()) = nsh_core::element::create_root(|| {
                    let shared = SharedStore::new();
                    let chrome = ChromeStore::new(shared.settings_facts(), ChromeHooks::default());
                    FixtureStores::default().with(chrome).provide();
                });

                // Guide: no transition.
                assert_eq!(mode_untracked(owner), ViewMode::Guide);
                assert!(!return_to_browse_from_fullscreen(owner, || panic!(
                    "unexpected cleanup"
                )));
                assert_eq!(mode_untracked(owner), ViewMode::Guide);

                // Untracked check: an effect calling the guard while in Guide must not subscribe to mode.
                let effect_runs = Rc::new(Cell::new(0usize));
                let runs = Rc::clone(&effect_runs);
                owner.run(move || {
                    effect(move || {
                        let _ = return_to_browse_from_fullscreen(owner, || {
                            panic!("unexpected cleanup")
                        });
                        runs.set(runs.get() + 1);
                    });
                });
                assert_eq!(effect_runs.get(), 1);

                // Negative control: Overlay mode must not be clobbered into Guide.
                apply(
                    owner,
                    ChromeCommand::ApplyMode(Action::Restore(ViewMode::Overlay)),
                );
                assert_eq!(mode_untracked(owner), ViewMode::Overlay);
                assert!(!return_to_browse_from_fullscreen(owner, || panic!(
                    "unexpected cleanup"
                )));
                assert_eq!(mode_untracked(owner), ViewMode::Overlay);

                // Fullscreen: transitions to Guide and returns true once.
                apply(owner, ChromeCommand::ApplyMode(Action::EnterFullscreen));
                assert_eq!(mode_untracked(owner), ViewMode::Fullscreen);
                assert!(return_to_browse_from_fullscreen(owner, || {
                    assert_eq!(mode_untracked(owner), ViewMode::Fullscreen);
                }));
                assert_eq!(mode_untracked(owner), ViewMode::Guide);
                assert!(!return_to_browse_from_fullscreen(owner, || panic!(
                    "unexpected cleanup"
                )));

                // Still no reactive re-run from mode changes.
                assert_eq!(effect_runs.get(), 1);

                owner.dispose();
            })
        });
    }

    #[test]
    fn return_to_browse_from_fullscreen_handles_missing_and_disposed_owners() {
        crate::stores::fakes::playback_controllers_tests::run_headless_async(|_| {
            Box::pin(async {
                // Missing ChromeStore: false, no panic.
                let (empty, ()) = nsh_core::element::create_root(|| {
                    FixtureStores::default().provide();
                });
                assert!(!return_to_browse_from_fullscreen(empty, || panic!(
                    "unexpected cleanup"
                )));
                empty.dispose();

                // Disposed owner: false, no panic, store untouched.
                let (disposed, chrome) = nsh_core::element::create_root(|| {
                    let shared = SharedStore::new();
                    let chrome = ChromeStore::new(shared.settings_facts(), ChromeHooks::default());
                    FixtureStores::default().with(chrome).provide();
                    chrome
                });
                apply(disposed, ChromeCommand::ApplyMode(Action::EnterFullscreen));
                assert_eq!(untracked(|| chrome.mode()), ViewMode::Fullscreen);
                disposed.dispose();
                assert!(!return_to_browse_from_fullscreen(disposed, || panic!(
                    "unexpected cleanup"
                )));
            })
        });
    }

    #[test]
    fn touch_zap_touched_applies_use_last_press_without_panels_store() {
        use iptv_presentation::input_mode::InputMode;

        crate::stores::fakes::playback_controllers_tests::run_headless_async(|_| {
            Box::pin(async {
                let (owner, chrome) = nsh_core::element::create_root(|| {
                    let shared = SharedStore::new();
                    let chrome = ChromeStore::new(shared.settings_facts(), ChromeHooks::default());
                    FixtureStores::default().with(chrome).provide();
                    chrome
                });
                apply(owner, ChromeCommand::SetInput(InputMode::Keys));
                assert_eq!(input_untracked(owner), InputMode::Keys);
                apply(owner, ChromeCommand::SetLastPress(InputMode::Pointer));

                // Works with only ChromeStore mounted (no PanelsStore needed).
                touch_zap_touched(owner);
                assert_eq!(input_untracked(owner), InputMode::Pointer);

                // Disposed owner teardown path is a safe no-op.
                apply(owner, ChromeCommand::SetLastPress(InputMode::Keys));
                owner.dispose();
                touch_zap_touched(owner);
                let _ = chrome;
            })
        });
    }
}
