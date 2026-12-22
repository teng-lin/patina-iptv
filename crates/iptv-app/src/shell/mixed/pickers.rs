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
    fn frame(p: &Projection, _: Stamp) -> Self::Frame {
        p.frame.clone()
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

pub(crate) fn bind_guide(surface: usize, model: GuideModel, touch: TouchHook) {
    Sessions::bind(surface, model, None);
    Sessions::bind(surface, GuideActions(model), Some(touch));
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
    fn frame(p: &Projection, _: Stamp) -> Self::Frame {
        p.frame.clone()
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

pub(crate) fn bind_channel(surface: usize, model: ChannelModel, touch: TouchHook) {
    Sessions::bind(surface, model, None);
    Sessions::bind(surface, ChannelActions(model), Some(touch));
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
    pub fn guide_frame(surface: u32, _cx: &mut ModuleCx) -> Memo<PickerChromeFrame> {
        guide_frame(surface)
    }
    pub fn channel_frame(surface: u32, _cx: &mut ModuleCx) -> Memo<PickerChromeFrame> {
        channel_frame(surface)
    }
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
            bind_guide(0, model, TouchHook::new(|| {}));
            let frame = guide_frame(0);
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
            bind_channel(1, model, TouchHook::new(|| {}));
            let frame = channel_frame(1);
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
}
