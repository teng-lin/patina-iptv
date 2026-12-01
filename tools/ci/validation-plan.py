#!/usr/bin/env python3
"""Select PR validation conservatively; full tiers validate the exact checked-out SHA.

The aggregate consumes this same plan and every reusable job's result. Missing,
failed, or canceled selected jobs fail closed; only deliberate skips are accepted.
"""
import argparse
import fnmatch
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import tomllib
from urllib.parse import quote

ROOT = Path(__file__).resolve().parents[2]
LANES = ("host", "windows", "android", "packages", "windows-package", "coverage", "fuzz", "smoke", "stress", "ios", "credentials")
HOST_VERIFICATIONS = {"credentials": "credentials-verified", "ios": "ios-verified"}
MACOS_APP_VERIFIED = "macos-app-verified"
BUILD = ("Cargo.toml", "Cargo.lock", "crates/**/Cargo.toml", "rust-toolchain.toml", "nsh.rev", ".cargo/**", "vendor/nsh-tv/**")
CI = (".github/workflows/**", ".github/actions/**", "tools/ci/validation-plan.py", "tools/ci/check-plan.py",
      "tools/ci/pins.py", "tools/ci/apt-install.sh", "tools/ci/linux-packages.txt", "tools/ci/locked-build-env.sh",
      "tools/ci/locked-cargo.py", "tools/check.sh",
      "tools/ci/build-inventory.py", "tools/ci/build-provenance.py", "tools/ci/release-plan.py", "tools/ci/signing-config.py",
      "tools/ci/signing-policy.json", "tools/ci/publish-release.py", "tools/ci/native-candidates.json", "tools/ci/native_candidates.py", "tools/ci/run-xvfb.py")
# Called leaf workflows have their own coverage. Other called/shared workflows
# exercise every lane; workflows outside the call graph receive helper checks.
LANE_WORKFLOWS = {
    ".github/workflows/ci.yml": "host",
    ".github/workflows/android-smoke.yml": "smoke",
    ".github/workflows/coverage.yml": "coverage",
    ".github/workflows/fuzz.yml": "fuzz",
    ".github/workflows/import-stress.yml": "stress",
    ".github/workflows/ios.yml": "ios",
    ".github/workflows/credentials.yml": "credentials",
    ".github/workflows/windows.yml": "windows",
    ".github/workflows/windows-package-check.yml": "windows-package",
    ".github/workflows/package-check.yml": "packages",
}
PYATV_NOTICE = "crates/iptv-cast/NOTICE-pyatv.md"
NOTICES = ("about.toml", "LICENSE", PYATV_NOTICE, "tools/ci/notices.hbs", "tools/ci/component-inventory.py",
           "tools/ci/crypto-native-notices.py", "tools/ci/check-notices.py", "tools/ci/notices.sh",
           "tools/ci/check-package-lock.py", "tools/ci/audit-runners.sh")
ANDROID_PACKAGE = (*NOTICES, *BUILD, "tools/ci/package.Cargo.lock", "hosts/android/**", "crates/iptv-app/build.rs", "crates/iptv-app/nsh.json",
                   "crates/iptv-app/icon.png", "crates/iptv-app/fonts/**", "about.toml", "LICENSE",
                   "tools/sync-host.sh", "tools/ci/android-ndk-env.sh", "tools/ci/check-android*",
                   "tools/ci/sign-android.sh", "tools/ci/prepare-android.sh", "tools/ci/package-android.sh",
                   "tools/ci/merge-android-native.py", "tools/ci/sbom.py",
                   "tools/mpv-runtime/**", "tools/mpv-runtime-unix/**", "crates/iptv-player-mpv/fixtures/**")
LINUX_PACKAGE = ("tools/ci/*linux*.sh", "tools/ci/*linux*.py", "tools/ci/Dockerfile.*-smoke", "hosts/linux/**",
                 "tools/ci/enable-deb-src.sh", "tools/ci/apt-mirrors.sh", "tools/ci/smoke-images.py")
MACOS_PACKAGE = ("tools/package-macos.sh", "tools/bundle-macos.py", "tools/ci/*macos*.sh", "tools/ci/*macos*.py", "hosts/macos/**")
# General Rust build inputs already select native compilation on PRs.
# Run desktop installers for inputs specific to their packaging or shipped resources.
PACKAGES = (*NOTICES, *LINUX_PACKAGE, *MACOS_PACKAGE, "nsh.rev", "crates/iptv-app/build.rs", "crates/iptv-app/nsh.json",
            "crates/iptv-app/icon.png", "crates/iptv-app/fonts/**",
            "tools/ci/native-sources.py", "tools/ci/smoke-desktop.py", "tools/ci/nsh-tool-key.py",
            "tools/ci/native_candidates.py", "tools/ci/setup-linux-packaging.sh",
            "tools/ci/unpack-signing-input.py", "tools/ci/version.py", "tools/mpv-runtime/**", "tools/mpv-runtime-unix/**")
WINDOWS_RESOURCES = ("crates/iptv-app/windows.rc", "crates/iptv-app/icon.ico")
WINDOWS_PACKAGE = (*NOTICES, *WINDOWS_RESOURCES, "crates/iptv-app/build.rs", "hosts/windows/**", "tools/package-windows.ps1", "tools/build-windows.ps1",
                    "tools/fetch-mpv-windows.ps1", "tools/ci/*windows*.ps1", "tools/ci/*windows*.py",
                    "tools/ci/windows-notices.py", "tools/ci/windows-installer.iss", "tools/ci/setup-inno.ps1",
                    "tools/ci/version.py", "tools/mpv-runtime/**", "crates/iptv-app/icon.png", "crates/iptv-app/fonts/**")
SMOKE = (*BUILD, "tools/ci/package.Cargo.lock", "hosts/android/**", "crates/iptv-app/**", "crates/iptv-runtime/**",
         "crates/iptv-presentation/**",
         "crates/iptv-player-mpv/**", "crates/iptv-cast/**", "crates/iptv-net/**", "crates/iptv-nav/**", "tools/sync-host.sh",
         "tools/ci/android/**", "tools/ci/android-smoke.sh", "tools/ci/disposable-avd.py", "tools/ci/*hls-fixtures.py",
         "tools/ci/android-ndk-env.sh", "tools/make-*fixtures*", "tools/mock-server.py", "tools/mpv-runtime/**")
# Include the parsers, schedules, and models exercised by the allocation fixtures.
STRESS_CRATES = ("iptv-store-sqlite", "iptv-sqlcipher-init", "iptv-import", "iptv-epg",
                 "iptv-providers", "iptv-guide", "iptv-core", "iptv-library", "iptv-settings")
