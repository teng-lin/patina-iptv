//! Parental modal view: renders [`ParentalStore`] projections and dispatches
//! typed commands. Owns no reactive state, no `Ui`, and no runtime calls.

use iptv_presentation::parental::Phase;
use nsh_core::element::input;
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
#[cfg(feature = "mixed-screens")]
use crate::kit::fonts::{LIST_ITEM, SECTION};
use crate::kit::i18n::{tr, trf};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
#[cfg(feature = "mixed-screens")]
use crate::stores::parental::Prompt;
use crate::stores::parental::{ManageRowFact, ParentalStore, PromptHeading, StatusFact};
use crate::tint;

/// Non-sensitive modal chrome projected for the Parental modal.
/// Never carries PIN digits, masked dots, attempts, recovery codes, or target names.
/// Private `prompt` handle and `covered` stay in Rust to fence stale or covered commands.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, PartialEq)]
pub(crate) struct ParentalChrome {
    pub(crate) prompt: Option<Prompt>,
    pub(crate) covered: bool,
    pub(crate) heading: String,
    pub(crate) cancel_label: &'static str,
    pub(crate) cancel_focused: bool,
    pub(crate) cancel_disabled: bool,
    pub(crate) scale: f32,
    pub(crate) heading_text_size: f32,
    pub(crate) button_text_size: f32,
}

/// Narrow projection model for the Parental modal's ordinary non-sensitive chrome.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct ParentalChromeModel {
    store: ParentalStore,
    scale: Scale,
    covered: Memo<bool>,
}

/// Optional lab renderer installed by the composition root.
#[cfg(feature = "mixed-screens")]
type RenderSlot = Box<dyn Fn() -> AnyElement>;
#[cfg(feature = "mixed-screens")]
type FallbackSlot = Box<dyn FnOnce() -> View>;
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct ParentalChromeSlot(
    pub(crate) fn(ParentalChromeModel, TouchHook, RenderSlot, FallbackSlot) -> AnyElement,
);

#[cfg(feature = "mixed-screens")]
impl ParentalChromeModel {
    pub(crate) fn new(store: ParentalStore, scale: Scale, covered: Memo<bool>) -> Self {
        Self {
            store,
            scale,
            covered,
        }
    }

    pub(crate) fn visible(self) -> bool {
        self.store.is_open()
    }

    pub(crate) fn project(self) -> Option<ParentalChrome> {
        if !self.visible() {
            return None;
        }
        let covered = self.covered.get();
        Some(ParentalChrome {
            prompt: self.store.prompt(),
            covered,
            heading: format_heading(self.store.heading()),
            cancel_label: tr("Cancel"),
            cancel_focused: self.store.cancel_focused(),
            cancel_disabled: self.store.committing() || covered,
            scale: self.scale.get(),
            heading_text_size: self.scale.text_scaled(SECTION),
            button_text_size: self.scale.text_scaled(LIST_ITEM),
        })
    }

    pub(crate) fn dispatch_cancel(self, expected_prompt: Option<Prompt>) -> bool {
        if self.covered.get_untracked()
            || !untracked(|| self.store.is_open())
            || untracked(|| self.store.committing())
            || untracked(|| self.store.prompt()) != expected_prompt
        {
            return false;
        }
        self.store.close();
        true
    }
}

fn format_heading(heading: Option<PromptHeading>) -> String {
    match heading {
        None => String::new(),
        Some(PromptHeading::BlockedContent) => tr("Blocked content").to_owned(),
        Some(PromptHeading::Unlock) => tr("Enter parental PIN").to_owned(),
        Some(PromptHeading::OldPin) => tr("Enter current PIN").to_owned(),
        Some(PromptHeading::NewPin) => tr("Choose a new PIN").to_owned(),
        Some(PromptHeading::ConfirmPin) => tr("Confirm new PIN").to_owned(),
        Some(PromptHeading::RecoverPin) => tr("Recover parental PIN").to_owned(),
        Some(PromptHeading::SaveRecoveryCode) => tr("Save your recovery code").to_owned(),
    }
}

fn format_manage_row(fact: ManageRowFact) -> String {
    match fact {
        ManageRowFact::Unblock { name } => {
            let display = name.unwrap_or_else(|| tr("Unavailable content").to_owned());
            trf("Unblock {name}", &[("name", display.as_str().into())])
        }
        ManageRowFact::LockNow => tr("Lock now").to_owned(),
    }
}

