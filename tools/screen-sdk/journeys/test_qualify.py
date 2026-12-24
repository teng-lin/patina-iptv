#!/usr/bin/env python3
"""Check the rules that keep an unproven journey from being reported as proven."""
import copy
import json
import os
from pathlib import Path
import sys
import tempfile
import types
import unittest
import unittest.mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import qualify
from qualify import FAIL, INHERITED, PASS, UNPROVEN

OK = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out\n"
FAKE = '''#!/usr/bin/env python3
import os, subprocess, sys, time
names = ["m::good", "m::empty", "m::bad", "m::hang", "m::undrawn", "m::elsewhere"]
assert os.environ["HOME"].startswith(os.environ["TMPDIR"]) and os.environ["XDG_DATA_HOME"].startswith(os.environ["TMPDIR"])
assert not os.listdir(os.environ["HOME"]) and "SECRET_FROM_PARENT" not in os.environ
assert os.listdir("/sys/class/net") and {l.split(":")[0].strip() for l in open("/proc/net/dev") if ":" in l} == {"lo"}
if sys.argv[1] == "--list":
    print("\\n".join(n + ": test" for n in names)); sys.exit()
name = sys.argv[-1]
print("test", name, "...")
if name != "m::empty":
    open(os.path.join(os.environ["IPTV_RS_TEST_TIMINGS"], name.replace("::", "-") + ".txt"), "w").write("1")
if name == "m::hang":
    subprocess.Popen(["sleep", "60"]); time.sleep(60)
if name in ("m::good", "m::empty") and "PATINA_TEST_SPORTS_PLUGIN" in os.environ:
    print("patina-journey-drew guide")
if name == "m::elsewhere":
    print("patina-journey-drew movies")
if name == "m::bad":
    print("test result: FAILED. 0 passed; 1 failed; 0 ignored; "); sys.exit(101)
print("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; ")
'''
DEMO = {"env": {"PATINA_TEST_VIEW": "demo"}}
PLUGIN = 'const api = 5;\nconst views = { guide: (f) => null };\nconst mountedGuide = (read) => null;\nexport { api, mountedGuide, views };\n'


class Manifest(unittest.TestCase):
    def setUp(self):
        self.data = json.loads((qualify.HERE / "ranks.json").read_text(encoding="utf-8"))

    def refused(self, change):
        data = copy.deepcopy(self.data)
        change(data["ranks"])
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp, "ranks.json")
            path.write_text(json.dumps(data), encoding="utf-8")
            with self.assertRaises(qualify.Invalid):
                qualify.manifest(path)

    def test_shipped_manifest_names_existing_tests(self):
        ranks = qualify.manifest()
        self.assertEqual(len(ranks), 20)
        qualify.check_sources(ranks)

    def test_missing_last_rank_is_refused(self):
        self.refused(lambda ranks: ranks.pop())

    def test_a_written_status_is_refused(self):
        self.refused(lambda ranks: ranks[0].update(verdict="qualified"))
        self.refused(lambda ranks: ranks[0]["checks"][0].update(status="pass"))

    def test_a_claim_needs_evidence_or_a_gap(self):
        self.refused(lambda ranks: ranks[0]["checks"][0].update(evidence=[]))
        self.refused(lambda ranks: ranks[0]["checks"][0].update(gap="also a gap"))

    def test_order_duplicates_and_borrowed_journeys_are_refused(self):
        self.refused(lambda ranks: ranks.reverse())
        self.refused(lambda ranks: ranks[1].update(id=ranks[0]["id"]))
        self.refused(lambda ranks: ranks[0]["checks"][0].update(evidence=[{"host": "REC02.same-title-told-apart"}]))

    def test_an_unknown_app_test_is_refused(self):
        ranks = qualify.manifest()
        # The last one names a real test by its file instead of its module.
        for name in ("cold_start::no_such_test", "no_such_module::test",
                     "sports_cast_pins::a_sports_main_start_while_a_recording_holds_the_account_says_so"):
            ranks[0]["checks"][0]["evidence"] = [{"app": name}]
            with self.subTest(name), self.assertRaisesRegex(qualify.Invalid, name):
                qualify.check_sources(ranks)


