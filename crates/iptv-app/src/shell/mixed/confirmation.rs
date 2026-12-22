//! Stamped actions for a confirmation mounted into the primary desktop window.

use super::session::{Panel, Sessions, Stamp};
use crate::kit::facts::{Kit, TouchHook};
use crate::kit::{fonts, list_rows::Mark, scale::Scale, ui_kit};
use crate::shell::confirmation::{Kind, MountedConfirmation};
use crate::shell::desktop::quit_confirm::Choice as QuitChoice;
use iptv_presentation::library_recovery::ConfirmChoice;
use nsh_core::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct DialogButton {
    pub id: String,
    pub label: String,
    pub background: String,
    pub color: String,
    pub focused: bool,
    pub disabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct DialogFrame {
    pub mount: u32,
    pub version: u32,
    pub title: String,
    pub body: String,
    pub font_family: String,
    pub title_size: f32,
    pub title_color: String,
    pub title_medium: bool,
    pub body_size: f32,
    pub body_color: String,
    pub button_size: f32,
    pub button_height: f32,
    pub button_padding: f32,
    pub button_radius: f32,
    pub gap: f32,
    pub action_gap: f32,
    pub action_top: f32,
    pub buttons: Vec<DialogButton>,
}

#[derive(Clone, PartialEq)]
struct Projection<A> {
    open: bool,
    choices: [A; 2],
    frame: DialogFrame,
}

#[derive(Clone, Copy)]
struct Dialog<A: 'static> {
    kit: Kit,
    view: Memo<Projection<A>>,
    mounted: MountedConfirmation<A>,
}

impl<A: Copy + Eq + 'static> Panel for Dialog<A> {
    type Projection = Projection<A>;
    type Frame = DialogFrame;

    fn paint(self, frame: &mut Self::Frame) {
        if !self.kit.keys_shown() {
            let prompt = self.mounted.prompt();
            for (button, choice) in frame.buttons.iter_mut().zip(prompt.choices) {
                if button.focused {
                    let mark = Mark::of(false, false);
                    button.focused = false;
                    button.background = css(ui_kit::button_fill(self.kit, mark, choice.primary));
                    button.color = css(mark.text());
                }
            }
        }
    }

    fn visible(self) -> bool {
        self.view.with(|current| current.open)
    }

    fn project(self) -> Self::Projection {
        self.view.get()
    }

    fn frame(projection: &Self::Projection, stamp: Stamp) -> Self::Frame {
        DialogFrame {
            mount: stamp.mount,
            version: stamp.version,
            ..projection.frame.clone()
        }
    }
}

fn css(color: Rgba) -> String {
    format!("#{:08X}", u32::from(color))
}

pub(crate) fn bind<A: Copy + Eq + 'static>(
    mounted: MountedConfirmation<A>,
    kit: Kit,
    touch: TouchHook,
    size: Scale,
) {
    let kind = mounted.kind();
    let view = computed(move || {
        let prompt = mounted.prompt();
        let buttons = prompt
            .choices
            .iter()
            .map(|button| {
                let focused = prompt.focused == Some(button.action);
                let mark = Mark::of(focused, false);
                DialogButton {
                    id: button.id.to_owned(),
                    label: button.label.to_owned(),
                    background: css(ui_kit::button_fill(kit, mark, button.primary)),
                    color: css(mark.text()),
                    focused,
                    disabled: prompt.disabled,
                }
            })
            .collect();
        Projection {
            open: prompt.focused.is_some(),
            choices: prompt.choices.map(|button| button.action),
            frame: DialogFrame {
                title: prompt.title.to_owned(),
                body: prompt.body.to_owned(),
                font_family: fonts::SANS.to_owned(),
                title_size: size.text_px(kind.title_size()).0,
                title_color: css(rgb(kind.title_ink())),
                title_medium: kind == Kind::Recovery,
                body_size: size.text_px(fonts::LIST_SECONDARY).0,
                body_color: css(ui_kit::secondary()),
                button_size: size.text_px(ui_kit::BUTTON).0,
                button_height: size.whole(ui_kit::TOUCH),
                button_padding: size.of(20.0),
                button_radius: crate::theme::RADIUS,
                gap: size.of(kind.gap()),
                action_gap: size.of(kind.action_gap()),
                action_top: size.of(kind.action_top()),
                buttons,
                ..DialogFrame::default()
            },
        }
    });
    Sessions::bind(0, Dialog { kit, view, mounted }, Some(touch));
}

#[derive(JsObject)]
pub struct DialogCommand {
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl DialogCommand {
    fn send<A: Copy + Eq + 'static>(self) {
        Sessions::<Dialog<A>>::send(
            Stamp {
                surface: 0,
                mount: self.mount,
                version: self.version,
            },
            |current| {
                let action = self.action as usize;
                let button = current.frame.buttons.get(action)?;
                let choice = *current.choices.get(action)?;
                (!button.disabled).then_some(move |dialog: Dialog<A>| dialog.mounted.choose(choice))
            },
        );
    }
}

#[module]
pub struct DialogPilot;
#[module]
impl DialogPilot {
    pub fn quit_frame(_cx: &mut ModuleCx) -> Memo<DialogFrame> {
        Sessions::<Dialog<QuitChoice>>::frame(0)
    }

    pub fn recovery_frame(_cx: &mut ModuleCx) -> Memo<DialogFrame> {
        Sessions::<Dialog<ConfirmChoice>>::frame(0)
    }

    pub fn send_quit(command: DialogCommand, _cx: &mut ModuleCx) {
        command.send::<QuitChoice>();
    }

    pub fn send_recovery(command: DialogCommand, _cx: &mut ModuleCx) {
        command.send::<ConfirmChoice>();
    }
}
