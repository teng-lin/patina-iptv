//! The date and time and Now button sit over
//! the channel column. The slot times and the now line's dot slide with
//! the programs (`pan.rs`).

use crate::kit::i18n::tr;

use super::BAND;
use iptv_presentation::guide::timeline::MARGIN;
use nsh_core::prelude::*;

use super::{NOW_W, Pan};
use crate::kit::facts::Kit;
use crate::kit::fonts::{RULER, SANS};
use crate::kit::scale::Scale;
use crate::stores::guide::GuideStore;
use crate::theme::{RESTING_ALPHA, TEXT_SECONDARY_ALPHA};
use crate::{clock, tint};
use iptv_presentation::guide::{PAST, STEP};

/// The ruler's height, the line under it and the now dot's diameter (the
/// height, dot and inset at full size, scaled with the grid).
pub const RULER_H: f32 = 36.0;
const SEPARATOR_H: f32 = 1.0;
const DOT: f32 = 8.0;
/// A slot time's inset from its half hour.
const TICK_INSET: f32 = 8.0;
const WHITE: u32 = 0xFFFFFF;

pub(super) fn ruler(
    store: GuideStore,
    kit: Kit,
    size: Scale,
    column: fn() -> f32,
    pan: Pan,
    now_x: Memo<Option<f32>>,
    width: Signal<f32>,
) -> impl IntoElement {
    let button = move |label: fn() -> &'static str| {
        text(label)
            .role(AccessibilityRole::Button)
            .px(move || size.px(10.0))
            .rounded(move || size.px(4.0))
            .bg(tint(WHITE, RESTING_ALPHA))
            .text_color(tint(WHITE, TEXT_SECONDARY_ALPHA))
            .font_family(SANS)
            .text_size(move || size.text_px(RULER))
    };
    // Back to now, once the view left it.
    let timeline_controls = move || !(store.hooks().guide_order_open)();
    let now_button = when(
        move || timeline_controls() && pan.away(),
        move || button(|| tr("Now")).on_press(move || pan.to_now()),
    );
    // Enlarged text needs room for localized 12-hour labels (including
    // the day period). Use hourly ticks rather than ellipsizing minutes.
    let tick_step = move || {
        if (store.hooks().font_factor)() > 1.0 {
            STEP * 2
        } else {
            STEP
        }
    };
    let first = move || {
        let step = tick_step();
        pan.band().base.div_euclid(step) * step + step
    };
    let tick = move |i: i32| {
        // The epoch comes with the data; now decides which day is "today".
        text(move || {
            (store.hooks().guide_data)();
            store.focus_now();
            clock(first() + i * tick_step())
        })
        .absolute()
        .left(move || {
            let at = (first() + i * tick_step() - pan.band().base) as f32;
            px(at * pan.scale() + size.of(TICK_INSET))
        })
        // Its slot's width, not its text's: sized to its text it would be
        // fitted to the room between it and the right edge of this strip,
        // which the slide does not move, and a time near the edge came out
        // as "2" or "…" (CoreText, Pango) though it showed on screen. The
        // strip's clip cuts what passes its edge, as the cells' titles.
        .w(move || px((tick_step() as f32 * pan.scale() - size.of(TICK_INSET)).max(0.0)))
        .number_of_lines(1)
        .font_family(SANS)
        .text_size(move || size.text_px(RULER))
        .text_color(tint(WHITE, TEXT_SECONDARY_ALPHA))
    };
    let separator =
        move || crate::guide::panels::grid_fill(store, kit.with_theme(|t| t.guide().separator));
    view()
        .child(
            view()
                .h(move || px(size.whole(RULER_H)))
                .flex_row()
                .items_center()
                .child(
                    // Date and time, with Now available after browsing away.
                    view()
                        .w(move || px(column()))
                        .flex_row()
                        .items_center()
                        .gap(move || size.px(6.0))
                        .px(move || size.px(16.0))
                        .child(date_time(store, kit, size, pan).flex_1().min_w(px(0.0)))
                        .child(now_button),
                )
                .child(
                    view()
                        .flex_1()
                        .h_full()
                        .overflow_hidden()
                        .on_layout(move |b: &Bounds<Points>| width.set(b.size.width.0))
                        .child(
                            view()
                                .absolute()
                                .inset_0()
                                .justify_center()
                                .bind_translate_x(&pan.offset())
                                .children((0..=BAND / STEP).map(tick)),
                        ),
                ),
        )
        .child(view().h(px(SEPARATOR_H)).bg(separator))
        .child(
            // The now dot and the line through the separator under it, over
            // the programs only, sliding with them.
            view()
                .absolute()
                .bottom(px(0.0))
                .h(move || px(SEPARATOR_H + size.of(DOT)))
                .left(move || px(column()))
                .right(px(0.0))
                .overflow_hidden()
                .pointer_events(PointerEvents::None)
                .child(
                    view()
                        .absolute()
                        .inset_0()
                        .bind_translate_x(&pan.offset())
                        .opacity(move || if now_x.get().is_some() { 1.0_f32 } else { 0.0 })
                        .child(
                            view()
                                .absolute()
                                .top(px(0.0))
                                .w(move || size.px(DOT))
                                .h(move || size.px(DOT))
                                .rounded(move || size.px(DOT / 2.0))
                                .left(move || px(now_x.get().unwrap_or(0.0) - size.of(DOT) / 2.0))
                                .bg(move || {
                                    crate::guide::panels::grid_fill(
                                        store,
                                        kit.with_theme(|t| t.guide().now_line),
                                    )
                                }),
                        )
                        .child(
                            view()
                                .absolute()
                                .bottom(px(0.0))
                                .h(move || px(SEPARATOR_H + size.of(DOT) / 2.0))
                                .w(px(NOW_W))
                                .left(move || px(now_x.get().unwrap_or(0.0) - NOW_W / 2.0))
                                .bg(move || {
                                    crate::guide::panels::grid_fill(
                                        store,
                                        kit.with_theme(|t| t.guide().now_line),
                                    )
                                }),
                        ),
                ),
        )
}

/// The date of the day shown (where now sits in its default window) and
/// the time now, at the left of the ruler in the light accent.
fn date_time(store: GuideStore, kit: Kit, size: Scale, pan: Pan) -> Text {
    text(move || {
        (store.hooks().guide_data)();
        let now = store.focus_now();
        let shown = pan.band().base + MARGIN + PAST;
        let unix = iptv_core::guide::unix_of(&*(store.hooks().catalog)(), shown);
        format!(
            "{}  {}",
            iptv_presentation::clock::date(
                unix,
                crate::kit::clock::offset_minutes(unix),
                crate::kit::i18n::clock_style()
            ),
            clock(now)
        )
    })
    .number_of_lines(1)
    .font_family(SANS)
    .text_size(move || size.text_px(RULER))
    .text_color(move || rgb(kit.with_theme(|t| t.guide().ruler_date)))
}