STRESS = (*BUILD, *(f"crates/{crate}/**" for crate in STRESS_CRATES), "tools/ci/import-stress.sh")
COVERAGE = ("tools/ci/coverage.sh", "tools/ci/*coverage*.py")
HOST_INPUTS = ("docs/platform-support.md", "tools/ci/lint.sh", "tools/ci/check-line-length.sh")
OTHER_HOSTS = ("hosts/android/**", "hosts/ios/**", "hosts/linux/**", "hosts/windows/**",
               "hosts/tizen/**", "hosts/tizen-nsh/**", "tools/bootstrap.ps1")
HELPER_INPUTS = ("docs/development.md", "README.md")
IOS = (*BUILD, "crates/**/*.rs", "crates/iptv-app/nsh.json", "tools/fetch-mpvkit.sh", "tools/ci/check-ios.sh",
       "tools/check-ios-simulator-entitlements.sh", "tools/apple-airplay-probe/**",
       "crates/iptv-app/src/host/native/apple_airplay.m",
       "tools/mpv-runtime-ios/**", "hosts/ios/**")
CREDENTIALS = (*BUILD, "crates/iptv-app/src/host/native/credential_key*", "crates/iptv-app/src/host/native/credential_key/**",
               "crates/iptv-app/src/wiring/runtime_owner.rs",
               "crates/iptv-app/src/host/native.rs",
               "crates/iptv-app/src/host/native/casting.rs",
               "crates/iptv-app/src/host/native/casting/airplay.rs",
               "crates/iptv-store-sqlite/**", "crates/iptv-sqlcipher-init/**",
               "tools/ci/isolated-credentials.py")
# Inputs of the macOS-only application paths (menus, windows, AirPlay, the
# player and the NSH shell). A ready PR touching them runs the macOS app harness,
# not only master; Linux runs it for every Rust change already.
MACOS_APP = (*BUILD, "crates/iptv-app/**", "crates/iptv-player-mpv/**", "crates/iptv-cast/**", "crates/iptv-runtime/**")
DOCS = ("docs/**", ".gitignore", ".editorconfig")
SHIPPED_MARKDOWN = ("tools/mpv-runtime*/**", "crates/iptv-app/fonts/**", "vendor/**", PYATV_NOTICE, *HOST_INPUTS)
METADATA = (".github/ISSUE_TEMPLATE/**", ".github/pull_request_template.md", ".github/CODEOWNERS", ".github/dependabot.yml")


def matches(paths, patterns):
    return any(fnmatch.fnmatchcase(path, pattern) for path in paths for pattern in patterns)


def documentation(path):
    # Test the suffix explicitly: fnmatch's * also crosses directory boundaries.
    if matches([path], SHIPPED_MARKDOWN):
        return False
    return matches([path], DOCS) or path.lower().endswith(".md")


def validation_workflows(root=ROOT):
    """Follow local reusable calls without a YAML dependency in the plan job.

    Accept the repository's block-style job `uses` syntax, including quotes.
    If a local reference uses an unfamiliar form or a called file is missing,
    return unknown so workflow changes keep broad validation rather than skip it.
    """
    pending = [".github/workflows/validation.yml"]
    called = set()
    while pending:
        path = pending.pop()
        if path in called:
            continue
        called.add(path)
        try:
            text = (root / path).read_text()
        except (OSError, UnicodeError):
            return None
        seen_jobs = in_jobs = in_job = in_property = False
        for line in text.splitlines():
            stripped = line.lstrip()
            if not stripped or stripped.startswith("#"):
                continue
            indent = len(line) - len(stripped)
            if indent == 0:
                in_jobs = in_job = in_property = False
                if re.match(r"jobs\s*:", line):
                    if re.fullmatch(r"jobs:\s*(?:#.*)?", line) is None:
                        return None
                    seen_jobs = in_jobs = True
            elif in_jobs:
                # This deliberately supports one block style, rather than
                # guessing how YAML aliases, flow maps or shifted indentation
                # resolve. Unknown structure must preserve broad validation.
                if indent == 2:
                    if re.fullmatch(r"  [\w.-]+:\s*(?:#.*)?", line) is None:
                        return None
                    in_job, in_property = True, False
                elif indent < 4 or not in_job:
                    return None
                elif indent == 4:
                    if re.match(r"    [\w.-]+:(?:\s|$)", line) is None:
                        return None
                    in_property = True
                elif not in_property:
                    return None
            # Quoted/explicit keys can hide `uses`, including through YAML
            # escape sequences. The lightweight parser does not decode them.
            if re.match(r"\s*(?:- )?['\"].*['\"]\s*:|\s*\?(?:\s|$)|\s*<<\s*:", line):
                return None
            if re.search(r"\buses\s*:", line):
                # Escaped scalars, YAML aliases/tags, dynamic expressions, and
                # flow-style jobs cannot prove a local workflow is unrelated.
                if re.fullmatch(r"\s*(?:- )?uses: (?:['\"][\w./@-]+['\"]|[\w./@-]+)\s*(?:#.*)?", line) is None:
                    return None
            if ".github/workflows/" not in line:
                continue
            match = re.fullmatch(r"    uses: ['\"]?(\./\.github/workflows/[\w.-]+\.ya?ml)['\"]?\s*(?:#.*)?", line)
            if match is None:
                return None
            pending.append(match[1][2:])
        if not seen_jobs:
            return None
    return called


def fuzz_targets(paths, full=False, root=ROOT):
    names = sorted(target["name"] for target in tomllib.loads((root / "fuzz/Cargo.toml").read_text())["bin"])
    if full or matches(paths, (*BUILD, *CI, "fuzz/Cargo.toml", "fuzz/Cargo.lock", "tools/ci/fuzz*",
                              "tools/ci/run-fuzz.py", "tools/ci/locked-cargo.py",
                              "crates/iptv-core/**", "crates/iptv-settings/**")):
        return names
    selected = set()
    for path in paths:
        if path.startswith("fuzz/"):
            # Unknown/new shared fuzz inputs must not silently miss a target.
            target = next((name for name in names if f"/{name}/" in path or path.endswith(f"/{name}.rs")), None)
            selected.update([target] if target else names)
        elif path.startswith("crates/iptv-providers/"):
            if "/src/m3u" in path:
                selected.update(("m3u", "catchup", "gzip"))
            elif "/src/xtream" in path:
                selected.add("xtream")
            elif "/src/stalker" in path:
                selected.add("stalker")
            else:
                selected.update(names)
        elif path.startswith("crates/iptv-epg/"):
            selected.update(("xmltv", "gzip"))
        elif path.startswith("crates/iptv-import/"):
            selected.update(("backup_manifest", "gzip"))
        elif path.startswith("crates/iptv-net/"):
            selected.update(("dash", "hls"))
    if selected - set(names):
        raise ValueError("fuzz target dependency map is stale")
    return sorted(selected)


