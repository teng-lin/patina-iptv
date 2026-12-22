//! The regions around the guide: the opaque backdrop under the video
//! layer, the groups column (shown with the rail while either has the
//! focus) and the geometry of the header (`header.rs`) and its preview.

use iptv_presentation::guide::Pane;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
use crate::kit::layout::GuideHeader;
use crate::kit::list_rows::{self, Mark, ROW};
use crate::kit::scale::Scale;
use crate::stores::guide::GuideStore;

/// Alpha applied to translucent guide fills in overlay mode (`None` in guide
/// and fullscreen modes, where `overlay_alpha_setting` is not read).
pub(crate) fn overlay_alpha(store: GuideStore) -> Option<u8> {
    let hooks = store.hooks();
    match (hooks.mode)() {
        crate::ViewMode::Overlay => Some((hooks.overlay_alpha_setting)()),
        crate::ViewMode::Guide | crate::ViewMode::Fullscreen => None,
    }
}

/// A guide surface fill with the overlay translucency applied when in overlay mode.
pub(crate) fn grid_fill(store: GuideStore, rgb_hex: u32) -> Rgba {
    crate::tint(rgb_hex, overlay_alpha(store).unwrap_or(0xFF))
}

/// The groups column's width at full size (scaled with the guide).
pub const GROUPS_W: f32 = 260.0;

/// The groups column's width now (0 while the guide has the focus).
pub(crate) fn groups_width(store: GuideStore) -> f32 {
    if (store.hooks().columns_shown)() {
        (GROUPS_W * crate::kit::scale::now()).round()
    } else {
        0.0
    }
}
/// The preview's margin and corner radius (dp); its geometry and the
/// header's come from `crate::kit::layout::GuideHeader`.
pub use crate::kit::layout::PREVIEW_MARGIN;
pub const PREVIEW_RADIUS: f32 = 10.0;

/// The header geometry for `text_factor` in the current viewport (reactive).
pub(crate) fn guide_header_for(text_factor: f32) -> GuideHeader {
    let w = crate::kit::viewport::size();
    GuideHeader::of(w.width.0, w.height.0, crate::kit::scale::now(), text_factor)
}

/// The opaque colors of the regions, drawn under the video layer with the
/// same geometry as the foreground: the window color under the header,
/// the groups column and the guide; the panel color under the rail.
/// The foreground stays clear in guide mode, so the video shows wherever it is
/// laid out: today the preview rectangle.
pub(crate) fn backdrop(store: GuideStore, kit: Kit) -> impl IntoElement {
    let panel = move || rgb(kit.with_theme(|t| t.background.panel));
    let window_color = move || rgb(kit.with_theme(|t| t.background.window));
    view()
        .test_id("video-backdrop")
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::None)
        .bg(window_color)
        .child(
            view()
                .pt_safe_area()
                .child(view().h(move || px((store.hooks().guide_header)().height))),
        )
        .child(
            view().flex_1().flex_row().child(
                view()
                    .w(move || px(crate::guide::rail::width(store)))
                    .bg(panel),
            ),
        )
}

/// The groups column: Favorites, Recently watched, All channels, then the
/// playlist's groups, in the guide's type on the window color; the focus
/// is the guide's light pill. Moving over (or tapping) one shows its list.
pub(crate) fn group_column(
    store: GuideStore,
    kit: Kit,
    touch: TouchHook,
    groups: ElementRef,
) -> impl IntoElement {
    let size = Scale::new();
    list(
        move || (store.hooks().visible_entries)().len(),
        move |at| {
            let entry = move || (store.hooks().visible_entries)().entry(at.index());
            // The list shown; while a groups column step waits for the
            // focus to rest (`lists::navigate`), the focus is on another.
            let current =
                move || !super::rail::sports_focused(store) && entry() == Some(store.list_entry());
            let focused = move || {
                entry() == Some(store.focus().group)
                    && store.focus_pane() == Pane::Groups
                    && kit.keys_shown()
            };
            let mark = move || Mark::of(focused(), current());
            let name = move || {
                entry().map_or_else(String::new, |entry| {
                    let hooks = store.hooks();
                    (hooks.guide_data)();
                    crate::kit::listing_labels::browser_entry_name(entry, &*(hooks.catalog)())
                })
            };
            let expanded = move || {
                let entry = entry()?;
                let hooks = store.hooks();
                (hooks.guide_data)();
                crate::kit::listing_labels::playlist_expanded(entry, &*(hooks.catalog)())
            };
            let color = move || match mark() {
                Mark::Current => rgb(kit.with_theme(|t| t.accent.light)),
                m => m.text(),
            };
            list_rows::row(size, ROW, mark)
                .flex_row()
                .items_center()
                .gap(move || size.px(8.0))
                .role(AccessibilityRole::Tab)
                .label(move || name().trim_start().to_owned())
                .accessibility_state(move || AccessibilityState {
                    selected: current(),
                    expanded: expanded(),
                    ..Default::default()
                })
                .mx(px(8.0))
                .on_press(move || {
                    touch.notify();
                    if let Some(entry) = entry() {
                        if idiom() == nsh_core::platform::Idiom::Desktop {
                            (store.hooks().activate_entry)(entry);
                        } else {
                            (store.hooks().tap_entry)(entry);
                        }
                    }
                })
                .on_long_press(move || {
                    touch.notify();
                    if let Some(entry) = entry() {
                        (store.hooks().open_group_options)(entry);
                    }
                })
                .on_context_menu(move |_: &nsh_core::ContextMenuEvent| {
                    touch.notify();
                    if let Some(entry) = entry() {
                        (store.hooks().open_group_options)(entry);
                    }
                })
                .child(list_rows::name(size, name).flex_1().text_color(color))
                .child(when(
                    move || expanded().is_some(),
                    move || {
                        list_rows::triangle(size, move || {
                            crate::kit::listing_labels::playlist_arrow(expanded())
                        })
                        .test_id("playlist-disclosure")
                        .flex_shrink_0()
                        .text_color(color)
                    },
                ))
        },
    )
    .test_id("guide-groups")
    .pointer_events(move || (store.hooks().guide_chrome_pointer_events)())
    .accessibility_elements_hidden(move || !(store.hooks().columns_shown)())
    .estimated_item_size(list_rows::pitch(size, ROW))
    .element_ref(&groups)
    .w(move || px(groups_width(store)))
    .py(px(6.0))
    .bg(move || (store.hooks().surface_bg)(kit.with_theme(|t| t.background.window)))
}