fn format_status(fact: Option<StatusFact>) -> String {
    match fact {
        None => String::new(),
        Some(StatusFact::Checking) => tr("Checking…").to_owned(),
        Some(StatusFact::Message(message)) => tr(message.as_str()).to_owned(),
    }
}

fn manager(store: ParentalStore, kit: Kit, touch: TouchHook, size: Scale) -> View {
    let count = move || store.manage_count();
    let list = element_ref();
    effect(move || {
        if let Some(focus) = store.focus_index() {
            list.scroll_to_index(focus as u32, percentage(0.5), px(0.0), false);
        }
    });
    view().child(
        nsh_core::element::list(count, move |at: Position| {
            let label = move || format_manage_row(store.manage_row(at.index()));
            ui_kit::button_kit(
                kit,
                touch,
                size,
                label,
                move || store.focused(at.index()),
                move || store.manage_pick(at.index()),
            )
        })
        .element_ref(&list)
        .estimated_item_size(move || size.whole(52.0))
        .h(move || size.px(count().clamp(1, 6) as f32 * 52.0)),
    )
}

fn keypad(
    store: ParentalStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: ui_kit::FocusScroll,
) -> View {
    let mut keypad = view()
        .gap(px(6.0))
        .child(ui_kit::title(size, move || store.masked_input()));
    for row in 0..4 {
        let mut cells = view().flex_row().gap(px(6.0));
        for column in 0..3 {
            let index = row * 3 + column;
            let text = match index {
                0..=8 => (index + 1).to_string(),
                9 => tr("Delete").into(),
                10 => "0".into(),
                _ => tr("Continue").into(),
            };
            cells = cells.child(
                ui_kit::button_kit(
                    kit,
                    touch,
                    size,
                    text,
                    move || store.focused(index),
                    move || store.activate(index),
                )
                .disabled(move || store.busy())
                .test_id(if index == 11 {
                    "parental-continue"
                } else {
                    "parental-key"
                })
                .flex_1(),
            );
        }
        keypad = keypad.child(scrolling.control(cells, move || {
            (row * 3..row * 3 + 3).any(|index| store.focused(index))
        }));
    }
    keypad.child(
        scrolling.control(
            ui_kit::button_kit(
                kit,
                touch,
                size,
                tr("Forgot PIN?"),
                move || store.focused(12),
                move || store.activate(12),
            )
            .disabled(move || store.busy()),
            move || store.focused(12),
        ),
    )
}

fn credentials(
    store: ParentalStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: ui_kit::FocusScroll,
) -> View {
    view()
        .gap(px(8.0))
        .child(ui_kit::body(size, move || format_status(store.status_fact())))
        .child(when(
            move || store.phase() == Some(Phase::RecoveryNotice),
            move || {
                view()
                    .gap(px(8.0))
                    .child(ui_kit::body(
                        size,
                        tr("Keep this recovery code private. A new code replaces the previous code."),
                    ))
                    .child(ui_kit::body(size, move || store.recovery_code()))
                    .child(scrolling.control(
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            tr("I saved the code"),
                            move || store.focused(0),
                            move || store.finish(),
                        ),
                        move || store.focused(0),
                    ))
            },
        ))
        .child(when(
            move || store.phase() == Some(Phase::Recovery),
            move || {
                let recovery = element_ref();
                let last_seen = std::cell::Cell::new(untracked(|| store.recovery_focus_request()));
                effect(move || {
                    let req = store.recovery_focus_request();
                    if req != last_seen.get() {
                        last_seen.set(req);
                        if req > 0 {
                            recovery.focus();
                        }
                    }
                });
                effect(move || {
                    if !store.focused(0) {
                        recovery.blur();
                    }
                });
                view()
                    .gap(px(8.0))
                    .child(scrolling.control(
                        view().child(
                            ui_kit::field(size, input())
                                .test_id("parental-recovery-input")
                                .element_ref(&recovery)
                                .masked(true)
                                .max_length(32)
                                .on_focus(move || store.set_recovery_focus())
                                .label(move || tr("Recovery code").to_owned())
                                .border(px(1.0))
                                .border_color(move || ui_kit::field_border_on(kit, store.focused(0)))
                                .disabled(move || store.busy())
                                .auto_correct(false)
                                .auto_capitalize(AutoCapitalize::None)
                                .placeholder(tr("Recovery code"))
                                .on_change(move |text: &str| store.set_recovery_text(text))
                                .on_submit(move |_: &str| store.submit_recovery_input()),
                        ),
                        move || store.focused(0),
                    ))
                    .child(scrolling.control(
                        ui_kit::button_kit(
                            kit,
                            touch,
                            size,
                            tr("Continue"),
                            move || store.focused(1),
                            move || store.submit(),
                        )
                        .disabled(move || store.busy()),
                        move || store.focused(1),
                    ))
            },
        ))
        .child(when(
            move || {
                store
                    .phase()
                    .is_some_and(|p| !matches!(p, Phase::Recovery | Phase::RecoveryNotice))
            },
            move || keypad(store, kit, touch, size, scrolling),
        ))
}

