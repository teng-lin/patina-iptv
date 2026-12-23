#!/usr/bin/env python3
"""The release-notes sources, their coverage gate, the CHANGELOG.md guard and
tools/prepare-release.py, against throwaway git repositories and a fake `gh`.
No network."""
import contextlib
from datetime import UTC, datetime, timedelta
import importlib.util
import io
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest
import unittest.mock
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
TOOLS = HERE.parent


def module(path, name):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


sources = module(HERE / "changelog-sources.py", "changelog_sources")
sections = module(HERE / "changelog_sections.py", "changelog_sections_under_test")

GIT_ENVIRONMENT = {
    "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_AUTHOR_NAME": "Synthetic", "GIT_AUTHOR_EMAIL": "synthetic@example.invalid",
    "GIT_COMMITTER_NAME": "Synthetic", "GIT_COMMITTER_EMAIL": "synthetic@example.invalid",
}
# Every test here runs git; none may read the developer's configuration.
os.environ.update(GIT_ENVIRONMENT)

BASE_CHANGELOG = "# Changelog\n\n## [Unreleased]\n\n## [1.0.0] - 2026-01-01\n\n- First release.\n"
WORKSPACE = {
    "Cargo.toml": '[workspace]\nmembers = ["crates/a"]\n\n[workspace.package]\nversion = "1.1.0-beta.1"\n',
    "crates/a/Cargo.toml": '[package]\nname = "a"\nversion = { workspace = true }\n',
    "Cargo.lock": '# synthetic\nversion = 4\n\n[[package]]\nname = "a"\nversion = "1.1.0-beta.1"\n',
    "tools/ci/package.Cargo.lock": '# synthetic\nversion = 4\n\n[[package]]\nname = "a"\nversion = "1.1.0-beta.1"\n',
    "crates/iptv-app/nsh.json": '{\n  "version": "1.1.0-beta.1"\n}\n',
    "CHANGELOG.md": BASE_CHANGELOG,
}
FAKE_GH = """import json, sys
number = int(sys.argv[3])
if number == 404:
    sys.exit("synthetic gh failure")
record = {"number": number, "title": f"Synthetic PR {number}", "labels": [{"name": "synthetic"}],
          "body": "## Release note\\r\\n\\r\\nNone - tests only.\\r\\n" + "x" * 2000,
          "headRefName": f"feature/{number}", "url": f"https://example.invalid/pull/{number}"}
sys.stdout.buffer.write(json.dumps(record, ensure_ascii=False).encode("utf-8"))
"""


def install_fake_gh(directory):
    """`gh` on PATH as a shell launcher that passes the interpreter's path as
    one quoted argument, so a path with spaces still works."""
    (directory / "fake_gh.py").write_text(FAKE_GH)
    launcher = directory / "gh"
    launcher.write_text(f'#!/bin/sh\nexec {shlex.quote(sys.executable)} {shlex.quote(str(directory / "fake_gh.py"))} "$@"\n')
    launcher.chmod(0o755)


class Repository:
    """A synthetic master branch with merged and squashed pull requests."""

    def __init__(self, root):
        self.root = Path(root)
        self.run("init", "--quiet", "--initial-branch=master")
        self.commit("Initial synthetic release", WORKSPACE)
        self.run("tag", "v1.0.0")
        # The owner of a release branch is the repository's, read from origin.
        self.run("remote", "add", "origin", "https://github.com/synthetic-owner/patina.git")

    def run(self, *arguments):
        return subprocess.run(["git", *arguments], cwd=self.root, check=True, capture_output=True,
                              text=True).stdout.strip()

    def write(self, files):
        for name, text in files.items():
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        self.run("add", "--all")

    def commit(self, subject, files=None):
        if files:
            self.write(files)
        self.run("commit", "--quiet", "--allow-empty", "-m", subject)
        return self.run("rev-parse", "HEAD")

    def merge(self, number, branch, files=None):
        """A GitHub-style merge commit of a branch with one commit."""
        local = f"pr-{number}-" + branch.replace("/", "-")
        self.run("switch", "--quiet", "-c", local)
        self.commit(f"Synthetic change {number}", files or {f"src/{local}.txt": "synthetic\n"})
        self.run("switch", "--quiet", "master")
        self.run("merge", "--quiet", "--no-ff", local, "-m", f"Merge pull request #{number} from {branch}")
        return self.run("rev-parse", "HEAD")

    def squash(self, number, title, files=None):
        return self.commit(f"{title} (#{number})", files or {f"src/{number}.txt": "synthetic\n"})

    def changelog(self):
        return (self.root / "CHANGELOG.md").read_text()


def fake_view(bodies=None):
    def view(number):
        return {"number": number, "title": f"Synthetic PR {number}", "labels": [{"name": "zeta"}, {"name": "alpha"}],
                "body": (bodies or {}).get(number, ""), "headRefName": f"feature/{number}",
                "url": f"https://example.invalid/pull/{number}"}
    return view


def changelog(section, unreleased="", version="1.1.0-beta.1"):
    return ("# Changelog\n\n" + (f"## [Unreleased]\n\n{unreleased}\n" if unreleased is not None else "")
            + f"## [{version}] - 2026-02-01\n\n{section}\n## [1.0.0] - 2026-01-01\n\n- First release.\n")


def quietly(function, *arguments, **options):
    with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
        return function(*arguments, **options)


class Fixture(unittest.TestCase):
    """v1.0.0, then: #11 merged (adds an [Unreleased] bullet), #12 squashed, a
    direct commit, #13 merged, #14 merged from a fork branch named release/x
    with code, #16 merged and #15 squashed each adding a version heading (both
    release preparations, whatever their names), and #11 again."""

    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.repo = Repository(self.temporary.name)
        self.repo.merge(11, "synthetic-owner/feature/guide", {
            "CHANGELOG.md": BASE_CHANGELOG.replace("## [Unreleased]\n", "## [Unreleased]\n\n- Guide opens faster.\n")})
        self.repo.squash(12, "Fix synthetic playback, keeping (#3) in the title")
        self.repo.commit("Direct synthetic commit")
        self.repo.merge(13, "synthetic-owner/ci/lanes")
        self.repo.merge(14, "fork-owner/release/x")
        self.repo.merge(16, "synthetic-owner/chore/notes", {
            "CHANGELOG.md": self.repo.changelog().replace("## [1.0.0]", "## [1.0.1] - 2026-01-15\n\n- Fix.\n\n## [1.0.0]")})
        self.repo.squash(15, "Tidy the synthetic notes", {
            "CHANGELOG.md": self.repo.changelog().replace("## [1.0.1]", "## [1.0.2] - 2026-01-20\n\n- Fix.\n\n## [1.0.1]")})
        self.repo.merge(11, "synthetic-owner/feature/guide-again")
        self.pulls = {11, 12, 13, 14}


