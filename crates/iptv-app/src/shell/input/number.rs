//! Numeric keys select current displayed numbers, retaining identity until commit.
use crate::Ui;
use iptv_nav::Action;
use nsh_core::prelude::*;
use std::time::Duration;

pub(super) fn bind(ui: Ui) {
    effect(move || {
        // A modal may open and close before the digit timer fires. Cancel on
        // opening so its keys can never resume an abandoned channel number.
        if ui.top_overlay().is_some() || crate::playback::multiview::is_open(ui.owner) {
            crate::root::panels::take_channel_number(ui.owner);
        }
    });
}

fn timeout() -> u64 {
    crate::wiring::settings::get()
        .duration_ms(
            iptv_settings::keys::DIGIT_TIMEOUT,
            &iptv_settings::Target::Global,
        )
        .max(0) as u64
}
fn resolve(owner: Owner, number: u32) -> Option<iptv_search::ChannelId> {
    let schedule = crate::wiring::runtime_owner::schedule();
    let list = crate::root::guide::list_rc_untracked(owner);
    let mut matching = (0..list.len())
        .filter_map(|row| list.channel(row))
        .filter(|&channel| {
            !schedule.channel_hidden(channel)
                && crate::guide::lists::number(owner, channel) == number
        });
    let channel = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    crate::wiring::runtime_owner::runtime().search_channel_identity(&*schedule, channel)
}
fn commit(ui: Ui, identity: Option<iptv_search::ChannelId>) {
    let Some(identity) = identity else {
        return;
    };
    let schedule = crate::wiring::runtime_owner::schedule();
    let Some(channel) =
        crate::wiring::runtime_owner::runtime().resolve_search_channel(&identity, &*schedule)
    else {
        return;
    };
    if schedule.channel_hidden(channel)
        || crate::root::guide::list_rc_untracked(ui.owner)
            .row_of(channel)
            .is_none()
    {
        return;
    }
    crate::guide::lists::show_channel(ui, channel);
    ui.play(channel, crate::Playback::Live);
    crate::root::chrome::apply(ui.owner, crate::root::chrome::ChromeCommand::ApplyMode(crate::kit::mode::Action::EnterFullscreen));
    ui.show_playing();
}
fn arm(ui: Ui) {
    let digits = crate::root::panels::channel_number_digits(ui.owner);
    if !digits.is_empty() {
        crate::kit::toast::notify_on(crate::root::player::surface(ui.owner), &digits);
    }
    let _task = set_timeout(Duration::from_millis(timeout()), move || {
        if ui.top_overlay().is_some() || crate::playback::multiview::is_open(ui.owner) {
            crate::root::panels::take_channel_number(ui.owner);
            return;
        }
        let target = crate::root::panels::expire_channel_number(ui.owner);
        commit(ui, target);
    });
}
pub(super) fn apply(ui: Ui, action: Action) -> bool {
    // Every window takes channel numbers for its own player; the typed
    // digits show in its own notice line (`arm`).
    match action {
        Action::Digit(digit) => {
            crate::root::panels::push_digit(ui.owner, digit, timeout(), |number| {
                resolve(ui.owner, number)
            });
            arm(ui);
            true
        }
        Action::Select if crate::root::panels::channel_number_active(ui.owner) => {
            let target = crate::root::panels::take_channel_number(ui.owner);
            commit(ui, target);
            true
        }
        _ => {
            crate::root::panels::take_channel_number(ui.owner);
            false
        }
    }
}
pub(super) fn backspace(ui: Ui) -> bool {
    if !crate::root::panels::channel_number_active(ui.owner) {
        return false;
    }
    crate::root::panels::backspace_digit(ui.owner, timeout(), |number| resolve(ui.owner, number));
    arm(ui);
    true
}
