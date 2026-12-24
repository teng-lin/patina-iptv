//! Versioned wizard commands and the native-only field group. The group
//! receives a mount lease, never field values from the renderer.

use crate::kit::facts::TouchHook;
use crate::library_ui::wizard_view::model::{Model, WizardFrame, WizardProjection};
use nsh_core::prelude::*;

use super::session::{NativeView, Panel, Sessions, Stamp};

#[derive(JsObject)]
pub struct WizardCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl Panel for Model {
    type Projection = WizardProjection;
    type Frame = WizardFrame;

    fn paint(self, frame: &mut Self::Frame) {
        self.paint_focus(frame);
    }

    fn visible(self) -> bool {
        Model::visible(self)
    }

    fn project(self) -> Self::Projection {
        Model::project(self)
    }

    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        WizardFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..p.frame.clone()
        }
    }
}

impl NativeView for Model {
    fn native_visible(self) -> bool {
        self.offers_fields()
    }

    fn render_native(self, current: impl Fn() -> bool + 'static) -> AnyElement {
        self.render_fields(current)
    }
}

#[derive(Debug, Clone, PartialEq, Props)]
pub struct NativeWizardFieldsProps {
    pub surface: Prop<u32>,
    pub mount: Prop<u32>,
}

#[component]
pub fn NativeWizardFields(props: NativeWizardFieldsProps) -> impl IntoElement {
    dynamic(move || {
        let surface = props.surface.get() as usize;
        let mount = props.mount.get();
        untracked(|| Sessions::<Model>::render_native(surface, mount))
    })
}

pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) -> Memo<WizardFrame> {
    Sessions::bind(surface, model, Some(touch));
    Sessions::<Model>::frame(surface as u32)
}

fn dispatch(command: WizardCommand) -> bool {
    let WizardCommand {
        surface,
        mount,
        version,
        action,
    } = command;
    Sessions::<Model>::send(
        Stamp {
            surface,
            mount,
            version,
        },
        |p| p.resolve(action),
    )
}

#[module]
pub struct WizardPilot;

#[module]
impl WizardPilot {
    pub fn send(command: WizardCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}

#[cfg(test)]
mod tests {
    use nsh_core::element::{Runtime, signal};

    use super::{Model, Sessions, WizardCommand, WizardFrame, bind, dispatch};
    use crate::library_ui::wizard_view::model::test_support::WizardHarness;

    fn current_frame(surface: u32) -> WizardFrame {
        Sessions::<Model>::frame(surface).get_untracked()
    }

    #[test]
    fn form_lease_rejects_covered_commands_and_expires_on_source_picker() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let harness = WizardHarness::open_first_run();
        assert!(
            harness
                .model
                .apply(crate::library_ui::wizard_view::model::Action::Tap(
                    iptv_presentation::wizard::Target::AddPlaylist,
                ))
        );
        let screen = harness.screen().expect("form");
        let (touch, touches) = WizardHarness::touch_hook();
        let covered = harness.owner.run(|| {
            let covered = signal(false);
            bind(
                0,
                harness
                    .model
                    .with_step(screen, touch)
                    .with_cover(move || covered.get()),
                touch,
            );
            covered
        });
        let form = current_frame(0);
        assert_eq!(form.screen_id, "wizard-form");
        assert!(form.rows.is_empty());
        assert_eq!(form.actions[0].id, "wizard-submit");
        let back = |frame: &WizardFrame| {
            dispatch(WizardCommand {
                surface: frame.surface,
                mount: frame.mount,
                version: frame.version,
                action: frame.actions[1].action,
            })
        };
        covered.set(true);
        assert!(!back(&form));
        let blocked = current_frame(0);
        assert!(blocked.actions.iter().all(|a| a.disabled));
        assert!(!back(&blocked));
        covered.set(false);
        assert!(!back(&form));
        let fresh = current_frame(0);
        harness.open_source_type();
        assert!(!current_frame(0).open);
        assert!(!back(&fresh));
        assert_eq!(touches.get(), 0);
        harness.dispose();
    }

