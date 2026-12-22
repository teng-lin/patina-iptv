//! NSH transport for the Playlists mixed-pilot header and main action group.
//!
//! One slot on the main surface, one mount lease per opening. Commands are
//! resolved strictly against the `(surface, mount, version)` projection that
//! emitted them and are rejected when a sheet, editor, or covering overlay is up.

use crate::kit::facts::TouchHook;
use crate::library_ui::playlists_view::model::{Model, PlaylistsFrame as Frame, Projection};
use nsh_core::prelude::*;

use super::session::{Panel, Sessions, Stamp};

#[derive(JsObject)]
pub struct PlaylistsCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
}

impl Panel for Model {
    type Projection = Projection;
    type Frame = Frame;
    fn visible(self) -> bool {
        Model::visible(self)
    }
    fn project(self) -> Self::Projection {
        Model::project(self)
    }
    fn frame(p: &Self::Projection, stamp: Stamp) -> Self::Frame {
        Frame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..p.frame.clone()
        }
    }
}

pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) {
    Sessions::bind(surface, model, Some(touch));
}

fn dispatch(command: PlaylistsCommand) {
    let PlaylistsCommand {
        surface,
        mount,
        version,
        action,
    } = command;
    Sessions::<Model>::send(
        Stamp {
            surface,
            mount,
            version,
        },
        |p| p.resolve(action),
    )
}

#[module]
pub struct PlaylistsPilot;

