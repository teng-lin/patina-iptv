//! Ordinary non-sensitive modal chrome for the Parental/PIN overlay.
//!
//! PIN digits, masked dots, keypad, recovery code/input, attempts, blocked
//! target names, and ALL validation remain strictly native in Rust.
use super::session::{Panel, Sessions, Stamp};
use crate::kit::facts::TouchHook;
use crate::screens::parental_view::{ParentalChrome, ParentalChromeModel};
use nsh_core::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct ParentalChromeFrame {
    pub mount: u32,
    pub revision: u32,
    pub open: bool,
    pub heading: String,
    pub cancel_label: String,
    pub cancel_focused: bool,
    pub cancel_disabled: bool,
    pub scale: f32,
    pub heading_text_size: f32,
    pub button_text_size: f32,
}

impl Panel for ParentalChromeModel {
    type Projection = Option<ParentalChrome>;
    type Frame = ParentalChromeFrame;

    fn visible(self) -> bool {
        ParentalChromeModel::visible(self)
    }

    fn project(self) -> Self::Projection {
        ParentalChromeModel::project(self)
    }

    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        let Some(p) = p else {
            return Self::Frame::default();
        };
        ParentalChromeFrame {
            mount: stamp.mount,
            revision: stamp.version,
            open: true,
            heading: p.heading.clone(),
            cancel_label: p.cancel_label.to_owned(),
            cancel_focused: p.cancel_focused,
            cancel_disabled: p.cancel_disabled,
            scale: p.scale,
            heading_text_size: p.heading_text_size,
            button_text_size: p.button_text_size,
        }
    }
}

pub(crate) fn bind(model: ParentalChromeModel, touch: TouchHook) {
    Sessions::bind(0, model, Some(touch));
}

fn send_cancel(mount: u32, revision: u32) -> bool {
    Sessions::<ParentalChromeModel>::send(
        Stamp {
            surface: 0,
            mount,
            version: revision,
        },
        |p| {
            let p = p.as_ref()?;
            if p.covered || p.cancel_disabled {
                return None;
            }
            let expected_prompt = p.prompt.clone();
            Some(move |model: ParentalChromeModel| model.dispatch_cancel(expected_prompt))
        },
    )
}

#[module]
pub struct ParentalPilot;
#[module]
impl ParentalPilot {
    pub fn frame(_cx: &mut ModuleCx) -> Memo<ParentalChromeFrame> {
        Sessions::<ParentalChromeModel>::frame(0)
    }

