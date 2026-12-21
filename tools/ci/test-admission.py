"""Tests for diff-aware Rust test admission (tools/ci/check-test-admission.py)."""

import importlib.util
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout

SPEC = importlib.util.spec_from_file_location(
    "test_admission", Path(__file__).with_name("check-test-admission.py")
)
admission = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(admission)


def all_added(source: str) -> list:
    lines = tuple((idx, text) for idx, text in enumerate(source.splitlines(), 1))
    return [admission.Hunk((), lines)]


class GitRepoMixin:
    def make_repo(self) -> Path:
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.git(root, "init")
        self.git(root, "config", "user.name", "Test")
        self.git(root, "config", "user.email", "test@synthetic.invalid")
        return root

    def git(self, root: Path, *args: str) -> str:
        res = subprocess.run(
            ["git", "-C", str(root), *args],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=30,
            text=True,
            check=True,
        )
        return res.stdout

    def commit_file(self, root: Path, rel: str, content: str, msg: str) -> str:
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")
        self.git(root, "add", rel)
        self.git(root, "commit", "-m", msg)
        return self.git(root, "rev-parse", "HEAD").strip()


class HardFailureRulesTests(unittest.TestCase):
    def test_returned_timer_is_reviewed_separately_from_a_blocking_sleep(self):
        rust = """fn adapter(duration: Duration) {
    return Box::pin(tokio::time::sleep(duration));
}
"""
        findings = admission.analyze_file("crates/x/tests/t.rs", rust, all_added(rust))
        self.assertEqual([(f.rule, f.severity) for f in findings], [("timer-future", "warning")])

    def test_process_timeouts_and_review_only_checks(self):
        source = """subprocess.run(cmd)
subprocess.call(cmd, timeout=None)
subprocess.check_output(cmd, timeout=30)
subprocess.run(cmd, **options)
"""
        findings = admission.check_process_deadlines("tools/ci/test-demo.py", source, all_added(source))
        self.assertEqual([(f.line, f.severity) for f in findings], [(1, "error"), (2, "error"), (4, "warning")])
        rust = "static mut FLAG: bool = false;\n#[test]\nfn test() { assert!(t.elapsed() < deadline); }"
        findings = admission.analyze_file("crates/x/tests/t.rs", rust, all_added(rust))
        self.assertEqual([(f.rule, f.severity) for f in findings],
                         [("process-global", "error"), ("elapsed-upper-bound", "warning")])

    def test_rejects_reliably_identifiable_test_violations(self):
        source = """
#[test]
fn bad_app_test() {
    let mut app = Headless::start(cfg).unwrap();
    let mut app2 = Headless::start_with_text_engine::<E, _>(cfg, f).unwrap();
    app.observe(move |_, batch| {
        seen.lock().unwrap().push(batch.items.len());
    });
    std::thread::sleep(Duration::from_millis(50));
    app.idle(Duration::from_millis(300)).unwrap();
    seen.wait(app, "any", WAIT, |_| true);
    iptv_app::occupy_writer(Duration::from_secs(1));
    latch.notify_waiters();
    let end = Instant::now() + Duration::from_secs(2);
    let _ = timeout(Duration::from_secs(1), fut);
    let _ = rx.recv_timeout(Duration::from_secs(5));
    app.wait_until("external", WAIT, |_| ready());
    assert!(start.elapsed() <= Duration::from_secs(3));
    let _ = app.clock().unix_ms();
}
"""
        findings = admission.analyze_file(
            "crates/iptv-app/tests/app/new_case.rs", source, all_added(source)
        )
        errors = {f.rule for f in findings if f.severity == "error"}
        self.assertEqual(
            errors,
            {
                "uncontrolled-headless-start",
                "direct-observer-lock",
                "sync-sleep",
                "fixed-idle-wait",
                "unconditional-observer-wait",
                "timed-writer",
                "notify-waiters",
                "unscaled-deadline",
                "unscaled-blocking-wait",
                "screen-ignoring-wait-until",
                "manual-unix-ms",
            },
        )

    def test_paused_clock_allows_virtual_time_but_rejects_real_io_and_std_sleep(self):
        source = """
#[cfg(test)]
mod tests {
    #[tokio::test(start_paused = true)]
    async fn virtual_only() {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let end = Instant::now() + Duration::from_secs(2);
        let _ = timeout(Duration::from_secs(1), rx).await;
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test(start_paused = true)]
    async fn mixes_real_socket_and_blocking_wait() {
        let _listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let _ = rx.recv_timeout(Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(10));
    }
}
"""
        findings = admission.analyze_file(
            "crates/iptv-net/src/live.rs", source, all_added(source)
        )
        errors = [(f.rule, f.line) for f in findings if f.severity == "error"]
        rules = {r for r, _ in errors}
        self.assertEqual(rules, {"paused-real-io", "unscaled-blocking-wait", "sync-sleep"})
        # Virtual-only lines (5-9) must have zero errors.
        self.assertTrue(all(line >= 12 for _, line in errors))

    def test_paused_clock_attribute_survives_long_doc_comment(self):
        long_doc = "\n".join(f"    /// Documentation line {i:02d} describing synthetic virtual time." for i in range(15))
        source = f"""
#[cfg(test)]
mod tests {{
    #[tokio::test(start_paused = true)]
{long_doc}
    async fn paused_with_long_doc() {{
        tokio::time::sleep(Duration::from_secs(1)).await;
    }}

    #[tokio::test]
{long_doc}
    async fn unpaused_with_long_doc() {{
        tokio::time::sleep(Duration::from_secs(1)).await;
    }}
}}
"""
        findings = admission.analyze_file(
            "crates/iptv-net/src/live.rs", source, all_added(source)
        )
        errors = [(f.rule, f.line) for f in findings if f.severity == "error"]
        self.assertEqual([r for r, _ in errors], ["sync-sleep"])
        unpaused_line = next(
            idx for idx, line in enumerate(source.splitlines(), 1)
            if "fn unpaused_with_long_doc" in line
        )
        self.assertGreater(errors[0][1], unpaused_line)

    def test_accepts_clean_controlled_test(self):
        source = """
#[test]
fn clean_controlled_scenario() {
    let mut app = Headless::start_controlled(cfg).unwrap();
    app.observe(move |_, batch| recorded.record(|r| r.push(batch.items.len())));
    seen.wait(app, "tuned", WAIT, |v| v.ready);
    app.wait_until("shown", WAIT, |screen| screen.shows("Ready"));
    app.wait_outside("worker done", scaled_duration(Duration::from_secs(2)), || done());
    let _gate = iptv_app::hold_writer();
    let end = Instant::now() + scaled_duration(Duration::from_secs(2));
    assert_eq!(start.elapsed(), Duration::from_secs(5));
    let _ = app.fast_forward_to(target_ms);
}
"""
        findings = admission.analyze_file(
            "crates/iptv-app/tests/app/clean_case.rs", source, all_added(source)
        )
        self.assertEqual([f for f in findings if f.severity == "error"], [])


