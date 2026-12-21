//! Lifecycle of a TSX panel. Projected state includes private action identity.
//! Publish a new revision even if two different targets display identical text.
use crate::kit::facts::TouchHook;
use nsh_core::prelude::*;
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Stamp {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum InputSource {
    Press,
    Submit,
}

pub(super) trait Panel: Copy + 'static {
    type Projection: Clone + PartialEq + 'static;
    type Frame: Default + Clone + PartialEq + 'static;
    fn visible(self) -> bool;
    fn project(self) -> Self::Projection;
    fn frame(projection: &Self::Projection, stamp: Stamp) -> Self::Frame;
}

#[derive(Clone, Copy)]
struct Binding<M> {
    owner: Owner,
    model: M,
    touch: Option<TouchHook>,
    mount: u32,
}

struct Window<M: Panel> {
    active: Signal<Option<Binding<M>>>,
    snapshot: Memo<Option<(Stamp, M::Projection)>>,
    frame: Memo<M::Frame>,
}
impl<M: Panel> Window<M> {
    fn new(surface: usize) -> Self {
        let active = nsh_core::element::signal_with(
            None::<Binding<M>>,
            nsh_core::element::SignalEquals::Never,
        );
        let visible = computed(move || {
            let b = active
                .get()
                .filter(|b| b.owner.is_live() && b.model.visible())?;
            Some((b.mount, b.model.project()))
        });
        let revision = Cell::new(0u32);
        let snapshot = computed(move || {
            let (mount, projection) = visible.get()?;
            let version = next(&revision);
            Some((
                Stamp {
                    surface: surface as u32,
                    mount,
                    version,
                },
                projection,
            ))
        });
        let frame = computed(move || {
            snapshot.with(|p| match p {
                Some((stamp, projection)) => M::frame(projection, *stamp),
                None => M::Frame::default(),
            })
        });
        Self {
            active,
            snapshot,
            frame,
        }
    }
}

fn next(counter: &Cell<u32>) -> u32 {
    let value = counter
        .get()
        .checked_add(1)
        .expect("panel generation exhausted");
    counter.set(value);
    value
}

pub(super) struct Sessions<M: Panel> {
    slots: [Window<M>; crate::playback::player::SURFACES],
    mounts: Cell<u32>,
}
impl<M: Panel> Default for Sessions<M> {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(Window::new),
            mounts: Cell::new(0),
        }
    }
}
impl<M: Panel> Sessions<M> {
    pub(super) fn bind(surface: usize, model: M, touch: Option<TouchHook>) {
        let Some((active, mount)) = global::<Self>()
            .with_untracked(|s| s.slots.get(surface).map(|w| (w.active, next(&s.mounts))))
        else {
            return;
        };
        active.set(Some(Binding {
            owner: Owner::current(),
            model,
            touch,
            mount,
        }));
        cleanup(move || {
            if active.get_untracked().is_some_and(|b| b.mount == mount) {
                active.set(None);
            }
        });
    }
    pub(super) fn frame(surface: u32) -> Memo<M::Frame> {
        global::<Self>().with_untracked(|s| {
            s.slots
                .get(surface as usize)
                .map_or_else(|| computed(M::Frame::default), |w| w.frame)
        })
    }
    pub(super) fn inspect<R>(surface: usize, read: impl FnOnce(&M::Projection) -> R) -> Option<R> {
        let (active, snapshot) = global::<Self>()
            .with_untracked(|s| s.slots.get(surface).map(|w| (w.active, w.snapshot)))?;
        let b = active.get_untracked().filter(|b| b.owner.is_live())?;
        // Read the snapshot even when hidden. Otherwise a hide observed here
        // can coalesce with a reappearance without retiring the old version.
        snapshot.with_untracked(|p| {
            let (stamp, projection) = p.as_ref()?;
            (stamp.mount == b.mount && b.model.visible()).then(|| read(projection))
        })
    }
    #[cfg(any(test, feature = "mixed-screens"))]
    pub(super) fn send<F, R>(stamp: Stamp, resolve: impl FnOnce(&M::Projection) -> Option<F>) -> R
    where
        F: FnOnce(M) -> R,
        R: Default,
    {
        Self::dispatch(stamp, InputSource::Press, resolve)
    }

