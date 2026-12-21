//! NSH transport only. One slot per supported surface, one lease per opening.
use crate::kit::facts::TouchHook;
use crate::screens::settings_view::model::{
    Model,
    contract::{Frame, Projection},
};
use nsh_core::prelude::*;

use super::session::{InputSource, Panel, Sessions, Stamp};

struct TextCommitRequests {
    slots: [Signal<u32>; crate::playback::player::SURFACES],
}
impl Default for TextCommitRequests {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| signal(0)),
        }
    }
}

fn commit_request(surface: usize) -> u32 {
    global::<TextCommitRequests>()
        .with_untracked(|r| r.slots.get(surface).copied())
        .map_or(0, |s| s.get())
}

/// Forwards hardware OK (`Action::Select`) to a mounted TSX text editor so it
/// commits its live draft instead of letting Rust commit a stale text buffer.
pub(crate) fn forward_text_ok(surface: usize) -> bool {
    let owns_text = Sessions::<Model>::inspect(surface, |p| p.frame.form == "text") == Some(true);
    if !owns_text {
        return false;
    }
    if let Some(slot) =
        global::<TextCommitRequests>().with_untracked(|r| r.slots.get(surface).copied())
    {
        slot.update(|n| *n = n.wrapping_add(1));
    }
    true
}

impl Panel for Model {
    type Projection = Projection;
    type Frame = Frame;
    fn visible(self) -> bool {
        Model::visible(self)
    }
    fn project(self) -> Projection {
        Model::project(self)
    }
    fn frame(p: &Projection, stamp: Stamp) -> Frame {
        Frame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            commit_request: commit_request(stamp.surface as usize),
            ..p.frame.clone()
        }
    }
}

pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) {
    Sessions::bind(surface, model, Some(touch))
}
#[derive(JsObject)]
pub struct Command {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
    pub input: String,
}

#[module]
pub struct SettingsBridge;
#[module]
impl SettingsBridge {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<Frame> {
        Sessions::<Model>::frame(surface)
    }
    pub fn send(command: Command, _cx: &mut ModuleCx) {
        command.dispatch(InputSource::Press);
    }
    // Input submission (Enter or IME) is not a pointer gesture.
    pub fn submit(command: Command, _cx: &mut ModuleCx) {
        command.dispatch(InputSource::Submit);
    }
}

impl Command {
    fn dispatch(self, source: InputSource) {
        let Command {
            surface,
            mount,
            version,
            action,
            input,
        } = self;
        Sessions::<Model>::dispatch(
            Stamp {
                surface,
                mount,
                version,
            },
            source,
            |p| p.resolve(action, input),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::fakes::settings as fake_settings;
    use crate::stores::ports::{BoxFuture, KeyboardPort, NoticePort, StoreNotice, TaskPort};
    use crate::stores::settings_screen::{RowId, SettingsStore};
    use iptv_presentation::settings::screen::Offer;
    use iptv_settings::Settings;
    use std::sync::Arc;

    #[derive(Clone, Default)]
    struct NoTasks;
    impl TaskPort for NoTasks {
        fn spawn(&self, _task: BoxFuture<()>) {}
    }
    struct Quiet;
    impl NoticePort for Quiet {
        fn notify(&self, _notice: StoreNotice) {}
    }
    impl KeyboardPort for Quiet {
        fn dismiss_keyboard(&self) {}
    }

    #[test]
    fn forward_text_ok_only_forwards_when_text_editor_is_active_on_that_surface() {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let (root, ()) = nsh_core::element::create_root(|| {
            // Unbound surface returns false.
            assert!(!forward_text_ok(0));

            let values = signal(Arc::new(Settings::default()));
            let port = fake_settings::FakeSettingsPort::new(values);
            port.offered
                .with(|o| o.push(("general.udp_proxy", Offer::Advanced)));
            let store = SettingsStore::new(port, NoTasks, Quiet, Quiet, fake_settings::hooks());
            store.open();
            let model = Model::mount(store);
            bind(0, model, crate::kit::facts::TouchHook::new(|| {}));
            let frame0 = Sessions::<Model>::frame(0);
            let frame1 = Sessions::<Model>::frame(1);

            // On "pages" (not "text"), hardware OK is not intercepted.
            assert_eq!(frame0.get().form, "pages");
            assert!(!forward_text_ok(0));
            assert_eq!(frame0.get().commit_request, 0);

            // Open text editor on surface 0: hardware OK forwards only on surface 0.
            let adv = store
                .pages_view()
                .0
                .iter()
                .position(|p| p.key == "advanced")
                .expect("advanced page");
            store.tap_page(adv);
            let row = store
                .rows_view()
                .into_iter()
                .find(|r| r.id == Some(RowId::Key("general.udp_proxy")))
                .expect("udp_proxy row");
            store.press_row(&row, None);

            assert_eq!(frame0.get().form, "text");
            assert!(!forward_text_ok(1));
            assert_eq!(frame1.get().commit_request, 0);
            assert!(forward_text_ok(0));
            assert_eq!(frame0.get().commit_request, 1);
            assert!(forward_text_ok(0));
            assert_eq!(frame0.get().commit_request, 2);

            // A deferred hardware submit must not apply after cancelling and
            // reopening the same row, even without reading an intermediate frame.
            let command = |frame: &Frame, action, input: &str| Command {
                surface: frame.surface,
                mount: frame.mount,
                version: frame.version,
                action,
                input: input.to_owned(),
            };
            let previous = frame0.get();
            command(&previous, previous.dismiss, "").dispatch(InputSource::Press);
            store.press_row(&row, None);
            command(&previous, previous.commit, "127.0.0.1:8081").dispatch(InputSource::Submit);
            let fresh = frame0.get();
            assert_eq!(fresh.form, "text", "late OK closed the replacement editor");
            assert_eq!(fresh.initial, previous.initial);
            assert!(forward_text_ok(0));
            command(&fresh, fresh.commit, "127.0.0.1:8080").dispatch(InputSource::Submit);
            command(&fresh, fresh.commit, "127.0.0.1:8082").dispatch(InputSource::Submit);
            assert_eq!(frame0.get().form, "pages");
            assert_eq!(
                values
                    .get()
                    .stored("general.udp_proxy", &iptv_settings::Target::Global),
                Some(&iptv_settings::Value::text("127.0.0.1:8080"))
            );
            assert_eq!(frame1.get().commit_request, 0);
        });
        root.dispose();
    }
}
