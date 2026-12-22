//! Native Rust badge and hover-control views for desktop compact PiP.
//!
//! Retained for active native-only callers (plain Cargo, Rust rollback,
//! Settings-only `mixed-ui`, TUI, Tizen, and headless/pilot fallback runs) and
//! retired from embedded `mixed-screens` builds where `mixed/PipControls.tsx`
//! renders the badge and controls.

use nsh_core::prelude::*;

use super::sound_badge_state;
use crate::kit::facts::TouchHook;
use crate::kit::i18n::tr;
use crate::kit::ui_kit::icons::{self, Icon};
use crate::stores::pip::PipStore;
use crate::tint;

const WHITE: u32 = 0xFFFFFF;

pub(super) fn chrome(store: PipStore, shown: Signal<bool>, touch: TouchHook) -> impl IntoElement {
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(sound_badge(store))
        .child(when(move || shown.get(), move || controls(store, touch)))
}

/// A passive indication of whether the compact player is heard.
fn sound_badge(store: PipStore) -> impl IntoElement {
    dynamic(move || {
        let badge = sound_badge_state(store)?;
        Some(
            view()
                .test_id(badge.id)
                .label(badge.label)
                .absolute()
                .left(px(8.0))
                .bottom(px(8.0))
                .w(px(24.0))
                .h(px(24.0))
                .rounded(px(12.0))
                .items_center()
                .justify_center()
                .bg(tint(0x000000, 0x99))
                .pointer_events(PointerEvents::None)
                .child(
                    svg(icons::src(badge.icon))
                        .size(px(14.0))
                        .text_color(rgb(WHITE)),
                ),
        )
    })
}

/// Back to the window at the top left, close at the top right, the previous
/// channel, play/pause and the next channel in the middle, Listen to this at
/// the bottom right.
fn controls(store: PipStore, touch: TouchHook) -> impl IntoElement {
    let paused = move || store.paused();
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .bg(tint(0x000000, 0x40))
        .child(
            button(
                "pip-back",
                || tr("Back to the app"),
                || Icon::BackToApp,
                32.0,
                move || {
                    touch.notify();
                    store.exit_back_to_app();
                },
            )
            .absolute()
            .top(px(8.0))
            .left(px(8.0)),
        )
        .child(
            button(
                "pip-close",
                || tr("Close"),
                || Icon::Close,
                32.0,
                move || {
                    touch.notify();
                    store.exit_close();
                },
            )
            .absolute()
            .top(px(8.0))
            .right(px(8.0)),
        )
        .child(when(
            move || store.listen_choice() && !store.listen_heard(),
            move || {
                button(
                    "pip-listen",
                    || tr("Listen to this"),
                    || Icon::Volume,
                    32.0,
                    move || store.listen_select(),
                )
                .absolute()
                .bottom(px(8.0))
                .right(px(8.0))
            },
        ))
        .child(
            view()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .flex_row()
                .gap(px(16.0))
                .pointer_events(PointerEvents::BoxNone)
                .child(when(
                    move || store.zappable(),
                    move || {
                        button(
                            "pip-previous",
                            || tr("Previous channel"),
                            || Icon::ChannelPrevious,
                            32.0,
                            move || {
                                touch.notify();
                                store.zap(-1);
                            },
                        )
                    },
                ))
                .child(button(
                    "pip-play",
                    move || {
                        if paused() { tr("Play") } else { tr("Pause") }
                    },
                    move || if paused() { Icon::Play } else { Icon::Pause },
                    48.0,
                    move || {
                        touch.notify();
                        store.toggle_paused();
                    },
                ))
                .child(when(
                    move || store.zappable(),
                    move || {
                        button(
                            "pip-next",
                            || tr("Next channel"),
                            || Icon::ChannelNext,
                            32.0,
                            move || {
                                touch.notify();
                                store.zap(1);
                            },
                        )
                    },
                )),
        )
}

fn button(
    id: &'static str,
    name: impl Fn() -> &'static str + 'static,
    icon: impl Fn() -> Icon + 'static,
    size: f32,
    act: impl Fn() + 'static,
) -> View {
    view()
        .role(AccessibilityRole::Button)
        .test_id(id)
        .w(px(size))
        .h(px(size))
        .rounded(px(size / 2.0))
        .items_center()
        .justify_center()
        .bg(tint(0x000000, 0x99))
        .hover(|s| s.bg(tint(0x303030, 0xE0)))
        .label(name)
        .on_press(move || {
            log::info!("iptv pip window: {id}");
            act();
        })
        .child(
            svg(move || icons::src(icon()))
                .size(px(size * 0.55))
                .text_color(rgb(WHITE)),
        )
}
