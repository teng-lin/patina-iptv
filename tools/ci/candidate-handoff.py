#!/usr/bin/env python3
"""Isolated Windows pilot: prove candidate inputs and bytes before staging an exe."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import tempfile
import tomllib
import zipfile
from datetime import datetime

ROOT = Path(__file__).resolve().parents[2]
REPOSITORY = "teng-lin/patina-iptv"
BRANCH = "ci/candidate-artifact-handoff-336"
WORKFLOW = ".github/workflows/candidate-handoff-pilot.yml"
PRODUCER = "Pilot producer"
FILES = {"manifest.json", "iptv-app.exe"}
MAX_EXE = 512 * 1024 * 1024
MAX_MANIFEST = 2 * 1024 * 1024
SHA = re.compile(r"[a-f0-9]{64}")


def digest(path):
    value = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            value.update(chunk)
    return value.hexdigest()


def encoded(data):
    return json.dumps(data, sort_keys=True, separators=(",", ":")).encode()


def write_json(path, data):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(encoded(data) + b"\n")


def run(args, cwd=ROOT):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


def gh(endpoint):
    # Errors remain errors; a 404 is never silently treated as a cache miss.
    return json.loads(run(["gh", "api", endpoint]))


def pages(endpoint, key, api=gh):
    result = []
    for page in range(1, 1001):
        data = api(f"{endpoint}{'&' if '?' in endpoint else '?'}per_page=100&page={page}")
        rows = data[key]
        if not isinstance(rows, list):
            raise ValueError("Invalid paginated API response")
        result.extend(rows)
        if len(rows) < 100:
            return result
    raise ValueError("API pagination exceeded pilot bound")


def positive(value):
    if not re.fullmatch(r"[1-9][0-9]*", str(value)):
        raise ValueError("Invalid GitHub identifier")
    return int(value)


def checksum(value):
    if not isinstance(value, str) or not SHA.fullmatch(value):
        raise ValueError("Invalid SHA-256")
    return value


def file_inventory(directory):
    directory = Path(directory)
    if not directory.is_dir() or directory.is_symlink():
        raise ValueError("Native input directory missing or linked")
    files = {}
    for path in sorted(directory.rglob("*")):
        if path.is_symlink():
            raise ValueError("Native toolchain links are unsupported in this pilot")
        if path.is_file():
            files[path.relative_to(directory).as_posix()] = digest(path)
    if not files:
        raise ValueError("Empty native input tree")
    return files


def tree_digest(directory):
    return inventory_digest(file_inventory(directory))


def inventory_digest(files):
    value = hashlib.sha256()
    for name, checksum in files.items():
        value.update(encoded([name, checksum]))
    return {"sha256": value.hexdigest(), "files": len(files)}


def rustup_components(raw):
    """Installed component membership is meaningful; its line order is not."""
    if len(raw) > 64 * 1024:
        raise ValueError("Rustup component receipt exceeds policy size")
    text = raw.decode("utf-8")
    # Evidence covers LF-terminated receipt lines only. Other separators must
    # remain unsupported, rather than silently expanding the canonical grammar.
    if not text.endswith("\n"):
        raise ValueError("Unsupported Rustup component list")
    members = text[:-1].split("\n")
    if not members or len(set(members)) != len(members) or any(not re.fullmatch(r"[A-Za-z0-9_-]+", member) for member in members):
        raise ValueError("Unsupported Rustup component list")
    return encoded({"format": "rustup-components-v1", "members": sorted(members)})


def rust_toolchain(sysroot):
    libraries = file_inventory(sysroot / "lib")
    name = "rustlib/components"
    if name not in libraries:
        raise ValueError("Required Rustup receipt is missing")
    with (sysroot / "lib" / name).open("rb") as source:
        raw = source.read(64 * 1024 + 1)
    libraries[name] = hashlib.sha256(rustup_components(raw)).hexdigest()
    # Windows' actual rustc_driver DLL is in bin, beside the launcher. Bind the
    # entire directory; launcher/version hashes alone cannot prove the compiler.
    return {"libraries": inventory_digest(libraries), "binaries": tree_digest(sysroot / "bin"), "receipt_policy": "rustup-components-v1-sorted; all-other-bytes-exact"}


def rust_diagnostics(sysroot):
    """Non-promotable file-level evidence; never relax the compatibility hash."""
    files = {}
    for folder in ("lib", "bin"):
        for name, checksum in file_inventory(sysroot / folder).items():
            path = sysroot / folder / name
            files[f"{folder}/{name}"] = {"sha256": checksum, "size": path.stat().st_size}
    # Rustup's own fixed receipts contain tool/component bookkeeping. Do not
    # capture arbitrary files as text, user configs, paths or environment values.
    receipts = {"components", "multirust-config.toml", "multirust-channel-manifest.toml", "rust-installer-version"}
    receipts.update(
        f"manifest-{name}"
        for name in (
            "cargo-x86_64-pc-windows-msvc",
            "rustc-x86_64-pc-windows-msvc",
            "rust-std-x86_64-pc-windows-msvc",
            "rust-std-wasm32-unknown-unknown",
            "clippy-preview-x86_64-pc-windows-msvc",
            "rustfmt-preview-x86_64-pc-windows-msvc",
        )
    )
    text = {}
    limit = 2 * 1024 * 1024
    for name in sorted(receipts):
        path = sysroot / "lib/rustlib" / name
        if path.is_file():
            with path.open("rb") as source:
                raw = source.read(limit + 1)
            if len(raw) > limit:
                text[name] = {"omitted": "exceeds bounded receipt size"}
            else:
                try:
                    text[name] = {"utf8": raw.decode("utf-8")}
                except UnicodeDecodeError:
                    text[name] = {"omitted": "not UTF-8"}
    return {
        "schema": 1,
        "files": files,
        "known_installer_receipts": text,
        "contract": "Raw diagnostic bytes. Compatibility binds complete Rust bin/lib bytes and strict installed component membership.",
    }


def validate_environment(environment):
    """Reject build overrides without recording values or unrelated secrets."""
    if environment.get("PATINA_VPN") not in (None, "0", "1"):
        raise ValueError("Unsupported build environment override")
    prefixes = ("CC_", "CXX_", "AR_", "LD_", "OPENSSL_", "DEP_", "BINDGEN_", "PKG_CONFIG", "CMAKE_", "SQLITE", "SQLCIPHER_", "LIBSQLITE")
    cargo_allowed = {"CARGO_HOME", "CARGO_TERM_COLOR", "CARGO_NET_GIT_FETCH_WITH_CLI"}
    native_override = re.compile(
        r"^(?:(?:HOST|TARGET)_)?(?:CC_MASM_ASM|CXXSTDLIB_STATIC|CXXSTDLIB|RANLIBFLAGS|RANLIB|"
        r"CPPFLAGS|CXXFLAGS|CFLAGS|LDFLAGS|ARFLAGS|NVCC|CC|CXX|AR|LD)(?:_|$)"
    )
    forbidden = {
        "RUSTFLAGS",
        "RUSTC",
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "RUSTC_BOOTSTRAP",
        "RUSTC_LINKER",
        "PERL",
        "NASM",
        "RUSTDOCFLAGS",
        "CC",
        "CXX",
        "AR",
        "LD",
        "CFLAGS",
        "CXXFLAGS",
        "CPPFLAGS",
        "LDFLAGS",
        "CL",
        "_CL_",
        "LINK",
        "_LINK_",
        "LIB",
        "LIBPATH",
        "INCLUDE",
        "VCINSTALLDIR",
        "VCTOOLSINSTALLDIR",
        "VCTOOLSVERSION",
        "VSINSTALLDIR",
        "VISUALSTUDIOVERSION",
        "VSCMD_ARG_TGT_ARCH",
        "VSCMD_ARG_VCVARS_SPECTRE",
        "VSTEL_MSBUILDPROJECTFULLPATH",
        "WINDOWSSDKDIR",
        "WINDOWSSDKVERSION",
        "SOURCE_DATE_EPOCH",
        "CARGO",
        "MAKEFLAGS",
        "NUM_JOBS",
        "CRATE_CC_NO_DEFAULTS",
    }
    for name, value in environment.items():
        name = name.upper()
        if name == "CARGO_INCREMENTAL" and value == "0":
            continue  # Exact setting exported by the pinned toolchain action.
        if value and (name in forbidden or name.startswith(prefixes) or native_override.match(name) or (name.startswith("CARGO_") and name not in cargo_allowed)):
            raise ValueError("Unsupported build environment override")


def inputs(root=ROOT):
    if os.name != "nt":
        raise ValueError("Pilot input capture requires native Windows")
    # Probe Rust through the same command search order the shipping script
    # establishes before invoking Cargo; do not assume the runner's first shim.
    command_path = [str(Path(os.environ["USERPROFILE"]) / ".cargo/bin")]
    if Path("C:/Strawberry/perl/bin/perl.exe").is_file():
        command_path[:0] = ["C:\\Strawberry\\perl\\bin", "C:\\Strawberry\\c\\bin"]
    os.environ["PATH"] = os.pathsep.join([*command_path, os.environ["PATH"]])
    # The shipping script owns target/release. Do not let Cargo or native build
    # overrides silently redirect it or change the release recipe.
    validate_environment(os.environ)
    if run(["git", "status", "--porcelain", "--untracked-files=all"], root):
        raise ValueError("Pilot requires a clean checkout")
    nsh = root.parent / "nsh-patina"
    pin = (root / "nsh.rev").read_text().strip()
    if run(["git", "rev-parse", "HEAD"], nsh) != pin or run(["git", "status", "--porcelain"], nsh):
        raise ValueError("NSH differs from the exact clean pin")
    configs = []
    cargo_home = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    for directory in (root, *root.parents, cargo_home):
        for filename in ("config", "config.toml") if directory == cargo_home else (".cargo/config", ".cargo/config.toml"):
            path = directory / filename
            if path.is_file():
                if path != root / ".cargo/config.toml":
                    raise ValueError("Unsupported ambient Cargo configuration")
                configs.append(digest(path))
    native = json.loads(run(["pwsh", "-NoProfile", "-File", str(root / "tools/ci/candidate-handoff.ps1"), "-Phase", "Inputs"], root))
    native["tools"] = fingerprint_tools(native["tools"])
    native["trees"] = {name: tree_digest(path) for name, path in native.pop("trees").items()}
    rust_sysroot = Path(run(["rustc", "--print", "sysroot"], root))
    rustc = run(["rustc", "-vV"], root)
    channel = tomllib.loads((root / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
    if rustc.splitlines()[0].split()[1] != channel:
        raise ValueError("Compiler differs from the exact Rust pin")
    if "host: x86_64-pc-windows-msvc" not in rustc.splitlines():
        raise ValueError("Unexpected Rust host target")
    runtime = root / "target/mpv"
    tracked = run(["git", "ls-files"], root).splitlines()
    source = hashlib.sha256(encoded({name: digest(root / name) for name in tracked})).hexdigest()
    return {
        "schema": 1,
        "commit": run(["git", "rev-parse", "HEAD"], root),
        "source_sha256": source,
        "nsh": pin,
        "nsh_tree": run(["git", "rev-parse", "HEAD^{tree}"], nsh),
        "cargo_configs": configs,
        "recipe": ["tools/build-windows.ps1", "-Release"],
        "profile": "release",
        "features": "default; no test-support",
        "build_environment": {
            "CARGO_INCREMENTAL": os.environ.get("CARGO_INCREMENTAL", "unset"),
            "PATINA_VPN": os.environ.get("PATINA_VPN", "unset"),
        },
        "target": "x86_64-pc-windows-msvc",
        "version": tomllib.loads((root / "Cargo.toml").read_text())["workspace"]["package"]["version"],
        "rustc": rustc,
        "cargo": run(["cargo", "-Vv"], root),
        "rust_toolchain": rust_toolchain(rust_sysroot),
        "rustc_sha256": digest(rust_sysroot / "bin/rustc.exe"),
        "cargo_sha256": digest(rust_sysroot / "bin/cargo.exe"),
        "locks": {name: digest(root / name) for name in ("Cargo.lock", "tools/ci/package.Cargo.lock", "nsh.rev", "rust-toolchain.toml")},
        "runtime": {name: digest(runtime / name) for name in ("libmpv-2.dll", "components.json")},
        "native": native,
    }


def fingerprint_tools(tools):
    if not isinstance(tools, dict) or set(tools) != {"cl", "link", "perl", "nasm", "cmake", "ninja"} or any(not isinstance(path, str) or not path for path in tools.values()):
        raise ValueError("Native discovery must identify exactly one effective file per tool")
    return {name: {"sha256": digest(path), "name": Path(path).name} for name, path in tools.items()}


def seal(expected, output, run_id, attempt, api=gh, root=ROOT):
    run_id, attempt = positive(run_id), positive(attempt)
    jobs = pages(f"repos/{REPOSITORY}/actions/runs/{run_id}/attempts/{attempt}/jobs", "jobs", api)
    jobs = [job for job in jobs if job.get("name") == PRODUCER and job.get("run_id") == run_id and job.get("run_attempt") == attempt]
    if len(jobs) != 1:
        raise ValueError("Producer job identity is ambiguous")
    identity = {"run_id": run_id, "attempt": attempt, "job_id": positive(jobs[0]["id"]), "repository": REPOSITORY, "workflow": WORKFLOW, "commit": expected["commit"]}
    output.mkdir(parents=True, exist_ok=False)
    shutil.copyfile(root / "target/release/iptv-app.exe", output / "iptv-app.exe")
    manifest = {"schema": 1, "inputs": expected, "producer": identity, "file": {"name": "iptv-app.exe", "sha256": digest(output / "iptv-app.exe"), "size": (output / "iptv-app.exe").stat().st_size}}
    write_json(output / "manifest.json", manifest)
    return {
        "run_id": str(run_id),
        "attempt": str(attempt),
        "job_id": str(identity["job_id"]),
        "inputs_sha256": hashlib.sha256(encoded(expected)).hexdigest(),
        "manifest_sha256": digest(output / "manifest.json"),
        "file_sha256": manifest["file"]["sha256"],
    }


def validate_producer(proof, expected, api):
    run_id, attempt, job_id = (positive(proof[key]) for key in ("run_id", "attempt", "job_id"))
    if checksum(proof["inputs_sha256"]) != hashlib.sha256(encoded(expected)).hexdigest():
        raise ValueError("Independent consumer inputs differ from producer")
    for key in ("manifest_sha256", "file_sha256", "artifact_digest"):
        checksum(proof[key])
    positive(proof["artifact_id"])
    observed = api(f"repos/{REPOSITORY}/actions/runs/{run_id}")
    if (
        observed.get("head_sha") != expected["commit"]
        or observed.get("head_branch") != BRANCH
        or observed.get("path") != WORKFLOW
        or observed.get("event") not in ("push", "workflow_dispatch")
        or observed.get("repository", {}).get("full_name") != REPOSITORY
        or observed.get("head_repository", {}).get("full_name") != REPOSITORY
    ):
        raise ValueError("Untrusted producer workflow run")
    job = api(f"repos/{REPOSITORY}/actions/jobs/{job_id}")
    if (
        job.get("run_id") != run_id
        or job.get("run_attempt") != attempt
        or job.get("name") != PRODUCER
        or job.get("head_sha") != expected["commit"]
        or job.get("status") != "completed"
        or job.get("conclusion") != "success"
    ):
        raise ValueError("Producer job did not complete successfully at the bound attempt")
    return run_id


def select_artifact(proof, expected, api=gh):
    run_id = validate_producer(proof, expected, api)
    rows = pages(f"repos/{REPOSITORY}/actions/runs/{run_id}/artifacts", "artifacts", api)
    name = f"pilot336-exe-{run_id}-{positive(proof['attempt'])}"
    matching = [row for row in rows if row.get("id") == positive(proof["artifact_id"]) or row.get("name") == name]
    if not matching:
        return "absent"
    if len(matching) != 1:
        raise ValueError("Artifact identity is ambiguous")
    row = matching[0]
    if (
        row.get("id") != positive(proof["artifact_id"])
        or row.get("name") != name
        or row.get("workflow_run", {}).get("id") != run_id
        or row.get("workflow_run", {}).get("head_sha") != expected["commit"]
        or row.get("digest") != "sha256:" + proof["artifact_digest"]
        or type(row.get("expired")) is not bool
    ):
        raise ValueError("Artifact metadata differs from trusted producer outputs")
    return "expired" if row["expired"] else "reuse"


def unpack(archive, expected, proof, destination):
    if destination.exists():
        raise ValueError("Consumer release destination is not fresh")
    if digest(archive) != checksum(proof["artifact_digest"]):
        raise ValueError("Artifact archive checksum mismatch")
    with zipfile.ZipFile(archive) as incoming:
        entries = incoming.infolist()
        if len(entries) != 2 or {item.filename for item in entries} != FILES:
            raise ValueError("Unexpected, duplicate or missing artifact members")
        for item in entries:
            mode = item.external_attr >> 16
            if (
                item.is_dir()
                or stat.S_ISLNK(mode)
                or (stat.S_IFMT(mode) not in (0, stat.S_IFREG))
                or item.flag_bits & 1
                or item.file_size < 1
                or item.file_size > (MAX_EXE if item.filename == "iptv-app.exe" else MAX_MANIFEST)
            ):
                raise ValueError("Unsafe artifact member")
        with incoming.open("manifest.json") as source:
            raw = source.read(MAX_MANIFEST + 1)
        if len(raw) > MAX_MANIFEST:
            raise ValueError("Manifest exceeds pilot size bound")
        if hashlib.sha256(raw).hexdigest() != checksum(proof["manifest_sha256"]):
            raise ValueError("Manifest checksum mismatch")
        manifest = json.loads(raw)
        identity = {
            "run_id": positive(proof["run_id"]),
            "attempt": positive(proof["attempt"]),
            "job_id": positive(proof["job_id"]),
            "repository": REPOSITORY,
            "workflow": WORKFLOW,
            "commit": expected["commit"],
        }
        file = manifest.get("file", {})
        if (
            manifest.get("schema") != 1
            or manifest.get("inputs") != expected
            or manifest.get("producer") != identity
            or file.get("name") != "iptv-app.exe"
            or file.get("sha256") != checksum(proof["file_sha256"])
        ):
            raise ValueError("Manifest provenance mismatch")
        with tempfile.TemporaryDirectory(dir=destination.parent) as temporary:
            staged = Path(temporary) / "iptv-app.exe"
            with incoming.open("iptv-app.exe") as source, staged.open("wb") as target:
                shutil.copyfileobj(source, target)
            if staged.stat().st_size != file.get("size") or digest(staged) != proof["file_sha256"]:
                raise ValueError("Executable size or checksum mismatch")
            destination.mkdir()
            staged.replace(destination / staged.name)


def acquire(expected, proof, destination, api=gh, download=None, cold=False):
    if destination.exists():
        raise ValueError("Consumer release destination is not fresh")
    if cold:
        return "explicit-cold"
    decision = select_artifact(proof, expected, api)
    if decision != "reuse":
        return decision
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as temporary:
        archive = Path(temporary) / "candidate.zip"
        if download:
            download(positive(proof["artifact_id"]), archive)
        else:
            with archive.open("wb") as output:
                subprocess.run(["gh", "api", f"repos/{REPOSITORY}/actions/artifacts/{positive(proof['artifact_id'])}/zip"], stdout=output, check=True)
        unpack(archive, expected, proof, destination)
    return "reuse"


def measurements(runs):
    # Include failed/canceled runs explicitly; successful durations alone must
    # never hide reliability failures or be called a Validation speedup.
    successes = [item for item in runs if item["conclusion"] == "success"]
    values = sorted(item["seconds"] for item in successes if item["seconds"] is not None)
    return {
        "n": len(runs),
        "successful_n": len(successes),
        "measured_successful_n": len(values),
        "unavailable_n": sum(item["seconds"] is None for item in runs),
        "failures": len(runs) - len(successes),
        "p50_seconds": __import__("statistics").median(values) if values else None,
        "p90_seconds": values[math.ceil(0.9 * len(values)) - 1] if values else None,
    }


def summarize(timelines):
    """Aggregate actual queue-inclusive paths, never summed parallel steps."""
    samples = {"producer_consumer_path": [], "cold_control_path": [], "whole_pilot": []}
    segments = {}
    commits = {item["commit"] for item in timelines}
    if len(commits) > 1:
        raise ValueError("Measure each exact code revision as a separate cohort")
    intended = {item["intended_mode"] for item in timelines}
    if not intended <= {"cold", "reuse"} or len(intended) > 1:
        raise ValueError("Measure each intended cold/reuse mode as a separate cohort")
    if len({item.get("decision") or "unavailable" for item in timelines} - {"unavailable"}) > 1:
        raise ValueError("Measure reuse, cold and fallback as separate cohorts")
    if len({item["run_id"] for item in timelines}) != len(timelines):
        raise ValueError("Duplicate workflow run in measurement cohort")

    def retried(item):
        names = [job["name"] for job in item["jobs"]]
        return item.get("attempt", 1) > 1 or any(job["attempt"] > 1 for job in item["jobs"]) or len(names) != len(set(names))

    cohorts = {"retried" if retried(item) else "clean" for item in timelines}
    if len(cohorts) > 1:
        raise ValueError("Measure clean and retried runs as separate cohorts")

    def attempt_evidence(rows):
        jobs = [job for job in rows if not job.get("alias_of")]
        return {
            "copied_aliases": len(rows) - len(jobs),
            "n": len(jobs),
            "failed": sum(job["conclusion"] not in ("success", "cancelled", "skipped") for job in jobs),
            "canceled": sum(job["conclusion"] == "cancelled" for job in jobs),
            "skipped": sum(job["conclusion"] == "skipped" for job in jobs),
            "total_execution_seconds": sum(job["execution_seconds"] for job in jobs) if all(job["execution_seconds"] is not None for job in jobs) else None,
            "known_execution_seconds_sum": sum(job["execution_seconds"] for job in jobs if job["execution_seconds"] is not None),
            "unknown_execution_attempts": sum(job["execution_seconds"] is None for job in jobs),
            "known_queue_seconds_sum": sum(job["queue_seconds"] for job in jobs if job["queue_seconds"] is not None),
            "unknown_queue_attempts": sum(job["queue_seconds"] is None for job in jobs),
        }

    attempts_by_job = {}
    for item in timelines:
        latest = {}
        for job in item["jobs"]:
            attempts_by_job.setdefault(job["name"], []).append(job)
            if job.get("alias_of"):
                continue
            for field in ("queue_seconds", "execution_seconds"):
                segments.setdefault(f"{job['name']}/{field}", []).append({"conclusion": job["conclusion"], "seconds": job[field]})
            old = latest.get(job["name"])
            if old is None or (job["attempt"], job["id"]) > (old["attempt"], old["id"]):
                latest[job["name"]] = job
        if (item.get("decision") or "unavailable") == "unavailable" and latest.get("Pilot consumer", {}).get("conclusion") == "success":
            raise ValueError("Successful consumer is missing its handoff decision")
        for name, members in (("producer_consumer_path", (PRODUCER, "Pilot consumer")), ("cold_control_path", ("Cold control",)), ("whole_pilot", (PRODUCER, "Pilot consumer", "Cold control"))):
            rows = [latest[member] for member in members if member in latest]
            success = len(rows) == len(members) and all(job["conclusion"] == "success" for job in rows)
            samples[name].append({"conclusion": "success" if success else "failure", "seconds": max((job["trigger_to_completion_seconds"] for job in rows), default=0)})
    return {
        "schema": 1,
        "commit": next(iter(commits), None),
        "cohort": next(iter(cohorts), None),
        "intended_mode": next(iter(intended), None),
        "runs": [{"run_id": item["run_id"], "decision": item.get("decision") or "unavailable", "attempts": attempt_evidence(item["jobs"])} for item in timelines],
        "attempts_by_job": {name: attempt_evidence(jobs) for name, jobs in attempts_by_job.items()},
        "paths": {name: measurements(rows) for name, rows in samples.items()},
        "segments": {name: measurements(rows) for name, rows in segments.items()},
        "claim": "Contract/overhead experiment; whole-Validation improvement requires separate integrated evidence.",
    }



def execution_aliases(jobs):
    """Identify only proven GitHub copies of an earlier successful execution."""
    aliases = {}
    canonical = []
    fields = ("name", "head_sha", "runner_id", "started_at", "completed_at", "steps")
    for job in sorted(jobs, key=lambda row: (row["run_attempt"], row["id"])):
        complete = all(job.get(field) for field in fields) and job.get("created_at")
        if job.get("conclusion") != "success" or not complete:
            continue
        created, started, completed = (datetime.fromisoformat(job[field].replace("Z", "+00:00")) for field in ("created_at", "started_at", "completed_at"))
        if created <= started <= completed:
            canonical.append(job)
        elif created > completed:
            matches = [old for old in canonical if old["run_attempt"] < job["run_attempt"] and all(old.get(field) == job[field] for field in fields)]
            if len(matches) == 1:
                aliases[job["id"]] = matches[0]["id"]
    return aliases


def timeline(run_id, api=gh):
    observed = api(f"repos/{REPOSITORY}/actions/runs/{positive(run_id)}")
    jobs = pages(f"repos/{REPOSITORY}/actions/runs/{positive(run_id)}/jobs?filter=all", "jobs", api)

    def seconds(first, last):
        if not first or not last:
            return None
        value = (datetime.fromisoformat(last.replace("Z", "+00:00")) - datetime.fromisoformat(first.replace("Z", "+00:00"))).total_seconds()
        return value if value >= 0 else None

    aliases = execution_aliases(jobs)
    rows = []
    for job in jobs:
        if job.get("name") not in (PRODUCER, "Pilot consumer", "Cold control") or not job.get("completed_at"):
            continue
        # A later-attempt record created after execution started has uncertain
        # identity unless it meets the stricter, after-completion alias proof.
        invalid_creation = seconds(job["started_at"] or job["completed_at"], job["created_at"]) not in (None, 0)
        uncertain = job["run_attempt"] > 1 and invalid_creation and job["id"] not in aliases
        rows.append(
            {
                "id": job["id"],
                "head_sha": job.get("head_sha"),
                "runner_id": job.get("runner_id"),
                "alias_of": aliases.get(job["id"]),
                "execution_identity_unknown": uncertain,
                "name": job["name"],
                "attempt": job["run_attempt"],
                "conclusion": job["conclusion"],
                "created_at": job["created_at"],
                "started_at": job["started_at"],
                "completed_at": job["completed_at"],
                # GitHub may rewrite created_at on inherited successful jobs.
                # Preserve raw timestamps but never sum these as measured queue.
                "queue_seconds": seconds(job["created_at"], job["started_at"] or job["completed_at"]) if job["run_attempt"] == observed["run_attempt"] else None,
                "inherited_from_previous_attempt": job["run_attempt"] < observed["run_attempt"] or job["id"] in aliases,
                "execution_seconds": None if uncertain else seconds(job["started_at"], job["completed_at"]) if job["started_at"] else 0,
                "trigger_to_completion_seconds": seconds(observed["created_at"], job["completed_at"]),
                "steps": job.get("steps", []),
            }
        )
    return {
        "schema": 1,
        "run_id": positive(run_id),
        "attempt": positive(observed["run_attempt"]),
        "commit": observed["head_sha"],
        "created_at": observed["created_at"],
        "decision": os.environ.get("PILOT_DECISION") or "unavailable",
        "intended_mode": os.environ["PILOT_INTENDED_MODE"],
        "jobs": rows,
        "claim": "Contract/overhead pilot only; no whole-Validation improvement measured.",
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("inputs", "seal", "acquire", "timeline", "summarize"))
    parser.add_argument("output", type=Path)
    parser.add_argument("--cold", action="store_true")
    args = parser.parse_args()
    if args.command in ("inputs", "seal", "acquire"):
        if os.environ.get("GITHUB_REPOSITORY") != REPOSITORY or os.environ.get("GITHUB_REF") != "refs/heads/" + BRANCH:
            raise ValueError("Pilot is restricted to the exact trusted repository and branch")
    if args.command == "inputs":
        write_json(args.output, inputs())
        write_json(args.output.with_name("pilot-rust-files.json"), rust_diagnostics(Path(run(["rustc", "--print", "sysroot"]))))
    elif args.command == "seal":
        proof = seal(json.loads(Path("target/pilot-inputs.json").read_text()), args.output, os.environ["GITHUB_RUN_ID"], os.environ["GITHUB_RUN_ATTEMPT"])
        with open(os.environ["GITHUB_OUTPUT"], "a") as output:
            output.writelines(f"{key}={value}\n" for key, value in proof.items())
    elif args.command == "acquire":
        expected = json.loads(Path("target/pilot-inputs.json").read_text())
        proof = json.loads(os.environ["PRODUCER_PROOF"])
        if expected["commit"] != os.environ["GITHUB_SHA"] or positive(proof["run_id"]) != positive(os.environ["GITHUB_RUN_ID"]):
            raise ValueError("Producer outputs do not belong to this exact checkout and workflow run")
        decision = acquire(expected, proof, args.output, cold=args.cold)
        with open(os.environ["GITHUB_OUTPUT"], "a") as output:
            output.write(f"decision={decision}\n")
        write_json(Path("target/pilot-decision.json"), {"decision": decision})
    elif args.command == "timeline":
        write_json(args.output, timeline(os.environ["GITHUB_RUN_ID"]))
    else:
        write_json(args.output, summarize(json.loads(Path(os.environ["PILOT_SAMPLES"]).read_text())))


if __name__ == "__main__":
    main()
