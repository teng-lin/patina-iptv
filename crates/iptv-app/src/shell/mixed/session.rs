//! Lifecycle of a TSX panel. Projected state includes private action identity.
//! Publish a new revision even if two different targets display identical text.
use crate::kit::facts::TouchHook;
use nsh_core::prelude::*;
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Stamp {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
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
    slots: [Window<M>; 2],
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
        let (active, mount) =
            global::<Self>().with_untracked(|s| (s.slots[surface].active, next(&s.mounts)));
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
    pub(super) fn send<F, R>(stamp: Stamp, resolve: impl FnOnce(&M::Projection) -> Option<F>) -> R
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
            .filter(|b| b.mount == stamp.mount && b.owner.is_live() && b.model.visible())
        else {
            return R::default();
        };
        let apply = snapshot.with_untracked(|p| {
            let (current, projection) = p.as_ref()?;
            if *current != stamp {
                return None;
            }
            resolve(projection)
        });
        match apply {
            Some(apply) => b.owner.run(|| {
                if let Some(touch) = b.touch {
                    touch.notify();
                }
                apply(b.model)
            }),
            None => R::default(),
        }
    }
}
