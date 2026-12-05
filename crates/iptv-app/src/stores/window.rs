//! Per-window collection of converted feature stores.
//!
//! Each window root (both the main window in `shell/app.rs` and secondary
//! player windows in `playback/player_windows.rs`) provides its own
//! [`WindowStores`] via NSH context so a secondary window never inherits the
//! main window's modal stores. A store a window does not offer is `None`.

use nsh_core::prelude::{Owner, provide_context, use_context};

use crate::stores::backup::BackupStore;
use crate::stores::cast::CastStore;
use crate::stores::channels_list::ChannelsListStore;
use crate::stores::chooser::ChooserStore;
use crate::stores::chrome::ChromeStore;
use crate::stores::custom_groups::CustomGroupsStore;
use crate::stores::epg_sources::EpgSourcesStore;
use crate::stores::external_player::ExternalPlayerStore;
use crate::stores::favorites_editor::FavoritesEditorStore;
use crate::stores::guide::GuideStore;
use crate::stores::guide_assign::GuideAssignStore;
use crate::stores::guide_inspect::GuideInspectStore;
use crate::stores::guide_repair::GuideRepairStore;
use crate::stores::media::MediaStore;
use crate::stores::menu::MenuStore;
use crate::stores::multiview::MultiviewStore;
use crate::stores::organization::OrganizationStore;
use crate::stores::panels::PanelsStore;
use crate::stores::parental::ParentalStore;
use crate::stores::pip::PipStore;
use crate::stores::play_bar::PlayBarStore;
use crate::stores::player::PlayerStore;
use crate::stores::player_windows::PlayerWindowsStore;
use crate::stores::playlists::PlaylistsStore;
use crate::stores::rate_match::RateMatchStore;
use crate::stores::recordings::RecordingsStore;
use crate::stores::remote_editor::RemoteEditorStore;
use crate::stores::search::SearchStore;
use crate::stores::settings_screen::SettingsStore;
use crate::stores::shared::SharedStore;
use crate::stores::updates::UpdatesStore;
use crate::stores::vod::VodStore;
use crate::stores::wizard::WizardStore;

/// Feature stores available in one window.
#[derive(Clone, Copy, Default)]
pub(crate) struct WindowStores {
    pub(crate) backup: Option<BackupStore>,
    pub(crate) cast: Option<CastStore>,
    pub(crate) channels_list: Option<ChannelsListStore>,
    pub(crate) chooser: Option<ChooserStore>,
    pub(crate) chrome: Option<ChromeStore>,
    pub(crate) custom_groups: Option<CustomGroupsStore>,
    pub(crate) epg_sources: Option<EpgSourcesStore>,
    pub(crate) external_player: Option<ExternalPlayerStore>,
    pub(crate) favorites_editor: Option<FavoritesEditorStore>,
    pub(crate) guide: Option<GuideStore>,
    pub(crate) guide_assign: Option<GuideAssignStore>,
    pub(crate) guide_inspect: Option<GuideInspectStore>,
    pub(crate) guide_repair: Option<GuideRepairStore>,
    pub(crate) media: Option<MediaStore>,
    pub(crate) menu: Option<MenuStore>,
    pub(crate) multiview: Option<MultiviewStore>,
    pub(crate) organization: Option<OrganizationStore>,
    pub(crate) panels: Option<PanelsStore>,
    pub(crate) parental: Option<ParentalStore>,
    pub(crate) pip: Option<PipStore>,
    pub(crate) play_bar: Option<PlayBarStore>,
    pub(crate) player: Option<PlayerStore>,
    pub(crate) player_windows: Option<PlayerWindowsStore>,
    pub(crate) playlists: Option<PlaylistsStore>,
    pub(crate) rate_match: Option<RateMatchStore>,
    pub(crate) recordings: Option<RecordingsStore>,
    pub(crate) remote_editor: Option<RemoteEditorStore>,
    pub(crate) search: Option<SearchStore>,
    pub(crate) settings: Option<SettingsStore>,
    pub(crate) shared: Option<SharedStore>,
    pub(crate) updates: Option<UpdatesStore>,
    pub(crate) vod: Option<VodStore>,
    pub(crate) wizard: Option<WizardStore>,
}