fn native_body(
    store: ParentalStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: ui_kit::FocusScroll,
) -> View {
    view()
        .flex_1()
        .child(when(
            move || store.managing(),
            move || manager(store, kit, touch, size),
        ))
        .child(when(
            move || !store.managing(),
            move || {
                scrolling
                    .view()
                    .test_id("parental-scroll")
                    .flex_1()
                    .child(credentials(store, kit, touch, size, scrolling))
            },
        ))
}

fn native_card_contents(
    store: ParentalStore,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
    scrolling: ui_kit::FocusScroll,
) -> View {
    view()
        .flex_1()
        .gap(px(8.0))
        .child(ui_kit::heading(size, move || {
            format_heading(store.heading())
        }))
        .child(native_body(store, kit, touch, size, scrolling))
        .child(
            ui_kit::button_kit(
                kit,
                touch,
                size,
                tr("Cancel"),
                move || store.cancel_focused(),
                move || store.close(),
            )
            .test_id("parental-cancel")
            .disabled(move || store.committing())
            .flex_shrink_0(),
        )
}

pub(crate) fn layer(
    store: ParentalStore,
    kit: Kit,
    touch: TouchHook,
    covered: impl Fn() -> bool + Copy + 'static,
) -> View {
    let size = Scale::new();
    view()
        .test_id("parental-layer")
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .bg(tint(0, 0xD8))
        .opacity(move || if store.is_open() { 1.0_f32 } else { 0.0 })
        .pointer_events(move || {
            if store.is_open() {
                PointerEvents::Auto
            } else {
                PointerEvents::None
            }
        })
        .accessibility_elements_hidden(move || !store.is_open())
        .child(when(
            move || store.is_open(),
            move || {
                let scrolling = ui_kit::FocusScroll::new();
                let current_phase = computed(move || store.phase());
                effect(move || {
                    current_phase.get();
                    scrolling.reset();
                });
                let card = view()
                    .test_id("parental-card")
                    .w(move || size.px(440.0))
                    .max_w(percentage(0.95))
                    .max_h(percentage(0.95))
                    .h(move || {
                        px((crate::kit::viewport::size().height.0 * 0.95)
                            .min(size.text_scaled(540.0)))
                    })
                    .p(move || size.px(16.0))
                    .gap(px(8.0))
                    .rounded(px(crate::theme::RADIUS_LARGE))
                    .bg(move || tint(kit.with_theme(|t| t.background.panel), 255));
                #[cfg(feature = "mixed-screens")]
                {
                    if let Some(slot) = use_context::<ParentalChromeSlot>() {
                        let is_covered = computed(covered);
                        card.child((slot.0)(
                            ParentalChromeModel::new(store, size, is_covered),
                            touch,
                            Box::new(move || {
                                native_body(store, kit, touch, size, scrolling).into_element()
                            }),
                            Box::new(move || {
                                native_card_contents(store, kit, touch, size, scrolling)
                            }),
                        ))
                    } else {
                        card.child(native_card_contents(store, kit, touch, size, scrolling))
                    }
                }
                #[cfg(not(feature = "mixed-screens"))]
                {
                    let _ = covered;
                    card.child(native_card_contents(store, kit, touch, size, scrolling))
                }
            },
        ))
}
