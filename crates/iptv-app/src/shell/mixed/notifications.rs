//! A window's toast and the picture-mode trial use Rust-owned state and actions.
use super::session::{Panel, Sessions, Stamp};
use crate::kit::{
    facts::{Kit, TouchHook},
    fonts,
    scale::Scale,
    toast::{self, Notice, Placement},
    ui_kit,
};
use crate::playback::rate_match::{self, Messages};
use crate::theme;
use iptv_presentation::rate_match::Answer;
use nsh_core::prelude::*;
use std::rc::Rc;

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct MessageStyle {
    pub scale: f32,
    pub body_size: f32,
    pub font_family: String,
    pub text_color: String,
    pub radius: f32,
}

fn color(rgb: u32) -> String {
    format!("#{rgb:06X}")
}

fn white(alpha: u8) -> String {
    format!("#FFFFFF{alpha:02X}")
}

fn message_style(size: Scale) -> MessageStyle {
    MessageStyle {
        scale: size.get(),
        body_size: size.text_px(fonts::LIST_SECONDARY).0,
        font_family: fonts::SANS.to_owned(),
        text_color: color(theme::LIST_TEXT),
        radius: theme::RADIUS,
    }
}

#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct NotificationButton {
    pub label: String,
    pub focusable: bool,
    pub selected: bool,
    pub background: String,
    pub foreground: String,
    pub hover: String,
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct NotificationFrame {
    pub surface: u32,
    pub mount: u32,
    pub revision: u32,
    pub text: String,
    pub button: Option<NotificationButton>,
    pub style: MessageStyle,
    pub target_size: f32,
}

type ActionAllowed = Rc<dyn Fn(bool) -> bool>;

#[derive(Clone, Copy)]
struct Toast {
    state: Notice,
    allowed: Stored<ActionAllowed>,
    size: Scale,
}

impl Toast {
    fn allowed(self) -> ActionAllowed {
        self.allowed.with(|f| Rc::clone(f))
    }

    fn button(self) -> Option<NotificationButton> {
        let (label, focusable, selected) = self.state.action_chrome(&*self.allowed())?;
        Some(NotificationButton {
            label,
            focusable,
            selected,
            background: if selected {
                color(theme::FOCUSED_CELL)
            } else {
                white(theme::RESTING_ALPHA)
            },
            foreground: color(if selected {
                theme::FOCUSED_TEXT
            } else {
                theme::FOCUSED_CELL
            }),
            hover: white(theme::RESTING_ALPHA * 2),
        })
    }
}

impl Panel for Toast {
    type Projection = (u64, NotificationFrame);
    type Frame = NotificationFrame;

    fn visible(self) -> bool {
        self.state.message().is_some()
    }

    fn project(self) -> Self::Projection {
        (
            self.state.generation(),
            NotificationFrame {
                text: self.state.message().unwrap_or_default(),
                button: self.button(),
                style: message_style(self.size),
                target_size: ui_kit::TOUCH,
                ..Default::default()
            },
        )
    }

    fn frame((_, frame): &Self::Projection, stamp: Stamp) -> Self::Frame {
        NotificationFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            revision: stamp.version,
            ..frame.clone()
        }
    }
}

pub(super) fn toast(
    slot: Prop<Option<Slot>>,
    surface: usize,
    state: Notice,
    placement: impl Fn() -> Placement + Copy + 'static,
    allowed: impl Fn(bool) -> bool + Copy + 'static,
) -> AnyElement {
    let model = Toast {
        state,
        allowed: stored(Rc::new(allowed) as ActionAllowed),
        size: Scale::new(),
    };
    Sessions::bind(surface, model, None);
    let id = if surface == 0 {
        "app-notice"
    } else {
        "window-notice"
    };
    when(
        move || model.visible(),
        move || {
            toast::line_chrome(
                id,
                placement,
                move || model.button().is_some(),
                || {
                    view().child(slot.place(|s| {
                        s.max_w(percentage(1.0))
                            .pointer_events(PointerEvents::BoxNone)
                    }))
                },
            )
        },
    )
    .into_element()
}

#[derive(Clone, Copy)]
struct Warning(Messages, Scale);

impl Panel for Warning {
    type Projection = (String, MessageStyle);
    type Frame = NotificationFrame;

    fn visible(self) -> bool {
        self.0.warning().is_some()
    }

    fn project(self) -> Self::Projection {
        (self.0.warning().unwrap_or_default(), message_style(self.1))
    }

    fn frame((text, style): &Self::Projection, stamp: Stamp) -> Self::Frame {
        NotificationFrame {
            mount: stamp.mount,
            text: text.clone(),
            style: style.clone(),
            ..Default::default()
        }
    }
}