/// Feature stores installed for each secondary player window.
#[derive(Clone, Copy)]
pub(crate) struct SecondaryStores {
    pub(crate) channels_list: ChannelsListStore,
    pub(crate) chooser: ChooserStore,
    pub(crate) chrome: ChromeStore,
    pub(crate) guide: GuideStore,
    pub(crate) media: MediaStore,
    pub(crate) menu: MenuStore,
    pub(crate) organization: OrganizationStore,
    pub(crate) panels: PanelsStore,
    pub(crate) parental: ParentalStore,
    pub(crate) pip: PipStore,
    pub(crate) play_bar: PlayBarStore,
    pub(crate) player: PlayerStore,
    pub(crate) player_windows: PlayerWindowsStore,
    pub(crate) search: SearchStore,
    pub(crate) shared: SharedStore,
}

impl WindowStores {
    /// Installs this window's stores on the current NSH owner.
    pub(crate) fn provide(self) {
        provide_context(self);
    }

    /// Resolves the stores installed for `owner`.
    pub(crate) fn of(owner: Owner) -> Self {
        owner.run(use_context::<Self>).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::element::create_root;

    use crate::stores::guide_assign::{GuideAssignPort, LoadedGuideData, ResolvedChannel};
    use crate::stores::ports::{BoxFuture, KeyboardPort, NoticePort, StoreNotice, TaskPort};

    struct DummyPort;
    impl GuideAssignPort for DummyPort {
        fn resolve_channel(&self, _channel: usize) -> Option<ResolvedChannel> {
            None
        }
        fn load(
            &self,
            _playlist: iptv_runtime::model::SourceId,
            _key: String,
        ) -> BoxFuture<LoadedGuideData> {
            Box::pin(async {
                LoadedGuideData {
                    channels: Vec::new(),
                    feeds: Vec::new(),
                    current: iptv_runtime::data::assign::Current::default(),
                }
            })
        }
        fn choose(
            &self,
            _playlist: iptv_runtime::model::SourceId,
            _key: String,
            _choice: iptv_runtime::data::assign::Choice,
            _on_done: Box<dyn FnOnce(iptv_runtime::data::assign::Applied)>,
        ) {
        }
    }
    impl TaskPort for DummyPort {
        fn spawn(&self, _task: BoxFuture<()>) {}
    }
    impl NoticePort for DummyPort {
        fn notify(&self, _notice: StoreNotice) {}
    }
    impl KeyboardPort for DummyPort {
        fn dismiss_keyboard(&self) {}
    }

    #[test]
    fn secondary_window_context_shadows_main_window_stores() {
        let rt = nsh_core::element::Runtime::default();
        let _entered = rt.enter();
        let (main_owner, ()) = create_root(|| {
            let main = Owner::current();
            let store = GuideAssignStore::new(DummyPort, DummyPort, DummyPort, DummyPort);
            WindowStores {
                guide_assign: Some(store),
                ..WindowStores::default()
            }
            .provide();
            assert!(WindowStores::of(main).guide_assign.is_some());

            // A child window root inherits main's context until it installs its own
            // WindowStores::default(), which shadows guide_assign to None without
            // affecting the main window.
            let (child_owner, (inherited, shadowed)) = create_root(|| {
                let child = Owner::current();
                let inherited = WindowStores::of(child).guide_assign.is_some();
                WindowStores::default().provide();
                let shadowed = WindowStores::of(child).guide_assign.is_none();
                (inherited, shadowed)
            });
            assert!(inherited, "unshadowed child owner inherits parent context");
            assert!(
                shadowed,
                "secondary window WindowStores::default() shadows parent guide_assign"
            );
            assert!(
                WindowStores::of(main).guide_assign.is_some(),
                "main window retains its own GuideAssignStore"
            );
            child_owner.dispose();
        });
        main_owner.dispose();
    }
}