class FalsePositivePreventionTests(unittest.TestCase):
    def test_ignores_production_code_and_non_test_cfg(self):
        source = """
pub fn shipped_runtime() {
    std::thread::sleep(Duration::from_millis(10));
    latch.notify_waiters();
    let _ = rx.recv_timeout(Duration::from_secs(5));
}

#[cfg(not(test))]
mod prod_only {
    pub fn wait() {
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(any(target_os = "android", test))]
mod shared_with_android {
    pub fn wait() {
        std::thread::sleep(Duration::from_millis(10));
    }
}
"""
        findings = admission.analyze_file(
            "crates/iptv-runtime/src/workers.rs", source, all_added(source)
        )
        self.assertEqual(findings, [])

    def test_ignores_comments_nested_block_comments_and_strings(self):
        source = r'''
#[test]
fn only_mentions_in_comments_and_strings() {
    // Headless::start(cfg); std::thread::sleep(Duration::from_secs(1));
    /* outer /* nested app.observe(|_, b| x.lock()); */ app.idle(d); */
    let s1 = "Headless::start(cfg); latch.notify_waiters(); #[ignore]";
    let s2 = r#"rx.recv_timeout(Duration::from_secs(5)); assert!(!x);"#;
    let lifetime: &'static str = "app.settle()";
    assert_eq!(s1.len() + s2.len() + lifetime.len() > 0, true);
}
'''
        findings = admission.analyze_file(
            "crates/iptv-app/tests/app/comments_case.rs", source, all_added(source)
        )
        self.assertEqual(findings, [])

    def test_skips_architecture_and_catalog_lint_files(self):
        source = "fn fixture() { Headless::start(cfg); std::thread::sleep(d); }\n"
        self.assertEqual(
            admission.analyze_file(
                "crates/iptv-app/tests/app/architecture/stability.rs",
                source,
                all_added(source),
            ),
            [],
        )


