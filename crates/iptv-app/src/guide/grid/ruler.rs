//! The date and time and Now button sit over
//! the channel column. The slot times and the now line's dot slide with
//! the programs (`pan.rs`).

use crate::kit::i18n::tr;

use super::BAND;
use iptv_presentation::guide::timeline::MARGIN;
use nsh_core::prelude::*;

use super::Pan;
use crate::kit::facts::Kit;
use crate::kit::fonts::{RULER, SANS, text_width};
use crate::kit::guide_appearance::{
    self as appearance, DOT, NowLine, RULER_H, SEPARATOR_H, TICK_INSET,
};
use crate::kit::scale::Scale;
use crate::stores::guide::GuideStore;
use crate::theme::{RESTING_ALPHA, TEXT_SECONDARY_ALPHA};
use crate::{clock, tint};
use iptv_presentation::guide::{PAST, STEP};

const WHITE: u32 = 0xFFFFFF;

#[allow(clippy::too_many_arguments)]
pub(super) fn ruler(
    store: GuideStore,
    kit: Kit,
    size: Scale,
    column: fn() -> f32,
    pan: Pan,
    now_x: Memo<Option<f32>>,
    width: Signal<f32>,
    #[cfg(feature = "mixed-screens")] tsx_ruler_label: Memo<bool>,
    #[cfg(feature = "mixed-screens")] lineup_shown: Memo<bool>,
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
    // Slot times and the now mark measure the native cells: with the lineup
    // over those, they would point at nothing.
    let scale_opacity = move || {
        #[cfg(feature = "mixed-screens")]
        if lineup_shown.get() {
            return 0.0_f32;
        }
        1.0_f32
    };
    // Back to now, once the view left it.
    let timeline_controls = move || !(store.hooks().guide_order_open)();
    let make_now_button = move || {
        when(
            move || timeline_controls() && pan.away(),
            move || button(|| tr("Now")).on_press(move || pan.to_now()),
        )
    };
    // Opening both side panels can leave less than one clock label per
    // programme slot. Space ticks independently of the programme grid.
    let minimum_pitch = computed(move || {
        let measure = text_width(size, RULER, SANS, 400);
        let style = crate::kit::i18n::clock_style();
        let time = |hour| iptv_presentation::clock::time(hour * 60_i64 + 30, style);
        measure(&time(10)).max(measure(&time(12))).ceil() + size.of(TICK_INSET)
    });
    let interval = computed(move || {
        tick_interval(
            STEP as f32 * pan.scale(),
            minimum_pitch.get(),
            (store.hooks().font_factor)() > 1.0,
        )
    });
    let tick_step = move || interval.get();
    let first = move || {
        let step = tick_step();
        pan.band().base.div_euclid(step) * step + step
    };
    let tick_width = move || (tick_step() as f32 * pan.scale() - size.of(TICK_INSET)).max(0.0);
    let tick = move |i: i32| {
        // The epoch comes with the data; now decides which day is "today".
        appearance::ruler_tick(size, move || {
            (store.hooks().guide_data)();
            store.focus_now();
            let label = clock(first() + i * tick_step());
            tick_label(label, tick_width(), |line| {
                text_width(size, RULER, SANS, 400)(line)
            })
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
        .w(move || px(tick_width()))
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
                        .h_full()
                        .flex_row()
                        .items_center()
                        .gap(move || size.px(6.0))
                        .px(move || size.px(16.0))
                        .child({
                            #[cfg(feature = "mixed-screens")]
                            {
                                when(move || tsx_ruler_label.get(), || view().flex_1())
                                    .otherwise(move || {
                                        view()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .flex_row()
                                            .items_center()
                                            .gap(move || size.px(6.0))
                                            .child(
                                                date_time(store, kit, size, pan)
                                                    .flex_1()
                                                    .min_w(px(0.0)),
                                            )
                                            .child(make_now_button())
                                    })
                                    .into_element()
                            }
                            #[cfg(not(feature = "mixed-screens"))]
                            {
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(move || size.px(6.0))
                                    .child(date_time(store, kit, size, pan).flex_1().min_w(px(0.0)))
                                    .child(make_now_button())
                                    .into_element()
                            }
                        }),
                )
                .child(
                    view()
                        .flex_1()
                        .h_full()
                        .overflow_hidden()
                        .opacity(scale_opacity)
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
        .child(when(
            move || (store.hooks().now_line)() != NowLine::Hidden,
            // The now dot and the line through the separator under it, over
            // the programs only, sliding with them.
            move || {
                view()
                    .absolute()
                    .bottom(px(0.0))
                    .h(move || px(SEPARATOR_H + size.of(DOT)))
                    .left(move || px(column()))
                    .right(px(0.0))
                    .opacity(scale_opacity)
                    .overflow_hidden()
                    .pointer_events(PointerEvents::None)
                    .child(
                        appearance::now_marker(size, now_x, move || {
                            crate::guide::panels::grid_fill(
                                store,
                                kit.with_theme(|t| t.guide().now_line),
                            )
                        })
                        .test_id("guide-now-marker")
                        .bind_translate_x(&pan.offset()),
                    )
            },
        ))
}

/// The date of the day shown (where now sits in its default window) and
/// the time now, at the left of the ruler in the light accent.
fn date_time(store: GuideStore, kit: Kit, size: Scale, pan: Pan) -> Text {
    text(move || {
        (store.hooks().guide_data)();
        let now = store.focus_now();
        let shown = pan.band().base + MARGIN + PAST;
        crate::guide::header::ruler_label(&*(store.hooks().catalog)(), shown, now)
    })
    .number_of_lines(1)
    .font_family(SANS)
    .text_size(move || size.text_px(RULER))
    .text_color(move || rgb(kit.with_theme(|t| t.guide().ruler_date)))
}

fn tick_interval(slot: f32, minimum: f32, enlarged: bool) -> i32 {
    if !enlarged && slot >= minimum {
        STEP
    } else if slot * 2.0 >= minimum {
        STEP * 2
    } else {
        STEP * 4
    }
}

// The presentation clock joins the date and localized time with " · ".
// Keep the time readable when the date would push it out of the slot.
fn tick_label(label: String, width: f32, measure: impl FnOnce(&str) -> f32) -> String {
    if let Some((_, time)) = label.rsplit_once(" · ")
        && measure(&label) > width
    {
        return time.to_owned();
    }
    label
}

#[cfg(test)]
mod tests {
    use super::{STEP, tick_interval, tick_label};

    #[test]
    fn narrow_side_panels_leave_room_for_clock_labels() {
        assert_eq!(tick_interval(90.0, 90.0, false), STEP);
        assert_eq!(tick_interval(90.0, 90.0, true), STEP * 2);
        assert_eq!(tick_interval(55.0, 90.0, false), STEP * 2);
        assert_eq!(tick_interval(29.0, 60.0, false), STEP * 4);
    }

    #[test]
    fn narrow_ticks_keep_the_complete_local_time() {
        for time in ["12:00 AM", "00:30", "午前1:00"] {
            let dated = format!("Thu 24 · {time}");
            assert_eq!(tick_label(dated.clone(), 117.0, |_| 124.0), time);
            assert_eq!(tick_label(dated.clone(), 124.0, |_| 124.0), dated);
        }
    }

    #[test]
    fn plain_times_need_no_measurement() {
        assert_eq!(
            tick_label("11:30 PM".into(), 50.0, |_| unreachable!()),
            "11:30 PM"
        );
    }
}
