#!/usr/bin/env python3
"""PR selection and aggregate failures use the same explicit validation plan."""
from contextlib import redirect_stderr
import importlib.util
import io
from pathlib import Path
import os
import re
import subprocess
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location("validation", Path(__file__).with_name("validation-plan.py"))
v = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(v)


# The test is deliberately conservative about computed include paths: new forms
# need an explicit scanner case before they can silently embed documentation.
RUST_STRING = re.compile(r'r(?P<hash>\#{0,255})"(?P<raw>.*?)"(?P=hash)|"(?:\\.|[^"\\])*"', re.S)
RUST_CHAR = re.compile(r"'(?:\\(?:[nrt0\\'\"]|x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\})|[^'\\\n])'")


def rust_without_comments(text):
    """Erase Rust trivia while retaining literals and offsets (nested blocks too)."""
    chunks, index = [], 0
    while index < len(text):
        literal = RUST_STRING.match(text, index) or RUST_CHAR.match(text, index)
        if literal:
            chunks.append(literal[0])
            index = literal.end()
        elif text.startswith("//", index):
            end = text.find("\n", index)
            end = len(text) if end < 0 else end
            chunks.append(" " * (end - index))
            index = end
        elif text.startswith("/*", index):
            start, depth = index, 1
            index += 2
            while depth and index < len(text):
                if text.startswith("/*", index):
                    depth += 1
                    index += 2
                elif text.startswith("*/", index):
                    depth -= 1
                    index += 2
                else:
                    index += 1
            if depth:
                raise AssertionError("unterminated Rust block comment")
            chunks.append(re.sub(r"[^\n]", " ", text[start:index]))
        else:
            chunks.append(text[index])
            index += 1
    return "".join(chunks)


def markdown_includes(source):
    text = rust_without_comments(source.read_text())
    for macro in re.finditer(r"\binclude_(?:str|bytes)\s*!\s*([({\[])", text):
        start, index = macro.end(), macro.end()
        closing = {"(": ")", "[": "]", "{": "}"}
        stack = [closing[macro[1]]]
        while stack and index < len(text):
            literal = RUST_STRING.match(text, index)
            if literal:
                index = literal.end()
                continue
            char = text[index]
            if char in closing:
                stack.append(closing[char])
            elif char in closing.values():
                if char != stack.pop():
                    raise AssertionError(f"{source}: mismatched include delimiter")
            index += 1
        if stack:
            raise AssertionError(f"{source}: unterminated include macro")
        expression = text[start:index - 1].strip().rstrip(",").strip()
        literal = RUST_STRING.fullmatch(expression)
        if literal:
            value = literal["raw"] if literal["raw"] is not None else expression[1:-1]
            if "\\" in value:
                raise AssertionError(f"{source}: escaped include path needs scanner support")
            if value.lower().endswith(".md"):
                yield (source.parent / value).resolve()
        elif re.search(r',\s*"[^"\\]*\.[A-Za-z0-9]+"\s*\)\s*$', expression) and not re.search(r"\.md\b", expression, re.I):
            # A computed prefix with a known non-Markdown suffix (e.g. OUT_DIR
            # simulator.entitlements) cannot embed a Markdown file.
            continue
        else:
            raise AssertionError(f"{source}: computed include path needs scanner support: {expression}")


REPOSITORY = "synthetic/repo"
MASTER_SHA, PARENT_SHA, HEAD_SHA, TREE = "1" * 40, "2" * 40, "3" * 40, "4" * 40
LINUX_CORE_STEPS = [{"name": "Validate the host tier", "conclusion": "success"},
                    {"name": v.CREDENTIALS_ON_HOST_STEP, "conclusion": "skipped"}]


def pr_run(identifier=900, attempt=1, **changes):
    return {"id": identifier, "run_attempt": attempt, "event": "pull_request", "path": v.WORKFLOW,
            "repository": {"full_name": REPOSITORY}, "head_repository": {"full_name": REPOSITORY},
            "status": "completed", "conclusion": "success", "head_sha": HEAD_SHA,
            "head_commit": {"id": HEAD_SHA, "tree_id": TREE},
            "created_at": f"2026-11-29T17:{identifier % 60:02}:00Z", **changes}


def pr_jobs():
    """Jobs of a ready PR run like 46289135936: Rust app change, no stress or credentials inputs."""
    names = ("plan", "helpers", "android / android-check", "host / host-tests (ubuntu-24.04, app)",
             "host / host-tests (macos-15)", "windows / windows", "coverage / coverage", "smoke / build",
             "smoke / streams", "smoke / smoke (tablet, google_apis, pixel_tablet)",
             "smoke / smoke (tv, android-tv, tv_1080p)", "validation")
    jobs = [{"name": name, "conclusion": "success"} for name in names]
    jobs.append({"name": v.LINUX_CORE_JOB, "conclusion": "success", "steps": [dict(s) for s in LINUX_CORE_STEPS]})
    jobs += [{"name": name, "conclusion": "skipped"}
             for name in ("tools", "credentials", "ios", "fuzz", "stress", "packages", "windows-package",
                          "candidate", "seal-candidate", "matrix.context")]
    return jobs


class FakeGitHub:
    """Synthetic GitHub REST responses for reuse qualification; no network."""

    def __init__(self, master_sha=MASTER_SHA):
        self.master_sha = master_sha
        self.commit = {"sha": master_sha, "tree": {"sha": TREE}, "parents": [{"sha": PARENT_SHA}]}
        self.runs = [pr_run()]
        self.attempts = {}
        self.jobs = {}
        self.comparison = {"status": "ahead", "ahead_by": 4, "behind_by": 0}
        self.fail = None
        self.calls = []

    def __call__(self, path, paginate=False):
        self.calls.append(path)
        if self.fail and self.fail in path:
            raise OSError("synthetic GitHub API failure")
        prefix = f"repos/{REPOSITORY}/"
        assert path.startswith(prefix), path
        path = path[len(prefix):]
        if path == f"git/commits/{self.master_sha}":
            return self.commit
        if path.startswith("actions/workflows/validation.yml/runs?"):
            assert "event=pull_request" in path and "status=success" in path, path
            return {"workflow_runs": [run for run in self.runs if run["conclusion"] == "success"]}
        if path.startswith("compare/"):
            assert path == f"compare/{PARENT_SHA}...{HEAD_SHA}?per_page=1", path
            return self.comparison
        match = re.fullmatch(r"actions/runs/(\d+)/attempts/(\d+)(/jobs\?per_page=100)?", path)
        assert match, path
        identifier, attempt = int(match[1]), int(match[2])
        if match[3]:
            assert paginate
            return [{"jobs": self.jobs.get((identifier, attempt), pr_jobs())}]
        if (identifier, attempt) in self.attempts:
            return self.attempts[identifier, attempt]
        for run in self.runs:
            if (run["id"], run["run_attempt"]) == (identifier, attempt):
                return run
        raise OSError("synthetic HTTP 404")


