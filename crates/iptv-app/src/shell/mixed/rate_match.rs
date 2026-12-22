//! Picture-mode action identity is independent of countdown and focus paint.
use super::session::{Panel, Sessions, Stamp};
use crate::kit::facts::TouchHook;
use crate::playback::rate_match::Messages;
use iptv_presentation::rate_match::Answer;
use nsh_core::prelude::*;

#[derive(Clone, Copy)]
struct Actions {
    messages: Messages,
    shown: Memo<bool>,
    touch: TouchHook,
}

impl Panel for Actions {
    type Projection = Option<u64>;
    type Frame = Option<Stamp>;

    fn visible(self) -> bool {
        self.shown.get() && self.messages.trial().is_some()
    }

    fn project(self) -> Self::Projection {
        self.messages.trial()
    }

    fn frame(_: &Self::Projection, stamp: Stamp) -> Self::Frame {
        Some(stamp)
    }
}

pub(super) fn bind(messages: Messages, touch: TouchHook, shown: Memo<bool>) {
    Sessions::bind(
        0,
        Actions {
            messages,
            shown,
            touch,
        },
        None,
    );
}

pub(super) fn stamp() -> Memo<Option<Stamp>> {
    Sessions::<Actions>::frame(0)
}

pub(super) fn choose(mount: u32, revision: u32, answer: Answer) -> bool {
    Sessions::<Actions>::send(
        Stamp {
            surface: 0,
            mount,
            version: revision,
        },
        |serial| {
            let serial = (*serial)?;
            Some(move |model: Actions| {
                if !model.shown.get_untracked() || model.messages.trial() != Some(serial) {
                    return false;
                }
                model.touch.notify();
                model.messages.choose(serial, answer);
                true
            })
        },
    )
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

    type Scheduled = (u64, Box<dyn FnOnce()>);

    struct FakePort {
        now: Cell<u64>,
        timers: RefCell<Vec<Scheduled>>,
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
            let touches = Rc::new(Cell::new(0u32));
            let touch = {
                let touches = Rc::clone(&touches);
                TouchHook::new(move || touches.set(touches.get() + 1))
            };
            let port = FakePort::new();

            let (owner, (store, shown)) = create_root(|| {
                let store = RateMatchStore::new(PortHandle(Rc::clone(&port)));
                store.set_enabled(true);
                store.set_display(Some(display_modes(1)));
                let shown = signal(true);
                bind(Messages::new(store), touch, computed(move || shown.get()));
                (store, shown)
            });

            let messages = Messages::new(store);
            let action_stamp = stamp();
            let frame = move || {
                let stamp = action_stamp.get();
                (stamp, messages.mode(), messages.focus())
            };

            // 1. Open trial #1 (50 Hz -> mode 2).
            start_trial(store, &port, 1, 50.0, 2);
            let (stamp0, message, _) = frame();
            let stamp0 = stamp0.expect("open trial");
            assert!(message.contains("15 s"), "got: {message}");

            // Capture click stamp at 15 s, then let countdown tick twice (14 s, 13 s) and move focus.
            let captured_mount = stamp0.mount;
            let captured_rev = stamp0.version;
            port.advance(2_000);
            store.key(iptv_nav::Action::MoveRight);
            let (stamp2, message, focus) = frame();
            let stamp2 = stamp2.expect("trial stays open");
            assert!(message.contains("13 s"), "got: {message}");
            assert_eq!(focus, 1);
            assert_eq!(
                (stamp2.mount, stamp2.version),
                (captured_mount, captured_rev),
                "countdown ticks and focus moves must not invalidate the active trial stamp"
            );

            // A stale action revision never reaches touch or the matcher.
            assert!(!choose(captured_mount, captured_rev - 1, Answer::Revert));
            assert_eq!(touches.get(), 0);

            // Click captured at 15 s succeeds after 2 countdown ticks and keeps mode 2.
            assert!(choose(captured_mount, captured_rev, Answer::Keep));
            assert_eq!(touches.get(), 1);
            assert!(!store.prompt_open());
            assert!(frame().0.is_none());

            // Late duplicate callback after prompt closed is rejected before touch.
            assert!(!choose(captured_mount, captured_rev, Answer::Revert));
            assert_eq!(touches.get(), 1);

            // 2. Open replacement trial #2 (59.94 Hz -> mode 3): old callback from trial #1
            //    must be rejected before touch and must not revert trial #2.
            start_trial(store, &port, 2, 59.94, 3);
            let trial2 = frame().0.expect("replacement trial");
            assert!(trial2.version > captured_rev);
            assert!(
                !choose(captured_mount, captured_rev, Answer::Revert),
                "old callback from trial #1 must not apply to replacement trial #2"
            );
            assert_eq!(touches.get(), 1);
            assert!(store.prompt_open());

            // Covering the open trial retires its action even when the store's
            // prompt stays open. The uncovered frame must issue a fresh stamp.
            shown.set(false);
            assert!(!choose(trial2.mount, trial2.version, Answer::Revert));
            assert_eq!(touches.get(), 1);
            assert!(store.prompt_open());
            shown.set(true);
            let fresh = frame().0.expect("uncovered trial");
            assert!(fresh.version > trial2.version);
            assert!(!choose(trial2.mount, trial2.version, Answer::Revert));
            assert_eq!(touches.get(), 1);

            // Fresh Revert on trial #2 succeeds and requests display mode 2 (previous mode).
            assert!(choose(fresh.mount, fresh.version, Answer::Revert));
            assert_eq!(touches.get(), 2);
            assert!(!store.prompt_open());

            owner.dispose();
        });
        host.dispose();
    }
}
