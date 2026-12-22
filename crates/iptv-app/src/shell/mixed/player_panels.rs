//! NSH transport for a window's mounted player Info action panel.

use crate::kit::facts::TouchHook;
use crate::playback::player_panels::pilot::{Model, PlayerPanelFrame, Projection};
use nsh_core::prelude::*;

use super::session::{Panel, Sessions, Stamp};

#[derive(JsObject)]
pub struct PlayerPanelCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl Panel for Model {
    type Projection = Projection;
    type Frame = PlayerPanelFrame;

    fn paint(self, frame: &mut Self::Frame) {
        self.paint_focus(frame);
    }

    fn visible(self) -> bool {
        Model::visible(self)
    }

    fn project(self) -> Projection {
        Model::project(self)
    }

    fn frame(projection: &Projection, stamp: Stamp) -> PlayerPanelFrame {
        PlayerPanelFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..projection.frame.clone()
        }
    }
}

pub(crate) fn actions(surface: usize, model: Model, touch: TouchHook) -> AnyElement {
    let native = move || model.native(touch);
    let Some(slot) = super::player_panel_slot(surface) else {
        return native();
    };
    when(
        move || slot.get().is_some(),
        move || {
            // The visible info card owns this bind, including its cleanup.
            Sessions::bind(surface, model, Some(touch));
            model.row().child(slot.place(|host| host))
        },
    )
    .otherwise(native)
    .into_element()
}

#[module]
pub struct PlayerPanelsPilot;

#[module]
impl PlayerPanelsPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<PlayerPanelFrame> {
        Sessions::<Model>::frame(surface)
    }

    pub fn send(command: PlayerPanelCommand, _cx: &mut ModuleCx) -> bool {
        let stamp = Stamp {
            surface: command.surface,
            mount: command.mount,
            version: command.version,
        };
        Sessions::<Model>::send(stamp, |projection| projection.resolve(command.action))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::facts::{Kit, SettingsFacts, ThemeFacts};
    use crate::stores::chrome::{ChromeCommand, ChromeHooks, ChromeStore};
    use crate::stores::fakes::panels::{FakePanelsPort, FakePanelsState, hooks};
    use crate::stores::panels::{PanelCommand, PanelsHooks, PanelsStore};
    use iptv_presentation::capabilities::{MultiviewOffer, Reason};
    use iptv_presentation::panels::{CONTROLS, Control, QUICK_ACTIONS, QuickAction};
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn queued_press_survives_pointer_repaint_but_rejects_retune_and_cover() {
        #[component]
        fn Probe() -> impl IntoElement {
            let presses = Rc::new(Cell::new(0));
            let log = Rc::clone(&presses);
            let last_action = Rc::new(Cell::new(None));
            let last = Rc::clone(&last_action);
            let available = signal(true);
            let chrome = ChromeStore::new(SettingsFacts::new(signal(0)), ChromeHooks::default());
            chrome.apply(ChromeCommand::SetInput(crate::Input::Keys));
            let panels = PanelsStore::new(
                FakePanelsPort {
                    state: Rc::new(FakePanelsState::default()),
                },
                PanelsHooks {
                    keys_shown: Rc::new(move || chrome.keys_shown()),
                    press_quick: Rc::new(move |action| {
                        last.set(Some(action));
                        log.set(log.get() + 1);
                    }),
                    multiview_available: Rc::new(move || available.get()),
                    multiview_offer: Rc::new(move || {
                        if available.get() {
                            MultiviewOffer::Tiles(2)
                        } else {
                            MultiviewOffer::Disabled(Reason::ConnectionLimit)
                        }
                    }),
                    ..hooks()
                },
            );
            panels.command(PanelCommand::ShowCard);
            panels.command(PanelCommand::FocusQuick(0));
            let player = signal(Some((1, 10)));
            let covered = signal(false);
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                chrome.input_facts(),
            );
            let model = Model::mount(panels, kit, computed(move || player.get()), move || {
                covered.get()
            });
            Sessions::bind(0, model, None);
            let frame = PlayerPanelsPilot::frame(0, &mut ModuleCx::default());
            let keyboard = frame.get_untracked();
            let first = keyboard
                .actions
                .iter()
                .find(|action| action.focused)
                .unwrap();
            let send_action = |old: &PlayerPanelFrame, action| {
                PlayerPanelsPilot::send(
                    PlayerPanelCommand {
                        surface: old.surface,
                        mount: old.mount,
                        version: old.version,
                        action,
                    },
                    &mut ModuleCx::default(),
                )
            };

            let send = |old: &PlayerPanelFrame| send_action(old, first.action);

            chrome.apply(ChromeCommand::PointerInput);
            let pointer = frame.get_untracked();
            assert!(pointer.actions.iter().all(|action| !action.focused));
            assert!(
                send(&keyboard),
                "pointer repaint dropped the queued Info action"
            );
            assert_eq!(presses.get(), 1);
            assert_eq!(
                (pointer.mount, pointer.version),
                (keyboard.mount, keyboard.version)
            );

            player.set(Some((2, 11)));
            let retuned = frame.get_untracked();
            assert_eq!(retuned.actions, pointer.actions);
            assert!(!send(&pointer), "retune accepted a queued Info action");
            assert!(send(&retuned));
            assert_eq!(presses.get(), 2);

            covered.set(true);
            assert!(
                !send(&retuned),
                "covered card accepted a queued Info action"
            );
            covered.set(false);
            let uncovered = frame.get_untracked();
            assert!(!send(&retuned), "uncovered card revived its retired stamp");
            assert!(send(&uncovered));
            assert_eq!(presses.get(), 3);

            let multiview = QUICK_ACTIONS
                .iter()
                .position(|action| *action == QuickAction::Multiview)
                .unwrap();
            panels.command(PanelCommand::FocusQuick(multiview));
            let previously_enabled = frame.get_untracked();
            available.set(false);
            let dimmed = frame.get_untracked();
            let action = dimmed
                .actions
                .iter()
                .find(|a| a.action == multiview as u32)
                .unwrap();
            assert!(action.disabled);
            assert_eq!(
                action.description.as_deref(),
                Some("Your provider allows one stream at a time")
            );
            assert!(!send_action(&previously_enabled, action.action));
            assert_eq!(presses.get(), 3);
            assert!(
                send_action(&dimmed, action.action),
                "denial intent must reach the live hook"
            );
            assert_eq!(last_action.get(), Some(QuickAction::Multiview));
            assert_eq!(presses.get(), 4);

            available.set(true);
            let enabled = frame.get_untracked();
            assert!(
                !enabled
                    .actions
                    .iter()
                    .find(|a| a.action == action.action)
                    .unwrap()
                    .disabled
            );
            assert!(
                !send_action(&dimmed, action.action),
                "stale availability stamp"
            );
            assert_eq!(presses.get(), 4);
            assert!(send_action(&enabled, action.action));
            assert_eq!(last_action.get(), Some(QuickAction::Multiview));
            assert_eq!(presses.get(), 5);

            let offered: Vec<_> = CONTROLS
                .into_iter()
                .filter(|control| *control != Control::Multiview)
                .collect();
            panels.offer_controls(&offered);
            let omitted = frame.get_untracked();
            assert!(!omitted.actions.iter().any(|a| a.action == action.action));
            assert!(!send_action(&omitted, action.action));
            assert_eq!(presses.get(), 5);

            view().child(text("checked panel commands"))
        }

        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<Probe>()),
        )
        .unwrap();
        app.wait_for("text:checked panel commands").unwrap();
    }
}
