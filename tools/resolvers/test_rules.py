"""Offline resolver SDK contract tests using disposable directories."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

if __package__:
    from . import rules
else:
    import rules


def sport(**changes):
    return dict(kind="sport", scope="nba", group="Team feeds", channel="Local A",
                target="nba:atl") | changes


def document(*rows):
    return {"version": 1, "rules": list(rows)}


class SchemaTests(unittest.TestCase):
    def test_keys_and_expiry(self):
        rows = [sport(scope=scope, target=target, expires=10) for scope, target in (
            ("nba", "nba:atl"), ("nfl", "nfl:ari"),
            ("mlb", "fixture:espn:baseball:mlb:1"),
            ("nhl", "fixture:espn:hockey:nhl:1"),
            ("ncaaf", "fixture:espn:football:college-football:333"),
            ("premier-league", "fixture:espn:soccer:premier-league:349"),
        )]
        permanent = [sport(kind="news", scope="East", target="Station A"),
                     sport(kind="movie", scope="en", target="Return: Part Two")]
        data = document(*rows, *permanent)
        self.assertEqual(rules.active(data, 9), rows + permanent)
        self.assertEqual(rules.active(data, 10), permanent)
        self.assertEqual(rules.validate(data), document(*rows, *permanent))

    def test_exact_schema(self):
        valid = document(sport())
        for data in [None, [], {}, document(), valid | {"version": True},
                     valid | {"version": 1.0}, valid | {"extra": 0}, document(None),
                     document(sport(), sport(target="nba:bos", expires=1)),
                     document({"kind": "sport"})]:
            with self.subTest(data=data), self.assertRaises(ValueError):
                rules.validate(data)

    def test_bad_fields(self):
        for change in [dict(code="run"), dict(kind="Sport"), dict(channel=None),
                       dict(target="nfl:ari"), dict(target="nba:"),
                       dict(target="nba:bad:slug"), dict(scope="NBA"),
                       dict(scope="ncaaf", target="fixture:espn:football:ncaaf:333"),
                       *(dict(expires=x) for x in (False, 0, -1, 1.5, "1", None, 2**63)),
                       *(dict(group=x) for x in ("", " a", "a ", "a\x80b", "a\nb",
                                                 "é"*65, "\ud800", "HTTPS://a.invalid",
                                                 "a file:///x", "//example.invalid"))]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                rules.validate(document(sport(**change)))

    def test_limits(self):
        rows = [sport(group="é"*64, channel=str(i)) for i in range(128)]
        self.assertEqual(rules.validate(document(*rows)), document(*rows))
        with self.assertRaises(ValueError):
            rules.validate(document(*rows, sport()))
        large = [sport(kind="movie", scope="a"*128, group="b"*128,
                       channel=str(i).zfill(128), target="c"*128) for i in range(128)]
        with self.assertRaises(ValueError):
            rules.validate(document(*large))


class StorageTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.path = self.root / "resolvers.json"
        self.data = document(sport())

    def test_shared_profile_rejected_before_publication_or_removal(self):
        for mode in (0o777, 0o750, 0o705):
            with self.subTest(mode=mode):
                self.root.chmod(mode)
                with self.assertRaises(ValueError):
                    rules.install(self.path, self.data)
                self.assertEqual(list(self.root.iterdir()), [])
        self.root.chmod(0o700)
        rules.install(self.path, self.data)
        self.root.chmod(0o777)
        with self.assertRaises(ValueError):
            rules.load(self.path, installed=True)
        with self.assertRaises(ValueError):
            rules.remove(self.path)
        self.assertTrue(self.path.exists())

    def test_lifecycle(self):
        rules.install(self.path, self.data)
        self.assertEqual(self.path.stat().st_mode & 0o777, 0o600)
        with self.assertRaises(FileExistsError):
            rules.install(self.path, document(sport(channel="Local B")))
        self.assertEqual(rules.load(self.path), self.data)
        rules.remove(self.path)
        self.assertFalse(self.path.exists())
        rules.install(self.path, self.data)

    def test_raw_input(self):
        source = self.root / "example.json"
        raw = json.dumps(self.data).encode()
        source.write_bytes(raw.ljust(65536))
        self.assertEqual(rules.load(source), self.data)
        for bad in (raw.ljust(65537), b"\xff", b"["*2000,
                    raw.replace(b'{', b'{"version":1,', 1),
                    raw.replace(b'"kind"', b'"kind":"sport","kind"')):
            source.write_bytes(bad)
            with self.assertRaises(ValueError):
                rules.load(source)

    def test_links_and_special_files(self):
        source = self.root / "other"
        source.write_text(json.dumps(self.data))
        self.path.symlink_to(source)
        alias = self.root / "alias"
        folder = self.root / "folder"
        folder.mkdir(mode=0o700)
        alias.symlink_to(folder)
        rules.install(folder / self.path.name, self.data)
        fifo = folder / "fifo"
        os.mkfifo(fifo)
        linked = self.root / "linked"
        linked.mkdir(mode=0o700)
        os.link(source, linked / self.path.name)
        for path in (self.path, alias / self.path.name, fifo, linked / self.path.name):
            with self.assertRaises((OSError, ValueError)):
                rules.load(path)
            with self.assertRaises((OSError, ValueError)):
                rules.install(path, self.data)
            with self.assertRaises((OSError, ValueError)):
                rules.remove(path)
        self.assertTrue(self.path.is_symlink())
        self.assertEqual(json.loads(source.read_text()), self.data)
        self.assertEqual(rules.load(folder / self.path.name), self.data)

    def test_parent_alias_cannot_create(self):
        alias = self.root / "alias"
        alias.symlink_to(self.root)
        with self.assertRaises((OSError, ValueError)):
            rules.install(alias / self.path.name, self.data)
        self.assertFalse(self.path.exists())

    def test_no_partial_install(self):
        with self.assertRaises(ValueError):
            rules.install(self.path, document(sport(expires=0)))
        with patch("os.fsync", side_effect=OSError), self.assertRaises(OSError):
            rules.install(self.path, self.data)
        self.assertEqual(list(self.root.iterdir()), [])

    def test_killed_install_leaves_nothing_the_cli_cannot_manage(self):
        # Die at each system call that could split publication into two steps.
        script = (
            "import json, os, pathlib, sys; sys.path.insert(0, sys.argv[1]); import rules\n"
            "setattr(os, sys.argv[2], lambda *a, **k: os._exit(9))\n"
            "rules.install(pathlib.Path(sys.argv[3]), json.loads(sys.argv[4]))\n"
        )
        for step in ("fsync", "link", "unlink"):
            with self.subTest(step=step):
                child = subprocess.run(
                    [sys.executable, "-B", "-c", script, str(Path(rules.__file__).parent),
                     step, str(self.path), json.dumps(self.data)], timeout=30)
                # Every install syncs. It may no longer need the other calls.
                self.assertIn(child.returncode, (9,) if step == "fsync" else (0, 9))
                self.assertEqual([entry.name for entry in self.root.iterdir()], [self.path.name])
                self.assertEqual(rules.load(self.path, installed=True), self.data)
                rules.remove(self.path)
                self.assertEqual(list(self.root.iterdir()), [])

    def test_interrupted_write_is_never_valid_and_can_be_removed(self):
        rules.install(self.path, self.data)
        raw = self.path.read_bytes()
        rules.remove(self.path)
        document_end = raw.rindex(b"}")
        for size in range(document_end + 1):
            self.path.write_bytes(raw[:size])
            with self.assertRaises(ValueError):
                rules.load(self.path, installed=True)
            rules.remove(self.path)
        rules.install(self.path, self.data)
        self.assertEqual(rules.load(self.path, installed=True), self.data)

    def test_destination_name(self):
        other = self.root / "other.json"
        with self.assertRaises(ValueError):
            rules.install(other, self.data)
        other.write_text("{}")
        with self.assertRaises(ValueError):
            rules.remove(other)
        self.assertTrue(other.exists())


if __name__ == "__main__":
    unittest.main()
