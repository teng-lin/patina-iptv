//! Shared layout geometry at the current window width and text scale. The
//! window size class itself is portable (`iptv_presentation::layout`);
//! `crate::wiring::device::window_class` reads the current window's.

pub use iptv_presentation::layout::Class;

mod guide_header;
mod list_panel;
pub use guide_header::*;
pub use list_panel::*;

/// Tall Sports windows need room for one event across the window.
pub(crate) fn sports_agenda() -> bool {
    use iptv_core::capabilities::FormFactor;

    let size = crate::kit::viewport::size();
    !sports_spotlight()
        && size.width < size.height
        && crate::wiring::device::reported_android_form() != Some(FormFactor::Tv)
}

/// Opt-in branch preview. A single geometry decision controls both the video and the hub.
pub(crate) fn sports_spotlight() -> bool {
    cfg!(feature = "mixed-screens")
        && std::env::var("PATINA_SPORTS_SPOTLIGHT").as_deref() == Ok("1")
}

pub(crate) fn sports_matchday() -> bool {
    sports_spotlight() && std::env::var("PATINA_SPORTS_MATCHDAY").as_deref() == Ok("1")
}

/// Both full-page boards use the same Matchday drawer and playback policy.
pub(crate) fn sports_board() -> &'static str {
    if !sports_matchday() || sports_timeline() {
        return "";
    }
    match std::env::var("PATINA_SPORTS_BOARD").as_deref() {
        Ok("desk") => "desk",
        Ok("centre") => "centre",
        _ => "",
    }
}

/// Keep the renderer's card rows and remote Up/Down stride in lockstep.
pub(crate) fn sports_columns() -> usize {
    let bounds = crate::kit::viewport::size();
    let (w, h) = (bounds.width.0, bounds.height.0);
    match sports_board() {
        "centre" => return 1,
        "desk" => {
            return if w < 620. {
                1
            } else if w < 1030. {
                2
            } else {
                3
            };
        }
        _ => {}
    }
    if sports_matchday() {
        if w < 580. {
            1
        } else if w < h || w < 850. {
            2
        } else if w < 1200. {
            3
        } else {
            4
        }
    } else if w >= 480. && h >= w * 1.42 {
        2
    } else {
        0
    }
}

pub(crate) fn sports_timeline() -> bool {
    sports_matchday() && std::env::var("PATINA_SPORTS_TIMELINE").as_deref() == Ok("1")
}

/// The remote and renderer share the same sparse layout, including concurrent
/// fixtures, unknown start times and the single-column phone fallback.
pub(crate) fn sports_slots<'a>(
    events: impl Iterator<Item = &'a iptv_core::sports::Event>,
    now: i64,
    columns: usize,
) -> Vec<(usize, usize)> {
    let mut leagues = Vec::new();
    let mut counts = std::collections::BTreeMap::new();
    let mut heights = Vec::new();
    let mut slots = Vec::new();
    for e in events {
        let league = leagues
            .iter()
            .position(|l| *l == &e.league)
            .unwrap_or_else(|| {
                leagues.push(&e.league);
                heights.push(0usize);
                leagues.len() - 1
            });
        let offset = e.interval.map(|v| v.start().saturating_sub(now));
        let col = if iptv_presentation::sports::live_now(e.status, e.interval, now) {
            0
        } else {
            match offset {
                Some(t) if t <= 0 => 0,
                Some(t) if t < 3600 => 1,
                Some(t) if t < 7200 => 2,
                _ => 3,
            }
        }
        .min(columns.saturating_sub(1));
        let lane = counts.entry((league, col)).or_insert(0usize);
        slots.push((league, *lane, col));
        *lane += 1;
        heights[league] = heights[league].max(*lane);
    }
    let mut start = 0;
    for h in &mut heights {
        let rows = *h;
        *h = start;
        start += rows;
    }
    slots
        .into_iter()
        .map(|(league, lane, col)| (heights[league] + lane, col))
        .collect()
}