class Judgement(unittest.TestCase):
    def test_lookahead_requires_the_design_playback_trial_in_every_repeat(self):
        ranks = {rank["id"]: rank for rank in qualify.manifest()}
        check = ranks["GUIDE02"]["checks"][-1]
        stock = "desktop_workflows::guide_lookahead_keeps_the_playing_stream"
        mixed = "desktop_workflows::mixed_guide_lookahead_keeps_the_playing_stream"
        good = {"status": PASS, "test": mixed, "reason": "", "drew": ["guide"]}
        for status, second in [(PASS, good), (UNPROVEN, {**good, "drew": ["movies"]}),
                               (FAIL, {**good, "status": FAIL, "reason": "retuned"})]:
            app = {("stock", stock): {**good, "test": stock}, ("demo", mixed): qualify.agree([good, second])}
            self.assertEqual(qualify.settle(check, "demo", {"guide"}, app, {})[0], status)
            self.assertEqual(qualify.settle(check, "stock", set(), app, {})[0], PASS)

    def test_stock_movie_details_and_resume_do_not_prove_a_replacement(self):
        film = next(rank for rank in qualify.manifest() if rank["id"] == "FILM02")
        name = "vod_library::desktop_clicks_through_continue_watching_and_recently_added"
        app = {("stock", name): {"status": PASS, "test": name, "reason": ""}}
        mixed = "vod_library::mixed_collection_pages_and_opens_movie_and_series_details"
        app["demo", mixed] = {"status": PASS, "test": mixed, "reason": "", "drew": ["shows"]}
        for check in film["checks"][1:]:
            self.assertEqual(qualify.settle(check, "stock", set(), app, {})[0], PASS)
            self.assertEqual(qualify.settle(check, "demo", {"movies"}, app, {})[0], UNPROVEN)

    def test_another_scenarios_success_log_cannot_prove_movie_opening(self):
        output = "test m::guide ... ok\n" + qualify.DREW + "movies\n" + OK
        for name, expected in [("m::guide", PASS), ("m::movie", UNPROVEN), ("m::guid", UNPROVEN)]:
            record = qualify.app_record("demo", name, "trial.log", 0, output, True, DEMO, 1)
            self.assertEqual(record["status"], expected)

    def test_a_pass_needs_a_started_scenario_and_a_drawn_design(self):
        self.assertEqual(qualify.judge(0, OK, True, None)[0], PASS)
        self.assertEqual(qualify.judge(0, OK, False, None)[0], UNPROVEN)
        self.assertEqual(qualify.judge(0, OK, True, DEMO)[0], UNPROVEN)
        self.assertEqual(qualify.judge(0, qualify.DREW + "guide\n" + OK, True, DEMO), (PASS, "", ["guide"]))
        self.assertEqual(qualify.judge(0, OK.replace("1 passed", "0 passed"), True, None)[0], FAIL)
        self.assertEqual(qualify.judge(101, "", True, None)[0], FAIL)
        self.assertEqual(qualify.judge(None, OK, True, None)[0], FAIL)

    def test_a_missing_hook_is_not_a_design_failure_and_real_failures_keep_their_cause(self):
        def judged(message, design=DEMO):
            return qualify.judge(101, f"thread 'x' panicked at a.rs:1:2:\n{message}\n", True, design)[:2]
        status, reason = judged("`id:app-ui >> id:demo-guide-open-rail` showing never happened in 5000 ms; the app clock is paused")
        self.assertEqual(status, UNPROVEN)
        self.assertIn("demo-guide-open-rail", reason)
        for message in ("`id:guide-groups >> text:News` showing never happened in 5000 ms", "assertion failed: one tune",
                        "`id:other-guide-0` showing never happened in 5000 ms"):
            self.assertEqual(judged(message), (FAIL, message))
        self.assertEqual(judged("`id:demo-guide-0` showing never happened in 5000 ms", None)[0], FAIL)

    def test_a_control_lost_after_navigation_is_a_failure(self):
        def judged(selector):
            output = f"{qualify.DREW}shows\nthread 'x' panicked at a.rs:1:2:\n`{selector}` showing never happened in 5000 ms\n"
            return qualify.judge(101, output, True, DEMO)[0]
        for selector in ("id:auxiliary-player-1 >> id:demo-shows-episode-0 >> text:/Generated Third/",
                         "id:demo-recordings >> label:/^Generated recording 01/", "id:app-ui >> id:demo-movies",
                         "id:demo-guide-0", "id:demo-recordings-return"):
            with self.subTest(selector):
                self.assertEqual(judged(selector), FAIL)
        for selector in ("id:app-ui >> id:demo-guide-open-rail", "id:app-ui >> id:demo-top-navigation >> label:Movies",
                         "id:app-ui >> id:demo-guide >> role:button[Movies]"):
            with self.subTest(selector):
                self.assertEqual(judged(selector), UNPROVEN)

    def test_source_and_package_must_offer_the_same_pages(self):
        ranks = qualify.manifest()
        app = {("demo" if own else "stock", test): {"layer": "app", "test": test, "status": PASS, "reason": "", "drew": ["guide"],
                                                  "offers": ["guide", "movies"] if own else None}
               for test, own in qualify.evidence(ranks, "app")}
        qualify.matrix(ranks, ["stock", "demo"], app, {"demo": ({"guide", "movies"}, {})})
        with self.assertRaisesRegex(qualify.Invalid, "the app loaded pages"):
            qualify.matrix(ranks, ["stock", "demo"], app, {"demo": ({"guide"}, {})})

    def test_a_repeat_can_only_lower_a_verdict(self):
        def run(status, *drew):
            return {"status": status, "reason": "why" if status != PASS else "", "drew": list(drew)}
        flaky = qualify.agree([run(PASS, "guide"), run(FAIL, "guide"), run(PASS)])
        self.assertEqual((flaky["status"], flaky["reason"], flaky["drew"]), (FAIL, "why (in 1 of 3 runs)", []))
        self.assertEqual(qualify.agree([run(PASS), run(UNPROVEN)])["status"], UNPROVEN)
        self.assertEqual(qualify.agree([run(FAIL), run(FAIL)])["reason"], "why")
        self.assertEqual(qualify.agree([run(PASS, "guide"), run(PASS, "guide")])["status"], PASS)

    def settle(self, surface, evidence, design="demo", offered=("guide",), app=None, host=None):
        return qualify.settle({"claim": "x", "surface": surface, "evidence": evidence}, design, set(offered), app or {}, host or {})[0]

    def test_each_design_is_settled_by_its_own_evidence(self):
        passed = {"layer": "app", "test": "m::good", "status": PASS, "reason": "", "drew": []}
        stock = {("stock", "m::good"): passed}
        plain, own = [{"app": "m::good"}], [{"app": "m::good", "design": True}]
        self.assertEqual(self.settle("guide", plain, "stock", (), stock), PASS)
        self.assertEqual(self.settle("guide", plain, app=stock), UNPROVEN)  # Patina's pass is not the design's.
        self.assertEqual(self.settle("movies", plain, app=stock), INHERITED)
        self.assertEqual(self.settle("native", plain, app=stock), INHERITED)
        self.assertEqual(self.settle("guide", own, app={("demo", "m::good"): {**passed, "drew": ["movies"]}}), UNPROVEN)
        self.assertEqual(self.settle("guide", own, app={("demo", "m::good"): {**passed, "drew": ["guide"]}}), PASS)
        self.assertEqual(self.settle("guide", [{"host": "X.y"}]), UNPROVEN)
        self.assertEqual(self.settle("guide", [{"host": "X.y"}], "stock"), UNPROVEN)

    def test_no_draw_does_not_hide_a_failure(self):
        own = {"layer": "app", "test": "first", "status": PASS, "reason": "", "drew": ["movies"]}
        failed = {**own, "test": "second", "status": FAIL, "reason": "panic"}
        app = {("demo", "first"): own, ("demo", "second"): failed}
        items = [{"app": name, "design": True} for name in ("first", "second")]
        self.assertEqual(self.settle("guide", items, app=app), FAIL)

    def test_offered_pages_include_later_runs(self):
        run = {"status": PASS, "reason": "", "offers": ["guide"]}
        both = qualify.agree([run, {**run, "offers": ["movies"]}])
        self.assertEqual(both["offers"], ["guide", "movies"])

    def test_stock_movies_tests_cannot_count_as_inherited_on_replaced_pages(self):
        checks = [check for rank in qualify.manifest() for check in rank["checks"]
                  if any(item.get("app", "").startswith("vod_journeys::") for item in check["evidence"])]
        self.assertEqual({check["surface"] for check in checks}, {"movies"})

    def test_synthetic_results_reject_duplicates_and_unexplained_exit(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / "demo.host.log").write_text(qualify.OFFERS + "guide\n", encoding="utf-8")
            xml = folder / "demo.xml"
            case = '<testcase name="one"/>'
            xml.write_text(f"<testsuite>{case}</testsuite>", encoding="utf-8")
            self.assertEqual(qualify.synthetic(folder, "demo", 0, 1)[1]["one"]["status"], PASS)
            for code in (None, 1):
                with self.assertRaises(qualify.Invalid):
                    qualify.synthetic(folder, "demo", code, 1)
            xml.write_text(f"<testsuite>{case}{case}</testsuite>", encoding="utf-8")
            with self.assertRaises(qualify.Invalid):
                qualify.synthetic(folder, "demo", 0, 1)
            xml.write_text('<testsuite><testcase name="one"><failure/></testcase></testsuite>', encoding="utf-8")
            self.assertEqual(qualify.synthetic(folder, "demo", 1, 1)[1]["one"]["status"], FAIL)

    def test_verdicts(self):
        app, host = [{"layer": "app"}], [{"layer": "host"}]
        cases = {
            "failed": [(PASS, "", app), (FAIL, "", app)], "partial": [(PASS, "", app), (UNPROVEN, "", [])],
            "unproven": [(UNPROVEN, "", [])], "inherited": [(INHERITED, "", app)],
            "qualified": [(PASS, "", app), (PASS, "", host), (INHERITED, "", app)],
        }
        for expected, settled in cases.items():
            self.assertEqual(qualify.verdict(settled), expected)
        self.assertEqual(qualify.verdict([(PASS, "", host)]), "partial")  # Snapshots alone never qualify.
        self.assertEqual(qualify.verdict([(PASS, "", host), (INHERITED, "", app)]), "partial")


