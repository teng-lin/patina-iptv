//! Desktop chooser rows. The store resolves and applies the original actions.

use super::session::{Panel, Sessions, Stamp};
use crate::shell::chooser::model::{ActionRows, ChooserChoice, ChooserModel, ChooserStyle};
use nsh_core::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, JsObject)]
pub struct ChooserFrame {
    pub surface: u32,
    pub mount: u32,
    pub revision: u32,
    pub rows: Vec<ChooserChoice>,
    pub row_height: f32,
    pub row_gap: f32,
    pub row_inset: f32,
    pub font_size: f32,
}

#[derive(Clone, Copy)]
struct Rows<const LEAVE: bool>(ChooserModel);

impl<const LEAVE: bool> Panel for Rows<LEAVE> {
    type Projection = (ChooserStyle, Vec<ChooserChoice>);
    type Frame = ChooserFrame;

    fn visible(self) -> bool {
        self.0.visible()
    }

    fn project(self) -> Self::Projection {
        self.0.rows::<LEAVE>()
    }

    fn frame((style, rows): &Self::Projection, _stamp: Stamp) -> Self::Frame {
        ChooserFrame {
            rows: rows.clone(),
            row_height: style.row_height,
            row_gap: style.row_gap,
            row_inset: style.row_inset,
            font_size: style.font_size,
            ..ChooserFrame::default()
        }
    }
}

// Row paint (for example the keyboard highlight disappearing on pointer
// down) must not retire a valid press. Only the available actions do that.
#[derive(Clone, Copy)]
struct Actions<const LEAVE: bool>(ChooserModel);

impl<const LEAVE: bool> Panel for Actions<LEAVE> {
    type Projection = ActionRows;
    type Frame = Option<Stamp>;

    fn visible(self) -> bool {
        self.0.visible()
    }

    fn project(self) -> Self::Projection {
        self.0.actions::<LEAVE>()
    }

    fn frame(_state: &Self::Projection, stamp: Stamp) -> Self::Frame {
        Some(stamp)
    }
}

pub(crate) fn bind<const LEAVE: bool>(surface: usize, model: ChooserModel) {
    Sessions::bind(surface, Rows::<LEAVE>(model), None);
    Sessions::bind(surface, Actions::<LEAVE>(model), None);
}

fn frame_for<const LEAVE: bool>(surface: u32) -> Memo<ChooserFrame> {
    let rows = Sessions::<Rows<LEAVE>>::frame(surface);
    let stamp = Sessions::<Actions<LEAVE>>::frame(surface);
    computed(move || {
        let Some(stamp) = stamp.get() else {
            return ChooserFrame::default();
        };
        let mut frame = rows.get();
        frame.surface = stamp.surface;
        frame.mount = stamp.mount;
        frame.revision = stamp.version;
        frame
    })
}

#[derive(JsObject)]
pub struct ChooserCommand {
    pub surface: u32,
    pub mount: u32,
    pub revision: u32,
    pub index: u32,
    pub leave: bool,
}

fn send<const LEAVE: bool>(command: ChooserCommand) {
    let index = command.index as usize;
    Sessions::<Actions<LEAVE>>::send(
        Stamp {
            surface: command.surface,
            mount: command.mount,
            version: command.revision,
        },
        |state| {
            let choice = state.resolve(index)?;
            Some(move |actions: Actions<LEAVE>| actions.0.select::<LEAVE>(choice))
        },
    );
}

#[module]
pub struct ChooserPilot;
#[module]
impl ChooserPilot {
    pub fn frame(surface: u32, leave: bool, _cx: &mut ModuleCx) -> Memo<ChooserFrame> {
        if leave {
            frame_for::<true>(surface)
        } else {
            frame_for::<false>(surface)
        }
    }

    pub fn select(command: ChooserCommand, _cx: &mut ModuleCx) {
        if command.leave {
            send::<true>(command);
        } else {
            send::<false>(command);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::facts::TouchHook;
    use crate::stores::{
        chooser::ChooserStore,
        fakes::{NoTasks, chooser},
    };
    use iptv_presentation::chooser::Kind;
    use nsh_core::element::{Runtime, create_root};

    fn no(frame: ChooserFrame) -> ChooserCommand {
        ChooserCommand {
            surface: frame.surface,
            mount: frame.mount,
            revision: frame.revision,
            index: 0,
            leave: true,
        }
    }

    type LeaveFixture = (ChooserStore, Signal<bool>, Signal<bool>, Memo<ChooserFrame>);

    fn leave_fixture(surface: usize) -> (Owner, LeaveFixture) {
        create_root(move || {
            let store = ChooserStore::new(
                chooser::FakeChooserPort::default(),
                NoTasks,
                chooser::hooks(),
            );
            let keys = signal(true);
            let replace_on_touch = signal(false);
            let touch = TouchHook::new(move || {
                if replace_on_touch.get_untracked() {
                    store.close_silent();
                    store.open(Kind::Leave);
                }
            });
            bind::<true>(
                surface,
                ChooserModel {
                    store,
                    touch,
                    shown: computed(move || store.is_open(true)),
                    covered: computed(|| false),
                    style: computed(move || ChooserStyle {
                        keys_shown: keys.get(),
                        row_height: 48.0,
                        row_gap: 1.0,
                        row_inset: 14.0,
                        font_size: 18.0,
                    }),
                },
            );
            (
                store,
                keys,
                replace_on_touch,
                frame_for::<true>(surface as u32),
            )
        })
    }

    #[test]
    fn leave_commands_are_fenced_by_window_and_opening_but_not_by_paint() {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, (store, keys, replace_on_touch, frame)) = leave_fixture(1);
        let (peer_owner, (peer, _, _, peer_frame)) = leave_fixture(2);
        store.open(Kind::Leave);
        let first = frame.get();
        store.close_silent();
        store.open(Kind::Leave);
        let second = frame.get();
        assert_ne!(first.revision, second.revision);
        assert_eq!(first.rows, second.rows);
        send::<true>(no(first));
        assert!(store.is_open(true));

        peer.open(Kind::Leave);
        let peer_opening = peer_frame.get();
        assert_eq!(second.rows, peer_opening.rows);
        let mut wrong_window = no(second.clone());
        wrong_window.surface = peer_opening.surface;
        send::<true>(wrong_window);
        assert_eq!(peer_frame.get().mount, peer_opening.mount);
        assert!(store.is_open(true) && peer.is_open(true));

        send::<true>(no(peer_opening));
        assert!(store.is_open(true));
        assert!(!peer.is_open(true));
        peer_owner.dispose();

        keys.set(false);
        let pointer = frame.get();
        assert_eq!(pointer.revision, second.revision);
        assert!(second.rows[0].focused && !pointer.rows[0].focused);
        replace_on_touch.set(true);
        send::<true>(no(second));
        assert!(
            store.is_open(true),
            "the press must not dismiss the opening created by touch"
        );
        replace_on_touch.set(false);
        send::<true>(no(frame.get()));
        assert!(!store.is_open(true));
        owner.dispose();
    }
}