WORKFLOW = ".github/workflows/validation.yml"
# Lanes whose ready-PR run executes exactly the checks the release tier runs. A
# master push whose tree a passing ready PR run already tested can take these
# results from that run (VALIDATION_REUSE_PR_RESULTS). Every other lane always
# runs on master: the full macOS and Windows suites (PRs run their native tier),
# fuzz over every target, iOS, helpers, and the SHA-bound candidate packages and
# seal. Linux PRs skip only the allocation modules, which the stress lane runs.
REUSABLE = {
    "host-linux": "host / host-tests (ubuntu-24.04, *",
    "coverage": "coverage / *",
    "smoke": "smoke / *",
    "stress": "stress / *",
    "credentials": "credentials / *",
}
REUSE_REQUIRED_JOBS = {
    "host-linux": ("host / host-tests (ubuntu-24.04, core)", "host / host-tests (ubuntu-24.04, app)"),
    "coverage": ("coverage / coverage",),
    "smoke": ("smoke / build", "smoke / streams", "smoke / smoke (tablet, *", "smoke / smoke (tv, *"),
    "stress": ("stress / memory",),
    "credentials": ("credentials / isolated-broker",),
}
LINUX_CORE_JOB = "host / host-tests (ubuntu-24.04, core)"
CREDENTIALS_ON_HOST_STEP = "Verify production key creation and reopen with disposable credentials"
REUSE_FIELDS = {"run_id", "attempt", "head_sha", "tree", "lanes"}
RECENT_PR_RUNS = 50


# Heavy lanes a draft pull request defers until it is marked ready for review.
# `macos_app` is the macOS application harness inside the macOS host checks.
DRAFT_DEFERRED = ("packages", "windows-package", "coverage", "smoke", "macos_app")


def select(paths, tier="pr", root=ROOT, candidate_build=False, draft=False, reuse=None, incremental=None,
           draft_reuse=None):
    if tier not in ("pr", "full", "release"):
        raise ValueError(f"unknown validation tier: {tier}")
    if incremental is not None:
        if tier != "pr":
            raise ValueError("only pull request validation can plan from an earlier ready run")
        if sorted(set(incremental_record(incremental)["paths"])) != sorted(set(paths)):
            raise ValueError("an incremental plan must select from its recorded paths")
    if reuse is not None and (tier != "release" or candidate_build is not True):
        raise ValueError("only a master candidate can reuse pull request results")
    reused = reused_lanes(reuse) if reuse is not None else []
    if draft_reuse is not None and (tier != "pr" or draft is not False):
        raise ValueError("only a ready pull request run can reuse its draft run's results")
    draft_covered_lanes = draft_reuse_record(draft_reuse)["lanes"] if draft_reuse is not None else []
    if type(draft) is not bool or (draft and tier != "pr"):
        raise ValueError("only pull request validation can be a draft")
    if type(candidate_build) is not bool or (candidate_build and tier != "release"):
        raise ValueError("unsigned candidate builds require the release validation tier")
    full = tier != "pr"
    called = validation_workflows(root)
    unrelated = {path for path in paths if path.startswith(".github/workflows/")
                 and called is not None and path not in called}
    lane_workflows = set(LANE_WORKFLOWS) & called if called is not None else set()
    requested = {LANE_WORKFLOWS[path] for path in paths if path in lane_workflows}
    # Remove prose before lane patterns: hosts/** and crates/** also match README.md.
    inputs = [path for path in paths if path not in lane_workflows and path not in unrelated
              and not documentation(path)]
    ci = matches(inputs, CI)
    production = [path for path in inputs if not matches([path], ("crates/iptv-app/tests/**",))]
    rust = matches(inputs, (*BUILD, "crates/**/*.rs"))
    native_rust = matches(production, (*BUILD, "crates/**/*.rs"))
    # Unknown code/build inputs still receive host validation. A documentation
    # change alone never installs GTK, Rust targets, media runtimes, or Android.
    helper_paths = (*METADATA, "tools/ci/**", "tools/mpv-runtime*/**", "tools/*windows*.ps1", "tools/bootstrap.ps1",
                    "tools/sync-host.sh", "tools/package-*", "tools/bundle-*.py", "tools/mock-server.py", "tools/make-*fixtures*")
    host = (full or ci or "host" in requested or matches(inputs, HOST_INPUTS)
            or any(not documentation(path) and not matches([path], helper_paths) for path in inputs))
    common_package = full or ci or "packages" in requested or any(
        matches([path], PACKAGES) and not matches([path], (*LINUX_PACKAGE, *MACOS_PACKAGE)) for path in inputs)
    platforms = [entry for entry, selected in (
        ({"platform": "linux", "os": "ubuntu-24.04"}, common_package or matches(inputs, LINUX_PACKAGE)),
        ({"platform": "macos", "os": "macos-15"}, common_package or matches(inputs, MACOS_PACKAGE)),
    ) if selected]
    android_package_inputs = full or ci or matches(inputs, ANDROID_PACKAGE)
    result = {
        "tier": tier,
        "candidate_build": candidate_build,
        "ios": full or ci or "ios" in requested or matches(production, IOS),
        "credentials": full or ci or "credentials" in requested or matches(inputs, CREDENTIALS),
        "host": host,
        "helpers_full": full or matches(paths, (*HOST_INPUTS, *HELPER_INPUTS, *METADATA)) or any(not documentation(path) for path in paths),
        "actionlint": full or matches(paths, (".github/workflows/**", ".github/actions/**")),
        "windows": (full or ci or rust or "windows" in requested
                    or matches(inputs, (*WINDOWS_RESOURCES, "hosts/windows/**", "tools/*windows*.ps1", "tools/bootstrap.ps1"))),
        "android": full or ci or native_rust or android_package_inputs,
        "android_package": False,
        "packages": bool(platforms),
        "package_matrix": {"include": platforms},
        "windows-package": full or ci or "windows-package" in requested or matches(inputs, WINDOWS_PACKAGE),
        # Any Rust source change can move a crate below its coverage floor;
        # catch it before merge instead of on master's gate (#290).
        "coverage": full or ci or "coverage" in requested or matches(inputs, (*COVERAGE, "crates/**/*.rs")),
        "fuzz": fuzz_targets(inputs, full or ci or "fuzz" in requested, root),
        "smoke": full or ci or "smoke" in requested or matches(production, SMOKE),
        "stress": full or ci or "stress" in requested or matches(inputs, STRESS),
    }
    macos_host = host and (full or "host" in requested or any(
        not documentation(path) and not matches([path], OTHER_HOSTS) for path in inputs))
    # Full tiers already run every macOS harness in their full host suite.
    result["macos_app"] = tier == "pr" and macos_host and (ci or "host" in requested or matches(inputs, MACOS_APP))
    if tier == "release":
        # The release pipeline builds and validates the shipping packages once,
        # in clean jobs. Avoid constructing throwaway installers first.
        result["package_matrix"] = {"include": []}
        for lane in ("android", "android_package", "packages", "windows-package"):
            result[lane] = False
    # A draft gets fast feedback; its deferred lanes run once it is marked
    # ready. The gate fails a draft run, so its result never stands in for them.
    result["draft"] = draft
    result["deferred"] = [lane for lane in DRAFT_DEFERRED if result[lane]] if draft else []
    if draft:
        result["package_matrix"] = {"include": []}
        for lane in DRAFT_DEFERRED:
            result[lane] = False
    macos_package = any(entry["platform"] == "macos" for entry in result["package_matrix"]["include"])
    # The nightly full tier saves a macOS runner by running its host suite after
    # the package build. A PR waits for whatever ends last, and that serial job
    # did (#334), so a PR runs the two on parallel macOS runners.
    result["macos_host"] = ("packages" if macos_package and tier == "full" else "host") if macos_host else "skip"
    if incremental is not None:
        result["incremental"] = incremental
    if reuse is not None:
        # The macOS host suite still runs; Linux host parts are skipped by the host
        # workflow, and the standalone credentials job runs unless it was reused.
        result["reused"] = reuse
        for lane in reused:
            if lane in LANES:
                result[lane] = False
    if draft_covered_lanes:
        # Only lanes this plan still needs; the macOS application harness the draft
        # deferred runs inside the macOS host job, so that job runs again with it.
        applied = [lane for lane in draft_covered_lanes if (
            result["host"] if lane == "host-linux"
            else result["macos_host"] != "skip" and not result["macos_app"] if lane == "macos-host"
            else result[lane])]
        if applied:
            result["draft_reused"] = {**draft_reuse, "lanes": applied}
            reused = applied
            for lane in applied:
                if lane in LANES:
                    result[lane] = False
            if "macos-host" in applied:
                result["macos_host"] = "skip"
            if "host-linux" in applied and result["macos_host"] == "skip":
                result["host"] = False
    for lane in HOST_VERIFICATIONS:
        # A PR editing the standalone workflow must exercise that entry point.
        has_host = (result["macos_host"] != "skip" if lane == "ios"
                    else result["host"] and "host-linux" not in reused)
        result[f"{lane}_on_host"] = result[lane] and has_host and (tier != "pr" or lane not in requested)
    return result