    pub fn cancel(mount: u32, revision: u32, _cx: &mut ModuleCx) {
        let _ = send_cancel(mount, revision);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::scale::Scale;
    use crate::stores::fakes::{
        NoTasks,
        parental::{FakeParentalPort, FakeParentalState},
    };
    use crate::stores::parental::{ParentalHooks, ParentalStore};
    use crate::stores::ports::{KeyboardPort, NoticePort, StoreNotice};
    use iptv_core::parental::Target;
    use iptv_presentation::parental::Phase;
    use std::cell::Cell;
    use std::rc::Rc;

    struct NoUi;
    impl NoticePort for NoUi {
        fn notify(&self, _notice: StoreNotice) {}
    }
    impl KeyboardPort for NoUi {
        fn dismiss_keyboard(&self) {}
    }

    #[test]
    fn parental_pilot_fences_replacement_cover_stale_commands_and_never_leaks_pin() {
        use crate::stores::fakes::playback_controllers_tests::seeded::{
            SeedOptions, run_seeded_async,
        };

        run_seeded_async(SeedOptions::default(), |_env| {
            Box::pin(async move {
                let state = Rc::new(FakeParentalState::default());
                let store = ParentalStore::new(
                    FakeParentalPort {
                        state: Rc::clone(&state),
                    },
                    NoTasks,
                    NoUi,
                    NoUi,
                    ParentalHooks::default(),
                );
                let touches = Rc::new(Cell::new(0usize));
                let touch = {
                    let touches = Rc::clone(&touches);
                    TouchHook::new(move || touches.set(touches.get() + 1))
                };
                let covered = signal(false);

                // Open prompt A and type synthetic PIN digits.
                store.show(Target::live(1, "secret-channel-a"), Phase::Unlock, || {
                    panic!("prompt A must not be granted");
                });
                store.activate(1); // digit '2'
                store.activate(3); // digit '4'
                store.activate(5); // digit '6'

                let (owner, ()) = nsh_core::element::create_root(|| {
                    bind(
                        ParentalChromeModel::new(
                            store,
                            Scale::new(),
                            computed(move || covered.get()),
                        ),
                        touch,
                    );
                });
                let frame_a = untracked(|| Sessions::<ParentalChromeModel>::frame(0).get());
                assert!(frame_a.open);
                assert_eq!(frame_a.heading, "Enter parental PIN");
                let serialized = format!("{frame_a:?}");
                assert!(
                    !serialized.contains("246"),
                    "PIN digits leaked: {serialized}"
                );
                assert!(
                    !serialized.contains('\u{2022}'),
                    "masked dots leaked: {serialized}"
                );
                assert!(
                    !serialized.contains("secret-channel-a"),
                    "target identity leaked: {serialized}"
                );

                // Replace prompt A with prompt B (identical heading "Enter parental PIN"!).
                // Stale cancel(frame_a) must NOT cancel B.
                let prompt_a = untracked(|| store.prompt());
                store.show(Target::live(2, "secret-channel-b"), Phase::Unlock, || {
                    panic!("prompt B must not be granted");
                });
                let prompt_b = untracked(|| store.prompt());
                assert!(
                    prompt_a != prompt_b,
                    "replacement must produce a fresh Prompt identity"
                );
                let frame_b = untracked(|| Sessions::<ParentalChromeModel>::frame(0).get());
                assert_eq!(frame_b.heading, frame_a.heading);
                assert_ne!(
                    frame_b.revision, frame_a.revision,
                    "replacing prompt with identical heading must bump revision"
                );
                assert!(!send_cancel(frame_a.mount, frame_a.revision));
                assert!(untracked(|| store.is_open()));
                assert_eq!(touches.get(), 0);

                // Foreground cover disables Cancel, bumps revision, and rejects commands.
                covered.set(true);
                let while_covered = untracked(|| Sessions::<ParentalChromeModel>::frame(0).get());
                assert!(while_covered.cancel_disabled);
                assert_ne!(while_covered.revision, frame_b.revision);
                assert!(!send_cancel(frame_b.mount, frame_b.revision));
                assert!(!send_cancel(while_covered.mount, while_covered.revision));
                assert!(untracked(|| store.is_open()));

                // Clearing cover bumps revision again; pre-cover frame_b stays retired.
                covered.set(false);
                let uncovered = untracked(|| Sessions::<ParentalChromeModel>::frame(0).get());
                assert!(!uncovered.cancel_disabled);
                assert_ne!(uncovered.revision, frame_b.revision);
                assert_ne!(uncovered.revision, while_covered.revision);
                assert!(!send_cancel(frame_b.mount, frame_b.revision));
                assert_eq!(touches.get(), 0);

                // Non-primary window fallback must not overwrite or strand Window A.
                let (peer_owner, ()) = nsh_core::element::create_root(|| {
                    let _ = crate::mixed::parental_chrome(
                        false,
                        ParentalChromeModel::new(store, Scale::new(), computed(|| false)),
                        touch,
                        || view().into_element(),
                        view,
                    );
                });
                peer_owner.dispose();
                assert!(untracked(|| Sessions::<ParentalChromeModel>::frame(0).get()).open);

                // Live cancel on uncovered prompt B closes it and notifies touch.
                assert!(send_cancel(uncovered.mount, uncovered.revision));
                assert!(!untracked(|| store.is_open()));
                assert_eq!(touches.get(), 1);

                // Duplicate cancel on closed prompt is rejected.
                assert!(!send_cancel(uncovered.mount, uncovered.revision));
                assert_eq!(touches.get(), 1);

                owner.dispose();
            })
        });
    }
}
