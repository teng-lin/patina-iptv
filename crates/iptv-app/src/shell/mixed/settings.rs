//! NSH transport only. One slot per supported surface, one lease per opening.
use crate::kit::facts::TouchHook;
use crate::screens::settings_view::model::{
    Model,
    pilot::{Frame, Projection},
};
use nsh_core::prelude::*;

#[derive(Clone, Copy)]
struct Binding {
    owner: Owner,
    model: Model,
    touch: TouchHook,
    mount: u32,
}

#[derive(Clone, Copy)]
struct Window {
    active: Signal<Option<Binding>>,
    snapshot: Memo<Projection>,
    frame: Memo<Frame>,
}

#[derive(JsObject)]
pub struct Command {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
    pub input: String,
}

impl Window {
    fn new(surface: usize) -> Self {
        let active =
            nsh_core::element::signal_with(None::<Binding>, nsh_core::element::SignalEquals::Never);
        let visible = computed(move || {
            let Some(b) = active
                .get()
                .filter(|b| b.owner.is_live() && b.model.visible())
            else {
                return Projection::default();
            };
            let mut p = b.model.project();
            p.frame.surface = surface as u32;
            p.frame.mount = b.mount;
            p
        });
        let revision = std::cell::Cell::new(0u32);
        let snapshot = computed(move || {
            let mut p = visible.get();
            revision.set(
                revision
                    .get()
                    .checked_add(1)
                    .expect("settings revision exhausted"),
            );
            p.frame.version = revision.get();
            p
        });
        let frame = computed(move || snapshot.with(|p| p.frame.clone()));
        Self {
            active,
            snapshot,
            frame,
        }
    }

    fn send(self, command: Command) {
        let Some(b) = self.active.get_untracked() else {
            return;
        };
        if b.mount != command.mount || !b.owner.is_live() || !b.model.visible() {
            return;
        }
        let apply = self.snapshot.with_untracked(|p| {
            if command.surface != p.frame.surface
                || command.version != p.frame.version
                || command.mount != p.frame.mount
            {
                return None;
            }
            p.resolve(command.action, command.input)
        });
        if let Some(apply) = apply {
            b.owner.run(|| {
                b.touch.notify();
                apply(b.model);
            });
        }
    }
}

struct Windows {
    slots: [Window; 2],
    next: std::cell::Cell<u32>,
}
impl Default for Windows {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(Window::new),
            next: Default::default(),
        }
    }
}

pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) {
    let (active, mount) = global::<Windows>().with_untracked(|w| {
        let mount = w
            .next
            .get()
            .checked_add(1)
            .expect("settings mount exhausted");
        w.next.set(mount);
        (w.slots[surface].active, mount)
    });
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

#[module]
pub struct SettingsPilot;
#[module]
impl SettingsPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<Frame> {
        global::<Windows>().with_untracked(|w| {
            w.slots
                .get(surface as usize)
                .map_or_else(|| computed(Frame::default), |s| s.frame)
        })
    }
    pub fn send(command: Command, _cx: &mut ModuleCx) {
        let window =
            global::<Windows>().with_untracked(|w| w.slots.get(command.surface as usize).copied());
        if let Some(window) = window {
            window.send(command);
        }
    }
}
