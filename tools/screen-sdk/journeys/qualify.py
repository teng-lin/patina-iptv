#!/usr/bin/env python3
"""Qualify Patina designs against the 20 priority journeys in ranks.json.

A verdict comes only from tests that ran in this session. A test counts when
its scenario process started (isolated tests also pass by returning early) and,
for a design, when the design drew the page in question. Everything else is
reported as unproven, with the reason.

  qualify.py --check
  qualify.py --build-log tests.jsonl --bundle bundle.js --mpv-lib DIR --revision REV
             [--design design.json ...] --out NEW_DIR
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET

HERE = Path(__file__).resolve().parent
SDK = HERE.parent
ROOT = SDK.parents[1]
sys.path.insert(0, str(SDK))
import launch_view  # noqa: E402

SURFACES = {"guide", "movies", "shows", "recordings", "native"}
DREW, OFFERS = "patina-journey-drew ", "patina-journey-views "
SUMMARY = re.compile(r"^test result: ok\. 1 passed; 0 failed; 0 ignored; ", re.M)
TEST_ENV = re.compile(r"PATINA_TEST_[A-Z_]+")
# The ways to reach other pages that README.md lists, after the design's prefix.
NAVIGATION = r"guide-open-rail(?![\w-])|top-navigation(?![\w-])|guide >> role:button\["
PASS, FAIL, UNPROVEN, INHERITED = "pass", "fail", "unproven", "inherited"


class Invalid(Exception):
    pass


def manifest(path=HERE / "ranks.json"):
    """Load the ranks, refusing anything that could stand in for a result."""
    data = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=launch_view.unique)
    ranks = data["ranks"]
    if [r["rank"] for r in ranks] != list(range(1, 21)) or len({r["id"] for r in ranks}) != len(ranks):
        raise Invalid("ranks must be unique and in order from 1 to 20")
    for rank in ranks:
        if rank.keys() != {"rank", "id", "category", "task", "verify", "walkthrough", "checks"} or not rank["checks"]:
            raise Invalid(f"{rank['id']}: unexpected or missing fields")
        for check in rank["checks"]:
            if not {"claim", "surface", "evidence"} <= check.keys() <= {"claim", "surface", "evidence", "gap"}:
                raise Invalid(f"{rank['id']}: a check has only claim, surface, evidence and gap")
            if check["surface"] not in SURFACES:
                raise Invalid(f"{rank['id']}: unknown surface {check['surface']}")
            if bool(check["evidence"]) == bool(check.get("gap")):
                raise Invalid(f"{rank['id']}: name evidence or a gap, not both or neither")
            for item in check["evidence"]:
                if item.keys() not in ({"app"}, {"app", "design"}, {"host"}) or item.get("design", True) is not True:
                    raise Invalid(f"{rank['id']}: evidence is an app test or a host journey")
                if "host" in item and not item["host"].startswith(rank["id"] + "."):
                    raise Invalid(f"{rank['id']}: {item['host']} belongs to another rank")
    return ranks


def evidence(ranks, kind):
    return sorted({(e[kind], bool(e.get("design"))) for r in ranks for c in r["checks"] for e in c["evidence"] if kind in e})


def check_sources(ranks, root=ROOT, host=HERE / "host"):
    """Every named test must exist, and every host journey must be used."""
    tests = root / "crates/iptv-app/tests/app"
    for name, _ in evidence(ranks, "app"):
        *modules, function = name.split("::")
        source = tests / "main.rs"
        for module in modules:  # Follow the declarations, because a file name is not always the module name.
            declared = re.search(r'(?:#\[path = "([^"]+)"\]\s*)?(?:#\[[^\n]*\]\s*)*(?:pub(?:\([^)]*\))? )?mod '
                                 + re.escape(module) + ";", source.read_text(encoding="utf-8"))
            source = tests / ((declared[1] or module + ".rs") if declared else "missing")
            if not source.is_file():
                raise Invalid(f"no test module for {name}")
        if not re.search(r"#\[test\]\s*(?:#\[[^\n]*\]\s*)*fn " + re.escape(function) + r"\(", source.read_text(encoding="utf-8")):
            raise Invalid(f"no app test named {name}")
    written = re.findall(r'^test\("([^"]+)"', (host / "App.test.tsx").read_text(encoding="utf-8"), re.M)
    named = [name for name, _ in evidence(ranks, "host")]
    if sorted(written) != named:
        raise Invalid(f"host journeys and ranks.json differ: {sorted(set(written) ^ set(named))}")


def load_design(path):
    """Read a design file and verify its package against the approved digest."""
    spec = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=launch_view.unique)
    if not {"name", "package", "sha256"} <= spec.keys() <= {"name", "package", "sha256", "source", "sdk", "env"}:
        raise Invalid(f"{path}: use name, package, sha256 and optional source, sdk, env")
    if not re.fullmatch(r"[a-z0-9-]+", spec["name"]) or spec["name"] == "stock":
        raise Invalid(f"{path}: choose a lowercase name other than stock")
    if any(not TEST_ENV.fullmatch(key) or key == "PATINA_TEST_SPORTS_PLUGIN" for key in spec.get("env", {})):
        raise Invalid(f"{path}: env takes PATINA_TEST_ switches only")
    base = path.resolve().parent
    for key in ("package", "source", "sdk"):
        if key in spec:
            spec[key] = base / Path(spec[key]).expanduser()
    _, plugin = launch_view.load(spec["package"], spec["sha256"])
    if json.loads((spec["package"] / "manifest.json").read_text(encoding="utf-8"))["api"] != 5:
        raise Invalid(f"{path}: journeys need an API 5 design")
    spec["plugin"] = plugin.decode()
    return spec


def instrument(source):
    """Return the module with its views reporting what they drew. Nothing else changes."""
    tail = re.search(r"export\s*\{([^{}]*)\};?\s*$", source)
    names = launch_view.exports(source)
    if not tail or "views" not in names:
        raise Invalid("Plugin.js must end with one export list that includes views")
    kept = [part.strip() for part in tail[1].split(",") if part.strip()
            and (part.split(" as ")[-1]).strip() not in ("views", "mountedGuide", "mountedViews")]
    lines = [
        "const __journeyDraw = (name, draw) => (...args) => { const drawn = draw(...args);"
        f' if (drawn != null) console.log("{DREW}" + name); return drawn; }};',
        f'console.log("{OFFERS}" + Object.keys({names["views"]}).sort().join(","));',
        "const __journeyViews = { ...Object.fromEntries(Object.entries(" + names["views"]
        + ").map(([name, draw]) => [name, __journeyDraw(name, draw)])) };",
    ]
    kept.append("__journeyViews as views")
    if "mountedViews" in names:
        lines.append(
            "const __journeyLibrary = Object.fromEntries(Object.entries(" + names["mountedViews"]
            + ").map(([name, draw]) => [name, typeof draw === 'function' ? __journeyDraw(name, draw) : draw]));"
        )
        kept.append("__journeyLibrary as mountedViews")
    if "mountedGuide" in names:
        lines.append(f'const __journeyMounted = __journeyDraw("guide", {names["mountedGuide"]});')
        kept.append("__journeyMounted as mountedGuide")
    return source[:tail.start()] + "\n".join(lines) + "\nexport { " + ", ".join(kept) + " };\n"


def agree(runs):
    """Settle repeated runs of one test. The worst outcome stands, so a repeat can only lower a verdict."""
    worst = next(run for status in (FAIL, UNPROVEN, PASS) for run in runs if run["status"] == status)
    same = sum(run["status"] == worst["status"] for run in runs)
    note = f" (in {same} of {len(runs)} runs)" if same < len(runs) else ""
    drew = sorted(set.intersection(*(set(run.get("drew", [])) for run in runs)))
    seen = [run["offers"] for run in runs if run.get("offers") is not None]
    return {**worst, "offers": sorted(set().union(*seen)) if seen else None, "reason": worst["reason"] + note, "drew": drew,
            "runs": [{key: run.get(key) for key in ("status", "seconds", "log")} for run in runs]}


def isolation():
    """A prefix without network, except loopback for synthetic servers. Never run without it."""
    prefix = ["unshare", "-Urn", "sh", "-c", 'ip link set lo up && exec "$@"', "journey"]
    try:
        ready = subprocess.run([*prefix, "true"], env={"PATH": "/usr/bin:/bin:/usr/sbin:/sbin"},
                               capture_output=True, timeout=20).returncode == 0
    except OSError:
        ready = False
    if not ready:
        raise Invalid("nothing ran: this needs Linux user and network namespaces (unshare -Urn)")
    return prefix


def private(folder):
    """A complete environment whose home and XDG folders are new and synthetic."""
    env = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "LANG": "C.UTF-8", "TMPDIR": str(folder)}
    for key, name in {"HOME": "home", "XDG_RUNTIME_DIR": "run", "XDG_CONFIG_HOME": "config", "XDG_DATA_HOME": "data",
                      "XDG_STATE_HOME": "state", "XDG_CACHE_HOME": "cache"}.items():
        path = Path(folder, name)
        path.mkdir(mode=0o700)
        env[key] = str(path)
    return env


def test_executable(log):
    """Take the app test from Cargo's own build record, so an app binary is never started."""
    found = None
    for line in log.read_text(encoding="utf-8").splitlines():
        entry = json.loads(line) if line.startswith("{") else {}
        target = entry.get("target", {})
        if entry.get("executable") and target.get("name") == "app" and target.get("kind") == ["test"]:
            if not entry["profile"]["test"] or "mixed-pilot" not in entry["features"]:
                raise Invalid("the app test in this build log lacks the mixed-pilot feature")
            found = Path(entry["executable"])
    if not found or not found.is_file():
        raise Invalid("the build log names no app test executable that still exists")
    return found


