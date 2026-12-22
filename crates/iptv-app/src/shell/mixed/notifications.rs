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

#[derive(Clone, Copy)]
struct ToastActions(Toast);

impl Panel for ToastActions {
    type Projection = Option<u64>;
    type Frame = Option<Stamp>;

    fn visible(self) -> bool {
        self.0.visible()
    }

    fn project(self) -> Self::Projection {
        self.0
            .state
            .has_action(&*self.0.allowed())
            .then(|| self.0.state.generation())
    }

    fn frame(_: &Self::Projection, stamp: Stamp) -> Self::Frame {
        Some(stamp)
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
    Sessions::bind(surface, ToastActions(model), None);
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

fn toast_frame(surface: u32) -> Memo<NotificationFrame> {
    let visual = Sessions::<Toast>::frame(surface);
    let stamp = Sessions::<ToastActions>::frame(surface);
    computed(move || {
        let mut frame = visual.get();
        if let Some(stamp) = stamp.get() {
            frame.surface = stamp.surface;
            frame.mount = stamp.mount;
            frame.revision = stamp.version;
        }
        frame
    })
}

fn dispatch_toast(surface: u32, mount: u32, revision: u32) {
    Sessions::<ToastActions>::send(
        Stamp {
            surface,
            mount,
            version: revision,
        },
        |generation| {
            let generation = (*generation)?;
            Some(move |actions: ToastActions| {
                actions.0.state.invoke(generation, &*actions.0.allowed())
            })
        },
    );
}

#[module]
impl NotificationsPilot {
    pub fn toast(surface: u32, _cx: &mut ModuleCx) -> Memo<NotificationFrame> {
        toast_frame(surface)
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
        dispatch_toast(surface, mount, revision);
    }

    pub fn revert_picture_mode(mount: u32, revision: u32, _cx: &mut ModuleCx) {
        super::rate_match::choose(mount, revision, Answer::Revert);
    }

    pub fn keep_picture_mode(mount: u32, revision: u32, _cx: &mut ModuleCx) {
        super::rate_match::choose(mount, revision, Answer::Keep);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iptv_nav::Action as NavAction;
    use nsh_core::element::create_root;
    use std::cell::Cell;

    fn bind_toast(surface: usize, allowed: Signal<bool>) -> (Owner, Notice) {
        create_root(move || {
            let n = toast::mount(surface);
            let model = Toast {
                state: n,
                allowed: stored(Rc::new(move |_| allowed.get()) as ActionAllowed),
                size: Scale::new(),
            };
            Sessions::bind(surface, model, None);
            Sessions::bind(surface, ToastActions(model), None);
            n
        })
    }

    #[component]
    fn ToastActionFixture() -> impl IntoElement {
        let allowed_0 = signal(true);
        let allowed_1 = signal(true);
        let hits_0 = Rc::new(Cell::new(0u32));
        let hits_1 = Rc::new(Cell::new(0u32));

        let (owner_0, _notice_0) = bind_toast(0, allowed_0);
        let (owner_1, _notice_1) = bind_toast(1, allowed_1);

        toast::set_active(0);
        let h0 = Rc::clone(&hits_0);
        let _d0 = toast::notify_sports_watch(
            || "Game started".to_owned(),
            move || {
                h0.set(h0.get() + 1);
            },
        );
        let h1 = Rc::clone(&hits_1);
        let _d1 = toast::notify_action_on(1, "Game started", "Watch", move || {
            h1.set(h1.get() + 1);
        });

        let frame_0 = toast_frame(0);
        let frame_1 = toast_frame(1);
        let f0 = frame_0.get();
        let f1 = frame_1.get();
        assert_ne!(f0.mount, f1.mount);
        assert!(f0.button.as_ref().is_some_and(|b| !b.selected));

        // Paint-only focus change on surface 0 must NOT invalidate the action stamp.
        assert!(toast::sports_key(NavAction::MoveDown));
        let f0_focused = frame_0.get();
        assert!(f0_focused.button.as_ref().is_some_and(|b| b.selected));
        assert_eq!(
            (f0_focused.mount, f0_focused.revision),
            (f0.mount, f0.revision),
            "focus paint change must keep toast action revision stable"
        );

        // Cross-surface stamp (surface 0 with surface 1 mount/revision) is rejected.
        dispatch_toast(0, f1.mount, f1.revision);
        assert_eq!(hits_0.get(), 0);
        assert_eq!(hits_1.get(), 0);

        // Pre-focus stamp still invokes surface 0's live action.
        dispatch_toast(0, f0.mount, f0.revision);
        assert_eq!(hits_0.get(), 1);
        assert_eq!(hits_1.get(), 0);

        // Replacement toast mints a new revision; old stamp is rejected.
        let h0_next = Rc::clone(&hits_0);
        let _d0_next = toast::notify_sports_watch(
            || "Next game".to_owned(),
            move || {
                h0_next.set(h0_next.get() + 1);
            },
        );
        let f0_replaced = frame_0.get();
        assert_ne!(f0_replaced.revision, f0.revision);
        dispatch_toast(0, f0.mount, f0.revision);
        assert_eq!(hits_0.get(), 1);

        // Covering surface 0 rejects both old and pre-cover stamps without affecting surface 1.
        allowed_0.set(false);
        assert!(frame_0.get().button.is_none());
        dispatch_toast(0, f0_replaced.mount, f0_replaced.revision);
        assert_eq!(hits_0.get(), 1);

        // Uncovering surface 0 mints a fresh revision; pre-cover revision stays rejected.
        allowed_0.set(true);
        let f0_uncovered = frame_0.get();
        assert!(f0_uncovered.button.is_some());
        assert_ne!(f0_uncovered.revision, f0_replaced.revision);
        dispatch_toast(0, f0_replaced.mount, f0_replaced.revision);
        assert_eq!(hits_0.get(), 1);
        dispatch_toast(0, f0_uncovered.mount, f0_uncovered.revision);
        assert_eq!(hits_0.get(), 2);

        // Surface 1 remained isolated and still invokes cleanly.
        dispatch_toast(1, f1.mount, f1.revision);
        assert_eq!(hits_1.get(), 1);

        owner_1.dispose();
        owner_0.dispose();
        view().child(text("Toast actions checked"))
    }

    #[test]
    fn toast_action_survives_focus_paint_and_fences_stale_generation_cover_and_cross_surface() {
        let mut app = crate::test_support::headless::Headless::start_controlled(
            nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<ToastActionFixture>()),
        )
        .unwrap();
        app.wait_for("text:Toast actions checked").unwrap();
    }
}
