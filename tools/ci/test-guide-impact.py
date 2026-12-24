"""Offline checks for the Guide impact map."""

import unittest

from guide_impact import select

SPORTS = {
    "sports_watch::strip_keeps_channel_suffixes_and_names_the_focused_feed_on_tablet",
    "sports_watch::strip_keeps_channel_suffixes_and_names_the_focused_feed_on_tv",
    "sports_watch::nfl_strip_keeps_both_teams_on_a_tablet",
    "sports_watch::the_game_guide_explains_when_no_sport_is_airing",
    "sports_watch::regressions::touch_only_live_tv_banner_has_no_hint_on_a_verified_airing",
}
PLAY = "guide_player_windows::closing_during_live_authorization_does_not_publish_to_the_reused_surface"
RECORD = "recordings::record_key_keeps_the_airing_when_focus_and_catalog_order_change"
NAV = "guide_nav::the_timeline_pans_by_touch_and_left_reaches_retained_listings"
GUIDE = SPORTS | {PLAY, RECORD, NAV}


class GuideImpact(unittest.TestCase):
    def test_guide_always_covers_all_eight_regressions(self):
        for path in (
            "crates/iptv-app/src/guide/grid/pan.rs",
            "crates/iptv-app/src/shell/input/guide_actions.rs",
            "crates/iptv-presentation/src/guide.rs",
            "crates/iptv-guide/src/lib.rs",
            "crates/iptv-epg/src/lib.rs",
            "mixed/GuideGallery.tsx",
            "mixed/android/build_guides.py",
            "tools/screen-sdk/kit/starter/Plugin.tsx",
        ):
            with self.subTest(path=path):
                self.assertEqual(select([path]), GUIDE)

    def test_side_dependencies(self):
        for path, required in (
            ("crates/iptv-app/src/root/sports_watch.rs", GUIDE),
            ("mixed/SportsBoards.tsx", GUIDE),
            ("crates/iptv-app/src/playback/player.rs", {PLAY, RECORD, NAV}),
            ("mixed/PlayBar.tsx", {PLAY, RECORD, NAV}),
            ("crates/iptv-runtime/src/recordings.rs", {RECORD, PLAY}),
            ("crates/iptv-nav/src/back.rs", {NAV, PLAY}),
            ("crates/iptv-app/src/shell/input/keys.rs", {NAV, PLAY}),
            ("mixed/navigation.ts", {NAV, PLAY}),
            ("crates/iptv-app/src/shell/keymap.rs", {NAV, PLAY}),
            ("crates/iptv-app/src/wiring/capture_limits.rs", {RECORD, PLAY}),
        ):
            with self.subTest(path=path):
                selected = select([path])
                self.assertLessEqual(required, selected)
                self.assertTrue(selected & SPORTS)
                self.assertEqual(len(selected), 8 if required == GUIDE else len(required) + 1)

    def test_union_duplicates_and_fresh_results(self):
        a, b = "mixed/Recordings.tsx", "mixed/navigation.ts"
        expected = select([a]) | select([b])
        self.assertEqual(select([b, a, b]), expected)
        select([a]).clear()
        self.assertEqual(select([a, b]), expected)

    def test_unrelated(self):
        self.assertEqual(select([]), set())
        self.assertEqual(select(["docs/guide.md", "mixed/Playlists.tsx", "crates/iptv-app/src/theme.rs",
                                 "crates/iptv-runtime/src/recordings_unrelated.md", "tools/ci/guide_impact.py"]), set())


if __name__ == "__main__":
    unittest.main()
