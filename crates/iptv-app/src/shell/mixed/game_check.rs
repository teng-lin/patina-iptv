//! Game Check ("Is this…?") playback overlay transport for opt-in TSX.
//! Visual repaints (focus/layout) stay decoupled from question-serial action
//! identity so a valid click is never lost across repaints while an old
//! callback can never answer a replacement or covered question.

use super::session::{Panel, Sessions, Stamp};
use crate::playback::game_check::{Answer, Model, Snapshot};
use nsh_core::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct GameCheckFrame {
    pub hint: bool,
    pub matchday: bool,
    pub find_label: String,
    pub mount: u32,
    pub revision: u32,
    pub visible: bool,
    pub stacked: bool,
    pub caption: String,
    pub question: String,
    pub explanation: String,
    pub listing: String,
    pub save_note: String,
    pub later_label: String,
    pub yes_label: String,
    pub no_label: String,
    pub focus: String,
    pub show_focus: bool,
    pub width: f32,
    pub max_width: f32,
    pub margin_right: f32,
    pub margin_bottom: f32,
}

#[derive(JsObject)]
pub struct GameCheckCommand {
    pub mount: u32,
    pub revision: u32,
    pub answer: String,
}

fn focus_name(answer: Answer) -> &'static str {
    match answer {
        Answer::Later => "later",
        Answer::Yes => "yes",
        Answer::No => "no",
    }
}

