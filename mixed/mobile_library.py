"""Library slot expectations shared by the opt-in mobile bundle checks."""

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
    "guideInspect": "tsx-guide-inspect",
    "guideRepair": "tsx-guide-repair",
    "guideSources": "tsx-guide-sources",
    "guideSourcesModal": "tsx-guide-sources-modal",
    "playlists": "tsx-playlists",
    "wizard": "tsx-wizard",
}
LIBRARY_MARKERS = (*LIBRARY_PILOTS, *LIBRARY_SLOTS.values())
LIBRARY_PEER_MARKERS = ("peerGuideInspect", "peerGuideSources")


def library_bundle_problems(source, *, screens):
    """Read exact ID literals so the modal cannot satisfy the header check."""
    present = {pilot for pilot in LIBRARY_PILOTS if pilot in source}
    present.update(
        name for name in LIBRARY_SLOTS.values()
        if any(f"{quote}{name}{quote}" in source for quote in ('"', "'", "`"))
    )
    return [
        (f"missing {name}" if screens else f"unexpected {name}")
        for name in LIBRARY_MARKERS if (name in present) != screens
    ]
