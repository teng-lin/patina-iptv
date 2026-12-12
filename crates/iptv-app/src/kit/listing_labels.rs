//! Guide labels at the app's current language.

use iptv_core::guide::{GroupName, Listing, Schedule};
use iptv_presentation::lists::Entry;

pub fn listing(listing: Option<Listing>) -> String {
    iptv_presentation::listings::listing_text(listing, crate::kit::i18n::language())
}

/// `name` after its channel `number`, or alone while channel numbers are
/// hidden (`guide.show_channel_numbers`): the lines that name a channel
/// over the video, in the channel list and in the choosers.
pub(crate) fn numbered(number: Option<u32>, name: &str) -> String {
    number.map_or_else(|| name.to_owned(), |number| format!("{number}  {name}"))
}

/// Uses the Sports playback label when the guide name carries a score.
pub(crate) fn playback_channel(
    number: Option<u32>,
    name: &str,
    game_channel: Option<&str>,
) -> String {
    match game_channel {
        Some(label) if iptv_presentation::sports::looks_scored(name) => label.to_owned(),
        _ => numbered(number, name),
    }
}

pub(crate) fn channel_with_score_privacy(name: &str, number: Option<u32>, protect: bool) -> String {
    if protect && iptv_presentation::sports::looks_scored(name) {
        crate::kit::sports_words::score_safe_channel(name, || number)
    } else {
        numbered(number, name)
    }
}

pub(crate) fn listing_with_score_privacy(value: Option<Listing>, protect: bool) -> String {
    listing(if protect {
        score_safe_listing(value)
    } else {
        value
    })
}

pub(crate) fn score_safe_listing(listing: Option<Listing>) -> Option<Listing> {
    listing.filter(|item| match item {
        Listing::Title(title) | Listing::Live(title) => {
            !iptv_presentation::sports::looks_scored(title)
        }
        Listing::Gap | Listing::Loading => true,
    })
}

/// Safe fallbacks for a replay entered from Sports.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ReplayLabels {
    pub(crate) title: String,
    pub(crate) channel: String,
    pub(crate) league: Option<iptv_core::sports::LeagueKey>,
    pub(crate) fixture_replay: Option<FixtureReplayStart>,
    pub(crate) verification_hint: Option<iptv_core::sports::leagues::GameNoun>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FixtureReplayStart {
    Kickoff,
    Programme,
}

impl ReplayLabels {
    pub(crate) fn listing(&self, title: String) -> String {
        if iptv_presentation::sports::looks_scored(&title) {
            self.title.clone()
        } else {
            title
        }
    }
}

pub fn group(name: GroupName) -> String {
    crate::kit::i18n::group_label(name)
}

/// Localize built-in lists by identity; provider group names are opaque.
pub fn entry_name(entry: usize, catalog: &dyn Schedule) -> String {
    group(iptv_presentation::lists::entry_name(entry, catalog))
}

/// Expansion state of a playlist heading in a combined guide.
pub(crate) fn playlist_expanded(entry: usize, schedule: &dyn Schedule) -> Option<bool> {
    match Entry::at(entry) {
        Entry::Group(group) if schedule.group_is_playlist(group) => {
            Some(!schedule.group_is_collapsed(group))
        }
        _ => None,
    }
}

/// The disclosure triangle of a playlist heading: ▶ folded, ▼ open.
pub(crate) fn playlist_arrow(expanded: Option<bool>) -> &'static str {
    match expanded {
        Some(false) => "▶",
        Some(true) => "▼",
        None => "",
    }
}

pub(crate) fn browser_entry_name(entry: usize, schedule: &dyn Schedule) -> String {
    let name = entry_name(entry, schedule);
    if let Entry::Group(group) = Entry::at(entry)
        && schedule.group_depth(group) > 0
    {
        return format!("    {name}");
    }
    name
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_hidden_number_leaves_the_name_alone() {
        assert_eq!(
            super::numbered(Some(12), "Generated News"),
            "12  Generated News"
        );
        assert_eq!(super::numbered(None, "Generated News"), "Generated News");
    }
}
