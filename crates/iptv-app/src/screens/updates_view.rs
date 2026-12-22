//! Pure view for the app updates panel, launch notice, and installer prompts.
//!
//! Renders [`UpdatesStore`] state and dispatches typed actions; no `Ui`, no
//! `WindowSet`, and no direct runtime/settings access.

use std::cell::Cell;
use std::rc::Rc;

use nsh_core::prelude::*;

use crate::host::updates::PromptAction;
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::fonts::{LIST_ITEM, LIST_SECONDARY};
use crate::kit::i18n::tr;
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::stores::updates::{PendingPrompt, UpdatesStore};

/// Optional lab renderer installed by the composition root. Its lease is
/// created only when the notes slot is placed in the primary window.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct UpdatesNotesSlot {
    pub(crate) slot: Prop<Option<Slot>>,
    pub(crate) is_primary: fn() -> bool,
    pub(crate) bind: fn(Memo<(String, f32)>),
}

pub(crate) fn layer(
    store: UpdatesStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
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
            move || panel(store, kit, touch, covered),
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
    let card = ui_kit::card_kit(kit, size, 680.0)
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
) -> View {
    let size = Scale::new();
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
    effect(move || {
        store.sync_panel_focus();
    });
    let fact = computed(move || store.panel_fact());
    let compact = move || crate::kit::viewport::size().height.0 < size.of(560.0);
    let card = ui_kit::card_kit(kit, size, 1040.0)
        .max_w(percentage(1.0))
        .h(move || {
            let viewport = crate::kit::viewport::size();
            if viewport.width.0 < size.of(620.0) {
                viewport.height
            } else {
                px((viewport.height.0 * 0.7).max(size.of(540.0)))
            }
        })
        .max_h(percentage(1.0))
        .py(move || size.px(if compact() { 12.0 } else { 24.0 }))
        .gap(move || size.px(if compact() { 6.0 } else { 8.0 }))
        .test_id("app-update-panel")
        .items_stretch()
        .accessibility_elements_hidden(move || store.prompt_open() || covered())
        .child(
            ui_kit::question(size, move || tr("App updates"))
                .element_ref(&title_ref)
                .role(AccessibilityRole::Header)
                .flex_shrink_0()
                .w_full()
                .text_left(),
        )
        .child(
            ui_kit::heading(size, move || fact.with(|f| f.status.clone()))
                .flex_shrink_0()
                .text_left()
                .test_id("app-update-status"),
        )
        .child(
            ui_kit::body(size, move || fact.with(|f| f.details.clone()))
                .flex_shrink_0()
                .text_left(),
        )
        .child(
            ui_kit::heading(size, move || tr("Release notes"))
                .role(AccessibilityRole::Header)
                .flex_shrink_0()
                .mt(move || px(size.text_scaled(LIST_SECONDARY)))
                .text_size(move || size.text_px(LIST_ITEM))
                .text_left(),
        )
        .child(
            store
                .notes_scroll()
                .view()
                .w_full()
                .flex_1()
                .min_h(px(0.0))
                .test_id("app-update-notes")
                .child(release_notes(size, move || fact.with(|f| f.notes.clone()))),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .justify_start()
                .w_full()
                .gap(move || size.px(12.0))
                .child(
                    ui_kit::button_kit(
                        kit,
                        touch,
                        size,
                        move || tr("Check for updates"),
                        move || fact.with(|f| f.focus == 0),
                        move || store.activate_panel(0),
                    )
                    .disabled(move || fact.with(|f| f.download_blocked))
                    .opacity(move || {
                        if fact.with(|f| f.download_blocked) {
                            0.4_f32
                        } else {
                            1.0_f32
                        }
                    }),
                )
                .child(when(
                    move || fact.with(|f| f.show_primary),
                    move || {
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || fact.with(|f| f.primary_label),
                            move || fact.with(|f| f.focus == 1),
                            move || store.activate_panel(1),
                        )
                        .disabled(move || fact.with(|f| f.download_blocked))
                        .opacity(move || {
                            if fact.with(|f| f.download_blocked) {
                                0.4_f32
                            } else {
                                1.0_f32
                            }
                        })
                    },
                ))
                .child(when(
                    move || fact.with(|f| f.show_manual_download),
                    move || {
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Download package"),
                            move || fact.with(|f| f.focus == 5),
                            move || store.activate_panel(5),
                        )
                        .disabled(move || fact.with(|f| f.download_blocked))
                        .opacity(move || {
                            if fact.with(|f| f.download_blocked) {
                                0.4_f32
                            } else {
                                1.0_f32
                            }
                        })
                    },
                ))
                .child(when(
                    move || fact.with(|f| f.show_skip),
                    move || {
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Skip this version"),
                            move || fact.with(|f| f.focus == 2),
                            move || store.activate_panel(2),
                        )
                        .disabled(move || !fact.with(|f| f.can_cancel))
                        .opacity(move || {
                            if fact.with(|f| f.can_cancel) {
                                1.0_f32
                            } else {
                                0.4_f32
                            }
                        })
                    },
                ))
                .child(ui_kit::button_kit(
                    kit,
                    touch,
                    size,
                    move || tr("Later"),
                    move || fact.with(|f| f.focus == 3),
                    move || store.activate_panel(3),
                ))
                .child(when(
                    move || fact.with(|f| f.show_cancel_download),
                    move || {
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Cancel download"),
                            move || fact.with(|f| f.focus == 4),
                            move || store.activate_panel(4),
                        )
                    },
                ))
                .child(when(
                    move || kit.back_controls(),
                    move || {
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            move || tr("Close"),
                            || false,
                            move || store.close(),
                        )
                    },
                )),
        );
    // Keep release notes mounted at their scroll position while a prompt is open.
    modal(size, card)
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

fn release_notes(size: Scale, notes: impl Fn() -> String + Copy + 'static) -> AnyElement {
    let native = move || ui_kit::body(size, notes).w_full().text_left();
    #[cfg(feature = "mixed-screens")]
    if let Some(pilot) = use_context::<UpdatesNotesSlot>()
        && (pilot.is_primary)()
    {
        let slot = pilot.slot;
        return when(
            move || slot.get().is_some(),
            move || {
                let projection = computed(move || (notes(), size.text_px(LIST_SECONDARY).0));
                (pilot.bind)(projection);
                slot.place(|slot| slot.w_full())
            },
        )
        .otherwise(native)
        .into_element();
    }
    native().into_element()
}

fn notice(store: UpdatesStore, kit: Kit, touch: TouchHook) -> View {
    use crate::theme::{NOTICE_EDGE, RADIUS_LARGE};
    const ANSWER_WIDTH: f32 = 120.0;
    let size = Scale::new();
    let colors = move || kit.with_theme(|t| t.notice());
    let card = ui_kit::card_kit(kit, size, 560.0)
        .test_id("app-update-notice")
        .role(AccessibilityRole::Alert)
        .max_w(percentage(1.0))
        .rounded(move || size.px(RADIUS_LARGE))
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
