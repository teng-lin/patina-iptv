//! Guide labels at the app's current language.

use iptv_core::guide::{GroupName, Listing};

pub fn listing(listing: Option<Listing>) -> String {
    iptv_presentation::listings::listing_text(listing, crate::kit::i18n::language())
}

pub fn group(name: GroupName) -> String {
    crate::kit::i18n::group_label(name)
}
