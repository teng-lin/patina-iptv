//! Debug-only launcher preference. Never add these IDs to profile settings.
use std::collections::BTreeSet;

use crate::kit::i18n::tr;
use iptv_settings::{
    Section,
    catalog::Command,
    schema::{Choices, Setting, ValueType},
};

pub(crate) const KEY: &str = "sports.layout";
/// Always offered, and what opens when the saved layout cannot.
pub(crate) const CLASSIC: &str = "classic";
const LONGEST_ID: usize = 64;
const LONGEST_NAME: usize = 64;
const MOST_LAYOUTS: usize = 64;
/// Read limits: an ID and its LF, and a full catalog of four-byte characters.
pub(crate) const PREFERENCE_BYTES: u64 = LONGEST_ID as u64 + 1;
pub(crate) const CATALOG_BYTES: u64 = (MOST_LAYOUTS * (LONGEST_ID + 4 * LONGEST_NAME + 2)) as u64;

/// Offered where the launcher supplies no catalog.
const BUILT_IN: [&str; 10] = [
    "spotlight",
    "matchday",
    "timeline",
    "desk",
    "centre",
    "hansolo",
    "skywalker",
    "safe",
    "mosaic",
    "isolated",
];

pub(crate) const COMMAND: Command = Command {
    key: KEY,
    section: Section::Sports,
    subsection: None,
    confirm: false,
    requires_restart: true,
    resets: &[],
    summary: "",
};
/// The layouts to choose from. The choice editor wants a `'static` setting, so
/// a catalog is kept for good: the port builds one per process.
#[derive(Debug, PartialEq)]
pub(crate) struct Catalog {
    pub(crate) editor: Setting,
    choices: &'static Choices,
    /// Each layout's name from the launcher, Classic's and built-in ones aside.
    names: Vec<(&'static str, &'static str)>,
}

/// What the preference file asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Saved {
    Offered(&'static str),
    /// A well-formed ID that is not offered. Its file is left alone, so the
    /// layout is chosen again once it is back.
    Missing(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layout {
    pub(crate) catalog: &'static Catalog,
    pub(crate) saved: Saved,
}

impl Catalog {
    pub(crate) fn built_in() -> Self {
        Self::new(BUILT_IN.to_vec(), Vec::new())
    }

    pub(crate) fn classic_only() -> Self {
        Self::new(Vec::new(), Vec::new())
    }

    /// The launcher's list: `id TAB name LF` for each layout but Classic.
    /// `None` when any of it is wrong, never a part of it.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let mut names: Vec<(&'static str, &'static str)> = Vec::new();
        if !text.is_empty() {
            let mut shown = BTreeSet::from([CLASSIC.to_owned()]);
            for line in text.strip_suffix('\n')?.split('\n') {
                let (id, name) = line.split_once('\t')?;
                if names.len() == MOST_LAYOUTS
                    || !valid_id(id)
                    || id == CLASSIC
                    || names.iter().any(|(known, _)| *known == id)
                    || !valid_name(name)
                    || !shown.insert(name.to_lowercase())
                {
                    return None;
                }
                names.push((String::leak(id.to_owned()), String::leak(name.to_owned())));
            }
        }
        Some(Self::new(names.iter().map(|(id, _)| *id).collect(), names))
    }

    fn new(mut ids: Vec<&'static str>, names: Vec<(&'static str, &'static str)>) -> Self {
        ids.insert(0, CLASSIC);
        let choices: &'static Choices = Box::leak(Box::new(Choices {
            family: KEY,
            variants: Vec::leak(ids),
        }));
        Self {
            editor: Setting::new(
                Section::Sports,
                "",
                KEY,
                ValueType::Enum {
                    choices,
                    default: CLASSIC,
                },
                "",
            ),
            choices,
            names,
        }
    }

    pub(crate) fn intern(&self, id: &str) -> Option<&'static str> {
        self.choices.intern(id)
    }

    /// A layout Patina knows has a translated name. Any other shows the
    /// launcher's name as written, which is no message of the app's.
    pub(crate) fn name(&self, id: &'static str) -> &'static str {
        known_name(id).unwrap_or_else(|| {
            self.names
                .iter()
                .find(|(listed, _)| *listed == id)
                .map_or(id, |(_, name)| *name)
        })
    }

    pub(crate) fn saved(&self, line: &str) -> Saved {
        let id = line.strip_suffix('\n').unwrap_or(line);
        match self.intern(id) {
            Some(id) => Saved::Offered(id),
            None if valid_id(id) => Saved::Missing(id.to_owned()),
            None => Saved::Offered(CLASSIC),
        }
    }

    /// The entry to check: the layout the next launch opens.
    pub(crate) fn position(&self, saved: &Saved) -> usize {
        let Saved::Offered(id) = saved else { return 0 };
        self.choices
            .variants
            .iter()
            .position(|offered| offered == id)
            .unwrap_or(0)
    }
}