#[module]
impl PlaylistsPilot {
    pub fn frame(surface: u32, _cx: &mut ModuleCx) -> Memo<Frame> {
        Sessions::<Model>::frame(surface)
    }
    pub fn send(command: PlaylistsCommand, _cx: &mut ModuleCx) {
        dispatch(command);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::BTreeMap;
    use std::rc::Rc;

    use iptv_library::{Playlist, SourceId};
    use iptv_presentation::library::playlists::Item;
    use iptv_providers::model::SourceKind;
    use nsh_core::element::{Runtime, create_root};
    use nsh_core::prelude::*;

    use super::{Frame, Model, PlaylistsCommand, Sessions, bind, dispatch};
    use crate::kit::facts::{InputFacts, Kit, ThemeFacts, TouchHook};
    use crate::kit::playlists_words::PlaylistActivity;
    use crate::stores::fakes::playlists::{FakePlaylistsPort, FakePlaylistsState};
    use crate::stores::playlists::{LibrarySync, PlaylistsHooks, PlaylistsStore};
    use crate::stores::ports::{BoxFuture, KeyboardPort, TaskPort};

    #[derive(Clone, Default)]
    struct ReadyTasks;
    impl TaskPort for ReadyTasks {
        fn spawn(&self, mut task: BoxFuture<()>) {
            let waker = std::task::Waker::noop();
            let mut cx = std::task::Context::from_waker(waker);
            let _ = task.as_mut().poll(&mut cx);
        }
    }

    struct NoKeyboard;
    impl KeyboardPort for NoKeyboard {
        fn dismiss_keyboard(&self) {}
    }

    fn sample_playlist(id: i64, name: &str) -> Playlist {
        Playlist {
            incarnation: format!("inc-{id}"),
            policy: Default::default(),
            id: SourceId(id),
            name: name.into(),
            kind: SourceKind::M3u,
            channels: 10,
            has_movies: false,
            has_series: false,
            movies_failed: None,
            series_failed: None,
            updated_at: None,
            failed: None,
            guides: Vec::new(),
            guide_failed: false,
            user_agent: None,
            from_file: false,
            linked: false,
        }
    }

    fn current_frame(surface: usize) -> Frame {
        Sessions::<Model>::frame(surface as u32).get()
    }

    #[test]
    fn playlists_pilot_actions_preserve_pending_refresh_and_reject_stale_or_covered_commands() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let state = Rc::new(FakePlaylistsState::default());
        state
            .playlists
            .borrow_mut()
            .push(sample_playlist(1, "Alpha"));
        state
            .playlists
            .borrow_mut()
            .push(sample_playlist(2, "Beta"));
        let touches = Rc::new(Cell::new(0usize));
        let t_hook = Rc::clone(&touches);

        let (owner, (store, covered)) = create_root(|| {
            let s1 = Rc::clone(&state);
            let s2 = Rc::clone(&state);
            let store = PlaylistsStore::new(
                FakePlaylistsPort {
                    state: Rc::clone(&state),
                },
                ReadyTasks,
                NoKeyboard,
                PlaylistsHooks {
                    request_settings_access: Rc::new(|done| done()),
                    settings_guarded: Rc::new(|done| done()),
                    picks_files: Rc::new(|| true),
                    wizard_is_open: Rc::new(|| false),
                    open_add_wizard: Rc::new(move || s1.add_opened.set(s1.add_opened.get() + 1)),
                    open_custom_groups: Rc::new(|_| {}),
                    open_epg_sources: Rc::new(|_| {}),
                    open_organization: Rc::new(|_| {}),
                    open_playlist_order: Rc::new(|_| {}),
                    return_to_browse: Rc::new(move || {
                        s2.returned_to_browse.set(s2.returned_to_browse.get() + 1)
                    }),
                },
            );
            let covered = signal(false);
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(crate::Input::Pointer)),
            );
            let model = Model::mount(store, kit, move || covered.get());
            let touch = TouchHook::new(move || t_hook.set(t_hook.get() + 1));
            bind(0, model, touch);
            (store, covered)
        });

        store.sync_library(LibrarySync {
            shown: Some(SourceId(1)),
            all: false,
            activity: BTreeMap::new(),
        });
        store.open();

        let initial = current_frame(0);
        assert!(initial.open);
        assert!(!initial.covered);
        assert_eq!(initial.playlist_count, 2);
        assert_eq!(initial.refreshing_count, 0);
        let add_btn = initial
            .actions
            .iter()
            .find(|a| a.id == "playlists-action-add")
            .expect("Add playlist action present");
        let refresh_btn = initial
            .actions
            .iter()
            .find(|a| a.id == "playlists-action-refresh-all")
            .expect("Refresh all action present");
        assert!(
            initial
                .actions
                .iter()
                .any(|a| a.id == "playlists-action-all")
        );

        // Positive: Add playlist dispatches to PlaylistsStore.
        dispatch(PlaylistsCommand {
            surface: initial.surface,
            mount: initial.mount,
            version: initial.version,
            action: add_btn.action,
        });
        assert_eq!(state.add_opened.get(), 1);
        assert_eq!(touches.get(), 1);

        // Pending refresh bumps version; stale pre-refresh command must be rejected,
        // while fresh action callbacks continue working during the pending operation.
        let mut activity = BTreeMap::new();
        activity.insert(SourceId(1), PlaylistActivity::Running(None));
        store.sync_library(LibrarySync {
            shown: Some(SourceId(1)),
            all: false,
            activity,
        });
        let during_refresh = current_frame(0);
        assert_eq!(during_refresh.refreshing_count, 1);
        assert!(during_refresh.version > initial.version);

        // Stale negative control: old version must be ignored.
        dispatch(PlaylistsCommand {
            surface: initial.surface,
            mount: initial.mount,
            version: initial.version,
            action: add_btn.action,
        });
        assert_eq!(
            state.add_opened.get(),
            1,
            "stale pre-refresh action must be ignored"
        );

        // Fresh callback preserved during pending refresh.
        let fresh_add = during_refresh
            .actions
            .iter()
            .find(|a| a.id == "playlists-action-add")
            .unwrap()
            .action;
        dispatch(PlaylistsCommand {
            surface: during_refresh.surface,
            mount: during_refresh.mount,
            version: during_refresh.version,
            action: fresh_add,
        });
        assert_eq!(state.add_opened.get(), 2);

        // Covered negative control (external overlay): commands rejected even with current version.
        covered.set(true);
        let when_covered = current_frame(0);
        assert!(when_covered.covered);
        dispatch(PlaylistsCommand {
            surface: when_covered.surface,
            mount: when_covered.mount,
            version: when_covered.version,
            action: when_covered.close,
        });
        assert!(store.is_open(), "covered Close must not close Playlists");

        // Sheet-open modal isolation: Layer::Actions projects sheet_kind="actions" with
        // no header Close action, so stale list-level Close cannot close Playlists, while
        // sheet Dismiss returns cleanly to Layer::List.
        covered.set(false);
        store.tap(Item::Playlist(SourceId(1)));
        let sheet_open = current_frame(0);
        assert_eq!(sheet_open.sheet_kind, "actions");
        assert_eq!(sheet_open.close, 0);
        assert!(sheet_open.actions.is_empty());
        assert!(!sheet_open.sheet_actions.is_empty());
        assert!(sheet_open.sheet_dismiss > 0);
        dispatch(PlaylistsCommand {
            surface: initial.surface,
            mount: initial.mount,
            version: initial.version,
            action: initial.close,
        });
        assert!(
            store.is_open(),
            "stale list Close must not close while sheet is open"
        );

        // Trigger Delete from the actions sheet -> transitions to Confirm sheet (not immediate delete).
        let delete_act = sheet_open
            .sheet_actions
            .iter()
            .find(|a| a.destructive)
            .expect("actions sheet exposes destructive Delete")
            .action;
        dispatch(PlaylistsCommand {
            surface: sheet_open.surface,
            mount: sheet_open.mount,
            version: sheet_open.version,
            action: delete_act,
        });
        let confirm = current_frame(0);
        assert_eq!(confirm.sheet_kind, "confirm");
        assert_eq!(confirm.sheet_test_id, "playlist-delete-confirmation");
        assert_eq!(confirm.sheet_actions.len(), 2);

        // Keep it returns to Actions, then backdrop Dismiss returns to List.
        let keep_act = confirm
            .sheet_actions
            .iter()
            .find(|a| a.id == "playlist-confirm-keep")
            .unwrap()
            .action;
        dispatch(PlaylistsCommand {
            surface: confirm.surface,
            mount: confirm.mount,
            version: confirm.version,
            action: keep_act,
        });
        let back_to_actions = current_frame(0);
        assert_eq!(back_to_actions.sheet_kind, "actions");
        dispatch(PlaylistsCommand {
            surface: back_to_actions.surface,
            mount: back_to_actions.mount,
            version: back_to_actions.version,
            action: back_to_actions.sheet_dismiss,
        });

        let ready = current_frame(0);
        assert!(ready.sheet_kind.is_empty());
        assert!(!ready.covered);
        let _ = refresh_btn;
        dispatch(PlaylistsCommand {
            surface: ready.surface,
            mount: ready.mount,
            version: ready.version,
            action: ready.close,
        });
        assert!(!store.is_open());

        owner.dispose();
    }

    #[test]
    fn playlists_pilot_redacts_path_embedded_tokens_in_actions_and_details_frames() {
        use crate::stores::playlists::PlaylistsPort;
        use iptv_epg::FeedId;
        use iptv_library::GuideSource;
        use iptv_providers::SecretUrl;
        use iptv_providers::model::{M3uSourceConfig, Source, SourceConfig};

        struct DetailsPort {
            inner: FakePlaylistsPort,
            detail: Source,
        }

        impl PlaylistsPort for DetailsPort {
            fn load(&self) -> Vec<iptv_library::Playlist> {
                self.inner.load()
            }
            fn now_unix(&self) -> i64 {
                self.inner.now_unix()
            }
            fn local_offset_minutes(&self, unix: i64) -> i32 {
                self.inner.local_offset_minutes(unix)
            }
            fn playlist_files_available(&self) -> bool {
                self.inner.playlist_files_available()
            }
            fn parental_settings_blocked(&self) -> bool {
                self.inner.parental_settings_blocked()
            }
            fn on_demand_enabled(&self, id: SourceId) -> bool {
                self.inner.on_demand_enabled(id)
            }
            fn toggle_on_demand(&self, id: SourceId) {
                self.inner.toggle_on_demand(id);
            }
            fn playlist_sort_label(&self) -> String {
                self.inner.playlist_sort_label()
            }
            fn next_playlist_after_deletion(&self, id: SourceId) -> Option<String> {
                self.inner.next_playlist_after_deletion(id)
            }
            fn switch_all(&self) {
                self.inner.switch_all();
            }
            fn switch_to(&self, id: SourceId) {
                self.inner.switch_to(id);
            }
            fn refresh(&self, id: SourceId) {
                self.inner.refresh(id);
            }
            fn refresh_all(&self) {
                self.inner.refresh_all();
            }
            fn choose_file(&self, id: SourceId) -> crate::stores::ports::BoxFuture<()> {
                self.inner.choose_file(id)
            }
            fn update_policy(
                &self,
                id: SourceId,
                edit: iptv_presentation::library::playlists::PolicyEdit,
            ) -> crate::stores::ports::BoxFuture<
                Result<(), crate::stores::playlists::PlaylistSaveError>,
            > {
                self.inner.update_policy(id, edit)
            }
            fn rename(
                &self,
                id: SourceId,
                name: String,
            ) -> crate::stores::ports::BoxFuture<
                Result<(), crate::stores::playlists::PlaylistSaveError>,
            > {
                self.inner.rename(id, name)
            }
            fn delete(
                &self,
                id: SourceId,
            ) -> crate::stores::ports::BoxFuture<
                Result<(), crate::stores::playlists::PlaylistSaveError>,
            > {
                self.inner.delete(id)
            }
            fn source_details(&self, _id: SourceId) -> Option<Source> {
                Some(self.detail.clone())
            }
            fn try_details(&self, id: SourceId, source: Source) {
                self.inner.try_details(id, source);
            }
            fn set_user_agent(&self, id: SourceId, agent: Option<String>) {
                self.inner.set_user_agent(id, agent);
            }
            fn group_order_label(&self, id: SourceId) -> String {
                self.inner.group_order_label(id)
            }
            fn notify_save_error(
                &self,
                error: crate::stores::playlists::PlaylistSaveError,
                changes_library: bool,
            ) {
                self.inner.notify_save_error(error, changes_library);
            }
        }

        let rt = Runtime::default();
        let _entered = rt.enter();
        let state = Rc::new(FakePlaylistsState::default());
        let mut p = sample_playlist(1, "Synthetic");
        p.guides.push(GuideSource {
            feed: FeedId(42),
            provider_index: None,
            url: SecretUrl::new(
                "https://acct:s3cr3t@guide.example.test/api/pathTok88/epg.xml?api_key=privKey1#frag",
            ),
            name: None,
            enabled: true,
            shift_minutes: 0,
        });
        state.playlists.borrow_mut().push(p);
        let detail = Source {
            name: "Synthetic".to_owned(),
            config: SourceConfig::M3u(M3uSourceConfig {
                location: SecretUrl::new(
                    "https://user:pass@m3u.example.test/get/myuser/mypass/list.m3u?token=tok999",
                ),
                user_agent: None,
                referrer: None,
                origin: None,
            }),
        };

        let (owner, store) = create_root(|| {
            let store = PlaylistsStore::new(
                DetailsPort {
                    inner: FakePlaylistsPort {
                        state: Rc::clone(&state),
                    },
                    detail,
                },
                ReadyTasks,
                NoKeyboard,
                PlaylistsHooks {
                    request_settings_access: Rc::new(|done| done()),
                    settings_guarded: Rc::new(|done| done()),
                    picks_files: Rc::new(|| true),
                    wizard_is_open: Rc::new(|| false),
                    open_add_wizard: Rc::new(|| {}),
                    open_custom_groups: Rc::new(|_| {}),
                    open_epg_sources: Rc::new(|_| {}),
                    open_organization: Rc::new(|_| {}),
                    open_playlist_order: Rc::new(|_| {}),
                    return_to_browse: Rc::new(|| {}),
                },
            );
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(signal(crate::Input::Pointer)),
            );
            bind(0, Model::mount(store, kit, || false), TouchHook::new(|| {}));
            store
        });

        store.sync_library(LibrarySync {
            shown: Some(SourceId(1)),
            all: false,
            activity: BTreeMap::new(),
        });
        store.open();
        store.tap(Item::Playlist(SourceId(1)));
        let actions = current_frame(0);
        assert_eq!(actions.sheet_kind, "actions");
        assert!(
            actions
                .sheet_detail
                .contains("https://guide.example.test/•••")
        );
        let actions_debug = format!("{actions:?}");
        for forbidden in [
            "acct",
            "s3cr3t",
            "pathTok88",
            "epg.xml",
            "api_key",
            "privKey1",
            "frag",
        ] {
            assert!(
                !actions_debug.contains(forbidden),
                "PlaylistsFrame actions leaked {forbidden:?}: {actions_debug}"
            );
        }

        let details_act = actions
            .sheet_actions
            .iter()
            .find(|a| a.title == "Playlist link")
            .expect("Playlist link action")
            .action;
        dispatch(PlaylistsCommand {
            surface: actions.surface,
            mount: actions.mount,
            version: actions.version,
            action: details_act,
        });
        let details = current_frame(0);
        assert_eq!(details.sheet_kind, "details");
        assert!(
            details
                .sheet_fields
                .iter()
                .any(|f| f.value == "https://m3u.example.test/•••"),
            "expected minimized origin in Details field, got {:?}",
            details.sheet_fields
        );
        let details_debug = format!("{details:?}");
        for forbidden in [
            "user", "pass", "myuser", "mypass", "list.m3u", "token", "tok999",
        ] {
            assert!(
                !details_debug.contains(forbidden),
                "PlaylistsFrame details leaked {forbidden:?}: {details_debug}"
            );
        }

        owner.dispose();
    }
}
