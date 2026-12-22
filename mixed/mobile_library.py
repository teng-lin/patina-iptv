"""Slot and bridge expectations shared by the opt-in mixed-screens checks."""
import re

if __package__:
    from .desktop_artifact import RECORDINGS_RENDERER, required_screens_renderer_problems
else:
    from desktop_artifact import RECORDINGS_RENDERER, required_screens_renderer_problems

SPORTS_STALE_MARKERS = ("sportsFrame", "SportsPilot.frame", "peerSports", "tsx-peer-sports")

LIBRARY_TSX = (
    "Backup.tsx", "GuideInspect.tsx", "GuideRepair.tsx", "GuideSources.tsx",
    "LibraryPanel.tsx", "MissingFavorites.tsx", "Playlists.tsx", "Wizard.tsx",
)
LIBRARY_PILOTS = (
    "BackupPilot", "GuideInspectPilot", "GuideRepairPilot", "GuideSourcesPilot",
    "MissingFavoritesPilot", "PlaylistsPilot", "WizardPilot",
)
LIBRARY_SLOTS = {
    "renderBackup": "tsx-backup",
    "renderGuideInspect": "tsx-guide-inspect",
    "renderMissingFavoritesBanner": "tsx-missing-favorites-banner",
    "renderGuideRepair": "tsx-guide-repair",
    "guideSources": "tsx-guide-sources",
    "guideSourcesModal": "tsx-guide-sources-modal",
    "renderPlaylists": "tsx-playlists",
    "renderPlaylistsModal": "tsx-playlists-modal",
    "renderWizard": "tsx-wizard",
}
LIBRARY_RENDERER_MARKERS = (
    "renderBackup",
    "renderGuideInspect",
    "renderMissingFavoritesBanner",
    "renderGuideRepair",
    "renderPlaylists",
    "renderPlaylistsModal",
    "renderWizard",
)
LIBRARY_MARKERS = (*LIBRARY_PILOTS, *LIBRARY_RENDERER_MARKERS, *LIBRARY_SLOTS.values())
LIBRARY_PEER_MARKERS = ("peerGuideInspect", "peerGuideSources")

