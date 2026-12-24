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
    let owns_text =
        Sessions::<Model>::inspect(surface, |p| p.interactive && p.frame.form == "text")
            == Some(true);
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
    fn paint(self, frame: &mut Frame) {
        Model::paint_focus(self, frame);
    }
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

/// Whether this device offers a choice of layouts. `None` until its form is
/// known, so the bundle loads no layout that a TV must not show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LayoutsOffered(Option<bool>);

/// Tells the bundle whether this device offers the layouts. Call once in the
/// main window's root, after the device reports are set up: a bundle asks
/// before that root mounts.
pub(crate) fn follow_device() {
    let offered = global::<LayoutsOffered>();
    effect(move || {
        offered.set(LayoutsOffered(crate::kit::scale::known_tv().map(|tv| !tv)));
    });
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
    /// Whether this device offers a choice of layouts: `null` until its
    /// form is known, and `false` on a TV, which has the built-in layout only.
    pub fn layouts_offered(_cx: &mut ModuleCx) -> Memo<Option<bool>> {
        let offered = global::<LayoutsOffered>();
        computed(move || offered.get().0)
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
    use crate::stores::settings_screen::{
        EditorAction, RowId, SettingsStore, SharedWindowPort, SharedWindowState,
    };
    use iptv_presentation::settings::screen::Offer;
    use iptv_settings::{Settings, Value};
    use std::rc::Rc;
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

    fn command(frame: &Frame, action: u32, input: &str) -> Command {
        Command {
            surface: frame.surface,
            mount: frame.mount,
            version: frame.version,
            action,
            input: input.to_owned(),
        }
    }

    struct ConflictWindows {
        shared: Rc<SharedWindowState>,
        key: &'static str,
        owners: [Owner; 2],
        mixed: SettingsStore,
        native: SettingsStore,
        frame: Memo<Frame>,
    }

    impl ConflictWindows {
        fn new(page: &str, key: &'static str) -> Self {
            let shared = Rc::new(SharedWindowState::default());
            let make_window = |surface| {
                nsh_core::element::create_root(|| {
                    let store = SettingsStore::new(
                        SharedWindowPort(Rc::clone(&shared)),
                        NoTasks,
                        Quiet,
                        Quiet,
                        fake_settings::hooks(),
                    );
                    store.open();
                    let page = store.shown_pages().iter().position(|&p| p == page).unwrap();
                    store.tap_page(page);
                    bind(surface, Model::mount(store), TouchHook::new(|| {}));
                    store
                })
            };
            let (owner_a, mixed) = make_window(0);
            let (owner_b, native) = make_window(1);
            let frame = Sessions::<Model>::frame(0);
            let pages = frame.get_untracked();
            let row = pages
                .rows
                .iter()
                .find(|r| r.id == format!("row-{key}"))
                .unwrap();
            command(&pages, row.action, "").dispatch(InputSource::Press);
            native.tap_row(RowId::Key(key));
            Self {
                shared,
                key,
                owners: [owner_a, owner_b],
                mixed,
                native,
                frame,
            }
        }

        fn assert_committed(&self, value: &Value, revision: u64) {
            assert_eq!(&self.shared.settings.borrow().get(self.key).unwrap(), value);
            assert_eq!(
                self.shared
                    .key_revisions
                    .borrow()
                    .get(self.key)
                    .copied()
                    .unwrap_or(0),
                revision
            );
        }

        fn check_duplicate_and_retry(
            &self,
            stale: &Frame,
            action: impl Fn(&Frame) -> u32,
            input: &str,
            peer: Value,
            local: Value,
        ) {
            self.mixed.on_external_changed();
            self.assert_committed(&peer, 1);
            assert_eq!(
                self.frame.get_untracked().version,
                stale.version,
                "the first save still needs to report the conflict"
            );
            nsh_core::element::batch(|| {
                command(stale, action(stale), input).dispatch(InputSource::Press);
                self.assert_committed(&peer, 1);
                assert_eq!(self.shared.raw_notices.borrow().len(), 1);
                // No frame read or newer callback between the two deliveries.
                command(stale, action(stale), input).dispatch(InputSource::Press);
            });
            self.assert_committed(&peer, 1);
            assert_eq!(self.shared.raw_notices.borrow().len(), 1);
            let retry = self.frame.get_untracked();
            assert_eq!(retry.form, stale.form);
            assert!(retry.version > stale.version);
            assert_eq!(retry.mount, stale.mount);
            command(&retry, action(&retry), input).dispatch(InputSource::Press);
            self.assert_committed(&local, 2);
            assert_eq!(self.frame.get_untracked().form, "pages");
        }
    }

    impl Drop for ConflictWindows {
        fn drop(&mut self) {
            for owner in self.owners {
                owner.dispose();
            }
        }
    }

    #[test]
    fn duplicate_number_commit_cannot_overwrite_peer_after_conflict() {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let windows = ConflictWindows::new("general", "history.recent_count");
        windows.assert_committed(&Value::Int(10), 0);
        let initial = windows.frame.get_untracked();
        assert_eq!(initial.form, "number");
        command(&initial, initial.plus, "").dispatch(InputSource::Press);
        let stale = windows.frame.get_untracked();
        assert_ne!(stale.amount, initial.amount);
        assert_eq!(stale.amount, windows.mixed.number_editor().unwrap().shown);
        windows.native.editor_action(EditorAction::Step(10));
        windows.native.editor_action(EditorAction::Commit);
        assert!(windows.native.number_editor().is_none());
        windows.check_duplicate_and_retry(&stale, |f| f.commit, "", Value::Int(20), Value::Int(11));
    }

    #[test]
    fn duplicate_choice_pick_cannot_overwrite_peer_after_conflict() {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let windows = ConflictWindows::new("appearance", "appearance.selection_style");
        windows.assert_committed(&Value::choice("accent_fill"), 0);
        let stale = windows.frame.get_untracked();
        assert_eq!(stale.form, "choice");
        assert!(stale.options[0].active);
        windows.native.editor_action(EditorAction::Pick(1));
        windows.check_duplicate_and_retry(
            &stale,
            |f| f.options[0].action,
            "",
            Value::choice("neutral_fill"),
            Value::choice("accent_fill"),
        );
    }

    #[test]
    fn duplicate_unchanged_text_commit_cannot_overwrite_peer_after_conflict() {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let windows = ConflictWindows::new("appearance", "channels.strip_prefixes");
        windows.assert_committed(&Value::text(""), 0);
        let stale = windows.frame.get_untracked();
        assert_eq!(stale.form, "text");
        assert!(stale.initial.is_empty());
        // An unrelated peer update must not invalidate an unchanged text editor.
        windows.native.editor_action(EditorAction::Cancel);
        windows
            .native
            .tap_row(RowId::Key("channels.show_hidden_group_channels"));
        windows.mixed.on_external_changed();
        assert_eq!(windows.frame.get_untracked().version, stale.version);
        windows.native.tap_row(RowId::Key(windows.key));
        windows
            .native
            .editor_action(EditorAction::SetText("Peer".into()));
        windows.native.editor_action(EditorAction::Commit);
        windows.check_duplicate_and_retry(
            &stale,
            |f| f.commit,
            "",
            Value::text("Peer"),
            Value::text(""),
        );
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

    #[test]
    fn covered_settings_retains_frame_and_fences_stale_commands_and_text_ok() {
        let rt = nsh_core::element::Runtime::default();
        let _guard = rt.enter();
        let touches = Rc::new(std::cell::Cell::new(0usize));
        let touches_for_hook = Rc::clone(&touches);
        let (root, ()) = nsh_core::element::create_root(move || {
            let values = signal(Arc::new(Settings::default()));
            let port = fake_settings::FakeSettingsPort::new(values);
            port.offered
                .with(|o| o.push(("general.udp_proxy", Offer::Advanced)));
            let store = SettingsStore::new(port, NoTasks, Quiet, Quiet, fake_settings::hooks());
            let covered = signal(false);
            store.open();
            let model = Model::mount(store).with_cover(move || covered.get());
            bind(
                0,
                model,
                crate::kit::facts::TouchHook::new(move || {
                    touches_for_hook.set(touches_for_hook.get() + 1);
                }),
            );
            let frame0 = Sessions::<Model>::frame(0);

            // Uncovered Settings accepts legitimate non-covering actions.
            let initial = frame0.get();
            assert_eq!(initial.form, "pages");
            assert_ne!(initial.close, 0);
            let adv_page = initial
                .pages
                .iter()
                .find(|p| p.id == "page-advanced")
                .expect("advanced page item");
            command(&initial, adv_page.action, "").dispatch(InputSource::Press);
            assert_eq!(touches.get(), 1);

            let before_cover = frame0.get();
            assert_eq!(before_cover.form, "pages");
            let udp_row = before_cover
                .rows
                .iter()
                .find(|r| r.id == "row-general.udp_proxy")
                .expect("udp_proxy row");

            // Covering Settings (e.g. Parental PIN, Playlists, Recordings) retains
            // visual layout (form/rows/pages stay intact) while bumping version and
            // rejecting both pre-cover and while-covered commands.
            covered.set(true);
            let while_covered = frame0.get();
            assert_eq!(while_covered.form, "pages");
            assert_eq!(while_covered.title, before_cover.title);
            assert_eq!(while_covered.pages.len(), before_cover.pages.len());
            assert_eq!(while_covered.rows.len(), before_cover.rows.len());
            assert!(
                while_covered.version > before_cover.version,
                "covering must retire the pre-cover stamp version"
            );

            // Pre-cover stale close & row commands are rejected while covered.
            command(&before_cover, before_cover.close, "").dispatch(InputSource::Press);
            command(&before_cover, udp_row.action, "").dispatch(InputSource::Press);
            // Commands captured while covered are also rejected.
            command(&while_covered, while_covered.close, "").dispatch(InputSource::Press);
            assert!(store.is_open());
            assert_eq!(frame0.get().form, "pages");
            assert_eq!(touches.get(), 1, "fenced commands must not notify touch");

            // Uncovering bumps version again so pre-cover and while-covered stamps
            // stay permanently retired, while a fresh command succeeds.
            covered.set(false);
            let after_cover = frame0.get();
            assert!(
                after_cover.version > while_covered.version,
                "uncovering must mint a fresh version"
            );
            command(&before_cover, before_cover.close, "").dispatch(InputSource::Press);
            command(&while_covered, while_covered.close, "").dispatch(InputSource::Press);
            assert!(
                store.is_open(),
                "stale stamps must stay retired after uncover"
            );
            assert_eq!(touches.get(), 1);

            // Open Settings' own non-covering text editor; forward_text_ok works
            // uncovered, is fenced when covered, and resumes when uncovered.
            let fresh_row = after_cover
                .rows
                .iter()
                .find(|r| r.id == "row-general.udp_proxy")
                .expect("udp_proxy row after uncover");
            command(&after_cover, fresh_row.action, "").dispatch(InputSource::Press);
            assert_eq!(frame0.get().form, "text");
            assert!(forward_text_ok(0));

            // Even inside a single reactive batch where cover flips before any
            // intermediate frame read, stale submit must not commit.
            let text_before_cover = frame0.get();
            nsh_core::element::batch(|| {
                covered.set(true);
                assert!(!forward_text_ok(0));
                command(
                    &text_before_cover,
                    text_before_cover.commit,
                    "127.0.0.1:8080",
                )
                .dispatch(InputSource::Submit);
            });
            assert_eq!(
                values
                    .get()
                    .stored("general.udp_proxy", &iptv_settings::Target::Global),
                None,
                "batched cover must fence stale text submit"
            );
            assert_eq!(frame0.get().form, "text");

            covered.set(false);
            assert!(forward_text_ok(0));
            let text_after_cover = frame0.get();
            command(&text_after_cover, text_after_cover.dismiss, "").dispatch(InputSource::Press);
            let pages_final = frame0.get();
            assert_eq!(pages_final.form, "pages");
            command(&pages_final, pages_final.close, "").dispatch(InputSource::Press);
            assert!(!store.is_open());
        });
        root.dispose();
    }

    #[test]
    fn pointer_focus_paint_keeps_settings_command_stamp_and_preserves_cover_and_lock_fencing() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (root, ()) = nsh_core::element::create_root(|| {
            let shared = Rc::new(SharedWindowState::default());
            let input = signal(crate::Input::Keys);
            let covered = signal(false);
            let kit = crate::kit::facts::Kit::new(
                crate::kit::facts::ThemeFacts::new(signal(crate::theme::Theme::default())),
                crate::kit::facts::InputFacts::new(input),
            );
            let store = SettingsStore::new(
                SharedWindowPort(Rc::clone(&shared)),
                NoTasks,
                Quiet,
                Quiet,
                fake_settings::hooks(),
            );
            store.open();
            let page_idx = store
                .shown_pages()
                .iter()
                .position(|&p| p == "appearance")
                .expect("appearance page");
            store.tap_page(page_idx);
            bind(
                0,
                Model::mount(store)
                    .with_kit(kit)
                    .with_cover(move || covered.get()),
                TouchHook::new(|| {}),
            );
            let frame0 = Sessions::<Model>::frame(0);

            // 1. Pages form: keys_shown -> pointer repaints hint without bumping version,
            //    and a command stamped before pointer-down still opens the choice editor.
            let pages_keys = frame0.get();
            assert_eq!(pages_keys.form, "pages");
            let row = pages_keys
                .rows
                .iter()
                .find(|r| r.id == "row-appearance.accent")
                .expect("appearance.accent row");
            input.set(crate::Input::Pointer);
            let pages_ptr = frame0.get();
            assert_ne!(
                pages_ptr.hint, pages_keys.hint,
                "pointer paint must switch the pages hint text"
            );
            assert_eq!(
                pages_ptr.version, pages_keys.version,
                "keys_shown -> pointer paint must not invalidate the pages command stamp"
            );
            command(&pages_keys, row.action, "").dispatch(InputSource::Press);
            assert_eq!(
                frame0.get().form,
                "choice",
                "pre-pointer-down row click must still open its choice editor"
            );

            // 2. Choice editor: keys_shown -> pointer repaints message without bumping version,
            //    and pre-pointer-down dismiss still closes the editor.
            input.set(crate::Input::Keys);
            let ed_keys = frame0.get();
            assert_eq!(ed_keys.form, "choice");
            input.set(crate::Input::Pointer);
            let ed_ptr = frame0.get();
            assert_ne!(
                ed_ptr.message, ed_keys.message,
                "pointer paint must switch the editor hint message"
            );
            assert_eq!(
                ed_ptr.version, ed_keys.version,
                "keys_shown -> pointer paint must not invalidate the editor stamp"
            );
            command(&ed_keys, ed_keys.dismiss, "").dispatch(InputSource::Press);
            assert_eq!(
                frame0.get().form,
                "pages",
                "pre-pointer-down editor dismiss must still close the editor"
            );

            // 3. Semantic invalidation: cover and settings revision/lock change must still bump version and fence.
            let before_cover = frame0.get();
            covered.set(true);
            let while_covered = frame0.get();
            assert!(while_covered.version > before_cover.version);
            command(&before_cover, before_cover.close, "").dispatch(InputSource::Press);
            assert!(store.is_open(), "cover must still fence stale close");
            covered.set(false);
            let after_cover = frame0.get();
            assert!(after_cover.version > while_covered.version);

            crate::stores::settings_screen::SettingsPort::set_setting(
                &SharedWindowPort(Rc::clone(&shared)),
                "appearance.accent",
                Value::color("amber"),
            )
            .unwrap();
            store.refresh_screen();
            let refreshed = frame0.get();
            assert!(refreshed.version > after_cover.version);
            command(&after_cover, after_cover.close, "").dispatch(InputSource::Press);
            assert!(
                store.is_open(),
                "settings value/lock change must fence stale stamp"
            );
        });
        root.dispose();
    }
}
