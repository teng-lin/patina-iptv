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
///
/// Where the video plane is under the whole page (`host::video_under_page`)
/// the backdrop cannot be under the video, so while a picture shows
/// (`video::backdrop_clear`) it leaves the video's rectangle clear and
/// keeps its colors everywhere else, as the native layers look: the
/// window color in strips around the rectangle (none in full screen) and
/// the rail's strip only where the video is not.
pub(crate) fn backdrop(store: GuideStore, kit: Kit) -> impl IntoElement {
    let panel = move || rgb(kit.with_theme(|t| t.background.panel));
    let window_color = move || rgb(kit.with_theme(|t| t.background.window));
    let clear = move || (store.hooks().backdrop_clear)();
    let video_under_page = store.hooks().video_under_page;
    let mut backdrop = view()
        .test_id("video-backdrop")
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::None)
        .bg(move || if clear() { rgba(0) } else { window_color() });
    if video_under_page {
        let strips = computed(move || {
            if clear() {
                let w = crate::kit::viewport::size();
                strips_around((store.hooks().player_rect)(), (w.width.0, w.height.0))
            } else {
                [EMPTY; 4]
            }
        });
        backdrop = backdrop.children((0..4).map(move |side| {
            let strip = move || strips.get()[side];
            view()
                .absolute()
                .left(move || px(strip().0))
                .top(move || px(strip().1))
                .w(move || px(strip().2))
                .h(move || px(strip().3))
                .bg(window_color)
        }));
    }
    let rail_width = move || {
        let width = crate::guide::rail::width(store);
        if video_under_page && clear() {
            let w = crate::kit::viewport::size();
            let top = safe_area().top.0 + (store.hooks().guide_header)().height;
            let strip = (0.0, top, width, w.height.0 - top);
            if overlaps(strip, (store.hooks().player_rect)()) {
                return 0.0;
            }
        }
        width
    };
    backdrop
        .child(
            view()
                .pt_safe_area()
                .child(view().h(move || px((store.hooks().guide_header)().height))),
        )
        .child(
            view()
                .flex_1()
                .flex_row()
                .child(view().w(move || px(rail_width())).bg(panel)),
        )
}

/// A rectangle: x, y, width, height (px).
type Rect = (f32, f32, f32, f32);

const EMPTY: Rect = (0.0, 0.0, 0.0, 0.0);

/// The window (`size`: width, height) less `video`, as four rectangles:
/// above it, below it, and left and right of it between those two. Empty
/// where the video reaches the window's edge.
fn strips_around(video: Rect, size: (f32, f32)) -> [Rect; 4] {
    let (width, height) = size;
    let left = video.0.clamp(0.0, width);
    let top = video.1.clamp(0.0, height);
    let right = (video.0 + video.2).clamp(left, width);
    let bottom = (video.1 + video.3).clamp(top, height);
    [
        (0.0, 0.0, width, top),
        (0.0, bottom, width, height - bottom),
        (0.0, top, left, bottom - top),
        (right, top, width - right, bottom - top),
    ]
}

/// Whether two rectangles share any area.
fn overlaps(a: Rect, b: Rect) -> bool {
    a.2 > 0.0
        && a.3 > 0.0
        && b.2 > 0.0
        && b.3 > 0.0
        && a.0 < b.0 + b.2
        && b.0 < a.0 + a.2
        && a.1 < b.1 + b.3
        && b.1 < a.1 + a.3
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

#[cfg(test)]
mod tests {
    use super::{EMPTY, overlaps, strips_around};

    const WINDOW: (f32, f32) = (960.0, 540.0);

    #[test]
    fn the_strips_cover_the_window_but_the_preview() {
        let preview = (12.0, 12.0, 320.0, 180.0);
        let strips = strips_around(preview, WINDOW);
        assert_eq!(
            strips,
            [
                (0.0, 0.0, 960.0, 12.0),
                (0.0, 192.0, 960.0, 348.0),
                (0.0, 12.0, 12.0, 180.0),
                (332.0, 12.0, 628.0, 180.0),
            ]
        );
        let covered: f32 = strips.iter().map(|s| s.2 * s.3).sum();
        assert_eq!(covered, 960.0 * 540.0 - 320.0 * 180.0);
        assert!(strips.iter().all(|s| !overlaps(*s, preview)));
    }

    #[test]
    fn full_screen_video_leaves_no_strip() {
        let strips = strips_around((0.0, 0.0, WINDOW.0, WINDOW.1), WINDOW);
        assert!(strips.iter().all(|s| s.2 * s.3 == 0.0), "{strips:?}");
        // A rectangle past the window's edges is clamped to it.
        let strips = strips_around((-5.0, -5.0, 1000.0, 600.0), WINDOW);
        assert!(strips.iter().all(|s| s.2 * s.3 == 0.0), "{strips:?}");
    }

    #[test]
    fn no_video_leaves_the_whole_window_opaque() {
        let strips = strips_around(EMPTY, WINDOW);
        assert_eq!(strips[1], (0.0, 0.0, 960.0, 540.0));
        let covered: f32 = strips.iter().map(|s| s.2 * s.3).sum();
        assert_eq!(covered, 960.0 * 540.0);
    }

    #[test]
    fn the_rail_strip_is_dropped_only_over_the_video() {
        let rail = (0.0, 60.0, 72.0, 480.0);
        assert!(overlaps(rail, (0.0, 0.0, 960.0, 540.0)), "full screen");
        assert!(!overlaps(rail, (12.0, 12.0, 320.0, 40.0)), "the preview");
        assert!(
            !overlaps((0.0, 60.0, 0.0, 480.0), (0.0, 0.0, 960.0, 540.0)),
            "no rail"
        );
    }
}