def reused_lanes(reuse):
    """Validate the shape of a reuse record and return its lanes, in plan order."""
    lanes = reuse.get("lanes") if isinstance(reuse, dict) else None
    if (not isinstance(reuse, dict) or set(reuse) != REUSE_FIELDS
            or type(reuse["run_id"]) is not int or reuse["run_id"] < 1
            or type(reuse["attempt"]) is not int or reuse["attempt"] < 1
            or not all(isinstance(reuse[name], str) and re.fullmatch(r"[0-9a-f]{40}", reuse[name])
                       for name in ("head_sha", "tree"))
            or not isinstance(lanes, list) or not lanes or lanes != [lane for lane in REUSABLE if lane in lanes]):
        raise ValueError("invalid reused pull request evidence")
    return lanes


def covered(lane, jobs):
    """Whether these jobs of one run attempt executed and passed this lane."""
    matching = [job for job in jobs if fnmatch.fnmatchcase(job.get("name", ""), REUSABLE[lane])]
    if lane == "credentials" and not matching:
        # Collocated on the Linux core part when host checks also ran.
        core = [job for job in jobs if job.get("name") == LINUX_CORE_JOB]
        steps = [step.get("conclusion") for job in core for step in job.get("steps") or []
                 if step.get("name") == CREDENTIALS_ON_HOST_STEP]
        return len(core) == 1 and core[0].get("conclusion") == "success" and steps == ["success"]
    return (bool(matching) and all(job.get("conclusion") == "success" for job in matching)
            and all(any(fnmatch.fnmatchcase(job["name"], name) for job in matching)
                    for name in REUSE_REQUIRED_JOBS[lane]))


def api(path, paginate=False):
    command = ["gh", "api", *(["--paginate", "--slurp"] if paginate else []), path]
    return json.loads(subprocess.check_output(command, text=True, timeout=60))


def run_jobs(repository, run_id, attempt, client):
    pages = client(f"repos/{repository}/actions/runs/{int(run_id)}/attempts/{int(attempt)}/jobs?per_page=100",
                   paginate=True)
    jobs = [job for page in pages for job in page["jobs"]]
    if not jobs:
        raise ValueError(f"run {run_id} attempt {attempt} lists no jobs")
    return jobs


def reuse_record(run_id, attempt, repository, sha, client):
    """The lanes one PR run attempt proves for master commit `sha`, or None.

    The PR run tested its merge with the base of that time. When the pushed
    commit's parent is an ancestor of the PR head, every earlier master tip is
    too, so that merge's tree was the head's tree; the pushed tree must equal it.
    A passing aggregate also proves the run was not a draft: drafts fail it.
    """
    commit = client(f"repos/{repository}/git/commits/{sha}")
    tree, parents = commit["tree"]["sha"], [parent["sha"] for parent in commit["parents"]]
    run = client(f"repos/{repository}/actions/runs/{int(run_id)}/attempts/{int(attempt)}")
    head = run.get("head_commit") or {}
    if not (parents and run.get("id") == run_id and run.get("run_attempt") == attempt
            and run.get("event") == "pull_request" and run.get("path", "").partition("@")[0] == WORKFLOW
            and (run.get("repository") or {}).get("full_name") == repository
            and (run.get("head_repository") or {}).get("full_name") == repository
            and run.get("status") == "completed" and run.get("conclusion") == "success"
            and re.fullmatch(r"[0-9a-f]{40}", run.get("head_sha") or "")
            and head.get("id") == run["head_sha"] and head.get("tree_id") == tree):
        return None
    comparison = client(f"repos/{repository}/compare/{parents[0]}...{run['head_sha']}?per_page=1")
    if comparison.get("behind_by") != 0 or comparison.get("status") not in ("ahead", "identical"):
        return None
    jobs = run_jobs(repository, run_id, attempt, client)
    conclusions = {}
    for job in jobs:
        conclusions.setdefault(job.get("name"), []).append(job.get("conclusion"))
    if any(conclusions.get(name) != ["success"] for name in ("plan", "helpers", "validation")):
        return None
    lanes = [lane for lane in REUSABLE if covered(lane, jobs)]
    if not lanes:
        return None
    return {"run_id": run_id, "attempt": attempt, "head_sha": run["head_sha"], "tree": tree, "lanes": lanes}