class Running(unittest.TestCase):
    def test_runs_are_recorded_as_they_happened(self):
        with tempfile.TemporaryDirectory() as temp:
            fake = Path(temp, "app")
            fake.write_text(FAKE, encoding="utf-8")
            fake.chmod(0o700)
            options = types.SimpleNamespace(test_app=fake, bundle=Path("b"), mpv_lib=Path("l"), timeout=2)
            session = qualify.Session(options, Path(temp))
            design = {"name": "demo", "plugin": PLUGIN}
            os.environ["SECRET_FROM_PARENT"] = "x"
            self.addCleanup(os.environ.pop, "SECRET_FROM_PARENT", None)
            expected = {"m::good": PASS, "m::empty": UNPROVEN, "m::bad": FAIL, "m::hang": FAIL,
                        "m::undrawn": UNPROVEN, "m::missing": UNPROVEN}
            for name, status in expected.items():
                self.assertEqual(session.app(name, design)["status"], status, name)
            self.assertEqual(session.app("m::good")["status"], PASS)
            self.assertEqual(session.app("m::elsewhere", design)["drew"], ["movies"])
            self.assertIn("FAILED", Path(temp, "demo.m.bad.1.log").read_text(encoding="utf-8"))

    def test_unrelated_timing_does_not_prove_start(self):
        with tempfile.TemporaryDirectory() as temp:
            fake = Path(temp, "app")
            fake.write_text(FAKE.replace('name.replace("::", "-")', '"unrelated"'), encoding="utf-8")
            fake.chmod(0o700)
            options = types.SimpleNamespace(test_app=fake, bundle=Path("b"), mpv_lib=Path("l"), timeout=2)
            session = qualify.Session(options, Path(temp))
            self.assertEqual(session.app("m::good")["status"], UNPROVEN)

    def test_replay_checks_every_rank_and_trial_without_executing_anything(self):
        ranks = qualify.manifest()
        gallery = json.loads((qualify.SDK / "dev/gallery.json").read_text(encoding="utf-8"))
        pins = {item["id"]: item["sha256"] for item in gallery["plugins"]}
        designs = {name: {"name": name, "sha256": pins["lab." + name], "env": {"PATINA_TEST_VIEW": name}}
                   for name in ("cinema", "uhf")}
        with tempfile.TemporaryDirectory() as temp:
            bundle = Path(temp, "bundle")
            bundle.write_text('import("Plugin.js")', encoding="utf-8")
            out = Path(temp, "out")
            options = types.SimpleNamespace(out=out, bundle=bundle, test_app=bundle, revision="fixture",
                                            jobs=2, repeat=2, design=list(designs))

            def trial(name, design, turn):
                label = design["name"] if design else "stock"
                log = qualify.log_name(label, name, turn)
                output = f"test {name} ... ok\n" + (qualify.DREW + "guide\n" if design and turn == 1 else "") + OK
                (out / log).write_text(output, encoding="utf-8")
                return qualify.app_record(label, name, log, 0, output, True, design, 1)

            with unittest.mock.patch.object(qualify, "load_design", designs.get), \
                    unittest.mock.patch.object(qualify, "Session") as session:
                session.return_value.app.side_effect = trial
                session.return_value.host.return_value = (None, {})
                results = qualify.qualify(options, ranks)
            path = out / "results.json"
            original = json.loads(path.read_text(encoding="utf-8"))
            with unittest.mock.patch.object(qualify, "execute") as execute:
                self.assertEqual(qualify.validate_results(path, "fixture", ranks), results)
                execute.assert_not_called()
            self.assertEqual(results["cinema"]["LIVE03"]["checks"][-1]["status"], UNPROVEN)
            self.assertEqual(results["uhf"]["HOME01"]["verdict"], "inherited")
            with self.assertRaises(qualify.Invalid):
                qualify.validate_results(path, "old", ranks)
            for mutate in (lambda d: d["results"]["stock"].pop("HOME01"),
                           lambda d: d["results"]["uhf"]["HOME01"].update(verdict="qualified"),
                           lambda d: d["inputs"]["designs"]["cinema"].update(sha256="0" * 64),
                           lambda d: d.update(repeat=1)):
                data = copy.deepcopy(original)
                mutate(data)
                path.write_text(json.dumps(data), encoding="utf-8")
                with self.assertRaises(qualify.Invalid):
                    qualify.validate_results(path, "fixture", ranks)
            path.write_text(json.dumps(original), encoding="utf-8")
            next(out.glob("*.log")).write_text("changed", encoding="utf-8")
            with self.assertRaisesRegex(qualify.Invalid, "changed log"):
                qualify.validate_results(path, "fixture", ranks)

    def test_nothing_starts_without_isolation(self):
        missing = unittest.mock.patch.object(qualify.subprocess, "run", side_effect=FileNotFoundError("unshare"))
        with missing, unittest.mock.patch.object(qualify, "execute") as execute, self.assertRaises(qualify.Invalid):
            qualify.Session(types.SimpleNamespace(test_app="app"), Path("."))
        execute.assert_not_called()

    def test_only_cargos_app_test_is_accepted(self):
        with tempfile.TemporaryDirectory() as temp:
            log, binary = Path(temp, "log"), Path(temp, "app-1")
            binary.touch()
            entry = {"executable": str(binary), "features": ["mixed-pilot"], "profile": {"test": True},
                     "target": {"name": "app", "kind": ["test"]}}
            log.write_text(json.dumps(entry) + "\n", encoding="utf-8")
            self.assertEqual(qualify.test_executable(log), binary)
            for change in ({"target": {"name": "iptv-app", "kind": ["bin"]}}, {"features": []}, {"executable": temp + "/gone"},
                           {"target": {"name": "app", "kind": ["bin"]}}):
                log.write_text(json.dumps({**entry, **change}) + "\n", encoding="utf-8")
                with self.assertRaises(qualify.Invalid):
                    qualify.test_executable(log)

    def test_mounted_library_draws_are_observed_under_their_surface_name(self):
        plugin = "const library = {movies: read => read()};\n" + PLUGIN.replace(
            "export { api,", "export { library as mountedViews, api,"
        )
        changed = qualify.instrument(plugin)
        self.assertEqual(qualify.launch_view.exports(changed)["mountedViews"], "__journeyLibrary")
        self.assertIn("Object.entries(library)", changed)
        self.assertIn("__journeyDraw(name, draw) : draw", changed)

    def test_instrumentation_keeps_every_other_export(self):
        changed = qualify.instrument(PLUGIN)
        self.assertTrue(changed.startswith(PLUGIN[:PLUGIN.index("export")]))
        self.assertEqual(set(qualify.launch_view.exports(changed)), {"api", "views", "mountedGuide"})
        with self.assertRaises(qualify.Invalid):
            qualify.instrument("export const api = 5;")

    def test_a_design_file_cannot_change_host_settings_or_skip_its_digest(self):
        with tempfile.TemporaryDirectory() as temp:
            plugin, path = Path(temp, "Plugin.js"), Path(temp, "design.json")
            plugin.write_text(PLUGIN, encoding="utf-8")
            _, digest = qualify.launch_view.pack(str(plugin), "demo.view", str(Path(temp, "view")))
            good = {"name": "demo", "package": "view", "sha256": digest, "env": {"PATINA_TEST_VIEW": "demo"}}
            path.write_text(json.dumps(good), encoding="utf-8")
            self.assertEqual(qualify.load_design(path)["plugin"], PLUGIN)
            for change in ({"env": {"HOME": "/"}}, {"env": {"PATINA_TEST_SPORTS_PLUGIN": "x"}}, {"name": "stock"},
                           {"sha256": "0" * 64}, {"status": "pass"}):
                path.write_text(json.dumps({**good, **change}), encoding="utf-8")
                with self.assertRaises((qualify.Invalid, qualify.launch_view.Refused)):
                    qualify.load_design(path)


if __name__ == "__main__":
    unittest.main()
