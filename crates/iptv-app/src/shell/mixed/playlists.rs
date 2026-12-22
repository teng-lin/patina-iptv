//! NSH transport for the Playlists mixed-pilot header and main action group.
//!
//! One mount lease per opening. Commands are resolved strictly against the
//! `(surface, mount, version)` projection that emitted them and are rejected
//! when a sheet, editor, or covering overlay is up.

use crate::kit::facts::TouchHook;
pub(crate) use crate::library_ui::playlists_view::model::PlaylistsFrame as Frame;
use crate::library_ui::playlists_view::model::{Model, Projection};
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
    fn paint(self, frame: &mut Frame) {
        self.paint_focus(frame);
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

pub(crate) fn bind(surface: usize, model: Model, touch: TouchHook) -> Memo<Frame> {
    Sessions::bind(surface, model, Some(touch));
    Sessions::<Model>::frame(surface as u32)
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

        // Sheet-open modal isolation: Layer::Actions projects sheet_kind="actions" while
        // keeping header metadata stable (so the header does not unmount and shift the
        // list) with every header control disabled and unbound (close == 0, action == 0).
        covered.set(false);
        store.tap(Item::Playlist(SourceId(1)));
        let sheet_open = current_frame(0);
        assert_eq!(sheet_open.sheet_kind, "actions");
        assert!(!sheet_open.title.is_empty());
        assert_eq!(sheet_open.close, 0);
        assert!(!sheet_open.actions.is_empty());
        assert!(
            sheet_open
                .actions
                .iter()
                .all(|a| a.disabled && a.action == 0 && !a.focused),
            "header actions must stay mounted-stable but disabled/unbound while sheet is open"
        );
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
    fn playlists_pilot_projects_action_focus_and_rejects_stale_details_source_id() {
        use iptv_nav::Action as NavAction;
        use iptv_presentation::library::playlists::{Act, Layer};
        use iptv_providers::model::{M3uSourceConfig, Source, SourceConfig};
        use iptv_providers::secret::SecretUrl;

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
        state.sources.borrow_mut().insert(
            SourceId(1),
            Source {
                name: "Alpha".into(),
                config: SourceConfig::M3u(M3uSourceConfig {
                    location: SecretUrl::new("https://one.example/list.m3u"),
                    user_agent: None,
                    referrer: None,
                    origin: None,
                }),
            },
        );
        state.sources.borrow_mut().insert(
            SourceId(2),
            Source {
                name: "Beta".into(),
                config: SourceConfig::M3u(M3uSourceConfig {
                    location: SecretUrl::new("https://two.example/list.m3u"),
                    user_agent: None,
                    referrer: None,
                    origin: None,
                }),
            },
        );

        let (owner, (store, model)) = create_root(|| {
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
                InputFacts::new(signal(crate::Input::Keys)),
            );
            let model = Model::mount(store, kit, || false);
            bind(0, model, TouchHook::new(|| {}));
            (store, model)
        });

        store.sync_library(LibrarySync {
            shown: Some(SourceId(1)),
            all: false,
            activity: BTreeMap::new(),
        });
        store.open();

        // Focus starts on first playlist; navigating down past both playlists focuses
        // AllPlaylists, RefreshAll, and Add in turn, projected into TSX header actions.
        let frame0 = current_frame(0);
        assert!(frame0.actions.iter().all(|a| !a.focused));

        store.key(NavAction::MoveDown); // Beta
        store.key(NavAction::MoveDown); // AllPlaylists
        let frame_all = current_frame(0);
        assert!(
            frame_all
                .actions
                .iter()
                .find(|a| a.id == "playlists-action-all")
                .unwrap()
                .focused
        );

        store.key(NavAction::MoveDown); // RefreshAll
        let frame_refresh = current_frame(0);
        assert!(
            frame_refresh
                .actions
                .iter()
                .find(|a| a.id == "playlists-action-refresh-all")
                .unwrap()
                .focused
        );

        store.key(NavAction::MoveDown); // Add
        let frame_add = current_frame(0);
        assert!(
            frame_add
                .actions
                .iter()
                .find(|a| a.id == "playlists-action-add")
                .unwrap()
                .focused
        );

        // Open Details for SourceId(1) and capture resolved callbacks for EditParam & CheckDetails.
        store.tap(Item::Playlist(SourceId(1)));
        store.act(SourceId(1), Act::Details);
        assert_eq!(store.layer(), Layer::Details { id: SourceId(1) });

        let proj_details_1 = model.project();
        assert_eq!(proj_details_1.frame.sheet_kind, "details");
        let edit_1_action = proj_details_1.frame.sheet_fields[0].action;
        let check_1_action = proj_details_1.frame.sheet_actions[0].action;
        let stale_edit_1_on_list = proj_details_1
            .resolve(edit_1_action)
            .expect("edit_1 resolves");
        let stale_check_1_on_list = proj_details_1
            .resolve(check_1_action)
            .expect("check_1 resolves");
        let stale_edit_1_on_2 = proj_details_1
            .resolve(edit_1_action)
            .expect("edit_1 resolves");
        let stale_check_1_on_2 = proj_details_1
            .resolve(check_1_action)
            .expect("check_1 resolves");

        // Negative control 1: after leaving Details back to List, stale Details actions are rejected.
        store.key(NavAction::Back); // Details -> Actions
        store.dismiss(); // Actions -> List
        assert_eq!(store.layer(), Layer::List);
        stale_edit_1_on_list(model);
        stale_check_1_on_list(model);
        assert!(
            store.editing_meta().is_none(),
            "stale EditParam must not open editor after leaving Details"
        );
        assert!(
            state.calls.borrow().is_empty(),
            "stale CheckDetails must not submit after leaving Details"
        );

        // Negative control 2: when Details is open for SourceId(2), stale actions bound to
        // SourceId(1) must be rejected by SourceId re-check in Model::apply.
        store.tap(Item::Playlist(SourceId(2)));
        store.act(SourceId(2), Act::Details);
        assert_eq!(store.layer(), Layer::Details { id: SourceId(2) });
        stale_edit_1_on_2(model);
        stale_check_1_on_2(model);
        assert!(
            store.editing_meta().is_none(),
            "stale EditParam(SourceId(1)) must be rejected while viewing Details(SourceId(2))"
        );
        assert!(
            state.calls.borrow().is_empty(),
            "stale CheckDetails(SourceId(1)) must be rejected while viewing Details(SourceId(2))"
        );

        // Positive control: fresh EditParam bound to SourceId(2) succeeds.
        let proj_details_2 = model.project();
        let edit_2_action = proj_details_2.frame.sheet_fields[0].action;
        proj_details_2
            .resolve(edit_2_action)
            .expect("edit_2 resolves")(model);
        assert!(
            store.editing_meta().is_some(),
            "fresh EditParam(SourceId(2)) must open editor on Details(SourceId(2))"
        );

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
                .contains("https://guide.example.test/…")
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
                .any(|f| f.value == "https://m3u.example.test/…"),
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

        // Malformed or incomplete URLs fail closed in PlaylistsFrame Actions and Details.
        for (guide_raw, detail_raw) in [
            (
                "secret:tok://guide.example.test/epg.xml",
                "https://nested://m3u.example.test/list.m3u",
            ),
            (
                r"https://acct:s3cr3t\@guide.example.test/epg.xml",
                "acct:s3cr3t@m3u.example.test/list.m3u",
            ),
            (r"C:\Users\private\epg.xml", "https://acct:s3cr3t"),
        ] {
            let state = Rc::new(FakePlaylistsState::default());
            let mut p = sample_playlist(2, "Malformed");
            p.guides.push(GuideSource {
                feed: FeedId(99),
                provider_index: None,
                url: SecretUrl::new(guide_raw),
                name: None,
                enabled: true,
                shift_minutes: 0,
            });
            state.playlists.borrow_mut().push(p);
            let detail = Source {
                name: "Malformed".to_owned(),
                config: SourceConfig::M3u(M3uSourceConfig {
                    location: SecretUrl::new(detail_raw),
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
                shown: Some(SourceId(2)),
                all: false,
                activity: BTreeMap::new(),
            });
            store.open();
            store.tap(Item::Playlist(SourceId(2)));
            let actions = current_frame(0);
            assert_eq!(actions.sheet_detail, "Guide: •••", "guide={guide_raw:?}");
            let actions_debug = format!("{actions:?}");
            for forbidden in [
                "acct",
                "s3cr3t",
                "secret",
                "tok",
                "private",
                "guide.example.test",
            ] {
                assert!(
                    !actions_debug.contains(forbidden),
                    "malformed PlaylistsFrame actions leaked {forbidden:?} for {guide_raw:?}: {actions_debug}"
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
            assert!(
                details.sheet_fields.iter().any(|f| f.value == "•••"),
                "expected fail-closed placeholder for {detail_raw:?}, got {:?}",
                details.sheet_fields
            );
            let details_debug = format!("{details:?}");
            for forbidden in ["acct", "s3cr3t", "nested", "m3u.example.test", "list.m3u"] {
                assert!(
                    !details_debug.contains(forbidden),
                    "malformed PlaylistsFrame details leaked {forbidden:?} for {detail_raw:?}: {details_debug}"
                );
            }
            owner.dispose();
        }
    }

    #[test]
    fn peer_surfaces_isolate_same_source_reopen_and_reject_cross_surface_commands() {
        let rt = Runtime::default();
        let _entered = rt.enter();

        let make_window = |surface: usize| {
            let state = Rc::new(FakePlaylistsState::default());
            *state.playlists.borrow_mut() = vec![sample_playlist(1, "Synthetic one")];
            let touches = Rc::new(Cell::new(0usize));
            let touches_hook = Rc::clone(&touches);
            let state_for_root = Rc::clone(&state);
            let (owner, store) = create_root(move || {
                let store = PlaylistsStore::new(
                    FakePlaylistsPort {
                        state: state_for_root,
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
                let _frame = bind(
                    surface,
                    Model::mount(store, kit, || false),
                    TouchHook::new(move || touches_hook.set(touches_hook.get() + 1)),
                );
                store
            });
            store.sync_library(LibrarySync {
                shown: Some(SourceId(1)),
                all: false,
                activity: BTreeMap::new(),
            });
            store.open();
            store.tap(Item::Playlist(SourceId(1)));
            (owner, store, touches)
        };

        let (main_owner, _main_store, main_touches) = make_window(0);
        let (peer_old_owner, _peer_old_store, peer_old_touches) = make_window(2);

        let main_frame = current_frame(0);
        let peer_old_frame = current_frame(2);
        assert!(main_frame.open && peer_old_frame.open);
        assert_eq!(main_frame.surface, 0);
        assert_eq!(peer_old_frame.surface, 2);
        assert_ne!(main_frame.mount, peer_old_frame.mount);

        // Reopen peer surface 2 on the same SourceId(1) before disposing the old owner.
        let (peer_new_owner, _peer_new_store, peer_new_touches) = make_window(2);
        let peer_new_frame = current_frame(2);
        assert!(peer_new_frame.mount > peer_old_frame.mount);

        let delete_action = |f: &Frame| {
            f.sheet_actions
                .iter()
                .find(|a| a.title == "Delete")
                .expect("Delete action")
                .action
        };

        // Stale peer 2 mount and cross-surface (0 using peer 2 mount) are both rejected.
        dispatch(PlaylistsCommand {
            surface: peer_old_frame.surface,
            mount: peer_old_frame.mount,
            version: peer_old_frame.version,
            action: delete_action(&peer_old_frame),
        });
        dispatch(PlaylistsCommand {
            surface: 0,
            mount: peer_new_frame.mount,
            version: peer_new_frame.version,
            action: delete_action(&peer_new_frame),
        });
        assert_eq!(main_touches.get(), 0);
        assert_eq!(peer_old_touches.get(), 0);
        assert_eq!(peer_new_touches.get(), 0);

        // Late cleanup of the retired peer 2 owner must not disturb the successor or main.
        peer_old_owner.dispose();
        assert!(current_frame(2).open);
        assert_eq!(current_frame(2).mount, peer_new_frame.mount);
        assert!(current_frame(0).open);
        assert_eq!(current_frame(0).mount, main_frame.mount);

        // Fresh commands on peer 2 and main succeed independently without cross-routing.
        dispatch(PlaylistsCommand {
            surface: peer_new_frame.surface,
            mount: peer_new_frame.mount,
            version: peer_new_frame.version,
            action: delete_action(&peer_new_frame),
        });
        assert_eq!(peer_new_touches.get(), 1);
        assert_eq!(main_touches.get(), 0);
        assert_eq!(current_frame(2).sheet_kind, "confirm");
        assert_eq!(current_frame(0).sheet_kind, "actions");

        dispatch(PlaylistsCommand {
            surface: main_frame.surface,
            mount: main_frame.mount,
            version: main_frame.version,
            action: delete_action(&main_frame),
        });
        assert_eq!(main_touches.get(), 1);
        assert_eq!(current_frame(0).sheet_kind, "confirm");

        peer_new_owner.dispose();
        main_owner.dispose();
    }

    #[test]
    fn focus_cursor_moves_keep_command_version_stable_while_sequential_confirm_reopen_fences_stale()
    {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let state = Rc::new(FakePlaylistsState::default());
        *state.playlists.borrow_mut() =
            vec![sample_playlist(1, "Alpha"), sample_playlist(2, "Beta")];
        let add_opened = Rc::new(Cell::new(0usize));
        let add_flag = Rc::clone(&add_opened);
        let touches = Rc::new(Cell::new(0usize));
        let touches_hook = Rc::clone(&touches);
        let state_for_root = Rc::clone(&state);

        let (owner, (store, input)) = create_root(move || {
            let store = PlaylistsStore::new(
                FakePlaylistsPort {
                    state: state_for_root,
                },
                ReadyTasks,
                NoKeyboard,
                PlaylistsHooks {
                    request_settings_access: Rc::new(|done| done()),
                    settings_guarded: Rc::new(|done| done()),
                    picks_files: Rc::new(|| true),
                    wizard_is_open: Rc::new(|| false),
                    open_add_wizard: Rc::new(move || add_flag.set(add_flag.get() + 1)),
                    open_custom_groups: Rc::new(|_| {}),
                    open_epg_sources: Rc::new(|_| {}),
                    open_organization: Rc::new(|_| {}),
                    open_playlist_order: Rc::new(|_| {}),
                    return_to_browse: Rc::new(|| {}),
                },
            );
            let input = signal(crate::Input::Keys);
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(input),
            );
            let _frame = bind(
                0,
                Model::mount(store, kit, || false),
                TouchHook::new(move || touches_hook.set(touches_hook.get() + 1)),
            );
            (store, input)
        });
        store.sync_library(LibrarySync {
            shown: Some(SourceId(1)),
            all: false,
            activity: BTreeMap::new(),
        });
        store.open();

        // 1. Finding 1: In Layer::List, moving keyboard focus across header actions updates
        //    the painted highlight without bumping `version`, so a queued pointer press on
        //    `+ Add playlist` still dispatches.
        let list_before = current_frame(0);
        assert!(list_before.open);
        let add_action = list_before
            .actions
            .iter()
            .find(|a| a.id == "playlists-action-add")
            .expect("Add action")
            .action;
        store.key(iptv_nav::Action::MoveDown);
        let list_after_move = current_frame(0);
        assert_eq!(
            list_after_move.version, list_before.version,
            "keyboard focus movement in Layer::List must not bump command version"
        );
        dispatch(PlaylistsCommand {
            surface: list_before.surface,
            mount: list_before.mount,
            version: list_before.version,
            action: add_action,
        });
        assert_eq!(add_opened.get(), 1);

        // 2. Finding 1 in Layer::Actions and Layer::Confirm: moving keyboard focus
        //    repaints `focused` when keys_shown is true, keeps `version` stable so queued
        //    pointer presses still dispatch, and preserves Rust keyboard Select semantics.
        store.tap(Item::Playlist(SourceId(1)));
        let actions_frame = current_frame(0);
        assert_eq!(actions_frame.sheet_kind, "actions");
        assert!(actions_frame.sheet_actions[0].focused);
        store.key(iptv_nav::Action::MoveDown);
        let actions_after_key = current_frame(0);
        assert_eq!(
            actions_after_key.version, actions_frame.version,
            "keyboard focus movement in Layer::Actions must not bump command version"
        );
        assert!(!actions_after_key.sheet_actions[0].focused);
        assert!(actions_after_key.sheet_actions[1].focused);
        let delete_act = actions_frame
            .sheet_actions
            .iter()
            .find(|a| a.title == "Delete")
            .expect("Delete action")
            .action;
        dispatch(PlaylistsCommand {
            surface: actions_frame.surface,
            mount: actions_frame.mount,
            version: actions_frame.version,
            action: delete_act,
        });
        let confirm_v1 = current_frame(0);
        assert_eq!(confirm_v1.sheet_kind, "confirm");
        assert!(confirm_v1.sheet_actions[0].focused); // Keep it focused initially
        assert!(!confirm_v1.sheet_actions[1].focused);

        // Move focus down to Delete via keyboard: highlight moves, version stays stable.
        store.key(iptv_nav::Action::MoveDown);
        let confirm_after_key = current_frame(0);
        assert_eq!(
            confirm_after_key.version, confirm_v1.version,
            "keyboard focus movement in Layer::Confirm must not bump command version"
        );
        assert!(!confirm_after_key.sheet_actions[0].focused);
        assert!(confirm_after_key.sheet_actions[1].focused);

        // Pointer mode hides focus highlights without bumping version.
        input.set(crate::Input::Pointer);
        let confirm_pointer = current_frame(0);
        assert_eq!(confirm_pointer.version, confirm_v1.version);
        assert!(!confirm_pointer.sheet_actions[0].focused);
        assert!(!confirm_pointer.sheet_actions[1].focused);

        // 3. Finding 2 disproof: Real sequential dismiss (Back) followed by reopen (Delete)
        //    advances `version` across the intermediate Actions layer, rejecting stale Confirm.
        let stale_confirm_delete = confirm_v1.sheet_actions[1].action;
        store.key(iptv_nav::Action::Back);
        let reopened_actions = current_frame(0);
        assert_eq!(reopened_actions.sheet_kind, "actions");
        assert_ne!(reopened_actions.version, confirm_v1.version);
        let reopen_delete_act = reopened_actions
            .sheet_actions
            .iter()
            .find(|a| a.title == "Delete")
            .expect("Delete action")
            .action;
        dispatch(PlaylistsCommand {
            surface: reopened_actions.surface,
            mount: reopened_actions.mount,
            version: reopened_actions.version,
            action: reopen_delete_act,
        });
        let confirm_v2 = current_frame(0);
        assert_eq!(confirm_v2.sheet_kind, "confirm");
        assert!(confirm_v2.version > confirm_v1.version);

        // Stale V1 Confirm(Alpha, true) is rejected; Alpha is NOT deleted.
        dispatch(PlaylistsCommand {
            surface: confirm_v1.surface,
            mount: confirm_v1.mount,
            version: confirm_v1.version,
            action: stale_confirm_delete,
        });
        assert!(
            state.calls.borrow().is_empty(),
            "stale Confirm(Alpha, true) must not delete Alpha: {:?}",
            state.calls.borrow()
        );

        // Stale Actions dismiss from reopened_actions is rejected on Confirm layer.
        dispatch(PlaylistsCommand {
            surface: reopened_actions.surface,
            mount: reopened_actions.mount,
            version: reopened_actions.version,
            action: reopened_actions.sheet_dismiss,
        });
        assert_eq!(current_frame(0).sheet_kind, "confirm");

        // Rust keyboard Select on focused Delete still deletes Alpha (target selection preserved).
        input.set(crate::Input::Keys);
        store.key(iptv_nav::Action::MoveDown);
        assert!(current_frame(0).sheet_actions[1].focused);
        store.key(iptv_nav::Action::Select);
        assert!(
            state.calls.borrow().iter().any(|c| c.contains("delete")),
            "Rust keyboard Select on focused Delete must delete Alpha: {:?}",
            state.calls.borrow()
        );

        owner.dispose();
    }

    #[test]
    fn covered_overlay_and_inline_editor_suppress_focus_painting_and_retire_stale_stamps() {
        let rt = Runtime::default();
        let _entered = rt.enter();
        let state = Rc::new(FakePlaylistsState::default());
        state
            .playlists
            .borrow_mut()
            .push(sample_playlist(1, "Alpha"));
        let touches = Rc::new(Cell::new(0usize));
        let touches_hook = Rc::clone(&touches);
        let state_for_root = Rc::clone(&state);
        let covered = signal(false);

        let (owner, (store, input)) = create_root(move || {
            let store = PlaylistsStore::new(
                FakePlaylistsPort {
                    state: state_for_root,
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
            let input = signal(crate::Input::Keys);
            let kit = Kit::new(
                ThemeFacts::new(signal(crate::theme::Theme::default())),
                InputFacts::new(input),
            );
            let _frame = bind(
                0,
                Model::mount(store, kit, move || covered.get()),
                TouchHook::new(move || touches_hook.set(touches_hook.get() + 1)),
            );
            (store, input)
        });
        store.sync_library(LibrarySync {
            shown: Some(SourceId(1)),
            all: false,
            activity: BTreeMap::new(),
        });
        store.open();

        // 1. Layer::List: focus is painted when uncovered under Keys, cleared when covered,
        //    and restored with a new version on uncover.
        store.key(iptv_nav::Action::MoveDown);
        let list_open = current_frame(0);
        assert!(list_open.open && !list_open.covered);
        assert!(
            list_open.actions.iter().any(|a| a.focused),
            "focused list action must paint before cover"
        );
        let stale_list_add = list_open
            .actions
            .iter()
            .find(|a| a.id == "playlists-action-add")
            .expect("Add action")
            .action;

        covered.set(true);
        let list_covered = current_frame(0);
        assert!(list_covered.covered);
        assert!(
            list_covered.actions.iter().all(|a| !a.focused),
            "covered overlay must suppress focus painting on disabled Layer::List actions"
        );
        dispatch(PlaylistsCommand {
            surface: list_open.surface,
            mount: list_open.mount,
            version: list_open.version,
            action: stale_list_add,
        });
        assert_eq!(
            touches.get(),
            0,
            "stale pre-cover list command must not touch"
        );

        covered.set(false);
        let list_uncovered = current_frame(0);
        assert!(!list_uncovered.covered);
        assert!(list_uncovered.version > list_open.version);
        assert!(
            list_uncovered.actions.iter().any(|a| a.focused),
            "uncovering must restore focus painting in Layer::List"
        );
        dispatch(PlaylistsCommand {
            surface: list_open.surface,
            mount: list_open.mount,
            version: list_open.version,
            action: stale_list_add,
        });
        assert_eq!(
            touches.get(),
            0,
            "pre-cover list command must stay retired after uncover"
        );

        // 2. Layer::Actions: covering overlay and inline rename editor both suppress focus
        //    painting on disabled sheet actions and retire stale stamps.
        store.tap(Item::Playlist(SourceId(1)));
        let actions_open = current_frame(0);
        assert_eq!(actions_open.sheet_kind, "actions");
        assert!(actions_open.sheet_actions.iter().any(|a| a.focused));
        let delete_act = actions_open
            .sheet_actions
            .iter()
            .find(|a| a.title == "Delete")
            .expect("Delete action")
            .action;

        covered.set(true);
        let actions_covered = current_frame(0);
        assert!(actions_covered.covered);
        assert!(
            actions_covered.sheet_actions.iter().all(|a| !a.focused),
            "covered overlay must suppress focus painting on Layer::Actions"
        );
        covered.set(false);
        assert!(current_frame(0).sheet_actions.iter().any(|a| a.focused));

        // Inline rename sets `editing == true` -> `frame.covered == true`.
        store.act(
            SourceId(1),
            iptv_presentation::library::playlists::Act::Rename,
        );
        let actions_editing = current_frame(0);
        assert!(actions_editing.covered);
        assert!(
            actions_editing.sheet_actions.iter().all(|a| !a.focused),
            "inline rename editor must suppress focus painting on Layer::Actions"
        );
        dispatch(PlaylistsCommand {
            surface: actions_open.surface,
            mount: actions_open.mount,
            version: actions_open.version,
            action: delete_act,
        });
        assert_eq!(
            current_frame(0).sheet_kind,
            "actions",
            "stale Delete command must not open Confirm while inline rename is active"
        );
        store.cancel_edit();
        let actions_after_edit = current_frame(0);
        assert!(!actions_after_edit.covered);
        assert!(actions_after_edit.sheet_actions.iter().any(|a| a.focused));

        // 3. Layer::Confirm: covering overlay suppresses focus painting on Keep/Delete.
        store.act(
            SourceId(1),
            iptv_presentation::library::playlists::Act::Delete,
        );
        let confirm_open = current_frame(0);
        assert_eq!(confirm_open.sheet_kind, "confirm");
        assert!(confirm_open.sheet_actions[0].focused);
        covered.set(true);
        let confirm_covered = current_frame(0);
        assert!(confirm_covered.covered);
        assert!(
            confirm_covered.sheet_actions.iter().all(|a| !a.focused),
            "covered overlay must suppress focus painting on Layer::Confirm"
        );
        covered.set(false);
        assert!(current_frame(0).sheet_actions[0].focused);
        let _ = input;

        owner.dispose();
    }
}