fn parse_answer(value: &str) -> Option<Answer> {
    match value {
        "later" => Some(Answer::Later),
        "yes" => Some(Answer::Yes),
        "no" => Some(Answer::No),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct Actions(Model);

impl Panel for Model {
    type Projection = Option<Snapshot>;
    type Frame = GameCheckFrame;

    fn visible(self) -> bool {
        Model::visible(self)
    }

    fn project(self) -> Self::Projection {
        self.snapshot()
    }

    fn frame(p: &Self::Projection, _stamp: Stamp) -> Self::Frame {
        let Some(p) = p else {
            return Self::Frame::default();
        };
        GameCheckFrame {
            visible: true,
            hint: p.hint,
            matchday: crate::kit::layout::sports_matchday(),
            stacked: p.stacked,
            caption: p.caption.clone(),
            question: p.question.clone(),
            explanation: p.explanation.clone(),
            listing: p.listing.clone(),
            save_note: p.save_note.clone(),
            later_label: p.later_label.clone(),
            yes_label: p.yes_label.clone(),
            no_label: p.no_label.clone(),
            find_label: if crate::kit::layout::sports_spotlight() {
                crate::kit::i18n::tr("Find channels").into()
            } else {
                String::new()
            },
            focus: focus_name(p.focus).to_owned(),
            show_focus: p.show_focus,
            width: p.width,
            max_width: p.max_width,
            margin_right: p.margin_right,
            margin_bottom: p.margin_bottom,
            ..Self::Frame::default()
        }
    }
}

impl Panel for Actions {
    type Projection = Option<u64>;
    type Frame = Option<Stamp>;

    fn visible(self) -> bool {
        self.0.visible()
    }

    fn project(self) -> Self::Projection {
        self.0.serial()
    }

    fn frame(_: &Self::Projection, stamp: Stamp) -> Self::Frame {
        Some(stamp)
    }
}

pub(crate) fn bind(model: Model) {
    // The model notifies touch only after validating the live question serial.
    Sessions::bind(0, model, None);
    Sessions::bind(0, Actions(model), None);
}

fn dispatch(command: GameCheckCommand) -> bool {
    let choice = parse_answer(&command.answer);
    let expand = command.answer == "expand";
    if choice.is_none() && !expand && command.answer != "find" {
        return false;
    }
    Sessions::<Actions>::send(
        Stamp {
            surface: 0,
            mount: command.mount,
            version: command.revision,
        },
        |serial| {
            let serial = (*serial)?;
            Some(move |actions: Actions| match choice {
                Some(answer) => actions.0.answer(serial, answer),
                None if expand => actions.0.expand(serial),
                None => actions.0.find_channels(serial),
            })
        },
    )
}

#[module]
pub struct GameCheckPilot;

#[module]
impl GameCheckPilot {
    pub fn frame(_cx: &mut ModuleCx) -> Memo<GameCheckFrame> {
        let visual = Sessions::<Model>::frame(0);
        let action_stamp = Sessions::<Actions>::frame(0);
        computed(move || {
            let mut frame = visual.get();
            if let Some(stamp) = action_stamp.get() {
                frame.mount = stamp.mount;
                frame.revision = stamp.version;
            }
            frame
        })
    }

    pub fn send(command: GameCheckCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::element::{Runtime, create_root};
    use std::cell::RefCell;
    use std::rc::Rc;

    type Answers = Rc<RefCell<Vec<(u64, Answer)>>>;

    #[derive(Clone, Copy)]
    struct FakeGameCheck {
        serial: Signal<Option<u64>>,
        focus: Signal<Answer>,
        answers: Stored<Answers>,
        touches: Stored<Rc<RefCell<u32>>>,
    }

    #[derive(Clone, Copy)]
    struct FakeActions(FakeGameCheck);

    impl Panel for FakeGameCheck {
        type Projection = Option<(u64, Answer)>;
        type Frame = GameCheckFrame;

        fn visible(self) -> bool {
            self.serial.get().is_some()
        }

        fn project(self) -> Self::Projection {
            Some((self.serial.get()?, self.focus.get()))
        }

        fn frame(p: &Self::Projection, _stamp: Stamp) -> Self::Frame {
            let Some((_, focus)) = p else {
                return GameCheckFrame::default();
            };
            GameCheckFrame {
                visible: true,
                focus: focus_name(*focus).to_owned(),
                ..GameCheckFrame::default()
            }
        }
    }

    impl Panel for FakeActions {
        type Projection = Option<u64>;
        type Frame = Option<Stamp>;

        fn visible(self) -> bool {
            self.0.serial.get().is_some()
        }

        fn project(self) -> Self::Projection {
            self.0.serial.get()
        }

        fn frame(_: &Self::Projection, stamp: Stamp) -> Self::Frame {
            Some(stamp)
        }
    }

    #[test]
    fn answer_parsing_rejects_unknown_strings() {
        assert_eq!(parse_answer("later"), Some(Answer::Later));
        assert_eq!(parse_answer("yes"), Some(Answer::Yes));
        assert_eq!(parse_answer("no"), Some(Answer::No));
        assert_eq!(parse_answer(""), None);
        assert_eq!(parse_answer("Yes"), None);
        assert_eq!(parse_answer("keep"), None);
    }

    #[test]
    fn focus_repaint_keeps_valid_click_while_replacement_or_cover_rejects_old_callback() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let (host, ()) = create_root(|| {
            let visual = Sessions::<FakeGameCheck>::frame(0);
            let action_stamp = Sessions::<FakeActions>::frame(0);
            let frame = computed(move || {
                let mut f = visual.get();
                if let Some(stamp) = action_stamp.get() {
                    f.mount = stamp.mount;
                    f.revision = stamp.version;
                }
                f
            });

            let answers = Rc::new(RefCell::new(Vec::<(u64, Answer)>::new()));
            let touches = Rc::new(RefCell::new(0u32));

            let (owner, (serial_sig, focus_sig)) = create_root(|| {
                let serial = signal(Some(1u64));
                let focus = signal(Answer::Later);
                let model = FakeGameCheck {
                    serial,
                    focus,
                    answers: stored(Rc::clone(&answers)),
                    touches: stored(Rc::clone(&touches)),
                };
                Sessions::bind(0, model, None);
                Sessions::bind(0, FakeActions(model), None);
                (serial, focus)
            });

            let send = |mount: u32, revision: u32, choice: Answer| -> bool {
                Sessions::<FakeActions>::send(
                    Stamp {
                        surface: 0,
                        mount,
                        version: revision,
                    },
                    |s| {
                        let s = (*s)?;
                        Some(move |a: FakeActions| {
                            if a.0.serial.get_untracked() != Some(s) {
                                return false;
                            }
                            a.0.touches.with(|t| *t.borrow_mut() += 1);
                            a.0.answers.with(|v| v.borrow_mut().push((s, choice)));
                            true
                        })
                    },
                )
            };

            let f1 = frame.get();
            assert!(f1.visible);
            assert_eq!(f1.focus, "later");

            // Focus repaint changes visual frame without bumping action revision.
            focus_sig.set(Answer::Yes);
            let f2 = frame.get();
            assert_eq!(f2.focus, "yes");
            assert_eq!(
                (f2.mount, f2.revision),
                (f1.mount, f1.revision),
                "focus repaint must not invalidate the active question stamp"
            );
            assert!(send(f1.mount, f1.revision, Answer::Yes));
            assert_eq!(*answers.borrow(), vec![(1, Answer::Yes)]);
            assert_eq!(*touches.borrow(), 1);

            // Replacement question (serial 2) advances revision and rejects old serial 1 callback.
            serial_sig.set(Some(2));
            let f3 = frame.get();
            assert!(f3.revision > f1.revision);
            assert!(
                !send(f1.mount, f1.revision, Answer::No),
                "old callback from serial 1 must not apply to replacement serial 2"
            );
            assert_eq!(answers.borrow().len(), 1);
            assert_eq!(*touches.borrow(), 1);

            // Covered / hidden question rejects stale callback before touch.
            serial_sig.set(None);
            assert!(!frame.get().visible);
            assert!(!send(f3.mount, f3.revision, Answer::Yes));
            assert_eq!(*touches.borrow(), 1);

            owner.dispose();
        });
        host.dispose();
    }
}