EDITOR_TSX = ("CustomGroups.tsx", "PickerChrome.tsx", "RemoteEditor.tsx")
EDITOR_PILOTS = ("CustomGroupsPilot", "PickerChrome", "RemoteEditorPilot")
EDITOR_SLOTS = {
    "renderGuideAssignTitle": "tsx-guide-assign-title",
    "renderGuideAssignActions": "tsx-guide-assign-actions",
    "renderChannelPickerTitle": "tsx-channel-picker-title",
    "renderChannelPickerActions": "tsx-channel-picker-actions",
    "renderCustomGroups": "tsx-custom-groups",
    "renderRemoteEditor": "tsx-remote-editor",
}
EDITOR_RENDERER_PROPS = (
    "renderGuideAssignTitle",
    "renderGuideAssignActions",
    "renderChannelPickerTitle",
    "renderChannelPickerActions",
    "renderCustomGroups",
    "renderRemoteEditor",
)
EDITOR_FRAME_CALLS = ()
EDITOR_PEER_MARKERS = ("guideAssignPeer", "channelPickerPeer")
PLAYBACK_TSX = (
    "PlayBar.tsx", "PlayerPanels.tsx", "PlayerStatus.tsx", "PlayerInfo.tsx", "Multiview.tsx",
    "Notifications.tsx", "ToastBubble.tsx",
    "GameCheck.tsx", "CastPairing.tsx", "ChannelPreview.tsx", "Parental.tsx", "Vod.tsx",
)
PLAYBACK_PILOTS = (
    "PlayBarPilot", "PlayerPanelsPilot", "MultiviewPilot", "NotificationsPilot",
    "GameCheckPilot", "CastPairingPilot", "ParentalPilot", "VodPilot",
    "NativePlayBarVolume", "NativeCastPinInput", "NativeParentalBody",
)
PLAYBACK_SLOTS = {
    "playBar": "tsx-play-bar-host",
    "playerPanel": "tsx-player-panel-host",
    "renderPlayerStatus": "tsx-player-status",
    "renderPlayerInfo": "tsx-player-info-header",
    "multiviewMenu": "tsx-multiview-menu",
    "gameCheck": "tsx-game-check",
    "toast": "tsx-toast-host",
    "rateMatchWarning": "tsx-rate-match-warning",
    "pictureModeTrial": "tsx-rate-match",
    "castPairing": "tsx-cast-pairing",
    "parental": "tsx-parental",
    "renderVodDetail": "tsx-vod-detail",
}
PLAYBACK_RENDERER_PROPS = ("renderPlayerStatus", "renderVodDetail", "renderPlayerInfo")
PLAYBACK_FRAME_CALLS = (
    "PlayBarPilot.frame(0)", "PlayerPanelsPilot.frame(0)", "MultiviewPilot.frame()",
    "NotificationsPilot.toast(0)", "NotificationsPilot.warning()", "NotificationsPilot.trial()",
    "gameCheckFrame()", "CastPairingPilot.frame()", "ParentalPilot.frame()",
)
PLAYBACK_PEER_MARKERS = ("peerPlayBar", "peerPlayerPanel", "peerToast", "peerUpdates")
NAVIGATION_TSX = (
    "Menu.tsx", "Rail.tsx", "GuideHeader.tsx", "Favorites.tsx",
    "Organization.tsx", "EditorButton.tsx", "Chooser.tsx", "DeviceSync.tsx",
)
NAVIGATION_PILOTS = (
    "MenuPilot", "RailPilot", "GuideHeaderPilot", "FavoritesPilot",
    "OrganizationPilot", "ChooserPilot", "DeviceSyncPilot",
)
NAVIGATION_SLOTS = {
    "renderMenu": "tsx-menu",
    "renderPlaylistMenu": "tsx-playlist-menu",
    "renderDescription": "tsx-description-card",
    "renderGuideHeader": "tsx-guide-header-details",
    "renderGuideRuler": "tsx-guide-ruler-label",
    "renderGuideEmpty": "tsx-guide-empty-state",
    "rail": "tsx-navigation-rail",
    "favoritesHeader": "tsx-favorites-header",
    "favoritesMenu": "tsx-favorites-menu",
    "organizationHeader": "tsx-organization-header",
    "organizationControls": "tsx-organization-controls",
    "organizationModal": "tsx-organization-modal",
    "chooserItems": "tsx-chooser-items",
    "deviceSync": "tsx-device-sync",
}
NAVIGATION_RENDERER_PROPS = (
    "renderMenu",
    "renderPlaylistMenu",
    "renderDescription",
    "renderGuideHeader",
    "renderGuideRuler",
    "renderGuideEmpty",
)
NAVIGATION_FRAME_CALLS = (
    "railFrame(0)", "GuideHeaderPilot.frame(0)",
    "FavoritesPilot.frame(0)", "OrganizationPilot.frame(0)", "ChooserPilot.frame(0, false)",
    "DeviceSyncPilot.frame(0)",
)
DESKTOP_NAVIGATION_MARKERS = (
    "peerMenu", "peerPlaylistMenu", "peerDescription", "peerRail",
    "peerGuideHeader", "peerGuideRuler", "peerGuideEmpty", "peerFavorites",
    "peerOrganization", "peerChooserItems", "peerLeaveItems",
    "leaveItems", "quitDialog", "updatesNotes",
    "tsx-root",
)
RECOVERY_TSX = ("Confirmation.tsx", "Recovery.tsx")
RECOVERY_IDS = ("tsx-startup-recovery", "tsx-confirmation")
RECOVERY_BRIDGE_MARKERS = (
    "RecoveryPilot", "DialogPilot", "renderStartupRecovery", "recoveryDialog", "sendRecovery",
)
RECOVERY_MARKERS = (*RECOVERY_BRIDGE_MARKERS, *RECOVERY_IDS)
RECOVERY_SOURCE_TOKENS = (
    "DialogPilot.recoveryFrame()", "DialogPilot.sendRecovery",
    "renderStartupRecovery={startupRecoveryChrome}", "recoveryDialog=",
)
MOBILE_SLOTS = {**LIBRARY_SLOTS, **EDITOR_SLOTS, **PLAYBACK_SLOTS, **NAVIGATION_SLOTS}
LIBRARY_VIEW_SLOTS = {
    slot: marker for slot, marker in LIBRARY_SLOTS.items()
    if slot not in LIBRARY_RENDERER_MARKERS
}
MOBILE_VIEW_SLOTS = {
    slot: marker
    for slot, marker in MOBILE_SLOTS.items()
    if slot not in LIBRARY_RENDERER_MARKERS
    and slot not in EDITOR_RENDERER_PROPS
    and slot not in PLAYBACK_RENDERER_PROPS
    and slot not in NAVIGATION_RENDERER_PROPS
}
LIBRARY_RENDERER_PROPS = (
    "renderBackup={renderBackup}",
    "renderGuideInspect={guideInspectChrome}",
    "renderMissingFavoritesBanner={missingFavoritesChrome}",
    "renderGuideRepair={guideRepairChrome}",
    "renderPlaylists={playlistsHeaderChrome}",
    "renderPlaylistsModal={playlistsModalChrome}",
    "renderWizard={renderWizard}",
)
MOBILE_RENDERER_MARKERS = (*LIBRARY_RENDERER_MARKERS, *PLAYBACK_RENDERER_PROPS, *EDITOR_RENDERER_PROPS, *NAVIGATION_RENDERER_PROPS)
LIBRARY_FRAME_PILOTS = tuple(
    pilot for pilot in LIBRARY_PILOTS
    if pilot not in ("BackupPilot", "GuideInspectPilot", "MissingFavoritesPilot", "GuideRepairPilot", "PlaylistsPilot", "WizardPilot")
)
MOBILE_PILOTS = (*LIBRARY_PILOTS, *EDITOR_PILOTS, *PLAYBACK_PILOTS, *NAVIGATION_PILOTS)
MOBILE_MARKERS = (*MOBILE_PILOTS, *MOBILE_RENDERER_MARKERS, *MOBILE_SLOTS.values(), *RECOVERY_MARKERS)
MISSING_FAVORITES_CONTROL_IDS = ("missing-favorites-review", "missing-favorites-dismiss")
# JSX prop keys that survive minification; deleted slot props must never reappear.
# Call-site expressions like GuideInspectPilot.frame(0) are mangled to alias.frame(0)
# under --release and are enforced on TSX source instead.
STALE_RENDERER_PROPS = (
    "guideInspect",
    "missingFavoritesBanner",
    "vodBrowse",
    "vodDetail",
    "exitConfirmation",
    "guideAssignTitle",
    "guideAssignActions",
    "channelPickerTitle",
    "channelPickerActions",
    "guideRepair",
    "playlists",
    "playlistsModal",
    "customGroups",
    "remoteEditor",
    "searchTitle",
    "searchControls",
    "searchHint",
    "searchHistory",
    "searchResults",
    "guideHeaderDetails",
    "guideRulerLabel",
    "guideEmptyState",
    "playerStatus",
    "startupRecovery",
)
MOBILE_SLOT_BRIDGE_DEPS = (
    "/shell/mixed/backup.rs",
    "/shell/mixed/chooser.rs",
    "/shell/mixed/device_sync.rs",
    "/shell/mixed/favorites.rs",
    "/shell/mixed/guide_header.rs",
    "/shell/mixed/guide_inspect.rs",
    "/shell/mixed/guide_repair.rs",
    "/shell/mixed/guide_sources.rs",
    "/shell/mixed/organization.rs",
    "/shell/mixed/playlists.rs",
    "/shell/mixed/wizard.rs",
    "/shell/mixed/custom_groups.rs",
    "/shell/mixed/pickers.rs",
    "/shell/mixed/remote_editor.rs",
    "/shell/mixed/menu.rs",
    "/shell/mixed/missing_favorites.rs",
    "/shell/mixed/rail.rs",
    "/shell/mixed/play_bar.rs",
    "/shell/mixed/player_panels.rs",
    "/shell/mixed/multiview.rs",
    "/shell/mixed/notifications.rs",
    "/shell/mixed/game_check.rs",
    "/shell/mixed/rate_match.rs",
    "/shell/mixed/cast_pairing.rs",
    "/shell/mixed/parental.rs",
    "/shell/mixed/vod.rs",
)