class PullRequestReuse(unittest.TestCase):
    def setUp(self):
        self.github = FakeGitHub()

    def find(self):
        return v.find_reuse(MASTER_SHA, REPOSITORY, self.github)

    def test_identical_tree_reuses_exactly_the_lanes_the_ready_run_passed(self):
        reuse = self.find()
        # Like PR #489's run: Linux, coverage and smoke ran; stress, credentials and fuzz did not.
        self.assertEqual(reuse, {"run_id": 900, "attempt": 1, "head_sha": HEAD_SHA, "tree": TREE,
                                 "lanes": ["host-linux", "coverage", "smoke"]})
        plan = v.select([], "release", candidate_build=True, reuse=reuse)
        full = v.select([], "release", candidate_build=True)
        self.assertEqual({k: x for k, x in plan.items() if k not in ("reused", "coverage", "smoke", "credentials_on_host")},
                         {k: x for k, x in full.items() if k not in ("coverage", "smoke", "credentials_on_host")})
        self.assertEqual((plan["coverage"], plan["smoke"], plan["stress"], plan["fuzz"]),
                         (False, False, True, full["fuzz"]))
        # macOS still runs its full suite (and iOS on it); credentials move to their own job.
        self.assertEqual((plan["host"], plan["macos_host"], plan["ios_on_host"]), (True, "host", True))
        self.assertEqual((plan["credentials"], plan["credentials_on_host"]), (True, False))
        self.assertEqual(plan["candidate_build"], True)

    def test_tree_mismatch_or_untested_merge_never_qualifies(self):
        self.github.runs = [pr_run(head_commit={"id": HEAD_SHA, "tree_id": "5" * 40})]
        self.assertIsNone(self.find())
        self.assertFalse(any("/attempts/" in call for call in self.github.calls))
        # The listing may agree while the attempt does not.
        self.github = FakeGitHub()
        self.github.attempts[900, 1] = pr_run(head_commit={"id": HEAD_SHA, "tree_id": "5" * 40})
        self.assertIsNone(self.find())
        # A head behind master's previous tip was tested merged with an older base.
        for comparison in ({"status": "diverged", "behind_by": 1}, {"status": "behind", "behind_by": 2},
                           {"status": "ahead"}):
            with self.subTest(comparison=comparison):
                self.github = FakeGitHub()
                self.github.comparison = comparison
                self.assertIsNone(self.find())
        self.github = FakeGitHub()
        self.github.commit = {**self.github.commit, "parents": []}
        self.assertIsNone(self.find())

    def test_draft_failed_gate_fork_or_other_workflow_never_qualifies(self):
        def failed(name):
            return [dict(job, conclusion="failure") if job["name"] == name else job for job in pr_jobs()]
        cases = {
            "draft run fails its own gate": {"attempt": pr_run(conclusion="failure"), "jobs": failed("validation")},
            "failed gate despite a green run": {"jobs": failed("validation")},
            "failed change detection": {"jobs": failed("plan")},
            "missing helpers": {"jobs": [job for job in pr_jobs() if job["name"] != "helpers"]},
            "fork head": {"attempt": pr_run(head_repository={"full_name": "example/fork"})},
            "other repository": {"attempt": pr_run(repository={"full_name": "example/other"})},
            "push event": {"attempt": pr_run(event="push")},
            "other workflow": {"attempt": pr_run(path=".github/workflows/ci.yml")},
            "still running": {"attempt": pr_run(status="in_progress", conclusion=None)},
            "head commit mismatch": {"attempt": pr_run(head_commit={"id": "6" * 40, "tree_id": TREE})},
        }
        for name, case in cases.items():
            with self.subTest(name):
                self.github = FakeGitHub()
                if "attempt" in case:
                    self.github.attempts[900, 1] = case["attempt"]
                if "jobs" in case:
                    self.github.jobs[900, 1] = case["jobs"]
                self.assertIsNone(self.find())

    def test_reruns_use_the_latest_attempt_and_its_own_job_evidence(self):
        self.github.runs = [pr_run(attempt=2)]
        self.github.attempts[900, 1] = pr_run(conclusion="failure")
        reuse = self.find()
        self.assertEqual((reuse["attempt"], reuse["lanes"]), (2, ["host-linux", "coverage", "smoke"]))
        self.assertTrue(any(call.endswith("/attempts/2/jobs?per_page=100") for call in self.github.calls))
        # A lane missing from that attempt's job list is not reused, the rest still is.
        self.github.jobs[900, 2] = [job for job in pr_jobs() if job["name"] != "smoke / streams"]
        self.assertEqual(self.find()["lanes"], ["host-linux", "coverage"])
        self.github.jobs[900, 2] = [dict(job, conclusion="cancelled") if job["name"].startswith("smoke / smoke (tv")
                                    else job for job in pr_jobs()]
        self.assertEqual(self.find()["lanes"], ["host-linux", "coverage"])

    def test_partial_lane_coverage_maps_jobs_the_way_the_plan_names_lanes(self):
        jobs = [job for job in pr_jobs() if job["name"] not in ("stress", "coverage / coverage")]
        jobs.append({"name": "stress / memory", "conclusion": "success"})
        jobs.append({"name": "coverage", "conclusion": "skipped"})
        core = next(job for job in jobs if job["name"] == v.LINUX_CORE_JOB)
        core["steps"][1]["conclusion"] = "success"
        self.github.jobs[900, 1] = jobs
        self.assertEqual(self.find()["lanes"], ["host-linux", "smoke", "stress", "credentials"])
        # Only the Linux app part passed: Linux is not reused, nor the credentials it carried.
        self.github.jobs[900, 1] = [job for job in jobs if job["name"] != v.LINUX_CORE_JOB]
        self.assertEqual(self.find()["lanes"], ["smoke", "stress"])
        # The standalone credentials job counts too.
        self.github.jobs[900, 1] = [*pr_jobs(), {"name": "credentials / isolated-broker", "conclusion": "success"}]
        self.assertEqual(self.find()["lanes"], ["host-linux", "coverage", "smoke", "credentials"])
        # A run that passed none of the reusable lanes yields no reuse at all.
        self.github.jobs[900, 1] = [job for job in pr_jobs() if not job["name"].startswith(
            ("host / host-tests (ubuntu", "coverage /", "smoke /"))]
        self.assertIsNone(self.find())

    def test_newest_qualifying_run_wins_and_older_ones_are_a_fallback(self):
        self.github.runs = [pr_run(901), pr_run(902), pr_run(900)]
        self.assertEqual(self.find()["run_id"], 902)
        self.github.attempts[902, 1] = pr_run(902, head_repository={"full_name": "example/fork"})
        self.assertEqual(self.find()["run_id"], 901)

    def test_api_failure_or_disabled_switch_runs_every_lane(self):
        environment = {"REUSE_PR_RESULTS": "true", "HEAD_SHA": MASTER_SHA, "GITHUB_REPOSITORY": REPOSITORY}
        stderr = io.StringIO()
        with redirect_stderr(stderr):
            self.assertIsNotNone(v.lookup_reuse(environment, self.github))
            for failure in ("git/commits/", "workflows/", "runs/900/attempts/1", "/jobs?", "compare/"):
                with self.subTest(failure=failure):
                    self.github.fail = failure
                    self.assertIsNone(v.lookup_reuse(environment, self.github))
            self.github.fail = None
            for value in ("", "false", "1", "TRUE"):
                with self.subTest(value=value):
                    calls = len(self.github.calls)
                    self.assertIsNone(v.lookup_reuse({**environment, "REUSE_PR_RESULTS": value}, self.github))
                    self.assertEqual(len(self.github.calls), calls)
        self.assertIn("::warning::Not reusing pull request results", stderr.getvalue())

    def test_only_a_master_candidate_can_reuse_and_the_gate_checks_the_record(self):
        reuse = self.find()
        for tier, options in (("pr", {}), ("full", {}), ("release", {})):
            with self.subTest(tier=tier), self.assertRaises(ValueError):
                v.select([], tier, reuse=reuse, **options)
        for bad in ({**reuse, "lanes": []}, {**reuse, "lanes": ["windows"]}, {**reuse, "lanes": ["smoke", "coverage"]},
                    {**reuse, "run_id": "900"}, {**reuse, "tree": "short"}, {**reuse, "extra": 1}):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                v.select([], "release", candidate_build=True, reuse=bad)
        plan = v.select([], "release", candidate_build=True, reuse=reuse)
        needs = Aggregate.successful_needs(plan)
        self.assertEqual(needs["credentials"]["result"], "success")
        self.assertEqual(v.gate(plan, needs), [])
        needs["credentials"]["result"] = "skipped"
        self.assertIn("selected credentials: skipped", v.gate(plan, needs))
        needs = Aggregate.successful_needs(plan)
        self.assertIn("only a master candidate can reuse pull request results",
                      v.gate({**plan, "tier": "full", "candidate_build": False}, needs))
        self.assertIn("a reused lane is still selected", v.gate({**plan, "coverage": True}, needs))
        self.assertIn("invalid reused pull request evidence", v.gate({**plan, "reused": {**reuse, "lanes": ["x"]}}, needs))
        # macOS evidence is still required with Linux reused.
        needs["host"]["outputs"].pop("macos-host-verified")
        self.assertIn("macOS host checks did not report success", v.gate(plan, needs))

    def test_recorded_reuse_is_requalified_before_it_is_trusted(self):
        reuse = self.find()
        self.assertEqual(v.verify_reuse(reuse, REPOSITORY, MASTER_SHA, self.github), reuse)
        for change in ({"head_sha": "7" * 40}, {"tree": "8" * 40}, {"attempt": 2},
                       {"lanes": ["host-linux", "coverage", "smoke", "stress"]}):
            with self.subTest(change=change), self.assertRaises((ValueError, OSError)):
                v.verify_reuse({**reuse, **change}, REPOSITORY, MASTER_SHA, self.github)
        self.github.attempts[900, 1] = pr_run(conclusion="failure")
        with self.assertRaisesRegex(ValueError, "no longer qualifies"):
            v.verify_reuse(reuse, REPOSITORY, MASTER_SHA, self.github)


HEAVY = ("host", "windows", "android", "packages", "windows-package", "coverage", "smoke", "stress", "ios", "credentials")


class IncrementalRepository:
    """A synthetic Git repository: master and one PR branch, driven by tests."""

    def __init__(self, directory):
        self.root = Path(directory)
        self.git("init", "-q", "-b", "master")
        self.commit({"CHANGELOG.md": "# Changelog\n\n- base entry\n\n\n\n\n\n- older entry\n",
                     "crates/iptv-core/src/pr.rs": "pub fn pr() {}\n",
                     "crates/iptv-core/src/master.rs": "pub fn master() {}\n",
                     "tools/ci/validation-plan.py": "# synthetic planner\n"}, "base")
        self.git("checkout", "-q", "-b", "feature")
        self.commit({"CHANGELOG.md": "# Changelog\n\n- PR entry\n- base entry\n\n\n\n\n\n- older entry\n",
                     "crates/iptv-core/src/pr.rs": "pub fn pr() { /* PR change */ }\n"}, "PR change")
        self.ready_head = self.sha()

    def git(self, *arguments):
        environment = {**os.environ, "GIT_AUTHOR_NAME": "Synthetic", "GIT_AUTHOR_EMAIL": "synthetic@example.test",
                       "GIT_COMMITTER_NAME": "Synthetic", "GIT_COMMITTER_EMAIL": "synthetic@example.test",
                       "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}
        return subprocess.run(["git", *arguments], cwd=self.root, env=environment, check=True,
                              capture_output=True, text=True).stdout.strip()

    def sha(self, ref="HEAD"):
        return self.git("rev-parse", ref)

    def commit(self, files, message):
        for path, text in files.items():
            (self.root / path).parent.mkdir(parents=True, exist_ok=True)
            (self.root / path).write_text(text)
        self.git("add", "-A")
        self.git("commit", "-q", "-m", message)
        return self.sha()

    def on_master(self, files):
        self.git("checkout", "-q", "master")
        self.commit(files, "master change")
        self.git("checkout", "-q", "feature")

    def merge_master(self, resolution=None):
        try:
            self.git("merge", "-q", "--no-ff", "--no-commit", "master")
        except subprocess.CalledProcessError:
            if resolution is None:
                raise
        for path, text in (resolution or {}).items():
            (self.root / path).write_text(text)
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "Merge master")


class IncrementalGitHub:
    """Synthetic GitHub REST responses for the PR's earlier runs; no network."""

    def __init__(self, head_sha, number=7):
        self.runs = [pr_run(950, head_sha=head_sha, head_branch="feature", pull_requests=[{"number": number}],
                            head_commit={"id": head_sha, "tree_id": TREE})]
        self.jobs = {}
        self.fail = None
        self.calls = []

    def __call__(self, path, paginate=False):
        self.calls.append(path)
        if self.fail and self.fail in path:
            raise OSError("synthetic GitHub API failure")
        path = path.removeprefix(f"repos/{REPOSITORY}/")
        if path.startswith("actions/workflows/validation.yml/runs?"):
            assert "event=pull_request" in path and "status=success" in path and "branch=feature" in path, path
            return {"workflow_runs": [run for run in self.runs if run["conclusion"] == "success"]}
        match = re.fullmatch(r"actions/runs/(\d+)/attempts/(\d+)(/jobs\?per_page=100)?", path)
        assert match, path
        key = int(match[1]), int(match[2])
        if match[3]:
            return [{"jobs": self.jobs.get(key, pr_jobs())}]
        return next(run for run in self.runs if (run["id"], run["run_attempt"]) == key)


