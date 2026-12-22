//! Versioned transport for the organization chrome; the store owns its actions.
use super::session::{InputSource, Panel, Sessions, Stamp};
use crate::kit::facts::TouchHook;
use crate::library_ui::organization_view::mixed::{Model, OrganizationFrame, Projection};
use nsh_core::prelude::*;

struct NameCommitRequests([Signal<u32>; crate::playback::player::SURFACES]);
impl Default for NameCommitRequests {
    fn default() -> Self {
        Self(std::array::from_fn(|_| signal(0)))
    }
}

fn commit_request(surface: usize) -> Option<Signal<u32>> {
    global::<NameCommitRequests>().with_untracked(|requests| requests.0.get(surface).copied())
}

pub(crate) fn forward_name_ok(surface: usize) -> bool {
    if Sessions::<Model>::inspect(surface, |p| p.frame.modal == "name") != Some(true) {
        return false;
    }
    if let Some(request) = commit_request(surface) {
        request.update(|n| *n = n.wrapping_add(1));
    }
    true
}

impl Panel for Model {
    type Projection = Projection;
    type Frame = OrganizationFrame;
    fn visible(self) -> bool {
        Model::visible(self)
    }
    fn project(self) -> Projection {
        Model::project(self)
    }
    fn paint(self, frame: &mut OrganizationFrame) {
        self.paint_focus(frame);
    }
    fn frame(p: &Projection, stamp: Stamp) -> OrganizationFrame {
        OrganizationFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            commit_request: commit_request(stamp.surface as usize).map_or(0, |s| s.get()),
            ..p.frame.clone()
        }
    }
}

pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) {
    Sessions::bind(surface, model, Some(touch));
}

#[derive(JsObject)]
pub struct OrganizationCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
    pub input: String,
    pub edited: bool,
}
impl OrganizationCommand {
    fn dispatch(self, source: InputSource) {
        Sessions::<Model>::dispatch(
            Stamp {
                surface: self.surface,
                mount: self.mount,
                version: self.version,
            },
            source,
            |p| p.resolve(self.action, self.input, self.edited),
        );
    }
}

