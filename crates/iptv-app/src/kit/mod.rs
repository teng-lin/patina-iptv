//! Shared UI building blocks: localization, typography, scaling, layout,
//! view mode, artwork loading, toasts, list rows, overlays, and input helpers.

pub(crate) mod backup_words;
pub(crate) mod channel_preview;
pub(crate) mod clock;
pub(crate) mod content_image;
pub(crate) mod facts;
pub(crate) mod fonts;
pub(crate) mod guide_appearance;
pub(crate) mod guide_source;
pub(crate) mod i18n;
pub(crate) mod input;
pub(crate) mod keyboard;
pub mod layout;
pub(crate) mod list_rows;
pub(crate) mod listing_labels;
pub(crate) mod mode;
pub(crate) mod navigation_rail;
pub(crate) mod organization_words;
pub(crate) mod overlay;
#[cfg(feature = "mixed-screens")]
pub(crate) mod picker_chrome;
pub(crate) mod play_signal;
pub(crate) mod playback_schedule;
pub(crate) mod playback_words;
pub(crate) mod playlists_words;
pub(crate) mod qr_scanner;
pub(crate) mod reminder_words;
pub(crate) mod remote_keys;
pub(crate) mod reorder_drag;
pub(crate) mod scale;
pub(crate) mod settings_words;
pub(crate) mod setup_view;
pub(crate) mod sports_fit;
pub(crate) mod sports_words;
pub mod startup;
pub(crate) mod toast;
pub(crate) mod tune_ticket;
pub(crate) mod ui_kit;
pub(crate) mod viewport;
pub(crate) mod wizard_words;

// Strict Screens validates these bindings at startup. A renderer that
// disappears later must only affect its own visible surface.
#[cfg(all(feature = "mixed-screens", patina_embedded_ui, not(test)))]
pub(crate) fn missing_renderer() -> nsh_core::prelude::AnyElement {
    use nsh_core::prelude::*;
    view()
        .role(AccessibilityRole::Alert)
        .child(text(i18n::tr(
            "Patina’s interface is incomplete. Reinstall Patina or rebuild its Screens bundle.",
        )))
        .into_element()
}