    pub(super) fn dispatch<F, R>(
        stamp: Stamp,
        source: InputSource,
        resolve: impl FnOnce(&M::Projection) -> Option<F>,
    ) -> R
    where
        F: FnOnce(M) -> R,
        R: Default,
    {
        // Release both signal borrows before applying an action. It may close
        // this window, or synchronously replace the screen and its binding.
        let Some((active, snapshot)) = global::<Self>().with_untracked(|s| {
            s.slots
                .get(stamp.surface as usize)
                .map(|w| (w.active, w.snapshot))
        }) else {
            return R::default();
        };
        let Some(b) = active
            .get_untracked()
            .filter(|b| b.mount == stamp.mount && b.owner.is_live())
        else {
            return R::default();
        };
        // As in inspect, observing a hidden binding must refresh its snapshot
        // before rejecting the input, including inside a reactive batch.
        let apply = snapshot.with_untracked(|p| {
            let (current, projection) = p.as_ref()?;
            if *current != stamp || !b.model.visible() {
                return None;
            }
            resolve(projection)
        });
        match apply {
            Some(apply) => b.owner.run(|| {
                if let (InputSource::Press, Some(touch)) = (source, b.touch) {
                    touch.notify();
                }
                apply(b.model)
            }),
            None => R::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Clone, Copy)]
    struct FakePanel {
        visible: Signal<bool>,
        covered: Memo<bool>,
        value: Signal<u32>,
    }

    #[derive(Clone, PartialEq, Debug, Default)]
    struct FakeFrame {
        stamp: Option<Stamp>,
        value: u32,
    }

    impl Panel for FakePanel {
        type Projection = u32;
        type Frame = FakeFrame;
        fn visible(self) -> bool {
            self.visible.get() && !self.covered.get()
        }
        fn project(self) -> u32 {
            self.value.get()
        }
        fn frame(projection: &u32, stamp: Stamp) -> FakeFrame {
            FakeFrame {
                stamp: Some(stamp),
                value: *projection,
            }
        }
    }

    fn run_in_runtime(body: impl FnOnce()) {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let (root, ()) = nsh_core::element::create_root(body);
        root.dispose();
    }

    fn visibility_fixture() -> (Owner, FakePanel, Signal<bool>, Memo<FakeFrame>) {
        let (owner, (panel, covered, frame)) = nsh_core::element::create_root(|| {
            let covered = signal(false);
            let panel = FakePanel {
                visible: signal(true),
                covered: computed(move || covered.get()),
                value: signal(10),
            };
            Sessions::bind(0, panel, None);
            (panel, covered, Sessions::<FakePanel>::frame(0))
        });
        (owner, panel, covered, frame)
    }

    fn send(stamp: Stamp) -> bool {
        Sessions::<FakePanel>::send(stamp, |_| Some(|_: FakePanel| true))
    }

    #[test]
    fn flushed_hide_and_observed_same_batch_hide_fence_old_commands() {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let (owner, panel, _covered, frame) = visibility_fixture();
        let first = frame.get_untracked().stamp.expect("open frame");
        assert!(send(first));

        // Separate reactive rounds, with no intermediate frame read.
        panel.visible.set(false);
        panel.visible.set(true);
        let reopened = frame.get_untracked().stamp.expect("reopened frame");
        assert!(reopened.version > first.version);
        assert!(!send(first));
        assert!(send(reopened));

        // A frame read inside the batch observes the hidden state explicitly.
        nsh_core::element::batch(|| {
            panel.visible.set(false);
            assert_eq!(frame.get_untracked(), FakeFrame::default());
            assert!(!send(reopened));
            panel.visible.set(true);
        });
        let latest = frame.get_untracked().stamp.expect("visible frame");
        assert!(latest.version > reopened.version);
        assert!(!send(reopened));
        assert!(send(latest));
        owner.dispose();
        assert_eq!(frame.get_untracked(), FakeFrame::default());
        assert!(!send(latest));
    }

    #[test]
    fn dispatch_observes_hidden_state_before_same_batch_reappearance() {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let (owner, _panel, covered, frame) = visibility_fixture();
        let first = frame.get_untracked().stamp.expect("open frame");
        nsh_core::element::batch(|| {
            covered.set(true);
            assert!(!send(first));
            covered.set(false);
        });
        let reopened = frame.get_untracked().stamp.expect("reopened frame");
        assert!(
            reopened.version > first.version,
            "dispatch observed the cover"
        );
        assert!(!send(first));
        assert!(send(reopened));
        owner.dispose();
    }

    #[test]
    fn inspect_observes_hidden_state_before_same_batch_reappearance() {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let (owner, panel, _covered, frame) = visibility_fixture();
        let first = frame.get_untracked().stamp.expect("open frame");
        nsh_core::element::batch(|| {
            panel.visible.set(false);
            assert_eq!(Sessions::<FakePanel>::inspect(0, |p| *p), None);
            panel.visible.set(true);
        });
        let latest = frame.get_untracked().stamp.expect("visible frame");
        assert!(latest.version > first.version, "inspect observed the hide");
        assert!(!send(first));
        assert_eq!(Sessions::<FakePanel>::inspect(0, |p| *p), Some(10));
        assert!(send(latest));
        owner.dispose();
    }

