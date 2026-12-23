#!/usr/bin/env python3
"""Stage and verify retained assets from this Release run, never another run."""
import argparse
from datetime import datetime
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

SPEC = importlib.util.spec_from_file_location("release_candidate", Path(__file__).with_name("release-candidate.py"))
candidate = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(candidate)

SIGNING_RECORDS = {"signing-status-macos", "signing-status-windows"}
CANDIDATE_EVIDENCE = "packages-candidate-evidence"
REQUIRED = SIGNING_RECORDS | {
    "packages-android", "packages-macos", "packages-windows", "packages-linux",
    "packages-sbom", "packages-linux-media-sbom", "packages-macos-media-sbom",
    "packages-windows-media-sbom", "packages-linux-native-sources", "validated-changelog",
}
OPTIONAL = {"packages-macos-native-sources"}
CHECKPOINT = "release-inputs.json"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def positive(value):
    return bool(re.fullmatch(r"[1-9][0-9]*", str(value)))


class ReleaseInputs:
    def __init__(self, env=os.environ, api=candidate.api):
        self.repo, self.sha, self.run, self.attempt, self.ref = (
            env[key] for key in ("GITHUB_REPOSITORY", "GITHUB_SHA", "GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT", "GITHUB_REF")
        )
        require(positive(self.run) and positive(self.attempt), "invalid Release run or attempt")
        self.base = f"repos/{self.repo}/actions/runs/{self.run}"

        def attempt_record(number):
            run = api(f"{self.base}/attempts/{number}")
            require(
                (str(run["id"]), str(run["run_attempt"]), run["head_sha"], run["head_branch"],
                 run["head_repository"]["full_name"], run["path"], run["event"])
                == (self.run, number, self.sha, env["GITHUB_REF_NAME"], self.repo,
                    ".github/workflows/release.yml", env["GITHUB_EVENT_NAME"]),
                "inputs require the original Release run, ref, commit and attempt",
            )
            return run

        current = attempt_record(self.attempt)
        original = current if self.attempt == "1" else attempt_record("1")
        self.released = datetime.fromisoformat(original["created_at"]).date().isoformat()
        path = f"{self.base}/artifacts?per_page=100"
        page = api(path)
        self.artifacts = page["artifacts"]
        total = page["total_count"]
        for number in range(2, (total + 99) // 100 + 1):
            more = api(f"{path}&page={number}")
            require(more["total_count"] == total, "Release artifact inventory changed while reading")
            self.artifacts.extend(more["artifacts"])
        require(total == len(self.artifacts), "incomplete Release artifact inventory")

    def find(self, name):
        matches = [item for item in self.artifacts if item["name"] == name]
        require(len(matches) == 1, f"missing or ambiguous Release artifact: {name}")
        return self.record(matches[0])

    def record(self, item):
        origin = item["workflow_run"]
        require(
            item["expired"] is False and positive(item["id"]) and str(origin["id"]) == self.run
            and origin["head_sha"] == self.sha and re.fullmatch(r"sha256:[0-9a-f]{64}", item["digest"] or ""),
            f"invalid or expired Release artifact: {item['name']}",
        )
        return {"id": item["id"], "digest": item["digest"]}

    def by_id(self, prefix, artifact_id):
        matches = [item for item in self.artifacts if str(item["id"]) == artifact_id]
        require(len(matches) == 1, f"missing Release artifact ID: {artifact_id}")
        name = matches[0]["name"]
        require(name.startswith(prefix + "-"), f"wrong artifact kind for {artifact_id}: {name}")
        attempt = name.removeprefix(prefix + "-")
        require(positive(attempt) and int(attempt) <= int(self.attempt), f"invalid artifact attempt: {name}")
        return int(attempt), self.find(name)

    def download(self, item, directory):
        directory.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="release-input-") as tmp:
            archive = Path(tmp) / "input.zip"
            with archive.open("wb") as stream:
                subprocess.run(["gh", "api", f"repos/{self.repo}/actions/artifacts/{item['id']}/zip"],
                               stdout=stream, check=True)
            require("sha256:" + candidate.digest(archive) == item["digest"],
                    f"checksum mismatch for artifact {item['id']}")
            candidate.unpack_zip(archive, directory)

    def identity(self, tag, commit):
        return {"repository": self.repo, "run": int(self.run), "publisher_sha": self.sha,
                "ref": self.ref, "tag": tag, "commit": commit}

    def capture(self, tag, commit, output, require_evidence=False):
        names = REQUIRED | (OPTIONAL & {item["name"] for item in self.artifacts})
        if require_evidence:
            names.add(CANDIDATE_EVIDENCE)
        groups = {name: self.find(name) for name in sorted(names)}
        self.materialize(groups)
        output.mkdir(parents=True, exist_ok=True)
        (output / CHECKPOINT).write_text(json.dumps({
            **self.identity(tag, commit), "attempt": int(self.attempt), "groups": groups,
        }, indent=2, sort_keys=True) + "\n")
        print(f"released={self.released}")

    def materialize(self, groups, only=None):
        for name, record in sorted(groups.items()):
            if only is not None and name not in only:
                continue
            directory = ("dist" if name.startswith("packages-") else
                         "signing-status" if name.startswith("signing-status-") else "validated-changelog")
            self.download(record, Path(directory))

    def restore(self, artifact_id, tag, commit, output, action, signature_id=None):
        attempt, record = self.by_id("update-manifest", artifact_id)
        self.download(record, output)
        checkpoint = json.loads((output / CHECKPOINT).read_text())
        groups = checkpoint["groups"]
        require(checkpoint == {**self.identity(tag, commit), "attempt": attempt, "groups": groups},
                "manifest checkpoint belongs to a different Release attempt, ref, tag or candidate")
        require(REQUIRED <= groups.keys() <= REQUIRED | OPTIONAL | {CANDIDATE_EVIDENCE},
                "incomplete or unexpected release inputs")
        if action == "verify":
            # This job verifies the public packages. Only signing records come from Actions.
            groups = {name: groups[name] for name in SIGNING_RECORDS}
        for name, item in groups.items():
            require(self.find(name) == item, f"retained release artifact changed: {name}")
        signer_inputs = {"packages-macos", CANDIDATE_EVIDENCE}
        self.materialize(groups, signer_inputs if action == "sign" else None)
        if signature_id:
            signature_attempt, record = self.by_id("update-manifest-signature", signature_id)
            require(signature_attempt >= attempt, "manifest signature predates the staged manifest")
            self.download(record, output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("capture", "sign", "publish", "verify"))
    parser.add_argument("tag")
    parser.add_argument("commit")
    parser.add_argument("output", type=Path)
    parser.add_argument("--manifest-id")
    parser.add_argument("--signature-id")
    parser.add_argument("--require-evidence", action="store_true")
    args = parser.parse_args()
    inputs = ReleaseInputs()
    if args.action == "capture":
        inputs.capture(args.tag, args.commit, args.output, args.require_evidence)
    else:
        inputs.restore(args.manifest_id, args.tag, args.commit, args.output, args.action, args.signature_id)


if __name__ == "__main__":
    main()