MOBILE_CONTENT_MARKERS = (
    "renderVodBrowse",
    "VodBrowsePilot",
    "tsx-vod-browse-heading",
    "tsx-vod-browse-empty",
    "tsx-vod-browse-nav",
    "tsx-vod-browse-source",
    "tsx-vod-browse-tools",
    "sports-agenda-chrome",
)

# Both mobile wrappers mount the same Screens entry. Keep their artifact
# requirements and desktop exclusions aligned, including the Settings tier.
SCREENS_BUNDLE_MARKERS = (
    "SearchPilot", "RecordingsPilot", "SportsPilot", "tsx-search-title",
    "tsx-search-results", "tsx-search-status", "tsx-sports", "tsx-recordings",
    "renderSearchTitle", "renderSearchControls", "renderSearchHint",
    "renderSearchHistory", "renderSearchResults", "renderGuideInspect",
    *RECORDINGS_RENDERER, "renderSports", *EDITOR_RENDERER_PROPS,
    *NAVIGATION_RENDERER_PROPS, *PLAYBACK_RENDERER_PROPS, *MOBILE_CONTENT_MARKERS,
)
DESKTOP_PIP_MARKERS = ("renderPipControls", "PipControlsPilot", "pipControlsChrome", "tsx-pip-controls")
DESKTOP_BUNDLE_MARKERS = (
    *DESKTOP_PIP_MARKERS,
    "nsh/desktop", "peerSettings", "peerRecordings", "peerSearch", "NativeGuideGrid",
    "NativeChannelList", "renderSportsPreview", "renderSportsRail", "tsx-sports-preview",
    "tsx-sports-rail", *PLAYBACK_PEER_MARKERS, *LIBRARY_PEER_MARKERS, *EDITOR_PEER_MARKERS,
    *DESKTOP_NAVIGATION_MARKERS, *SPORTS_STALE_MARKERS,
)