class Listing(Fixture):
    def test_pull_requests_preparations_and_direct_commits_by_evidence(self):
        pulls, preparations, direct = sources.merged("v1.0.0", "HEAD", self.repo.root)
        # A fork's release/x branch with code is an ordinary pull request.
        self.assertEqual([pull["number"] for pull in pulls], [11, 12, 13, 14])
        # Adding a version heading makes a release preparation, merged or squashed.
        self.assertEqual([pull["number"] for pull in preparations], [16, 15])
        self.assertEqual([commit["subject"] for commit in direct], ["Direct synthetic commit"])
        self.assertEqual(pulls[0]["changelog_lines"], ["- Guide opens faster."])

    def test_a_release_branch_of_the_owner_that_changes_the_changelog_is_a_preparation(self):
        notes = {"CHANGELOG.md": self.repo.changelog().replace("- First release.", "- First release, refreshed.")}
        self.repo.merge(21, "synthetic-owner/release/v1.1.0-beta.1", notes)
        self.repo.merge(22, "fork-owner/release/v1.1.0-beta.1", {"CHANGELOG.md": self.repo.changelog() + "\n"})
        self.repo.merge(23, "synthetic-owner/release/v1.1.0-beta.2")
        self.repo.merge(24, "SYNTHETIC-OWNER/release/notes", {"CHANGELOG.md": self.repo.changelog() + "\n\n"})
        pulls, preparations, _ = sources.merged("v1.0.0", "HEAD", self.repo.root)
        self.assertEqual([pull["number"] for pull in preparations], [16, 15, 21])
        # A fork, a release branch with no notes and a non-version branch are pull requests.
        self.assertEqual([pull["number"] for pull in pulls], [11, 12, 13, 14, 22, 23, 24])
        # Without a GitHub origin the owner comes from the environment, else no branch counts.
        self.repo.run("remote", "remove", "origin")
        with unittest.mock.patch.dict(os.environ, {"GITHUB_REPOSITORY_OWNER": "synthetic-owner"}):
            self.assertEqual(sources.repository_owner(self.repo.root), "synthetic-owner")
        with unittest.mock.patch.dict(os.environ, {"GITHUB_REPOSITORY_OWNER": ""}):
            self.assertIsNone(sources.repository_owner(self.repo.root))
            _, preparations, _ = sources.merged("v1.0.0", "HEAD", self.repo.root)
            self.assertEqual([pull["number"] for pull in preparations], [16, 15])

    def test_the_previous_tag_is_on_the_first_parent_history(self):
        """A tag on a side branch merged after #11 is no release of master."""
        self.repo.run("switch", "--quiet", "-c", "side", "HEAD~3")
        self.repo.commit("Side work", {"src/side.txt": "synthetic\n"})
        self.repo.run("tag", "v1.0.1-beta.1")
        self.repo.run("switch", "--quiet", "master")
        self.repo.run("merge", "--quiet", "--no-ff", "side", "-m", "Merge pull request #40 from synthetic-owner/side")
        self.assertEqual(sources.default_since("1.1.0-beta.1", "HEAD", self.repo.root), "v1.0.0")
        pulls, _, _ = sources.merged(sources.default_since("1.1.0-beta.1", "HEAD", self.repo.root), "HEAD",
                                     self.repo.root)
        self.assertEqual([pull["number"] for pull in pulls], [11, 12, 13, 14, 40])

    def test_a_heading_hidden_in_a_comment_or_code_adds_no_section(self):
        hidden = self.repo.changelog() + "\n<!--\n## [9.8.7] - draft\n-->\n\n```md\n## [9.8.8]\n```\n"
        self.repo.merge(41, "synthetic-owner/feature/draft-notes", {"CHANGELOG.md": hidden})
        pulls, preparations, _ = sources.merged("v1.0.0", "HEAD", self.repo.root)
        self.assertIn(41, [pull["number"] for pull in pulls])
        self.assertNotIn(41, [entry["number"] for entry in preparations])
        self.assertEqual(sources.added_sections("HEAD", self.repo.root), [])

    def test_a_subject_with_a_unicode_line_separator_stays_one_record(self):
        self.repo.commit("Description\u2028continued")
        _, _, direct = sources.merged("v1.0.0", "HEAD", self.repo.root)
        self.assertEqual([commit["subject"] for commit in direct], ["Direct synthetic commit", "Description\u2028continued"])

    def test_the_previous_tag_skips_the_own_tag_non_releases_and_for_stable_every_beta(self):
        self.repo.run("tag", "v1.1.0-beta.1")
        self.repo.commit("After the beta")
        self.repo.run("tag", "v1.1.0-beta.2")
        self.repo.run("tag", "vendor-snapshot")
        root = self.repo.root
        self.assertEqual(sources.default_since("1.1.0-beta.2", "HEAD", root), "v1.1.0-beta.1")
        self.assertEqual(sources.default_since("1.1.0-beta.3", "HEAD", root), "v1.1.0-beta.2")
        self.assertEqual(sources.default_since("1.1.0", "HEAD", root), "v1.0.0")
        with self.assertRaisesRegex(ValueError, "--since"):
            sources.default_since("1.0.0", "v1.0.0", root)

    def test_git_configuration_cannot_change_what_is_read(self):
        self.repo.run("config", "log.showSignature", "true")
        self.repo.run("config", "diff.noprefix", "true")
        pulls, _, _ = sources.merged("v1.0.0", "HEAD", self.repo.root)
        self.assertEqual([pull["number"] for pull in pulls], [11, 12, 13, 14])

    def test_the_agent_reads_titles_bodies_release_notes_and_old_changelog_lines(self):
        bodies = {11: "## Description\r\n\r\nSynthetic.\r\n\r\n## Release note\r\n\r\nThe guide opens faster.\r\n\r\n## Pre\r\n",
                  12: "## Release note\n\n<!-- One sentence, or none. -->\n",
                  13: "### Release note\n\nNone - CI only.\n"}
        text = changelog("- Entry. <!-- #11 -->\n", unreleased="- Guide opens faster.\n")
        record = sources.sources("1.1.0-beta.1", "v1.0.0", "HEAD", self.repo.root, fake_view(bodies), text)
        self.assertEqual(record["since"], "v1.0.0")
        self.assertEqual(record["unreleased"], "- Guide opens faster.")
        self.assertEqual([entry["number"] for entry in record["release_preparations"]], [16, 15])
        self.assertEqual([entry["subject"] for entry in record["direct_commits"]], ["Direct synthetic commit"])
        first, second, third, _ = record["pull_requests"]
        self.assertEqual(first["release_note"], "The guide opens faster.")
        self.assertNotIn("\r", first["body"])
        self.assertEqual(first["changelog_lines"], ["- Guide opens faster."])
        self.assertEqual(first["labels"], ["alpha", "zeta"])
        self.assertIsNone(second["release_note"])
        self.assertEqual(third["release_note"], "none")
        compact = sources.compact(record)
        self.assertEqual(set(compact["pull_requests"][0]), {"number", "title", "labels", "release_note",
                                                            "changelog_lines", "body"})
        self.assertNotIn("<!--", compact["pull_requests"][1]["body"])
        # The default reads CHANGELOG.md at the ref, not the working tree.
        record = sources.sources("1.1.0-beta.1", "v1.0.0", "HEAD", self.repo.root, fake_view())
        self.assertEqual(record["unreleased"], "- Guide opens faster.")

    def test_release_notes_that_say_none(self):
        for body, expected in (("## Release note\r\n\r\nnone\r\n", "none"),
                               ("## Release note\n\nNone.\n", "none"),
                               ("## Release note\n\nN/A — docs only\n", "none"),
                               ("## Release notes\n\nn/a: refactor\n", "none"),
                               ("## Release note\n\nNone of the menus flicker now.\n", "None of the menus flicker now."),
                               ("<!-- Example:\n## Release note\n\nAn example.\n-->\n## Release note\n\nThe real one.\n",
                                "The real one."),
                               ("<!--\n## Release note\n\nOnly an example.\n-->\n", None),
                               ("## Release note\n\nnone\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n"
                                "https://claude.ai/code/session_x\n", "none"),
                               ("## Release note\n\nThe guide opens faster.\n\n🤖 Generated with [Claude Code](x)\n",
                                "The guide opens faster."),
                               ("## Release note\n\nnone\n---\nFooter text.\n", "none"),
                               ("## Release note\n\nnone\nCo-Authored-By: A <a@example.test>\n", "none"),
                               ("## Release note\n\n🤖 Generated with [Claude Code](x)\n", None),
                               ("## Release note\n\nCasts resume.\n---\nFooter text.\n", "Casts resume."),
                               ("## Release note\n\nCasts resume.\nco-authored-by: A <a@example.test>\n",
                                "Casts resume."),
                               ("## Release note\n\nnone\nOnly tests changed.\n", "none"),
                               ("## Release note\n\nThe list scrolls.\n--- not a rule\n",
                                "The list scrolls.\n--- not a rule"),
                               ("No section at all.", None), ("", None), (None, None)):
            with self.subTest(body=body):
                self.assertEqual(sources.release_note(body), expected)