    #[cfg(feature = "mixed-pilot")]
    #[test]
    fn search_close_captured_before_observed_cover_cannot_close_uncovered_search() {
        use crate::screens::search_view::model::{Control, HeaderLayout, HeaderModel};
        use crate::stores::{
            fakes::search::{FakeSearchPort, hooks},
            ports::{BoxFuture, KeyboardPort, NoticePort, StoreNotice, TaskPort},
            search::{SearchRegistry, SearchStore},
            surfaces::SurfacesStore,
        };

        struct Quiet;
        impl TaskPort for Quiet {
            fn spawn(&self, _task: BoxFuture<()>) {}
        }
        impl NoticePort for Quiet {
            fn notify(&self, _notice: StoreNotice) {}
        }
        impl KeyboardPort for Quiet {
            fn dismiss_keyboard(&self) {}
        }

        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let (owner, (search, covered, touches, frame)) = nsh_core::element::create_root(|| {
            let search = SearchStore::new(
                0,
                SearchRegistry::new(),
                FakeSearchPort::default(),
                Quiet,
                Quiet,
                Quiet,
                SurfacesStore::new(),
                hooks(),
            );
            search.open();
            let covered = signal(false);
            let touches = signal(0);
            let model = HeaderModel::new(
                search,
                TouchHook::new(move || touches.update(|n| *n += 1)),
                computed(move || covered.get()),
                computed(|| true),
                computed(|| true),
                computed(|| HeaderLayout {
                    scale: 1.0,
                    button_text_size: 16.0,
                    caption_text_size: 15.0,
                    compact: false,
                }),
            );
            Sessions::bind(0, model, None);
            (search, covered, touches, Sessions::<HeaderModel>::frame(0))
        });
        let stamp = || {
            let f = frame.get_untracked();
            assert!(f.close.is_some());
            Stamp {
                surface: 0,
                mount: f.mount,
                version: f.revision,
            }
        };
        let close = |stamp| {
            Sessions::<HeaderModel>::send(stamp, |p| {
                let query_revision = p.as_ref()?.query_revision;
                Some(move |model: HeaderModel| model.dispatch(Control::Close, query_revision))
            });
        };
        let first = stamp();
        nsh_core::element::batch(|| {
            covered.set(true);
            close(first);
            assert!(search.is_open());
            assert_eq!(touches.get_untracked(), 0);
            covered.set(false);
        });
        close(first);
        assert!(search.is_open(), "the pre-cover command must be retired");
        assert_eq!(touches.get_untracked(), 0);
        close(stamp());
        assert!(!search.is_open());
        assert_eq!(touches.get_untracked(), 1);
        owner.dispose();
    }

    #[test]
    fn unobserved_same_batch_toggle_has_no_new_published_identity() {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let (owner, panel, _covered, frame) = visibility_fixture();
        let first = frame.get_untracked();
        nsh_core::element::batch(|| {
            panel.visible.set(false);
            panel.visible.set(true);
        });
        // Neither the projection nor the visibility seen by the reactive
        // graph changed. Transition history belongs to the feature's owner.
        assert_eq!(frame.get_untracked(), first);
        assert!(send(first.stamp.expect("open frame")));
        owner.dispose();
    }