# The exit toast is a renderer on Android Screens only. The shared iOS root
# can carry an undefined prop, but must not contain the Android visual marker.
ANDROID_EXIT_PROP = "renderExitConfirmation"
ANDROID_EXIT_MARKER = "tsx-exit-confirmation"
ANDROID_UPDATES_MARKERS = ("UpdatesPilot", "NativeUpdatesScroll", "tsx-update-panel", "tsx-update-notes")


# Source-only restrictions shared by the mobile wrappers. Keep the literal
# import and prop markers used by the existing packaging checks. Keep
# playlistMenu source-only: it is still a live renderer helper key in JS.
MOBILE_SOURCE_FORBIDDEN = (
    *DESKTOP_BUNDLE_MARKERS, "<Window", "guide=", "channels=",
    *(f"{prop}=" for prop in (
        *STALE_RENDERER_PROPS, "settings", "recordings", "sports", "backup", "wizard",
        "menu", "playlistMenu", "description",
    )),
    "SearchPilot.frame(", "RecordingsPilot.frame(", "PickerChrome.guideFrame(",
    "PickerChrome.channelFrame(",
    "MenuPilot.menuFrame(", "MenuPilot.playlistMenuFrame(", "MenuPilot.descriptionFrame(",
    "customGroupsFrame(", "RemoteEditorPilot.frame(",
    *(f"{pilot}.frame(" for pilot in LIBRARY_PILOTS if pilot not in LIBRARY_FRAME_PILOTS),
    *(f"frame({surface})" for surface in (1, 2, 3)),
    *(call.replace("(0", f"({surface}", 1) for call in NAVIGATION_FRAME_CALLS for surface in (1, 2, 3)),
    "ChooserPilot.frame(0, true)",
    *(f"NotificationsPilot.toast({surface})" for surface in (1, 2, 3)),
    "vodFrame(", "VodPilot.frame(",
    "searchStatus=", "SearchStatus",
)


