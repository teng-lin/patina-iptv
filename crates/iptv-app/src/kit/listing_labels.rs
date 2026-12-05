//! Guide labels at the app's current language.

use iptv_core::guide::{GroupName, Listing, Schedule};
use iptv_presentation::lists::Entry;

pub fn listing(listing: Option<Listing>) -> String {
    iptv_presentation::listings::listing_text(listing, crate::kit::i18n::language())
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
