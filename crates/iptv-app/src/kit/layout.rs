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

/// Whether the current shell has installed the Sports renderer. A native
/// fallback or a bundle without that renderer keeps the Classic layout.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy, Default)]
pub(crate) struct SportsRendererAvailable(pub(crate) bool);

/// Matchday is the default for the mixed Sports renderer. Explicit legacy
/// layout flags retain their original selection and allow Classic/Spotlight.
pub(crate) fn sports_spotlight() -> bool {
    #[cfg(feature = "mixed-screens")]
    {
        let available = nsh_core::element::try_global::<SportsRendererAvailable>()
            .is_some_and(|state| state.get_untracked().0);
        let (spotlight, _) = sports_layout(
            available,
            std::env::var("PATINA_SPORTS_SPOTLIGHT").ok().as_deref(),
            std::env::var("PATINA_SPORTS_MATCHDAY").ok().as_deref(),
        );
        spotlight
    }
    #[cfg(not(feature = "mixed-screens"))]
    false
}

pub(crate) fn sports_matchday() -> bool {
    #[cfg(feature = "mixed-screens")]
    {
        let available = nsh_core::element::try_global::<SportsRendererAvailable>()
            .is_some_and(|state| state.get_untracked().0);
        let (_, matchday) = sports_layout(
            available,
            std::env::var("PATINA_SPORTS_SPOTLIGHT").ok().as_deref(),
            std::env::var("PATINA_SPORTS_MATCHDAY").ok().as_deref(),
        );
        matchday
    }
    #[cfg(not(feature = "mixed-screens"))]
    false
}

#[cfg(feature = "mixed-screens")]
fn sports_layout(available: bool, spotlight: Option<&str>, matchday: Option<&str>) -> (bool, bool) {
    let show_spotlight = spotlight.map_or(available || matchday == Some("1"), |flag| flag == "1");
    let show_matchday = show_spotlight && matchday.map_or(spotlight.is_none(), |flag| flag == "1");
    (show_spotlight, show_matchday)
}

#[cfg(all(test, feature = "mixed-screens"))]
mod sports_layout_tests {
    use super::sports_layout;

    #[test]
    fn mixed_sports_defaults_to_matchday_and_preserves_explicit_layouts() {
        assert_eq!(sports_layout(true, None, None), (true, true));
        assert_eq!(sports_layout(false, None, None), (false, false));
        assert_eq!(sports_layout(true, Some("0"), Some("1")), (false, false));
        assert_eq!(sports_layout(true, Some("1"), None), (true, false));
        assert_eq!(sports_layout(true, None, Some("0")), (true, false));
        assert_eq!(sports_layout(true, Some("1"), Some("1")), (true, true));
    }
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
