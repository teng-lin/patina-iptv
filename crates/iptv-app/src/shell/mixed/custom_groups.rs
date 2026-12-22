//! Per-window transport for mounted Custom Groups chrome.
use super::session::{Panel, Sessions, Stamp};
use crate::kit::facts::TouchHook;
pub(crate) use crate::library_ui::custom_groups::CustomGroupsFrame as Frame;
use crate::library_ui::custom_groups::{
    CustomGroupsFrame, Model, OrdinaryAction, OrdinaryControls,
};
use nsh_core::prelude::*;

#[derive(JsObject)]
pub struct CustomGroupsCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl Panel for Model {
    type Projection = CustomGroupsFrame;
    type Frame = (u32, CustomGroupsFrame);

    fn visible(self) -> bool {
        true
    }

    fn project(self) -> Self::Projection {
        self.visual()
    }

    fn frame(projection: &Self::Projection, stamp: Stamp) -> Self::Frame {
        (
            stamp.mount,
            CustomGroupsFrame {
                surface: stamp.surface,
                ..projection.clone()
            },
        )
    }
}

// Focus, status and theme repaint independently of command validity.
#[derive(Clone, Copy)]
struct Actions(Model);

impl Panel for Actions {
    type Projection = Option<OrdinaryControls>;
    type Frame = Option<Stamp>;

    fn visible(self) -> bool {
        self.0.interactive()
    }

    fn project(self) -> Self::Projection {
        self.0.actions()
    }

    fn frame(_: &Self::Projection, stamp: Stamp) -> Self::Frame {
        Some(stamp)
    }
}

pub(crate) fn bind(
    surface: usize,
    model: Model,
    touch: TouchHook,
) -> Memo<(u32, CustomGroupsFrame)> {
    Sessions::bind(surface, model, None);
    Sessions::bind(surface, Actions(model), Some(touch));
    let visual = Sessions::<Model>::frame(surface as u32);
    let stamp = Sessions::<Actions>::frame(surface as u32);
    computed(move || {
        let (visual_mount, mut frame) = visual.get();
        frame.surface = surface as u32;
        if let Some(stamp) = stamp.get() {
            frame.surface = stamp.surface;
            frame.mount = stamp.mount;
            frame.version = stamp.version;
        }
        (visual_mount, frame)
    })
}

fn dispatch(command: CustomGroupsCommand) -> bool {
    Sessions::<Actions>::send(
        Stamp {
            surface: command.surface,
            mount: command.mount,
            version: command.version,
        },
        |current| {
            let current = current.as_ref()?;
            let action = match command.action.checked_sub(1) {
                None => OrdinaryAction::Close,
                Some(at) if (at as usize) < current.len => OrdinaryAction::Control(at as usize),
                Some(_) => return None,
            };
            let expected = current.clone();
            Some(move |actions: Actions| {
                actions.0.press(&expected, action);
                true
            })
        },
    )
}

#[module]
pub struct CustomGroupsPilot;