pub(super) fn warning(slot: Prop<Option<Slot>>, messages: Messages) -> AnyElement {
    let model = Warning(messages, Scale::new());
    Sessions::bind(0, model, None);
    when(
        move || model.visible(),
        move || {
            toast::line_chrome(
                "rate-match-notice",
                || Placement::Bottom,
                || false,
                || {
                    view().child(
                        slot.place(|s| {
                            s.max_w(percentage(1.0)).pointer_events(PointerEvents::None)
                        }),
                    )
                },
            )
        },
    )
    .into_element()
}

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct PictureModeFrame {
    pub mount: u32,
    pub revision: u32,
    pub trial_id: String,
    pub title: String,
    pub detail: String,
    pub revert: String,
    pub keep: String,
    pub focus: u32,
    pub show_focus: bool,
    pub style: MessageStyle,
    pub title_size: f32,
    pub button_size: f32,
    pub target_size: f32,
    pub panel: String,
    pub detail_color: String,
    pub resting_color: String,
    pub focus_color: String,
    pub focus_text: String,
}

#[derive(Clone, Copy)]
struct Trial(Messages, Kit, Scale, Memo<bool>);

impl Panel for Trial {
    type Projection = (Option<u64>, PictureModeFrame);
    type Frame = PictureModeFrame;

    fn visible(self) -> bool {
        self.3.get() && self.0.trial().is_some()
    }

    fn project(self) -> Self::Projection {
        let Self(messages, kit, size, _) = self;
        (
            messages.trial(),
            PictureModeFrame {
                title: messages.question().to_owned(),
                detail: messages.mode(),
                revert: messages.label(Answer::Revert).to_owned(),
                keep: messages.label(Answer::Keep).to_owned(),
                focus: messages.focus() as u32,
                show_focus: kit.keys_shown(),
                style: message_style(size),
                title_size: size.text_px(fonts::TITLE).0,
                button_size: size.text_px(ui_kit::BUTTON).0,
                target_size: size.whole(ui_kit::TOUCH),
                panel: color(kit.with_theme(|t| t.background.panel)),
                detail_color: white(theme::TEXT_SECONDARY_ALPHA),
                resting_color: white(theme::RESTING_ALPHA * 2),
                focus_color: color(theme::FOCUSED_CELL),
                focus_text: color(theme::FOCUSED_TEXT),
                ..Default::default()
            },
        )
    }

    fn frame((serial, frame): &Self::Projection, stamp: Stamp) -> Self::Frame {
        PictureModeFrame {
            mount: stamp.mount,
            revision: stamp.version,
            trial_id: serial.map_or_else(String::new, |serial| serial.to_string()),
            ..frame.clone()
        }
    }
}

pub(super) fn trial(
    slot: Prop<Option<Slot>>,
    messages: Messages,
    kit: Kit,
    touch: TouchHook,
    shown: Memo<bool>,
) -> AnyElement {
    let model = Trial(messages, kit, Scale::new(), shown);
    Sessions::bind(0, model, None);
    super::rate_match::bind(messages, touch, shown);
    when(
        move || model.visible(),
        move || {
            rate_match::trial_chrome(slot.place(|s| {
                s.w_full()
                    .items_center()
                    .pointer_events(PointerEvents::BoxNone)
            }))
        },
    )
    .into_element()
}

#[module]
pub struct NotificationsPilot;

#[module]
impl NotificationsPilot {
    pub fn toast(surface: u32, _cx: &mut ModuleCx) -> Memo<NotificationFrame> {
        Sessions::<Toast>::frame(surface)
    }

    pub fn warning(_cx: &mut ModuleCx) -> Memo<NotificationFrame> {
        Sessions::<Warning>::frame(0)
    }

    pub fn trial(_cx: &mut ModuleCx) -> Memo<PictureModeFrame> {
        let visual = Sessions::<Trial>::frame(0);
        let stamp = super::rate_match::stamp();
        computed(move || {
            let mut frame = visual.get();
            if let Some(stamp) = stamp.get() {
                frame.mount = stamp.mount;
                frame.revision = stamp.version;
                frame
            } else {
                PictureModeFrame::default()
            }
        })
    }

    pub fn activate_toast(surface: u32, mount: u32, revision: u32, _cx: &mut ModuleCx) {
        Sessions::<Toast>::send(
            Stamp {
                surface,
                mount,
                version: revision,
            },
            |(generation, frame)| {
                let generation = *generation;
                frame.button.as_ref()?;
                Some(move |model: Toast| model.state.invoke(generation, &*model.allowed()))
            },
        );
    }

    pub fn revert_picture_mode(mount: u32, revision: u32, _cx: &mut ModuleCx) {
        super::rate_match::choose(mount, revision, Answer::Revert);
    }

    pub fn keep_picture_mode(mount: u32, revision: u32, _cx: &mut ModuleCx) {
        super::rate_match::choose(mount, revision, Answer::Keep);
    }
}