class IncrementalPlan(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.repo = IncrementalRepository(directory.name)
        self.github = IncrementalGitHub(self.repo.ready_head)
        self.stderr = io.StringIO()

    def environment(self, **changes):
        return {"INCREMENTAL_PR_PLAN": "true", "EVENT": "pull_request", "PR_ACTION": "synchronize",
                "GITHUB_REPOSITORY": REPOSITORY, "HEAD_REPOSITORY": REPOSITORY, "PR_NUMBER": "7",
                "HEAD_REF": "feature", "BASE_SHA": self.repo.sha("master"), "HEAD_SHA": self.repo.sha(), **changes}

    def lookup(self, **changes):
        with redirect_stderr(self.stderr):
            return v.lookup_incremental(self.environment(**changes), self.github, self.repo.root)

    def plan(self, **changes):
        record = self.lookup(**changes)
        self.assertIsNotNone(record, self.stderr.getvalue())
        return record, v.select(record["paths"], incremental=record)

    def assert_whole_pr(self, reason, **changes):
        self.assertIsNone(self.lookup(**changes))
        self.assertIn(reason, self.stderr.getvalue())

    def test_changelog_only_merge_from_master_plans_no_heavy_lanes(self):
        self.repo.on_master({"CHANGELOG.md": "# Changelog\n\n- master entry\n- base entry\n\n\n\n\n\n- older entry\n",
                             "crates/iptv-core/src/master.rs": "pub fn master() { /* master */ }\n"})
        self.repo.merge_master({"CHANGELOG.md": "# Changelog\n\n- PR entry\n- master entry\n- base entry\n\n\n\n\n\n- older entry\n"})
        record, plan = self.plan()
        self.assertEqual(record, {"run_id": 950, "attempt": 1, "head_sha": self.repo.ready_head, "paths": ["CHANGELOG.md"]})
        self.assertEqual({lane: plan[lane] for lane in HEAVY}, dict.fromkeys(HEAVY, False))
        self.assertEqual((plan["fuzz"], plan["macos_host"], plan["incremental"]), ([], "skip", record))
        # The whole PR diff would have re-planned its Rust lanes.
        self.assertTrue(v.select(["CHANGELOG.md", "crates/iptv-core/src/pr.rs"])["host"])
        self.assertEqual(v.gate(plan, Aggregate.successful_needs(plan)), [])
        self.assertIn("Planning from ready run 950", self.stderr.getvalue())

    def test_rust_edit_after_a_green_run_plans_its_lanes(self):
        self.repo.commit({"crates/iptv-core/src/pr.rs": "pub fn pr() { /* PR fixup */ }\n"}, "fixup")
        record, plan = self.plan()
        self.assertEqual(record["paths"], ["crates/iptv-core/src/pr.rs"])
        self.assertEqual(plan, v.select(["crates/iptv-core/src/pr.rs"]) | {"incremental": record})
        self.assertTrue(all(plan[lane] for lane in ("host", "windows", "android", "coverage")))

    def test_master_side_rust_only_plans_no_lanes(self):
        self.repo.on_master({"crates/iptv-core/src/master.rs": "pub fn master() { /* master */ }\n"})
        self.repo.merge_master()
        record, plan = self.plan()
        self.assertEqual(record["paths"], [])
        self.assertEqual({lane: plan[lane] for lane in HEAVY}, dict.fromkeys(HEAVY, False))

    def test_a_file_both_sides_changed_plans_its_lanes(self):
        # Master changes a file the PR changes; the merged combination is untested.
        self.repo.on_master({"crates/iptv-core/src/pr.rs": "pub fn pr() {}\npub fn added_on_master() {}\n"})
        self.repo.merge_master({"crates/iptv-core/src/pr.rs": "pub fn pr() { /* PR change */ }\npub fn added_on_master() {}\n"})
        record, plan = self.plan()
        self.assertEqual(record["paths"], ["crates/iptv-core/src/pr.rs"])
        self.assertTrue(plan["host"] and plan["coverage"])

    def test_force_push_or_rebase_plans_the_whole_pr(self):
        self.repo.git("reset", "-q", "--hard", "master")
        self.repo.commit({"crates/iptv-core/src/pr.rs": "pub fn pr() { /* rewritten */ }\n"}, "rewritten")
        self.assert_whole_pr("is not an ancestor")

    def test_no_earlier_ready_run_plans_the_whole_pr(self):
        self.github.runs = []
        self.assert_whole_pr("No earlier ready run qualified")
        self.github = IncrementalGitHub(self.repo.ready_head, number=8)
        self.assert_whole_pr("No earlier ready run qualified")

    def test_a_draft_or_otherwise_unqualified_earlier_run_plans_the_whole_pr(self):
        def failed(name):
            return [dict(job, conclusion="failure") if job["name"] == name else job for job in pr_jobs()]
        run = self.github.runs[0]
        cases = {
            "draft run fails its own gate": ({}, failed("validation")),
            "failed change detection": ({}, failed("plan")),
            "missing helpers": ({}, [job for job in pr_jobs() if job["name"] != "helpers"]),
            "fork head": ({"head_repository": {"full_name": "example/fork"}}, None),
            "other workflow": ({"path": ".github/workflows/ci.yml"}, None),
            "other pull request": ({"pull_requests": [{"number": 8}]}, None),
            "push event": ({"event": "push"}, None),
            "still running": ({"status": "in_progress"}, None),
        }
        for name, (changes, jobs) in cases.items():
            with self.subTest(name):
                self.github.runs = [{**run, **changes}]
                self.github.jobs = {(950, 1): jobs} if jobs else {}
                self.assert_whole_pr("No earlier ready run qualified")

    def test_planning_inputs_changed_on_either_side_plan_the_whole_pr(self):
        self.repo.on_master({"tools/ci/validation-plan.py": "# synthetic planner v2\n"})
        self.repo.merge_master()
        self.assert_whole_pr("planning inputs changed since ready run 950: tools/ci/validation-plan.py")

    def test_contract_change_on_master_without_a_merge_plans_the_whole_pr(self):
        # H1 passed; master then changes a planning input; H2 adds only CHANGELOG.md
        # without merging master. Both merge bases are the old fork point, but this
        # run tests the PR merged with the new base, which has the new contract.
        self.repo.on_master({"tools/ci/validation-plan.py": "# synthetic planner v2\n"})
        self.repo.commit({"CHANGELOG.md": "# Changelog\n\n- PR entry\n- another PR entry\n"}, "docs only")
        self.assertEqual(self.repo.git("merge-base", "master", "HEAD"), self.repo.git("merge-base", "master", self.repo.ready_head))
        self.assert_whole_pr("planning inputs changed since ready run 950: tools/ci/validation-plan.py")

    def test_a_reverted_contract_change_on_master_still_plans_the_whole_pr(self):
        self.repo.on_master({"tools/ci/validation-plan.py": "# synthetic planner v2\n"})
        self.repo.on_master({"tools/ci/validation-plan.py": "# synthetic planner\n"})
        self.repo.commit({"CHANGELOG.md": "# Changelog\n\n- PR entry\n- another PR entry\n"}, "docs only")
        self.assert_whole_pr("planning inputs changed since ready run 950: tools/ci/validation-plan.py")

    def test_a_contract_edit_only_in_a_master_merge_commit_plans_the_whole_pr(self):
        # Neither merged branch edits the planner; only the merge commit's result does.
        repo = self.repo
        repo.git("checkout", "-q", "-b", "topic", "master")
        repo.commit({"crates/iptv-core/src/master.rs": "pub fn master() { /* topic */ }\n"}, "topic change")
        repo.git("checkout", "-q", "master")
        repo.commit({"crates/iptv-core/src/other.rs": "pub fn other() {}\n"}, "master change")
        repo.git("merge", "-q", "--no-ff", "--no-commit", "topic")
        (repo.root / "tools/ci/validation-plan.py").write_text("# synthetic planner edited in the merge\n")
        repo.git("add", "-A")
        repo.git("commit", "-q", "-m", "Merge topic")
        # Plain `git log --name-only` shows no files for the merge commit.
        since = repo.git("merge-base", "master", repo.ready_head)
        self.assertNotIn("tools/ci/validation-plan.py", repo.git("log", "--format=", "--name-only", f"{since}..master"))
        repo.git("checkout", "-q", "feature")
        repo.commit({"CHANGELOG.md": "# Changelog\n\n- PR entry\n- another PR entry\n"}, "docs only")
        self.assert_whole_pr("planning inputs changed since ready run 950: tools/ci/validation-plan.py")

    def test_switch_events_forks_and_api_errors_plan_the_whole_pr(self):
        self.repo.commit({"CHANGELOG.md": "# Changelog\n\n- edited\n"}, "docs")
        self.assertEqual(self.plan()[0]["paths"], ["CHANGELOG.md"])
        for changes in ({"INCREMENTAL_PR_PLAN": ""}, {"INCREMENTAL_PR_PLAN": "TRUE"}, {"EVENT": "push"},
                        {"PR_ACTION": "opened"}, {"PR_ACTION": "edited"}):
            with self.subTest(changes=changes):
                calls = len(self.github.calls)
                self.assertIsNone(self.lookup(**changes))
                self.assertEqual(len(self.github.calls), calls)
        for action in ("ready_for_review", "reopened"):
            with self.subTest(action=action):
                self.assertIsNotNone(self.lookup(PR_ACTION=action))
        self.assert_whole_pr("comes from a fork", HEAD_REPOSITORY="example/fork")
        for failure in ("workflows/", "/attempts/1", "/jobs?"):
            with self.subTest(failure=failure):
                self.github.fail = failure
                self.assert_whole_pr("synthetic GitHub API failure")
        self.github.fail = None
        self.assert_whole_pr("Planning the whole pull request", HEAD_SHA="9" * 40)

    def test_patch_delta_compares_each_paths_pr_side_change(self):
        base, head = {"a.rs": "1", "b.md": "1", "c.rs": "1"}, {"a.rs": "2", "b.md": "2", "c.rs": "1"}
        # The same patch on a newer base: nothing to re-plan except master's c.rs, which the PR never touches.
        self.assertEqual(v.patch_delta(base, head, {**base, "c.rs": "3"}, {**head, "c.rs": "3"}), ([], {"c.rs"}))
        # A reverted PR change counts; so does a new file.
        self.assertEqual(v.patch_delta(base, head, base, {**head, "a.rs": "1", "d.rs": "1"})[0], ["a.rs", "d.rs"])

    def test_the_record_is_checked_where_it_is_trusted(self):
        record = {"run_id": 950, "attempt": 1, "head_sha": "a" * 40, "paths": ["CHANGELOG.md"]}
        plan = v.select(["CHANGELOG.md"], incremental=record)
        needs = Aggregate.successful_needs(plan)
        self.assertEqual(v.gate(plan, needs), [])
        for bad in ({**record, "paths": ["b", "a"]}, {**record, "run_id": "950"}, {**record, "head_sha": "short"},
                    {**record, "extra": 1}, {**record, "paths": [""]}):
            with self.subTest(bad=bad):
                with self.assertRaises(ValueError):
                    v.select(bad["paths"] if isinstance(bad.get("paths"), list) else [], incremental=bad)
                self.assertIn("invalid earlier ready run evidence", v.gate({**plan, "incremental": bad}, needs))
        with self.assertRaises(ValueError):
            v.select(["crates/iptv-core/src/pr.rs"], incremental=record)
        with self.assertRaises(ValueError):
            v.select([], "full", incremental=record)
        self.assertIn("only pull request validation can plan from an earlier ready run",
                      v.gate({**plan, "tier": "full"}, needs))


def draft_jobs(**conclusions):
    """Jobs of a draft run like 46356517947: Rust change, deferred lanes skipped, the gate failed on purpose."""
    host_steps = [{"name": v.HOST_TIER_STEP, "conclusion": "success"}]
    jobs = [{"name": "plan", "conclusion": "success"}, {"name": "helpers", "conclusion": "success"},
            {"name": "android / android-check", "conclusion": "success"},
            {"name": "android / android-packaging", "conclusion": "skipped"},
            {"name": "windows / windows", "conclusion": "success"},
            {"name": v.LINUX_CORE_JOB, "conclusion": "success",
             "steps": [*host_steps, {"name": v.CREDENTIALS_ON_HOST_STEP, "conclusion": "skipped"}]},
            {"name": "host / host-tests (ubuntu-24.04, app)", "conclusion": "success", "steps": host_steps},
            {"name": v.MACOS_HOST_JOB, "conclusion": "success",
             "steps": [*host_steps, {"name": v.IOS_ON_HOST_STEP, "conclusion": "skipped"}]},
            {"name": "validation", "conclusion": "failure"}]
    jobs += [{"name": name, "conclusion": "skipped"}
             for name in ("tools", "fuzz", "ios", "stress", "packages", "credentials", "windows-package",
                          "coverage", "candidate", "smoke", "matrix.context", "seal-candidate")]
    return [dict(job, conclusion=conclusions.get(job["name"], job["conclusion"])) for job in jobs]


class DraftGitHub:
    """Synthetic GitHub REST responses for a PR's earlier runs at one commit; no network."""

    def __init__(self, head_sha, number=7):
        self.head_sha = head_sha
        self.runs = [pr_run(960, head_sha=head_sha, head_branch="feature", pull_requests=[{"number": number}],
                            conclusion="failure", head_commit={"id": head_sha, "tree_id": TREE})]
        self.jobs = {}
        self.details = {}
        self.fail = None
        self.calls = []

    def __call__(self, path, paginate=False):
        self.calls.append(path)
        if self.fail and self.fail in path:
            raise OSError("synthetic GitHub API failure")
        path = path.removeprefix(f"repos/{REPOSITORY}/")
        if path.startswith("actions/workflows/validation.yml/runs?"):
            assert all(part in path for part in ("event=pull_request", "status=completed", "branch=feature",
                                                 f"head_sha={self.head_sha}")), path
            return {"workflow_runs": [run for run in self.runs if run["status"] == "completed"]}
        match = re.fullmatch(r"actions/runs/(\d+)(?:/attempts/(\d+)/jobs\?per_page=100)?", path)
        assert match, path
        if match[2]:
            assert paginate
            return [{"jobs": self.jobs.get((int(match[1]), int(match[2])), draft_jobs())}]
        run = next(run for run in self.runs if run["id"] == int(match[1]))
        return {**run, **self.details}


class DraftReadyReuse(unittest.TestCase):
    APP = "crates/iptv-app/src/ready.rs"

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.repo = IncrementalRepository(directory.name)
        self.github = DraftGitHub(self.repo.ready_head)
        self.stderr = io.StringIO()

    def environment(self, **changes):
        return {"DRAFT_READY_REUSE": "true", "EVENT": "pull_request", "PR_ACTION": "ready_for_review",
                "DRAFT": "false", "GITHUB_REPOSITORY": REPOSITORY, "HEAD_REPOSITORY": REPOSITORY,
                "PR_NUMBER": "7", "HEAD_REF": "feature", "GITHUB_RUN_ID": "970",
                "BASE_SHA": self.repo.sha("master"), "HEAD_SHA": self.repo.sha(), **changes}

    def lookup(self, **changes):
        with redirect_stderr(self.stderr):
            return v.lookup_draft_reuse(self.environment(**changes), self.github, self.repo.root)

    def paths(self):
        return self.repo.git("diff", "--name-only", f"{self.repo.sha('master')}...HEAD").split()

    def plan(self, **changes):
        record = self.lookup(**changes)
        self.assertIsNotNone(record, self.stderr.getvalue())
        return record, v.select(self.paths(), draft_reuse=record)

    def assert_runs_everything(self, reason, **changes):
        self.assertIsNone(self.lookup(**changes))
        self.assertIn(reason, self.stderr.getvalue())

    def test_marking_ready_runs_only_what_the_draft_deferred(self):
        record, plan = self.plan()
        self.assertEqual(record, {"run_id": 960, "attempt": 1, "head_sha": self.repo.ready_head,
                                  "lanes": ["host-linux", "macos-host", "windows", "android"]})
        whole = v.select(self.paths())
        draft = v.select(self.paths(), draft=True)
        self.assertTrue(whole["host"] and whole["windows"] and whole["android"] and whole["coverage"])
        self.assertEqual((plan["host"], plan["windows"], plan["android"], plan["macos_host"]), (False, False, False, "skip"))
        # Every lane the draft deferred still runs, exactly as a whole-PR plan selects it.
        for lane in v.DRAFT_DEFERRED:
            self.assertEqual(plan[lane], whole[lane], lane)
        self.assertEqual(draft["deferred"], [lane for lane in v.DRAFT_DEFERRED if whole[lane]])
        self.assertEqual(plan["draft_reused"], record)
        self.assertEqual(v.gate(plan, Aggregate.successful_needs(plan)), [])
        self.assertIn("Draft run 960 attempt 1 passed this commit", self.stderr.getvalue())

    def test_an_app_change_reruns_macos_host_checks_with_the_harness(self):
        self.repo.commit({self.APP: "pub fn ready() {}\n"}, "app change")
        self.github = DraftGitHub(self.repo.sha())
        record, plan = self.plan()
        self.assertTrue(plan["macos_app"])
        self.assertEqual(plan["draft_reused"]["lanes"], ["host-linux", "windows", "android"])
        self.assertIn("macos-host", record["lanes"])
        # The host job runs its macOS part only: ci.yml skips Linux for host-linux.
        self.assertEqual((plan["host"], plan["macos_host"]), (True, "host"))
        self.assertEqual(v.gate(plan, Aggregate.successful_needs(plan)), [])

    def test_only_units_whose_jobs_all_passed_are_reused(self):
        cases = {
            "windows / windows": ("failure", "windows"),
            "android / android-check": ("cancelled", "android"),
            "host / host-tests (ubuntu-24.04, app)": ("failure", "host-linux"),
            v.MACOS_HOST_JOB: ("cancelled", "macos-host"),
        }
        for name, (conclusion, unit) in cases.items():
            with self.subTest(name):
                self.github.jobs = {(960, 1): draft_jobs(**{name: conclusion})}
                record = self.lookup()
                self.assertNotIn(unit, record["lanes"])
                self.assertEqual(len(record["lanes"]), 3)
        # A required job missing, duplicated, or without its host step is not proof.
        jobs = draft_jobs()
        cases = {
            "missing": [job for job in jobs if job["name"] != "windows / windows"],
            "duplicated": [*jobs, {"name": "windows / windows", "conclusion": "success"}],
            "unexpected job": [*jobs, {"name": "windows / other", "conclusion": "failure"}],
            "no host step": [dict(job, steps=[]) if job["name"] == v.MACOS_HOST_JOB else job for job in jobs],
        }
        for name, listed in cases.items():
            with self.subTest(name):
                self.assertEqual(len({unit for unit in v.DRAFT_REUSABLE if v.draft_covered(unit, listed)}), 3)

    def test_collocated_credentials_and_ios_need_their_own_passed_step(self):
        jobs = draft_jobs()
        self.assertFalse(v.draft_covered("credentials", jobs))
        self.assertFalse(v.draft_covered("ios", jobs))
        passed = [dict(job, steps=[{**step, "conclusion": "success"} for step in job["steps"]]) if "steps" in job else job
                  for job in jobs]
        self.assertTrue(v.draft_covered("credentials", passed))
        self.assertTrue(v.draft_covered("ios", passed))
        standalone = [*jobs, {"name": "ios / compile", "conclusion": "success"},
                      {"name": "credentials / isolated-broker", "conclusion": "failure"}]
        self.assertTrue(v.draft_covered("ios", standalone))
        self.assertFalse(v.draft_covered("credentials", standalone))
        # A reused unit is dropped from the plan, and the gate expects no host evidence for it.
        record = {"run_id": 960, "attempt": 1, "head_sha": "a" * 40, "lanes": ["windows", "ios", "credentials"]}
        plan = v.select([".github/actions/setup/action.yml"], draft_reuse=record)
        self.assertEqual((plan["ios"], plan["ios_on_host"], plan["credentials"], plan["credentials_on_host"]),
                         (False, False, False, False))
        self.assertEqual(v.gate(plan, Aggregate.successful_needs(plan)), [])

    def test_unqualified_or_older_runs_are_never_used(self):
        run = self.github.runs[0]
        cases = {
            "cancelled run": ({"conclusion": "cancelled"}, None),
            "gate cancelled": ({}, draft_jobs(validation="cancelled")),
            "failed change detection": ({}, draft_jobs(plan="failure")),
            "failed helpers": ({}, draft_jobs(helpers="failure")),
            "fork head": ({"head_repository": {"full_name": "example/fork"}}, None),
            "other workflow": ({"path": ".github/workflows/ci.yml"}, None),
            "other pull request": ({"pull_requests": [{"number": 8}]}, None),
            "other branch": ({"head_branch": "other"}, None),
            "other commit": ({"head_sha": "9" * 40}, None),
            "push event": ({"event": "push"}, None),
            "this run": ({"id": 970}, None),
        }
        for name, (changes, jobs) in cases.items():
            with self.subTest(name):
                self.github.runs = [{**run, **changes}]
                self.github.jobs = {(changes.get("id", 960), 1): jobs} if jobs else {}
                self.assert_runs_everything("No earlier run at this commit qualified")
        # The run itself is re-read: its latest attempt must still be this commit's.
        self.github.runs, self.github.jobs = [run], {}
        for changes in ({"head_sha": "9" * 40}, {"status": "in_progress"}, {"run_attempt": 0}):
            with self.subTest(details=changes):
                self.github.details = changes
                self.assert_runs_everything("No earlier run at this commit qualified")
        self.github.details = {}
        # The newest earlier run decides, even when an older one would qualify.
        self.github.runs = [run, {**run, "id": 965, "created_at": "2026-11-29T18:00:00Z", "conclusion": "cancelled"}]
        self.assert_runs_everything("No earlier run at this commit qualified")
        # The latest attempt's jobs are the evidence.
        self.github.runs = [{**run, "run_attempt": 2}]
        self.github.jobs = {(960, 1): draft_jobs(), (960, 2): draft_jobs(**{"windows / windows": "failure"})}
        self.assertNotIn("windows", self.lookup()["lanes"])

    def test_master_changes_to_the_contract_or_the_prs_files_rerun_everything(self):
        self.repo.on_master({"crates/iptv-core/src/master.rs": "pub fn master() { /* master */ }\n"})
        self.assertIsNotNone(self.lookup(), self.stderr.getvalue())
        self.repo.on_master({"crates/iptv-core/src/pr.rs": "pub fn pr() {}\npub fn added_on_master() {}\n"})
        self.assert_runs_everything("master changed files this pull request changes: crates/iptv-core/src/pr.rs")
        self.setUp()
        self.repo.on_master({"tools/ci/validation-plan.py": "# synthetic planner v2\n"})
        self.repo.on_master({"tools/ci/validation-plan.py": "# synthetic planner\n"})
        self.assert_runs_everything("planning inputs changed on master since run 960: tools/ci/validation-plan.py")

    def test_switch_events_forks_and_api_errors_run_everything(self):
        for changes in ({"DRAFT_READY_REUSE": ""}, {"DRAFT_READY_REUSE": "TRUE"}, {"EVENT": "push"},
                        {"PR_ACTION": "synchronize"}, {"PR_ACTION": "opened"}, {"PR_ACTION": "reopened"},
                        {"DRAFT": "true"}):
            with self.subTest(changes=changes):
                calls = len(self.github.calls)
                self.assertIsNone(self.lookup(**changes))
                self.assertEqual(len(self.github.calls), calls)
        self.assert_runs_everything("comes from a fork", HEAD_REPOSITORY="example/fork")
        for failure in ("workflows/", "runs/960", "/jobs?"):
            with self.subTest(failure=failure):
                self.github.fail = failure
                self.assert_runs_everything("synthetic GitHub API failure")
        self.github.fail = None
        self.assertIsNotNone(self.lookup())

    def test_the_record_is_checked_where_it_is_trusted(self):
        record = {"run_id": 960, "attempt": 1, "head_sha": "a" * 40, "lanes": ["host-linux", "windows"]}
        plan = v.select(["crates/iptv-core/src/pr.rs"], draft_reuse=record)
        needs = Aggregate.successful_needs(plan)
        self.assertEqual(v.gate(plan, needs), [])
        for bad in ({**record, "lanes": ["windows", "host-linux"]}, {**record, "lanes": []}, {**record, "lanes": ["fuzz"]},
                    {**record, "run_id": "960"}, {**record, "head_sha": "short"}, {**record, "extra": 1}):
            with self.subTest(bad=bad):
                with self.assertRaises(ValueError):
                    v.select(["crates/iptv-core/src/pr.rs"], draft_reuse=bad)
                self.assertIn("invalid draft run evidence", v.gate({**plan, "draft_reused": bad}, needs))
        for tier, draft in (("full", False), ("pr", True)):
            with self.assertRaises(ValueError):
                v.select([], tier, draft=draft, draft_reuse=record)
        self.assertIn("only a ready pull request run can reuse its draft run's results",
                      v.gate({**plan, "tier": "full"}, needs))
        self.assertIn("a lane reused from the draft run is still selected", v.gate({**plan, "windows": True}, needs))
        macos = {**record, "lanes": ["macos-host"]}
        routed = v.select(["crates/iptv-core/src/pr.rs"], draft_reuse=macos)
        self.assertEqual(routed["macos_host"], "skip")
        self.assertIn("macOS host checks reused from the draft run are still routed",
                      v.gate({**routed, "macos_host": "host"}, Aggregate.successful_needs({**routed, "macos_host": "host"})))
        # A unit the plan does not need is not recorded as reused.
        self.assertNotIn("draft_reused", v.select(["docs/ci.md"], draft_reuse=record))


class EmbeddedMarkdownScanner(unittest.TestCase):
    def test_literal_raw_and_deleted_markdown_inputs(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "source.rs"
            source.write_text('include_str ! ("deleted.md"); include_bytes! {r#"bytes.MD"#}; include_str!["square.md"]; include_str!("other.sql");')
            self.assertEqual(list(markdown_includes(source)), [(Path(directory) / name).resolve()
                                                              for name in ("deleted.md", "bytes.MD", "square.md")])

    def test_comments_are_rust_trivia_and_commented_macros_are_ignored(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "source.rs"
            source.write_text("let quote = '\"'; "
                              'include_str /* nested /* comment */ end */ ! ("help.md"); '
                              'include_bytes! /* comment */ ["bytes.md"]; '
                              'include_str! // comment\n {"line.md"}; '
                              '// include_str!("ignored.md");\n'
                              '/* include_str!("also-ignored.md"); */')
            self.assertEqual([path.name for path in markdown_includes(source)], ["help.md", "bytes.md", "line.md"])

    def test_unknown_computed_paths_fail_instead_of_hiding_consumers(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "source.rs"
            for expression in ('include_str!(DOC)', 'include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/help.md"))'):
                source.write_text(expression)
                with self.assertRaisesRegex(AssertionError, "computed include path needs scanner support"):
                    list(markdown_includes(source))


class Selection(unittest.TestCase):
    def test_docs_do_not_start_builds(self):
        plan = v.select(["README.md", "docs/architecture.md", "AGENTS.md"])
        self.assertFalse(any(plan[lane] for lane in v.LANES))

    def test_consumed_docs_select_their_actual_consumers(self):
        self.assertTrue(v.select(["docs/platform-support.md"])["host"])
        self.assertTrue(v.select(["docs/development.md"])["helpers_full"])
        self.assertFalse(v.select(["docs/development.md"])["host"])
        self.assertFalse(v.select(["docs/release.md"])["helpers_full"])

    def test_changed_lint_wrappers_execute_as_well_as_receive_syntax_checks(self):
        for path in ("tools/ci/lint.sh", "tools/ci/check-line-length.sh"):
            self.assertTrue(v.select([path])["host"], path)
            self.assertTrue(v.select([path])["helpers_full"], path)

    def test_platform_and_production_key_inputs_have_required_lanes(self):
        for path in ("crates/iptv-app/src/host/native/credential_key.rs", "crates/iptv-app/src/host/native/credential_key/linux.rs",
                     "crates/iptv-app/src/wiring/runtime_owner.rs",
                     "crates/iptv-app/src/host/native.rs",
                     "crates/iptv-app/src/host/native/casting.rs",
                     "crates/iptv-app/src/host/native/casting/airplay.rs",
                     "tools/ci/isolated-credentials.py", "crates/iptv-store-sqlite/src/lib.rs"):
            self.assertTrue(v.select([path])["credentials"], path)
        for path in ("tools/fetch-mpvkit.sh", "tools/mpv-runtime-ios/runtime-ios.json",
                     "crates/iptv-player-mpv/src/mpv/ios.rs", "tools/ci/check-ios.sh",
                     "crates/iptv-app/nsh.json", "tools/check-ios-simulator-entitlements.sh",
                     "crates/iptv-app/src/host/native/apple_airplay.m", "tools/apple-airplay-probe/view.rs"):
            self.assertTrue(v.select([path])["ios"], path)
        self.assertFalse(v.select(["docs/architecture.md"])["ios"])

    def test_markdown_and_repository_metadata_use_light_checks(self):
        docs = ("hosts/tizen/README.md", "hosts/tizen-nsh/README.md", "crates/iptv-tui/README.md",
                "art/icon/README.md", "tools/README.md", "hosts/android/README.md", "crates/iptv-core/README.md",
                "docs/privacy-policy/index.html", "docs/screenshots/synthetic.png", "nested/NOTES.MD")
        metadata = (".github/pull_request_template.md", ".github/ISSUE_TEMPLATE/bug.yml",
                    ".github/ISSUE_TEMPLATE/config.yml", ".github/CODEOWNERS", ".github/dependabot.yml")
        for path in (*docs, *metadata):
            with self.subTest(path=path):
                plan = v.select([path])
                self.assertFalse(any(plan[lane] for lane in v.LANES), plan)
                self.assertEqual(plan["macos_host"], "skip")
                self.assertEqual(plan["helpers_full"], path in metadata)
                self.assertFalse(plan["actionlint"])

    def test_packaged_markdown_and_unknown_inputs_keep_consumers(self):
        for path in ("tools/mpv-runtime/README.md", "tools/mpv-runtime-unix/build/README.md",
                     "crates/iptv-app/fonts/README.md", "LICENSE", "about.toml"):
            with self.subTest(path=path):
                plan = v.select([path])
                self.assertTrue(plan["packages"])
                self.assertEqual(plan["windows-package"], not path.startswith("tools/mpv-runtime-unix/"))
                self.assertTrue(plan["android"])
        self.assertTrue(v.select(["tools/mpv-runtime-ios/README.md"])["ios"])
        for path in ("vendor/nsh-tv/README.md", "vendor/synthetic/README.md", ".gitattributes", "unknown.input"):
            self.assertTrue(v.select([path])["host"], path)
        # The explicit embedded-doc exception survives removal of the asset.
        self.assertTrue(v.select(["docs/platform-support.md"])["host"])

    def test_unrelated_workflows_select_helpers_and_actionlint_only(self):
        for name in ("prune-caches", "privacy-policy", "nsh-cli-releases", "release", "promote-native",
                     "mpv-runtime", "dependency-candidate", "new-standalone"):
            path = f".github/workflows/{name}.yml"
            with self.subTest(path=path):
                plan = v.select([path])
                self.assertFalse(any(plan[lane] for lane in v.LANES), plan)
                self.assertTrue(plan["helpers_full"])
                self.assertTrue(plan["actionlint"])
        # Light inputs cannot suppress selection from unrelated production edits.
        mixed = v.select([".github/workflows/prune-caches.yml", "crates/iptv-core/src/guide.rs"])
        self.assertTrue(mixed["host"])
        self.assertTrue(mixed["fuzz"])
        self.assertTrue(mixed["stress"])

    def test_workflow_graph_is_transitive_and_unknown_forms_fail_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            workflows = root / ".github/workflows"
            workflows.mkdir(parents=True)
            (root / "fuzz").mkdir()
            (root / "fuzz/Cargo.toml").write_text((v.ROOT / "fuzz/Cargo.toml").read_text())
            (workflows / "validation.yml").write_text("jobs:\n  first:\n    uses: './.github/workflows/shared.yml' # comment\n")
            (workflows / "shared.yml").write_text('jobs:\n  second:\n    uses: "./.github/workflows/child.yaml"\n')
            (workflows / "child.yaml").write_text("jobs:\n  cycle:\n    uses: ./.github/workflows/shared.yml\n")
            self.assertEqual(v.validation_workflows(root), {f".github/workflows/{name}" for name in
                                                           ("validation.yml", "shared.yml", "child.yaml")})
            self.assertTrue(all(v.select([".github/workflows/child.yaml"], root=root)[lane] for lane in v.LANES))
            # Even a formerly classified lane becomes light when it is no longer called.
            self.assertFalse(any(v.select([".github/workflows/ci.yml"], root=root)[lane] for lane in v.LANES))
            for text in ("jobs:\n  x:\n    uses: ./.github/workflows/missing.yml\n",
                         'jobs: {x: {uses: "./.github/workflows/shared.yml"}}\n',
                         "jobs:\n  x:\n    uses: ${{ inputs.workflow }}\n",
                         'jobs:\n  x:\n    uses: "./.github\\u002fworkflows/ci.yml"\n',
                         "jobs:\n  x:\n    uses: *workflow-alias\n",
                         'jobs:\n  x:\n    "uses": "./.github\\u002fworkflows/ci.yml"\n',
                         'jobs:\n  x:\n    "us\\u0065s": "./.github\\u002fworkflows/ci.yml"\n',
                         'jobs: {x: {"us\\u0065s": "./.github\\u002fworkflows/ci.yml"}}\n',
                         '{jobs: {x: {"us\\u0065s": "./.github\\u002fworkflows/ci.yml"}}}\n',
                         'jobs:\n  x:\n    <<: {"us\\u0065s": "./.github\\u002fworkflows/ci.yml"}\n',
                         'jobs:\n  x: {"us\\u0065s": "./.github\\u002fworkflows/ci.yml"}\n',
                         'jobs:\n  x:\n    ?\n      uses\n    :\n      "./.github/\\\n      workflows/ci.yml"\n',
                         'jobs:\n  x:\n    {"us\\u0065s": "./.github\\u002fworkflows/ci.yml"}\n',
                         'jobs:\n   x: {"us\\u0065s": "./.github\\u002fworkflows/ci.yml"}\n',
                         'jobs:\n    x: {"us\\u0065s": "./.github\\u002fworkflows/ci.yml"}\n',
                         'env: &a {"us\\u0065s": "./.github\\u002fworkflows/ci.yml"}\njobs:\n  j:\n    *a\n',
                         'jobs:\n  x:\n      uses: "./.github\\u002fworkflows/ci.yml"\n'):
                (workflows / "validation.yml").write_text(text)
                self.assertIsNone(v.validation_workflows(root))
                self.assertTrue(all(v.select([".github/workflows/unrelated.yml"], root=root)[lane] for lane in v.LANES))

    def test_workflow_lint_is_selected_for_actions_and_full_tiers(self):
        self.assertTrue(v.select([".github/actions/setup/action.yml"])["actionlint"])
        self.assertTrue(v.select([], "full")["actionlint"])
        self.assertTrue(v.select([], "release")["actionlint"])
        self.assertFalse(v.select(["tools/ci/test-validation-plan.py"])["actionlint"])

    def assert_embedded_markdown_classified(self, root):
        found = set()
        for tree in ("crates", "hosts", "fuzz", "vendor"):
            for source in (root / tree).rglob("*.rs"):
                for included in markdown_includes(source):
                    path = included.relative_to(root).as_posix()
                    found.add(path)
                    self.assertFalse(v.documentation(path), f"{source}: embedded {path} needs a planner exception")
                    self.assertTrue(v.select([path])["host"], path)
        return found

    def test_rust_embedded_markdown_never_routes_as_documentation(self):
        self.assertIn("docs/platform-support.md", self.assert_embedded_markdown_classified(v.ROOT))

    def test_fuzz_and_vendor_markdown_consumers_cannot_bypass_the_guard(self):
        for tree in ("fuzz", "vendor"):
            with self.subTest(tree=tree), tempfile.TemporaryDirectory() as directory:
                root = Path(directory).resolve()
                source = root / tree / "src/synthetic.rs"
                source.parent.mkdir(parents=True)
                source.write_text('include_str!("../../docs/synthetic.md");')
                with self.assertRaisesRegex(AssertionError, "embedded docs/synthetic.md needs a planner exception"):
                    self.assert_embedded_markdown_classified(root)

    def test_packaging_helper_dependency_closure(self):
        for path in ("tools/ci/notices.hbs", "tools/ci/component-inventory.py", "tools/ci/crypto-native-notices.py",
                     "tools/ci/check-package-lock.py", "crates/iptv-cast/NOTICE-pyatv.md"):
            plan = v.select([path])
            self.assertTrue(plan["packages"], path)
            self.assertFalse(plan["android_package"], path)
            self.assertTrue(plan["windows-package"], path)
        plan = v.select(["tools/ci/verify-macos-dmg.py"])
        self.assertEqual([entry["platform"] for entry in plan["package_matrix"]["include"]], ["macos"])

    def test_pure_core_keeps_correctness_production_and_android_compile(self):
        plan = v.select(["crates/iptv-core/src/guide.rs"])
        for lane in ("host", "windows", "android"):
            self.assertTrue(plan[lane], lane)
        for lane in ("android_package", "packages", "windows-package", "smoke"):
            self.assertFalse(plan[lane], lane)
        # Rust source changes measure coverage so a floor drop fails the PR, not master.
        self.assertTrue(plan["coverage"])
        self.assertTrue(plan["fuzz"])
        self.assertTrue(plan["stress"])

    def test_macos_host_uses_packaging_only_in_the_full_tier_when_both_are_selected(self):
        cases = (
            (["Cargo.lock"], "pr", "host"),
            # A PR runs both on parallel runners: the serial job ended last (#334).
            (["hosts/macos/Synthetic.swift"], "pr", "host"),
            ([".github/actions/setup/action.yml"], "pr", "host"),
            (["crates/iptv-core/src/guide.rs"], "pr", "host"),
            (["hosts/android/app/build.gradle.kts"], "pr", "skip"),
            (["hosts/ios/Synthetic.swift"], "pr", "skip"),
            (["tools/ci/smoke-macos-dmg.sh"], "pr", "skip"),
            ([], "full", "packages"),
            ([], "release", "host"),
        )
        for paths, tier, job in cases:
            with self.subTest(paths=paths, tier=tier):
                self.assertEqual(v.select(paths, tier)["macos_host"], job)
        self.assertFalse(v.select(["hosts/ios/Synthetic.swift"])["ios_on_host"])
        self.assertTrue(v.select(["Cargo.lock"])["ios_on_host"])
        # The macOS package still builds, and the host job carries the app harness and iOS.
        plan = v.select(["Cargo.lock", "tools/package-macos.sh"])
        self.assertIn({"platform": "macos", "os": "macos-15"}, plan["package_matrix"]["include"])
        self.assertTrue(plan["host"] and plan["macos_app"] and plan["ios_on_host"])
        needs = Aggregate.successful_needs(plan)
        self.assertEqual(v.gate(plan, needs), [])
        self.assertIn("macOS host routing is missing or invalid", v.gate({**plan, "macos_host": "packages"}, needs))

    def test_rust_sources_and_tests_select_coverage_but_docs_and_manifests_do_not(self):
        for path in ("crates/iptv-app/src/screens/recordings_view.rs", "crates/iptv-app/tests/app/recordings.rs",
                     "crates/iptv-store-sqlite/tests/it/migrations.rs", "crates/iptv-web/src/lib.rs"):
            self.assertTrue(v.select([path])["coverage"], path)
        for path in ("README.md", "docs/ci.md", "crates/iptv-presentation/src/i18n/messages.tsv",
                     "hosts/android/app/build.gradle.kts", "Cargo.lock"):
            self.assertFalse(v.select([path])["coverage"], path)
        # Drafts still defer it until the pull request is marked ready.
        self.assertFalse(v.select(["crates/iptv-app/src/screens/recordings_view.rs"], draft=True)["coverage"])

    def test_ci_helper_change_does_not_build_installers(self):
        plan = v.select(["tools/ci/test-sbom.py"])
        self.assertFalse(plan["host"])
        self.assertTrue(plan["helpers_full"])
        for lane in ("packages", "windows-package", "android_package", "coverage", "smoke"):
            self.assertFalse(plan[lane], lane)

    def test_graph_changes_validate_every_lane(self):
        for path in (".github/workflows/validation.yml", ".github/actions/setup/action.yml", "tools/ci/apt-install.sh",
                     "tools/ci/check-plan.py",
                     "tools/ci/native-candidates.json", "tools/ci/native_candidates.py", "tools/ci/run-xvfb.py"):
            plan = v.select([path])
            self.assertTrue(all(plan[lane] for lane in v.LANES), path)

    def test_dependency_changes_keep_native_builds_without_desktop_installers(self):
        for path in ("Cargo.lock", "Cargo.toml", "crates/iptv-guide/Cargo.toml", "rust-toolchain.toml",
                     ".cargo/config.toml", "vendor/nsh-tv/src/lib.rs"):
            plan = v.select([path])
            for lane in ("host", "windows", "android", "smoke", "stress"):
                self.assertTrue(plan[lane], (path, lane))
            self.assertEqual(plan["fuzz"], v.fuzz_targets([], True))
            for lane in ("packages", "windows-package", "coverage"):
                self.assertFalse(plan[lane], (path, lane))
            self.assertEqual(plan["package_matrix"]["include"], [], path)

    def test_synchronized_dependency_locks_do_not_select_desktop_installers(self):
        plan = v.select(["Cargo.lock", "tools/ci/package.Cargo.lock", "fuzz/Cargo.lock", "hosts/tizen-nsh/Cargo.lock"])
        for lane in ("host", "windows", "android", "helpers_full"):
            self.assertTrue(plan[lane], lane)
        self.assertFalse(plan["packages"])
        self.assertFalse(plan["windows-package"])
        package_lock_only = v.select(["tools/ci/package.Cargo.lock"])
        self.assertTrue(package_lock_only["android"])
        self.assertTrue(package_lock_only["smoke"])
        self.assertTrue(package_lock_only["helpers_full"])

    def test_native_and_ui_changes_keep_both_form_factors(self):
        for path in ("crates/iptv-app/src/playback/video.rs", "crates/iptv-runtime/src/lib.rs", "hosts/android/app/src/main/Synthetic.kt",
                     "crates/iptv-player-mpv/src/player.rs", "crates/iptv-nav/src/lib.rs"):
            self.assertTrue(v.select([path])["smoke"], path)

    def test_presentation_changes_run_android_smoke_but_domain_core_does_not(self):
        for path in ("crates/iptv-presentation/src/guide.rs",
                     "crates/iptv-presentation/src/i18n.rs",
                     "crates/iptv-presentation/src/i18n/messages.tsv"):
            self.assertTrue(v.select([path])["smoke"], path)
        self.assertFalse(v.select(["crates/iptv-core/src/recording.rs"])["smoke"])

    def test_app_harness_changes_need_host_tests_but_no_android_or_ios_build(self):
        paths = ["crates/iptv-app/tests/app/play_bar.rs", "crates/iptv-app/tests/app/fixtures/playlist.m3u"]
        plan = v.select(paths)
        self.assertTrue(plan["host"])
        self.assertTrue(plan["windows"])
        self.assertFalse(any(plan[lane] for lane in ("android", "ios", "smoke", "packages", "windows-package")))
        self.assertTrue(v.select([*paths, "crates/iptv-app/src/playback/play_bar.rs"])["smoke"])

    def test_leaf_workflow_edits_exercise_their_lane(self):
        for path, selected in v.LANE_WORKFLOWS.items():
            with self.subTest(path=path):
                plan = v.select([path])
                self.assertEqual([lane for lane in v.LANES if plan[lane]], [selected])
                self.assertTrue(plan["helpers_full"])

    def test_storage_and_epg_changes_keep_large_regressions(self):
        for path in ("crates/iptv-store-sqlite/src/lib.rs", "crates/iptv-import/src/lib.rs", "crates/iptv-epg/src/lib.rs",
                     "crates/iptv-providers/src/xtream/parse.rs", "crates/iptv-guide/src/combined.rs",
                     "crates/iptv-core/src/lib.rs", "crates/iptv-library/src/lib.rs",
                     "crates/iptv-settings/src/lib.rs", "crates/iptv-sqlcipher-init/src/lib.rs"):
            self.assertTrue(v.select([path])["stress"], path)

    def test_execution_wrappers_exercise_their_lanes(self):
        self.assertTrue(v.select(["tools/ci/run-xvfb.py"])["host"])
        self.assertEqual(v.select(["tools/ci/run-fuzz.py"])["fuzz"], v.fuzz_targets([], True))

    def test_linux_smoke_images_select_only_linux_packaging(self):
        images = list((v.ROOT / "tools/ci").glob("Dockerfile.*-smoke"))
        self.assertTrue(images)
        for image in images:
            path = image.relative_to(v.ROOT).as_posix()
            self.assertEqual([entry["platform"] for entry in v.select([path])["package_matrix"]["include"]], ["linux"], path)

    def test_parser_changes_select_related_targets(self):
        self.assertEqual(v.fuzz_targets(["crates/iptv-providers/src/m3u/parser.rs"]), ["catchup", "gzip", "m3u"])
        self.assertEqual(v.fuzz_targets(["crates/iptv-providers/src/xtream.rs"]), ["xtream"])
        self.assertEqual(v.fuzz_targets(["crates/iptv-net/src/playback/hls.rs"]), ["dash", "hls"])
        self.assertEqual(v.fuzz_targets(["fuzz/fuzz_targets/xmltv.rs"]), ["xmltv"])
        self.assertEqual(v.fuzz_targets(["fuzz/shared.rs"]), v.fuzz_targets([], True))

    def test_all_full_tiers_explicitly_select_every_lane(self):
        for tier in ("full", "release"):
            plan = v.select([], tier)
            delegated = ("android", "packages", "windows-package") if tier == "release" else ()
            self.assertTrue(all(plan[lane] for lane in v.LANES if lane not in delegated))
            self.assertFalse(plan["android_package"])
            for lane in delegated:
                self.assertFalse(plan[lane])
            self.assertEqual(plan["tier"], tier)
        with self.assertRaises(ValueError):
            v.select([], "typo")

    def test_platform_packaging_scripts_are_selected(self):
        for path in ("tools/ci/native-sources.py", "tools/ci/package-linux.sh", "tools/package-macos.sh"):
            self.assertTrue(v.select([path])["packages"], path)
        self.assertTrue(v.select(["tools/package-windows.ps1"])["windows-package"])
        self.assertTrue(v.select(["hosts/android/app/build.gradle.kts"])["android"])

    def test_nsh_packager_revision_selects_its_desktop_consumers(self):
        plan = v.select(["nsh.rev"])
        self.assertEqual([entry["platform"] for entry in plan["package_matrix"]["include"]], ["linux", "macos"])
        self.assertFalse(plan["windows-package"])
        self.assertTrue(plan["windows"])

    def test_mobile_packaging_scripts_do_not_select_desktop_installers(self):
        for path in ("tools/ci/package-android.sh", "tools/ci/package-ios.sh"):
            plan = v.select([path])
            self.assertFalse(plan["packages"], path)
            self.assertFalse(plan["windows-package"], path)

    def test_version_stamping_changes_exercise_all_package_consumers(self):
        plan = v.select(["tools/ci/version.py"])
        self.assertTrue(plan["windows-package"])
        self.assertTrue(plan["packages"])
        self.assertEqual([entry["platform"] for entry in plan["package_matrix"]["include"]], ["linux", "macos"])

    def test_windows_resource_changes_exercise_compilation_and_installer(self):
        for path in ("crates/iptv-app/windows.rc", "crates/iptv-app/icon.ico"):
            with self.subTest(path=path):
                plan = v.select([path])
                self.assertTrue(plan["windows"])
                self.assertTrue(plan["windows-package"])

    def test_installer_definition_and_compiler_setup_exercise_windows_packaging(self):
        for path in ("tools/ci/windows-installer.iss", "tools/ci/setup-inno.ps1"):
            with self.subTest(path=path):
                plan = v.select([path])
                self.assertTrue(plan["windows-package"])
                self.assertFalse(plan["packages"])
                self.assertFalse(plan["android_package"])
    def test_platform_specific_package_changes_do_not_build_the_other_installer(self):
        for path, platform in (("tools/ci/package-linux.sh", "linux"), ("tools/package-macos.sh", "macos")):
            plan = v.select(["Cargo.lock", path])
            self.assertEqual([entry["platform"] for entry in plan["package_matrix"]["include"]], [platform])
            self.assertFalse(plan["windows-package"], path)
        plan = v.select(["Cargo.lock", "tools/package-windows.ps1"])
        self.assertTrue(plan["windows-package"])
        self.assertFalse(plan["packages"])



class Aggregate(unittest.TestCase):
    def setUp(self):
        self.plan = v.select(["crates/iptv-core/src/guide.rs"])
        self.needs = self.successful_needs(self.plan)

    @staticmethod
    def successful_needs(plan):
        needs = {lane: {"result": "success" if plan[lane] else "skipped"} for lane in v.LANES}
        needs.update(plan={"result": "success"}, helpers={"result": "success"},
                     candidate={"result": "success" if plan["candidate_build"] else "skipped"})
        macos_host = plan["macos_host"]
        if macos_host != "skip":
            needs[macos_host].setdefault("outputs", {})["macos-host-verified"] = "true"
            if plan["macos_app"]:
                needs[macos_host]["outputs"][v.MACOS_APP_VERIFIED] = "true"
        for lane, evidence in v.HOST_VERIFICATIONS.items():
            if plan[f"{lane}_on_host"]:
                needs[lane]["result"] = "skipped"
                job = macos_host if lane == "ios" else "host"
                needs[job].setdefault("outputs", {})[evidence] = "true"
        return needs

    def test_shipping_candidate_builds_are_part_of_the_same_aggregate(self):
        self.plan = v.select([], 'release', candidate_build=True)
        self.needs = self.successful_needs(self.plan)
        self.assertEqual(v.gate(self.plan, self.needs), [])
        for result in ('failure', 'skipped', 'cancelled', None):
            self.needs['candidate']['result'] = result
            self.assertTrue(v.gate(self.plan, self.needs), result)
        for tier in ('pr', 'full'):
            with self.assertRaises(ValueError):
                v.select([], tier, candidate_build=True)

    def test_successful_selection_and_deliberate_skips_pass(self):
        self.assertEqual(v.gate(self.plan, self.needs), [])

    def test_a_draft_defers_heavy_lanes_and_never_passes_the_gate(self):
        # A shared CI input selects every lane, heavy ones included.
        ready = v.select([".github/actions/setup/action.yml"])
        draft = v.select([".github/actions/setup/action.yml"], draft=True)
        self.assertFalse(ready["draft"])
        self.assertEqual(ready["deferred"], [])
        self.assertEqual(draft["deferred"], list(v.DRAFT_DEFERRED))
        for lane in v.DRAFT_DEFERRED:
            self.assertTrue(ready[lane], lane)
            self.assertFalse(draft[lane], lane)
        self.assertEqual(draft["package_matrix"], {"include": []})
        # Fast lanes are unchanged, and macOS host checks move off the deferred packaging job.
        for lane in ("host", "windows", "android", "ios", "credentials", "stress", "fuzz"):
            self.assertEqual(draft[lane], ready[lane], lane)
        self.assertEqual(ready["macos_host"], "host")
        self.assertEqual(draft["macos_host"], "host")
        # Every selected lane passing still fails a draft, naming what it deferred, so a
        # draft's result can never satisfy required checks on the commit once it is ready.
        errors = v.gate(draft, self.successful_needs(draft))
        self.assertEqual(len(errors), 1)
        self.assertIn("draft pull request", errors[0])
        self.assertIn("packages, windows-package, coverage, smoke", errors[0])
        self.assertEqual(v.gate(ready, self.successful_needs(ready)), [])
        # A failing lane is still reported beside the draft notice.
        needs = self.successful_needs(draft)
        needs["host"]["result"] = "failure"
        self.assertIn("selected host: failure", v.gate(draft, needs))
        # A draft whose change selects no heavy lane still says it is a draft.
        docs = v.select(["crates/iptv-core/src/guide.rs"], draft=True)
        self.assertEqual(docs["deferred"], [x for x in v.DRAFT_DEFERRED if self.plan[x]])

    def test_draft_selection_is_validated(self):
        for tier in ("full", "release"):
            with self.assertRaises(ValueError):
                v.select([], tier, draft=True)
        with self.assertRaises(ValueError):
            v.select([], draft="true")
        for plan in ({**self.plan, "draft": "yes"}, {**self.plan, "deferred": ["host"]},
                     {**self.plan, "deferred": ["smoke"]}):
            self.assertIn("draft selection is missing or invalid", v.gate(plan, self.needs))
        self.assertEqual(v.gate({k: x for k, x in self.plan.items() if k not in ("draft", "deferred")}, self.needs), [])

    def test_ready_prs_reaching_macos_app_paths_run_the_macos_app_harness(self):
        # #466 merged a macOS-only failure: the PR's macOS job ran only the player tests.
        for path in ("crates/iptv-app/src/shell/desktop.rs", "crates/iptv-app/tests/app/desktop_workflows.rs",
                     "crates/iptv-player-mpv/src/lib.rs", "crates/iptv-cast/src/lib.rs",
                     "crates/iptv-runtime/src/lib.rs", "nsh.rev", "Cargo.lock", "vendor/nsh-tv/src/lib.rs",
                     ".github/workflows/ci.yml", ".github/workflows/validation.yml", "tools/ci/check-plan.py",
                     "tools/ci/validation-plan.py"):
            with self.subTest(path=path):
                ready = v.select([path])
                self.assertTrue(ready["macos_app"])
                self.assertIn(ready["macos_host"], ("host", "packages"))
                needs = self.successful_needs(ready)
                self.assertEqual(v.gate(ready, needs), [])
                needs[ready["macos_host"]]["outputs"].pop(v.MACOS_APP_VERIFIED)
                self.assertIn("selected macOS application harness did not report success", v.gate(ready, needs))
                draft = v.select([path], draft=True)
                self.assertFalse(draft["macos_app"])
                self.assertIn("macos_app", draft["deferred"])
                self.assertEqual(draft["macos_host"], "host")
        # Documentation, portable crates and other hosts keep today's macOS work.
        for path in ("docs/ci.md", "README.md", "crates/iptv-core/src/guide.rs", "hosts/android/build.gradle.kts",
                     "crates/iptv-presentation/src/lib.rs"):
            with self.subTest(path=path):
                self.assertFalse(v.select([path])["macos_app"])
        # Full tiers already run the whole macOS suite; the selection is a PR refinement.
        for tier, options in (("full", {}), ("release", {"candidate_build": True})):
            plan = v.select([], tier, **options)
            self.assertFalse(plan["macos_app"])
            self.assertEqual(v.gate(plan, self.successful_needs(plan)), [])
            self.assertIn("macOS application harness selection is missing or invalid",
                          v.gate({**plan, "macos_app": True}, self.successful_needs(plan)))
        self.assertIn("macOS application harness selection is missing or invalid",
                      v.gate({**self.plan, "macos_app": "true"}, self.needs))
        docs = v.select(["docs/ci.md"])
        self.assertIn("macOS application harness selection is missing or invalid",
                      v.gate({**docs, "macos_app": True}, self.successful_needs(docs)))

    def test_mac_and_ios_evidence_must_come_from_the_selected_runner(self):
        # The full tier collocates them on the package runner; a PR on the host runner.
        for plan, selected, other in ((v.select([], "full"), "packages", "host"),
                                      (v.select(["Cargo.lock", "tools/package-macos.sh"]), "host", "packages")):
            with self.subTest(tier=plan["tier"]):
                self.assertEqual(plan["macos_host"], selected)
                self.assertTrue(plan["ios_on_host"])
                needs = self.successful_needs(plan)
                self.assertEqual(v.gate(plan, needs), [])
                needs[other].setdefault("outputs", {}).update(needs[selected].pop("outputs"))
                self.assertIn("macOS host checks did not report success", v.gate(plan, needs))
                self.assertIn("selected ios: missing successful host verification", v.gate(plan, needs))

    def test_dependency_pr_requires_native_evidence_with_both_installers_skipped(self):
        plan = v.select(["Cargo.toml", "Cargo.lock"])
        needs = self.successful_needs(plan)
        self.assertEqual(needs["packages"]["result"], "skipped")
        self.assertEqual(needs["windows-package"]["result"], "skipped")
        self.assertEqual(v.gate(plan, needs), [])
        needs["host"]["outputs"].pop("macos-host-verified")
        self.assertIn("macOS host checks did not report success", v.gate(plan, needs))

    def test_host_and_standalone_routing(self):
        cases = (("credentials", "tools/ci/isolated-credentials.py", False),
                 ("credentials", "crates/iptv-store-sqlite/src/lib.rs", True),
                 ("ios", "tools/ci/check-ios.sh", False),
                 ("ios", "crates/iptv-core/src/guide.rs", True))
        for lane, path, on_host in cases:
            with self.subTest(lane=lane, path=path):
                plan = v.select([path])
                self.assertTrue(plan[lane])
                self.assertEqual(plan[f"{lane}_on_host"], on_host)
                needs = self.successful_needs(plan)
                self.assertEqual(v.gate(plan, needs), [])
                if on_host:
                    evidence = v.HOST_VERIFICATIONS[lane]
                    needs["host"]["outputs"].pop(evidence)
                    self.assertIn(f"selected {lane}: missing successful host verification", v.gate(plan, needs))
                    needs["host"]["outputs"][evidence] = "true"
                needs[lane]["result"] = "failure"
                self.assertTrue(v.gate(plan, needs))
                if not on_host:
                    plan[f"{lane}_on_host"] = True
                    self.assertIn(f"host routing is missing or invalid for {lane}", v.gate(plan, needs))

    def test_edits_to_standalone_workflows_exercise_their_own_setup_alongside_host_tests(self):
        for lane in ("credentials", "ios"):
            with self.subTest(lane=lane):
                paths = [f".github/workflows/{lane}.yml", "crates/iptv-core/src/guide.rs"]
                plan = v.select(paths)
                self.assertTrue(plan["host"])
                self.assertTrue(plan[lane])
                self.assertFalse(plan[f"{lane}_on_host"])
                needs = self.successful_needs(plan)
                self.assertEqual(v.gate(plan, needs), [])
                needs["host"].setdefault("outputs", {})[v.HOST_VERIFICATIONS[lane]] = "true"
                needs[lane]["result"] = "skipped"
                self.assertIn(f"selected {lane}: skipped", v.gate(plan, needs))
                self.assertEqual(
                    v.select(paths, "release", candidate_build=True),
                    v.select([], "release", candidate_build=True),
                )

    def test_android_compile_and_windows_failures_block_even_when_packages_skip(self):
        for lane in ("android", "windows"):
            self.needs[lane]["result"] = "failure"
            self.assertTrue(v.gate(self.plan, self.needs))
            self.needs[lane]["result"] = "success"

    def test_canceled_missing_or_unexpected_skipped_selected_job_fails(self):
        for result in ("cancelled", "failure", "skipped", None):
            self.needs["host"]["result"] = result
            self.assertTrue(v.gate(self.plan, self.needs))

    def test_missing_or_failed_classification_fails(self):
        for result in ("failure", "cancelled", "skipped", None):
            self.needs["plan"]["result"] = result
            self.assertTrue(v.gate(self.plan, self.needs))
        self.assertTrue(v.gate({}, self.needs))

    def test_missing_or_failed_helpers_fail(self):
        self.needs.pop("helpers")
        self.assertTrue(v.gate(self.plan, self.needs))

    def test_corrupted_plan_values_cannot_be_accepted_as_skips(self):
        for value in ("false", 0, None):
            self.plan["host"] = value
            self.assertTrue(v.gate(self.plan, self.needs))
        self.plan["host"] = True
        self.plan["fuzz"] = "[]"
        self.assertTrue(v.gate(self.plan, self.needs))

    def test_unexpected_failure_on_an_unselected_job_is_not_hidden(self):
        self.needs["coverage"]["result"] = "failure"
        self.assertTrue(v.gate(self.plan, self.needs))


if __name__ == "__main__":
    unittest.main()
