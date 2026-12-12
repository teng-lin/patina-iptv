//! Labels shared by the Sports schedule, its panels and Search.

use iptv_core::sports::{Event, VenueRole};
use iptv_presentation::sports::matchup_title;

/// Full, score-safe title for speech and the focused details.
pub(crate) fn full_title(event: &Event, roles: &[VenueRole], label: Option<&str>) -> String {
    let matchup = event.matchup(roles);
    if matchup.display_pair().is_some() {
        matchup_title(matchup)
    } else {
        super::sports_words::fixture_title(event, label)
    }
}
