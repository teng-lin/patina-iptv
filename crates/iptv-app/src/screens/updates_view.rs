//! Pure view for the app updates panel, launch notice, and installer prompts.
//!
//! Renders [`UpdatesStore`] state and dispatches typed actions; no `Ui`, no
//! `WindowSet`, and no direct runtime/settings access.

use std::cell::Cell;
use std::rc::Rc;

use nsh_core::prelude::*;

use crate::host::updates::PromptAction;
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{LIST_ITEM, LIST_SECONDARY, TITLE};

pub(crate) mod model;
use crate::kit::i18n::tr;
use crate::kit::presentation::{DisplayRow, paint};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::updates::{PendingPrompt, UpdatesStore};
use model::{PanelAction, PanelModel};

/// Optional lab renderer supplied by the window composition root.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct UpdatesSlot {
    pub(crate) surface: usize,
    pub(crate) slot: Prop<Option<Slot>>,
    pub(crate) bind: fn(usize, PanelModel),
}

pub(crate) fn layer(
    store: UpdatesStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
    #[cfg(feature = "mixed-screens")] pilot: Option<UpdatesSlot>,
) -> View {
    if !store.available() {
        return view();
    }
    view()
        .pointer_events(PointerEvents::BoxNone)
        .absolute()
        .inset_0()
        .child(when(
            move || store.is_open(),
            move || {
                panel(
                    store,
                    kit,
                    touch,
                    covered,
                    #[cfg(feature = "mixed-screens")]
                    pilot,
                )
            },
        ))
        .child(when(
            move || store.notice_open(),
            move || notice(store, kit, touch),
        ))
        .child(dynamic(move || {
            store
                .active_prompt()
                .map(|prompt| prompt_view(store, prompt, kit, touch, covered))
        }))
}

/// A safe-area inset shared by the launch notice, update panel and installer prompts.
fn bottom_center(size: Scale, card: impl IntoElement) -> View {
    view()
        .absolute()
        .inset_0()
        .p_safe_area()
        .pointer_events(PointerEvents::BoxNone)
        .child(
            view()
                .pointer_events(PointerEvents::BoxNone)
                .flex_1()
                .m(move || size.px(ui_kit::MARGIN_Y))
                .items_center()
                .justify_end()
                .child(card),
        )
}

fn modal(size: Scale, card: impl IntoElement) -> View {
    view()
        .absolute()
        .inset_0()
        .bg(crate::tint(0x000000, 0x99))
        .on_press(|| {})
        .child(bottom_center(size, card))
}

