//! Adapter for the core's cancelable live-preview policy.
use crate::{Playback, ViewMode};
use iptv_core::capabilities::{FormFactor, Host};
use iptv_core::guide::Airing;
use iptv_nav::Context;
use iptv_presentation::browse_playback::{Effect, Policy, Surface, Target};
use iptv_presentation::channel_list::ListPane;
use iptv_settings::{Settings, keys};
use nsh_core::prelude::*;
use std::time::Duration;

fn current(ui: nsh_core::prelude::Owner) -> Option<Target> {
    crate::root::shared::guide_data(ui);
    let context = crate::wiring::navigation::input_context(&ui);
    if let Some(target) = crate::root::player::pending_zap(ui)
        && matches!(
            context,
            Context::Player | Context::Controls | Context::ChannelList
        )
        && target.source == crate::root::shared::library_shown(ui).map(|s| s.0)
    {
        return Some(target);
    }
    let (ch, surface) = match context {
        Context::ChannelList if !crate::playback::multiview::picking(ui) => {
            let c = crate::root::channels_list::state(ui)?;
            if c.pane != ListPane::Channels {
                return None;
            }
            (crate::root::guide::list_channel(ui, c.row)?, Surface::List)
        }
        Context::Guide
            if crate::root::chrome::mode(ui) != ViewMode::Fullscreen
                && crate::root::guide::focus_pane(ui) == iptv_presentation::guide::Pane::Guide =>
        {
            let v = crate::guide::lists::view(ui);
            let focus = crate::root::guide::focus(ui);
            let live = focus.program(&v).airing(focus.now) == Airing::Live;
            let ch = crate::guide::lists::focused_channel(ui)?;
            // A pan from the live program moves the focus along the row
            // without leaving the channel: a waiting choice stays, and
            // panning back starts no preview again.
            if !live {
                let key = crate::wiring::runtime_owner::schedule().channel_key(ch)?;
                let held = crate::root::guide::pan_anchor(ui)
                    .as_ref()
                    .is_some_and(|a| a.holds(&key, &focus));
                if !held {
                    return None;
                }
            }
            (
                ch,
                if crate::root::chrome::mode(ui) == ViewMode::Overlay {
                    Surface::Overlay
                } else {
                    Surface::Guide
                },
            )
        }
        _ => return None,
    };
    Some(Target {
        key: crate::wiring::runtime_owner::schedule().channel_key(ch)?,
        source: crate::root::shared::library_shown(ui).map(|s| s.0),
        surface,
    })
}
/// Handhelds need connected keys before guide autoplay and its delay
/// apply. Desktops and TVs keep them regardless of the input report.
pub(crate) fn autoplay_supported(host: Host) -> bool {
    !crate::wiring::device::handheld(host.form_factor)
        || crate::kit::input::keys_for(host).is_some()
}

/// Whether choosing a channel in the guide over the video or in the
/// channel list keeps it open (`guide.after_choosing`) on a device of
/// `form_factor`. A phone or a tablet always goes full screen. The guide's
/// preview layout does not ask: there the first choice tunes the preview,
/// and choosing the playing channel goes full screen (`browse_playback`).
fn stays_after_choosing(s: &Settings, form_factor: FormFactor) -> bool {
    !crate::wiring::device::handheld(form_factor)
        && s.choice(keys::GUIDE_AFTER_CHOOSING, &iptv_settings::Target::Global) == "stay"
}

/// `guide.fullscreen_timeout` on a device of `form_factor`, in ms: a
/// TV's only; elsewhere 0 (never).
fn fullscreen_timeout_ms(s: &Settings, form_factor: FormFactor) -> u64 {
    if form_factor == FormFactor::Tv {
        u64::try_from(s.duration_ms(keys::FULLSCREEN_TIMEOUT, &iptv_settings::Target::Global))
            .unwrap_or(0)
    } else {
        0
    }
}

