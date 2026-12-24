"""Check the published resolver examples through the same API authors use."""

import unittest
from pathlib import Path

if __package__:
    from . import rules
else:
    import rules


EXAMPLES = Path(__file__).with_name("examples")


class ResolverExamples(unittest.TestCase):
    def test_example_mappings(self):
        cases = [
            ("sports.json", "sport", "nba", "Team feeds", "Local A", "nba:atl"),
            ("news.json", "news", "North", "Bulletins", "Desk B", "North Desk"),
            ("movie.json", "movie", "en", "Screenings", "Screen C", "A Lantern for Orbit"),
        ]
        for filename, kind, scope, group, channel, target in cases:
            with self.subTest(filename=filename):
                data = rules.load(EXAMPLES / filename)
                self.assertEqual(data["version"], 1)
                [rule] = data["rules"]
                self.assertEqual(rule["kind"], kind)
                self.assertEqual(rule["scope"], scope)
                self.assertEqual(rule["group"], group)
                self.assertEqual(rule["channel"], channel)
                self.assertEqual(rule["target"], target)

    def test_temporary_feed_expires_at_the_stated_second(self):
        data = rules.load(EXAMPLES / "sports.json")
        feed = data["rules"][0]
        feed.update(channel="Event A", expires=2_000_000_000)
        rules.validate(data)
        self.assertEqual(rules.active(data, 1_999_999_999), [feed])
        self.assertEqual(rules.active(data, 2_000_000_000), [])

    def test_author_cannot_retarget_the_same_feed_twice(self):
        data = rules.load(EXAMPLES / "sports.json")
        data["rules"].append(dict(data["rules"][0], target="nba:bos"))
        with self.assertRaises(ValueError):
            rules.validate(data)


if __name__ == "__main__":
    unittest.main()
