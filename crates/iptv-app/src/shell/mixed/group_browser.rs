//! Window-local group picker. Highlight and scrolling live in the bundle.
//! An entry is committed only after resolving a command against the current catalog.
use super::session::{Panel, Sessions, Stamp};
use crate::kit::facts::TouchHook;
use crate::shell::group_browser::{Browser, GroupBrowserFrame, GroupInput, Snapshot};
use iptv_nav::Action;
use nsh_core::prelude::*;
#[derive(Clone, Debug, PartialEq, JsObject)]
pub struct GroupBrowserKey {
    pub surface: u32,
    pub mount: u32,
}
#[derive(JsObject)]
pub struct GroupCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub index: u32,
    pub options: bool,
    pub close: bool,
    pub keyboard: bool,
}

impl Panel for Browser {
    type Projection = Snapshot;
    type Frame = GroupBrowserFrame;
    fn visible(self) -> bool {
        Browser::visible(self)
    }
    fn project(self) -> Snapshot {
        Browser::project(self)
    }
    fn frame(p: &Snapshot, s: Stamp) -> GroupBrowserFrame {
        GroupBrowserFrame {
            surface: s.surface,
            mount: s.mount,
            version: s.version,
            ..p.frame.clone()
        }
    }
    fn paint(self, f: &mut GroupBrowserFrame) {
        f.inputs = self.inputs.get();
    }
}

fn dispatch(c: GroupCommand) {
    use super::session::InputSource;
    let stamp = Stamp {
        surface: c.surface,
        mount: c.mount,
        version: c.version,
    };
    Sessions::<Browser>::dispatch(
        stamp,
        if c.keyboard {
            InputSource::Submit
        } else {
            InputSource::Press
        },
        |p| {
            let projection = p.clone();
            Some(move |b: Browser| b.apply(&projection, c.index as usize, c.options, c.close))
        },
    );
}

#[module]
pub struct GroupBrowserPilot;
#[module]
impl GroupBrowserPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<GroupBrowserFrame> {
        Sessions::<Browser>::frame(surface)
    }
    pub fn send(command: GroupCommand, _cx: &mut ModuleCx) {
        dispatch(command)
    }
}

pub(crate) fn installed(surface: usize) -> bool {
    super::custom_surface("guide-backdrop")
        && super::surface_route(surface, |p| p.render_group_browser)
            .is_some_and(|p| p.get().is_some())
}

pub(crate) fn layer(
    surface: usize,
    touch: TouchHook,
    visible: Memo<bool>,
    mount: impl Fn() -> Browser + 'static,
) -> AnyElement {
    let Some(renderer) = super::surface_route(surface, |p| p.render_group_browser) else {
        return view().into_element();
    };
    dynamic(move || {
        if !visible.get() {
            return None;
        }
        let render = renderer.get()?;
        let browser = mount();
        Sessions::bind(surface, browser, Some(touch));
        let mount = Sessions::<Browser>::frame(surface as u32).with_untracked(|f| f.mount);
        Some(
            render
                .render(
                    format!("groups:{surface}:{mount}"),
                    GroupBrowserKey {
                        surface: surface as u32,
                        mount,
                    },
                )
                .absolute()
                .inset_0(),
        )
    })
    .into_element()
}

// Keep batched repeats in order. The input history belongs to this drawer mount.
pub(crate) fn key(surface: usize, action: Action) -> bool {
    let mut input = GroupInput {
        sequence: 0,
        step: 0,
        page: false,
        choose: false,
        options: false,
    };
    match action {
        Action::MoveUp | Action::PageUp => input.step = -1,
        Action::MoveDown | Action::PageDown => input.step = 1,
        Action::Select | Action::MoveRight => input.choose = true,
        Action::ShowMenu => input.options = true,
        _ => return false,
    }
    input.page = matches!(action, Action::PageUp | Action::PageDown);
    let f = Sessions::<Browser>::frame(surface as u32);
    let Some(stamp) = f.with_untracked(|f| {
        (f.mount != 0).then_some(Stamp {
            surface: f.surface,
            mount: f.mount,
            version: f.version,
        })
    }) else {
        return false;
    };
    Sessions::<Browser>::dispatch(stamp, super::session::InputSource::Submit, |_| {
        Some(move |b: Browser| {
            b.inputs.update(|keys| {
                input.sequence = keys.last().map_or(1, |k| k.sequence.wrapping_add(1));
                if keys.len() >= 32 {
                    keys.remove(0);
                }
                keys.push(input);
            });
            true
        })
    })
}
