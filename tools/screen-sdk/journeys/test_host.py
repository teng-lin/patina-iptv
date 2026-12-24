#!/usr/bin/env python3
"""Prove that each host journey passes on a sound design and fails on its own defect.

Needs NSH_CLI. Every variant is Atlas with its input frames or labels changed.
"""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import sys
import tempfile
import types
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import qualify

ATLAS = (qualify.SDK / "Atlas.tsx").read_text(encoding="utf-8")
# Run the same Atlas renderer with controlled frame mutations.
SOUND = '''
const guided = (f: Guide): Guide => f;
export const views: Views = {
  guide: (f) => atlas.guide!(guided(f)), movies: (f) => atlas.movies!(f),
  shows: (f) => atlas.shows!(f), recordings: (f) => atlas.recordings!(f),
};
'''
ROWS = "atlas.guide!(guided(f))"
FILMS, SHOWS, SAVED = "atlas.movies!(f)", "atlas.shows!(f)", "atlas.recordings!(f)"
DEFECTS = {
    "LIVE03.browse-dispatches-nothing": (ROWS, "(f.rows[8].focused && setTimeout(f.rows[8].select!, 0), atlas.guide!(guided(f)))"),
    "LIVE03.focused-station-readable": (ROWS, 'atlas.guide!(guided({ ...f, channel: "", title: "", rows: f.rows.map((r) => r.focused ? { ...r, channel: "" } : r) }))'),
    "LIVE03.playing-station-named": (ROWS, "atlas.guide!({ ...f, rows: f.rows.map(r => ({ ...r, playing: false })) })"),
    "GUIDE02.future-programme-readable": (ROWS, 'atlas.guide!({ ...f, title: "", rows: f.rows.map((r) => r.live ? r : { ...r, title: "" }) })'),
    "GUIDE02.future-not-called-current": (ROWS, 'atlas.guide!(guided({ ...f, timeSpan: "On now " + f.timeSpan }))'),
    "EPISODES04.same-name-other-season": (SHOWS, "atlas.shows!(f.page === \"detail\" ? { ...f, episodes: (kept ??= f.episodes) } : f)"),
    "EPISODES01.season-switch": (SHOWS, 'atlas.shows!(f.page === "detail" ? { ...f, seasons: f.seasons.map((s) => ({ ...s, selected: false })) } : f)'),
    "FILM02.resume-is-its-own-action": (FILMS, 'atlas.movies!(f.page === "detail" ? { ...f, actions: f.actions.map((a) => ({ ...a, run: f.actions[1].run })) } : f)'),
    "MOVIES01.category-and-results": (FILMS, 'atlas.movies!(f.page === "browse" ? { ...f, cards: f.cards.slice(0, 5) } : f)'),
    "REC02.same-title-told-apart": (SAVED, 'atlas.recordings!({ ...f, items: f.items.map((i) => ({ ...i, timeSpan: "" })) })'),
}


def variant(change=None):
    source = ATLAS.replace("export const views", "const atlas", 1) + SOUND
    if change:
        assert source.count(change[0]) == 1
        source = source.replace(*change)
    return source.replace("const atlas", "let kept: Detail[\"episodes\"] | undefined;\nconst atlas", 1)


def run(name, source):
    with tempfile.TemporaryDirectory() as temp:
        path = Path(temp, "Plugin.tsx")
        path.write_text(source, encoding="utf-8")
        session = types.SimpleNamespace(prefix=qualify.isolation(), out=Path(temp), options=types.SimpleNamespace(timeout=60))
        return qualify.Session.host(session, {"name": name, "source": path})


class HostJourneys(unittest.TestCase):
    def test_each_journey_accepts_a_sound_design_and_rejects_its_defect(self):
        self.assertEqual(set(DEFECTS), {name for name, _ in qualify.evidence(qualify.manifest(), "host")})
        with ThreadPoolExecutor(4) as pool:
            sound = pool.submit(run, "sound", variant())
            broken = {name: pool.submit(run, "broken", variant(change)) for name, change in DEFECTS.items()}
            offered, records = sound.result()
            self.assertEqual(offered, {"guide", "movies", "shows", "recordings"})
            self.assertEqual({n: r["reason"] for n, r in records.items() if r["status"] != qualify.PASS}, {})
            self.assertEqual(set(records), set(DEFECTS))
            for name, future in broken.items():
                with self.subTest(name):
                    result = future.result()[1][name]
                    self.assertEqual(result["status"], qualify.FAIL)
                    print(f"{name}: {result['reason'][:140]}")


if __name__ == "__main__":
    unittest.main()
