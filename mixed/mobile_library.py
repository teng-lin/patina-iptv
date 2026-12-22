"""Slot and bridge expectations shared by the opt-in mixed-screens checks."""
import re

LIBRARY_TSX = (
    "Backup.tsx", "GuideInspect.tsx", "GuideRepair.tsx", "GuideSources.tsx",
    "LibraryPanel.tsx", "Playlists.tsx", "Wizard.tsx",
)
LIBRARY_PILOTS = (
    "BackupPilot", "GuideInspectPilot", "GuideRepairPilot", "GuideSourcesPilot",
    "PlaylistsPilot", "WizardPilot",
)
LIBRARY_SLOTS = {
    "backup": "tsx-backup",
    "renderGuideInspect": "tsx-guide-inspect",
    "guideRepair": "tsx-guide-repair",
    "guideSources": "tsx-guide-sources",
    "guideSourcesModal": "tsx-guide-sources-modal",
    "playlists": "tsx-playlists",
    "playlistsModal": "tsx-playlists-modal",
    "wizard": "tsx-wizard",
}
LIBRARY_RENDERER_MARKERS = ("renderGuideInspect",)
LIBRARY_MARKERS = (*LIBRARY_PILOTS, *LIBRARY_RENDERER_MARKERS, *LIBRARY_SLOTS.values())
LIBRARY_PEER_MARKERS = ("peerGuideInspect", "peerGuideSources")

