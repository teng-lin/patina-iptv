"""Offline command tests. Only the model transport is substituted."""
import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

if __package__:
    from . import resolve
else:
    import resolve


EXAMPLE = Path(__file__).parent / "examples/sports.json"


class ResolveTest(unittest.TestCase):
    def run_cli(self, *args):
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            return resolve.main(list(map(str, args)))

    def test_lifecycle(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            self.assertEqual(self.run_cli("check", EXAMPLE), 0)
            with self.assertRaises(SystemExit):
                self.run_cli("install", EXAMPLE, "--profile", root)
            self.assertEqual(list(root.iterdir()), [])
            install = ["install", EXAMPLE, "--profile", root, "--reviewed"]
            self.assertEqual(self.run_cli(*install), 0)
            self.assertEqual(self.run_cli(*install), 1)
            self.assertEqual(self.run_cli("inspect", "--profile", root), 0)
            self.assertEqual(self.run_cli("remove", "--profile", root), 0)
            self.assertEqual(list(root.iterdir()), [])

    def test_rosters(self):
        for scope in ("nba", "nfl", *resolve.rules.FIXTURES):
            directory = resolve.roster(scope)
            self.assertGreater(len(directory), 1)
            for team in directory:
                self.assertTrue(resolve.rules._team(scope, team))
        data = resolve.rules.load(EXAMPLE.resolve())
        data["rules"][0]["target"] = "nba:unknown"
        with self.assertRaises(ValueError):
            resolve.check(data)

    def test_local_proposal_is_review_only(self):
        reply = {"suggestions": [{"label": 1, "team": "nba:atl"}]}
        raw = json.dumps({"choices": [{"finish_reason": "stop", "message": {
            "role": "assistant", "content": json.dumps(reply)}}]}).encode()
        args = ["suggest", "--league", "nba", "--group", "Team feeds",
                "--model", "local", "--endpoint", "http://127.0.0.1:8000"]
        output = io.StringIO()
        source = io.TextIOWrapper(io.BytesIO(b'["token secret","Local A"]'))
        with patch.object(resolve.assist, "_post", return_value=raw) as post, \
                patch.object(resolve.sys, "stdin", source), contextlib.redirect_stdout(output):
            with self.assertRaises(SystemExit):
                self.run_cli(*args)
            post.assert_not_called()
            self.assertEqual(resolve.main([*args, "--allow-local-model"]), 0)
            body = post.call_args.args[1]
            self.assertNotIn(b"secret", body)
            self.assertNotIn(b"Team feeds", body)
            self.assertEqual(json.loads(output.getvalue()), resolve.rules.load(EXAMPLE.resolve()))


if __name__ == "__main__":
    unittest.main()