def primary_settings_only_source_problems(source):
    # Check the explicit JSX boolean convention after masking comments and
    # quoted literals.
    code = re.sub(
        r"//[^\n]*|/\*[\s\S]*?\*/|\"(?:\\.|[^\"\\])*\"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`",
        " ", source,
    )
    props = re.findall(r"(?<![-\w])primarySettingsOnly\s*=\s*\{([^}]*)\}", code)
    if not props:
        return ["missing 'primarySettingsOnly={true}'"]
    for prop in props:
        if prop.strip() != "true":
            return [f"must not include 'primarySettingsOnly={{{prop.strip()}}}'"]
    return []


def primary_settings_only_bundle_problems(source):
    # Catch explicit falsy property values in artifacts. The mounted peer
    # workflow tests the capability itself, independent of compiler spelling.
    if re.search(
        r"(?<![-\w])(?:primarySettingsOnly|\"primarySettingsOnly\"|'primarySettingsOnly')"
        r"\s*:\s*(?:false|!\s*1|0)(?![\w.])", source,
    ):
        return ["bundle sets primarySettingsOnly to false"]
    return []


def slot_bundle_problems(source, *, screens, android=False):
    """Read exact ID literals so the modal cannot satisfy the header check."""
    present = {pilot for pilot in MOBILE_PILOTS if pilot in source}
    present.update(
        marker for marker in (*MOBILE_RENDERER_MARKERS, *RECOVERY_BRIDGE_MARKERS)
        if re.search(rf"\b{re.escape(marker)}\b", source)
    )
    present.update(
        name for name in (*MOBILE_SLOTS.values(), *MISSING_FAVORITES_CONTROL_IDS, *RECOVERY_IDS)
        if any(f"{quote}{name}{quote}" in source for quote in ('"', "'", "`"))
    )
    problems = [
        (f"missing {name}" if screens else f"unexpected {name}")
        for name in (*MOBILE_MARKERS, *MISSING_FAVORITES_CONTROL_IDS)
        if (name in present) != screens
    ]
    problems.extend(
        f"stale renderer prop {prop}"
        for prop in STALE_RENDERER_PROPS
        if re.search(rf"(?<![-\w]){re.escape(prop)}(?![-\w])", source)
    )
    if screens:
        problems.extend(required_screens_renderer_problems(source))
    problems.extend(primary_settings_only_bundle_problems(source))
    exit_present = any(f"{quote}{ANDROID_EXIT_MARKER}{quote}" in source for quote in ('"', "'", "`"))
    exit_expected = screens and android
    if exit_present != exit_expected:
        problems.append(f"{'missing' if exit_expected else 'unexpected'} {ANDROID_EXIT_MARKER}")
    if exit_expected and ANDROID_EXIT_PROP not in source:
        problems.append(f"missing {ANDROID_EXIT_PROP}")
    if not screens and ANDROID_EXIT_PROP in source:
        problems.append(f"unexpected {ANDROID_EXIT_PROP}")
    for marker in ANDROID_UPDATES_MARKERS:
        present = re.search(rf"(?<![-\w]){re.escape(marker)}(?![-\w])", source) is not None
        if present != (screens and android):
            problems.append(f"{'missing' if screens and android else 'unexpected'} {marker}")
    return problems