def find_reuse(sha, repository, client=api):
    """The newest ready PR run attempt that passed on this commit's tree, or None."""
    tree = client(f"repos/{repository}/git/commits/{sha}")["tree"]["sha"]
    runs = client(f"repos/{repository}/actions/workflows/validation.yml/runs"
                  f"?event=pull_request&status=success&per_page={RECENT_PR_RUNS}")["workflow_runs"]
    runs = [run for run in runs if (run.get("head_commit") or {}).get("tree_id") == tree]
    for run in sorted(runs, key=lambda run: (run["created_at"], run["id"]), reverse=True):
        if record := reuse_record(run["id"], run["run_attempt"], repository, sha, client):
            return record
    return None


def verify_reuse(reuse, repository, sha, client=api):
    """Re-qualify a recorded reuse against GitHub before trusting it."""
    lanes = reused_lanes(reuse)
    record = reuse_record(reuse["run_id"], reuse["attempt"], repository, sha, client)
    if (record is None or record["head_sha"] != reuse["head_sha"] or record["tree"] != reuse["tree"]
            or not set(lanes) <= set(record["lanes"])):
        raise ValueError(f"reused pull request run {reuse['run_id']} no longer qualifies for {sha}")
    return reuse


def gate(plan, needs):
    errors = []
    if needs.get("plan", {}).get("result") != "success":
        errors.append("change detection did not succeed")
    if needs.get("helpers", {}).get("result") != "success":
        errors.append("validation helper checks did not succeed")
    if not isinstance(plan, dict) or set(LANES) - plan.keys():
        return errors + ["validation plan is missing or incomplete"]
    tier = plan.get("tier")
    if tier not in ("pr", "full", "release"):
        return errors + ["validation tier is missing or invalid"]
    draft, deferred = plan.get("draft", False), plan.get("deferred", [])
    if (type(draft) is not bool or not isinstance(deferred, list) or not set(deferred) <= set(DRAFT_DEFERRED)
            or (draft and tier != "pr") or (deferred and not draft)):
        errors.append("draft selection is missing or invalid")
    elif draft:
        errors.append("draft pull request: the selected fast checks ran"
                      + (f"; {', '.join(deferred)} run when it is marked ready for review" if deferred else "")
                      + ". Mark it ready for review for a mergeable result.")
    candidate = plan.get("candidate_build")
    if type(candidate) is not bool:
        errors.append("unsigned candidate selection is missing or invalid")
    elif needs.get("candidate", {}).get("result") not in (("success",) if candidate else ("success", "skipped")):
        errors.append("unsigned candidate packages did not meet the validation plan")
    macos_host = plan.get("macos_host")
    if (macos_host not in ("skip", "host", "packages")
            or (macos_host != "skip" and plan["host"] is not True)
            or (macos_host == "packages" and (plan["packages"] is not True or tier != "full"))
            or (tier in ("full", "release") and macos_host == "skip")):
        errors.append("macOS host routing is missing or invalid")
    elif macos_host != "skip" and needs.get(macos_host, {}).get("outputs", {}).get("macos-host-verified") != "true":
        errors.append("macOS host checks did not report success")
    macos_app = plan.get("macos_app", False)
    if type(macos_app) is not bool or (macos_app and (tier != "pr" or macos_host not in ("host", "packages"))):
        errors.append("macOS application harness selection is missing or invalid")
    elif macos_app and needs.get(macos_host, {}).get("outputs", {}).get(MACOS_APP_VERIFIED) != "true":
        errors.append("selected macOS application harness did not report success")
    if "incremental" in plan:
        try:
            incremental_record(plan["incremental"])
        except ValueError as error:
            errors.append(str(error))
        if tier != "pr":
            errors.append("only pull request validation can plan from an earlier ready run")
    reused = []
    if "reused" in plan:
        try:
            reused = reused_lanes(plan["reused"])
        except ValueError as error:
            errors.append(str(error))
        if tier != "release" or candidate is not True:
            errors.append("only a master candidate can reuse pull request results")
        if any(plan.get(lane) is not False for lane in reused if lane in LANES):
            errors.append("a reused lane is still selected")
    if "draft_reused" in plan:
        try:
            from_draft = draft_reuse_record(plan["draft_reused"])["lanes"]
        except ValueError as error:
            errors.append(str(error))
            from_draft = []
        if tier != "pr" or draft is not False or "reused" in plan:
            errors.append("only a ready pull request run can reuse its draft run's results")
        if any(plan.get(lane) is not False for lane in from_draft if lane in LANES):
            errors.append("a lane reused from the draft run is still selected")
        if "macos-host" in from_draft and (macos_host != "skip" or macos_app is not False):
            errors.append("macOS host checks reused from the draft run are still routed")
        if "host-linux" in from_draft and macos_host == "skip" and plan["host"] is not False:
            errors.append("host checks reused from the draft run are still selected")
        reused = [*reused, *from_draft]
    for lane in LANES:
        if (lane == "fuzz" and not isinstance(plan[lane], list)) or (lane != "fuzz" and type(plan[lane]) is not bool):
            errors.append(f"invalid selection for {lane}")
            continue
        result = needs.get(lane, {}).get("result")
        selected = bool(plan[lane])
        if lane in HOST_VERIFICATIONS:
            on_host = plan.get(f"{lane}_on_host")
            has_host = (macos_host in ("host", "packages") if lane == "ios"
                        else plan["host"] is True and "host-linux" not in reused)
            eligible = selected and has_host
            if (type(on_host) is not bool or (on_host and not eligible)
                    or (tier != "pr" and on_host != eligible)):
                errors.append(f"host routing is missing or invalid for {lane}")
            if on_host is True:
                job = macos_host if lane == "ios" else "host"
                evidence = needs.get(job, {}).get("outputs", {}).get(HOST_VERIFICATIONS[lane])
                if result != "skipped" or evidence != "true":
                    errors.append(f"selected {lane}: missing successful host verification")
                continue
        if selected and result != "success":
            errors.append(f"selected {lane}: {result or 'missing'}")
        elif not selected and result not in ("success", "skipped"):
            errors.append(f"unselected {lane}: unexpected {result or 'missing'}")
    return errors


