#!/usr/bin/env python3
"""Synthetic checkpoints, retained artifact bytes and development approval."""
import contextlib
import copy
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import zipfile


def load(name):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


inputs = load("release-inputs")
public = load("verify-public-release")
REPO = "synthetic/repository"
TAG = "v0.3.0-beta.2"
SHA = "a" * 40
REF = "refs/tags/" + TAG
ENV = {"GITHUB_REPOSITORY": REPO, "GITHUB_SHA": SHA, "GITHUB_REF": REF, "GITHUB_EVENT_NAME": "push",
       "GITHUB_REF_NAME": TAG, "GITHUB_RUN_ID": "17", "GITHUB_RUN_ATTEMPT": "2", "GITHUB_REF_PROTECTED": "true"}


class Recovery(unittest.TestCase):
    def setUp(self):
        self.run = {"id": 17, "run_attempt": 2, "head_sha": SHA, "head_branch": TAG, "event": "push",
                    "head_repository": {"full_name": REPO}, "path": ".github/workflows/release.yml",
                    "created_at": "2026-01-02T00:01:00Z"}
        self.original = {**self.run, "run_attempt": 1, "created_at": "2026-01-01T23:59:00Z"}
        self.blobs = {}
        self.items = []
        for name in sorted(inputs.REQUIRED):
            self.add(name, {f"{name}.fixture": name})
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        cwd = os.getcwd()
        self.addCleanup(os.chdir, cwd)
        os.chdir(tmp.name)

    def add(self, name, files):
        stream = io.BytesIO()
        with zipfile.ZipFile(stream, "w") as archive:
            for filename, text in files.items():
                archive.writestr(filename, text)
        index = len(self.blobs) + 1
        payload = stream.getvalue()
        self.blobs[index] = payload
        self.items.append({"id": index, "name": name, "expired": False, "digest": "sha256:" + hashlib.sha256(payload).hexdigest(),
                           "workflow_run": {"id": 17, "head_sha": SHA}})
        return str(index)

    def api(self, path):
        base = f"repos/{REPO}/actions/runs/17/"
        if path == base + f"attempts/{self.run['run_attempt']}":
            return copy.deepcopy(self.run)
        if path == base + "attempts/1":
            return copy.deepcopy(self.original)
        self.assertEqual(path, base + "artifacts?per_page=100")
        return {"total_count": len(self.items), "artifacts": copy.deepcopy(self.items)}

    def download(self, command, *, stdout, check):
        self.assertTrue(check)
        self.assertEqual(command[:2], ["gh", "api"])
        path, artifact_id, suffix = command[-1].rsplit("/", 2)
        self.assertEqual(path, f"repos/{REPO}/actions/artifacts")
        self.assertEqual(suffix, "zip")
        stdout.write(self.blobs[int(artifact_id)])

    def stage(self, require_evidence=False):
        with patch.object(inputs.subprocess, "run", side_effect=self.download), contextlib.redirect_stdout(io.StringIO()) as tick:
            inputs.ReleaseInputs(ENV, self.api).capture(TAG, SHA, Path("stage"), require_evidence)
        self.assertEqual(tick.getvalue(), "released=2026-01-01\n")
        self.assertTrue(Path("validated-changelog/validated-changelog.fixture").is_file())
        return self.add("update-manifest-2", {inputs.CHECKPOINT: Path("stage", inputs.CHECKPOINT).read_text(),
                                              "update.json": '{ "original": true }\n'})

    def on_retry(self):
        self.run["run_attempt"] = 3
        Path("retry").mkdir()
        os.chdir("retry")
        return inputs.ReleaseInputs({**ENV, "GITHUB_RUN_ATTEMPT": "3"}, self.api)

    def test_restore_prior_manifest_and_signature_exactly(self):
        manifest = self.stage()
        signature = self.add("update-manifest-signature-2", {"update.json.minisig": "synthetic signature\n"})
        release = self.on_retry()
        with patch.object(inputs.subprocess, "run", side_effect=self.download):
            release.restore(manifest, TAG, SHA, Path("manifest"), "publish", signature)
        self.assertEqual(Path("manifest/update.json").read_bytes(), b'{ "original": true }\n')
        self.assertEqual(Path("manifest/update.json.minisig").read_bytes(), b"synthetic signature\n")
        self.assertTrue(Path("dist/packages-windows.fixture").is_file())

    def test_untrusted_identity_is_rejected_before_download(self):
        for key, value in (("path", ".github/workflows/validation.yml"), ("event", "pull_request"),
                           ("head_repository", {"full_name": "fork/repository"}), ("head_sha", "b" * 40)):
            with self.subTest(key=key), patch.dict(self.run, {key: value}):
                with self.assertRaisesRegex(ValueError, "original Release run"):
                    inputs.ReleaseInputs(ENV, self.api)

    def test_expired_duplicate_and_foreign_asset_are_rejected(self):
        item = next(item for item in self.items if item["name"] == "packages-android")
        for change in ({"expired": True}, {"workflow_run": {"id": 9, "head_sha": SHA}}):
            with self.subTest(change=change), patch.dict(item, change):
                with self.assertRaisesRegex(ValueError, "invalid or expired"):
                    inputs.ReleaseInputs(ENV, self.api).find(item["name"])
        self.items.append(item.copy())
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            inputs.ReleaseInputs(ENV, self.api).find(item["name"])

    def test_restore_signing_uses_only_the_pinned_manifest_and_dmg(self):
        manifest = self.stage()
        release = self.on_retry()
        with patch.object(inputs.subprocess, "run", side_effect=self.download) as transfer:
            release.restore(manifest, TAG, SHA, Path("manifest"), "sign")
        expected = {manifest, str(release.find("packages-macos")["id"])}
        self.assertEqual({call.args[0][-1].split("/")[-2] for call in transfer.call_args_list}, expected)
        self.assertFalse(Path("dist/packages-windows.fixture").exists())

    def test_capture_requires_candidate_evidence_for_promotions(self):
        with self.assertRaisesRegex(ValueError, "missing or ambiguous.*packages-candidate-evidence"):
            inputs.ReleaseInputs(ENV, self.api).capture(TAG, SHA, Path("stage"), require_evidence=True)

    def test_fresh_build_retry_omits_evidence_from_expired_candidate_reuse(self):
        evidence = self.add("packages-candidate-evidence", {"candidate-manifest.json": "earlier candidate evidence"})
        self.stage(require_evidence=True)
        checkpoint = json.loads(Path("stage", inputs.CHECKPOINT).read_text())
        self.assertEqual(str(checkpoint["groups"]["packages-candidate-evidence"]["id"]), evidence)

        prior_linux = next(item for item in self.items if item["name"] == "packages-linux")
        self.items.remove(prior_linux)
        linux = self.add("packages-linux", {"packages-linux.fixture": "fresh build bytes"})
        release = self.on_retry()
        with patch.object(inputs.subprocess, "run", side_effect=self.download), contextlib.redirect_stdout(io.StringIO()):
            release.capture(TAG, SHA, Path("stage"))
        checkpoint = json.loads(Path("stage", inputs.CHECKPOINT).read_text())
        self.assertEqual(str(checkpoint["groups"]["packages-linux"]["id"]), linux)
        self.assertNotIn("packages-candidate-evidence", checkpoint["groups"])
        self.assertFalse(Path("dist/candidate-manifest.json").exists())

    def test_public_verification_restores_only_checkpoint_signing_records(self):
        manifest = self.stage()
        self.add("signing-status-retired", {"signing-status-macos.fixture": "retired record"})
        package = next(item for item in self.items if item["name"] == "packages-android")
        package["expired"] = True
        release = self.on_retry()
        with patch.object(inputs.subprocess, "run", side_effect=self.download) as transfer:
            release.restore(manifest, TAG, SHA, Path("manifest"), "verify")
        expected = {manifest, *(str(release.find(f"signing-status-{platform}")["id"]) for platform in ("macos", "windows"))}
        self.assertEqual({call.args[0][-1].split("/")[-2] for call in transfer.call_args_list}, expected)
        self.assertEqual(Path("signing-status/signing-status-macos.fixture").read_text(), "signing-status-macos")
        self.assertFalse(Path("dist").exists())

    def test_public_verification_rejects_replaced_signing_record(self):
        manifest = self.stage()
        record = next(item for item in self.items if item["name"] == "signing-status-macos")
        self.items.remove(record)
        self.add("signing-status-macos", {"signing-status-macos.fixture": "new record with the same name"})
        release = self.on_retry()
        with patch.object(inputs.subprocess, "run", side_effect=self.download):
            with self.assertRaisesRegex(ValueError, "retained release artifact changed: signing-status-macos"):
                release.restore(manifest, TAG, SHA, Path("manifest"), "verify")

    def test_retry_rejects_changed_package_identity(self):
        manifest = self.stage()
        item = next(item for item in self.items if item["name"] == "packages-android")
        self.items.remove(item)
        self.add("packages-android", {"packages-android.fixture": "other bytes"})
        release = self.on_retry()
        with patch.object(inputs.subprocess, "run", side_effect=self.download):
            with self.assertRaisesRegex(ValueError, "retained release artifact changed"):
                release.restore(manifest, TAG, SHA, Path("manifest"), "sign")

    def test_retry_rejects_wrong_candidate_and_altered_zip(self):
        manifest = self.stage()
        release = self.on_retry()
        with patch.object(inputs.subprocess, "run", side_effect=self.download):
            with self.assertRaisesRegex(ValueError, "different Release attempt"):
                release.restore(manifest, TAG, "b" * 40, Path("wrong"), "sign")
            self.blobs[int(manifest)] = b"changed manifest archive"
            with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                release.restore(manifest, TAG, SHA, Path("manifest"), "sign")

    def test_published_verification_checks_signature_bytes_and_inventory(self):
        published, retained = Path("published"), Path("retained")
        for directory in (published, retained):
            directory.mkdir()
            (directory / "update.json").write_text("original manifest")
            (directory / "update.json.minisig").write_text("original signature")
        (published / "SHA256SUMS").write_text("verified separately")
        public.check_retained(published, retained)
        (published / "update.json.minisig").write_text("other signature")
        with self.assertRaisesRegex(ValueError, "do not match"):
            public.check_retained(published, retained)