fn prompt_view(
    store: UpdatesStore,
    pending: Rc<PendingPrompt>,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> View {
    let size = Scale::new();
    let dialog_ref = element_ref();
    effect(move || {
        if !covered() && screen_reader() {
            drop(request_animation_frame(move |_| {
                dialog_ref.set_accessibility_focus()
            }));
        }
    });
    let show_dismiss = {
        let dismiss = pending.prompt.dismiss;
        move || dismiss != "Close" || kit.back_controls()
    };
    let actions = pending
        .prompt
        .actions
        .iter()
        .enumerate()
        .map(|(at, action)| {
            let label = match action {
                PromptAction::Answer { label, .. } => *label,
                PromptAction::CopyCommand(_) => iptv_core::message::key("Copy command"),
            };
            let prompt = Rc::clone(&pending);
            ui_kit::button_kit(
                kit,
                touch,
                size,
                move || tr(label),
                move || store.prompt_focus() == at,
                move || store.activate_prompt(&prompt, at),
            )
        });
    let dismiss_at = pending.prompt.actions.len();
    effect(move || {
        store.clamp_prompt_focus(show_dismiss(), dismiss_at);
    });
    let title = pending.prompt.title;
    let dismiss_label = pending.prompt.dismiss;
    let dismiss_prompt = Rc::clone(&pending);
    let style = crate::kit::presentation::finish();
    let card = ui_kit::card_kit(kit, size, 680.0)
        .rounded(move || size.px(style.radius(16.0)))
        .bg(move || rgb(style.panel(kit.with_theme(|t| t.background.panel))))
        .max_w(percentage(1.0))
        .max_h(percentage(1.0))
        .test_id("app-update-prompt")
        .element_ref(&dialog_ref)
        .role(AccessibilityRole::AlertDialog)
        .label(move || tr(title))
        .accessibility_elements_hidden(covered)
        .items_center()
        .child(
            ui_kit::question(size, move || tr(title))
                .w_full()
                .text_center(),
        )
        .child(
            store
                .prompt_scroll()
                .view()
                .w_full()
                .max_h(move || px(crate::kit::viewport::size().height.0 * 0.45))
                .test_id("app-update-prompt-description")
                .child(
                    ui_kit::body(size, pending.prompt.description.clone())
                        .w_full()
                        .text_center(),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .justify_center()
                .gap(move || size.px(12.0))
                .children(actions)
                .child(when(show_dismiss, move || {
                    let prompt = Rc::clone(&dismiss_prompt);
                    ui_kit::button_kit(
                        kit,
                        touch,
                        size,
                        move || tr(dismiss_label),
                        move || store.prompt_focus() == dismiss_at,
                        move || prompt.respond(None),
                    )
                })),
        );
    modal(size, card)
}

fn panel(
    store: UpdatesStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
    #[cfg(feature = "mixed-screens")] pilot: Option<UpdatesSlot>,
) -> View {
    let size = Scale::new();
    effect(move || store.sync_panel_focus());
    let model = PanelModel::mount(store, kit, touch, size, computed(covered));
    let projection = model.projection();
    let native = move || native_panel(store, kit, touch, size, model, covered);
    #[cfg(feature = "mixed-screens")]
    let card = if let Some(pilot) = pilot {
        when(
            move || pilot.slot.get().is_some(),
            move || {
                (pilot.bind)(pilot.surface, model);
                pilot.slot.place(move |s| {
                    s.w(move || px(projection.with(|p| p.layout.width)))
                        .h(move || px(projection.with(|p| p.layout.height)))
                        .max_w(percentage(1.0))
                        .max_h(percentage(1.0))
                })
            },
        )
        .otherwise(native)
        .into_element()
    } else {
        native().into_element()
    };
    #[cfg(not(feature = "mixed-screens"))]
    let card = native().into_element();
    // Keep the card and its notes scroll mounted while a native prompt is open.
    modal(size, card)
        .accessibility_elements_hidden(move || projection.with(|p| p.prompt_open || p.covered))
        .opacity(move || {
            if store.prompt_open() {
                0.0_f32
            } else {
                1.0_f32
            }
        })
        .pointer_events(move || {
            if store.prompt_open() {
                PointerEvents::None
            } else {
                PointerEvents::Auto
            }
        })
}

// Keep the focus target in Rust across renderer changes. Measure the localized
// native heading so the fill-sized renderer gets the same wrapping height.
fn update_heading(
    size: Scale,
    role: &'static str,
    title: impl Fn() -> &'static str + Copy + 'static,
    sp: f32,
    native: impl Fn() -> Text + Copy + 'static,
) -> View {
    view()
        .role(AccessibilityRole::Header)
        .label(title)
        .flex_shrink_0()
        .w_full()
        .child(
            view()
                .accessibility_elements_hidden(true)
                .opacity(0.0_f32)
                .child(native()),
        )
        .child(
            view()
                .absolute()
                .inset_0()
                .accessibility_elements_hidden(true)
                .pointer_events(PointerEvents::None)
                .child(paint(
                    move || DisplayRow {
                        role: role.to_owned(),
                        title: title().to_owned(),
                        font_size: size.text_px(sp).0,
                        ..Default::default()
                    },
                    native,
                )),
        )
}

fn native_panel(
    store: UpdatesStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    model: PanelModel,
    covered: impl Fn() -> bool + Copy + 'static,
) -> View {
    let title_ref = element_ref();
    let prompt_was_open = Cell::new(false);
    effect(move || {
        let prompt = store.prompt_open();
        if prompt_was_open.replace(prompt) && !prompt && screen_reader() && !covered() {
            drop(request_animation_frame(move |_| {
                title_ref.set_accessibility_focus()
            }));
        }
    });
    let projection = model.projection();
    let actions = PanelAction::ORDER.into_iter().map(move |action| {
        let control = move || projection.with(|p| p.control(action));
        when(
            move || control().is_some(),
            move || {
                let enabled = move || control().is_some_and(|c| c.enabled);
                ui_kit::button_kit(
                    kit,
                    touch,
                    size,
                    move || control().map_or("", |c| c.label),
                    move || control().is_some_and(|c| c.focused),
                    move || model.activate(action),
                )
                .disabled(move || !enabled())
                .opacity(move || if enabled() { 1.0_f32 } else { 0.4_f32 })
            },
        )
    });
    let title = move || projection.with(|p| p.title);
    let notes_title = move || projection.with(|p| p.notes_title);
    ui_kit::card_kit(kit, size, 1040.0)
        .max_w(percentage(1.0))
        .h(move || px(projection.with(|p| p.layout.height)))
        .max_h(percentage(1.0))
        .py(move || px(projection.with(|p| p.layout.padding_y)))
        .gap(move || px(projection.with(|p| p.layout.gap)))
        .test_id("app-update-panel")
        .items_stretch()
        .child(
            update_heading(size, "updates-title", title, TITLE, move || {
                ui_kit::question(size, title).w_full().text_left()
            })
            .element_ref(&title_ref),
        )
        .child(
            ui_kit::heading(size, move || projection.with(|p| p.fact.status.clone()))
                .flex_shrink_0()
                .text_left()
                .test_id("app-update-status"),
        )
        .child(
            ui_kit::body(size, move || projection.with(|p| p.fact.details.clone()))
                .flex_shrink_0()
                .text_left(),
        )
        .child(
            update_heading(
                size,
                "updates-notes-title",
                notes_title,
                LIST_ITEM,
                move || {
                    ui_kit::heading(size, notes_title)
                        .text_size(move || size.text_px(LIST_ITEM))
                        .text_left()
                },
            )
            .mt(move || px(size.text_scaled(LIST_SECONDARY))),
        )
        .child(
            store
                .notes_scroll()
                .view()
                .w_full()
                .flex_1()
                .min_h(px(0.0))
                .test_id("app-update-notes")
                .child(
                    ui_kit::body(size, move || projection.with(|p| p.fact.notes.clone()))
                        .w_full()
                        .text_left(),
                ),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .justify_start()
                .w_full()
                .gap(move || size.px(12.0))
                .children(actions),
        )
}

fn notice(store: UpdatesStore, kit: Kit, touch: TouchHook) -> View {
    use crate::theme::{NOTICE_EDGE, RADIUS_LARGE};
    const ANSWER_WIDTH: f32 = 120.0;
    let size = Scale::new();
    let colors = move || kit.with_theme(|t| t.notice());
    let style = crate::kit::presentation::finish();
    let card = ui_kit::card_kit(kit, size, 560.0)
        .test_id("app-update-notice")
        .role(AccessibilityRole::Alert)
        .max_w(percentage(1.0))
        .rounded(move || size.px(style.radius(RADIUS_LARGE)))
        .bg(move || rgb(colors().surface))
        .border(move || size.px(NOTICE_EDGE))
        .border_color(move || rgb(colors().edge))
        .items_center()
        .gap(move || size.px(20.0))
        .child(
            ui_kit::question(size, move || {
                if store.notice_pending_ready() {
                    tr("Update ready to install. Install now?")
                } else {
                    tr("A new version of Patina is available. Update now?")
                }
            })
            .text_center(),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .justify_center()
                .gap(move || size.px(16.0))
                .child(
                    ui_kit::button_kit(
                        kit,
                        touch,
                        size,
                        move || tr("Yes"),
                        move || store.focus() == 0,
                        move || store.accept_notice(),
                    )
                    .min_w(move || size.px(ANSWER_WIDTH)),
                )
                .child(
                    ui_kit::button_kit(
                        kit,
                        touch,
                        size,
                        move || tr("No"),
                        move || store.focus() == 1,
                        move || store.dismiss_notice(),
                    )
                    .min_w(move || size.px(ANSWER_WIDTH)),
                ),
        );
    bottom_center(size, card)
}
