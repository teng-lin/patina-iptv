#!/usr/bin/env python3
"""Unit tests for tools/ci/repeat-changed-tests.py using synthetic git repos and fake cargo."""
from __future__ import annotations

import contextlib
import importlib.util
import io
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import textwrap
import unittest

SCRIPT = Path(__file__).with_name("repeat-changed-tests.py")
SPEC = importlib.util.spec_from_file_location("repeat_changed_tests", SCRIPT)
mod = importlib.util.module_from_spec(SPEC)
sys.modules["repeat_changed_tests"] = mod
SPEC.loader.exec_module(mod)


def _git(repo: Path, *args: str) -> str:
    proc = subprocess.run(
        ["git", *args],
        cwd=repo,
        shell=False,
        text=True,
        capture_output=True,
        timeout=30,
        check=True,
    )
    return proc.stdout.strip()


def _init_repo(path: Path) -> None:
    _git(path, "init", "-q")
    _git(path, "config", "user.name", "Test")
    _git(path, "config", "user.email", "test@example.invalid")


def _commit_files(repo: Path, files: dict[str, str], message: str) -> str:
    for rel, content in files.items():
        target = repo / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(textwrap.dedent(content), encoding="utf-8")
    _git(repo, "add", "-A")
    _git(repo, "commit", "-q", "-m", message)
    return _git(repo, "rev-parse", "HEAD")


def _write_fake_cargo(directory: Path, body: str) -> Path:
    script = directory / "fake-cargo.py"
    script.write_text("#!/usr/bin/env python3\n" + textwrap.dedent(body), encoding="utf-8")
    script.chmod(script.stat().st_mode | stat.S_IXUSR)
    return script


class RepeatChangedTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.root = Path(self._tmp.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        _init_repo(self.repo)

    def _run_cli(self, *args: str) -> tuple[int, str, str]:
        stdout = io.StringIO()
        stderr = io.StringIO()
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            code = mod.main(["--repo", str(self.repo), *args])
        return code, stdout.getvalue(), stderr.getvalue()

    def test_selects_changed_tests_across_supported_suites_and_varies_concurrency(self):
        base = _commit_files(
            self.repo,
            {
                "crates/iptv-app/tests/app/recorded.rs": """\
                    mod contract {
                        #[test]
                        fn unchanged_test() {
                            assert_eq!(1, 1);
                        }

                        #[test]
                        fn observer_replay() {
                            let s = "/* } not a brace */";
                            assert!(!s.is_empty());
                        }
                    }
                """,
                "crates/iptv-runtime/tests/it/fences.rs": """\
                    #[tokio::test(flavor = "multi_thread")]
                    async fn runtime_fence() {
                        assert!(true);
                    }
                """,
                "crates/iptv-net/src/live/tests.rs": """\
                    #[test]
                    fn net_idle_reset() {
                        assert_eq!(2 + 2, 4);
                    }
                """,
            },
            "base",
        )
        _commit_files(
            self.repo,
            {
                "crates/iptv-app/tests/app/recorded.rs": """\
                    mod contract {
                        #[test]
                        fn unchanged_test() {
                            assert_eq!(1, 1);
                        }

                        #[test]
                        fn observer_replay() {
                            let s = "/* } not a brace */";
                            assert_eq!(s.len(), 19);
                        }
                    }
                """,
                "crates/iptv-runtime/tests/it/fences.rs": """\
                    #[tokio::test(flavor = "multi_thread")]
                    async fn runtime_fence() {
                        assert_eq!(1, 1);
                    }
                """,
                "crates/iptv-net/src/live/tests.rs": """\
                    #[test]
                    fn net_idle_reset() {
                        assert_eq!(2 + 3, 5);
                    }
                """,
                "crates/iptv-app/tests/native_player.rs": """\
                    #[test]
                    fn gtk_only() {}
                """,
                "crates/iptv-core/src/lib.rs": "pub fn x() -> u32 { 1 }\n",
                "crates/iptv-sync/src/transport/tests.rs": "#[tokio::test]\nasync fn save_ack() {}\n",
            },
            "change",
        )

        code, out, err = self._run_cli("--base", base, "--runs", "6", "--dry-run")
        self.assertEqual(code, 0, err)
        self.assertIn("recorded::contract::observer_replay", out)
        self.assertNotIn("unchanged_test", out)
        self.assertIn("fences::runtime_fence", out)
        self.assertIn("live::tests::net_idle_reset", out)
        self.assertIn("transport::tests::save_ack", out)
        self.assertIn("-p iptv-sync --features native --lib -- --exact", out)
        self.assertIn("unsupported iptv-app scope: crates/iptv-app/tests/native_player.rs", out)
        self.assertIn("unsupported crate (iptv-core): crates/iptv-core/src/lib.rs", out)
        self.assertIn("threads=[1, 4, 2, 8, 1, 4]", out)
        self.assertIn("--features test-support --test app -- --exact --test-threads=1", out)
        self.assertIn("-p iptv-runtime --features test-support --test it -- --exact --test-threads=4", out)
        self.assertIn("-p iptv-net --lib -- --exact --test-threads=2", out)

        for part, selected, other in [("app", "observer_replay", "net_idle_reset"),
                                      ("core", "net_idle_reset", "observer_replay")]:
            code, out, err = self._run_cli("--base", base, "--part", part, "--dry-run")
            self.assertEqual(code, 0, err)
            self.assertIn(selected, out)
            self.assertNotIn(other, out)

    def test_weekly_controls_are_exact_and_independent_of_git_history(self):
        code, out, err = self._run_cli("--socket-controls", "--runs", "2", "--dry-run")
        self.assertEqual(code, 0, err)
        self.assertIn("--exact --test-threads=4 live::tests::socket_traces", out)
        self.assertIn("live::tests::partial_progress_resets_the_write_idle_deadline", out)

    def test_helper_only_change_leaves_coverage_to_the_host_suite(self):
        base = _commit_files(
            self.repo,
            {
                "crates/iptv-app/tests/app/helper.rs": "pub fn helper() -> usize { 1 }\n",
            },
            "base",
        )
        _commit_files(
            self.repo,
            {
                "crates/iptv-app/tests/app/helper.rs": "pub fn helper() -> usize { 2 }\n",
            },
            "helper change only",
        )

        code, _, err = self._run_cli("--base", base, "--runs", "2", "--dry-run")
        self.assertEqual(code, 0, err)

    def test_fails_closed_when_cargo_reports_zero_passed(self):
        base = _commit_files(
            self.repo,
            {"crates/iptv-net/tests/it/net.rs": "#[test]\nfn alpha() {}\n"},
            "base",
        )
        _commit_files(
            self.repo,
            {"crates/iptv-net/tests/it/net.rs": "#[test]\nfn alpha() { assert!(true); }\n"},
            "edit",
        )
        fake = _write_fake_cargo(
            self.root,
            """\
            import sys
            if "--no-run" in sys.argv:
                sys.exit(0)
            print("test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out")
            """,
        )

        code, _, err = self._run_cli("--base", base, "--runs", "2", "--cargo", str(fake))
        self.assertEqual(code, 1)
        self.assertIn("matched 0 test(s), expected at least 1", err)

    def test_fails_closed_on_build_failure(self):
        base = _commit_files(
            self.repo,
            {"crates/iptv-runtime/tests/it/a.rs": "#[test]\nfn one() {}\n"},
            "base",
        )
        _commit_files(
            self.repo,
            {"crates/iptv-runtime/tests/it/a.rs": "#[test]\nfn one() { assert!(true); }\n"},
            "edit",
        )
        fake = _write_fake_cargo(
            self.root,
            """\
            import sys
            sys.stderr.write("error[E0425]: cannot find value\\n")
            sys.exit(101)
            """,
        )

        code, _, err = self._run_cli("--base", base, "--runs", "2", "--cargo", str(fake))
        self.assertEqual(code, 1)
        self.assertIn("build failed", err)

    def test_fails_closed_on_later_run_failure_and_tracks_concurrency(self):
        base = _commit_files(
            self.repo,
            {"crates/iptv-app/tests/app/sample.rs": "#[test]\nfn flaky_case() {}\n"},
            "base",
        )
        _commit_files(
            self.repo,
            {"crates/iptv-app/tests/app/sample.rs": "#[test]\nfn flaky_case() { assert!(true); }\n"},
            "edit",
        )
        log = self.root / "invocations.log"
        fake = _write_fake_cargo(
            self.root,
            f"""\
            from pathlib import Path
            import sys
            log = Path({str(log)!r})
            args = sys.argv[1:]
            with log.open("a", encoding="utf-8") as fh:
                fh.write(" ".join(args) + "\\n")
            if "--no-run" in args:
                sys.exit(0)
            if "--test-threads=4" in args:
                print("test result: FAILED. 0 passed; 1 failed; 0 ignored;")
                sys.exit(101)
            print("test result: ok. 1 passed; 0 failed; 0 ignored;")
            """,
        )

        code, out, err = self._run_cli("--base", base, "--runs", "4", "--cargo", str(fake))
        self.assertEqual(code, 1)
        self.assertIn("ok: run 1/4 (--test-threads=1, passed=1)", out)
        self.assertIn("run 2/4 (--test-threads=4) failed", err)
        recorded = log.read_text(encoding="utf-8").splitlines()
        self.assertEqual(len(recorded), 3)  # 1 build + 2 runs (stopped on run 2)

    def test_fails_closed_on_timeout(self):
        base = _commit_files(
            self.repo,
            {"crates/iptv-net/tests/it/slow.rs": "#[test]\nfn hangs() {}\n"},
            "base",
        )
        _commit_files(
            self.repo,
            {"crates/iptv-net/tests/it/slow.rs": "#[test]\nfn hangs() { assert!(true); }\n"},
            "edit",
        )
        fake = _write_fake_cargo(
            self.root,
            """\
            import signal, sys
            if "--no-run" in sys.argv:
                sys.exit(0)
            signal.pause()
            """,
        )

        code, _, err = self._run_cli(
            "--base", base, "--runs", "2", "--timeout", "0.2", "--cargo", str(fake)
        )
        self.assertEqual(code, 1)
        self.assertIn("timed out", err)

    def test_rejects_flag_like_base_ref(self):
        _commit_files(self.repo, {"README.md": "hello\n"}, "base")
        code, _, err = self._run_cli("--base=--exec=evil", "--dry-run")
        self.assertEqual(code, 1)
        self.assertIn("invalid --base ref", err)

    def test_caps_selected_tests_deterministically_and_skips_ignored(self):
        base = _commit_files(
            self.repo,
            {
                "crates/iptv-net/tests/it/many.rs": """\
                    #[test]
                    fn t_c() {}
                    #[test]
                    fn t_a() {}
                    #[test]
                    fn t_b() {}
                    #[test]
                    #[ignore]
                    fn t_ignored() {}
                """,
            },
            "base",
        )
        _commit_files(
            self.repo,
            {
                "crates/iptv-net/tests/it/many.rs": """\
                    #[test]
                    fn t_c() { assert!(true); }
                    #[test]
                    fn t_a() { assert!(true); }
                    #[test]
                    fn t_b() { assert!(true); }
                    #[test]
                    #[ignore]
                    fn t_ignored() { assert!(true); }
                """,
            },
            "edit all",
        )

        code, out, err = self._run_cli(
            "--base", base, "--runs", "2", "--max-tests", "2", "--dry-run"
        )
        self.assertEqual(code, 0, err)
        self.assertIn("many::t_a", out)
        self.assertIn("many::t_b", out)
        self.assertNotIn("many::t_c", out)
        self.assertIn("omitted 1 additional test(s)", out)
        self.assertIn("iptv-net:it::many::t_ignored", out)

    def test_names_tests_in_macro_generated_modules_once_per_call(self):
        source = """\
            macro_rules! per_device {{
                ($name:ident, $device:expr) => {{
                    mod $name {{
                        #[test]
                        fn generated_case() {{
                            assert_eq!($device, {value});
                        }}
                    }}
                }};
            }}
            per_device!(on_a_tv, 1);
            per_device!(on_a_phone, 1);

            macro_rules! other_cases {{
                ($name:ident) => {{
                    #[test]
                    fn $name() {{}}
                }};
            }}
            other_cases!(unrelated);

            #[test]
            fn plain_case() {{}}
        """
        root = "crates/iptv-app/tests/app/main.rs"
        case = "crates/iptv-app/tests/app/devices.rs"
        base = _commit_files(self.repo, {root: "mod devices;\n", case: source.format(value="1")}, "base")
        _commit_files(self.repo, {case: source.format(value="1 + 0")}, "edit the macro")

        code, out, err = self._run_cli("--base", base, "--runs", "2", "--dry-run")
        self.assertEqual(code, 0, err)
        self.assertIn("  * devices::on_a_tv::generated_case\n", out)
        self.assertIn("  * devices::on_a_phone::generated_case\n", out)
        self.assertNotIn("$name", out)
        self.assertNotIn("devices::generated_case", out)
        self.assertNotIn("plain_case", out)
        self.assertNotIn("unrelated", out)

    def test_resolves_path_aliased_modules_in_harness_and_lib(self):
        base = _commit_files(
            self.repo,
            {
                "crates/iptv-app/tests/app/main.rs": "mod sports_watch;\n",
                "crates/iptv-app/tests/app/sports_watch.rs": """\
                    #[path = "sports_lineup.rs"]
                    mod lineup;
                """,
                "crates/iptv-app/tests/app/sports_lineup.rs": """\
                    #[test]
                    fn lineup_case() {
                        assert_eq!(1, 1);
                    }
                """,
                "crates/iptv-runtime/src/lib.rs": """\
                    #[path = "aliased_impl.rs"]
                    mod alias;
                """,
                "crates/iptv-runtime/src/aliased_impl.rs": """\
                    #[test]
                    fn lib_aliased_case() {
                        assert_eq!(2, 2);
                    }
                """,
            },
            "base",
        )
        _commit_files(
            self.repo,
            {
                "crates/iptv-app/tests/app/sports_lineup.rs": """\
                    #[test]
                    fn lineup_case() {
                        assert_eq!(1 + 1, 2);
                    }
                """,
                "crates/iptv-runtime/src/aliased_impl.rs": """\
                    #[test]
                    fn lib_aliased_case() {
                        assert_eq!(2 + 2, 4);
                    }
                """,
            },
            "edit aliased tests",
        )

        code, out, err = self._run_cli("--base", base, "--runs", "2", "--dry-run")
        self.assertEqual(code, 0, err)
        self.assertIn("sports_watch::lineup::lineup_case", out)
        self.assertNotIn("sports_lineup::lineup_case", out)
        self.assertIn("alias::lib_aliased_case", out)
        self.assertNotIn("aliased_impl::lib_aliased_case", out)

    def test_excludes_cfg_inactive_tests_and_modules_on_current_target(self):
        base = _commit_files(
            self.repo,
            {
                "crates/iptv-runtime/src/lib.rs": """\
                    #[cfg(feature = "mixed-screens")]
                    pub use shell::mixed;
                    mod updates;
                    #[cfg(windows)]
                    mod win_only_mod;
                """,
                "crates/iptv-runtime/src/updates.rs": """\
                    #[cfg(feature = "mixed-screens")]
                    pub use shell::mixed;
                    #[test]
                    fn cross_platform_case() {
                        assert!(true);
                    }

                    #[cfg(windows)]
                    #[test]
                    fn windows_only_case() {
                        assert!(true);
                    }

                    #[cfg(target_os = "macos")]
                    mod macos_only {
                        #[test]
                        fn macos_case() {
                            assert!(true);
                        }
                    }
                """,
                "crates/iptv-runtime/src/win_only_mod.rs": """\
                    #[test]
                    fn win_mod_case() {
                        assert!(true);
                    }
                """,
            },
            "base",
        )
        _commit_files(
            self.repo,
            {
                "crates/iptv-runtime/src/updates.rs": """\
                    #[cfg(feature = "mixed-screens")]
                    pub use shell::mixed;
                    #[test]
                    fn cross_platform_case() {
                        assert_eq!(1, 1);
                    }

                    #[cfg(windows)]
                    #[test]
                    fn windows_only_case() {
                        assert_eq!(1, 1);
                    }

                    #[cfg(target_os = "macos")]
                    mod macos_only {
                        #[test]
                        fn macos_case() {
                            assert_eq!(1, 1);
                        }
                    }
                """,
                "crates/iptv-runtime/src/win_only_mod.rs": """\
                    #[test]
                    fn win_mod_case() {
                        assert_eq!(1, 1);
                    }
                """,
            },
            "edit all target variants",
        )

        linux_env = mod.TargetEnv("linux", "unix", frozenset({"test-support", "native"}))
        selection = mod.select_changed_tests(
            self.repo, base, max_tests=50, target_env_override=linux_env
        )
        selected = [name for names in selection.by_suite.values() for name in names]
        self.assertEqual(selected, ["updates::cross_platform_case"])
        self.assertEqual(
            selection.inactive_target_tests,
            (
                "iptv-runtime:lib::updates::macos_only::macos_case",
                "iptv-runtime:lib::updates::windows_only_case",
                "iptv-runtime:lib::win_only_mod::win_mod_case",
            ),
        )

    @unittest.skipUnless(sys.platform != "win32", "POSIX process-group check")
    def test_timeout_terminates_descendant_process_tree(self):
        import os
        import time

        base = _commit_files(
            self.repo,
            {"crates/iptv-net/tests/it/tree.rs": "#[test]\nfn hangs_tree() {}\n"},
            "base",
        )
        _commit_files(
            self.repo,
            {"crates/iptv-net/tests/it/tree.rs": "#[test]\nfn hangs_tree() { assert!(true); }\n"},
            "edit",
        )
        pid_file = self.root / "child.pid"
        fake = _write_fake_cargo(
            self.root,
            f"""\
            from pathlib import Path
            import signal, subprocess, sys
            if "--no-run" in sys.argv:
                sys.exit(0)
            child = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"])
            Path({str(pid_file)!r}).write_text(str(child.pid), encoding="utf-8")
            signal.pause()
            """,
        )

        code, _, err = self._run_cli(
            "--base", base, "--runs", "1", "--timeout", "0.4", "--cargo", str(fake)
        )
        self.assertEqual(code, 1)
        self.assertIn("timed out", err)
        child_pid = int(pid_file.read_text(encoding="utf-8").strip())
        deadline = time.monotonic() + 2.0
        alive = True
        while time.monotonic() < deadline:
            try:
                os.kill(child_pid, 0)
            except ProcessLookupError:
                alive = False
                break
            time.sleep(0.05)
        self.assertFalse(alive, f"descendant process {child_pid} survived timeout")

    @unittest.skipUnless(sys.platform != "win32", "POSIX process-group check")
    def test_timeout_kills_sigterm_ignoring_grandchild_holding_pipes(self):
        import os
        import time

        base = _commit_files(
            self.repo,
            {"crates/iptv-net/tests/it/pipe_tree.rs": "#[test]\nfn hangs_pipe() {}\n"},
            "base",
        )
        _commit_files(
            self.repo,
            {"crates/iptv-net/tests/it/pipe_tree.rs": "#[test]\nfn hangs_pipe() { assert!(true); }\n"},
            "edit",
        )
        pid_file = self.root / "grandchild.pid"
        fake = _write_fake_cargo(
            self.root,
            f"""\
            from pathlib import Path
            import signal, subprocess, sys
            if "--no-run" in sys.argv:
                sys.exit(0)
            grandchild_code = (
                "from pathlib import Path; import os, signal, time; "
                "signal.signal(signal.SIGTERM, signal.SIG_IGN); "
                f"Path({str(pid_file)!r}).write_text(str(os.getpid()), encoding='utf-8'); "
                "time.sleep(60)"
            )
            subprocess.Popen([sys.executable, "-c", grandchild_code])
            # Direct child exits immediately on SIGTERM while grandchild ignores it and holds stdout/stderr.
            signal.pause()
            """,
        )

        started = time.monotonic()
        code, _, err = self._run_cli(
            "--base", base, "--runs", "1", "--timeout", "0.4", "--cargo", str(fake)
        )
        elapsed = time.monotonic() - started
        self.assertEqual(code, 1)
        self.assertIn("timed out", err)
        self.assertLess(elapsed, 4.0, f"cleanup stalled for {elapsed:.2f}s")
        grandchild_pid = int(pid_file.read_text(encoding="utf-8").strip())
        deadline = time.monotonic() + 2.0
        alive = True
        while time.monotonic() < deadline:
            try:
                os.kill(grandchild_pid, 0)
            except ProcessLookupError:
                alive = False
                break
            time.sleep(0.05)
        self.assertFalse(alive, f"SIGTERM-ignoring grandchild {grandchild_pid} survived timeout")

    def test_host_target_env_expands_transitive_and_default_cargo_features(self):
        _commit_files(
            self.repo,
            {
                "crates/iptv-runtime/Cargo.toml": """\
                    [package]
                    name = "iptv-runtime"
                    version = "0.1.0"

                    [features]
                    default = ["native"]
                    native = ["dep:tokio"]
                    test-support = ["work-ledger", "test-pin-cost", "iptv-net?/test-support"]
                    work-ledger = []
                    test-pin-cost = []
                """,
                "crates/iptv-runtime/src/lib.rs": """\
                    #[cfg(feature = "work-ledger")]
                    mod ledger_tests;
                    #[cfg(feature = "test-pin-cost")]
                    mod pin_tests;
                    #[cfg(feature = "disabled-feat")]
                    mod disabled_tests;
                """,
                "crates/iptv-runtime/src/ledger_tests.rs": "#[test]\nfn ledger_case() {}\n",
                "crates/iptv-runtime/src/pin_tests.rs": "#[test]\nfn pin_case() {}\n",
                "crates/iptv-runtime/src/disabled_tests.rs": "#[test]\nfn disabled_case() {}\n",
            },
            "base",
        )
        base = _git(self.repo, "rev-parse", "HEAD")
        _commit_files(
            self.repo,
            {
                "crates/iptv-runtime/src/ledger_tests.rs": "#[test]\nfn ledger_case() { assert!(true); }\n",
                "crates/iptv-runtime/src/pin_tests.rs": "#[test]\nfn pin_case() { assert!(true); }\n",
                "crates/iptv-runtime/src/disabled_tests.rs": "#[test]\nfn disabled_case() { assert!(true); }\n",
            },
            "edit feature-gated tests",
        )

        suite = mod.Suite("iptv-runtime", "--lib", None, ("test-support",))
        env = mod.host_target_env(suite, self.repo)
        self.assertTrue({"native", "test-support", "work-ledger", "test-pin-cost"}.issubset(env.features))
        self.assertNotIn("disabled-feat", env.features)

        selection = mod.select_changed_tests(self.repo, base, max_tests=50)
        selected = [name for names in selection.by_suite.values() for name in names]
        self.assertEqual(selected, ["ledger_tests::ledger_case", "pin_tests::pin_case"])
        self.assertEqual(selection.inactive_target_tests, ("iptv-runtime:lib::disabled_tests::disabled_case",))

    def test_resolves_explicit_path_sibling_module_in_integration_harness(self):
        base = _commit_files(
            self.repo,
            {
                "crates/iptv-app/tests/app/main.rs": "mod sports_watch;\n",
                "crates/iptv-app/tests/app/sports_watch.rs": """\
                    // #[path = "sports_state_regressions.rs"]
                    // mod commented_out;
                    #[path = "sports_state_regressions.rs"]
                    mod regressions;
                """,
                "crates/iptv-app/tests/app/sports_state_regressions.rs": """\
                    #[test]
                    fn back_restores_a_guide_channel_promoted_before_ready() {
                        assert_eq!(1, 1);
                    }
                """,
            },
            "base",
        )
        _commit_files(
            self.repo,
            {
                "crates/iptv-app/tests/app/sports_state_regressions.rs": """\
                    #[test]
                    fn back_restores_a_guide_channel_promoted_before_ready() {
                        assert_eq!(2, 2);
                    }
                """,
            },
            "edit aliased test",
        )
        exact = "sports_watch::regressions::back_restores_a_guide_channel_promoted_before_ready"
        code, out, err = self._run_cli("--base", base, "--runs", "2", "--dry-run")
        self.assertEqual(code, 0, err)
        self.assertIn(f"* {exact}", out)
        self.assertNotIn(
            "sports_state_regressions::back_restores_a_guide_channel_promoted_before_ready",
            out,
        )

        fake = _write_fake_cargo(
            self.root,
            f"""\
            import sys
            args = sys.argv[1:]
            if "--no-run" in args:
                sys.exit(0)
            if "--exact" in args and {exact!r} in args:
                print("test result: ok. 1 passed; 0 failed; 0 ignored;")
                sys.exit(0)
            print("test result: ok. 0 passed; 0 failed; 0 ignored;")
            """,
        )
        code, out, err = self._run_cli("--base", base, "--runs", "2", "--cargo", str(fake))
        self.assertEqual(code, 0, err)
        self.assertIn("ok: run 2/2", out)

    def test_fails_closed_on_ambiguous_path_module_mappings(self):
        base = _commit_files(
            self.repo,
            {
                "crates/iptv-app/tests/app/main.rs": "mod a;\nmod b;\n",
                "crates/iptv-app/tests/app/a.rs": '#[path = "shared.rs"]\nmod one;\n',
                "crates/iptv-app/tests/app/b.rs": '#[path = "shared.rs"]\nmod two;\n',
                "crates/iptv-app/tests/app/shared.rs": "#[test]\nfn case() {}\n",
            },
            "base",
        )
        _commit_files(
            self.repo,
            {"crates/iptv-app/tests/app/shared.rs": "#[test]\nfn case() { assert!(true); }\n"},
            "edit shared",
        )
        code, _, err = self._run_cli("--base", base, "--runs", "2", "--dry-run")
        self.assertEqual(code, 1)
        self.assertIn("ambiguous", err.lower())

        _commit_files(
            self.repo,
            {
                "crates/iptv-app/tests/app/main.rs": "mod a;\nmod shared;\n",
                "crates/iptv-app/tests/app/b.rs": "// no alias\n",
            },
            "plain mod plus alias",
        )
        code, _, err = self._run_cli("--base", base, "--runs", "2", "--dry-run")
        self.assertEqual(code, 1)
        self.assertIn("ambiguous", err.lower())

    def test_app_features_selects_mixed_pilot_tests_when_requested(self):
        base = _commit_files(
            self.repo,
            {
                "crates/iptv-app/Cargo.toml": (
                    "[package]\nname = \"iptv-app\"\n\n"
                    "[features]\n"
                    "test-support = []\n"
                    "mixed-screens = []\n"
                    "mixed-pilot = [\"mixed-screens\", \"test-support\"]\n"
                ),
                "crates/iptv-app/tests/app/main.rs": "mod desk;\n",
                "crates/iptv-app/tests/app/desk.rs": (
                    "#[test]\nfn normal_case() {}\n"
                    "#[cfg(feature = \"mixed-pilot\")]\n#[test]\nfn pilot_case() {}\n"
                ),
            },
            "base",
        )
        _commit_files(
            self.repo,
            {
                "crates/iptv-app/tests/app/desk.rs": (
                    "#[test]\nfn normal_case() {}\n"
                    "#[cfg(feature = \"mixed-pilot\")]\n#[test]\nfn pilot_case() { assert!(true); }\n"
                ),
            },
            "edit pilot test",
        )
        code, out, err = self._run_cli("--base", base, "--runs", "2", "--dry-run")
        self.assertEqual(code, 0, err)
        self.assertIn("Inactive-target tests skipped:", out)
        self.assertIn("desk::pilot_case", out)

        code, out, err = self._run_cli(
            "--base", base, "--runs", "2", "--dry-run", "--app-features", "mixed-pilot"
        )
        self.assertEqual(code, 0, err)
        self.assertIn("--features mixed-pilot", out)
        self.assertIn("* desk::pilot_case", out)


if __name__ == "__main__":
    unittest.main()