def lookup_reuse(environment, client=api):
    """A master candidate's reusable PR evidence; any doubt or error runs every lane."""
    if environment.get("REUSE_PR_RESULTS", "") != "true":
        return None
    try:
        reuse = find_reuse(environment["HEAD_SHA"], environment["GITHUB_REPOSITORY"], client)
        if reuse is not None:
            reused_lanes(reuse)
    except Exception as error:  # noqa: BLE001 - fail toward running tests, never toward skipping them
        print(f"::warning::Not reusing pull request results; running every lane: {error}", file=sys.stderr)
        reuse = None
    report = (f"Reusing ready PR run {reuse['run_id']} attempt {reuse['attempt']} (head {reuse['head_sha']}, "
              f"tree {reuse['tree']}) for: {', '.join(reuse['lanes'])}" if reuse
              else "No ready PR run qualified for this tree; running every lane.")
    print(report, file=sys.stderr)
    if summary := environment.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as stream:
            stream.write(report + "\n")
    return reuse


# ------------------------------------------------- incremental PR planning
#
# After a pull request passed a ready run, a later push (often a merge from
# master to resolve CHANGELOG.md) plans only from what the PR's own patch
# changed since that run's head. See docs/ci.md, "Planning a PR push from its
# last ready run".
INCREMENTAL_ACTIONS = ("synchronize", "ready_for_review", "reopened")
INCREMENTAL_FIELDS = {"run_id", "attempt", "head_sha", "paths"}
# Files that define what a plan selects. If either side changed them since the
# earlier run, that run was planned under another contract: plan everything.
PLAN_CONTRACT = (*CI, "fuzz/Cargo.toml")


def incremental_record(record):
    """Validate the shape of an incremental-plan record and return it."""
    if (not isinstance(record, dict) or set(record) != INCREMENTAL_FIELDS
            or type(record["run_id"]) is not int or record["run_id"] < 1
            or type(record["attempt"]) is not int or record["attempt"] < 1
            or not isinstance(record["head_sha"], str) or not re.fullmatch(r"[0-9a-f]{40}", record["head_sha"])
            or not isinstance(record["paths"], list) or not all(isinstance(path, str) and path for path in record["paths"])
            or record["paths"] != sorted(set(record["paths"]))):
        raise ValueError("invalid earlier ready run evidence")
    return record


def git(*arguments, cwd=None):
    return subprocess.check_output(["git", *arguments], text=True, cwd=cwd, timeout=120)


def single_merge_base(first, second, cwd=None):
    bases = git("merge-base", "--all", first, second, cwd=cwd).split()
    if len(bases) != 1:
        raise ValueError(f"{first} and {second} have {len(bases)} merge bases")
    return bases[0]


def is_ancestor(ancestor, descendant, cwd=None):
    """True or False; anything else (a missing commit) raises."""
    result = subprocess.run(["git", "merge-base", "--is-ancestor", ancestor, descendant],
                            cwd=cwd, capture_output=True, text=True, timeout=120)
    if result.returncode not in (0, 1):
        raise ValueError(f"cannot compare {ancestor} with {descendant}: {result.stderr.strip()}")
    return result.returncode == 0


def tree_entries(commit, cwd=None):
    """{path: "mode type object"} for every file of a commit."""
    entries = {}
    for record in git("ls-tree", "-r", "-z", "--full-tree", commit, cwd=cwd).split("\0"):
        if record:
            meta, path = record.split("\t", 1)
            entries[path] = meta
    return entries


def changed(before, after):
    return {path for path in before.keys() | after.keys() if before.get(path) != after.get(path)}


def patch_delta(old_base, old_head, new_base, new_head):
    """Paths whose PR-side change differs between two heads, and master's own changes.

    Each argument is a tree (tree_entries). A path counts when the pair (its
    file at the merge base, its file at the head) differs: the PR changed it
    again, reverted it, or master changed a file the PR also changes, which the
    earlier run never tested in this combination. A path only master changed
    is in neither PR diff and is not counted.
    """
    old_patch, new_patch = changed(old_base, old_head), changed(new_base, new_head)
    delta = sorted(path for path in old_patch | new_patch
                   if (old_base.get(path), old_head.get(path)) != (new_base.get(path), new_head.get(path)))
    return delta, changed(old_base, new_base)


def master_changes(since, until, cwd=None):
    """Every path any commit in since..until changed, reverted changes included.

    Every commit is walked, merged branches too. A merge commit is diffed
    against its first parent, so an edit that exists only in a merge's result
    counts; plain `git log` lists no files for merges.
    """
    if not is_ancestor(since, until, cwd):
        raise ValueError(f"{since} is not an ancestor of the base {until}")
    output = git("log", "--format=", "--name-only", "--no-renames", "--diff-merges=first-parent", "-z",
                 f"{since}..{until}", cwd=cwd)
    return {path.strip("\n") for path in output.split("\0") if path.strip("\n")}


def qualifying_run(run_id, attempt, repository, number, client):
    """The latest attempt of an earlier ready PR run of this PR, or None."""
    run = client(f"repos/{repository}/actions/runs/{int(run_id)}/attempts/{int(attempt)}")
    if not (run.get("id") == run_id and run.get("run_attempt") == attempt
            and run.get("event") == "pull_request" and run.get("path", "").partition("@")[0] == WORKFLOW
            and (run.get("repository") or {}).get("full_name") == repository
            and (run.get("head_repository") or {}).get("full_name") == repository
            and run.get("status") == "completed" and run.get("conclusion") == "success"
            and re.fullmatch(r"[0-9a-f]{40}", run.get("head_sha") or "")
            and number in [pull.get("number") for pull in run.get("pull_requests") or []]):
        return None
    conclusions = {}
    for job in run_jobs(repository, run_id, attempt, client):
        conclusions.setdefault(job.get("name"), []).append(job.get("conclusion"))
    # A draft run always fails its aggregate, so success proves it was ready.
    if any(conclusions.get(name) != ["success"] for name in ("plan", "helpers", "validation")):
        return None
    return run