class DevelopmentApproval(unittest.TestCase):
    def test_original_approval_survives_forward_branch_motion_only(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            def git(*args):
                return subprocess.check_output(["git", "-C", tmp, *args], text=True, stderr=subprocess.DEVNULL, timeout=30).strip()

            git("init", "-q")
            git("config", "user.email", "synthetic@example.invalid")
            git("config", "user.name", "Synthetic Release")
            git("commit", "--allow-empty", "-qm", "approved")
            sha = git("rev-parse", "HEAD")
            git("update-ref", inputs.candidate.DEVELOPMENT, sha)
            git("tag", TAG)
            git("remote", "add", "origin", tmp)
            env = {**ENV, "GITHUB_SHA": sha, "ALPHA_RELEASE_SHA": sha}
            seal = root / "seal.json"
            seal.write_text(json.dumps({"schema": "development-package-seal-v1", "repository": REPO, "sha": sha,
                                        "tag": TAG, "run_id": 17, "attempt": 1, "full_validation": "success",
                                        "inputs": {}, "build": {}, "artifacts": {}}))
            with (patch.object(inputs.candidate, "identity", return_value={}),
                  patch.object(inputs.candidate, "build_identity", return_value={}),
                  patch.object(inputs.candidate, "artifact_inventory", return_value={})):
                inputs.candidate.check_development(None, env, root)
                git("commit", "--allow-empty", "-qm", "normal development progress")
                tip = git("rev-parse", "HEAD")
                git("update-ref", inputs.candidate.DEVELOPMENT, tip)
                with self.assertRaisesRegex(ValueError, "initial approval requires"):
                    inputs.candidate.check_development(None, env, root)
                del env["ALPHA_RELEASE_SHA"]
                inputs.candidate.check_development(seal, env, root)
                with self.assertRaisesRegex(ValueError, "mismatched approved"):
                    inputs.candidate.check_development(seal, {**env, "GITHUB_RUN_ID": "18"}, root)
                git("tag", "-f", TAG, tip)
                with self.assertRaisesRegex(ValueError, "tag moved"):
                    inputs.candidate.check_development(seal, env, root)
                git("tag", "-f", TAG, sha)
                git("checkout", "--orphan", "unrelated")
                git("commit", "--allow-empty", "-qm", "rewritten development history")
                git("update-ref", inputs.candidate.DEVELOPMENT, git("rev-parse", "HEAD"))
                with self.assertRaisesRegex(ValueError, "no longer in development history"):
                    inputs.candidate.check_development(seal, env, root)


if __name__ == "__main__":
    unittest.main()
