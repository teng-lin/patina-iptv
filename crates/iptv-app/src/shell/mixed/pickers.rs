//! The shared transport only dispatches to a typed mounted picker model.
use super::session::{Panel, Sessions, Stamp};
use crate::kit::{
    facts::TouchHook,
    picker_chrome::{PickerChromeFrame, Projection},
};
use crate::library_ui::guide_assign_view::mixed::Model as GuideModel;
use crate::playback::multiview_picker::mixed::Model as ChannelModel;
use nsh_core::prelude::*;

#[derive(JsObject)]
pub struct PickerChromeCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl PickerChromeCommand {
    fn stamp(&self) -> Stamp {
        Stamp {
            surface: self.surface,
            mount: self.mount,
            version: self.version,
        }
    }
}

impl Panel for GuideModel {
    type Projection = Projection;
    type Frame = PickerChromeFrame;
    fn paint(self, frame: &mut Self::Frame) {
        self.paint_focus(frame);
    }
    fn visible(self) -> bool {
        self.open()
    }
    fn project(self) -> Projection {
        self.project()
    }
    fn frame(p: &Projection, stamp: Stamp) -> Self::Frame {
        PickerChromeFrame {
            surface: stamp.surface,
            ..p.frame.clone()
        }
    }
}

// Visual chrome stays mounted while covered; commands bind a separate interactive stamp.
#[derive(Clone, Copy)]
struct GuideActions(GuideModel);

impl Panel for GuideActions {
    type Projection = Projection;
    type Frame = Option<Stamp>;
    fn visible(self) -> bool {
        self.0.interactive()
    }
    fn project(self) -> Projection {
        self.0.project()
    }
    fn frame(_: &Projection, stamp: Stamp) -> Self::Frame {
        Some(stamp)
    }
}

fn guide_frame(surface: u32) -> Memo<PickerChromeFrame> {
    let visual = Sessions::<GuideModel>::frame(surface);
    let stamp = Sessions::<GuideActions>::frame(surface);
    computed(move || {
        let mut frame = visual.get();
        if let Some(stamp) = stamp.get() {
            frame.surface = stamp.surface;
            frame.mount = stamp.mount;
            frame.version = stamp.version;
        }
        frame
    })
}

pub(crate) fn bind_guide(
    surface: usize,
    model: GuideModel,
    touch: TouchHook,
) -> Memo<PickerChromeFrame> {
    Sessions::bind(surface, model, None);
    Sessions::bind(surface, GuideActions(model), Some(touch));
    guide_frame(surface as u32)
}
fn guide_send(command: PickerChromeCommand) {
    Sessions::<GuideActions>::send(command.stamp(), |p| {
        let action = p.action(command.action)?;
        Some(move |actions: GuideActions| actions.0.apply(action))
    });
}

impl Panel for ChannelModel {
    type Projection = Projection;
    type Frame = PickerChromeFrame;
    fn paint(self, frame: &mut Self::Frame) {
        self.paint_focus(frame);
    }
    fn visible(self) -> bool {
        self.open()
    }
    fn project(self) -> Projection {
        self.project()
    }
    fn frame(p: &Projection, stamp: Stamp) -> Self::Frame {
        PickerChromeFrame {
            surface: stamp.surface,
            ..p.frame.clone()
        }
    }
}

#[derive(Clone, Copy)]
struct ChannelActions(ChannelModel);

impl Panel for ChannelActions {
    type Projection = Projection;
    type Frame = Option<Stamp>;
    fn visible(self) -> bool {
        self.0.interactive()
    }
    fn project(self) -> Projection {
        self.0.project()
    }
    fn frame(_: &Projection, stamp: Stamp) -> Self::Frame {
        Some(stamp)
    }
}

