//! Score-safe wording shared by Sports, Search and notifications.

use iptv_core::sports::leagues;
use iptv_core::sports::{Event, EventStatus, LeagueKey, WatchStatus};
use iptv_presentation::sports::{Scores, event_title, looks_scored};

use crate::kit::i18n::{tr, trf};

/// A lineup's free-form name can expose a score. Use its channel number
/// when a score-free channel label is needed.
pub(crate) fn score_safe_channel(name: &str, number: impl FnOnce() -> Option<u32>) -> String {
    if !looks_scored(name) {
        return name.to_owned();
    }
    number().map_or_else(
        || tr("Channel").to_owned(),
        |number| trf("Channel {number}", &[("number", number.into())]),
    )
}

pub(crate) fn channel_confirmed() -> &'static str {
    if crate::kit::scale::tv() {
        tr("Confirmed on this TV")
    } else {
        tr("Confirmed on this device")
    }
}

pub(crate) fn reminder_set_for(time: i64) -> String {
    let time = crate::kit::clock::label(time, crate::kit::clock::wall_unix());
    trf("Reminder set for {time}", &[("time", time.as_str().into())])
}

pub(crate) fn sport_title(event: &Event) -> String {
    let title = event_title(event);
    if title.is_empty() {
        tr("Sports airing").to_owned()
    } else {
        title
    }
}

pub(crate) fn event_time(event: &Event, scores: Scores) -> String {
    let status = match event.status {
        EventStatus::Scheduled => tr("Upcoming"),
        EventStatus::Live => tr("Live"),
        EventStatus::Final => tr("Final"),
        EventStatus::Postponed => tr("Postponed"),
        EventStatus::Canceled => tr("Canceled"),
        EventStatus::Unknown => tr("Time to be announced"),
    };
    let when = event.interval.map_or_else(
        || tr("Time to be announced").to_owned(),
        |range| {
            let kickoff = range.start();
            let offset = crate::kit::clock::offset_minutes(kickoff);
            let magnitude = offset.unsigned_abs();
            let sign = if offset < 0 { '−' } else { '+' };
            let zone = "UTC";
            let zone = format!("{zone}{sign}{:02}:{:02}", magnitude / 60, magnitude % 60);
            format!(
                "{} · {} ({zone})",
                crate::kit::clock::date_only(kickoff),
                crate::kit::clock::time_only(kickoff)
            )
        },
    );
    let score = scores
        .for_event(event)
        .map_or_else(String::new, |[first, second]| {
            format!(" · {first}–{second}")
        });
    if event.interval.is_none() && event.status == EventStatus::Unknown {
        when
    } else {
        format!("{status} · {when}{score}")
    }
}

pub(crate) fn watch_label(status: WatchStatus) -> &'static str {
    match status {
        WatchStatus::Confirmed => tr("On your channels"),
        WatchStatus::Possible => tr("Not sure which channel"),
        WatchStatus::Stale => tr("Airing needs verification"),
        WatchStatus::Restricted => tr("Restricted"),
    }
}

pub(crate) fn league_name(league: &LeagueKey) -> &str {
    if let Some(metadata) = leagues::league(&league.0) {
        let league_label = metadata.name;
        tr(league_label)
    } else if matches!(league.0.as_str(), "other" | "other-sports") {
        tr("Other sports")
    } else {
        &league.0
    }
}

/// A Sports group's name in the hub's list of groups.
pub(crate) fn group_label(group: &iptv_presentation::sports::GroupKey) -> String {
    use iptv_presentation::sports::GroupKey;
    match group {
        GroupKey::Today => tr("Today").to_owned(),
        GroupKey::Following => tr("Favorites").to_owned(),
        GroupKey::League(league) => league_name(league).to_owned(),
        GroupKey::Edition(edition) => edition.clone(),
    }
}
