#!/usr/bin/env python3
"""Start a release-prep pull request by gathering the notes' pull requests,
bumping the version and ratcheting coverage floors (Python 3.11+, git and gh).

  tools/prepare-release.py [patch|minor|major|beta|MAJOR.MINOR.PATCH[-alpha.1|-beta.N]] [--since TAG]

With a version it bumps as tools/bump-version.py does. Without one it keeps
the workspace version, which must not be tagged yet (a bump merged earlier,
or a rerun after this script already bumped). The version is computed first
and the pull requests gathered next, so a failure (no tag, gh unavailable)
leaves the tree untouched. After a successful preparation, coverage floors can
rise using a recent master artifact.

It writes `tools/ci/changelog-sources.py list` to
target/release-notes/<version>.full.json and its compact form to
target/release-notes/<version>.json, and prints the compact path. `--since`
covers every pull request since an older tag, for a release prepared after a
tag that never shipped; the section then needs a `<!-- since: TAG -->` record.
It writes no prose, commits nothing and tags nothing (docs/release.md,
Release notes).
"""
import argparse
from datetime import UTC, datetime, timedelta
import importlib.util
from io import BytesIO
import json
from pathlib import Path
import subprocess
import sys
from zipfile import BadZipFile, ZipFile

ROOT = Path(__file__).resolve().parents[1]


def module(path, name):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


def prepare(root, requested=None, since=None, view=None):
    """(version, previous tag, pull request count, compact sources path)."""
    sources = module(root / "tools/ci/changelog-sources.py", "changelog_sources")
    bump = module(root / "tools/bump-version.py", "bump_version").bump
    if requested:
        _, version = bump(root, requested, dry_run=True)
    else:
        version = sources.workspace_version(root)
        if sources.tag_exists(f"v{version}", root):
            raise ValueError(f"v{version} is already tagged: pass patch, minor, major, beta or a version")
    default = sources.default_since(version, "HEAD", root)
    # Without --since, a rerun keeps the range the section's since record names.
    changelog = (root / sources.CHANGELOG).read_text(encoding="utf-8")
    since = sources.release_range(version, "HEAD", root, changelog, since)
    record = sources.sources(version, since, "HEAD", root, view, changelog_text=changelog)
    directory = root / "target/release-notes"
    directory.mkdir(parents=True, exist_ok=True)
    (directory / f"{version}.full.json").write_text(
        json.dumps(record, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    path = directory / f"{version}.json"
    path.write_text(json.dumps(sources.compact(record), indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    if requested:
        _, written = bump(root, requested)
        if written != version:
            raise ValueError(f"the bump wrote {written}, not the {version} it previewed")
    return version, since, default, len(record["pull_requests"]), path


def coverage_artifact(root, floor_path, now):
    # Use a report from this release's history and from after the latest change
    # to its floor policy. A report from before a floor reset cannot undo it.
    floor_commit = subprocess.check_output(
        ["git", "log", "-1", "--first-parent", "--format=%H", "HEAD", "--", str(floor_path)],
        cwd=root, text=True).strip()
    if not floor_commit:
        return None
    endpoint = "repos/{owner}/{repo}/actions/artifacts"
    response = subprocess.check_output(["gh", "api", f"{endpoint}?name=coverage&per_page=100"], cwd=root)
    artifacts = sorted(json.loads(response)["artifacts"], key=lambda item: item["created_at"], reverse=True)
    cutoff = now - timedelta(days=7)
    for artifact in artifacts:
        run = artifact.get("workflow_run")
        if (artifact["expired"] or datetime.fromisoformat(artifact["created_at"]) < cutoff or not run
                or run["head_branch"] != "master" or run["head_repository_id"] != run["repository_id"]):
            continue
        commit = run["head_sha"]
        contains_floors = subprocess.run(["git", "merge-base", "--is-ancestor", floor_commit, commit],
                                         cwd=root, capture_output=True).returncode == 0
        in_release = subprocess.run(["git", "merge-base", "--is-ancestor", commit, "HEAD"],
                                    cwd=root, capture_output=True).returncode == 0
        if contains_floors and in_release:
            return artifact["id"], run["id"]
    return None


def ratchet_coverage(root):
    try:
        checker = module(root / "tools/ci/check-coverage-floors.py", "check_coverage_floors")
        artifact = coverage_artifact(root, checker.FLOOR_PATH, datetime.now(UTC))
        if artifact is None:
            print("Coverage floors skipped: no recent master report for this floor policy.", file=sys.stderr)
            return
        artifact_id, run_id = artifact
        endpoint = "repos/{owner}/{repo}/actions/artifacts"
        archive = subprocess.check_output(["gh", "api", f"{endpoint}/{artifact_id}/zip"], cwd=root)
        with ZipFile(BytesIO(archive)) as bundle:
            raised = checker.ratchet(root, bundle.read("summary.txt").decode("utf-8"))
        changes = ", ".join(f"{crate} {floor:.1f}%" for crate, floor in raised.items())
        print(f"Coverage floors from master run {run_id}: {changes or 'up to date'}.", file=sys.stderr)
    except (BadZipFile, KeyError, OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"Coverage floors skipped: {error}", file=sys.stderr)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("version", nargs="?", help="patch, minor, major, beta, or an explicit version")
    parser.add_argument("--since", help="cover every pull request since this older tag")
    arguments = parser.parse_args(argv)
    try:
        version, since, default, count, path = prepare(ROOT, arguments.version, arguments.since)
    except (ValueError, OSError, KeyError, subprocess.CalledProcessError) as error:
        detail = getattr(error, "stderr", "") or ""
        parser.exit(1, f"error: {error}\n{detail}")
    ratchet_coverage(ROOT)
    print(path)
    print(f"{count} pull requests merged since {since}. Write ## [{version}] in CHANGELOG.md from them.",
          file=sys.stderr)
    if since != default:
        print(f"The section reaches past {default}: add <!-- since: {since} --> to it.", file=sys.stderr)
    print(f"Then run python3 tools/ci/changelog-sources.py check --version {version} and open the draft "
          f"pull request \"Prepare {version}\" from the release/v{version} branch.", file=sys.stderr)


if __name__ == "__main__":
    main()