fn channel_frame(surface: u32) -> Memo<PickerChromeFrame> {
    let visual = Sessions::<ChannelModel>::frame(surface);
    let stamp = Sessions::<ChannelActions>::frame(surface);
    computed(move || {
        let mut frame = visual.get();
        if let Some(stamp) = stamp.get() {
            frame.surface = stamp.surface;
            frame.mount = stamp.mount;
            frame.version = stamp.version;
        }
        frame
    })
}

pub(crate) fn bind_channel(
    surface: usize,
    model: ChannelModel,
    touch: TouchHook,
) -> Memo<PickerChromeFrame> {
    Sessions::bind(surface, model, None);
    Sessions::bind(surface, ChannelActions(model), Some(touch));
    channel_frame(surface as u32)
}
fn channel_send(command: PickerChromeCommand) {
    Sessions::<ChannelActions>::send(command.stamp(), |p| {
        let action = p.action(command.action)?;
        Some(move |actions: ChannelActions| actions.0.apply(action))
    });
}

#[module]
pub struct PickerChrome;
#[module]
impl PickerChrome {
    pub fn guide_send(command: PickerChromeCommand, _cx: &mut ModuleCx) {
        guide_send(command);
    }
    pub fn channel_send(command: PickerChromeCommand, _cx: &mut ModuleCx) {
        channel_send(command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
    use crate::stores::{
        fakes::guide_assign::FakePort,
        guide_assign::GuideAssignStore,
        multiview::{MultiviewStore, PickerCommand, test_hooks},
    };
    use iptv_runtime::model::SourceId;
    use std::rc::Rc;

    fn kit(input: Signal<crate::Input>) -> Kit {
        Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(input),
        )
    }

    fn command(frame: &PickerChromeFrame, action: u32) -> PickerChromeCommand {
        PickerChromeCommand {
            surface: frame.surface,
            mount: frame.mount,
            version: frame.version,
            action,
        }
    }

    #[test]
    fn guide_actions_reject_covered_and_replaced_identical_subjects() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = nsh_core::element::create_root(|| {
            let port = Rc::new(FakePort::default());
            let store =
                GuideAssignStore::new(port.clone(), port.clone(), port.clone(), port.clone());
            let covered = signal(false);
            let input = signal(crate::Input::Keys);
            let model = GuideModel::new(
                store,
                computed(move || covered.get()),
                kit(input),
                computed(|| 1.0),
                computed(|| 1.0),
            );
            port.push_channel(SourceId(1), "first", "Same name");
            let _first_load = port.push_load();
            store.open(0);
            let frame = bind_guide(0, model, TouchHook::new(|| {}));
            let initial = frame.get();
            assert!(initial.open);
            assert_ne!(initial.mount, 0);
            covered.set(true);
            let covered_frame = frame.get();
            assert!(
                covered_frame.open
                    && !covered_frame.title.is_empty()
                    && !covered_frame.actions.is_empty(),
                "covered Guide Assign must keep visual chrome mounted for layout continuity"
            );
            assert_eq!(
                covered_frame.mount, 0,
                "covered Guide Assign must mute commands (mount == 0)"
            );
            guide_send(command(&initial, 3));
            guide_send(command(&covered_frame, 3));
            assert!(port.chosen.borrow().is_empty());
            covered.set(false);
            let uncovered = frame.get();
            assert_ne!(uncovered.version, initial.version);
            // Replace with identical visible text without unmounting the panel.
            port.push_channel(SourceId(2), "second", "Same name");
            let _second_load = port.push_load();
            store.open(1);
            guide_send(command(&uncovered, 3));
            assert!(port.chosen.borrow().is_empty());
            store.key(iptv_nav::Action::MoveDown);
            let replacement = frame.get();
            assert_ne!(replacement.version, uncovered.version);
            assert!(replacement.actions.iter().any(|action| action.focused));
            input.set(crate::Input::Pointer);
            let painted = frame.get();
            assert!(painted.actions.iter().all(|action| !action.focused));
            assert_ne!(painted.hint, replacement.hint);
            guide_send(command(&replacement, 3));
            let chosen = port.chosen.borrow();
            assert_eq!(
                chosen.len(),
                1,
                "pointer focus paint must not discard a valid guide action"
            );
            assert_eq!(chosen[0].0, SourceId(2));
            assert_eq!(chosen[0].1, "second");
            assert_eq!(painted.version, replacement.version);
        });
        owner.dispose();
    }

