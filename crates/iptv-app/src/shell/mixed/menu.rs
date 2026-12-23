//! NSH transport for ordinary Menu, PlaylistMenu and Description body views.
//!
//! One slot set per supported desktop surface, one mount lease per opening.
//! Commands are resolved strictly against the `(surface, mount, version)`
//! projection that emitted them; private target identity and `MenuItem`
//! mappings never leave Rust.

use crate::kit::facts::TouchHook;
use crate::shell::menu_view::{
    DescriptionFrame, DescriptionModel, DescriptionProjection, MenuFrame, MenuPanelModel,
    MenuProjection,
};
use nsh_core::prelude::*;

use super::session::{Panel, Sessions, Stamp};

#[derive(JsObject)]
pub struct MenuCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
    pub action: u32,
    pub context: bool,
}

#[derive(JsObject)]
pub struct DescriptionCommand {
    pub surface: u32,
    pub mount: u32,
    pub version: u32,
}

impl<const PLAYLIST: bool> Panel for MenuPanelModel<PLAYLIST> {
    type Projection = MenuProjection;
    type Frame = MenuFrame;

    fn paint(self, frame: &mut Self::Frame) {
        self.paint_focus(frame);
    }

    fn visible(self) -> bool {
        MenuPanelModel::visible(self)
    }

    fn project(self) -> Self::Projection {
        MenuPanelModel::project(self)
    }

    fn frame(projection: &Self::Projection, stamp: Stamp) -> Self::Frame {
        MenuFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..projection.frame.clone()
        }
    }
}

impl Panel for DescriptionModel {
    type Projection = DescriptionProjection;
    type Frame = DescriptionFrame;

    fn visible(self) -> bool {
        DescriptionModel::visible(self)
    }

    fn project(self) -> Self::Projection {
        DescriptionModel::project(self)
    }

    fn frame(projection: &Self::Projection, stamp: Stamp) -> Self::Frame {
        DescriptionFrame {
            surface: stamp.surface,
            mount: stamp.mount,
            version: stamp.version,
            ..projection.frame.clone()
        }
    }
}

pub(crate) fn bind_menu(
    surface: usize,
    model: MenuPanelModel<false>,
    touch: TouchHook,
) -> Memo<MenuFrame> {
    Sessions::bind(surface, model, Some(touch));
    Sessions::<MenuPanelModel<false>>::frame(surface as u32)
}

pub(crate) fn bind_playlist_menu(
    surface: usize,
    model: MenuPanelModel<true>,
    touch: TouchHook,
) -> Memo<MenuFrame> {
    Sessions::bind(surface, model, Some(touch));
    Sessions::<MenuPanelModel<true>>::frame(surface as u32)
}

pub(crate) fn bind_description(
    surface: usize,
    model: DescriptionModel,
    touch: TouchHook,
) -> Memo<DescriptionFrame> {
    Sessions::bind(surface, model, Some(touch));
    Sessions::<DescriptionModel>::frame(surface as u32)
}

fn send_menu_command<const PLAYLIST: bool>(command: MenuCommand) {
    let MenuCommand {
        surface,
        mount,
        version,
        action,
        context,
    } = command;
    Sessions::<MenuPanelModel<PLAYLIST>>::send(
        Stamp {
            surface,
            mount,
            version,
        },
        |projection| {
            let choice = if action == 0 && !context && projection.permits_back() {
                None
            } else {
                Some(projection.resolve(action, context)?)
            };
            Some(move |model: MenuPanelModel<PLAYLIST>| match choice {
                Some((item, context)) => model.perform(item, context),
                None => model.back(),
            })
        },
    );
}

fn send_record_description(command: DescriptionCommand) {
    let DescriptionCommand {
        surface,
        mount,
        version,
    } = command;
    Sessions::<DescriptionModel>::send(
        Stamp {
            surface,
            mount,
            version,
        },
        |projection| {
            projection
                .frame
                .can_record
                .then_some(|model: DescriptionModel| model.record())
        },
    );
}

#[module]
pub struct MenuPilot;

#[module]
impl MenuPilot {
    pub fn send_menu(command: MenuCommand, _cx: &mut ModuleCx) {
        send_menu_command::<false>(command);
    }

    pub fn send_playlist_menu(command: MenuCommand, _cx: &mut ModuleCx) {
        send_menu_command::<true>(command);
    }