EDITOR_TSX = ("CustomGroups.tsx", "PickerChrome.tsx", "RemoteEditor.tsx")
EDITOR_PILOTS = ("CustomGroupsPilot", "PickerChrome", "RemoteEditorPilot")
EDITOR_SLOTS = {
    "renderGuideAssignTitle": "tsx-guide-assign-title",
    "renderGuideAssignActions": "tsx-guide-assign-actions",
    "renderChannelPickerTitle": "tsx-channel-picker-title",
    "renderChannelPickerActions": "tsx-channel-picker-actions",
    "customGroups": "tsx-custom-groups",
    "remoteEditor": "tsx-remote-editor",
}
EDITOR_RENDERER_PROPS = (
    "renderGuideAssignTitle",
    "renderGuideAssignActions",
    "renderChannelPickerTitle",
    "renderChannelPickerActions",
)
EDITOR_FRAME_CALLS = (
    "customGroupsFrame()", "RemoteEditorPilot.frame()",
)
EDITOR_PEER_MARKERS = ("guideAssignPeer", "channelPickerPeer")
NAVIGATION_TSX = ("Menu.tsx", "Rail.tsx")
NAVIGATION_PILOTS = ("MenuPilot", "RailPilot")
NAVIGATION_SLOTS = {
    "menu": "tsx-menu",
    "playlistMenu": "tsx-playlist-menu",
    "rail": "tsx-navigation-rail",
}
NAVIGATION_FRAME_CALLS = ("railFrame(0)", "MenuPilot.menuFrame(0)", "MenuPilot.playlistMenuFrame(0)")
DESKTOP_NAVIGATION_MARKERS = (
    "peerMenu", "peerPlaylistMenu", "peerDescription", "peerRail",
    "leaveItems", "quitDialog", "recoveryDialog", "tsx-root",
)
DESKTOP_PLAYBACK_MARKERS = (
    "CastPairingPilot", "GameCheckPilot", "MultiviewPilot", "NotificationsPilot",
    "ParentalPilot", "PlayBarPilot", "PlayerPanelsPilot", "VodPilot",
    "NativeCastPinInput", "NativeParentalBody", "NativePlayBarVolume",
    "tsx-cast-pairing-card", "tsx-game-check", "tsx-multiview-menu", "tsx-toast",
    "tsx-parental-chrome", "tsx-play-bar", "tsx-player-panel", "tsx-vod-detail",
)
# Both mobile wrappers mount the same Screens entry. Keep their artifact
# requirements and desktop exclusions aligned, including the Settings tier.
SCREENS_BUNDLE_MARKERS = (
    "SearchPilot", "RecordingsPilot", "SportsPilot", "tsx-search-title",
    "tsx-search-results", "tsx-search-status", "tsx-sports", "tsx-recordings",
    "renderSearchTitle", "renderSearchControls", "renderSearchHint",
    "renderSearchHistory", "renderSearchResults", "renderGuideInspect",
    "renderRecordings", *EDITOR_RENDERER_PROPS,
)
DESKTOP_BUNDLE_MARKERS = (
    "nsh/desktop", "peerSettings", "peerRecordings", "peerSearch", "NativeGuideGrid",
    "NativeChannelList", "UpdatesPilot", *LIBRARY_PEER_MARKERS, *EDITOR_PEER_MARKERS,
    *DESKTOP_NAVIGATION_MARKERS, *DESKTOP_PLAYBACK_MARKERS,
)
MOBILE_SLOTS = {**LIBRARY_SLOTS, **EDITOR_SLOTS, **NAVIGATION_SLOTS}
LIBRARY_VIEW_SLOTS = {slot: marker for slot, marker in LIBRARY_SLOTS.items() if slot != "renderGuideInspect"}
MOBILE_VIEW_SLOTS = {
    slot: marker for slot, marker in MOBILE_SLOTS.items()
    if slot != "renderGuideInspect" and slot not in EDITOR_RENDERER_PROPS
}
LIBRARY_RENDERER_PROP = "renderGuideInspect={guideInspectChrome}"
LIBRARY_FRAME_PILOTS = tuple(pilot for pilot in LIBRARY_PILOTS if pilot != "GuideInspectPilot")
MOBILE_PILOTS = (*LIBRARY_PILOTS, *EDITOR_PILOTS, *NAVIGATION_PILOTS)
MOBILE_MARKERS = (*MOBILE_PILOTS, *LIBRARY_RENDERER_MARKERS, *MOBILE_SLOTS.values())
# JSX prop keys that survive minification; deleted slot props must never reappear.
# Call-site expressions like GuideInspectPilot.frame(0) are mangled to alias.frame(0)
# under --release and are enforced on TSX source instead.
STALE_RENDERER_PROPS = (
    "guideInspect",
    "searchTitle",
    "searchControls",
    "searchHint",
    "searchHistory",
    "searchResults",
)
MOBILE_SLOT_BRIDGE_DEPS = (
    "/shell/mixed/backup.rs",
    "/shell/mixed/guide_inspect.rs",
    "/shell/mixed/guide_repair.rs",
    "/shell/mixed/guide_sources.rs",
    "/shell/mixed/playlists.rs",
    "/shell/mixed/wizard.rs",
    "/shell/mixed/custom_groups.rs",
    "/shell/mixed/pickers.rs",
    "/shell/mixed/remote_editor.rs",
    "/shell/mixed/menu.rs",
    "/shell/mixed/rail.rs",
)


def slot_bundle_problems(source, *, screens):
    """Read exact ID literals so the modal cannot satisfy the header check."""
    present = {pilot for pilot in MOBILE_PILOTS if pilot in source}
    present.update(
        marker for marker in LIBRARY_RENDERER_MARKERS
        if re.search(rf"\b{re.escape(marker)}\b", source)
    )
    present.update(
        name for name in MOBILE_SLOTS.values()
        if any(f"{quote}{name}{quote}" in source for quote in ('"', "'", "`"))
    )
    problems = [
        (f"missing {name}" if screens else f"unexpected {name}")
        for name in MOBILE_MARKERS if (name in present) != screens
    ]
    problems.extend(
        f"stale renderer prop {prop}"
        for prop in STALE_RENDERER_PROPS
        if re.search(rf"\b{re.escape(prop)}\b", source)
    )
    return problems