fn policy(owner: Owner, surface: Option<Surface>) -> Policy {
    let s = crate::wiring::settings_wiring::read(owner);
    let at = &iptv_settings::Target::Global;
    // The form factor only: a resized window changes nothing here.
    let host = crate::wiring::device::host();
    let form_factor = host.form_factor;
    Policy {
        // Off while its row is not offered (a phone or a tablet with no
        // keyboard or D-pad, #280), whatever is stored.
        autoplay: surface != Some(Surface::Player)
            && s.bool(keys::AUTOPLAY, at)
            && autoplay_supported(host),
        delay_ms: s.duration_ms(keys::SWITCH_DELAY, at).max(0) as u64,
        fullscreen_ms: if surface == Some(Surface::Player) {
            0
        } else {
            fullscreen_timeout_ms(&s, form_factor)
        },
        // The preview layout decides on every device (d77033af): the first
        // choice tunes the preview, choosing the playing channel again goes
        // full screen. The guide over the video and the channel list
        // follow `guide.after_choosing`.
        stay: match surface {
            Some(Surface::Guide | Surface::Player) => true,
            _ => stays_after_choosing(&s, form_factor),
        },
    }
}
/// Holds guide autoplay on the focused channel until the viewer moves to
/// another one: the main window closed while recordings run (nothing may
/// start playing in the hidden window, nor when it shows again), or a
/// right-click or long press moved the focus to open a menu (`menu_view`).
pub fn hold(ui: nsh_core::prelude::Owner) {
    let focused = untracked(|| current(ui)).map(|t| t.key);
    crate::root::guide::command(ui, crate::root::guide::GuideCommand::HoldAutoplay(focused));
}