    pub fn record_description(command: DescriptionCommand, _cx: &mut ModuleCx) {
        send_record_description(command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::facts::{InputFacts, Kit, ThemeFacts};
    use crate::shell::menu_view::MenuLayout;
    use crate::stores::{
        fakes::{
            NoTasks,
            menu::{FakeMenuPort, hooks},
        },
        menu::{MenuHooks, MenuPort, MenuRecordingAction, MenuStore},
        ports::{BoxFuture, NoticePort, StoreNotice},
        surfaces::SurfacesStore,
    };
    use iptv_core::{
        guide::{Program, Schedule},
        organization::GroupPreference,
    };
    use iptv_guide::{EpgSchedule, GuideChannel};
    use iptv_library::{Playlist, SourceId};
    use iptv_presentation::menu::Origin;
    use iptv_runtime::model::SaveError;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct Quiet;
    impl NoticePort for Quiet {
        fn notify(&self, _notice: StoreNotice) {}
    }

    #[derive(Clone)]
    struct TestMenuPort {
        schedule: Rc<EpgSchedule>,
        favorites: Rc<RefCell<Vec<usize>>>,
        playlists: Rc<RefCell<Vec<Playlist>>>,
        toggled_playlists: Rc<RefCell<Vec<SourceId>>>,
    }

    impl TestMenuPort {
        fn new() -> Self {
            let channels = vec![
                GuideChannel {
                    key: "ch-a".into(),
                    name: "Synthetic Channel".into(),
                    number: 1,
                    catchup_days: 0,
                },
                GuideChannel {
                    key: "ch-b".into(),
                    name: "Synthetic Channel".into(),
                    number: 2,
                    catchup_days: 0,
                },
            ];
            let schedule = Rc::new(EpgSchedule::new(
                vec![("News".into(), channels)],
                Default::default(),
                0,
            ));
            Self {
                schedule,
                favorites: Rc::new(RefCell::new(Vec::new())),
                playlists: Rc::new(RefCell::new(Vec::new())),
                toggled_playlists: Rc::new(RefCell::new(Vec::new())),
            }
        }
    }

    fn test_kit() -> Kit {
        Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(signal(crate::Input::Pointer)),
        )
    }

    fn test_layout() -> Memo<MenuLayout> {
        computed(|| MenuLayout {
            scale: 1.0,
            title_text_size: 22.0,
            section_text_size: 17.0,
            item_text_size: 20.0,
            caption_text_size: 15.0,
            subtitle_text_size: 17.0,
            body_text_size: 16.0,
            button_text_size: 16.0,
            alt_bg: "#1B2631".into(),
            panel_bg: "#141D26".into(),
            accent: "#4DA3FF".into(),
        })
    }

    impl MenuPort for TestMenuPort {
        fn schedule(&self) -> Rc<dyn Schedule> {
            Rc::clone(&self.schedule) as Rc<dyn Schedule>
        }
        fn playlists(&self) -> Vec<Playlist> {
            self.playlists.borrow().clone()
        }
        fn combined_active(&self) -> bool {
            true
        }
        fn combined_owner(&self, _key: &str) -> Option<(SourceId, String)> {
            None
        }
        fn visible_favorite_count(&self) -> usize {
            0
        }
        fn missing_favorites_empty(&self) -> bool {
            true
        }
        fn playlists_by_hand(&self) -> bool {
            false
        }
        fn playlist_sort_choice(&self) -> &'static str {
            "added"
        }
        fn player_popups_supported(&self) -> bool {
            false
        }
        fn external_player_supported(&self) -> bool {
            false
        }
        fn external_player_available(&self) -> bool {
            false
        }
        fn toggle_favorite(&self, channel: usize) {
            self.favorites.borrow_mut().push(channel);
        }
        fn hide_channel(&self, _source: SourceId, _id: String) -> BoxFuture<Result<(), ()>> {
            Box::pin(async { Ok(()) })
        }
        fn hide_group(&self, _source: SourceId, _id: String) -> BoxFuture<Result<(), ()>> {
            Box::pin(async { Ok(()) })
        }
        fn set_group_preference(
            &self,
            _source: SourceId,
            _id: String,
            _preference: GroupPreference,
        ) -> BoxFuture<Result<(), ()>> {
            Box::pin(async { Ok(()) })
        }
        fn reset_group_name(
            &self,
            _source: SourceId,
            _incarnation: String,
            _id: String,
        ) -> BoxFuture<Result<(), ()>> {
            Box::pin(async { Ok(()) })
        }
        fn reset_channel_name(
            &self,
            _source: SourceId,
            _incarnation: String,
            _id: String,
        ) -> BoxFuture<Result<(), ()>> {
            Box::pin(async { Ok(()) })
        }
        fn organization_changed(&self, _source: SourceId) {}
        fn listing_text(&self, _schedule: &dyn Schedule, _channel: usize, _p: Program) -> String {
            "Identical Show".into()
        }
        fn save_playlist_sort(&self, _value: &'static str) -> Result<(), SaveError> {
            Ok(())
        }
        fn toggle_playlist_enabled(&self, id: SourceId) -> BoxFuture<Result<(), bool>> {
            self.toggled_playlists.borrow_mut().push(id);
            Box::pin(async { Ok(()) })
        }
        fn notify_raw(&self, _message: &str) {}
    }

