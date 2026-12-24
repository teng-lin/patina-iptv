"""Synthetic controls for the offline regression gates."""
from contextlib import redirect_stdout
import hashlib
import io
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import check

HEAD = "a" * 40
BUILD = {"revision": HEAD, "root": str(check.ROOT), "app": {"sha256": "b" * 64},
         "probe_sha256": "c" * 64, "bundle_sha256": "d" * 64}


def performance():
    row = dict(n=72, retained_slots=0, p50_ns=100, p95_ns=200, relative_p50=1, relative_p95=1,
               creates=0, mounts=0, prepares=1, layouts=1)
    return dict(schema="w71-v1", app_head=HEAD, probe_sha256=BUILD["probe_sha256"],
                bundle_sha256=BUILD["bundle_sha256"], plugins=check.pins(), rounds=3,
                cursor_ok=True, wheel_motion_ok=True, strict_page=True, guard_ms=600, tune_delta=0,
                metrics={name: {key: row.copy() for key in check.ACTIONS} for name in ("default", "cinema", "uhf")})


def journeys():
    designs = {name: {"sha256": digest} for name, digest in check.pins().items()}
    inputs = dict(testApp=BUILD["app"]["sha256"], bundle=BUILD["bundle_sha256"], designs=designs)
    results = {}
    for name in ("stock", "cinema", "uhf"):
        ranks = {str(i): {"verdict": "unproven"} for i in range(19)}
        record = dict(status="pass", layer="app", design=name, drew=["guide"])
        ranks["LIVE03"] = dict(verdict="partial", checks=[dict(status="pass", evidence=[record])])
        results[name] = ranks
    return dict(revision=HEAD, inputs=inputs, results=results)


