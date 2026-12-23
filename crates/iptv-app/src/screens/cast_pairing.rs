//! Pure view for receiver pairing, forget-pairing, and Linux firewall prompts.
//!
//! Renders [`CastStore`] state and dispatches [`PairingAction`]s; no `Ui`, no
//! `WindowSet`, and no direct runtime/settings access.

use iptv_core::cast::Error;
use iptv_presentation::cast::{FirewallHelp, Prompt};
use nsh_core::prelude::*;

use crate::kit::facts::{Kit, TouchHook};
#[cfg(feature = "mixed-screens")]
use crate::kit::fonts::LIST_ITEM;
use crate::kit::fonts::{LIST_SECONDARY, TITLE};
use crate::kit::i18n::{tr, trf};
use crate::kit::presentation::{DisplayRow, paint};
use crate::kit::scale::Scale;
use crate::kit::ui_kit;
use crate::kit::ui_kit::entry::{frame_kit, sheet_buttons_kit, sheet_field_kit};
use crate::stores::cast::{
    CastStore, FirewallKind, PairingAction, firewall_commands_for, firewall_source,
};

const SUBNET_PLACEHOLDER: &str = "LAN_SUBNET";

/// Non-sensitive visual chrome projected for the AirPlay PIN prompt.
/// Never carries PIN characters, credentials, or endpoint identities.
/// Private `ticket` and `covered` stay in Rust to fence stale or covered commands.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PinChrome {
    pub(crate) ticket: Option<u64>,
    pub(crate) covered: bool,
    pub(crate) title: &'static str,
    pub(crate) body: &'static str,
    pub(crate) cancel_label: &'static str,
    pub(crate) submit_label: &'static str,
    pub(crate) scale: f32,
    pub(crate) title_text_size: f32,
    pub(crate) body_text_size: f32,
    pub(crate) button_text_size: f32,
}

/// Non-sensitive actions the TSX PIN chrome may request from Rust.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PinControl {
    Cancel,
    Submit,
}

/// Narrow projection model for the AirPlay PIN prompt's non-sensitive chrome.
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct PinChromeModel {
    store: CastStore,
    scale: Scale,
    covered: Memo<bool>,
}

#[cfg(feature = "mixed-screens")]
impl PinChromeModel {
    pub(crate) fn new(store: CastStore, scale: Scale, covered: Memo<bool>) -> Self {
        Self {
            store,
            scale,
            covered,
        }
    }

    pub(crate) fn visible(self) -> bool {
        matches!(self.store.prompt().0, Some(Prompt::Pin))
    }

    pub(crate) fn project(self) -> Option<PinChrome> {
        let (prompt, ticket) = self.store.prompt();
        if !matches!(prompt, Some(Prompt::Pin)) {
            return None;
        }
        Some(PinChrome {
            ticket,
            covered: self.covered.get(),
            title: tr("Pair with AirPlay"),
            body: tr("Approve pairing on the receiver and enter the four-digit code it shows."),
            cancel_label: tr("Cancel"),
            submit_label: tr("Done"),
            scale: self.scale.get(),
            title_text_size: self.scale.text_scaled(TITLE),
            body_text_size: self.scale.text_scaled(LIST_SECONDARY),
            button_text_size: self.scale.text_scaled(LIST_ITEM),
        })
    }

    pub(crate) fn dispatch(self, control: PinControl, expected_ticket: Option<u64>) -> bool {
        let (prompt, ticket) = untracked(|| self.store.prompt());
        if self.covered.get_untracked()
            || !matches!(prompt, Some(Prompt::Pin))
            || ticket != expected_ticket
        {
            return false;
        }
        match control {
            PinControl::Cancel => self.store.pairing_action(PairingAction::Close),
            PinControl::Submit => self.store.pairing_action(PairingAction::Submit),
        }
        true
    }
}

/// Optional lab renderer installed by the composition root.
#[cfg(feature = "mixed-screens")]
type RenderSlot = Box<dyn Fn() -> AnyElement>;
#[cfg(feature = "mixed-screens")]
type FallbackSlot = Box<dyn FnOnce() -> View>;
#[cfg(feature = "mixed-screens")]
#[derive(Clone, Copy)]
pub(crate) struct CastPairingSlot(
    pub(crate) fn(PinChromeModel, TouchHook, RenderSlot, FallbackSlot) -> AnyElement,
);

