"""Offline checks for the synthetic Sports evaluation. No model or build runs."""
import json
from pathlib import Path
import tempfile
import unittest
import xml.etree.ElementTree as ET

if __package__:
    from . import evaluate, resolve
else:
    import evaluate
    import resolve


NOW = 1_800_000_030


class EvaluateTest(unittest.TestCase):
    def setUp(self):
        self.games, self.lineup = evaluate.load()

    def reply(self, pick):
        """A model transport that answers each request through `pick`."""
        def send(_url, body, _timeout):
            data = json.loads(json.loads(body)["messages"][1]["content"])
            rows = [{"label": int(index), "team": pick(label, data["teams"])}
                    for index, label in data["labels"].items()]
            return json.dumps({"choices": [{"finish_reason": "stop", "message": {
                "role": "assistant", "content": json.dumps({"suggestions": rows})}}]}).encode()
        return send

    def ask(self, pick):
        return evaluate.ask(self.lineup, endpoint="http://127.0.0.1:9", model="local",
                            transport=self.reply(pick))

    def test_lineup_is_consistent(self):
        games = {game["id"] for game in self.games}
        teams = {key for league in evaluate.SPORTS for key in resolve.roster(league)}
        self.assertEqual({row["shape"] for row in self.lineup}, evaluate.SHAPES)
        copies = {}
        for row in self.lineup:
            if ":" in row["truth"]:
                self.assertIn(row["truth"], teams)
            self.assertLessEqual(set(evaluate.carried(row["truth"], self.games)), games)
            self.assertIn(row["ask"], {"-", *evaluate.SPORTS})
            copies.setdefault((row["shape"], row["feed"]), set()).add(row["truth"])
        # Copies of a feed must agree, or the score would depend on their order.
        self.assertTrue(all(len(truths) == 1 for truths in copies.values()))

    def test_generation_is_repeatable_and_synthetic(self):
        with tempfile.TemporaryDirectory() as first, tempfile.TemporaryDirectory() as second:
            paths = [evaluate.generate(folder, NOW, 3) for folder in (first, second)]
            texts = [{key: path.read_text() for key, path in run.items()} for run in paths]
        self.assertEqual(*texts)
        rows = len(self.lineup) + 3
        self.assertEqual(texts[0]["playlist"].count("#EXTINF"), rows)
        self.assertEqual(texts[0]["playlist"].count("https://provider.example.test/"), rows)
        self.assertEqual(len(json.loads(texts[0]["labels"])["rows"]), rows)
        self.assertTrue(ET.fromstring(texts[0]["guide"]).findall("programme"))

    def test_perfect_model_needs_only_withheld_labels(self):
        truth = {row["label"]: row["truth"] for row in self.lineup}
        proposed, _, counts = self.ask(
            lambda label, teams: truth[label] if truth[label] in teams else None)
        kept, completed, review = evaluate.review(proposed, self.lineup)
        self.assertEqual(kept, proposed)
        self.assertEqual((review["retargeted"], review["rejected"]), (0, 0))
        self.assertEqual(review["added"], counts["withheld_labels"])
        self.assertEqual(len(completed), len(kept) + review["added"])
        resolve.check({"version": 1, "rules": completed})

    def test_reviewer_removes_every_wrong_proposal(self):
        proposed, _, _ = self.ask(lambda _label, teams: next(iter(teams)))
        kept, completed, review = evaluate.review(proposed, self.lineup)
        self.assertGreater(review["rejected"], 0)
        self.assertEqual(review["proposed"],
                         review["accepted"] + review["retargeted"] + review["rejected"])
        truth = {(row["group"], row["label"]): row["truth"] for row in self.lineup}
        for rule in kept + completed:
            self.assertEqual(rule["target"], truth[rule["group"], rule["channel"]])

    def test_failed_model_call_abstains(self):
        proposed, _, counts = self.ask(lambda _label, teams: next(iter(teams.values())))
        self.assertEqual(proposed, [])
        self.assertEqual(counts["failed_calls"], counts["calls"])

    def test_only_known_counts_are_accepted(self):
        self.assertEqual(evaluate.parse("channels 3\nrules.score.wrong 0\n"),
                         {"channels": 3, "rules.score.wrong": 0})
        for text in ("", "channels 3\nZyzzyva 1", "channels Zyzzyva", "channels 3\nchannels 3",
                     "channels 3 Zyzzyva", "games -1"):
            with self.subTest(text), self.assertRaises(ValueError):
                evaluate.parse(text)

    def test_saved_proposals_still_validate(self):
        for path in sorted(evaluate.DATA.glob("proposals-*.json")):
            rules = json.loads(path.read_text(encoding="utf-8"))
            resolve.check({"version": 1, "rules": rules})
            asked = {(row["ask"], row["group"], row["label"]) for row in self.lineup}
            self.assertLessEqual(
                {(rule["scope"], rule["group"], rule["channel"]) for rule in rules}, asked)

    def test_install_uses_the_reviewed_command(self):
        rule = {"kind": "sport", "scope": "nba", "group": "Team feeds",
                "channel": "Hawks Network", "target": "nba:atl"}
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            installed = evaluate.install([rule], root / "profile")
            self.assertEqual(json.loads(installed.read_text())["rules"], [rule])
            self.assertEqual(installed.stat().st_mode & 0o777, 0o600)


if __name__ == "__main__":
    unittest.main()
