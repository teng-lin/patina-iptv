//! Keep Picture Mode display-trial prompt transport for opt-in TSX.
//! Countdown repaints (15 s -> 14 s -> ...) stay decoupled from the prompt
//! serial's action stamp so ticking never drops a valid click, while an
//! expired or replaced trial always rejects old callbacks before touch.

use super::session::{Panel, Sessions, Stamp};
use crate::playback::rate_match::{Model, Snapshot};
use iptv_presentation::rate_match::Answer;
use nsh_core::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, JsObject)]
pub struct RateMatchFrame {
    pub mount: u32,
    pub revision: u32,
    pub visible: bool,
    pub question: String,
    pub message: String,
    pub revert_label: String,
    pub keep_label: String,
    pub focus: u32,
}

#[derive(JsObject)]
pub struct RateMatchCommand {
    pub mount: u32,
    pub revision: u32,
    pub answer: String,
}

fn parse_answer(value: &str) -> Option<Answer> {
    match value {
        "revert" => Some(Answer::Revert),
        "keep" => Some(Answer::Keep),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct Actions(Model);

impl Panel for Model {
    type Projection = Option<Snapshot>;
    type Frame = RateMatchFrame;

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
        RateMatchFrame {
            visible: true,
            question: p.question.clone(),
            message: p.message.clone(),
            revert_label: p.revert_label.clone(),
            keep_label: p.keep_label.clone(),
            focus: p.focus as u32,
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
    // The model notifies touch only after validating the live prompt serial.
    Sessions::bind(0, model, None);
    Sessions::bind(0, Actions(model), None);
}

fn dispatch(command: RateMatchCommand) -> bool {
    let Some(choice) = parse_answer(&command.answer) else {
        return false;
    };
    Sessions::<Actions>::send(
        Stamp {
            surface: 0,
            mount: command.mount,
            version: command.revision,
        },
        |serial| {
            let serial = (*serial)?;
            Some(move |actions: Actions| actions.0.answer(serial, choice))
        },
    )
}

#[module]
pub struct RateMatchPilot;

#[module]
impl RateMatchPilot {
    pub fn frame(_cx: &mut ModuleCx) -> Memo<RateMatchFrame> {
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

    pub fn send(command: RateMatchCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::facts::TouchHook;
    use crate::stores::rate_match::{RateMatchPort, RateMatchStore};
    use iptv_presentation::rate_match::{
        Ack, Connection, Display, Hdr, Memory, Mode, Pacing, Preference, Scene, Source,
    };
    use nsh_core::element::{Runtime, create_root};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::time::Duration;

    struct FakePort {
        now: Cell<u64>,
        timers: RefCell<Vec<(u64, Box<dyn FnOnce()>)>>,
        requests: RefCell<Vec<(Option<u32>, u64)>>,
        announcements: Cell<u32>,
    }

    impl FakePort {
        fn new() -> Rc<Self> {
            Rc::new(Self {
                now: Cell::new(0),
                timers: RefCell::new(Vec::new()),
                requests: RefCell::new(Vec::new()),
                announcements: Cell::new(0),
            })
        }

        fn advance(&self, ms: u64) {
            let target = self.now.get() + ms;
            loop {
                let next_at = self
                    .timers
                    .borrow()
                    .iter()
                    .map(|(at, _)| *at)
                    .filter(|at| *at <= target)
                    .min();
                let Some(at) = next_at else {
                    self.now.set(target);
                    break;
                };
                self.now.set(at);
                let mut ready = Vec::new();
                let mut rest = Vec::new();
                for (due, cb) in self.timers.borrow_mut().drain(..) {
                    if due <= at {
                        ready.push(cb);
                    } else {
                        rest.push((due, cb));
                    }
                }
                *self.timers.borrow_mut() = rest;
                for cb in ready {
                    cb();
                }
            }
        }
    }

    struct PortHandle(Rc<FakePort>);

    impl RateMatchPort for PortHandle {
        fn now_ms(&self) -> u64 {
            self.0.now.get()
        }

        fn schedule_timeout(&self, duration: Duration, on_fire: Box<dyn FnOnce()>) {
            let due = self.0.now.get() + duration.as_millis() as u64;
            self.0.timers.borrow_mut().push((due, on_fire));
        }

        fn request_display_mode(&self, mode_id: Option<u32>, request_serial: u64) {
            self.0.requests.borrow_mut().push((mode_id, request_serial));
        }

        fn load_memory(&self) -> Option<Memory> {
            None
        }

        fn save_memory(&self, _memory: &Memory, _lasting: bool) {}

        fn announce_prompt(&self) {
            self.0.announcements.set(self.0.announcements.get() + 1);
        }
    }

    fn display_modes(active: u32) -> Display {
        let modes = vec![
            Mode {
                id: 1,
                width: 3840,
                height: 2160,
                hz: 29.970_029_830_932_617,
                hdr: None,
            },
            Mode {
                id: 2,
                width: 3840,
                height: 2160,
                hz: 50.0,
                hdr: None,
            },
            Mode {
                id: 3,
                width: 3840,
                height: 2160,
                hz: 59.940_059_661_865_234,
                hdr: None,
            },
        ];
        let active = modes
            .iter()
            .find(|m| m.id == active)
            .cloned()
            .expect("valid active mode id");
        Display {
            identity: Some("synthetic-tv".into()),
            connection: Connection::Direct,
            active,
            modes,
            preference: Preference::Always,
        }
    }

    fn start_trial(
        store: RateMatchStore,
        port: &FakePort,
        token: u64,
        hz: f64,
        expected_mode: u32,
    ) {
        store.set_source(Some(Source {
            token,
            channel: format!("ch-{token}"),
            eligible: true,
            height: Some(2160),
        }));
        store.set_scene(Scene {
            full_screen: true,
            multiview: false,
            focused_overlay: false,
            foreground: true,
        });
        store.pacing(Pacing {
            token,
            measured: Some(hz),
            hdr: Hdr::Sdr,
            speed: 1.0,
            clean: true,
            rendered: hz,
            presented: Some(hz),
            uneven_share: Some(0.0),
        });
        port.advance(8_000);
        let (mode_id, req_serial) = *port
            .requests
            .borrow()
            .last()
            .expect("display mode request emitted");
        assert_eq!(mode_id, Some(expected_mode));
        store.set_display(Some(display_modes(expected_mode)));
        store.acknowledged(req_serial, Ack::Applied, Some(expected_mode));
    }

    #[test]
    fn countdown_ticks_preserve_valid_click_and_replacement_rejects_old_callback() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let (host, ()) = create_root(|| {
            let visual = Sessions::<Model>::frame(0);
            let action_stamp = Sessions::<Actions>::frame(0);
            let frame = computed(move || {
                let mut f = visual.get();
                if let Some(stamp) = action_stamp.get() {
                    f.mount = stamp.mount;
                    f.revision = stamp.version;
                }
                f
            });

            let touches = Rc::new(Cell::new(0u32));
            let touch = {
                let touches = Rc::clone(&touches);
                TouchHook::new(move || touches.set(touches.get() + 1))
            };
            let port = FakePort::new();

            let (owner, store) = create_root(|| {
                let store = RateMatchStore::new(PortHandle(Rc::clone(&port)));
                store.set_enabled(true);
                store.set_display(Some(display_modes(1)));
                bind(Model::new(store, touch));
                store
            });

            // 1. Open trial #1 (50 Hz -> mode 2).
            start_trial(store, &port, 1, 50.0, 2);
            let f_t0 = frame.get();
            assert!(f_t0.visible);
            assert!(f_t0.message.contains("15 s"), "got: {}", f_t0.message);

            // Capture click stamp at 15 s, then let countdown tick twice (14 s, 13 s) and move focus.
            let captured_mount = f_t0.mount;
            let captured_rev = f_t0.revision;
            port.advance(2_000);
            store.key(iptv_nav::Action::MoveRight);
            let f_t2 = frame.get();
            assert!(f_t2.visible);
            assert!(f_t2.message.contains("13 s"), "got: {}", f_t2.message);
            assert_eq!(f_t2.focus, 1);
            assert_eq!(
                (f_t2.mount, f_t2.revision),
                (captured_mount, captured_rev),
                "countdown ticks and focus moves must not invalidate the active trial stamp"
            );

            // Invalid answer string is rejected before touch.
            assert!(!dispatch(RateMatchCommand {
                mount: captured_mount,
                revision: captured_rev,
                answer: "invalid".into(),
            }));
            assert_eq!(touches.get(), 0);

            // Click captured at 15 s succeeds after 2 countdown ticks and keeps mode 2.
            assert!(dispatch(RateMatchCommand {
                mount: captured_mount,
                revision: captured_rev,
                answer: "keep".into(),
            }));
            assert_eq!(touches.get(), 1);
            assert!(!store.prompt_open());
            assert!(!frame.get().visible);

            // Late duplicate callback after prompt closed is rejected before touch.
            assert!(!dispatch(RateMatchCommand {
                mount: captured_mount,
                revision: captured_rev,
                answer: "revert".into(),
            }));
            assert_eq!(touches.get(), 1);

            // 2. Open replacement trial #2 (59.94 Hz -> mode 3): old callback from trial #1
            //    must be rejected before touch and must not revert trial #2.
            start_trial(store, &port, 2, 59.94, 3);
            let f_trial2 = frame.get();
            assert!(f_trial2.visible);
            assert!(f_trial2.revision > captured_rev);
            assert!(
                !dispatch(RateMatchCommand {
                    mount: captured_mount,
                    revision: captured_rev,
                    answer: "revert".into(),
                }),
                "old callback from trial #1 must not apply to replacement trial #2"
            );
            assert_eq!(touches.get(), 1);
            assert!(store.prompt_open());

            // Fresh Revert on trial #2 succeeds and requests display mode 2 (previous mode).
            assert!(dispatch(RateMatchCommand {
                mount: f_trial2.mount,
                revision: f_trial2.revision,
                answer: "revert".into(),
            }));
            assert_eq!(touches.get(), 2);
            assert!(!store.prompt_open());

            owner.dispose();
        });
        host.dispose();
    }
}