/// What the commands cannot say: a missing firewall CLI, an undetected subnet, IPv6.
fn firewall_notes(help: &FirewallHelp, firewall: FirewallKind) -> String {
    let source = firewall_source(help);
    let mut notes = Vec::new();
    if matches!(firewall, FirewallKind::Unknown) {
        let port = |port: Option<u16>| port.map_or_else(|| "-".to_owned(), |p| p.to_string());
        notes.push(trf(
            "No ufw or firewalld was found. In your firewall, allow TCP {tcp} and UDP {udp} from {source}.",
            &[
                ("tcp", port(help.tcp_port).as_str().into()),
                ("udp", port(help.udp_port).as_str().into()),
                ("source", source.into()),
            ],
        ));
    }
    if source == SUBNET_PLACEHOLDER {
        notes.push(tr("Replace LAN_SUBNET with your network, such as 192.168.1.0/24.").to_owned());
    }
    if help.peer_ip.is_none() {
        notes.push(
            tr("These rules cover IPv4. If your TV connects over IPv6, also allow its IPv6 address.")
                .to_owned(),
        );
    }
    notes.join("\n")
}

pub(crate) fn layer(
    store: CastStore,
    kit: Kit,
    touch: TouchHook,
    hidden: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    when(
        move || store.prompt().0.is_some(),
        move || {
            let scale = Scale::new();
            let (outer, card) = frame_kit(kit, scale);
            outer.accessibility_elements_hidden(hidden).child(
                card.child(
                    when(
                        move || matches!(store.prompt().0, Some(Prompt::Forget { .. })),
                        move || forget_card(store, kit, touch, scale),
                    )
                    .otherwise(move || {
                        when(
                            move || matches!(store.prompt().0, Some(Prompt::Firewall { .. })),
                            move || firewall_card(store, kit, touch, scale),
                        )
                        .otherwise(move || pin_card(store, kit, touch, scale, hidden))
                    }),
                ),
            )
        },
    )
}

fn firewall_card(store: CastStore, kit: Kit, touch: TouchHook, scale: Scale) -> View {
    let wants_copy = move || {
        matches!(
            store.prompt().0,
            Some(Prompt::Firewall {
                copy_selected: true
            })
        )
    };
    let firewall = computed(move || store.firewall_help());
    let help = move || firewall.get().map(|(help, _)| help);
    let continues = move || help().is_some_and(|h| h.then.is_some());
    let finish = move || store.pairing_action(PairingAction::FinishFirewall);
    view()
        .gap(move || scale.px(14.0))
        .child(ui_kit::title(scale, move || {
            if help().is_some_and(|h| h.peer_ip.is_some()) {
                tr("Blocked by this computer's firewall")
            } else {
                tr("Allow AirPlay in this computer's firewall")
            }
        }))
        .child(ui_kit::body(scale, move || match help() {
            Some(FirewallHelp {
                peer_ip: Some(ip), ..
            }) => trf(
                "Your TV or AirPlay device ({ip}) could not reach this computer. Run this in a terminal to allow it:",
                &[("ip", ip.as_str().into())],
            ),
            _ => tr(
                "Your TV or AirPlay device connects back to this computer. Run this in a terminal to allow it (or replace the subnet with one device's IP):",
            )
            .to_owned(),
        }))
        .child(
            view()
                .p(move || scale.px(12.0))
                .rounded(px(crate::theme::RADIUS))
                .bg(crate::tint(0x000000, 0x60))
                .child(ui_kit::caption(scale, move || {
                    firewall.get().map_or_else(String::new, |(help, kind)| {
                        firewall_commands_for(&help, kind)
                    })
                })),
        )
        .child(ui_kit::caption(scale, move || {
            firewall.get().map_or_else(String::new, |(help, kind)| firewall_notes(&help, kind))
        }))
        .child(
            view()
                .flex_row()
                .gap(move || scale.px(12.0))
                .justify_end()
                .child(ui_kit::button_kit(
                    kit,
                    touch,
                    scale,
                    tr("Copy command"),
                    wants_copy,
                    move || store.pairing_action(PairingAction::CopyFirewall),
                ))
                .child(when(continues, move || {
                    ui_kit::button_kit(kit, touch, scale, tr("Cancel"), || false, move || {
                        store.pairing_action(PairingAction::Close)
                    })
                }))
                .child(
                    when(continues, move || {
                        ui_kit::button_kit(
                            kit,
                            touch,
                            scale,
                            tr("Continue"),
                            move || !wants_copy(),
                            finish,
                        )
                    })
                    .otherwise(move || {
                        ui_kit::button_kit(
                            kit,
                            touch,
                            scale,
                            tr("Done"),
                            move || !wants_copy(),
                            finish,
                        )
                    }),
                ),
        )
}