    #[test]
    fn all_desktop_surfaces_bind_dispatch_and_guard_out_of_range_indices() {
        run_in_runtime(|| {
            let mut owners = Vec::new();
            let mut panels = Vec::new();
            for surface in 0..crate::playback::player::SURFACES {
                let (owner, panel) = nsh_core::element::create_root(|| {
                    let panel = FakePanel {
                        visible: signal(true),
                        covered: computed(|| false),
                        value: signal((surface as u32 + 1) * 10),
                    };
                    Sessions::bind(surface, panel, None);
                    panel
                });
                owners.push(owner);
                panels.push(panel);
            }

            // Out-of-range bind, frame, and send are safe no-ops.
            let (bad_owner, ()) = nsh_core::element::create_root(|| {
                let panel = FakePanel {
                    visible: signal(true),
                    covered: computed(|| false),
                    value: signal(999),
                };
                Sessions::bind(crate::playback::player::SURFACES, panel, None);
                Sessions::bind(usize::MAX, panel, None);
            });
            assert_eq!(
                untracked(|| Sessions::<FakePanel>::frame(
                    crate::playback::player::SURFACES as u32
                )
                .get()),
                FakeFrame::default()
            );
            assert_eq!(
                untracked(|| Sessions::<FakePanel>::frame(u32::MAX).get()),
                FakeFrame::default()
            );
            let bad_sent = Sessions::<FakePanel>::send(
                Stamp {
                    surface: crate::playback::player::SURFACES as u32,
                    mount: 1,
                    version: 1,
                },
                |_| Some(|_: FakePanel| true),
            );
            assert!(!bad_sent);
            bad_owner.dispose();

            // Every supported surface (0..SURFACES, including 2 and 3) dispatches independently.
            let log = Rc::new(RefCell::new(Vec::<u32>::new()));
            for (surface, panel) in panels.iter().enumerate() {
                let frame = untracked(|| Sessions::<FakePanel>::frame(surface as u32).get());
                let stamp = frame.stamp.expect("active frame");
                assert_eq!(stamp.surface, surface as u32);
                assert_eq!(frame.value, (surface as u32 + 1) * 10);
                let log_ref = Rc::clone(&log);
                let ok = Sessions::<FakePanel>::send(stamp, |&v| {
                    Some(move |m: FakePanel| {
                        log_ref.borrow_mut().push(v);
                        m.value.set(v + 1);
                        true
                    })
                });
                assert!(ok, "surface {surface} must dispatch");
                assert_eq!(
                    untracked(|| panel.value.get()),
                    (surface as u32 + 1) * 10 + 1
                );
            }
            assert_eq!(*log.borrow(), vec![10, 20, 30, 40]);

            for owner in owners {
                owner.dispose();
            }
        });
    }

    #[test]
    fn surface_reuse_fences_stale_mount_stale_version_and_late_cleanup() {
        run_in_runtime(|| {
            let surface = crate::playback::player::SURFACES - 1; // surface 3
            let touches = signal(0);
            let (first_owner, first_panel) = nsh_core::element::create_root(|| {
                let panel = FakePanel {
                    visible: signal(true),
                    covered: computed(|| false),
                    value: signal(100),
                };
                Sessions::bind(
                    surface,
                    panel,
                    Some(TouchHook::new(move || touches.update(|n| *n += 1))),
                );
                panel
            });
            let first_stamp = untracked(|| Sessions::<FakePanel>::frame(surface as u32).get())
                .stamp
                .expect("first frame");

            let accepted = |source| {
                Sessions::<FakePanel>::dispatch(first_stamp, source, |_| Some(|_: FakePanel| true))
            };
            assert!(accepted(InputSource::Press));
            assert_eq!(touches.get_untracked(), 1);
            assert!(accepted(InputSource::Submit));
            assert_eq!(
                touches.get_untracked(),
                1,
                "Enter must preserve keyboard focus"
            );

            // Advance revision on first opening; old version is rejected.
            first_panel.value.set(101);
            let updated_first = untracked(|| Sessions::<FakePanel>::frame(surface as u32).get())
                .stamp
                .expect("updated first frame");
            assert_ne!(updated_first.version, first_stamp.version);
            assert!(!Sessions::<FakePanel>::send(first_stamp, |_| {
                Some(|_: FakePanel| true)
            }));

            // Reopen a fresh window on the same surface before disposing the old one
            // (simulating overlapping/late cleanup).
            let (second_owner, second_panel) = nsh_core::element::create_root(|| {
                let panel = FakePanel {
                    visible: signal(true),
                    covered: computed(|| false),
                    value: signal(200),
                };
                Sessions::bind(surface, panel, None);
                panel
            });
            let second_stamp = untracked(|| Sessions::<FakePanel>::frame(surface as u32).get())
                .stamp
                .expect("second frame");
            assert_ne!(second_stamp.mount, updated_first.mount);

            // Late cleanup of the first owner must not clear the reopened binding.
            first_owner.dispose();
            assert!(!Sessions::<FakePanel>::send(updated_first, |_| {
                Some(|_: FakePanel| true)
            }));

            let ok = Sessions::<FakePanel>::send(second_stamp, |&v| {
                Some(move |m: FakePanel| {
                    m.value.set(v + 5);
                    true
                })
            });
            assert!(ok, "reopened window on surface {surface} remains active");
            assert_eq!(untracked(|| second_panel.value.get()), 205);

            second_owner.dispose();
            assert!(!Sessions::<FakePanel>::send(second_stamp, |_| {
                Some(|_: FakePanel| true)
            }));
        });
    }
}
