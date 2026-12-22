//! The typed primary-surface bindings shared by desktop, iOS and Android Screens.
//! The desktop stager checks artifact evidence and MixedRoot reads live props.

macro_rules! required_screens_renderers {
    ($use_requirements:ident) => {
        $use_requirements! {
            library {
                render_backup => ("renderBackup", "tsx-backup"),
                render_guide_inspect => ("renderGuideInspect", "tsx-guide-inspect"),
                render_missing_favorites_banner => ("renderMissingFavoritesBanner", "tsx-missing-favorites-banner"),
                render_guide_repair => ("renderGuideRepair", "tsx-guide-repair"),
                render_playlists => ("renderPlaylists", "tsx-playlists"),
                render_playlists_modal => ("renderPlaylistsModal", "tsx-playlists-modal"),
                render_wizard => ("renderWizard", "tsx-wizard"),
            }
            screens {
                render_player_status => ("renderPlayerStatus", "tsx-player-status"),
                render_recordings => ("renderRecordings", "recording-delete-confirmation"),
                render_player_info => ("renderPlayerInfo", "tsx-player-info-header"),
                render_startup_recovery => ("renderStartupRecovery", "tsx-startup-recovery"),
                render_vod_browse => ("renderVodBrowse", "tsx-vod-browse-nav"),
                render_vod_detail => ("renderVodDetail", "tsx-vod-detail"),
                render_guide_assign_title => ("renderGuideAssignTitle", "tsx-guide-assign-title"),
                render_guide_assign_actions => ("renderGuideAssignActions", "tsx-guide-assign-actions"),
                render_channel_picker_title => ("renderChannelPickerTitle", "tsx-channel-picker-title"),
                render_channel_picker_actions => ("renderChannelPickerActions", "tsx-channel-picker-actions"),
            }
        }
    };
}

pub(crate) use required_screens_renderers;