class Gates(unittest.TestCase):
    def setUp(self):
        self.enterContext(redirect_stdout(io.StringIO()))

    def test_independent_percentiles_in_each_direction(self):
        for design in ("cinema", "uhf"):
            for action in check.ACTIONS:
                for key, baseline in (("p50", 100), ("p95", 200)):
                    with self.subTest(design=design, action=action, percentile=key):
                        data = performance()
                        row = data["metrics"][design][action]
                        row[key + "_ns"] = baseline * 1.2
                        row["relative_" + key] = 1.2
                        check.performance(data, BUILD)
                        row[key + "_ns"] += 1
                        with self.assertRaises(ValueError):
                            check.performance(data, BUILD)
                        row["relative_" + key] = row[key + "_ns"] / baseline
                        with self.assertRaises(ValueError):
                            check.performance(data, BUILD)

    def test_invalid_inputs(self):
        for key, value in dict(rounds=1, cursor_ok=1, wheel_motion_ok=False, strict_page=False, guard_ms=599, tune_delta=1,
                               app_head=HEAD + "-dirty", plugins={}, probe_sha256="e" * 64).items():
            with self.subTest(key=key), self.assertRaises(ValueError):
                check.performance({**performance(), key: value}, BUILD)
        for key, value in dict(p95_ns=float("nan"), p50_ns=0, n=0, mounts=-1, relative_p95=True).items():
            data = performance()
            data["metrics"]["uhf"]["up"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                check.performance(data, BUILD)
        data = performance()
        del data["metrics"]["cinema"]["wheel_down"]
        with self.assertRaises(ValueError):
            check.performance(data, BUILD)
        with self.assertRaises(ValueError):
            json.loads('{"revision":0,"revision":1}', object_pairs_hook=check.unique)

    def test_no_draw_and_inherited_do_not_count(self):
        check.journeys(journeys(), BUILD)
        for change in (dict(drew=[]), dict(design="stock"), dict(layer="host"), dict(status="fail")):
            data = journeys()
            data["results"]["uhf"]["LIVE03"]["checks"][0]["evidence"][0].update(change)
            with self.assertRaisesRegex(ValueError, "uhf missing"):
                check.journeys(data, BUILD)
        for key in ("bundle", "testApp"):
            data = journeys()
            data["inputs"][key] = "f" * 64
            with self.assertRaisesRegex(ValueError, "mismatch"):
                check.journeys(data, BUILD)

    def test_empty_suite_or_wrong_harness(self):
        directory = Path(self.enterContext(tempfile.TemporaryDirectory()))
        binary = directory / "fixture"
        binary.write_text('''#!/bin/sh
for suite in "$@"; do
    case "$suite" in *::) echo "test ${suite}fixture ... ok";; esac
done
echo "test result: ok. 1 passed; 0 failed; 0 ignored;"
''')
        binary.chmod(0o700)
        info = dict(path=str(binary), sha256=hashlib.sha256(binary.read_bytes()).hexdigest())
        build = dict(runtime=info, app=info)
        check.architecture(build)
        with patch.object(check, "run", return_value="test result: ok. 1 passed; 0 failed; 0 ignored;"):
            with self.assertRaisesRegex(ValueError, "missing shell_boundary"):
                check.architecture(build)
        with patch.object(check, "run", return_value="test shell_boundary::ok ... ok\ntest result: ok. 1 passed; 0 failed; 2 ignored;"):
            with self.assertRaisesRegex(ValueError, "runtime summary"):
                check.architecture(build)
        binary.write_text("unexpected replacement")
        with self.assertRaisesRegex(ValueError, "stale runtime"):
            check.architecture(build)

    def test_replay_requires_raw_results_and_stable_head(self):
        directory = Path(self.enterContext(tempfile.TemporaryDirectory()))
        args = SimpleNamespace(revision=HEAD, harnesses=directory / "build.json", architecture_only=False,
                               journeys=directory / "results.json", validator=directory / "validator.py",
                               performance=directory)
        args.harnesses.write_text(json.dumps(BUILD))
        args.journeys.write_text(json.dumps(journeys()))
        summary = directory / "result.json"
        summary.write_text(json.dumps(performance()))
        self.enterContext(patch.object(check, "local"))
        self.enterContext(patch.object(check, "architecture"))
        clean = self.enterContext(patch.object(check, "clean"))
        replay = self.enterContext(patch.object(check, "run", return_value=summary.read_text()))
        check.qualify(args)
        self.assertEqual(clean.call_count, 2)
        self.assertIn("--validate-results", replay.call_args_list[0].args)
        self.assertIn("--qualify", replay.call_args_list[1].args)
        replay.return_value = "{}"
        with self.assertRaisesRegex(ValueError, "raw logs"):
            check.qualify(args)
        replay.return_value = summary.read_text()
        clean.side_effect = [None, ValueError("changed during run")]
        with self.assertRaisesRegex(ValueError, "changed during run"):
            check.qualify(args)
        clean.side_effect = None
        args.harnesses.write_text(json.dumps({**BUILD, "root": "/other"}))
        with self.assertRaisesRegex(ValueError, "wrong harness checkout"):
            check.qualify(args)

    def test_dirty_tree_and_stale_revision(self):
        with patch.object(check, "run", side_effect=[HEAD, "?? extra"]):
            with self.assertRaisesRegex(ValueError, "dirty"):
                check.clean(HEAD)
        with patch.object(check, "run", return_value=HEAD):
            with self.assertRaisesRegex(ValueError, "HEAD"):
                check.clean(HEAD[:9])

    def test_malformed_evidence_and_replay_guards(self):
        # Unknown verdict, string drew substring, and non-hex digests are refused.
        data = journeys()
        data["results"]["cinema"]["0"]["verdict"] = "FAIL"
        with self.assertRaisesRegex(ValueError, "incomplete or failed"):
            check.journeys(data, BUILD)
        data = journeys()
        data["results"]["cinema"]["LIVE03"]["checks"][0]["evidence"][0]["drew"] = "no-guide"
        with self.assertRaisesRegex(ValueError, "cinema missing"):
            check.journeys(data, BUILD)
        bad_build = {**BUILD, "app": {"sha256": ""}, "bundle_sha256": ""}
        with self.assertRaisesRegex(ValueError, "mismatch"):
            check.journeys(journeys(), bad_build)

        # Float guard_ms, non-standard JSON constants, default-after-design zero, and reported > 1.2.
        with self.assertRaisesRegex(ValueError, "guard"):
            check.performance({**performance(), "guard_ms": 600.0}, BUILD)
        with self.assertRaisesRegex(ValueError, "non-standard JSON"):
            check.parse_json('{"x": Infinity}')
        perf = performance()
        perf["metrics"] = {"cinema": perf["metrics"]["cinema"], "uhf": perf["metrics"]["uhf"],
                           "default": perf["metrics"]["default"]}
        perf["metrics"]["default"]["down"]["p50_ns"] = 0
        with self.assertRaisesRegex(ValueError, "default down p50_ns"):
            check.performance(perf, BUILD)
        perf = performance()
        perf["metrics"]["cinema"]["down"]["p50_ns"] = 120
        perf["metrics"]["cinema"]["down"]["relative_p50"] = 1.2000000005
        with self.assertRaisesRegex(ValueError, "ratio"):
            check.performance(perf, BUILD)

        # Replay rejects bool/int type confusion, result.json mutation, and keeps validator stderr separate.
        directory = Path(self.enterContext(tempfile.TemporaryDirectory()))
        args = SimpleNamespace(revision=HEAD, harnesses=directory / "build.json", architecture_only=False,
                               journeys=directory / "results.json", validator=directory / "validator.py",
                               performance=directory)
        args.harnesses.write_text(json.dumps(BUILD))
        args.journeys.write_text(json.dumps(journeys()))
        perf = performance()
        summary = directory / "result.json"
        summary.write_text(json.dumps(perf))
        self.enterContext(patch.object(check, "local"))
        self.enterContext(patch.object(check, "architecture"))
        self.enterContext(patch.object(check, "clean"))
        recomputed = {**perf, "cursor_ok": 1, "tune_delta": False}
        with patch.object(check, "run", return_value=json.dumps(recomputed)):
            with self.assertRaisesRegex(ValueError, "raw logs"):
                check.qualify(args)

        summary.write_text(json.dumps({**perf, "tune_delta": 99}))
        def mutate_result(*cmd, **kwargs):
            if "--qualify" in cmd:
                summary.write_text(json.dumps(perf))
                return json.dumps(perf)
            return ""
        with patch.object(check, "run", side_effect=mutate_result):
            with self.assertRaisesRegex(ValueError, "changed during validation"):
                check.qualify(args)

        summary.write_text(json.dumps(perf))
        args.validator.write_text(
            "import json, sys\n"
            "print('warning on stderr', file=sys.stderr)\n"
            f"print({json.dumps(json.dumps(perf))})\n"
        )
        real_run = check.run
        with patch.object(check, "run", side_effect=lambda *cmd, **kw: "" if "--validate-results" in cmd else real_run(*cmd, **kw)):
            check.qualify(args)


if __name__ == "__main__":
    unittest.main()