/// `policy`, with autoplay off while it is held on `target`; moving to
/// another target releases the hold. Autoplay also waits for the stored
/// library: the placeholder guide shown until the startup read returns
/// has no streams, and tuning it would skip "Play the last channel on
/// start" (#453).
fn policy_for(ui: nsh_core::prelude::Owner, target: Option<&Target>) -> Policy {
    let mut p = policy(ui, target.map(|t| t.surface));
    if !crate::root::shared::library_catalog_shown(ui) {
        p.autoplay = false;
    }
    let key = target.map(|t| t.key.clone());
    match crate::root::guide::autoplay_held(ui) {
        Some(held) if held == key || key.is_none() => p.autoplay = false,
        Some(_) => untracked(|| {
            crate::root::guide::command(ui, crate::root::guide::GuideCommand::ClearAutoplayHold)
        }),
        None => {}
    }
    p
}
fn sync(ui: nsh_core::prelude::Owner) {
    let target = current(ui);
    let p = policy_for(ui, target.as_ref());
    let now = crate::root::shared::now_ms(ui);
    crate::root::guide::command(
        ui,
        crate::root::guide::GuideCommand::BrowseFocus {
            target,
            policy: p,
            now_ms: now,
            playing_live_key: None,
        },
    );
}
/// A touch or mouse drag in the guide or a list crossed the drag
/// threshold: a preview waiting to start is canceled; a tap's choice
/// still plays (`BrowsePlayback::dragged`).
pub fn dragged(ui: nsh_core::prelude::Owner) {
    crate::root::guide::command(ui, crate::root::guide::GuideCommand::BrowseDragged);
    activity(ui);
}
/// The touches on `list` (the guide's rows, the channel list): a finger
/// that crosses the drag threshold is a drag ([`dragged`]) even where the
/// list cannot scroll (at its top, dragging down), whose platform view may
/// then report no scroll drag at all.
pub fn watch_drags<E: Interactive>(list: E, ui: nsh_core::prelude::Owner) -> E {
    let watch = stored(iptv_presentation::guide::timeline::Threshold::default());
    list.on_touch(move |e: &nsh_core::TouchEvent| {
        // The first finger down is followed by its id; others are ignored.
        for p in e.points.iter().filter(|p| p.changed) {
            let (id, x, y) = (p.id, p.page.x.0, p.page.y.0);
            let drag = match e.phase {
                nsh_core::TouchPhase::Start => {
                    watch.with(|w| w.down(id, x, y));
                    false
                }
                nsh_core::TouchPhase::Move => watch.with(|w| w.moved(id, x, y)),
                // A scroll view around the list took a moving finger over
                // (Android intercepts a drag past its own slop, at the
                // list's end too): a drag as well. A still finger's cancel
                // (a dialog, the system) is none.
                nsh_core::TouchPhase::Cancel => watch.with(|w| w.canceled(id, x, y)),
                nsh_core::TouchPhase::End => {
                    watch.with(|w| w.up(id));
                    false
                }
            };
            if drag {
                dragged(ui);
            }
        }
    })
}
pub fn activity(ui: nsh_core::prelude::Owner) {
    crate::root::guide::command(
        ui,
        crate::root::guide::GuideCommand::BrowseActivity(crate::root::shared::now_ms(ui)),
    );
    arm(ui);
}
pub fn select(ui: nsh_core::prelude::Owner) {
    // A choice hands playback to the viewer once it plays (`Ui::play`):
    // one a guard refuses changes nothing (`interruption.rs`).
    sync(ui);
    crate::root::guide::command(
        ui,
        crate::root::guide::GuideCommand::BrowseSelect(crate::root::shared::now_ms(ui)),
    );
    run(ui);
}
fn run(ui: nsh_core::prelude::Owner) {
    // Revalidate at callback time, before using a queued identity.
    sync(ui);
    let effect = crate::root::guide::browse_tick(ui, crate::root::shared::now_ms(ui));
    match effect {
        Some(Effect::Tune {
            target,
            fullscreen,
            chosen,
        }) => {
            if let Some(channel) = crate::guide::favorites::channel_of(&target.key)
                && crate::playback::player::allow_guide_channel(channel)
            {
                if chosen && crate::playback::external_player::maybe_open(ui, channel, None) {
                    crate::root::player::command(
                        ui,
                        crate::root::player::PlayerCommand::SetPendingZap(None),
                    );
                    return;
                }
                if !playing_live(ui, channel) {
                    let state = crate::root::guide::browse_playback_untracked(ui);
                    crate::playback::player::play(ui, channel, Playback::Live);
                    crate::root::guide::command(
                        ui,
                        crate::root::guide::GuideCommand::SetBrowsePlayback(state),
                    );
                }
                if target.surface == Surface::Player {
                    crate::root::player::command(
                        ui,
                        crate::root::player::PlayerCommand::SetPendingZap(None),
                    );
                    crate::guide::lists::show_channel(ui, channel);
                    let list = crate::root::guide::list_rc_untracked(ui);
                    crate::root::channels_list::follow(ui, channel, &list);
                    // A touch's zap always shows its banner (#285).
                    let touched = crate::root::player::touch_zapped_untracked(ui);
                    if touched {
                        crate::root::player::command(
                            ui,
                            crate::root::player::PlayerCommand::SetTouchZapped(false),
                        );
                    }
                    if crate::root::chrome::mode_untracked(ui) == ViewMode::Fullscreen
                        && (crate::wiring::settings::flag(keys::INFO_ON_SWITCH)
                            || (touched && !untracked(|| crate::playback::play_bar::shows(ui))))
                    {
                        crate::root::panels::show_playing(ui);
                    }
                } else if fullscreen {
                    full(ui);
                } else if playing_live(ui, channel) {
                    crate::root::guide::command(
                        ui,
                        crate::root::guide::GuideCommand::BrowsePlaying {
                            key: target.key.clone(),
                            now_ms: crate::root::shared::now_ms(ui),
                        },
                    );
                }
            } else if target.surface == Surface::Player {
                crate::root::player::command(
                    ui,
                    crate::root::player::PlayerCommand::SetPendingZap(None),
                );
            }
        }
        Some(Effect::Fullscreen) => {
            if let Some(channel) =
                current(ui).and_then(|t| crate::guide::favorites::channel_of(&t.key))
                && playing_live(ui, channel)
                && crate::wiring::runtime_owner::schedule().channel_block(channel)
                    == iptv_core::organization::Block::None
            {
                full(ui);
            }
        }
        None => {}
    }
    arm(ui);
}
fn playing_live(owner: Owner, channel: usize) -> bool {
    crate::root::player::playing_untracked(owner) == Some(channel)
        && crate::root::player::playback_untracked(owner) == Playback::Live
}