class WarningRulesTests(unittest.TestCase):
    def test_warns_on_ambiguous_patterns_without_failing(self):
        source = """
static HOOK: OnceLock<Mutex<usize>> = OnceLock::new();
static SERIAL: Mutex<()> = Mutex::new(());
thread_local! { static LOCAL: RefCell<usize> = RefCell::new(0); }

#[ignore = "flaky"]
#[test]
fn ambiguous_patterns() {
    app.settle();
    let _ = open_database(&path);
    let _ = player_has_source(0);
    assert!(!items.is_empty());
    assert_eq!(count, 0);
    for retry in 0..3 {
        if ready() { break; }
        let _ = retry;
    }
    while !done() {
        std::thread::yield_now();
    }
    while !ready() {
        app.run_for(Duration::from_millis(50));
    }
}
"""
        findings = admission.analyze_file(
            "crates/iptv-app/tests/app/warn_case.rs", source, all_added(source)
        )
        self.assertEqual([f for f in findings if f.severity == "error"], [])
        warnings = {f.rule for f in findings if f.severity == "warning"}
        self.assertEqual(
            warnings,
            {
                "process-global",
                "retry-or-ignore",
                "async-read",
                "ambiguous-negative-assertion",
                "polling-loop",
            },
        )
        # Bare Mutex<()> must not trigger process-global.
        global_msgs = [f.message for f in findings if f.rule == "process-global"]
        self.assertFalse(any("SERIAL" in m for m in global_msgs))


class EndToEndGitDiffTests(GitRepoMixin, unittest.TestCase):
    def test_diff_aware_ignores_untouched_legacy_violations_and_flags_new_ones(self):
        root = self.make_repo()
        base_src = """#[test]
fn legacy_test() {
    std::thread::sleep(Duration::from_millis(10));
    let wait = Duration::from_secs(2);
    let _ = wait;
}
"""
        base = self.commit_file(root, "crates/iptv-app/tests/app/demo.rs", base_src, "base")

        # Touch only a clean line: untouched legacy sleep must NOT fail.
        clean_src = base_src + "\n#[test]\nfn added_clean() {\n    let _ = Headless::start_controlled(cfg);\n}\n"
        self.commit_file(root, "crates/iptv-app/tests/app/demo.rs", clean_src, "clean")
        out = io.StringIO()
        with redirect_stdout(out):
            code = admission.main(["--base", base, "--root", str(root)])
        self.assertEqual(code, 0, out.getvalue())

        # Increase timeout in hunk: warns with exit code 0.
        bump_src = clean_src.replace("Duration::from_secs(2)", "Duration::from_secs(10)")
        self.commit_file(root, "crates/iptv-app/tests/app/demo.rs", bump_src, "bump")
        out = io.StringIO()
        with redirect_stdout(out):
            code = admission.main(["--base", base, "--root", str(root), "--format", "json"])
        self.assertEqual(code, 0, out.getvalue())
        payload = json.loads(out.getvalue())
        self.assertEqual(payload["errors"], [])
        self.assertEqual([w["rule"] for w in payload["warnings"]], ["timeout-increase"])

        # Add a hard violation (direct observer lock): fails with exit code 1.
        bad_src = bump_src + "\n#[test]\nfn added_bad() {\n    app.observe(|_, b| seen.lock().unwrap().push(b));\n}\n"
        self.commit_file(root, "crates/iptv-app/tests/app/demo.rs", bad_src, "bad")
        out = io.StringIO()
        with redirect_stdout(out):
            code = admission.main(["--base", base, "--root", str(root)])
        self.assertEqual(code, 1, out.getvalue())
        self.assertIn("error [direct-observer-lock]", out.getvalue())

    def test_invalid_git_ref_returns_exit_2(self):
        root = self.make_repo()
        self.commit_file(root, "crates/iptv-net/src/lib.rs", "pub fn x() {}\n", "init")
        err = io.StringIO()
        with redirect_stderr(err):
            code = admission.main(["--base", "refs/does-not-exist", "--root", str(root)])
        self.assertEqual(code, 2)
        self.assertIn("test-admission:", err.getvalue())


if __name__ == "__main__":
    unittest.main()