def find_incremental(environment, client=api, cwd=None):
    """The newest ready run of this PR at an ancestor head, and the paths to plan; or None."""
    repository, head, base = environment["GITHUB_REPOSITORY"], environment["HEAD_SHA"], environment["BASE_SHA"]
    number, branch = int(environment["PR_NUMBER"]), environment["HEAD_REF"]
    if environment.get("HEAD_REPOSITORY") != repository:
        raise ValueError("the pull request comes from a fork")
    runs = client(f"repos/{repository}/actions/workflows/validation.yml/runs?event=pull_request&status=success"
                  f"&branch={quote(branch, safe='')}&per_page={RECENT_PR_RUNS}")["workflow_runs"]
    for listed in sorted(runs, key=lambda run: (run["created_at"], run["id"]), reverse=True):
        if (listed.get("head_branch") != branch
                or number not in [pull.get("number") for pull in listed.get("pull_requests") or []]):
            continue
        run = qualifying_run(listed["id"], listed["run_attempt"], repository, number, client)
        if run is None:
            continue
        old_head = run["head_sha"]
        if not is_ancestor(old_head, head, cwd):
            # A force-push or rebase: the newest ready run decides. Never fall
            # back to an older run whose head the PR also abandoned.
            raise ValueError(f"ready run {run['id']} head {old_head} is not an ancestor of {head}")
        old_base, new_base = single_merge_base(base, old_head, cwd), single_merge_base(base, head, cwd)
        trees = {commit: tree_entries(commit, cwd) for commit in {old_base, old_head, new_base, head}}
        delta, _ = patch_delta(trees[old_base], trees[old_head], trees[new_base], trees[head])
        # This run tests the PR merged with BASE_SHA, whether or not the PR merged
        # master itself. The earlier run tested it with the base of its time,
        # which GitHub no longer reports; its fork point is a lower bound. Any
        # contract change on master since then, even one later reverted, plans
        # the whole PR.
        contract = sorted({path for path in {*delta, *master_changes(old_base, base, cwd)}
                           if matches([path], PLAN_CONTRACT)})
        if contract:
            raise ValueError(f"planning inputs changed since ready run {run['id']}: {', '.join(contract)}")
        return {"run_id": run["id"], "attempt": run["run_attempt"], "head_sha": old_head, "paths": delta}
    return None


def lookup_incremental(environment, client=api, cwd=None):
    """A PR push's plan from its last ready run; any doubt or error plans the whole PR."""
    if (environment.get("INCREMENTAL_PR_PLAN", "") != "true" or environment.get("EVENT") != "pull_request"
            or environment.get("PR_ACTION") not in INCREMENTAL_ACTIONS):
        return None
    try:
        record = find_incremental(environment, client, cwd)
        if record is not None:
            incremental_record(record)
    except Exception as error:  # noqa: BLE001 - fail toward planning the whole PR, never toward skipping
        print(f"::warning::Planning the whole pull request: {error}", file=sys.stderr)
        record = None
    report = (f"Planning from ready run {record['run_id']} attempt {record['attempt']} (head {record['head_sha']}): "
              f"the PR's patch changed {len(record['paths'])} path(s) since: {', '.join(record['paths']) or 'none'}"
              if record else "No earlier ready run qualified; planning the whole pull request.")
    print(report, file=sys.stderr)
    if summary := environment.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as stream:
            stream.write(report + "\n")
    return record


# ------------------------------------------------- draft-to-ready reuse
#
# Marking a draft ready at the commit its draft run already validated reruns
# only what the draft deferred, plus any lane that run did not pass. See
# docs/ci.md, "Reusing the draft run when a PR is marked ready".
DRAFT_REUSE_FIELDS = {"run_id", "attempt", "head_sha", "lanes"}
HOST_TIER_STEP = "Validate the host tier"
IOS_ON_HOST_STEP = "Compile iOS device and simulator adapters and check simulator entitlements"
MACOS_HOST_JOB = "host / host-tests (macos-15)"
# Units a draft run executes exactly as the ready run would: (the jobs of its
# called workflow, the jobs that must have passed). The deferred lanes, fuzz
# (its targets are not in the job record) and helpers always run again.
DRAFT_REUSABLE = {
    "host-linux": ("host / host-tests (ubuntu-24.04, *", (LINUX_CORE_JOB, "host / host-tests (ubuntu-24.04, app)")),
    "macos-host": (MACOS_HOST_JOB, (MACOS_HOST_JOB,)),
    "windows": ("windows / *", ("windows / windows",)),
    "android": ("android / *", ("android / android-check",)),
    "stress": ("stress / *", ("stress / memory",)),
    "ios": ("ios / *", ("ios / compile",)),
    "credentials": ("credentials / *", ("credentials / isolated-broker",)),
}
# Collocated verifications: the unit's step in a host job when its own job did not run.
DRAFT_ON_HOST = {"credentials": (LINUX_CORE_JOB, CREDENTIALS_ON_HOST_STEP), "ios": (MACOS_HOST_JOB, IOS_ON_HOST_STEP)}


def draft_reuse_record(record):
    """Validate the shape of a draft-reuse record and return it."""
    lanes = record.get("lanes") if isinstance(record, dict) else None
    if (not isinstance(record, dict) or set(record) != DRAFT_REUSE_FIELDS
            or type(record["run_id"]) is not int or record["run_id"] < 1
            or type(record["attempt"]) is not int or record["attempt"] < 1
            or not isinstance(record["head_sha"], str) or not re.fullmatch(r"[0-9a-f]{40}", record["head_sha"])
            or not isinstance(lanes, list) or not lanes
            or lanes != [lane for lane in DRAFT_REUSABLE if lane in lanes]):
        raise ValueError("invalid draft run evidence")
    return record


def step_passed(job, name):
    return [step.get("conclusion") for step in job.get("steps") or [] if step.get("name") == name] == ["success"]


def draft_covered(lane, jobs):
    """Whether this draft run attempt executed and passed this unit, job by job."""
    pattern, required = DRAFT_REUSABLE[lane]
    matching = [job for job in jobs if fnmatch.fnmatchcase(job.get("name") or "", pattern)]
    if not matching and lane in DRAFT_ON_HOST:
        name, step = DRAFT_ON_HOST[lane]
        host = [job for job in jobs if job.get("name") == name]
        return len(host) == 1 and host[0].get("conclusion") == "success" and step_passed(host[0], step)
    names = [job["name"] for job in matching]
    return (all(names.count(name) == 1 for name in required)
            and all(job.get("conclusion") == "success" if job["name"] in required
                    else job.get("conclusion") in ("success", "skipped") for job in matching)
            and all(step_passed(job, HOST_TIER_STEP) for job in matching if job["name"].startswith("host / ")))