def execute(command, env, cwd, timeout):
    """Run once, never retry, and stop the whole process group at the limit."""
    began = time.monotonic()
    child = subprocess.Popen(command, env=env, cwd=cwd, text=True, errors="replace", start_new_session=True,
                             stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    try:
        output, _ = child.communicate(timeout=timeout)
        code = child.returncode
    except subprocess.TimeoutExpired:
        os.killpg(child.pid, signal.SIGKILL)
        output, _ = child.communicate()
        code = None
    return code, output, round(time.monotonic() - began, 2)


def cause(output):
    """The first panic message, which names what a test was waiting for."""
    found = re.search(r"panicked at [^\n]*\n([^\n]+)", output)
    return found[1].split("; the app clock")[0][:200] if found else "no panic message, see the log"


def judge(code, output, started, design):
    """Classify one app test run."""
    drew = sorted(set(re.findall(re.escape(DREW) + r"(\w+)", output)))
    if code is None:
        return FAIL, "timed out", drew
    if code or not SUMMARY.search(output):
        # Without a supported way to reach other pages the journey was never tried, so
        # it is neither a pass nor a failure. Any other missing control is a failure:
        # the design may have lost it halfway through the journey.
        prefix = ((design or {}).get("env") or {}).get("PATINA_TEST_VIEW")
        waited = re.match(r"`([^`]*)` showing never happened", cause(output))
        if waited and prefix and re.search(rf"id:{re.escape(prefix)}-(?:{NAVIGATION})", waited[1]):
            return UNPROVEN, f"the test could not find {waited[1]}", drew
        return FAIL, cause(output), drew
    if not started:
        return UNPROVEN, "passed without starting its scenario", drew
    if design and not drew:
        return UNPROVEN, "passed, but the design drew nothing", drew
    return PASS, "", drew


def offers(output):
    """The pages a design exports, as it reported while loading. None if it never loaded."""
    found = re.search(re.escape(OFFERS) + r"([\w,]*)", output)
    return sorted(filter(None, found[1].split(","))) if found else None


def log_name(label, name, turn):
    return f"{label}.{name.replace('::', '.')}.{turn}.log"


def app_record(label, name, log, code, output, started, design, seconds):
    status, reason, drew = judge(code, output, started, design)
    # A single passing summary and a surface draw can belong to a different scenario.
    if status == PASS and not re.search(rf"^test {re.escape(name)} \.\.\.", output, re.M):
        status, reason = UNPROVEN, "the log does not name the requested app test"
    return {"layer": "app", "design": label, "test": name, "status": status, "reason": reason, "drew": drew,
            "offers": offers(output), "seconds": seconds, "log": log, "started": started, "code": code}


class Session:
    def __init__(self, options, out):
        self.options, self.out, self.prefix = options, out, isolation()
        with tempfile.TemporaryDirectory(prefix="patina-journey-") as temp:
            code, listing, _ = execute([*self.prefix, str(options.test_app), "--list"], self.environment(temp), temp, 60)
        self.tests = {line.removesuffix(": test") for line in listing.splitlines() if line.endswith(": test")}
        if code or not self.tests:
            raise Invalid("the test executable did not list its tests")

    def environment(self, folder, design=None, plugin=None):
        env = {**private(folder), "GSETTINGS_BACKEND": "memory", "LD_LIBRARY_PATH": str(self.options.mpv_lib),
               "PATINA_LAB_SLOTS": "1", "PATINA_MIXED_BUNDLE": str(self.options.bundle)}
        if design:
            env.update(design.get("env", {}), PATINA_TEST_SPORTS_PLUGIN=str(plugin))
        return env

    def app(self, name, design=None, turn=1):
        label = design["name"] if design else "stock"
        record = {"layer": "app", "design": label, "test": name}
        if name not in self.tests:
            return {**record, "status": UNPROVEN, "reason": "not in this test executable"}
        with tempfile.TemporaryDirectory(prefix="patina-journey-") as temp:
            timings, plugin = Path(temp, "timings"), Path(temp, "Plugin.js")
            timings.mkdir()
            if design:
                plugin.write_text(instrument(design["plugin"]), encoding="utf-8")
            env = dict(self.environment(temp, design, plugin), IPTV_RS_TEST_TIMINGS=str(timings))
            code, output, seconds = execute(
                [*self.prefix, str(self.options.test_app), "--exact", "--nocapture", "--test-threads=1", name],
                env, temp, self.options.timeout)
            marker = timings / (name.replace("::", "-") + ".txt")
            started = marker.is_file() and marker.read_text(encoding="utf-8").strip().isdecimal()
        log = log_name(label, name, turn)
        (self.out / log).write_text(output, encoding="utf-8")
        return app_record(label, name, log, code, output, started, design, seconds)

    def host(self, design):
        """Run the synthetic journeys. Return the views on offer and a record for each journey."""
        if "source" not in design:
            return None, {}
        cli = os.environ.get("NSH_CLI")
        if not cli:
            raise Invalid("set NSH_CLI to the pinned nsh executable for host journeys")
        with tempfile.TemporaryDirectory(prefix="patina-journey-") as temp:
            stage = Path(temp, "stage")
            shutil.copytree(HERE / "host", stage)
            shutil.copyfile(design["source"], stage / "Plugin.tsx")
            for types in [*(ROOT / "mixed").glob("*SDK.ts"), ROOT / "mixed/ProviderQueue.ts"]:
                shutil.copyfile(types, stage / types.name)
            project = {"name": "Journeys", "id": "local.journeys"}
            if "sdk" in design:
                shutil.copytree(design["sdk"], stage / "patina-sdk")
                project["dependencies"] = {"patina-sdk": {"path": "./patina-sdk"}}
            (stage / "nsh.json").write_text(json.dumps(project), encoding="utf-8")
            (stage / "tsconfig.json").write_text('{"extends":"./.nsh/tsconfig.json","include":["*.ts","*.tsx"]}', encoding="utf-8")
            env = private(temp)
            env.update({key: os.environ[key] for key in ("NSH_RUNTIME", "NSH_TSC") if key in os.environ})
            code, output, seconds = execute(
                [*self.prefix, cli, "test", "-v", "App.test.tsx", "--junit", str(stage / "junit.xml")],
                env, stage, self.options.timeout)
            name = design["name"]
            (self.out / f"{name}.host.log").write_text(output, encoding="utf-8")
            if not (stage / "junit.xml").is_file():
                raise Invalid(f"{name}: no synthetic results (exit {code}). See {name}.host.log")
            shutil.copyfile(stage / "junit.xml", self.out / f"{name}.xml")
        return synthetic(self.out, name, code, seconds)


def synthetic(folder, design, code, seconds):
    log = f"{design}.host.log"
    offered = offers((folder / log).read_text(encoding="utf-8"))
    if offered is None or code is None:
        raise Invalid(f"{design}: synthetic journeys did not finish. See {log}")
    records = {}
    for case in ET.parse(folder / f"{design}.xml").iter("testcase"):
        broken = [child for child in case if child.tag in ("failure", "error", "skipped")]
        name = case.get("name", "").split(" › ")[-1]
        if not name or name in records:
            raise Invalid(f"{design}: missing or duplicate synthetic test name")
        reason = ""
        if broken:
            reason = (broken[0].get("message") or broken[0].text or "").strip() or broken[0].tag
        records[name] = {
            "layer": "host", "design": design, "test": name, "seconds": seconds, "log": log, "code": code,
            "status": FAIL if broken else PASS, "reason": reason.splitlines()[0][:200] if reason else "",
        }
    if not records or (code and all(r["status"] == PASS for r in records.values())):
        raise Invalid(f"{design}: inconsistent synthetic results (exit {code}). See {log}")
    return set(offered), records


def settle(check, design, offered, app, host):
    """Settle one claim for one design. Return status, reason and the records used."""
    if check.get("gap"):
        return UNPROVEN, check["gap"], []
    stock = [app["stock", e["app"]] for e in check["evidence"] if "app" in e and not e.get("design")]
    if design == "stock":
        return combine(stock, "no test covers Patina's own page yet")
    if check["surface"] not in offered:
        status, reason, used = combine(stock, "the design leaves this page to Patina, which has no evidence here")
        return (INHERITED, "Patina's own page", used) if status == PASS else (status, reason, used)
    own = [app[design, e["app"]] for e in check["evidence"] if e.get("design")]
    for index, record in enumerate(own):
        if record["status"] == PASS and check["surface"] not in record["drew"]:
            own[index] = {**record, "status": UNPROVEN,
                          "reason": f"the design's {check['surface']} page was not drawn in every run"}
    for item in check["evidence"]:
        if "host" in item:
            own.append(host.get(item["host"]) or {"layer": "host", "design": design, "test": item["host"],
                                                  "status": UNPROVEN, "reason": "no source for host journeys"})
    return combine(own, "no test draws the design here")


def combine(records, missing):
    for wanted in (FAIL, UNPROVEN):
        for record in records:
            if record["status"] == wanted:
                return wanted, f"{record['test']}: {record['reason']}", records
    return (PASS, "", records) if records else (UNPROVEN, missing, [])


def verdict(settled):
    """Name a rank's outcome. Synthetic snapshots alone never qualify a design."""
    states = [status for status, _, _ in settled]
    if FAIL in states:
        return "failed"
    if not {PASS, INHERITED} & set(states):
        return "unproven"
    if UNPROVEN in states:
        return "partial"
    if PASS not in states:
        return "inherited"
    return "qualified" if any(r["layer"] == "app" for s, _, used in settled if s == PASS for r in used) else "partial"


def table(ranks, designs, results):
    lines = ["# Journey qualification", "", "Only tests run in this session count. *Inherited* means the design leaves the page to"
             " Patina and Patina's own test passed without the design loaded. Walkthrough results are history.", "",
             "| Rank | Journey | " + " | ".join(designs) + " | Walkthrough (stock, cinema, uhf) |",
             "| --- | --- |" + " --- |" * (len(designs) + 1)]
    for rank in ranks:
        history = ", ".join(rank["walkthrough"][k] for k in ("stock", "cinema", "uhf"))
        lines.append(f"| {rank['rank']} | {rank['id']} {rank['task']} | "
                     + " | ".join(results[d][rank["id"]]["verdict"] for d in designs) + f" | {history} |")
    for design in designs:
        lines += ["", f"## {design}", ""]
        for rank in ranks:
            for check in results[design][rank["id"]]["checks"]:
                reason = f" ({check['reason']})" if check["reason"] else ""
                lines.append(f"- {rank['rank']} {rank['id']} **{check['status']}** {check['claim']}{reason}")
    return "\n".join(lines) + "\n"


def digest(path):
    with open(path, "rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def matrix(ranks, names, app, hosts):
    results = {}
    for name in names:
        offered, host = hosts.get(name, (set(), {}))
        seen = [r["offers"] for (design, _), r in app.items() if design == name and r.get("offers") is not None]
        loaded = set().union(*seen) if seen else None
        if offered is None:  # No source. If the app never loaded the design either, assume it replaces every page.
            offered = SURFACES - {"native"} if loaded is None else loaded
        elif loaded is not None and loaded != offered:
            raise Invalid(f"{name}: the app loaded pages {sorted(loaded)}, not {sorted(offered)}")
        results[name] = {}
        for rank in ranks:
            settled = [settle(check, name, offered, app, host) for check in rank["checks"]]
            results[name][rank["id"]] = {"verdict": verdict(settled), "checks": [
                {"claim": check["claim"], "surface": check["surface"], "status": status, "reason": reason, "evidence": used}
                for check, (status, reason, used) in zip(rank["checks"], settled)]}
    return results


def qualify(options, ranks):
    designs = [load_design(path) for path in options.design]
    names = ["stock", *(d["name"] for d in designs)]
    if len(set(names)) != len(names):
        raise Invalid("design names must differ")
    if 'import("Plugin.js"' not in options.bundle.read_text(encoding="utf-8"):
        raise Invalid("the bundle cannot load a design. Build it with mixed/run.sh --split-desktop")
    options.out.mkdir()
    inputs = {"testApp": digest(options.test_app), "bundle": digest(options.bundle)}
    session = Session(options, options.out)
    jobs = [(name, None) for name, own in evidence(ranks, "app") if not own]
    jobs += [(name, design) for design in designs for name, own in evidence(ranks, "app") if own]
    with ThreadPoolExecutor(options.jobs) as pool:
        hosts = {d["name"]: pool.submit(session.host, d) for d in designs}
        turns = [(*job, turn) for turn in range(1, options.repeat + 1) for job in jobs]
        runs = {}
        for run in pool.map(lambda job: session.app(*job), turns):
            runs.setdefault((run["design"], run["test"]), []).append(run)
        app = {key: agree(found) for key, found in runs.items()}
        hosts = {name: future.result() for name, future in hosts.items()}
    if inputs != {"testApp": digest(options.test_app), "bundle": digest(options.bundle)}:
        raise Invalid("the test executable or bundle changed during the run, so its logs prove nothing")
    results = matrix(ranks, names, app, hosts)
    record = {
        "schema": 1, "revision": options.revision, "network": "loopback only", "repeat": options.repeat,
        "inputs": {**inputs, "designs": {d["name"]: {"sha256": d["sha256"], "env": d.get("env", {})} for d in designs}},
        "results": results,
        "trials": {run["log"]: {"sha256": digest(options.out / run["log"]),
                                **{key: run[key] for key in ("started", "code", "seconds")}}
                   for group in runs.values() for run in group if "log" in run},
    }
    for design in designs:
        name = design["name"]
        if "source" in design:
            sample = next(iter(hosts[name][1].values()))
            record["inputs"]["designs"][name]["synthetic"] = {
                "source": digest(design["source"]), "log": digest(options.out / f"{name}.host.log"),
                "junit": digest(options.out / f"{name}.xml"), "seconds": sample["seconds"], "code": sample["code"],
            }
    (options.out / "results.json").write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    (options.out / "report.md").write_text(table(ranks, names, results), encoding="utf-8")
    return results


def validate_results(path, revision, ranks):
    """Replay the stock, Cinema and UHF journey matrix without executing code."""
    data = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=launch_view.unique)
    if not revision or data["revision"] != revision or data["schema"] != 1 or data["network"] != "loopback only":
        raise Invalid("wrong revision, schema or isolation")
    count = data["repeat"]
    trials = data["trials"]
    inputs = data["inputs"]
    designs = inputs["designs"]
    if type(count) is not int or count < 1 or count > len(trials) or set(designs) != {"cinema", "uhf"}:
        raise Invalid("expected repeated trials for Cinema and UHF")
    if not all(re.fullmatch("[0-9a-f]{64}", inputs[key]) for key in ("bundle", "testApp")):
        raise Invalid("expected app and bundle digests")
    gallery = json.loads((SDK / "dev/gallery.json").read_text(encoding="utf-8"))
    pins = {item["id"]: item for item in gallery["plugins"]}
    hosts = {}
    for name, design in designs.items():
        pin = pins["lab." + name]
        if design["sha256"] != pin["sha256"] or design["env"].get("PATINA_TEST_VIEW") != name:
            raise Invalid(f"wrong package or view for {name}")
        hosts[name] = (set(pin["screens"]), {})
        if "synthetic" in design:
            meta = design["synthetic"]
            if (digest(path.parent / f"{name}.host.log") != meta["log"]
                    or digest(path.parent / f"{name}.xml") != meta["junit"]
                    or not re.fullmatch("[0-9a-f]{64}", meta["source"])):
                raise Invalid(f"{name}: changed synthetic evidence")
            pages, records = synthetic(path.parent, name, meta["code"], meta["seconds"])
            if pages != set(pin["screens"]) or set(records) != {test for test, _ in evidence(ranks, "host")}:
                raise Invalid(f"{name}: wrong synthetic pages or tests")
            hosts[name] = pages, records
    app = {}
    for test, own in evidence(ranks, "app"):
        for name in designs if own else ["stock"]:
            runs = []
            for turn in range(1, count + 1):
                log = log_name(name, test, turn)
                trial = trials.pop(log)
                output = (path.parent / log).read_bytes()
                if hashlib.sha256(output).hexdigest() != trial["sha256"] or type(trial["started"]) is not bool:
                    raise Invalid(f"invalid trial or changed log: {log}")
                output = output.decode("utf-8")
                runs.append(app_record(name, test, log, trial["code"], output, trial["started"],
                                       designs.get(name), trial["seconds"]))
            app[name, test] = agree(runs)
    results = matrix(ranks, ["stock", *designs], app, hosts)
    if trials or results != data["results"]:
        raise Invalid("unexpected trials or matrix differs from app logs and current ranks")
    return results


def main(arguments=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--validate-results", type=Path, help="replay stock, Cinema and UHF journey evidence")
    mode.add_argument("--check", action="store_true", help="validate ranks.json against the sources and stop")
    parser.add_argument("--build-log", type=Path, help="cargo JSON messages from building the app test with mixed-pilot")
    parser.add_argument("--bundle", type=Path, help="matching split-desktop bundle.js")
    parser.add_argument("--mpv-lib", type=Path, help="pinned mpv library folder")
    parser.add_argument("--revision", help="git revision both were built from, recorded as given")
    parser.add_argument("--design", type=Path, action="append", default=[], help="design file, repeatable")
    parser.add_argument("--out", type=Path, help="new evidence folder")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--repeat", type=int, default=3, help="runs of each app test, all of which must pass")
    parser.add_argument("--timeout", type=int, default=90, help="seconds for one test")
    options = parser.parse_args(arguments)
    try:
        ranks = manifest()
        if options.repeat < 1:
            parser.error("--repeat must be at least 1")
        if options.check:
            check_sources(ranks)
            print(f"{len(ranks)} ranks, {sum(len(r['checks']) for r in ranks)} checks")
            return 0
        if options.validate_results:
            results = validate_results(options.validate_results, options.revision, ranks)
        else:
            for name in ("build_log", "bundle", "mpv_lib", "revision", "out"):
                if not getattr(options, name):
                    parser.error("--" + name.replace("_", "-") + " is required")
            options.test_app = test_executable(options.build_log)
            for name in ("test_app", "bundle", "mpv_lib", "out"):
                setattr(options, name, getattr(options, name).resolve())
            results = qualify(options, ranks)
    except (Invalid, ET.ParseError, launch_view.Refused, OSError, ValueError, KeyError, TypeError, AttributeError, subprocess.SubprocessError) as error:
        print(f"refused: {error}", file=sys.stderr)
        return 2
    for name, found in results.items():
        tally = [r["verdict"] for r in found.values()]
        print(name, ", ".join(f"{tally.count(v)} {v}" for v in dict.fromkeys(tally)))
    return 1 if any(r["verdict"] == "failed" for found in results.values() for r in found.values()) else 0


if __name__ == "__main__":
    sys.exit(main())