fn full(ui: nsh_core::prelude::Owner) {
    if crate::root::channels_list::is_open(ui) {
        crate::root::channels_list::close(ui);
    }
    crate::root::chrome::apply(
        ui,
        crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::EnterFullscreen),
    );
    crate::root::panels::show_playing(ui);
}
fn arm(ui: nsh_core::prelude::Owner) {
    if let Some(at) = crate::root::guide::browse_deadline_untracked(ui) {
        drop(set_timeout(
            Duration::from_millis(at.saturating_sub(crate::root::shared::now_ms(ui))),
            move || {
                // Input may have extended this deadline; old timers do nothing.
                if crate::root::guide::browse_deadline_untracked(ui)
                    .is_some_and(|at| crate::root::shared::now_ms(ui) >= at)
                {
                    run(ui);
                }
            },
        ));
    }
}
pub fn bind(ui: nsh_core::prelude::Owner) {
    // A pan's anchor ends once the focus moves anywhere it does not hold
    // (keys, a tap, another list, a zap): coming back later is no pan.
    effect(move || {
        let focus = crate::root::guide::focus(ui);
        let _ = crate::root::guide::list_len(ui);
        let channel = untracked(|| crate::guide::lists::focused_channel(ui))
            .and_then(|ch| crate::wiring::runtime_owner::schedule().channel_key(ch));
        let stale = crate::root::guide::pan_anchor_untracked(ui)
            .is_some_and(|a| channel.as_deref().is_none_or(|c| !a.holds(c, &focus)));
        if stale {
            crate::root::guide::command(ui, crate::root::guide::GuideCommand::SetPanAnchor(None));
        }
    });
    effect(move || {
        let target = current(ui);
        let p = policy_for(ui, target.as_ref());
        let playing = crate::root::player::playing(ui)
            .and_then(|c| crate::wiring::runtime_owner::schedule().channel_key(c));
        let live = crate::root::player::playback(ui) == Playback::Live;
        untracked(|| {
            crate::root::guide::command(
                ui,
                crate::root::guide::GuideCommand::BrowseFocus {
                    target,
                    policy: p,
                    now_ms: crate::root::shared::now_ms(ui),
                    playing_live_key: live.then_some(playing).flatten(),
                },
            );
            arm(ui);
        });
    });
}

/// The channel a full-screen zap waits to tune (`guide.switch_delay`):
/// the banner and the play bar name it at once.
pub(crate) fn pending_channel(ui: nsh_core::prelude::Owner) -> Option<usize> {
    if crate::root::chrome::mode(ui) != ViewMode::Fullscreen {
        return None;
    }
    crate::root::player::pending_zap(ui)
        .filter(|t| t.surface == Surface::Player)
        .and_then(|t| crate::guide::favorites::channel_of(&t.key))
}

/// Debounced full-screen/list zapping; repeated zaps start from the pending
/// channel rather than reopening the currently playing one repeatedly.
pub fn zap(ui: nsh_core::prelude::Owner, channel: usize) {
    zap_by(ui, channel, false);
}

/// [`zap`]; `touch`: a touch's zap (a swipe, a play bar button, a screen
/// reader's action), whose banner shows when it tunes whatever
/// `player.info_on_switch` says (`touch_zap.rs`).
pub fn zap_by(ui: nsh_core::prelude::Owner, channel: usize, touch: bool) {
    if crate::root::chrome::mode_untracked(ui) != ViewMode::Fullscreen {
        crate::guide::lists::show_channel(ui, channel);
        select(ui);
        return;
    }
    if let Some(key) = crate::wiring::runtime_owner::schedule().channel_key(channel) {
        crate::root::player::command(
            ui,
            crate::root::player::PlayerCommand::SetTouchZapped(touch),
        );
        crate::root::player::command(
            ui,
            crate::root::player::PlayerCommand::SetPendingZap(Some(Target {
                key,
                source: crate::root::shared::library_shown_untracked(ui).map(|s| s.0),
                surface: Surface::Player,
            })),
        );
        select(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_settings::Value;

    #[test]
    fn the_stay_choice_and_the_full_screen_timeout_follow_the_device() {
        let mut s = Settings::new();
        s.set("guide.after_choosing", Value::choice("stay"))
            .unwrap();
        s.set("guide.fullscreen_timeout", Value::secs(5)).unwrap();
        for (form, stays, timeout) in [
            (FormFactor::Phone, false, 0),
            (FormFactor::Tablet, false, 0),
            (FormFactor::Desktop, true, 0),
            (FormFactor::Tv, true, 5_000),
        ] {
            assert_eq!(stays_after_choosing(&s, form), stays, "{form:?}");
            assert_eq!(fullscreen_timeout_ms(&s, form), timeout, "{form:?}");
        }
        // The default goes full screen everywhere.
        let s = Settings::new();
        assert!(!stays_after_choosing(&s, FormFactor::Tv));
        assert!(!stays_after_choosing(&s, FormFactor::Desktop));
    }
}
