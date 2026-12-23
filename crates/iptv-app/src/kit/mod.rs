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
pub(crate) mod presentation;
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

// Startup checks the bundle. If a binding disappears later, cover only the
// affected surface and respect the accessibility order of the overlay stack.
#[cfg(feature = "mixed-screens")]
pub(crate) fn missing_renderer(
    covered: impl Fn() -> bool + Copy + 'static,
) -> nsh_core::prelude::AnyElement {
    use nsh_core::prelude::*;
    renderer_alert(covered).absolute().inset_0().into_element()
}

#[cfg(feature = "mixed-screens")]
pub(crate) fn renderer_alert(
    covered: impl Fn() -> bool + Copy + 'static,
) -> nsh_core::prelude::View {
    use nsh_core::prelude::*;
    view()
        .accessibility_elements_hidden(covered)
        .test_id("renderer-unavailable")
        .role(AccessibilityRole::Alert)
        .bg(rgb(crate::theme::Theme::default().background.window))
        .justify_center()
        .items_center()
        .px(px(24.0))
        .child(
            text(i18n::tr(
                "Patina’s interface is incomplete. Reinstall Patina or rebuild its Screens bundle.",
            ))
            .text_color(rgb(crate::theme::LIST_TEXT))
            .max_w(percentage(100.0))
            .number_of_lines(0),
        )
}
