//! Settings → General → Layout: which reviewed layout draws Patina.
//!
//! The Screens UI bundle owns the layouts, the saved choice and the way back
//! when one fails (`mixed/GuideGallery.tsx`). This is the row and its choice
//! list. A pick reaches the bundle as a counted request in the Settings frame.
//!
//! A TV has the built-in layout only. The bundle asks `layoutsOffered`
//! (`shell/mixed/settings.rs`) before it reads the saved choice, so a TV
//! neither loads nor overwrites it.
use crate::kit::i18n::{key, tr, trf};
use iptv_settings::{
    Section,
    catalog::Command,
    schema::{Choices, Setting, ValueType},
};

pub(crate) const KEY: &str = "general.layout";

pub(crate) const COMMAND: Command = Command {
    key: KEY,
    section: Section::General,
    subsection: None,
    confirm: false,
    requires_restart: false,
    resets: &[],
    summary: key("Choose how Patina looks. Your channels and settings stay the same."),
};

const CHOICES: Choices = Choices {
    family: KEY,
    variants: &["builtin", "cinema", "uhf"],
};

pub(crate) const EDITOR: Setting = Setting::new(
    Section::General,
    "",
    KEY,
    ValueType::Enum {
        choices: &CHOICES,
        default: "builtin",
    },
    "",
);

/// What the bundle reports: the layout in use, and what last happened to a
/// choice as `code` or `code:id`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LayoutReport {
    pub(crate) active: String,
    pub(crate) notice: String,
}

/// The latest pick. The bundle acts once on each new `request`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LayoutRequest {
    pub(crate) request: u32,
    pub(crate) choice: &'static str,
}

/// A layout's own name. Cinema and UHF are names, so they are not translated.
pub(crate) fn name(id: &str) -> &'static str {
    match id {
        "cinema" => "Cinema",
        "uhf" => "UHF",
        _ => tr("Built-in"),
    }
}

/// The line under the row. A code this build does not know says nothing.
pub(crate) fn note(notice: &str) -> String {
    let (code, id) = notice.split_once(':').unwrap_or((notice, ""));
    let layout = [("layout", name(id).into())];
    match code {
        "busy" => tr("Applying layout…").to_owned(),
        "unavailable" => trf(
            "Could not start {layout}. The current layout stays.",
            &layout,
        ),
        "failed" => trf(
            "Could not show {layout}. The previous layout is back.",
            &layout,
        ),
        "paused" => trf(
            "{layout} did not open twice, so it is paused. Choose it to try again.",
            &layout,
        ),
        "unsaved" => tr("Could not save this layout for next time.").to_owned(),
        _ => String::new(),
    }
}

/// The place of a layout in the choice list.
pub(crate) fn position(id: &str) -> usize {
    CHOICES.variants.iter().position(|v| *v == id).unwrap_or(0)
}

/// The app's own copy of a picked id.
pub(crate) fn intern(id: &str) -> Option<&'static str> {
    CHOICES.intern(id)
}