#[module]
impl CustomGroupsPilot {
    pub fn send(command: CustomGroupsCommand, _cx: &mut ModuleCx) {
        let _ = dispatch(command);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use iptv_library::SourceId;
    use nsh_core::element::create_root;
    use nsh_core::prelude::*;

    use super::{CustomGroupsCommand, Model, bind, dispatch};
    use crate::kit::facts::{InputFacts, Kit, ThemeFacts, TouchHook};
    use crate::kit::scale::Scale;
    use crate::stores::custom_groups::{CustomGroupsHooks, CustomGroupsStore};
    use crate::stores::fakes::custom_groups::{FakeCustomGroupsPort, FakeCustomGroupsState};
    use crate::stores::fakes::playback_controllers_tests::seeded::{SeedOptions, run_seeded_async};
    use crate::stores::ports::{BoxFuture, KeyboardPort, TaskPort};

    #[derive(Clone, Default)]
    struct ReadyTasks;
    impl TaskPort for ReadyTasks {
        fn spawn(&self, mut task: BoxFuture<()>) {
            let waker = std::task::Waker::noop();
            let mut cx = std::task::Context::from_waker(waker);
            let _ = task.as_mut().poll(&mut cx);
        }
    }

    struct NoKeyboard;
    impl KeyboardPort for NoKeyboard {
        fn dismiss_keyboard(&self) {}
    }

    fn make_store() -> CustomGroupsStore {
        let state = Rc::new(FakeCustomGroupsState::default());
        CustomGroupsStore::new(
            FakeCustomGroupsPort { state },
            ReadyTasks,
            NoKeyboard,
            CustomGroupsHooks {
                protected_settings_if: Rc::new(|_, done| done()),
                open_reorder: Rc::new(|_, _| {}),
            },
        )
    }

    #[test]
    fn custom_groups_pilot_isolates_peer_surfaces_rejects_stale_and_handles_reopen() {
        run_seeded_async(SeedOptions::default(), |_env| {
            Box::pin(async move {
                let kit = Kit::new(
                    ThemeFacts::new(signal(crate::theme::Theme::default())),
                    InputFacts::new(signal(crate::Input::Pointer)),
                );
                let touches_0 = Rc::new(Cell::new(0usize));
                let touches_2 = Rc::new(Cell::new(0usize));
                let covered_0 = signal(false);
                let store_0 = make_store();
                let store_2 = make_store();
                store_0.open(SourceId(1));
                store_2.open(SourceId(1));

                let (owner_0, frame_0) = create_root(|| {
                    let t = Rc::clone(&touches_0);
                    let facts = computed(move || store_0.view());
                    bind(
                        0,
                        Model::new(store_0, facts, kit, Scale::new(), move || covered_0.get()),
                        TouchHook::new(move || t.set(t.get() + 1)),
                    )
                });
                let (owner_2, frame_2) = create_root(|| {
                    let t = Rc::clone(&touches_2);
                    let facts = computed(move || store_2.view());
                    bind(
                        2,
                        Model::new(store_2, facts, kit, Scale::new(), || false),
                        TouchHook::new(move || t.set(t.get() + 1)),
                    )
                });

                let (v0, f0) = untracked(|| frame_0.get());
                let (v2, f2) = untracked(|| frame_2.get());
                assert_eq!(f0.surface, 0);
                assert_eq!(f2.surface, 2);
                assert_ne!(v0, 0);
                assert_ne!(v2, 0);
                assert_ne!(v0, v2);
                assert_ne!(f0.mount, 0);
                assert_ne!(f2.mount, 0);
                assert_ne!(f0.mount, f2.mount);

                // Cross-surface stamp must be rejected without touching either surface.
                assert!(!dispatch(CustomGroupsCommand {
                    surface: 0,
                    mount: f2.mount,
                    version: f2.version,
                    action: 0,
                }));
                assert!(!dispatch(CustomGroupsCommand {
                    surface: 2,
                    mount: f0.mount,
                    version: f0.version,
                    action: 0,
                }));
                assert!(store_0.is_open());
                assert!(store_2.is_open());

                // Closing peer 2 leaves main (surface 0) open and unaffected.
                assert!(dispatch(CustomGroupsCommand {
                    surface: 2,
                    mount: f2.mount,
                    version: f2.version,
                    action: 0,
                }));
                assert!(!store_2.is_open());
                assert!(store_0.is_open());
                assert_eq!(touches_2.get(), 1);
                assert_eq!(touches_0.get(), 0);

                // Reopen peer 2 before disposing old owner_2 (late cleanup must not tear down new mount).
                store_2.open(SourceId(1));
                let (owner_2_new, frame_2_new) = create_root(|| {
                    let t = Rc::clone(&touches_2);
                    let facts = computed(move || store_2.view());
                    bind(
                        2,
                        Model::new(store_2, facts, kit, Scale::new(), || false),
                        TouchHook::new(move || t.set(t.get() + 1)),
                    )
                });
                let (v2_reopened, f2_reopened) = untracked(|| frame_2_new.get());
                assert_eq!(f2_reopened.surface, 2);
                assert_ne!(v2_reopened, v2);
                assert_ne!(f2_reopened.mount, f2.mount);

                // Delayed cleanup of previous peer 2 mount must not clear the new peer 2 mount or main.
                owner_2.dispose();
                assert!(!dispatch(CustomGroupsCommand {
                    surface: 2,
                    mount: f2.mount,
                    version: f2.version,
                    action: 0,
                }));
                assert!(store_2.is_open());
                assert!(dispatch(CustomGroupsCommand {
                    surface: 2,
                    mount: f2_reopened.mount,
                    version: f2_reopened.version,
                    action: 0,
                }));
                assert!(!store_2.is_open());
                assert!(store_0.is_open());

                // Out-of-range action index is rejected without touching the store.
                assert!(!dispatch(CustomGroupsCommand {
                    surface: 0,
                    mount: f0.mount,
                    version: f0.version,
                    action: (f0.actions.len() as u32) + 10,
                }));
                assert!(store_0.is_open());
                assert_eq!(touches_0.get(), 0);

                // Covering surface 0 retains the visual frame and stable visual mount key
                // without blanking or remount-flapping, retires the action stamp, fences
                // commands, and mints a fresh version on uncover.
                covered_0.set(true);
                let (v0_covered, f0_covered) = untracked(|| frame_0.get());
                assert!(!f0_covered.title.is_empty());
                assert_eq!(
                    v0_covered, v0,
                    "visual renderer mount key must stay stable while covered"
                );
                assert_eq!(f0_covered.mount, 0);
                assert_eq!(f0_covered.version, 0);
                assert!(!dispatch(CustomGroupsCommand {
                    surface: 0,
                    mount: f0.mount,
                    version: f0.version,
                    action: 0,
                }));
                assert!(!dispatch(CustomGroupsCommand {
                    surface: 0,
                    mount: f0_covered.mount,
                    version: f0_covered.version,
                    action: 0,
                }));
                assert!(store_0.is_open());

                covered_0.set(false);
                let (v0_uncovered, f0_uncovered) = untracked(|| frame_0.get());
                assert_eq!(v0_uncovered, v0);
                assert_eq!(f0_uncovered.surface, 0);
                assert_eq!(f0_uncovered.mount, f0.mount);
                assert_ne!(f0_uncovered.version, f0.version);
                assert!(!dispatch(CustomGroupsCommand {
                    surface: 0,
                    mount: f0.mount,
                    version: f0.version,
                    action: 0,
                }));
                assert!(store_0.is_open());

                // Main surface 0 responds to its fresh post-uncover stamp.
                assert!(dispatch(CustomGroupsCommand {
                    surface: 0,
                    mount: f0_uncovered.mount,
                    version: f0_uncovered.version,
                    action: 0,
                }));
                assert!(!store_0.is_open());
                assert_eq!(touches_0.get(), 1);

                owner_2_new.dispose();
                owner_0.dispose();
            })
        });
    }
}
