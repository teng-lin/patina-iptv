//! Multiview's affordances over the tiles. A pointer (desktop mouse,
//! tablet touch; never a TV) gets, while it is active
//! (`multiview::chrome_shows`): a toolbar at the top center (Add screen
//! while another fits, else the device's limit; exit multiview) and on
//! each tile, with two or more, buttons to listen to it (on a tile not
//! heard), to enlarge or reduce it and to remove it, named as the tile
//! menu's items are. They are not mounted
//! while hidden, so they never take a press meant for a tile. Keys get a
//! short hint instead, which goes with the first key or after a few
//! seconds.

use iptv_presentation::heard::Player;
use nsh_core::platform::Idiom;
use nsh_core::prelude::*;

use super::{PANEL_ALPHA, WHITE, device_limit, with_state};
use crate::kit::facts::Kit;
use crate::kit::fonts::{OSD_BADGE, OSD_DETAIL};
use crate::kit::i18n::tr;
use crate::kit::ui_kit::icons::{self, Icon};
use crate::stores::multiview::MultiviewStore;
use crate::theme::{RADIUS_LARGE, RESTING_ALPHA, TEXT_SECONDARY_ALPHA};
use crate::tint;

#[cfg(feature = "mixed-screens")]
pub(crate) mod mixed;

#[cfg(feature = "mixed-screens")]
type BindControls = fn(mixed::Model) -> Memo<mixed::Snapshot>;

#[derive(Clone, Copy, Default)]
pub(crate) struct Controls {
    #[cfg(feature = "mixed-screens")]
    renderer: Option<(mixed::ControlRenderer, BindControls)>,
}

impl Controls {
    #[cfg(feature = "mixed-screens")]
    pub(crate) fn mixed(renderer: mixed::ControlRenderer, bind: BindControls) -> Self {
        Self {
            renderer: Some((renderer, bind)),
        }
    }