// Only fixed localized instructions belong here. Keep receiver warnings,
// commands, pairing state and the input itself in the native dialog.
fn pairing_label(scale: Scale, role: &'static str, title: &'static str, heading: bool) -> View {
    let native = move || {
        if heading {
            ui_kit::title(scale, title)
        } else {
            ui_kit::body(scale, title)
        }
    };
    view()
        .role(AccessibilityRole::Text)
        .label(title)
        // Reserve the native line breaks, including at larger text scales.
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
                        title: title.to_owned(),
                        font_size: scale
                            .text_px(if heading { TITLE } else { LIST_SECONDARY })
                            .0,
                        ..Default::default()
                    },
                    native,
                )),
        )
}

fn forget_card(store: CastStore, kit: Kit, touch: TouchHook, scale: Scale) -> View {
    let wants_forget = move || {
        matches!(
            store.prompt().0,
            Some(Prompt::Forget { selected: true, .. })
        )
    };
    view()
        .gap(move || scale.px(14.0))
        .child(ui_kit::title(scale, move || {
            let storage = matches!(
                store.prompt().0,
                Some(Prompt::Forget {
                    reason: Error::PairingInvalid,
                    ..
                })
            );
            if storage {
                tr("The saved AirPlay pairing is invalid.")
            } else {
                tr("The AirPlay receiver identity changed.")
            }
        }))
        .child(pairing_label(
            scale,
            "cast-forget-help",
            tr("Forget this pairing to choose the receiver again."),
            false,
        ))
        .child(
            view()
                .flex_row()
                .gap(move || scale.px(12.0))
                .justify_end()
                .child(ui_kit::button_kit(
                    kit,
                    touch,
                    scale,
                    tr("Cancel"),
                    move || !wants_forget(),
                    move || store.pairing_action(PairingAction::Close),
                ))
                .child(
                    ui_kit::button_kit(
                        kit,
                        touch,
                        scale,
                        tr("Forget pairing"),
                        wants_forget,
                        move || store.pairing_action(PairingAction::Forget),
                    )
                    .disabled(move || store.is_busy()),
                ),
        )
}

fn pin_input(store: CastStore, kit: Kit, scale: Scale) -> Input {
    sheet_field_kit(kit, scale)
        .test_id("cast-pairing-pin")
        .label(|| tr("AirPlay PIN"))
        .placeholder(tr("AirPlay PIN"))
        .auto_focus(true)
        .masked(true)
        .keyboard_type(KeyboardType::Number)
        .max_length(4)
        .auto_correct(false)
        .on_change(move |text: &str| store.pairing_action(PairingAction::SetPin(text.to_owned())))
        .on_submit(move |_: &str| store.pairing_action(PairingAction::Submit))
}

fn native_pin_card(store: CastStore, kit: Kit, touch: TouchHook, scale: Scale) -> View {
    view()
        .gap(move || scale.px(14.0))
        .child(pairing_label(
            scale,
            "cast-pairing-title",
            tr("Pair with AirPlay"),
            true,
        ))
        .child(pairing_label(
            scale,
            "cast-pairing-help",
            tr("Approve pairing on the receiver and enter the four-digit code it shows."),
            false,
        ))
        .child(pin_input(store, kit, scale))
        .child(sheet_buttons_kit(
            kit,
            touch,
            scale,
            move || store.pairing_action(PairingAction::Close),
            move || store.pairing_action(PairingAction::Submit),
        ))
}

fn pin_card(
    store: CastStore,
    kit: Kit,
    touch: TouchHook,
    scale: Scale,
    hidden: impl Fn() -> bool + Copy + 'static,
) -> AnyElement {
    #[cfg(feature = "mixed-screens")]
    if let Some(slot) = use_context::<CastPairingSlot>() {
        let covered = computed(hidden);
        return (slot.0)(
            PinChromeModel::new(store, scale, covered),
            touch,
            Box::new(move || pin_input(store, kit, scale).into_element()),
            Box::new(move || native_pin_card(store, kit, touch, scale)),
        );
    }
    #[cfg(not(feature = "mixed-screens"))]
    let _ = hidden;
    native_pin_card(store, kit, touch, scale).into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firewall_notes_cover_unknown_firewall_and_undetected_subnet() {
        let setup = FirewallHelp {
            peer_ip: None,
            tcp_port: Some(49152),
            udp_port: Some(49153),
            subnet: Some("192.0.2.0/24".into()),
            copy_selected: true,
            then: None,
        };
        assert!(firewall_notes(&setup, FirewallKind::Unknown).contains("TCP 49152 and UDP 49153"));
        let undetected = FirewallHelp {
            subnet: None,
            ..setup
        };
        assert!(firewall_notes(&undetected, FirewallKind::Ufw).contains("Replace LAN_SUBNET"));
    }
}