    #[test]
    fn covered_wizard_drops_old_commands_and_only_dispatches_after_uncover() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let harness = WizardHarness::open_first_run();
        let (touch, touches) = WizardHarness::touch_hook();
        let covered = harness.owner.run(|| {
            let hidden = signal(false);
            bind(0, harness.model.with_cover(move || hidden.get()), touch);
            hidden
        });
        let tap_add = |frame: &WizardFrame| {
            let action = frame
                .rows
                .iter()
                .find(|row| row.id == "wizard-welcome-add")
                .map_or(0, |row| row.action);
            dispatch(WizardCommand {
                surface: frame.surface,
                mount: frame.mount,
                version: frame.version,
                action,
            })
        };
        let before = current_frame(0);
        covered.set(true);
        assert!(!tap_add(&before));
        let under = current_frame(0);
        assert!(under.rows.iter().all(|row| row.disabled));
        assert!(under.actions.iter().all(|button| button.disabled));
        assert!(!tap_add(&under));
        covered.set(false);
        assert!(!tap_add(&before));
        assert_eq!(touches.get(), 0);
        let fresh = current_frame(0);
        assert!(fresh.rows.iter().all(|row| !row.disabled));
        assert!(tap_add(&fresh));
        assert!(harness.is_form());
        assert_eq!(touches.get(), 1);
        harness.dispose();
    }

    #[test]
    fn wizard_welcome_to_add_back_and_native_form_fallback() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let harness = WizardHarness::open_first_run();
        let (touch, touches) = WizardHarness::touch_hook();
        harness.owner.run(|| bind(0, harness.model, touch));

        // 1. Welcome screen projects Add Playlist + Sync + Restore.
        let welcome = current_frame(0);
        assert!(welcome.open);
        assert_eq!(welcome.screen_id, "wizard-welcome");
        let add_row = welcome
            .rows
            .iter()
            .find(|r| r.id == "wizard-welcome-add")
            .expect("welcome exposes Add a playlist");

        // 2. Tap Add a playlist -> transitions to native Form (URL/credentials/IME
        //    stay host-owned, so TSX projection closes cleanly).
        assert!(dispatch(WizardCommand {
            surface: welcome.surface,
            mount: welcome.mount,
            version: welcome.version,
            action: add_row.action,
        }));
        assert!(harness.is_form());
        assert!(harness.form_kind().is_some());
        assert!(
            !current_frame(0).open,
            "unsupported Form screen must close TSX projection for native fallback"
        );
        // Stale Welcome command must be rejected while native Form is active.
        assert!(!dispatch(WizardCommand {
            surface: welcome.surface,
            mount: welcome.mount,
            version: welcome.version,
            action: add_row.action,
        }));

        // 3. Open Source type picker from Form -> TSX ChooseType projection activates.
        harness.open_source_type();
        let picker = current_frame(0);
        assert!(picker.open);
        assert_eq!(picker.screen_id, "wizard-source-picker");
        assert!(picker.version > welcome.version);
        assert!(!picker.rows.is_empty());
        let back_action = picker
            .actions
            .iter()
            .find(|a| a.id == "wizard-source-back")
            .expect("source picker exposes Back")
            .action;

        // 4. Tap Back on source picker -> returns to native Form, then Back to Welcome.
        assert!(dispatch(WizardCommand {
            surface: picker.surface,
            mount: picker.mount,
            version: picker.version,
            action: back_action,
        }));
        assert!(harness.is_form());
        assert!(!current_frame(0).open);
        assert!(harness.back());
        let back_to_welcome = current_frame(0);
        assert!(back_to_welcome.open);
        assert_eq!(back_to_welcome.screen_id, "wizard-welcome");
        assert_eq!(touches.get(), 2);

        harness.dispose();
    }

    #[test]
    fn wizard_add_cancellation_and_stale_mount_isolation() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let first = WizardHarness::open_add_picker();
        let (touch_first, touches_first) = WizardHarness::touch_hook();
        first.owner.run(|| bind(0, first.model, touch_first));
        let old_frame = current_frame(0);
        assert_eq!(old_frame.screen_id, "wizard-source-picker");

        // Replace with a fresh Add Playlist picker session and dispose the old owner.
        let replacement = WizardHarness::open_add_picker();
        let (touch_second, touches_second) = WizardHarness::touch_hook();
        replacement
            .owner
            .run(|| bind(0, replacement.model, touch_second));
        first.dispose();

        let new_frame = current_frame(0);
        assert_ne!(new_frame.mount, old_frame.mount);

        // Stale mount and wrong surface commands cannot affect the replacement.
        assert!(!dispatch(WizardCommand {
            surface: 0,
            mount: old_frame.mount,
            version: old_frame.version,
            action: old_frame.actions[0].action,
        }));
        assert!(!dispatch(WizardCommand {
            surface: 1,
            mount: new_frame.mount,
            version: new_frame.version,
            action: new_frame.actions[0].action,
        }));
        assert!(replacement.is_open());
        assert_eq!(current_frame(0).screen_id, "wizard-source-picker");
        assert_eq!(touches_first.get(), 0);
        assert_eq!(touches_second.get(), 0);

        // Replacement's own Back returns to Form, and Back again cancels Add Playlist.
        assert!(dispatch(WizardCommand {
            surface: 0,
            mount: new_frame.mount,
            version: new_frame.version,
            action: new_frame.actions[0].action,
        }));
        assert!(replacement.is_form());
        assert!(replacement.back());
        assert!(!replacement.is_open());
        assert!(replacement.screen().is_none());
        assert_eq!(touches_second.get(), 1);

        replacement.dispose();
    }

    #[test]
    fn keyboard_to_pointer_input_switch_retains_panel_paint_without_retiring_press() {
        use crate::kit::facts::{InputFacts, Kit, ThemeFacts};

        let rt = Runtime::default();
        let _entered = rt.enter();

        let harness = WizardHarness::open_first_run();
        let (touch, touches) = WizardHarness::touch_hook();
        let (input, covered) = harness.owner.run(|| {
            let input = signal(crate::Input::Keys);
            let covered = signal(false);
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(input),
            );
            bind(
                0,
                harness
                    .model
                    .with_kit(kit)
                    .with_cover(move || covered.get()),
                touch,
            );
            (input, covered)
        });

        let keys_frame = current_frame(0);
        assert!(keys_frame.open);
        assert!(keys_frame.rows.iter().any(|r| r.focused));
        let add_action = keys_frame
            .rows
            .iter()
            .find(|r| r.id == "wizard-welcome-add")
            .expect("wizard-welcome-add")
            .action;

        // Switching keyboard -> pointer input repaints focus via Panel::paint
        // without bumping frame.version or retiring a valid press.
        input.set(crate::Input::Pointer);
        let pointer_frame = current_frame(0);
        assert!(pointer_frame.rows.iter().all(|r| !r.focused));
        assert!(pointer_frame.actions.iter().all(|a| !a.focused));
        assert_eq!(
            pointer_frame.version, keys_frame.version,
            "keyboard-to-pointer focus paint change must not bump WizardFrame.version"
        );

        // Cover still retires commands even when input mode changed.
        covered.set(true);
        assert!(
            !dispatch(WizardCommand {
                surface: keys_frame.surface,
                mount: keys_frame.mount,
                version: keys_frame.version,
                action: add_action,
            }),
            "covered Wizard must still reject pre-cover stamp"
        );
        covered.set(false);
        assert!(
            !dispatch(WizardCommand {
                surface: keys_frame.surface,
                mount: keys_frame.mount,
                version: keys_frame.version,
                action: add_action,
            }),
            "pre-cover stamp must stay retired after uncover"
        );
        assert_eq!(touches.get(), 0);

        // Fresh post-uncover keyboard -> pointer transition keeps stamp valid and dispatches.
        input.set(crate::Input::Keys);
        let fresh_keys = current_frame(0);
        assert!(fresh_keys.rows.iter().any(|r| r.focused));
        let fresh_add = fresh_keys
            .rows
            .iter()
            .find(|r| r.id == "wizard-welcome-add")
            .expect("wizard-welcome-add")
            .action;
        input.set(crate::Input::Pointer);
        let fresh_pointer = current_frame(0);
        assert!(fresh_pointer.rows.iter().all(|r| !r.focused));
        assert_eq!(fresh_pointer.version, fresh_keys.version);

        assert!(
            dispatch(WizardCommand {
                surface: fresh_keys.surface,
                mount: fresh_keys.mount,
                version: fresh_keys.version,
                action: fresh_add,
            }),
            "valid press across keyboard-to-pointer switch must not be dropped"
        );
        assert!(harness.is_form());
        assert_eq!(touches.get(), 1);

        harness.dispose();
    }
}
