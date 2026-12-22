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
    fn visible(self) -> bool {
        self.visible()
    }
    fn project(self) -> Projection {
        self.project()
    }
    fn frame(p: &Projection, stamp: Stamp) -> Self::Frame {
        PickerChromeFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..p.frame.clone()
        }
    }
}
pub(crate) fn bind_guide(surface: usize, model: GuideModel, touch: TouchHook) {
    Sessions::bind(surface, model, Some(touch));
}
fn guide_send(command: PickerChromeCommand) {
    Sessions::<GuideModel>::send(command.stamp(), |p| {
        let action = p.action(command.action)?;
        Some(move |model: GuideModel| model.apply(action))
    });
}

impl Panel for ChannelModel {
    type Projection = Projection;
    type Frame = PickerChromeFrame;
    fn visible(self) -> bool {
        self.visible()
    }
    fn project(self) -> Projection {
        self.project()
    }
    fn frame(p: &Projection, stamp: Stamp) -> Self::Frame {
        PickerChromeFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..p.frame.clone()
        }
    }
}
pub(crate) fn bind_channel(surface: usize, model: ChannelModel, touch: TouchHook) {
    Sessions::bind(surface, model, Some(touch));
}
fn channel_send(command: PickerChromeCommand) {
    Sessions::<ChannelModel>::send(command.stamp(), |p| {
        let action = p.action(command.action)?;
        Some(move |model: ChannelModel| model.apply(action))
    });
}

#[module]
pub struct PickerChrome;
#[module]
impl PickerChrome {
    pub fn guide_frame(surface: u32, _cx: &mut ModuleCx) -> Memo<PickerChromeFrame> {
        Sessions::<GuideModel>::frame(surface)
    }
    pub fn channel_frame(surface: u32, _cx: &mut ModuleCx) -> Memo<PickerChromeFrame> {
        Sessions::<ChannelModel>::frame(surface)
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

    fn kit() -> Kit {
        Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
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
            let model = GuideModel::new(
                store,
                computed(move || covered.get()),
                kit(),
                computed(|| 1.0),
                computed(|| 1.0),
            );
            port.push_channel(SourceId(1), "first", "Same name");
            let _first_load = port.push_load();
            store.open(0);
            Sessions::bind(0, model, None);
            let frame = Sessions::<GuideModel>::frame(0);
            let initial = frame.get();
            assert!(initial.open);
            covered.set(true);
            guide_send(command(&initial, 3));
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
            let replacement = frame.get();
            assert_ne!(replacement.version, uncovered.version);
            guide_send(command(&replacement, 3));
            let chosen = port.chosen.borrow();
            assert_eq!(chosen.len(), 1);
            assert_eq!(chosen[0].0, SourceId(2));
            assert_eq!(chosen[0].1, "second");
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
            let model = ChannelModel::new(
                store,
                computed(move || covered.get()),
                kit(),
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
            Sessions::bind(1, model, None);
            let frame = Sessions::<ChannelModel>::frame(1);
            let first = frame.get();
            covered.set(true);
            channel_send(command(&first, 1));
            assert!(store.picker_is_open());
            covered.set(false);
            let uncovered = frame.get();
            open();
            channel_send(command(&uncovered, 1));
            assert!(store.picker_is_open());
            let replacement = frame.get();
            assert_ne!(replacement.version, uncovered.version);
            channel_send(command(&replacement, 1));
            assert!(!store.picker_is_open());
        });
        owner.dispose();
    }
}