#[module]
pub struct OrganizationPilot;
#[module]
impl OrganizationPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<OrganizationFrame> {
        Sessions::<Model>::frame(surface)
    }
    pub fn send(command: OrganizationCommand, _cx: &mut ModuleCx) {
        command.dispatch(InputSource::Press);
    }
    pub fn submit(command: OrganizationCommand, _cx: &mut ModuleCx) {
        command.dispatch(InputSource::Submit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::fakes::organization::{FakeOrganizationState, fixture};
    use crate::stores::organization::OrganizationStore;
    use iptv_library::{OrganizationScope as Kind, SourceId};
    use iptv_presentation::organization::Mode;
    use std::rc::Rc;

    fn setup() -> (
        Owner,
        OrganizationStore,
        Rc<FakeOrganizationState>,
        Signal<bool>,
    ) {
        let state = Rc::new(FakeOrganizationState::default());
        state.duplicate_names.set(true);
        let (owner, (store, covered)) = nsh_core::element::create_root(|| {
            let store = fixture(Rc::clone(&state));
            let covered = signal(false);
            bind(
                0,
                Model::test(store, computed(move || covered.get())),
                TouchHook::new(|| {}),
            );
            (store, covered)
        });
        (owner, store, state, covered)
    }

    fn frame() -> OrganizationFrame {
        Sessions::<Model>::frame(0).get_untracked()
    }
    fn press(frame: &OrganizationFrame, action: u32) {
        OrganizationCommand {
            surface: frame.surface,
            mount: frame.mount,
            version: frame.version,
            action,
            input: String::new(),
            edited: false,
        }
        .dispatch(InputSource::Press);
    }
    fn choice(frame: &OrganizationFrame, label: &str) -> u32 {
        frame
            .choices
            .iter()
            .find(|c| c.label == label)
            .expect("projected choice")
            .action
    }

    #[test]
    fn duplicate_name_target_replacement_rejects_old_action_and_back() {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let (owner, store, state, cover) = setup();
        store.open(SourceId(1), Kind::Channels, Some("ch-1".into()));
        store.activate_row("ch-1".into());
        let first = frame();
        assert_eq!(first.modal, "actions");
        store.activate_row("ch-2".into());
        let second = frame();
        assert_eq!(first.modal_title, second.modal_title);
        assert_eq!(first.choices, second.choices);
        assert!(second.version > first.version);
        state.calls.borrow_mut().clear();
        press(&first, choice(&first, "Hide channel"));
        assert!(state.calls.borrow().is_empty());
        cover.set(true);
        assert_eq!(frame(), OrganizationFrame::default());
        press(&second, second.dismiss);
        assert!(store.is_open());
        cover.set(false);
        let fresh = frame();
        assert!(fresh.version > second.version);
        press(&fresh, choice(&fresh, "Hide channel"));
        assert!(state.calls.borrow().iter().any(|c| c == "edit(1, ch-2)"));
        assert_eq!(frame().modal, "");
        owner.dispose();
    }

    #[test]
    fn replaced_owner_cannot_submit_its_name_to_the_new_editor() {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let (old_owner, old_store, old_state, _) = setup();
        old_store.rename_group(SourceId(1), "old-incarnation".into(), "ch-1".into());
        let old = frame();
        let (new_owner, new_store, new_state, _) = setup();
        new_store.rename_group(SourceId(1), "new-incarnation".into(), "ch-2".into());
        let fresh = frame();
        assert_eq!(old.initial, fresh.initial);
        assert_ne!(old.mount, fresh.mount);

        let submit = |frame: &OrganizationFrame, input: &str| {
            OrganizationCommand {
                surface: frame.surface,
                mount: frame.mount,
                version: frame.version,
                action: frame.name_save.as_ref().expect("name save action").action,
                input: input.to_owned(),
                edited: true,
            }
            .dispatch(InputSource::Submit);
        };
        old_state.calls.borrow_mut().clear();
        new_state.calls.borrow_mut().clear();
        submit(&old, "Old draft");
        assert!(old_state.calls.borrow().is_empty());
        assert!(new_state.calls.borrow().is_empty());
        assert_eq!(frame(), fresh);
        old_owner.dispose();
        assert_eq!(frame(), fresh);
        submit(&fresh, "New draft");
        assert!(
            new_state
                .calls
                .borrow()
                .iter()
                .any(|call| call == "rename(1, ch-2, New draft)")
        );
        new_owner.dispose();
    }

    #[test]
    fn bulk_confirmation_and_reorder_draft_fence_old_commands() {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let (owner, store, state, _) = setup();
        store.open_mode(
            SourceId(1),
            Kind::Channels,
            Some("ch-1".into()),
            Mode::Visibility,
        );
        let opened = frame();
        let hide = opened
            .controls
            .iter()
            .find(|c| c.label == "Hide all")
            .unwrap()
            .action;
        press(&opened, hide);
        let confirm = frame();
        assert_eq!(confirm.modal, "bulk");
        state.calls.borrow_mut().clear();
        press(&confirm, choice(&confirm, "Cancel"));
        press(&confirm, choice(&confirm, "Confirm"));
        assert!(state.calls.borrow().is_empty());
        assert_eq!(frame().modal, "");
        store.back();
        store.open_mode(
            SourceId(1),
            Kind::Channels,
            Some("ch-1".into()),
            Mode::Reorder,
        );
        let before = frame();
        assert_eq!(before.placement, "screen");
        let (id, _) = store.drag_start(0).expect("loaded order");
        store.drag_move(&id, 1);
        store.drag_finish(&id, 0, false);
        let after = frame();
        assert!(after.version > before.version);
        state.calls.borrow_mut().clear();
        let done = before
            .controls
            .iter()
            .find(|c| c.label == "Done")
            .unwrap()
            .action;
        press(&before, done);
        assert!(state.calls.borrow().is_empty());
        store.back();
        let leave = frame();
        assert_eq!(leave.modal, "order");
        press(&leave, choice(&leave, "Keep editing"));
        press(&leave, choice(&leave, "Save order"));
        assert!(state.calls.borrow().is_empty());
        let fresh = frame();
        press(
            &fresh,
            fresh
                .controls
                .iter()
                .find(|c| c.label == "Done")
                .unwrap()
                .action,
        );
        assert!(state.calls.borrow().iter().any(|c| c == "save_order(1, 2)"));
        owner.dispose();
    }
}