SKIPS = "<!-- skipped:\n#13 CI only\n-->\n"
COVERED = ("### Fixed\n\n- The guide opens faster. <!-- #11 -->\n"
           "* Playback recovers\n  after a dropped stream. <!-- #12, #11 -->\n\n" + SKIPS)


class Coverage(unittest.TestCase):
    pulls = {11: "Guide", 12: "Playback", 13: "CI"}

    def errors(self, section, unreleased=""):
        return sources.coverage_errors(changelog(section, unreleased), "1.1.0-beta.1", self.pulls)

    def test_every_pull_request_cited_or_skipped_passes(self):
        self.assertEqual(self.errors(COVERED), [])
        self.assertEqual(self.errors(COVERED, unreleased=None), [])
        self.assertEqual(self.errors(COVERED, unreleased="### Added\n\n<!-- nothing yet -->\n"), [])
        self.assertEqual(self.errors(COVERED.replace("\n", "\r\n")), [])

    def test_an_uncovered_pull_request_fails(self):
        self.assertEqual(self.errors(COVERED.replace(SKIPS, "")), ["#13 (CI) has no entry and no skip record"])

    def test_only_the_trailing_comment_of_a_visible_bullet_cites(self):
        uncovered = ["#13 (CI) has no entry and no skip record"]
        for stray in ("<!-- #13 -->\n", "### Changed <!-- #13 -->\n", "A paragraph. <!-- #13 -->\n",
                      "- <!-- #13 -->\n", "  <!-- #13 -->\n"):
            with self.subTest(stray=stray):
                errors = self.errors(COVERED.replace(SKIPS, "") + "\n" + stray)
                self.assertTrue(set(uncovered) <= set(errors), errors)
        self.assertIn("an entry of ## [1.1.0-beta.1] has no visible text",
                      self.errors(COVERED + "\n- <!-- #12 -->\n"))

    def test_a_citation_or_skip_outside_the_release_fails(self):
        self.assertIn("#99 is cited or skipped but was not merged in this release",
                      self.errors(COVERED.replace("<!-- #11 -->", "<!-- #11 #99 -->")))
        self.assertIn("#98 is cited or skipped but was not merged in this release",
                      self.errors(COVERED.replace("#13 CI only", "#13 CI only\n#98 elsewhere")))

    def test_ambiguous_or_malformed_records_fail(self):
        self.assertIn("#11 is both cited and skipped", self.errors(COVERED.replace("#13 CI only", "#13 CI\n#11 x")))
        self.assertIn("#13 is skipped twice", self.errors(COVERED.replace("#13 CI only", "#13 CI\n#13 again")))
        self.assertTrue(any("is not '#N reason'" in error for error in self.errors(COVERED.replace("#13 CI only", "#13"))))

    def test_every_entry_ends_with_a_citation_star_bullets_too(self):
        errors = self.errors(COVERED + "\n* An uncited entry about #12.\n")
        self.assertEqual(len(errors), 1)
        self.assertIn("An uncited entry", errors[0])
        errors = self.errors(COVERED.replace("- The guide opens faster. <!-- #11 -->",
                                             "- The guide <!-- #11 --> opens faster."))
        self.assertTrue(any("does not end with a citation" in error for error in errors))

    def test_headings_and_bullets_inside_comments_are_not_real(self):
        tricky = COVERED.replace(SKIPS, "<!-- a note\n## [1.0.0] inside a comment\n- not an entry\n-->\n\n" + SKIPS)
        self.assertEqual(self.errors(tricky), [])
        parsed = sections.Changelog(changelog(tricky))
        self.assertEqual(parsed.body(parsed.section("1.0.0")), "\n- First release.\n")

    def test_a_comment_opened_on_the_heading_line_hides_what_it_covers(self):
        """Reproducer: slicing the section body used to drop the opener, so
        the commented-out bullet below the heading counted as an entry."""
        hidden = changelog("- Hidden entry. <!-- #13 -->\n-->\n\n" + COVERED.replace(SKIPS, ""), unreleased=None)
        hidden = hidden.replace("## [1.1.0-beta.1] - 2026-02-01\n", "## [1.1.0-beta.1] - 2026-02-01 <!-- draft\n")
        errors = sources.coverage_errors(hidden, "1.1.0-beta.1", self.pulls)
        self.assertIn("#13 (CI) has no entry and no skip record", errors)
        only_hidden = "# Changelog\n\n## [1.1.0-beta.1] <!-- draft\n- Hidden. <!-- #11 -->\n\n## [1.0.0]\n\n- First.\n"
        self.assertIn("## [1.1.0-beta.1] has no entries",
                      sources.coverage_errors(only_hidden, "1.1.0-beta.1", {11: "Guide"}))
        parsed = sections.Changelog(only_hidden)
        self.assertFalse(parsed.has_entries(parsed.section("1.1.0-beta.1")))
        # A citation must be a real comment token that ends the bullet.
        fake = COVERED.replace("<!-- #11 -->", "`<!-- #11 -->` in code").replace("<!-- #12, #11 -->", "<!-- #12 -->")
        self.assertIn("#11 (Guide) has no entry and no skip record", self.errors(fake))

    def test_a_fence_closes_only_on_its_own_marker(self):
        fenced = COVERED + "\n````md\n```\n## [1.0.0] not a heading\n- not an entry\n````\n"
        self.assertEqual(self.errors(fenced), [])
        info = COVERED + "\n```md\n```python\n- not an entry\n```\n"
        self.assertEqual(self.errors(info), [])
        parsed = sections.Changelog(changelog(fenced))
        self.assertEqual(len(parsed.entries(parsed.section("1.1.0-beta.1"))), 2)

    def test_inline_code_cannot_open_a_comment(self):
        code = COVERED.replace("- The guide opens faster. <!-- #11 -->", "- Display `<!--` markers again. <!-- #11 -->")
        self.assertEqual(self.errors(code), [])
        parsed = sections.Changelog(changelog(code))
        self.assertEqual(parsed.entries(parsed.section("1.1.0-beta.1"))[0].text, "Display `<!--` markers again.")
        # An unmatched backtick is literal, so a comment after it still opens.
        literal = COVERED.replace("- The guide opens faster. <!-- #11 -->", "- A ` alone. <!-- #11 -->")
        self.assertEqual(self.errors(literal), [])

    def test_an_unclosed_comment_hides_text_but_records_nothing(self):
        unclosed = changelog(COVERED.replace(SKIPS, ""), unreleased=None).replace(
            "\n## [1.0.0] - 2026-01-01\n\n- First release.\n", "")
        unclosed += "- CI lanes. <!-- #13"
        errors = sources.coverage_errors(unclosed, "1.1.0-beta.1", self.pulls)
        self.assertIn("entry 'CI lanes.' does not end with a citation such as <!-- #123 -->", errors)
        self.assertIn("#13 (CI) has no entry and no skip record", errors)
        parsed = sections.Changelog(changelog("<!-- since: v0.0.1\n- Hidden."))
        self.assertEqual(parsed.section_comments(parsed.section("1.1.0-beta.1")), [])

    def test_fenced_code_hides_headings_and_bullets(self):
        fenced = COVERED + "\n```md\n## [1.0.0] not a heading\n- not an entry\n<!-- #13 -->\n```\n"
        self.assertEqual(self.errors(fenced), [])
        parsed = sections.Changelog(changelog(fenced))
        self.assertEqual(len(parsed.entries(parsed.section("1.1.0-beta.1"))), 2)
        self.assertEqual([section.name for section in parsed.sections], ["Unreleased", "1.1.0-beta.1", "1.0.0"])

    def test_a_missing_empty_or_duplicate_section_or_leftover_unreleased_entries_fail(self):
        self.assertIn("## [1.1.0-beta.1] has no entries", self.errors("### Fixed\n\n" + SKIPS))
        self.assertIn("## [Unreleased] still has entries: move them into ## [1.1.0-beta.1]",
                      self.errors(COVERED, unreleased="- Leftover.\n"))
        text = "# Changelog\n\n## [Unreleased]\n\n- Guide.\n\n## [1.0.0]\n\n- First.\n"
        self.assertIn("CHANGELOG.md has no ## [1.1.0-beta.1] section",
                      sources.coverage_errors(text, "1.1.0-beta.1", self.pulls))
        # The section is exact: a longer version's heading is another release.
        self.assertIn("CHANGELOG.md has no ## [1.1.0-beta.1] section",
                      sources.coverage_errors(changelog(COVERED).replace("[1.1.0-beta.1]", "[1.1.0-beta.10]"),
                                              "1.1.0-beta.1", self.pulls))
        doubled = changelog(COVERED).replace("## [1.0.0]", "## [1.1.0-beta.1]\n\n- Again. <!-- #11 -->\n\n## [1.0.0]")
        self.assertEqual(sources.coverage_errors(doubled, "1.1.0-beta.1", self.pulls),
                         ["CHANGELOG.md has 2 ## [1.1.0-beta.1] sections"])