fn valid_id(id: &str) -> bool {
    (1..=LONGEST_ID).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

/// Shown among the app's own words, so nothing invisible or that reorders text.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.chars().count() <= LONGEST_NAME
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}')
                || matches!(c, '\u{2060}'..='\u{2069}' | '\u{feff}')
        })
}

fn known_name(id: &str) -> Option<&'static str> {
    Some(match id {
        CLASSIC => tr("Classic"),
        "spotlight" => tr("Spotlight"),
        "matchday" => tr("Matchday"),
        "timeline" => tr("Timeline"),
        "desk" => tr("Matchday Desk"),
        "centre" => tr("Sport Centre"),
        "hansolo" => tr("Departure Board"),
        "skywalker" => tr("Matchday Tickets"),
        "safe" => tr("Compact List"),
        "mosaic" => tr("Mosaic"),
        "isolated" => tr("Pine List"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(catalog: &Catalog) -> &'static [&'static str] {
        catalog.choices.variants
    }

    #[test]
    fn a_catalog_replaces_the_built_in_layouts_and_keeps_classic_first() {
        let built_in = Catalog::built_in();
        assert_eq!(ids(&built_in)[..3], ["classic", "spotlight", "matchday"]);
        assert_eq!(ids(&built_in).len(), 11);
        let listed = Catalog::parse("fan_wall\tFan Wall\nplanner-2\tWatch Planner\n").unwrap();
        assert_eq!(ids(&listed), ["classic", "fan_wall", "planner-2"]);
        assert_eq!(listed.name("planner-2"), "Watch Planner");
        assert_eq!(listed.intern("spotlight"), None);
        assert_eq!(ids(&Catalog::parse("").unwrap()), ["classic"]);
    }

    #[test]
    fn a_saved_id_is_kept_whether_or_not_it_is_offered() {
        let long = "a".repeat(LONGEST_ID);
        let catalog = Catalog::parse(&format!("one\tOne\n{long}\tLong\n")).unwrap();
        let line = format!("{long}\n");
        assert_eq!(line.len() as u64, PREFERENCE_BYTES);
        assert_eq!(catalog.position(&catalog.saved(&line)), 2);
        assert_eq!(catalog.saved("one"), Saved::Offered("one"));
        let missing = catalog.saved("gone\n");
        assert_eq!(missing, Saved::Missing("gone".into()));
        assert_eq!(catalog.position(&missing), 0);
        for malformed in ["", "\n", "../one\n", "one\n\n", "One\n"] {
            assert_eq!(catalog.saved(malformed), Saved::Offered(CLASSIC));
        }
    }

    #[test]
    fn a_catalog_that_is_wrong_anywhere_is_refused() {
        let many: String = (0..=MOST_LAYOUTS)
            .map(|i| format!("l{i}\tL{i}\n"))
            .collect();
        let long_id = format!("{}\tA\n", "a".repeat(LONGEST_ID + 1));
        let long_name = format!("a\t{}\n", "A".repeat(LONGEST_NAME + 1));
        for bad in [
            "a\tA",
            "a\n",
            "\n",
            "\tA\n",
            "a\t\n",
            "a\t A\n",
            "a\tA\r\n",
            "a\tA\tB\n",
            "a.b\tA\n",
            "A\tA\n",
            "classic\tMine\n",
            "a\tCLASSIC\n",
            "a\tA\u{202e}B\n",
            "a\tA\na\tB\n",
            "a\tA\nb\ta\n",
            "a\tA\n\nb\tB\n",
            &many,
            &long_id,
            &long_name,
        ] {
            assert_eq!(Catalog::parse(bad), None, "{bad:?}");
        }
    }
}
