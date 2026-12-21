#!/usr/bin/env python3
"""tools/ci/script-stability.py flags each shape it names, passes the fixed forms, and the list only shrinks."""
import importlib.util
from pathlib import Path
import textwrap
import unittest

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("script_stability", ROOT / "tools/ci/script-stability.py")
stability = importlib.util.module_from_spec(spec)
spec.loader.exec_module(stability)


def python_rules(source):
    return [rule for rule, *_ in stability.python_findings("tools/ci/test-probe.py", textwrap.dedent(source))]


def script_rules(source, path="tools/ci/probe.sh"):
    return [rule for rule, *_ in stability.script_findings(path, textwrap.dedent(source))]


class PythonTests(unittest.TestCase):
    def test_sleep_then_assert_is_flagged_and_a_bounded_poll_is_not(self):
        self.assertEqual(python_rules("""\
            def test_x(self):
                stop()
                time.sleep(0.2)
                self.assertEqual(children(), [])
        """), ["sleep-then-assert"])
        self.assertEqual(python_rules("""\
            def test_x(self):
                while children() and time.monotonic() < deadline:
                    time.sleep(0.05)
                self.assertEqual(children(), [])
        """), [])

    def test_old_history_in_the_real_repository_is_flagged(self):
        # The shape #1240 removed: an old commit read from the blobless helpers checkout.
        self.assertEqual(python_rules("""\
            def test_x(self):
                commit = subprocess.check_output(["git", "rev-parse", "--verify", "-q", "ce790fcc^{commit}"],
                                                 cwd=v.ROOT, text=True).strip()
                text = subprocess.check_output(["git", "show", "origin/master:Cargo.toml"], text=True)
        """), ["real-git-history", "real-git-history"])

    def test_a_fixture_repository_or_the_checked_out_head_is_not(self):
        self.assertEqual(python_rules("""\
            def test_x(self):
                subprocess.check_output(["git", "-C", str(repo), "log", "HEAD~1"], text=True)
                subprocess.check_output(["git", "show", "HEAD~1"], cwd=tmp, text=True)
                subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True)
                subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT, text=True)
        """), [])

    def test_network_without_a_timeout_is_flagged(self):
        self.assertEqual(python_rules("""\
            def test_x(self):
                subprocess.run(["gh", "api", "repos/x/y"], check=True)
                subprocess.run(["git", "fetch", "origin"], cwd=repo)
                subprocess.run(["gh", "api", "repos/x/y"], check=True, timeout=30)
        """), ["network-without-timeout", "network-without-timeout"])

    def test_an_unbounded_wait_is_flagged_unless_the_process_was_killed(self):
        self.assertEqual(python_rules("""\
            def test_x(self):
                process = subprocess.Popen(["sleep", "1"])
                process.wait()
                process.communicate(timeout=10)
                process.kill()
                process.wait()
        """), ["unbounded-wait"])

    def test_text_inside_strings_never_matches(self):
        self.assertEqual(python_rules('''\
            SCRIPT = """
            import time
            time.sleep(1)
            assert done()
            subprocess.run(["gh", "api", "x"])
            """
        '''), [])


class ScriptTests(unittest.TestCase):
    def test_create_srcfolder_is_flagged(self):
        # package-macos.sh before #1244.
        self.assertEqual(script_rules("""\
            hdiutil create -volname Patina -srcfolder target/dmg -ov -format UDZO "$dmg" || status=$?
        """), ["dmg-srcfolder"])
        self.assertEqual(script_rules("""\
            hdiutil makehybrid -quiet -hfs -hfs-volume-name "$volume" -o "$staging" "$source"
            hdiutil convert -quiet "$staging" -format UDZO -o "$image"
        """), [])

    def test_an_attach_needs_the_bounded_release(self):
        self.assertEqual(script_rules("""\
            hdiutil attach -nobrowse -mountpoint "$mount" "$dmg"
            hdiutil detach "$mount"
        """), ["attach-without-bounded-release"])
        self.assertEqual(script_rules("""\
            hdiutil attach -quiet "$staging" -nobrowse -mountpoint "$mount"
            release() { python3 tools/ci/verify-macos-dmg.py --detach "$staging"; }
        """), [])

    def test_a_retry_loop_around_teardown_is_flagged(self):
        self.assertEqual(script_rules("""\
            for attempt in 1 2 3; do
              hdiutil detach "$mount" && break
              sleep 5
            done
        """), ["retry-loop-around-mount"])
        # The retry is in the condition, one line or several.
        self.assertEqual(script_rules("""\
            until hdiutil detach "$mount"; do sleep 1; done
        """), ["retry-loop-around-mount"])
        self.assertEqual(script_rules("""\
            while ! umount /Volumes/Patina; do
              sleep 1
            done
        """), ["retry-loop-around-mount"])
        self.assertEqual(script_rules("""\
            for name in MACOS_CERTIFICATE APPLE_APP_PASSWORD; do
              test -n "${!name}"
            done
        """), [])


class SelfScan(unittest.TestCase):
    def test_the_checker_never_scans_its_own_file(self):
        # Its docstring quotes `hdiutil create -srcfolder`: scanned, it would
        # match its own rule.
        own = stability.script_findings(stability.SELF, (stability.ROOT / stability.SELF).read_text("utf-8"))
        self.assertIn("dmg-srcfolder", [rule for rule, *_ in own])
        self.assertFalse([key for key in stability.findings() if key.startswith(stability.SELF)])


class Ratchet(unittest.TestCase):
    def test_a_new_case_and_a_stale_row_both_fail(self):
        self.assertEqual(stability.problems({"a::f rule": 1}, {}), ["new: a::f rule (1)"])
        self.assertEqual(stability.problems({"a::f rule": 2}, {"a::f rule": 1}), ["new: a::f rule (2)"])
        self.assertEqual(stability.problems({}, {"a::f rule": 1}),
                         ["stale row, remove or lower it: a::f rule (listed 1, found 0)"])
        self.assertEqual(stability.problems({"a::f rule": 1}, {"a::f rule": 1}), [])

    def test_the_repository_matches_its_list(self):
        self.assertEqual(stability.problems(stability.findings(), stability.listed()), [])


if __name__ == "__main__":
    unittest.main()