def draft_run_record(run_id, repository, number, branch, head, client):
    """The units the latest attempt of a completed run of this PR at `head` passed, or None."""
    run = client(f"repos/{repository}/actions/runs/{int(run_id)}")
    attempt = run.get("run_attempt")
    if not (run.get("id") == run_id and type(attempt) is int and attempt >= 1
            and run.get("event") == "pull_request" and run.get("path", "").partition("@")[0] == WORKFLOW
            and (run.get("repository") or {}).get("full_name") == repository
            and (run.get("head_repository") or {}).get("full_name") == repository
            and run.get("head_branch") == branch and run.get("head_sha") == head
            and run.get("status") == "completed" and run.get("conclusion") in ("success", "failure")
            and number in [pull.get("number") for pull in run.get("pull_requests") or []]):
        return None
    jobs = run_jobs(repository, run_id, attempt, client)
    conclusions = {}
    for job in jobs:
        conclusions.setdefault(job.get("name"), []).append(job.get("conclusion"))
    # The aggregate ran to its verdict: the run was not cancelled under it.
    if (any(conclusions.get(name) != ["success"] for name in ("plan", "helpers"))
            or conclusions.get("validation") not in (["success"], ["failure"])):
        return None
    lanes = [lane for lane in DRAFT_REUSABLE if draft_covered(lane, jobs)]
    return {"run_id": run_id, "attempt": attempt, "head_sha": head, "lanes": lanes} if lanes else None


def find_draft_reuse(environment, client=api, cwd=None):
    """The newest completed earlier run of this PR at this very commit, and the units it passed; or None."""
    repository, head, base = environment["GITHUB_REPOSITORY"], environment["HEAD_SHA"], environment["BASE_SHA"]
    number, branch = int(environment["PR_NUMBER"]), environment["HEAD_REF"]
    if environment.get("HEAD_REPOSITORY") != repository:
        raise ValueError("the pull request comes from a fork")
    if not re.fullmatch(r"[0-9a-f]{40}", head):
        raise ValueError("invalid head commit")
    runs = client(f"repos/{repository}/actions/workflows/validation.yml/runs?event=pull_request&status=completed"
                  f"&branch={quote(branch, safe='')}&head_sha={head}&per_page={RECENT_PR_RUNS}")["workflow_runs"]
    current = environment.get("GITHUB_RUN_ID", "")
    runs = [run for run in runs if run.get("head_sha") == head and run.get("head_branch") == branch
            and str(run.get("id")) != current
            and number in [pull.get("number") for pull in run.get("pull_requests") or []]]
    if not runs:
        return None
    # The newest earlier run at this commit decides; never an older one.
    newest = max(runs, key=lambda run: (run["created_at"], run["id"]))
    record = draft_run_record(newest["id"], repository, number, branch, head, client)
    if record is None:
        return None
    # That run tested this commit merged with an earlier base. Master changes
    # since the PR's fork point to files the PR changes, or to the planner
    # contract, were not in that combination: rerun everything.
    fork = single_merge_base(base, head, cwd)
    patch = changed(tree_entries(fork, cwd), tree_entries(head, cwd))
    since = master_changes(fork, base, cwd)
    contract = sorted(path for path in since if matches([path], PLAN_CONTRACT))
    if contract:
        raise ValueError(f"planning inputs changed on master since run {record['run_id']}: {', '.join(contract)}")
    overlap = sorted(since & patch)
    if overlap:
        raise ValueError(f"master changed files this pull request changes: {', '.join(overlap)}")
    return record


def lookup_draft_reuse(environment, client=api, cwd=None):
    """A ready-for-review run's evidence from the draft run at its commit; any doubt reruns every lane."""
    if (environment.get("DRAFT_READY_REUSE", "") != "true" or environment.get("EVENT") != "pull_request"
            or environment.get("PR_ACTION") != "ready_for_review" or environment.get("DRAFT", "false") != "false"):
        return None
    try:
        record = find_draft_reuse(environment, client, cwd)
        if record is not None:
            draft_reuse_record(record)
    except Exception as error:  # noqa: BLE001 - fail toward running lanes, never toward skipping them
        print(f"::warning::Not reusing the draft run; running every selected lane: {error}", file=sys.stderr)
        record = None
    report = (f"Draft run {record['run_id']} attempt {record['attempt']} passed this commit "
              f"({record['head_sha']}) for: {', '.join(record['lanes'])}; not running those again"
              if record else "No earlier run at this commit qualified; running every selected lane.")
    print(report, file=sys.stderr)
    if summary := environment.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as stream:
            stream.write(report + "\n")
    return record


def changed_paths(environment=os.environ):
    event = environment["EVENT"]
    if event == "workflow_dispatch":
        return subprocess.check_output(["git", "diff", "--name-only", "--no-renames", "-z", "HEAD^..HEAD"], text=True).split("\0")[:-1]
    if event not in ("pull_request", "push", "merge_group"):
        return []
    base = environment["BASE_SHA"]
    head = environment["HEAD_SHA"]
    if not base or not head or set(base) == {"0"}:
        raise ValueError("change detection requires valid base and head commits")
    comparison = base + ("..." if event == "pull_request" else "..") + head
    return subprocess.check_output(["git", "diff", "--name-only", "--no-renames", "-z", comparison], text=True).split("\0")[:-1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("plan", "gate"))
    args = parser.parse_args()
    if args.action == "gate":
        try:
            errors = gate(json.loads(os.environ.get("PLAN", "{}")), json.loads(os.environ["NEEDS"]))
        except (ValueError, KeyError, TypeError) as error:
            errors = [f"invalid validation evidence: {error}"]
        for error in errors:
            print(error, file=sys.stderr)
        return bool(errors)
    event = os.environ["EVENT"]
    tier = os.environ.get("TIER", "") or ("full" if event in ("schedule", "workflow_dispatch") else "pr")
    paths = changed_paths() if tier == "pr" else []
    draft = event == "pull_request" and os.environ.get("DRAFT", "false") == "true"
    candidate_build = os.environ.get("CANDIDATE_BUILD", "false") == "true"
    reuse = incremental = None
    if event == "push" and tier == "release" and candidate_build:
        reuse = lookup_reuse(os.environ)
    if tier == "pr":
        incremental = lookup_incremental(os.environ)
        if incremental is not None:
            paths = incremental["paths"]
    draft_reuse = lookup_draft_reuse(os.environ) if tier == "pr" and not draft else None
    plan = select(paths, tier, candidate_build=candidate_build, draft=draft, reuse=reuse, incremental=incremental,
                  draft_reuse=draft_reuse)
    print("plan=" + json.dumps(plan, separators=(",", ":")))
    # Lanes whose results come from another run; ci.yml skips its Linux part for host-linux.
    print("reused_lanes=" + json.dumps(reuse["lanes"] if reuse else plan.get("draft_reused", {}).get("lanes", [])))
    # The earlier ready run this plan relied on, or null for a whole-PR plan.
    print("incremental=" + json.dumps(incremental, separators=(",", ":")))
    for key, value in plan.items():
        if key == "incremental":
            continue
        print(f"{key}=" + (str(value).lower() if isinstance(value, bool) else json.dumps(value) if isinstance(value, (list, dict)) else value))
    return 0


if __name__ == "__main__":
    sys.exit(main())
