"""Select exact iptv-app app tests for repository-relative changed paths."""

import re

# Guide rendering also supplies the Sports strip, empty state and live banner.
_TV = "sports_watch::strip_keeps_channel_suffixes_and_names_the_focused_feed_on_tv"
_TOUCH = "sports_watch::regressions::touch_only_live_tv_banner_has_no_hint_on_a_verified_airing"
_SPORTS = {
    _TV,
    _TOUCH,
    "sports_watch::strip_keeps_channel_suffixes_and_names_the_focused_feed_on_tablet",
    "sports_watch::nfl_strip_keeps_both_teams_on_a_tablet",
    "sports_watch::the_game_guide_explains_when_no_sport_is_airing",
}
_PLAY = "guide_player_windows::closing_during_live_authorization_does_not_publish_to_the_reused_surface"
_RECORD = "recordings::record_key_keeps_the_airing_when_focus_and_catalog_order_change"
_NAV = "guide_nav::the_timeline_pans_by_touch_and_left_reaches_retained_listings"

# Sports uses the Guide's airing identity, focus and player handoff.
_GUIDE = _SPORTS | {_PLAY, _RECORD, _NAV}


def select(paths: list[str]) -> set[str]:
    """Union all matching surfaces, including paths for removed files."""
    selected = set()
    for path in paths:
        if path.endswith((".md", ".png", ".webp")):
            continue
        if path.startswith("tools/screen-sdk/"):
            selected.update(_GUIDE)
            continue
        if not path.startswith(("crates/", "mixed/", "hosts/")):
            continue

        # Match Rust module names and mixed UI components without matching Playlists.
        words = set(re.findall(r"[a-z]+", re.sub(r"([a-z])([A-Z])", r"\1_\2", path).lower()))
        if words & {"guide", "guides", "epg", "sports", "sport", "plugin"} or path in {
            "crates/iptv-app/src/shell/screen_host.rs", "mixed/ScreenSDK.ts", "mixed/ScreenSlot.tsx",
        }:
            selected.update(_GUIDE)
        if words & {"playback", "player", "play", "tune"}:
            # Tuning can move focus and change the airing targeted by Record.
            selected.update({_PLAY, _RECORD, _NAV, _TV})
        if words & {"recordings", "recording", "record", "recorder", "capture", "dvr"}:
            # Recording and live playback share the selected airing.
            selected.update({_RECORD, _PLAY, _TOUCH})
        if words & {"nav", "navigation", "input", "back", "focus", "remote", "keymap"}:
            # Leaving a focused feed can race live authorization.
            selected.update({_NAV, _PLAY, _TV})
    return selected
