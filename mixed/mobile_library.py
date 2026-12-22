"""Slot expectations shared by the opt-in mobile bundle checks."""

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
    "wizard": "tsx-wizard",
}
LIBRARY_MARKERS = (*LIBRARY_PILOTS, *LIBRARY_SLOTS.values())
LIBRARY_PEER_MARKERS = ("peerGuideInspect", "peerGuideSources")

EDITOR_TSX = ("CustomGroups.tsx", "PickerChrome.tsx", "RemoteEditor.tsx")
EDITOR_PILOTS = ("CustomGroupsPilot", "PickerChrome", "RemoteEditorPilot")
EDITOR_SLOTS = {
    "guideAssignTitle": "tsx-guide-assign-title",
    "guideAssignActions": "tsx-guide-assign-actions",
    "channelPickerTitle": "tsx-channel-picker-title",
    "channelPickerActions": "tsx-channel-picker-actions",
    "customGroups": "tsx-custom-groups",
    "remoteEditor": "tsx-remote-editor",
}
EDITOR_FRAME_CALLS = (
    "PickerChrome.guideFrame(0)", "PickerChrome.channelFrame(0)",
    "customGroupsFrame()", "RemoteEditorPilot.frame()",
)
EDITOR_PEER_MARKERS = ("guideAssignPeer", "channelPickerPeer")
PLAYBACK_TSX = (
    "PlayBar.tsx", "PlayerPanels.tsx", "Multiview.tsx", "Notifications.tsx",
    "GameCheck.tsx", "CastPairing.tsx", "Parental.tsx", "Vod.tsx",
)
PLAYBACK_PILOTS = (
    "PlayBarPilot", "PlayerPanelsPilot", "MultiviewPilot", "NotificationsPilot",
    "GameCheckPilot", "CastPairingPilot", "ParentalPilot", "VodPilot",
    "NativePlayBarVolume", "NativeCastPinInput", "NativeParentalBody",
)
PLAYBACK_SLOTS = {
    "playBar": "tsx-play-bar-host",
    "playerPanel": "tsx-player-panel-host",
    "multiviewMenu": "tsx-multiview-menu",
    "gameCheck": "tsx-game-check",
    "toast": "tsx-toast-host",
    "rateMatchWarning": "tsx-rate-match-warning",
    "pictureModeTrial": "tsx-rate-match",
    "castPairing": "tsx-cast-pairing",
    "parental": "tsx-parental",
    "vodDetail": "tsx-vod-detail",
}
PLAYBACK_FRAME_CALLS = (
    "PlayBarPilot.frame(0)", "PlayerPanelsPilot.frame(0)", "MultiviewPilot.frame()",
    "NotificationsPilot.toast(0)", "NotificationsPilot.warning()", "NotificationsPilot.trial()",
    "gameCheckFrame()", "CastPairingPilot.frame()", "ParentalPilot.frame()", "vodFrame(0)",
)
PLAYBACK_PEER_MARKERS = ("peerPlayBar", "peerPlayerPanel", "peerToast", "peerUpdates", "UpdatesPilot")
MOBILE_SLOTS = {**LIBRARY_SLOTS, **EDITOR_SLOTS, **PLAYBACK_SLOTS}
LIBRARY_VIEW_SLOTS = {slot: marker for slot, marker in LIBRARY_SLOTS.items() if slot != "renderGuideInspect"}
MOBILE_VIEW_SLOTS = {slot: marker for slot, marker in MOBILE_SLOTS.items() if slot != "renderGuideInspect"}
LIBRARY_RENDERER_PROP = "renderGuideInspect={guideInspectChrome}"
LIBRARY_FRAME_PILOTS = tuple(pilot for pilot in LIBRARY_PILOTS if pilot != "GuideInspectPilot")
MOBILE_PILOTS = (*LIBRARY_PILOTS, *EDITOR_PILOTS, *PLAYBACK_PILOTS)
MOBILE_MARKERS = (*LIBRARY_MARKERS, *EDITOR_PILOTS, *EDITOR_SLOTS.values(), *PLAYBACK_PILOTS, *PLAYBACK_SLOTS.values())

MOBILE_CONTENT_MARKERS = (
    "renderVodBrowse", "tsx-vod-browse-heading", "tsx-vod-browse-empty", "sports-agenda-chrome",
)


def slot_bundle_problems(source, *, screens):
    """Read exact ID literals so the modal cannot satisfy the header check."""
    present = {pilot for pilot in MOBILE_PILOTS if pilot in source}
    present.update(
        name for name in MOBILE_SLOTS.values()
        if any(f"{quote}{name}{quote}" in source for quote in ('"', "'", "`"))
    )
    return [
        (f"missing {name}" if screens else f"unexpected {name}")
        for name in MOBILE_MARKERS if (name in present) != screens
    ]