class Check(Fixture):
    def main(self, *arguments, environment=None):
        """Run the command line as CI does, in a child process."""
        return subprocess.run([sys.executable, str(HERE / "changelog-sources.py"), "--root", str(self.repo.root),
                               *arguments], capture_output=True, text=True, env={**os.environ, **(environment or {})})

    def prepared(self, section=COVERED + "<!-- skipped:\n#14 fork code\n-->\n", **options):
        path = self.repo.root / "prepared.md"
        path.write_text(changelog(section, unreleased=None, **options))
        return path

    def test_check_reads_git_and_the_changelog_only(self):
        path = self.prepared()
        arguments = ["check", "--version", "1.1.0-beta.1", "--changelog", str(path)]
        result = self.main(*arguments)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("covers all 4 pull requests merged since v1.0.0", result.stdout)
        self.assertIn("warning: direct commit", result.stderr)
        path.write_text(changelog(COVERED, unreleased=None))
        result = self.main(*arguments)
        self.assertEqual(result.returncode, 1)
        self.assertIn("#14", result.stderr)
        # No earlier tag: a ValueError, reported.
        result = self.main("check", "--version", "1.0.0")
        self.assertEqual(result.returncode, 1)
        self.assertIn("--since", result.stderr)
        # A git failure (an unknown ref) is reported, not a traceback.
        result = self.main("check", "--version", "1.1.0-beta.1", "--since", "v1.0.0", "--ref", "no-such-ref")
        self.assertEqual(result.returncode, 1)
        self.assertTrue(result.stderr.startswith("error: Command"), result.stderr)

    def test_check_reads_a_committed_changelog(self):
        self.repo.commit("Prepared notes", {"CHANGELOG.md": self.prepared().read_text()})
        self.repo.run("tag", "v1.1.0-beta.1")
        self.repo.commit("Later notes", {"CHANGELOG.md": BASE_CHANGELOG})
        tag = "refs/tags/v1.1.0-beta.1"
        result = self.main("check", "--version", "1.1.0-beta.1", "--ref", tag, "--changelog-ref", tag)
        self.assertEqual(result.returncode, 0, result.stderr)
        # The promotion fallback: master's notes, the tag's history. Without
        # the section, or with only a heading, it fails.
        self.assertEqual(self.main("check", "--version", "1.1.0-beta.1", "--ref", tag).returncode, 1)
        self.repo.write({"CHANGELOG.md": changelog("### Fixed\n\n", unreleased=None)})
        result = self.main("check", "--version", "1.1.0-beta.1", "--ref", tag)
        self.assertEqual(result.returncode, 1)
        self.assertIn("has no entries", result.stderr)

    def test_a_since_record_can_only_widen_the_release(self):
        self.repo.run("tag", "v1.1.0-beta.1")
        self.repo.merge(20, "synthetic-owner/feature/after")
        # beta.1 never shipped: beta.2 covers everything since v1.0.0.
        widened = "<!-- since: v1.0.0 -->\n" + COVERED.replace("<!-- #11 -->", "<!-- #11 #20 -->") \
            + "<!-- skipped:\n#14 fork code\n-->\n"
        text = changelog(widened, unreleased=None, version="1.1.0-beta.2")
        self.assertEqual(quietly(sources.check, "1.1.0-beta.2", None, "HEAD", self.repo.root, text), [])
        errors = quietly(sources.check, "1.1.0-beta.2", None, "HEAD", self.repo.root,
                         text.replace("<!-- since: v1.0.0 -->\n", ""))
        self.assertIn("#11 is cited or skipped but was not merged in this release", errors)
        self.repo.run("tag", "v1.1.0-beta.2")
        self.repo.commit("After beta.2")
        self.repo.run("tag", "v1.1.0-beta.3")
        narrowed = changelog(widened.replace("v1.0.0", "v1.1.0-beta.3"), unreleased=None, version="1.1.0-beta.3")
        with self.assertRaisesRegex(ValueError, "not an earlier commit"):
            quietly(sources.check, "1.1.0-beta.3", None, "HEAD", self.repo.root, narrowed)
        unknown = changelog(widened.replace("v1.0.0", "v0.0.9"), unreleased=None, version="1.1.0-beta.3")
        with self.assertRaisesRegex(ValueError, "not a release tag"):
            quietly(sources.check, "1.1.0-beta.3", None, "HEAD", self.repo.root, unknown)
        twice = changelog("<!-- since: v1.0.0 -->\n" + widened, unreleased=None, version="1.1.0-beta.3")
        with self.assertRaisesRegex(ValueError, "more than one since record"):
            quietly(sources.check, "1.1.0-beta.3", None, "HEAD", self.repo.root, twice)

    def test_an_explicit_since_may_only_widen_the_release(self):
        self.repo.run("tag", "vendor-snapshot")
        self.repo.run("tag", "v1.1.0-beta.1")
        self.repo.merge(20, "synthetic-owner/feature/after")
        self.repo.run("tag", "v1.1.0-beta.2")
        text = changelog("- After. <!-- #20 -->\n", unreleased=None, version="1.1.0-beta.2")
        self.assertEqual(quietly(sources.check, "1.1.0-beta.2", "v1.1.0-beta.1", "HEAD", self.repo.root, text), [])
        # A release tag on a merged side branch is an ancestor, but newer than the default.
        self.repo.merge(21, "synthetic-owner/feature/side")
        self.repo.run("tag", "v1.1.0-rc.1", "HEAD^2")
        text = changelog("- After. <!-- #20 #21 -->\n", unreleased=None, version="1.1.0-beta.2")
        self.repo.run("tag", "-d", "v1.1.0-beta.2")
        self.repo.run("tag", "v1.1.0-beta.2")
        # An orphan history's tag is no ancestor at all.
        self.repo.run("switch", "--quiet", "--orphan", "unrelated")
        self.repo.commit("Unrelated root")
        self.repo.run("tag", "v0.0.1")
        self.repo.run("switch", "--quiet", "master")
        for since, message in (("vendor-snapshot", "not a release tag"), ("v9.9.9", "not a release tag"),
                               ("v1.1.0-beta.2", "not an earlier commit"), ("v0.0.1", "not an earlier commit"),
                               ("v1.1.0-rc.1", "can only widen")):
            with self.subTest(since=since):
                with self.assertRaisesRegex(ValueError, message):
                    quietly(sources.check, "1.1.0-beta.2", since, "HEAD", self.repo.root, text)
                for command in (["check", "--version", "1.1.0-beta.2", "--since", since],
                                ["list", "--version", "1.1.0-beta.2", "--since", since]):
                    result = self.main(*command)
                    self.assertEqual(result.returncode, 1, command)
                    self.assertIn(message, result.stderr)

    def test_list_reads_the_since_record_at_the_ref(self):
        self.repo.run("tag", "v1.1.0-beta.1")
        self.repo.merge(20, "synthetic-owner/feature/after")
        widened = changelog("<!-- since: v1.0.0 -->\n- After. <!-- #20 -->\n", unreleased=None, version="1.1.0-beta.2")
        self.repo.commit("Notes with a since record", {"CHANGELOG.md": widened})
        fake = Path(self.temporary.name) / "bin"
        fake.mkdir()
        install_fake_gh(fake)
        environment = {"PATH": f"{fake}{os.pathsep}{os.environ['PATH']}"}
        result = self.main("list", "--version", "1.1.0-beta.2", "--compact", environment=environment)
        self.assertEqual(result.returncode, 0, result.stderr)
        listed = json.loads(result.stdout)
        self.assertEqual(listed["since"], "v1.0.0")
        self.assertEqual([pull["number"] for pull in listed["pull_requests"]], [11, 12, 13, 14, 20])
        result = self.main("list", "--version", "1.1.0-beta.2", "--since", "v1.1.0-beta.1", "--compact",
                           environment=environment)
        self.assertEqual(json.loads(result.stdout)["since"], "v1.1.0-beta.1")

    def test_list_writes_full_and_compact_json(self):
        fake = Path(self.temporary.name) / "bin"
        fake.mkdir()
        install_fake_gh(fake)
        environment = {"PATH": f"{fake}{os.pathsep}{os.environ['PATH']}"}
        output = self.repo.root / "target/list.json"
        result = self.main("list", "--since", "v1.0.0", "--output", str(output), environment=environment)
        self.assertEqual(result.returncode, 0, result.stderr)
        full = json.loads(output.read_text())
        self.assertEqual([pull["number"] for pull in full["pull_requests"]], [11, 12, 13, 14])
        self.assertEqual(full["pull_requests"][0]["release_note"], "none")
        result = self.main("list", "--since", "v1.0.0", "--compact", environment=environment)
        compact = json.loads(result.stdout)
        self.assertLessEqual(len(compact["pull_requests"][0]["body"]), sources.COMPACT_BODY)
        self.assertNotIn("url", compact["pull_requests"][0])