    #[test]
    fn target_change_while_open_and_cover_retire_stale_menu_and_description_commands() {
        let config = nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<
            TargetChangeAndCoverFixture,
        >());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("text:menu-target-change-ok").unwrap();
    }

    #[component]
    fn TargetChangeAndCoverFixture() -> impl IntoElement {
        let port = TestMenuPort::new();
        let recorded = Rc::new(RefCell::new(Vec::<Origin>::new()));
        let recorded_hook = Rc::clone(&recorded);
        let kit = test_kit();
        let touches = signal(0u32);
        let touch = TouchHook::new(move || touches.update(|n| *n += 1));
        let hidden = signal(false);
        let desc_hidden = signal(false);
        let store = MenuStore::new(
            port.clone(),
            NoTasks,
            Quiet,
            SurfacesStore::new(),
            MenuHooks {
                recording_details_can_record: Rc::new(|_, _| true),
                program_description: Rc::new(|_, _, _| Some("Identical body".into())),
                recording_action: Rc::new(move |action| {
                    if let MenuRecordingAction::RecordDetails(origin) = action {
                        recorded_hook.borrow_mut().push(origin);
                    }
                    true
                }),
                ..hooks()
            },
        );
        let layout = test_layout();
        bind_menu(
            0,
            MenuPanelModel::<false>::new(store, kit, computed(move || hidden.get()), layout),
            touch,
        );
        bind_description(
            0,
            DescriptionModel::new(store, computed(move || desc_hidden.get()), layout),
            touch,
        );
        let menu_frame = Sessions::<MenuPanelModel<false>>::frame(0);
        let desc_frame = Sessions::<DescriptionModel>::frame(0);

        // 1. Open ordinary channel menu on channel 0, capture Add to favorites.
        store.open_channel(0);
        let first = menu_frame.get_untracked();
        assert!(first.open);
        assert!(!first.playlist);
        let fav_action = first
            .rows
            .iter()
            .find(|r| r.title == "Add to favorites")
            .expect("Add to favorites row")
            .action;

        // 2. Target changes while open to channel 1 (identical visible channel name & rows!).
        store.open_channel(1);
        let second = menu_frame.get_untracked();
        assert!(second.open);
        assert_eq!(second.fixed_heading, first.fixed_heading);
        assert_ne!(
            second.version, first.version,
            "target change must bump version even with identical visible labels"
        );

        // Stale command captured against channel 0 must be rejected.
        send_menu_command::<false>(MenuCommand {
            surface: first.surface,
            mount: first.mount,
            version: first.version,
            action: fav_action,
            context: false,
        });
        assert!(port.favorites.borrow().is_empty());
        assert_eq!(touches.get_untracked(), 0);

        // 3. Cover retirement in a reactive batch retires channel 1's pre-cover stamp.
        nsh_core::element::batch(|| {
            hidden.set(true);
            send_menu_command::<false>(MenuCommand {
                surface: second.surface,
                mount: second.mount,
                version: second.version,
                action: fav_action,
                context: false,
            });
            hidden.set(false);
        });
        assert!(port.favorites.borrow().is_empty());
        assert_eq!(touches.get_untracked(), 0);

        // Fresh post-cover command acts on channel 1.
        let post_cover = menu_frame.get_untracked();
        assert_ne!(post_cover.version, second.version);
        send_menu_command::<false>(MenuCommand {
            surface: post_cover.surface,
            mount: post_cover.mount,
            version: post_cover.version,
            action: fav_action,
            context: false,
        });
        assert_eq!(*port.favorites.borrow(), vec![1]);
        assert_eq!(touches.get_untracked(), 1);

        // 4. Description target change while open (identical display text on origin 0 vs 1).
        let origin_a = Origin {
            channel: 0,
            program_start: 100,
        };
        let origin_b = Origin {
            channel: 1,
            program_start: 100,
        };
        store.open_description(origin_a);
        let d1 = desc_frame.get_untracked();
        assert!(d1.open && d1.can_record);
        store.open_description(origin_b);
        let d2 = desc_frame.get_untracked();
        assert!(d2.open && d2.can_record);
        assert_eq!(d2.title, d1.title);
        assert_eq!(d2.body, d1.body);
        assert_ne!(
            d2.version, d1.version,
            "description origin change must bump version even with identical text"
        );
        send_record_description(DescriptionCommand {
            surface: d1.surface,
            mount: d1.mount,
            version: d1.version,
        });
        assert!(recorded.borrow().is_empty());

        // Fresh command records origin_b.
        send_record_description(DescriptionCommand {
            surface: d2.surface,
            mount: d2.mount,
            version: d2.version,
        });
        assert_eq!(*recorded.borrow(), vec![origin_b]);

        // Same-channel changed airing with identical title, subtitle, and body
        // must also bump DescriptionProjection's version and reject stale Record.
        let origin_c = Origin {
            channel: 1,
            program_start: 200,
        };
        store.open_description(origin_c);
        let d3 = desc_frame.get_untracked();
        assert!(d3.open && d3.can_record);
        assert_eq!(d3.title, d2.title);
        assert_eq!(d3.subtitle, d2.subtitle);
        assert_eq!(d3.body, d2.body);
        assert_ne!(
            d3.version, d2.version,
            "same-channel airing change must bump version even with identical labels"
        );
        send_record_description(DescriptionCommand {
            surface: d2.surface,
            mount: d2.mount,
            version: d2.version,
        });
        assert_eq!(
            *recorded.borrow(),
            vec![origin_b],
            "stale Record from earlier airing must be rejected"
        );
        send_record_description(DescriptionCommand {
            surface: d3.surface,
            mount: d3.mount,
            version: d3.version,
        });
        assert_eq!(*recorded.borrow(), vec![origin_b, origin_c]);

        // Cover retirement on description.
        desc_hidden.set(true);
        assert!(!desc_frame.get_untracked().open);
        desc_hidden.set(false);
        send_record_description(DescriptionCommand {
            surface: d3.surface,
            mount: d3.mount,
            version: d3.version,
        });
        assert_eq!(recorded.borrow().len(), 2);

        text("menu-target-change-ok")
    }

    #[test]
    fn playlist_menu_and_secondary_surface_are_isolated_and_sports_stays_native() {
        let config = nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<
            PlaylistAndSurfaceIsolationFixture,
        >());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("text:menu-isolation-ok").unwrap();
    }

    #[component]
    fn PlaylistAndSurfaceIsolationFixture() -> impl IntoElement {
        use iptv_core::sports::EventKey;
        use iptv_presentation::sports::{Panel as SportsPanel, PanelRows};

        let port0 = TestMenuPort::new();
        let port1 = TestMenuPort::new();
        let kit = test_kit();
        let touch = TouchHook::new(|| {});
        let layout = test_layout();
        let store0 = MenuStore::new(
            port0.clone(),
            NoTasks,
            Quiet,
            SurfacesStore::new(),
            MenuHooks {
                sports_rows: Rc::new(|_| Some(PanelRows::default())),
                ..hooks()
            },
        );
        let store1 = MenuStore::new(port1.clone(), NoTasks, Quiet, SurfacesStore::new(), hooks());
        bind_menu(
            0,
            MenuPanelModel::<false>::new(store0, kit, computed(|| false), layout),
            touch,
        );
        bind_playlist_menu(
            0,
            MenuPanelModel::<true>::new(store0, kit, computed(|| false), layout),
            touch,
        );
        bind_menu(
            1,
            MenuPanelModel::<false>::new(store1, kit, computed(|| false), layout),
            touch,
        );
        let f_menu0 = Sessions::<MenuPanelModel<false>>::frame(0);
        let f_menu1 = Sessions::<MenuPanelModel<false>>::frame(1);
        let f_pl0 = Sessions::<MenuPanelModel<true>>::frame(0);

        // Secondary surface 1 is independent from surface 0.
        store0.open_channel(0);
        store1.open_channel(1);
        let m0 = f_menu0.get_untracked();
        let m1 = f_menu1.get_untracked();
        assert!(m0.open && m1.open);
        assert_eq!(m0.surface, 0);
        assert_eq!(m1.surface, 1);
        assert!(!f_pl0.get_untracked().open);

        // Sports panel is excluded from ordinary Menu TSX (stays native).
        let _ = store0.open_sports(
            SportsPanel::Game {
                event: EventKey("nba:test".into()),
                team: None,
                channel_page: 0,
            },
            false,
        );
        assert!(
            !f_menu0.get_untracked().open,
            "Sports panel must stay native and hide ordinary Menu TSX"
        );
        assert!(
            m1.open && f_menu1.get_untracked().open,
            "surface 1 stays unaffected by surface 0"
        );

        // Keep FakeMenuPort referenced cleanly so unused-import lint stays quiet.
        let _ = FakeMenuPort::default();
        text("menu-isolation-ok")
    }

    #[test]
    fn keyboard_to_pointer_input_switch_does_not_retire_menu_press() {
        let config = nsh_engine::EngineConfig::new(nsh_core::element::Root::of::<
            KeyboardToPointerMenuFixture,
        >());
        let mut app = crate::test_support::headless::Headless::start_controlled(config).unwrap();
        app.wait_for("text:menu-keyboard-to-pointer-ok").unwrap();
    }

    #[component]
    fn KeyboardToPointerMenuFixture() -> impl IntoElement {
        let port = TestMenuPort::new();
        let input = signal(crate::Input::Keys);
        let kit = Kit::new(
            ThemeFacts::new(signal(crate::theme::Theme::default())),
            InputFacts::new(input),
        );
        let touches = signal(0u32);
        let touch = TouchHook::new(move || touches.update(|n| *n += 1));
        let store = MenuStore::new(port.clone(), NoTasks, Quiet, SurfacesStore::new(), hooks());
        let (old_owner, menu_frame) = nsh_core::element::create_root(|| {
            bind_menu(
                0,
                MenuPanelModel::<false>::new(store, kit, computed(|| false), test_layout()),
                touch,
            )
        });

        // Open channel 0 under keyboard input so the menu paints keyboard focus.
        store.open_channel(0);
        let keys_frame = menu_frame.get_untracked();
        assert!(keys_frame.open);
        assert!(keys_frame.rows.iter().any(|r| r.focused));
        let fav_action = keys_frame
            .rows
            .iter()
            .find(|r| r.title == "Add to favorites")
            .expect("Add to favorites row")
            .action;

        // Desktop pointer travel (ChromeCommand::PointerInput) flips Input::Keys -> Input::Pointer
        // without changing the menu target or available actions.
        input.set(crate::Input::Pointer);
        let painted = menu_frame.get_untracked();
        assert!(painted.rows.iter().all(|row| !row.focused));
        assert_eq!(keys_frame.version, painted.version);

        // A press carrying the pre-pointer-move stamp must still apply to channel 0.
        send_menu_command::<false>(MenuCommand {
            surface: keys_frame.surface,
            mount: keys_frame.mount,
            version: keys_frame.version,
            action: fav_action,
            context: false,
        });
        assert_eq!(
            *port.favorites.borrow(),
            vec![0],
            "keyboard-to-pointer focus paint change must not retire a valid menu press"
        );
        assert_eq!(touches.get_untracked(), 1);

        // Replacing the owner retires the old mount and protects the replacement
        // against late disposal of old_owner.
        let port_new = TestMenuPort::new();
        let store_new = MenuStore::new(
            port_new.clone(),
            NoTasks,
            Quiet,
            SurfacesStore::new(),
            hooks(),
        );
        let (new_owner, new_frame) = nsh_core::element::create_root(|| {
            bind_menu(
                0,
                MenuPanelModel::<false>::new(store_new, kit, computed(|| false), test_layout()),
                touch,
            )
        });
        store_new.open_channel(1);
        let fresh = new_frame.get_untracked();
        assert_ne!(fresh.mount, keys_frame.mount);
        old_owner.dispose();
        send_menu_command::<false>(MenuCommand {
            surface: keys_frame.surface,
            mount: keys_frame.mount,
            version: keys_frame.version,
            action: fav_action,
            context: false,
        });
        assert!(port_new.favorites.borrow().is_empty());
        send_menu_command::<false>(MenuCommand {
            surface: fresh.surface,
            mount: fresh.mount,
            version: fresh.version,
            action: fav_action,
            context: false,
        });
        assert_eq!(*port_new.favorites.borrow(), vec![1]);
        new_owner.dispose();

        text("menu-keyboard-to-pointer-ok")
    }
}