    pub(super) fn bind(self, _store: MultiviewStore) -> Mounted {
        Mounted {
            #[cfg(feature = "mixed-screens")]
            parts: self.renderer.map(|(renderer, bind)| {
                let frame = bind(mixed::Model {
                    store: _store,
                    renderer,
                });
                mixed::Mounted { renderer, frame }
            }),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Mounted {
    #[cfg(feature = "mixed-screens")]
    parts: Option<mixed::Mounted>,
}

#[derive(Clone, Copy)]
pub(super) enum Part {
    Toolbar,
    Hint,
    Tile(#[cfg_attr(not(feature = "mixed-screens"), allow(dead_code))] usize),
}

impl Mounted {
    fn exposed(self, _store: MultiviewStore) -> bool {
        #[cfg(feature = "mixed-screens")]
        if let Some(parts) = self.parts {
            return parts.renderer.get().is_none() || !(_store.hooks().any_overlay_open)();
        }
        true
    }

    fn body(self, _part: Part, _kit: Kit, native: impl Fn() -> AnyElement + 'static) -> AnyElement {
        #[cfg(feature = "mixed-screens")]
        if let Some(parts) = self.parts {
            return parts.body(_part, _kit, native);
        }
        native()
    }
}

/// The toolbar's band at the top center (px): a tile's buttons keep out
/// of it.
const TOOLBAR_HALF_W: f32 = 200.0;
const TOOLBAR_H: f32 = 64.0;
/// Room between a tile's edge and its buttons, px.
const INSET: f32 = 8.0;

/// A tile button's side: a finger's target on touch devices, smaller
/// under a mouse.
fn target() -> f32 {
    if idiom() == Idiom::Desktop {
        36.0
    } else {
        44.0
    }
}

fn panel(kit: Kit) -> Rgba {
    kit.with_theme(|t| tint(t.background.panel, PANEL_ALPHA))
}

/// Add screen (or the device's limit) and Exit multiview, at the top
/// center.
pub fn toolbar(store: MultiviewStore, kit: Kit, mixed: Mounted) -> impl IntoElement {
    let hooks = store.hooks();
    let chrome_shows = hooks.chrome_shows.clone();
    let shown = computed(move || chrome_shows() && mixed.exposed(store));
    let limit = move || with_state(store, device_limit).flatten();
    let add_hook = hooks.add.clone();
    let exit_hook = hooks.exit.clone();
    let hover = hooks.play_bar_hover.clone();
    let pill = move |name: &'static str, act: std::rc::Rc<dyn Fn()>, add: bool| {
        view()
            .role(AccessibilityRole::Button)
            .px(px(16.0))
            .py(px(8.0))
            .rounded(px(RADIUS_LARGE))
            .bg(tint(WHITE, RESTING_ALPHA))
            .hover(|s| s.bg(tint(WHITE, RESTING_ALPHA * 2)))
            // Its name in the interface language; the log keeps the source.
            .label(move || tr(name))
            .on_press(move || {
                log::info!("iptv multiview toolbar: {name}");
                act();
            })
            .child(
                text(move || {
                    if add {
                        format!("+  {}", tr(name))
                    } else {
                        tr(name).to_owned()
                    }
                })
                .text_size(px(OSD_DETAIL))
                .text_color(rgb(WHITE)),
            )
    };
    when(
        move || shown.get(),
        move || {
            let add_hook = add_hook.clone();
            let exit_hook = exit_hook.clone();
            let hover_enter = hover.clone();
            let hover_leave = hover.clone();
            let hover_cleanup = hover.clone();
            let hovered = std::rc::Rc::new(std::cell::Cell::new(false));
            let hovered_enter = hovered.clone();
            let hovered_leave = hovered.clone();
            cleanup(move || {
                if hovered.get() {
                    hover_cleanup(false);
                }
            });
            view()
                .accessibility_elements_hidden(move || {
                    with_state(store, |state| state.dialog().is_some()).unwrap_or(false)
                })
                .absolute()
                .top(px(12.0))
                .left(px(0.0))
                .right(px(0.0))
                .items_center()
                // Only the toolbar takes presses: beside it they reach the tiles.
                .pointer_events(PointerEvents::BoxNone)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(RADIUS_LARGE))
                        .bg(move || panel(kit))
                        .on_mouse_enter(move |_: &MouseEvent| {
                            hovered_enter.set(true);
                            hover_enter(true);
                        })
                        .on_mouse_leave(move |_: &MouseEvent| {
                            hovered_leave.set(false);
                            hover_leave(false);
                        })
                        .child(mixed.body(Part::Toolbar, kit, move || {
                            let add_hook = add_hook.clone();
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .pointer_events(PointerEvents::BoxNone)
                                .child(when(
                                    move || limit().is_none(),
                                    move || pill("Add screen", add_hook.clone(), true),
                                ))
                                .child(when(
                                    move || limit().is_some(),
                                    move || {
                                        text(move || limit().unwrap_or_default())
                                            .px(px(10.0))
                                            .text_size(px(OSD_DETAIL))
                                            .text_color(tint(WHITE, TEXT_SECONDARY_ALPHA))
                                    },
                                ))
                                .child(pill("Exit multiview", exit_hook.clone(), false))
                                .into_element()
                        })),
                )
        },
    )
}

/// Whether a tile's buttons at its top right would lie under the
/// toolbar: then they go to its top left.
fn under_toolbar(tile: (f32, f32, f32, f32), buttons_w: f32, width: f32) -> bool {
    let right = tile.0 + tile.2 - INSET;
    let left = right - buttons_w;
    let center = width / 2.0;
    tile.1 + INSET < TOOLBAR_H && left < center + TOOLBAR_HALF_W && right > center - TOOLBAR_HALF_W
}

fn tile_name(store: MultiviewStore, channel: usize) -> String {
    let hooks = store.hooks();
    (hooks.data_version)();
    crate::kit::listing_labels::channel_label(
        &(hooks.channel_name)(channel),
        None,
        (hooks.score_privacy)(),
    )
}

fn heard_alone(store: MultiviewStore, id: u32) -> bool {
    (store.hooks().heard_alone)(Player::Tile(id))
}

fn size_action(enlarged: bool) -> (&'static str, Icon) {
    if enlarged {
        (tr("Reduce screen"), Icon::ExitFullScreen)
    } else {
        (tr("Enlarge screen"), Icon::FullScreen)
    }
}

/// Tile `index`'s Listen to this (when it is not the only player heard), enlarge
/// (or reduce) and remove buttons, with two or more tiles while the
/// pointer chrome shows.
pub fn tile_buttons(
    store: MultiviewStore,
    kit: Kit,
    index: usize,
    mixed: Mounted,
) -> impl IntoElement {
    let hooks = store.hooks();
    let chrome_shows = hooks.chrome_shows.clone();
    let several = move || with_state(store, |m| m.tiles().len() > 1).unwrap_or(false);
    let shown = computed(move || chrome_shows() && several() && mixed.exposed(store));
    let name = move || {
        with_state(store, |m| {
            m.tiles().get(index).map(|t| tile_name(store, t.channel))
        })
        .flatten()
        .unwrap_or_default()
    };
    let enlarged = move || with_state(store, |m| m.enlarged() == Some(index)).unwrap_or(false);
    // Heard alone: the only player with its sound on, as the one owner of
    // the sound says (a player window beside multiview with the sound on
    // too, #459, makes every tile offer Listen to this).
    let heard = move || {
        with_state(store, |m| m.tiles().get(index).map(|t| t.id()))
            .flatten()
            .is_none_or(|id| heard_alone(store, id))
    };
    let size = target();
    let buttons_w = {
        let heard = heard.clone();
        move || {
            let count = if heard() { 2.0 } else { 3.0 };
            count * size + (count - 1.0) * 6.0
        }
    };
    // From the tile's left edge: at its top right, unless the toolbar is there.
    let tile_rect = hooks.tile_rect.clone();
    let left = move || {
        let rect = tile_rect(index).unwrap_or((0.0, 0.0, 0.0, 0.0));
        if under_toolbar(rect, buttons_w(), crate::kit::viewport::size().width.0) {
            INSET
        } else {
            rect.2 - INSET - buttons_w()
        }
    };
    let listen_hook = hooks.listen.clone();
    let toggle_enlarge_hook = hooks.toggle_enlarge.clone();
    let remove_hook = hooks.remove.clone();
    let button = move |icon: Box<dyn Fn() -> Icon>, act: std::rc::Rc<dyn Fn(usize)>| {
        view()
            .role(AccessibilityRole::Button)
            .w(px(size))
            .h(px(size))
            .rounded(px(size / 2.0))
            .items_center()
            .justify_center()
            .bg(move || panel(kit))
            .hover(|s| s.bg(tint(WHITE, RESTING_ALPHA * 3)))
            .on_press(move || act(index))
            .child(
                svg(move || icons::src(icon()))
                    .size(px(size * 0.5))
                    .text_color(rgb(WHITE)),
            )
    };
    when(
        move || shown.get(),
        move || {
            let left = left.clone();
            let heard = heard.clone();
            let name_listen = name.clone();
            let name_enlarge = name.clone();
            let name_remove = name.clone();
            let listen_hook = listen_hook.clone();
            let toggle_enlarge_hook = toggle_enlarge_hook.clone();
            let remove_hook = remove_hook.clone();
            view()
                .absolute()
                .top(px(INSET))
                .left(move || px(left()))
                .pointer_events(PointerEvents::BoxNone)
                .child(mixed.body(Part::Tile(index), kit, move || {
                    let name_listen = name_listen.clone();
                    let name_enlarge = name_enlarge.clone();
                    let name_remove = name_remove.clone();
                    let listen_hook = listen_hook.clone();
                    view()
                        .flex_row()
                        .gap(px(6.0))
                        .pointer_events(PointerEvents::BoxNone)
                        .child(when(
                            move || !heard(),
                            move || {
                                let name_listen = name_listen.clone();
                                button(Box::new(|| Icon::Volume), listen_hook.clone()).label(
                                    move || format!("{}: {}", tr("Listen to this"), name_listen()),
                                )
                            },
                        ))
                        .child(
                            button(
                                Box::new(move || size_action(enlarged()).1),
                                toggle_enlarge_hook.clone(),
                            )
                            .label(move || {
                                format!("{}: {}", size_action(enlarged()).0, name_enlarge())
                            }),
                        )
                        .child(
                            button(Box::new(|| Icon::Close), remove_hook.clone()).label(
                                move || format!("{}: {}", tr("Remove screen"), name_remove()),
                            ),
                        )
                        .into_element()
                }))
        },
    )
}

fn hint_label() -> &'static str {
    tr("OK: menu · Back: full screen")
}