    #[test]
    fn channel_close_rejects_covered_and_reopened_picker() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (owner, ()) = nsh_core::element::create_root(|| {
            let hooks = test_hooks();
            let catalog = (hooks.default_schedule)();
            let store = MultiviewStore::new(hooks);
            let covered = signal(false);
            let input = signal(crate::Input::Keys);
            let model = ChannelModel::new(
                store,
                computed(move || covered.get()),
                kit(input),
                computed(|| 1.0),
                computed(|| 1.0),
            );
            let open = || {
                store.picker_command(PickerCommand::Open {
                    group: iptv_presentation::lists::ListId::All,
                    channel: None,
                    catalog: catalog.clone(),
                })
            };
            open();
            let frame = bind_channel(1, model, TouchHook::new(|| {}));
            let first = frame.get();
            assert_ne!(first.mount, 0);
            covered.set(true);
            let covered_frame = frame.get();
            assert!(
                covered_frame.open
                    && !covered_frame.title.is_empty()
                    && !covered_frame.actions.is_empty(),
                "covered Channel Picker must keep visual chrome mounted for layout continuity"
            );
            assert_eq!(
                covered_frame.mount, 0,
                "covered Channel Picker must mute commands (mount == 0)"
            );
            channel_send(command(&first, 1));
            channel_send(command(&covered_frame, 1));
            assert!(store.picker_is_open());
            covered.set(false);
            let uncovered = frame.get();
            open();
            channel_send(command(&uncovered, 1));
            assert!(store.picker_is_open());
            store.picker_command(PickerCommand::Edit);
            for _ in 0..2 {
                store.picker_command(PickerCommand::Horizontal {
                    right: true,
                    entries: iptv_presentation::lists::VisibleEntries::all(0),
                });
            }
            let replacement = frame.get();
            assert_ne!(replacement.version, uncovered.version);
            assert!(replacement.actions.iter().any(|action| action.focused));
            input.set(crate::Input::Pointer);
            let painted = frame.get();
            assert!(painted.actions.iter().all(|action| !action.focused));
            channel_send(command(&replacement, 1));
            assert!(
                !store.picker_is_open(),
                "pointer focus paint must not discard a valid Close"
            );
            assert_eq!(painted.version, replacement.version);
        });
        owner.dispose();
    }

    #[test]
    fn peer_surfaces_isolate_window_bound_frames_and_reject_cross_surface_and_stale_commands() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (root, ()) = nsh_core::element::create_root(|| {
            // Guide Assign on main (surface 0) and peer (surface 1) simultaneously.
            let port0 = Rc::new(FakePort::default());
            let store0 =
                GuideAssignStore::new(port0.clone(), port0.clone(), port0.clone(), port0.clone());
            port0.push_channel(SourceId(1), "main-ch", "Main");
            let _load0 = port0.push_load();
            store0.open(0);

            let port1 = Rc::new(FakePort::default());
            let store1 =
                GuideAssignStore::new(port1.clone(), port1.clone(), port1.clone(), port1.clone());
            port1.push_channel(SourceId(2), "peer-ch", "Peer");
            let _load1 = port1.push_load();
            store1.open(0);

            let touch = || TouchHook::new(|| {});
            let (owner0, frame0) = nsh_core::element::create_root(|| {
                bind_guide(
                    0,
                    GuideModel::new(
                        store0,
                        computed(|| false),
                        kit(signal(crate::Input::Keys)),
                        computed(|| 1.0),
                        computed(|| 1.0),
                    ),
                    touch(),
                )
            });
            let (owner1, frame1) = nsh_core::element::create_root(|| {
                bind_guide(
                    1,
                    GuideModel::new(
                        store1,
                        computed(|| false),
                        kit(signal(crate::Input::Keys)),
                        computed(|| 1.0),
                        computed(|| 1.0),
                    ),
                    touch(),
                )
            });

            let snap0 = frame0.get();
            let snap1 = frame1.get();
            assert_eq!(snap0.surface, 0);
            assert_eq!(snap1.surface, 1);
            assert_ne!(snap0.mount, snap1.mount);

            // Negative control: cross-surface command (surface 0's stamp aimed at surface 1)
            // and unknown action are rejected on both windows.
            guide_send(PickerChromeCommand {
                surface: 1,
                mount: snap0.mount,
                version: snap0.version,
                action: 3,
            });
            guide_send(command(&snap1, 99));
            assert!(port0.chosen.borrow().is_empty());
            assert!(port1.chosen.borrow().is_empty());

            // Valid peer action dispatches only to surface 1.
            guide_send(command(&snap1, 3));
            assert!(port0.chosen.borrow().is_empty());
            assert_eq!(port1.chosen.borrow().len(), 1);
            assert_eq!(port1.chosen.borrow()[0].1, "peer-ch");

            // Disposing peer owner retires surface 1 without affecting main surface 0.
            owner1.dispose();
            guide_send(command(&snap1, 3));
            assert_eq!(port1.chosen.borrow().len(), 1);
            guide_send(command(&snap0, 3));
            assert_eq!(port0.chosen.borrow().len(), 1);
            assert_eq!(port0.chosen.borrow()[0].1, "main-ch");
            owner0.dispose();

            // Channel Picker on peer surface 3 with overlapping replacement: late cleanup
            // of the retired owner must preserve the replacement binding.
            let hooks_a = test_hooks();
            let catalog_a = (hooks_a.default_schedule)();
            let store_a = MultiviewStore::new(hooks_a);
            store_a.picker_command(PickerCommand::Open {
                group: iptv_presentation::lists::ListId::All,
                channel: None,
                catalog: catalog_a,
            });
            let hooks_b = test_hooks();
            let catalog_b = (hooks_b.default_schedule)();
            let store_b = MultiviewStore::new(hooks_b);
            store_b.picker_command(PickerCommand::Open {
                group: iptv_presentation::lists::ListId::All,
                channel: None,
                catalog: catalog_b,
            });

            let (owner_a, frame_a) = nsh_core::element::create_root(|| {
                bind_channel(
                    3,
                    ChannelModel::new(
                        store_a,
                        computed(|| false),
                        kit(signal(crate::Input::Keys)),
                        computed(|| 1.0),
                        computed(|| 1.0),
                    ),
                    touch(),
                )
            });
            let snap_a = frame_a.get();
            assert_eq!(snap_a.surface, 3);

            let (owner_b, frame_b) = nsh_core::element::create_root(|| {
                bind_channel(
                    3,
                    ChannelModel::new(
                        store_b,
                        computed(|| false),
                        kit(signal(crate::Input::Keys)),
                        computed(|| 1.0),
                        computed(|| 1.0),
                    ),
                    touch(),
                )
            });
            let snap_b = frame_b.get();
            assert_eq!(snap_b.surface, 3);
            assert_ne!(snap_b.mount, snap_a.mount);

            // Late cleanup of owner_a must not clear surface 3's replacement binding,
            // and stale snap_a must not close store_b.
            owner_a.dispose();
            channel_send(command(&snap_a, 1));
            assert!(store_b.picker_is_open());

            // Fresh snap_b closes store_b.
            channel_send(command(&snap_b, 1));
            assert!(!store_b.picker_is_open());
            owner_b.dispose();
        });
        root.dispose();
    }
}