class Guard(Fixture):
    def pull_request(self, branch, files, base="master"):
        """Check out GitHub's merge commit of a one-commit PR into `base`."""
        local = "head-" + branch.replace("/", "-")
        self.repo.run("switch", "--quiet", "-c", local, base)
        self.repo.commit("Synthetic pull request", files)
        self.repo.run("switch", "--quiet", "--detach", base)
        self.repo.run("merge", "--quiet", "--no-ff", local, "-m", f"Merge {local} into {base}")

    def guard(self, branch, same=True):
        return quietly(sources.guard, branch, same, self.repo.root)

    def test_an_ordinary_pull_request_may_not_touch_the_changelog(self):
        self.pull_request("feature/quiet", {"src/quiet.txt": "synthetic\n"})
        self.assertEqual(self.guard("feature/quiet"), [])
        self.repo.run("switch", "--quiet", "master")
        self.pull_request("feature/noisy", {"CHANGELOG.md": BASE_CHANGELOG + "\n- Noise.\n"})
        for branch, same in (("feature/noisy", True), ("release/v1.1.0-beta.1", False), ("release/notes", True),
                             ("release/1.1.0-beta.1", True), ("release/v1.1.0-beta.1-fix", True)):
            with self.subTest(branch=branch, same=same):
                errors = self.guard(branch, same)
                self.assertEqual(len(errors), 1)
                self.assertIn("Release note", errors[0])

    def test_a_release_prep_branch_must_cover_its_release(self):
        complete = changelog(COVERED + "<!-- skipped:\n#14 fork code\n-->\n", unreleased=None)
        self.pull_request("release/v1.1.0-beta.1", {"CHANGELOG.md": complete})
        self.assertEqual(self.guard("release/v1.1.0-beta.1"), [])
        # The command line CI runs.
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as stderr:
            code = sources.main(["--root", str(self.repo.root), "guard", "--branch", "release/v1.1.0-beta.1",
                                 "--same-repository", "true"])
        self.assertEqual(code, 0, stderr.getvalue())
        self.assertNotIn("error", stderr.getvalue())
        self.repo.run("switch", "--quiet", "master")
        self.pull_request("release/v1.1.0-beta.1-partial",
                          {"CHANGELOG.md": changelog(COVERED, unreleased=None)})
        self.assertEqual(self.guard("release/v1.1.0-beta.1"),
                         ["#14 (Merge pull request #14 from fork-owner/release/x) has no entry and no skip record"])
        self.repo.run("switch", "--quiet", "master")
        self.pull_request("release/v1.1.0-beta.2", {"CHANGELOG.md": complete})
        errors = self.guard("release/v1.1.0-beta.2")
        self.assertIn("release/v1.1.0-beta.2 prepares 1.1.0-beta.2 but adds ## [1.1.0-beta.1]", errors)
        self.assertIn("release/v1.1.0-beta.2 prepares 1.1.0-beta.2, but the workspace version is 1.1.0-beta.1", errors)

    def test_repeated_alpha_release_prep_is_scoped_to_the_exact_version_and_repository(self):
        complete = changelog(COVERED + "<!-- skipped:\n#14 fork code\n-->\n", unreleased=None)
        complete = complete.replace("1.1.0-beta.1", "1.1.0-alpha.2")
        manifest = WORKSPACE["Cargo.toml"].replace("1.1.0-beta.1", "1.1.0-alpha.2")
        self.pull_request("release/v1.1.0-alpha.2", {"CHANGELOG.md": complete, "Cargo.toml": manifest})
        self.assertEqual(self.guard("release/v1.1.0-alpha.2"), [])
        self.assertIn("Release note", self.guard("release/v1.1.0-alpha.2", same=False)[0])
        self.assertIn("Release note", self.guard("release/v1.1.0-alpha.02")[0])
        self.assertIn("release/v1.1.0-alpha.3 prepares 1.1.0-alpha.3 but adds ## [1.1.0-alpha.2]",
                      self.guard("release/v1.1.0-alpha.3"))

    def test_fixing_released_notes_covers_the_tag_not_later_pull_requests(self):
        complete = changelog(COVERED + "<!-- skipped:\n#14 fork code\n-->\n", unreleased=None)
        self.repo.commit("Prepared notes", {"CHANGELOG.md": complete})
        self.repo.run("tag", "v1.1.0-beta.1")
        self.repo.merge(20, "synthetic-owner/feature/after-the-tag")
        self.pull_request("release/v1.1.0-beta.1", {"CHANGELOG.md": complete.replace("opens faster", "opens sooner")})
        self.assertEqual(self.guard("release/v1.1.0-beta.1"), [])
        self.repo.run("switch", "--quiet", "master")
        self.pull_request("release/v1.1.0-beta.1-broken",
                          {"CHANGELOG.md": complete.replace("<!-- #11 -->", "<!-- #11 #20 -->")})
        self.assertIn("#20 is cited or skipped but was not merged in this release", self.guard("release/v1.1.0-beta.1"))

    def merge_pull_request(self, number, branch):
        """Merge the checked-out PR head into master as GitHub does."""
        head = self.repo.run("rev-parse", "HEAD^2")
        self.repo.run("switch", "--quiet", "master")
        self.repo.run("merge", "--quiet", "--no-ff", head, "-m", f"Merge pull request #{number} from {branch}")

    def test_a_notes_only_follow_up_passes_the_guard_and_then_the_tag_gate(self):
        """Prepare, merge another PR, refresh the notes in a follow-up, merge it, tag."""
        prepared = changelog(COVERED + "<!-- skipped:\n#14 fork code\n-->\n", unreleased=None)
        self.pull_request("release/v1.1.0-beta.1", {"CHANGELOG.md": prepared})
        self.assertEqual(self.guard("release/v1.1.0-beta.1"), [])
        self.merge_pull_request(30, "synthetic-owner/release/v1.1.0-beta.1")
        self.repo.merge(31, "synthetic-owner/feature/late")
        # The tag gate on master now wants #31.
        errors = quietly(sources.check, "1.1.0-beta.1", None, "HEAD", self.repo.root)
        self.assertEqual(errors, ["#31 (Merge pull request #31 from synthetic-owner/feature/late) "
                                  "has no entry and no skip record"])
        refreshed = prepared.replace("<!-- skipped:\n#14", "- Late fix. <!-- #31 -->\n\n<!-- skipped:\n#14")
        self.pull_request("release/v1.1.0-beta.1-refresh", {"CHANGELOG.md": refreshed})
        self.assertEqual(self.guard("release/v1.1.0-beta.1"), [])
        self.merge_pull_request(32, "synthetic-owner/release/v1.1.0-beta.1")
        self.repo.run("tag", "v1.1.0-beta.1")
        # The follow-up merge is a release preparation: nothing asks to cite #32.
        self.assertEqual(quietly(sources.check, "1.1.0-beta.1", None, "HEAD", self.repo.root), [])
        result = subprocess.run([sys.executable, str(HERE / "changelog-sources.py"), "--root", str(self.repo.root),
                                 "check"], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_the_base_branch_copy_runs_on_its_own(self):
        """CI copies the checker out of the base commit and runs it elsewhere."""
        trusted = Path(self.temporary.name) / "trusted"
        trusted.mkdir()
        for name in ("changelog-sources.py", "changelog_sections.py"):
            shutil.copy(HERE / name, trusted / name)
        self.pull_request("feature/noisy", {"CHANGELOG.md": BASE_CHANGELOG + "\n- Noise.\n"})
        result = subprocess.run([sys.executable, str(trusted / "changelog-sources.py"), "--root", str(self.repo.root),
                                 "guard", "--branch", "feature/noisy", "--same-repository", "true"],
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("Release note", result.stderr)


class Prepare(Fixture):
    def setUp(self):
        super().setUp()
        for name in ("prepare-release.py", "bump-version.py", "ci/changelog-sources.py", "ci/changelog_sections.py",
                     "ci/check-coverage-floors.py", "ci/version.py"):
            shutil.copy(TOOLS / name, self.repo.root / "tools" / name)
        self.prepare = module(self.repo.root / "tools/prepare-release.py", "prepare_release")
        self.status = self.repo.run("status", "--porcelain", "--untracked-files=no")

    def test_an_untagged_version_is_kept_and_its_sources_listed(self):
        version, since, default, count, path = self.prepare.prepare(self.repo.root, view=fake_view())
        self.assertEqual((version, since, default, count), ("1.1.0-beta.1", "v1.0.0", "v1.0.0", 4))
        self.assertEqual(path, self.repo.root / "target/release-notes/1.1.0-beta.1.json")
        self.assertEqual([pull["number"] for pull in json.loads(path.read_text())["pull_requests"]], [11, 12, 13, 14])
        self.assertIn("url", json.loads(path.with_suffix(".full.json").read_text())["pull_requests"][0])
        self.assertEqual(self.repo.run("status", "--porcelain", "--untracked-files=no"), self.status)

    def test_a_bump_is_written_only_after_the_sources(self):
        def failing(number):
            raise subprocess.CalledProcessError(1, ["gh"], stderr="synthetic gh failure")
        with self.assertRaises(subprocess.CalledProcessError):
            self.prepare.prepare(self.repo.root, "beta", view=failing)
        self.assertEqual(self.repo.run("status", "--porcelain", "--untracked-files=no"), self.status)
        version, since, _, count, _ = self.prepare.prepare(self.repo.root, "beta", view=fake_view())
        self.assertEqual((version, since, count), ("1.1.0-beta.2", "v1.0.0", 4))
        self.assertIn('version = "1.1.0-beta.2"', (self.repo.root / "Cargo.toml").read_text())

    def test_since_and_tags(self):
        self.repo.run("tag", "v1.1.0-beta.1")
        with self.assertRaisesRegex(ValueError, "already tagged"):
            self.prepare.prepare(self.repo.root, view=fake_view())
        self.repo.merge(20, "synthetic-owner/feature/after")
        version, since, default, count, _ = self.prepare.prepare(self.repo.root, "beta", "v1.0.0", fake_view())
        self.assertEqual((version, since, default, count), ("1.1.0-beta.2", "v1.0.0", "v1.1.0-beta.1", 5))
        with self.assertRaisesRegex(ValueError, "not a release tag"):
            self.prepare.prepare(self.repo.root, since="v0.0.9", view=fake_view())

    def test_a_rerun_keeps_the_sections_since_record(self):
        self.repo.run("tag", "v1.1.0-beta.1")
        self.repo.merge(20, "synthetic-owner/feature/after")
        version, since, default, count, _ = self.prepare.prepare(self.repo.root, "beta", "v1.0.0", fake_view())
        self.assertEqual((version, since, default, count), ("1.1.0-beta.2", "v1.0.0", "v1.1.0-beta.1", 5))
        self.repo.write({"CHANGELOG.md": changelog("<!-- since: v1.0.0 -->\n- After. <!-- #20 -->\n",
                                                   unreleased=None, version="1.1.0-beta.2")})
        version, since, default, count, path = self.prepare.prepare(self.repo.root, view=fake_view())
        self.assertEqual((version, since, default, count), ("1.1.0-beta.2", "v1.0.0", "v1.1.0-beta.1", 5))
        self.assertEqual(json.loads(path.read_text())["since"], "v1.0.0")

    def test_a_narrowing_or_foreign_since_fails_before_anything_is_written(self):
        self.repo.run("tag", "vendor-snapshot")
        self.repo.run("tag", "v1.1.0-beta.1")
        self.repo.commit("After the beta")
        self.repo.run("tag", "v1.1.0-beta.2")
        status = self.repo.run("status", "--porcelain", "--untracked-files=no")
        for since, message in (("vendor-snapshot", "not a release tag"), ("v1.1.0-beta.2", "not an earlier commit")):
            with self.subTest(since=since), self.assertRaisesRegex(ValueError, message):
                self.prepare.prepare(self.repo.root, "beta", since, fake_view())
            self.assertEqual(self.repo.run("status", "--porcelain", "--untracked-files=no"), status)
            self.assertFalse((self.repo.root / "target/release-notes").exists())

    def test_the_command_line(self):
        fake = Path(self.temporary.name) / "bin"
        fake.mkdir()
        install_fake_gh(fake)
        environment = {**os.environ, "PATH": f"{fake}{os.pathsep}{os.environ['PATH']}"}
        script = str(self.repo.root / "tools/prepare-release.py")
        result = subprocess.run([sys.executable, script, "beta", "--since", "v1.0.0"],
                                capture_output=True, text=True, env=environment)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), str(self.repo.root / "target/release-notes/1.1.0-beta.2.json"))
        self.assertIn("4 pull requests merged since v1.0.0", result.stderr)
        self.assertIn("release/v1.1.0-beta.2", result.stderr)
        result = subprocess.run([sys.executable, script, "--since", "v0.0.9"], capture_output=True, text=True,
                                env=environment)
        self.assertEqual(result.returncode, 1)
        self.assertIn("not a release tag", result.stderr)

    def test_release_notes_use_utf8_in_an_ascii_locale(self):
        self.repo.squash(20, "Améliorer le guide généré")
        fake = Path(self.temporary.name) / "bin"
        fake.mkdir()
        install_fake_gh(fake)
        (fake / "fake_gh.py").write_text(FAKE_GH.replace("Synthetic PR", r"Synthetic \u00e9quipe"))
        environment = {
            **os.environ, "PATH": f"{fake}{os.pathsep}{os.environ['PATH']}",
            "LC_ALL": "C", "PYTHONCOERCECLOCALE": "0", "PYTHONUTF8": "0",
        }
        script = self.repo.root / "tools/prepare-release.py"
        for changelog in (BASE_CHANGELOG, BASE_CHANGELOG.replace("First release.", "Première version.")):
            with self.subTest(changelog=changelog):
                (self.repo.root / "CHANGELOG.md").write_text(changelog, encoding="utf-8")
                result = subprocess.run([sys.executable, str(script)], env=environment,
                                        capture_output=True, text=True)
                self.assertEqual(result.returncode, 0, result.stderr)
                compact = Path(result.stdout.strip())
                for artifact in (compact, compact.with_suffix(".full.json")):
                    self.assertIn("Synthetic équipe", artifact.read_text(encoding="utf-8"))

    def test_release_ratchets_using_recent_master_artifact_after_the_floor_policy(self):
        policy = Path("tools/ci/coverage-floors.toml")
        before_policy = self.repo.run("rev-parse", "HEAD")
        self.repo.commit("Add coverage policy", {
            str(policy): "a = 90.0\n",
            "Cargo.toml": WORKSPACE["Cargo.toml"].replace('["crates/a"]', '["crates/a", "crates/test-headless"]'),
            "crates/test-headless/Cargo.toml": '[package]\nname = "iptv-test-headless"\n',
        })
        with_report = self.repo.commit("Run coverage")
        self.repo.run("switch", "-c", "release/v1.1.0-beta.1")
        now = datetime.now(UTC)

        def artifact(id_, *, commit=with_report, branch="master", repo_id=10, age=0, expired=False):
            return {
                "id": id_, "created_at": (now - timedelta(days=age)).isoformat(), "expired": expired,
                "workflow_run": {"id": 100 + id_, "head_branch": branch, "head_sha": commit,
                                 "head_repository_id": repo_id, "repository_id": 10},
            }

        reports = [artifact(1, commit=before_policy), artifact(2, branch="feature"),
                   artifact(3, repo_id=11), artifact(4, expired=True), artifact(5, age=8),
                   artifact(6, commit="0" * 40), artifact(7, age=1)]
        archive = io.BytesIO()
        with ZipFile(archive, "w") as bundle:
            bundle.writestr("summary.txt", "a/src/generated.rs 100 5 95% 10 1 90% 100 5 95% 0 0 -\n"
                            "TOTAL 100 5 95% 10 1 90% 100 5 95% 0 0 -\n")

        check_output = subprocess.check_output

        def commands(args, **kwargs):
            if args[0] == "git":
                return check_output(args, **kwargs)
            self.assertEqual(args[:2], ["gh", "api"])
            if args[-1].endswith("?name=coverage&per_page=100"):
                return json.dumps({"artifacts": reports}).encode()
            self.assertTrue(args[-1].endswith("/artifacts/7/zip"))
            return archive.getvalue()

        with unittest.mock.patch.object(subprocess, "check_output", side_effect=commands):
            with contextlib.redirect_stderr(io.StringIO()) as messages:
                self.prepare.ratchet_coverage(self.repo.root)
            self.assertIn("master run 107: a 94.5%", messages.getvalue())
            self.assertEqual((self.repo.root / policy).read_text(), "a = 94.5\n")

            reports.pop()
            with contextlib.redirect_stderr(io.StringIO()) as messages:
                self.prepare.ratchet_coverage(self.repo.root)
            self.assertIn("no recent master report", messages.getvalue())
            self.assertEqual((self.repo.root / policy).read_text(), "a = 94.5\n")


if __name__ == "__main__":
    unittest.main()