fn hint_shown(store: MultiviewStore) -> bool {
    (store.hooks().keys_shown)()
        && with_state(store, |m| {
            m.hint() && m.dialog().is_none() && m.pick().is_none()
        })
        .unwrap_or(false)
}

/// The keys' hint at the top center, until the first key or the deadline.
pub fn hint(store: MultiviewStore, kit: Kit, mixed: Mounted) -> impl IntoElement {
    when(
        move || hint_shown(store) && mixed.exposed(store),
        move || {
            view()
                .absolute()
                .top(px(12.0))
                .left(px(0.0))
                .right(px(0.0))
                .items_center()
                .pointer_events(PointerEvents::None)
                .child(mixed.body(Part::Hint, kit, move || {
                    text(hint_label)
                        .px(px(14.0))
                        .py(px(5.0))
                        .rounded(px(RADIUS_LARGE))
                        .bg(move || panel(kit))
                        .text_size(px(OSD_BADGE))
                        .text_color(tint(WHITE, TEXT_SECONDARY_ALPHA))
                        .into_element()
                }))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_keep_out_of_the_toolbar() {
        let width = 1280.0;
        // Two by two on a 16:9 window: the top left tile's top right
        // corner lies under the toolbar, the top right tile's does not.
        assert!(under_toolbar((3.0, 3.0, 634.0, 354.0), 78.0, width));
        assert!(!under_toolbar((643.0, 3.0, 634.0, 354.0), 78.0, width));
        // Side by side, vertically centered: well below it.
        assert!(!under_toolbar((3.0, 183.0, 634.0, 354.0), 78.0, width));
    }
}
