#!/usr/bin/env python3
"""Check invalidation boundaries without compiling or downloading the toolchain."""
from contextlib import redirect_stdout
import importlib.util
import io
import json
import os
import re
import subprocess
import tarfile
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    "nsh_tool_key", Path(__file__).with_name("nsh-tool-key.py")
)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
release_spec = importlib.util.spec_from_file_location(
    "nsh_cli_release", Path(__file__).with_name("nsh-cli-release.py")
)
releases = importlib.util.module_from_spec(release_spec)
release_spec.loader.exec_module(releases)


class ToolIdentityTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        previous = os.getcwd()
        os.chdir(self.temp.name)
        self.addCleanup(os.chdir, previous)
        for action in ("nsh-cli", "android"):
            path = Path(f".github/actions/{action}/action.yml")
            path.parent.mkdir(parents=True)
            path.write_text(f"recipe: {action}\n")
        self.versions = {"git": "nsh-commit", "rustc": "rust-version", "java": "java-version"}
        self.sdk = Path(self.temp.name) / "sdk"
        self.build_tools = self.sdk / "build-tools"
        (self.build_tools / "35.0.1").mkdir(parents=True)
        (self.build_tools / "35.0.1/source.properties").write_text("Pkg.Revision=35.0.1\n")
        self.ndk = self.sdk / "ndk/synthetic"
        self.ndk.mkdir(parents=True)
        (self.ndk / "source.properties").write_text("Pkg.Revision=30.0.0\n")
        self.environment = patch.dict(os.environ, {
            "CARGO_HOME": str(Path(self.temp.name) / "cargo-home"),
            "ANDROID_HOME": str(self.sdk),
            "ANDROID_NDK_HOME": str(self.ndk),
        })
        self.environment.start()
        self.addCleanup(self.environment.stop)
        self.commands = patch.object(
            module.subprocess, "check_output",
            side_effect=lambda args, **kwargs: self.versions[args[0]],
        )
        self.command_mock = self.commands.start()
        self.addCleanup(self.commands.stop)

    def test_plan_can_find_the_cli_by_the_same_key_without_checking_out_nsh(self):
        self.versions["git"] = "a" * 40
        self.assertEqual(module.identity("cli"), module.identity("cli", self.versions["git"]))
        with self.assertRaisesRegex(ValueError, "Invalid revision"):
            module.identity("android", self.versions["git"])

    def test_application_changes_do_not_invalidate_tools(self):
        before = [module.identity(kind) for kind in ("cli", "android")]
        Path("Cargo.lock").write_text("different application dependencies\n")
        Path("app.rs").write_text("different application code\n")
        self.assertEqual(before, [module.identity(kind) for kind in ("cli", "android")])

    def test_nsh_and_rust_changes_invalidate_both_tools(self):
        for command in ("git", "rustc"):
            before = [module.identity(kind) for kind in ("cli", "android")]
            self.versions[command] += "-new"
            after = [module.identity(kind) for kind in ("cli", "android")]
            self.assertTrue(all(a != b for a, b in zip(before, after)))

    def test_java_changes_invalidate_only_android(self):
        cli, android = module.identity("cli"), module.identity("android")
        self.versions["java"] += "-new"
        self.assertEqual(cli, module.identity("cli"))
        self.assertNotEqual(android, module.identity("android"))

    def test_new_build_tools_invalidate_only_android(self):
        cli, android = module.identity("cli"), module.identity("android")
        (self.build_tools / "36.0.0").mkdir()
        (self.build_tools / "36.0.0/source.properties").write_text("Pkg.Revision=36.0.0\n")
        self.assertEqual(cli, module.identity("cli"))
        self.assertNotEqual(android, module.identity("android"))

    def test_build_tools_revision_is_part_of_identity(self):
        before = module.identity("android")
        (self.build_tools / "35.0.1/source.properties").write_text("Pkg.Revision=35.0.2\n")
        self.assertNotEqual(before, module.identity("android"))

    def test_missing_build_tools_fail_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            (Path(directory) / "build-tools").mkdir()
            with patch.dict(os.environ, {"ANDROID_HOME": directory}):
                with self.assertRaises(ValueError):
                    module.identity("android")

    def test_recipe_changes_invalidate_the_affected_tool(self):
        cli, android = module.identity("cli"), module.identity("android")
        Path(".github/actions/android/action.yml").write_text("different NDK or ABI\n")
        self.assertEqual(cli, module.identity("cli"))
        self.assertEqual(android, module.identity("android"))
        Path(".github/actions/nsh-cli/action.yml").write_text("different build profile\n")
        self.assertEqual(cli, module.identity("cli"))
        with patch.dict(module.RECIPE_VERSIONS, cli=2):
            self.assertNotEqual(cli, module.identity("cli"))
            self.assertEqual(android, module.identity("android"))
        (self.ndk / "source.properties").write_text("Pkg.Revision=30.0.1\n")
        self.assertNotEqual(android, module.identity("android"))

    def test_compiler_flags_invalidate_tools(self):
        before = module.identity("cli")
        with patch.dict(os.environ, {"RUSTFLAGS": "-C target-cpu=test-cpu"}):
            self.assertNotEqual(before, module.identity("cli"))

    def test_inherited_cargo_config_invalidates_cli(self):
        before = module.identity("cli")
        Path(".cargo").mkdir()
        Path(".cargo/config.toml").write_text('[build]\nrustflags = ["-C", "opt-level=2"]\n')
        self.assertNotEqual(before, module.identity("cli"))

    def test_compiler_probe_uses_the_build_directory(self):
        for kind, directory in (("cli", "."), ("android", "../nsh-patina")):
            module.identity(kind)
            self.command_mock.assert_any_call(["rustc", "-vV"], cwd=directory, text=True)

    def test_additional_cargo_flags_invalidate_tools(self):
        for flag in ("CARGO_BUILD_RUSTFLAGS", "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", "CARGO_PROFILE_RELEASE_DEBUG", "CC_aarch64_linux_android"):
            for kind in ("cli", "android"):
                before = module.identity(kind)
                with patch.dict(os.environ, {flag: "changed"}):
                    self.assertNotEqual(before, module.identity(kind))

    def test_global_cargo_config_invalidates_both_tools(self):
        before = [module.identity(kind) for kind in ("cli", "android")]
        home = Path(os.environ["CARGO_HOME"])
        home.mkdir()
        (home / "config.toml").write_text('[build]\nrustflags = ["-C", "opt-level=2"]\n')
        after = [module.identity(kind) for kind in ("cli", "android")]
        self.assertTrue(all(a != b for a, b in zip(before, after)))

    def test_unknown_tool_is_rejected(self):
        with self.assertRaises(ValueError):
            module.identity("typo")


class IdentityStepTests(unittest.TestCase):
    def test_prepared_tools_can_fall_back_on_a_runner_image_mismatch(self):
        root = Path(__file__).resolve().parents[2]
        text = (root / ".github/actions/nsh-cli/action.yml").read_text()
        identity, restore = text.split("    - uses: actions/download-artifact", 1)
        self.assertIn("inputs.prepared == 'true' || inputs.share == 'true'", identity)
        download = restore.split("    - name: ", 1)[0]
        self.assertIn("github.workflow != 'Release'", download)
        self.assertIn("continue-on-error: true", download)
        self.assertIn("digest-mismatch: error", download)
        install = restore.split("    - name: ", 2)[1]
        self.assertIn("id: prepared\n", install)
        self.assertIn("steps.prepared-download.outcome == 'success'", install)
        self.assertIn("continue-on-error: true", install)
        self.assertIn("steps.prepared.outcome != 'success'", restore)
        smoke = (root / ".github/workflows/android-smoke.yml").read_text()
        self.assertIn("inputs.prepared-linux-tools && !inputs.cold", smoke)

    def test_identity_step_errors_and_canonical_cache_paths(self):
        root = Path(__file__).resolve().parents[2]
        for action in ("nsh-cli", "android"):
            # Execute the actual identity step shell, not a second implementation.
            lines = (root / f".github/actions/{action}/action.yml").read_text().splitlines()
            start = next(i for i, line in enumerate(lines) if "id: identity" in line)
            start = next(i for i in range(start, len(lines)) if lines[i] == "      run: |") + 1
            end = start
            while end < len(lines) and lines[end].startswith("        "):
                end += 1
            script = "\n".join(line[8:] for line in lines[start:end])
            self.assertEqual(
                [line.strip() for line in lines if line.strip().startswith("path: ${{ steps.identity")],
                ["path: ${{ steps.identity.outputs.path }}"] * (3 if action == "nsh-cli" else 2),
            )
            for fake_python in ("exit 1", "echo invalid-key", "exit 0", "echo " + "0" * 64):
                with self.subTest(action=action, fake_python=fake_python):
                    with tempfile.TemporaryDirectory() as directory:
                        executable = Path(directory) / "python3"
                        executable.write_text("#!/bin/sh\n" + fake_python + "\n")
                        executable.chmod(0o755)
                        workspace = Path(directory) / "app"
                        workspace.mkdir()
                        nsh = Path(directory) / "nsh-patina"
                        nsh.mkdir()
                        output = Path(directory) / "output"
                        env = dict(os.environ, PATH=directory + os.pathsep + os.environ["PATH"], GITHUB_OUTPUT=str(output))
                        result = subprocess.run(["bash", "-eo", "pipefail", "-c", script], env=env, cwd=workspace, capture_output=True)
                        if fake_python == "echo " + "0" * 64:
                            self.assertEqual(result.returncode, 0, result.stderr)
                            values = dict(line.split("=", 1) for line in output.read_text().splitlines())
                            suffix = "target/release/nsh" if action == "nsh-cli" else "target/android/release"
                            self.assertEqual(values["path"], str(nsh.resolve() / suffix))
                            self.assertNotIn("..", Path(values["path"]).parts)
                        else:
                            self.assertNotEqual(result.returncode, 0)
                            self.assertFalse(output.exists())


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.source = self.root / "nsh"
        self.source.write_bytes(b"synthetic executable")
        self.key = "a" * 64
        self.platform = "macOS-ARM64"
        self.tag = releases.tag_for(self.platform, self.key)
        self.manifest = self.root / releases.MANIFEST
        self.manifest.write_text(json.dumps({"tag": self.tag, "digest": releases.digest_file(self.source)}))
        self.license = self.root / releases.LICENSE
        self.license.write_bytes(b"synthetic license")
        self.release = {
            "tagName": self.tag,
            "isDraft": False,
            "isImmutable": True,
            "isPrerelease": True,
            "assets": [{"name": asset.name, "state": "uploaded", "size": asset.stat().st_size,
                        "digest": releases.digest_file(asset)} for asset in (self.source, self.manifest, self.license)],
        }

    def download(self, directory, binary=None):
        (directory / "nsh").write_bytes(self.source.read_bytes() if binary is None else binary)
        (directory / releases.MANIFEST).write_bytes(self.manifest.read_bytes())
        (directory / releases.LICENSE).write_bytes(self.license.read_bytes())

    def test_restore_rejects_wrong_bytes_without_replacing_existing_file(self):
        destination = self.root / "bin" / "nsh"
        destination.parent.mkdir()
        destination.write_bytes(b"existing executable")

        def download(*args):
            self.download(Path(args[-1]), b"corrupt executable")
            return subprocess.CompletedProcess(args, 0)

        with patch.object(releases, "lookup", return_value=self.release), patch.object(releases, "gh", side_effect=download):
            with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                releases.restore(self.platform, self.key, destination)
        self.assertEqual(destination.read_bytes(), b"existing executable")

    def test_verified_release_installs_an_executable(self):
        destination = self.root / "bin" / "nsh"

        def command(*args):
            if args[:2] == ("release", "download"):
                self.download(Path(args[-1]))
                return subprocess.CompletedProcess(args, 0)
            self.assertEqual(args[:2], ("attestation", "verify"))
            self.assertIn(releases.SIGNER, args)
            self.assertIn("refs/heads/master", args)
            return subprocess.CompletedProcess(args, 0)

        with patch.object(releases, "lookup", return_value=self.release), patch.object(releases, "gh", side_effect=command):
            self.assertTrue(releases.restore(self.platform, self.key, destination))
        self.assertEqual(destination.read_bytes(), self.source.read_bytes())
        self.assertTrue(os.access(destination, os.X_OK))

    def test_unverified_attestation_prevents_install(self):
        destination = self.root / "bin" / "nsh"

        def command(*args):
            if args[:2] == ("release", "download"):
                self.download(Path(args[-1]))
                return subprocess.CompletedProcess(args, 0)
            return subprocess.CompletedProcess(args, 1)

        with patch.object(releases, "lookup", return_value=self.release), patch.object(releases, "gh", side_effect=command):
            with self.assertRaises(subprocess.CalledProcessError):
                releases.restore(self.platform, self.key, destination)
        self.assertFalse(destination.exists())

    def test_missing_or_mutable_release_cannot_supply_an_executable(self):
        with patch.object(releases, "lookup", return_value=None), patch.object(releases, "gh") as command:
            self.assertFalse(releases.restore(self.platform, self.key, self.root / "bin" / "nsh"))
            command.assert_not_called()
        with self.assertRaises(ValueError):
            releases.asset_digests({**self.release, "isImmutable": False}, self.tag)

    def test_retry_uploads_only_missing_draft_assets_and_publishes_verified_bytes(self):
        draft = {**self.release, "isDraft": True, "isImmutable": False}
        partial = {**draft, "assets": draft["assets"][:1]}
        with (patch.object(releases, "lookup", side_effect=[partial, draft, self.release]),
              patch.object(releases, "gh", return_value=subprocess.CompletedProcess([], 0)) as command):
            releases.publish(self.tag, self.root, "b" * 40)
        self.assertEqual([call.args[:2] for call in command.call_args_list], [("release", "upload"), ("release", "edit")])
        self.assertEqual(command.call_args_list[0].args[3:], (str(self.manifest), str(self.license)))

    def test_retry_replaces_incomplete_or_stale_assets_in_a_draft(self):
        draft = {**self.release, "isDraft": True, "isImmutable": False}
        stale = {**draft, "assets": [
            {**draft["assets"][0], "digest": "sha256:" + "b" * 64},
            {**draft["assets"][1], "state": "starter", "size": 0, "digest": None},
            draft["assets"][2],
        ]}
        with (patch.object(releases, "lookup", side_effect=[stale, draft, self.release]),
              patch.object(releases, "gh", return_value=subprocess.CompletedProcess([], 0)) as command):
            releases.publish(self.tag, self.root, "b" * 40)
        self.assertEqual(command.call_args_list[0].args,
                         ("release", "upload", self.tag, "--clobber", str(self.source), str(self.manifest)))

    def test_windows_cargo_about_artifact_uses_its_own_source_license(self):
        staging = self.root / "staging"
        artifact = staging / f"patina-cargo-about-release-Windows-X64-{self.key}"
        artifact.mkdir(parents=True)
        executable = artifact / "cargo-about.exe"
        executable.write_bytes(b"synthetic windows executable")
        tag = releases.tag_for("Windows-X64", self.key, "cargo-about")
        with (patch.object(releases, "trusted_commit", return_value="b" * 40),
              patch.object(releases, "lookup", return_value=None),
              patch.object(releases, "read_license", return_value=b"license") as read_license):
            self.assertTrue(releases.prepare(staging))
        read_license.assert_called_once_with(releases.CARGO_ABOUT_LICENSE)
        self.assertEqual(json.loads((artifact / releases.MANIFEST).read_text()),
                         {"tag": tag, "digest": releases.digest_file(executable)})

    def test_publisher_requires_archive_checksums_before_attestation(self):
        root = Path(__file__).resolve().parents[2]
        workflow = (root / ".github/workflows/nsh-cli-releases.yml").read_text()
        self.assertEqual(workflow.count("uses: actions/download-artifact@"), 1)
        self.assertEqual(workflow.count("digest-mismatch: error"), 1)
        download = workflow.split("uses: actions/download-artifact@", 1)[1].split("\n      - ", 1)[0]
        # Exact IDs from the listing, never a pattern whose lone match loses its name.
        self.assertNotIn("pattern:", download)
        self.assertIn("artifact-ids: ${{ steps.staged.outputs.ids }}", download)
        self.assertIn("path: ${{ steps.staged.outputs.path }}", download)
        self.assertIn("run-id: ${{ github.event.workflow_run.id }}", download)
        self.assertLess(workflow.index("nsh-cli-release.py select"), workflow.index("uses: actions/download-artifact@"))
        self.assertLess(workflow.index("uses: actions/download-artifact@"), workflow.index("nsh-cli-release.py prepare"))

    def test_publisher_runs_after_any_finished_master_validation(self):
        root = Path(__file__).resolve().parents[2]
        workflow = (root / ".github/workflows/nsh-cli-releases.yml").read_text()
        condition = workflow.split("    if: >-\n", 1)[1].split("    runs-on:", 1)[0]
        self.assertNotIn("conclusion == 'success'", condition)
        listed = condition.split("contains(fromJSON('", 1)[1].split("')", 1)[0]
        self.assertEqual(set(json.loads(listed)), releases.CONCLUSIONS)
        for check in ("github.repository == 'teng-lin/patina-iptv'", "github.event.workflow_run.event == 'push'",
                      "github.event.workflow_run.head_branch == 'master'",
                      "github.event.workflow_run.head_repository.full_name == github.repository"):
            self.assertIn(check, condition)
        # Annotations name the staging jobs; nothing here writes the Actions cache.
        self.assertIn("      checks: read\n", workflow)
        self.assertNotIn("actions/cache", workflow)

    def test_every_staging_upload_is_announced_only_when_it_succeeded(self):
        root = Path(__file__).resolve().parents[2]
        expected = {"nsh-cli": ["stage"], "android": ["stage-arm64-v8a", "stage-armeabi-v7a", "stage-x86_64"],
                    "cargo-tool": ["staged"]}
        for action, uploads in expected.items():
            recipe = (root / f".github/actions/{action}/action.yml").read_text()
            steps = recipe.split("\n    - ")
            staging = [step for step in steps if "uses: actions/upload-artifact@" in step
                       and re.search(r"name: patina-[a-z0-9_-]+?-release-", step)]
            with self.subTest(action=action):
                self.assertEqual([re.search(r"\n      id: (\S+)", step)[1] for step in staging], uploads)
                announces = [step for step in steps if "nsh-cli-release.py announce" in step]
                self.assertEqual(len(announces), 1)
                announce = announces[0]
                self.assertIn("continue-on-error: true", announce)
                self.assertGreater(recipe.index(announce), max(recipe.index(step) for step in staging))
                for upload in uploads:
                    self.assertIn(f"steps.{upload}.outputs.artifact-id", announce)
                    # A failed upload with continue-on-error must not be announced.
                    self.assertIn(f"steps.{upload}.outcome == 'success'", announce)
                if action == "nsh-cli":
                    # The shared CLI is uploaded for every run; announce it only from master pushes.
                    for check in ("github.repository == 'teng-lin/patina-iptv'", "github.event_name == 'push'",
                                  "github.ref == 'refs/heads/master'"):
                        self.assertIn(check, announce)

    def trusted_run(self, **changes):
        return {"id": 42, "event": "push", "status": "completed", "conclusion": "success", "head_branch": "master",
                "path": ".github/workflows/validation.yml",
                "head_repository": {"full_name": releases.REPOSITORY}, "head_sha": "b" * 40} | changes

    def staging_job(self, job_id, *artifacts, conclusion="success", run_id=42, status="completed", title=None):
        """A synthetic Validation job and the notices its announce step printed."""
        job = [job_id, run_id, status, conclusion, f"https://api.github.com/repos/{releases.REPOSITORY}/check-runs/{job_id}"]
        notices = [["notice", title or releases.STAGED_TITLE, f"artifact {artifact_id} {name}"] for artifact_id, name in artifacts]
        return job, notices

    def select(self, listing, run=None, jobs=()):
        event = self.root / "event.json"
        event.write_text(json.dumps({"workflow_run": run or self.trusted_run()}))
        annotations = {job[0]: notices for job, notices in jobs}
        calls = []

        def command(args, **kwargs):
            self.assertEqual(args[:3], ["gh", "api", "--paginate"])
            endpoint = args[3]
            calls.append(endpoint)
            if endpoint.endswith("/artifacts?per_page=100"):
                rows = [item if len(item) == 3 else [*item, 42] for item in listing]
            elif "/jobs?filter=all&" in endpoint:
                rows = [job for job, _ in jobs]
            else:
                job_id = int(endpoint.split("/check-runs/", 1)[1].split("/", 1)[0])
                rows = annotations[job_id]
            return subprocess.CompletedProcess(args, 0, stdout="".join(json.dumps(row) + "\n" for row in rows))

        with (patch.dict(os.environ, GITHUB_REPOSITORY=releases.REPOSITORY, GITHUB_REF="refs/heads/master",
                         GITHUB_EVENT_NAME="workflow_run", GITHUB_EVENT_PATH=str(event)),
              patch.object(releases.subprocess, "run", side_effect=command), redirect_stdout(io.StringIO())):
            return releases.select(self.root / "staging"), calls

    def test_a_lone_staged_artifact_is_downloaded_into_its_named_directory(self):
        name = f"patina-cargo-about-release-Windows-X64-{self.key}"
        (ids, path), calls = self.select([[7, "release-candidate"], [8, name]], jobs=[self.staging_job(301, (8, name))])
        self.assertEqual((ids, path), ("8", self.root / "staging" / name))
        self.assertIn(f"repos/{releases.REPOSITORY}/actions/runs/42/artifacts?per_page=100", calls)
        self.assertIn(f"repos/{releases.REPOSITORY}/actions/runs/42/jobs?filter=all&per_page=100", calls)
        self.assertIn(f"repos/{releases.REPOSITORY}/check-runs/301/annotations?per_page=100", calls)

    def test_several_staged_artifacts_use_their_own_directories_and_latest_copies(self):
        about = f"patina-cargo-about-release-Windows-X64-{self.key}"
        cli = f"patina-nsh-cli-release-{self.platform}-{self.key}"
        jobs = [self.staging_job(301, (9, about), (5, about)), self.staging_job(302, (3, cli))]
        (ids, path), _ = self.select([[9, about], [3, cli], [5, about], [4, f"patina-cargo-about-{self.key}"]], jobs=jobs)
        self.assertEqual((ids, path), ("9,3", self.root / "staging"))
        self.assertEqual(self.select([])[0], ("", self.root / "staging"))

    def test_every_staged_tool_kind_is_selected_from_whichever_jobs_staged_it(self):
        names = [f"patina-nsh-cli-release-Linux-X64-{self.key}", f"patina-nsh-cli-release-macOS-ARM64-{self.key}",
                 f"patina-cargo-about-release-Windows-X64-{self.key}"]
        names += [f"patina-nsh-android-{abi}-release-Linux-X64-{self.key}" for abi in ("arm64-v8a", "armeabi-v7a", "x86_64")]
        listing = [[100 + index, name] for index, name in enumerate(names)]
        # One job can stage several runtimes; each other tool has its own job.
        jobs = [self.staging_job(300 + index, (100 + index, name)) for index, name in enumerate(names[:3])]
        jobs.append(self.staging_job(310, *((100 + index, names[index]) for index in range(3, 6))))
        (ids, _), _ = self.select(listing, jobs=jobs)
        self.assertEqual(sorted(ids.split(",")), sorted(str(100 + index) for index in range(6)))
        # A run that staged only the macOS CLI publishes only that.
        (ids, path), _ = self.select(listing[1:2], jobs=jobs[1:2])
        self.assertEqual((ids, path), ("101", self.root / "staging" / names[1]))

    def test_a_failed_or_cancelled_run_publishes_what_its_succeeded_staging_jobs_staged(self):
        cli = f"patina-nsh-cli-release-Linux-X64-{self.key}"
        runtime = f"patina-nsh-android-x86_64-release-Linux-X64-{self.key}"
        # The macOS package job failed in an unrelated later step.
        jobs = [self.staging_job(301, (3, cli)), self.staging_job(302, (4, runtime)),
                self.staging_job(303, conclusion="failure")]
        for conclusion in ("success", "failure", "cancelled"):
            with self.subTest(conclusion=conclusion):
                (ids, path), _ = self.select([[3, cli], [4, runtime]], self.trusted_run(conclusion=conclusion), jobs)
                self.assertEqual((ids, path), ("4,3", self.root / "staging"))

    def test_artifacts_without_a_succeeded_staging_job_are_not_published(self):
        cli = f"patina-nsh-cli-release-Linux-X64-{self.key}"
        mac = f"patina-nsh-cli-release-macOS-ARM64-{self.key}"
        cases = {
            "failed staging job": [self.staging_job(301, (3, cli), conclusion="failure")],
            "cancelled staging job": [self.staging_job(301, (3, cli), conclusion="cancelled")],
            "unfinished staging job": [self.staging_job(301, (3, cli), status="in_progress", conclusion=None)],
            "job from another run": [self.staging_job(301, (3, cli), run_id=41)],
            "never announced": [self.staging_job(301)],
            "announced a different artifact": [self.staging_job(301, (4, cli))],
            "announced a different name": [self.staging_job(301, (3, mac))],
            "other notice": [self.staging_job(301, (3, cli), title="Unrelated notice")],
        }
        for case, jobs in cases.items():
            with self.subTest(case=case):
                self.assertEqual(self.select([[3, cli]], jobs=jobs)[0], ("", self.root / "staging"))
        # An overwritten copy from a re-run that failed replaces the announced one.
        jobs = [self.staging_job(301, (3, cli)), self.staging_job(302, (5, cli), conclusion="failure")]
        self.assertEqual(self.select([[5, cli]], jobs=jobs)[0], ("", self.root / "staging"))
        # Artifacts of another run are never chosen, even if a job names them.
        self.assertEqual(self.select([[3, cli, 41]], jobs=[self.staging_job(301, (3, cli))])[0], ("", self.root / "staging"))

    def test_only_one_artifact_of_a_partially_staged_job_is_published(self):
        arm64 = f"patina-nsh-android-arm64-v8a-release-Linux-X64-{self.key}"
        armv7 = f"patina-nsh-android-armeabi-v7a-release-Linux-X64-{self.key}"
        # The armeabi-v7a upload failed, so only arm64-v8a was announced; a
        # leftover artifact with the other name stays unpublished.
        (ids, path), _ = self.select([[3, arm64], [4, armv7]], jobs=[self.staging_job(301, (3, arm64))])
        self.assertEqual((ids, path), ("3", self.root / "staging" / arm64))

    def test_job_metadata_must_name_its_own_check_run(self):
        cli = f"patina-nsh-cli-release-Linux-X64-{self.key}"
        job, notices = self.staging_job(301, (3, cli))
        job[4] = "https://api.github.com/repos/fork/patina-iptv/check-runs/301"
        with self.assertRaisesRegex(ValueError, "Invalid Validation job metadata"):
            self.select([[3, cli]], jobs=[(job, notices)])

    def test_selection_requires_a_trusted_master_validation(self):
        for incorrect in ({"event": "pull_request"}, {"event": "workflow_dispatch"}, {"event": "merge_group"},
                          {"event": "schedule"}, {"head_branch": "feature"},
                          {"head_repository": {"full_name": "fork/patina-iptv"}},
                          {"path": ".github/workflows/other.yml"}, {"status": "in_progress"},
                          {"conclusion": "startup_failure"}, {"conclusion": "action_required"},
                          {"conclusion": "skipped"}, {"conclusion": None}, {"head_sha": "main"}):
            with self.subTest(incorrect=incorrect):
                with self.assertRaises(ValueError):
                    self.select([], self.trusted_run(**incorrect))
        trusted = {"GITHUB_REPOSITORY": releases.REPOSITORY, "GITHUB_REF": "refs/heads/master",
                   "GITHUB_EVENT_NAME": "workflow_run", "GITHUB_EVENT_PATH": str(self.root / "missing.json")}
        for variable, value in (("GITHUB_REPOSITORY", "fork/patina-iptv"), ("GITHUB_REF", "refs/pull/1/merge"),
                                ("GITHUB_EVENT_NAME", "pull_request_target")):
            with self.subTest(variable=variable), patch.dict(os.environ, trusted | {variable: value}):
                with self.assertRaisesRegex(ValueError, "trusted master Validation run"):
                    releases.trusted_run()

    def test_announce_prints_one_notice_per_uploaded_artifact(self):
        cli = f"patina-nsh-cli-release-Linux-X64-{self.key}"
        runtime = f"patina-nsh-android-x86_64-release-Linux-X64-{self.key}"
        output = io.StringIO()
        with redirect_stdout(output):
            releases.announce(["", f"patina-nsh-android-arm64-v8a-release-Linux-X64-{self.key}", "12", cli, "13", runtime])
        self.assertEqual(output.getvalue().splitlines(), [
            f"::notice title={releases.STAGED_TITLE}::artifact 12 {cli}",
            f"::notice title={releases.STAGED_TITLE}::artifact 13 {runtime}"])
        for pairs in (["12"], ["0", cli], ["x", cli], ["12", "release-candidate"], ["12", cli + " extra"]):
            with self.subTest(pairs=pairs), redirect_stdout(io.StringIO()):
                with self.assertRaises(ValueError):
                    releases.announce(pairs)

    def test_an_already_published_release_is_verified_and_skipped(self):
        staging = self.root / "staging"
        artifact = staging / f"patina-nsh-cli-release-{self.platform}-{self.key}"
        artifact.mkdir(parents=True)
        (artifact / "nsh").write_bytes(b"another build of the same key")
        with (patch.object(releases, "trusted_commit", return_value="b" * 40),
              patch.object(releases, "lookup", return_value=self.release),
              patch.object(releases, "upstream_license") as license_fetch):
            self.assertFalse(releases.prepare(staging))
        license_fetch.assert_not_called()
        self.assertFalse((artifact / releases.MANIFEST).exists())
        # A second master run that staged the same key never replaces the release.
        with (patch.object(releases, "lookup", return_value=self.release),
              patch.object(releases, "gh") as command):
            releases.publish(self.tag, self.root, "c" * 40)
        command.assert_not_called()
        # Published bytes that no longer match the immutable metadata are an error.
        with patch.object(releases, "lookup", return_value={**self.release, "isImmutable": False}):
            with self.assertRaises(ValueError):
                releases.prepare(staging)

    def test_a_flattened_artifact_fails_instead_of_publishing_nothing(self):
        staging = self.root / "staging"
        staging.mkdir()
        (staging / "cargo-about.exe").write_bytes(b"synthetic windows executable")
        with patch.object(releases, "trusted_commit", return_value="b" * 40):
            with self.assertRaisesRegex(ValueError, "Invalid staged CI tool artifact: cargo-about.exe"):
                releases.prepare(staging)
        self.assertEqual(list(releases.staged(self.root / "missing")), [])

    def test_prepare_reports_tag_filename_and_size_for_invalid_executables(self):
        staging = self.root / "staging"
        artifact = staging / f"patina-nsh-cli-release-{self.platform}-{self.key}"
        artifact.mkdir(parents=True)
        with (patch.object(releases, "trusted_commit", return_value="b" * 40),
              patch.object(releases, "lookup", return_value=None),
              patch.object(releases, "upstream_license", return_value=b"license")):
            with self.assertRaisesRegex(ValueError, rf"{re.escape(self.tag)}: missing nsh"):
                releases.prepare(staging)
            executable = artifact / "nsh"
            executable.write_bytes(b"")
            with self.assertRaisesRegex(ValueError, rf"{re.escape(self.tag)}: nsh size 0 bytes \(limit {releases.ASSET_LIMIT}\)"):
                releases.prepare(staging)
            executable.write_bytes(b"0123456789a")
            with patch.object(releases, "ASSET_LIMIT", 10):
                with self.assertRaisesRegex(ValueError, rf"{re.escape(self.tag)}: nsh size 11 bytes \(limit 10\)"):
                    releases.prepare(staging)

    def test_asset_limit_accommodates_nsh_cli_binaries_over_128_mib(self):
        self.assertGreaterEqual(releases.ASSET_LIMIT, 256 * 1024 * 1024)
        large_release = {
            **self.release,
            "assets": [
                {**self.release["assets"][0], "size": 142_314_696},
                *self.release["assets"][1:],
            ],
        }
        self.assertEqual(releases.asset_digests(large_release, self.tag),
                         {asset["name"]: asset["digest"] for asset in self.release["assets"]})
        oversized_release = {
            **self.release,
            "assets": [
                {**self.release["assets"][0], "size": releases.ASSET_LIMIT + 1},
                *self.release["assets"][1:],
            ],
        }
        with self.assertRaisesRegex(ValueError, "CI tool asset metadata is invalid"):
            releases.asset_digests(oversized_release, self.tag)

    def test_one_failed_release_does_not_block_other_staged_tools(self):
        artifacts = [("failed", self.root / "failed"), ("next", self.root / "next")]
        for _, directory in artifacts:
            directory.mkdir()
            (directory / releases.MANIFEST).touch()
        with (patch.object(releases, "trusted_commit", return_value="b" * 40),
              patch.object(releases, "staged", return_value=artifacts),
              patch.object(releases, "publish", side_effect=[ValueError(), None]) as publish):
            with self.assertRaisesRegex(RuntimeError, "Tool releases still pending: failed"):
                releases.publish_staged(self.root)
        self.assertEqual(publish.call_count, 2)

    def test_failed_gh_create_reports_command_status_and_stderr(self):
        output = io.StringIO()

        def command(args, **kwargs):
            self.assertTrue(kwargs["capture_output"])
            if args[1:3] == ["release", "view"]:
                return subprocess.CompletedProcess(args, 1, stderr="release not found")
            self.assertEqual(args[1:3], ["release", "create"])
            return subprocess.CompletedProcess(args, 1, stderr="HTTP 422: synthetic validation failure\nsecond line")

        with (patch.object(releases, "trusted_commit", return_value="b" * 40),
              patch.object(releases, "staged", return_value=[(self.tag, self.root)]),
              patch.object(releases.subprocess, "run", side_effect=command), redirect_stdout(output)):
            with self.assertRaisesRegex(RuntimeError, "Tool releases still pending"):
                releases.publish_staged(self.root)
        message = output.getvalue()
        self.assertIn(f"gh release create {self.tag} --draft", message)
        self.assertIn("exit code 1", message)
        self.assertIn("HTTP 422: synthetic validation failure%0Asecond line", message)

    def test_failed_gh_restore_reports_diagnostics_and_keeps_cache_fallback(self):
        output = io.StringIO()
        result = self.root / "output"

        def command(args, **kwargs):
            return subprocess.CompletedProcess(args, 4, stderr="HTTP 403: synthetic-token denied")

        with (patch.dict(os.environ, GH_TOKEN="synthetic-token", GITHUB_OUTPUT=str(result)),
              patch("sys.argv", ["nsh-cli-release.py", "restore", self.platform, self.key, str(self.root / "bin/nsh")]),
              patch.object(releases.subprocess, "run", side_effect=command), redirect_stdout(output)):
            releases.main()
        message = output.getvalue()
        self.assertIn(f"gh release view {self.tag}", message)
        self.assertIn("exit code 4", message)
        self.assertIn("HTTP 403: *** denied", message)
        self.assertNotIn("synthetic-token", message)
        self.assertIn("trying the cache", message)
        self.assertEqual(result.read_text(), "restored=false\n")

    def test_publish_uses_only_artifacts_from_a_trusted_master_validation(self):
        staging = self.root / "staging"
        artifact = staging / f"patina-nsh-cli-release-{self.platform}-{self.key}"
        artifact.mkdir(parents=True)
        self.download(artifact)
        event = self.root / "event.json"
        run = {"event": "push", "status": "completed", "conclusion": "failure", "head_branch": "master",
               "path": ".github/workflows/validation.yml",
               "head_repository": {"full_name": releases.REPOSITORY}, "head_sha": "b" * 40}
        with (patch.dict(os.environ, GITHUB_REPOSITORY=releases.REPOSITORY, GITHUB_REF="refs/heads/master",
                         GITHUB_EVENT_NAME="workflow_run", GITHUB_EVENT_PATH=str(event)),
              patch.object(releases, "publish") as publish,
              patch.object(releases, "lookup", return_value=None),
              patch.object(releases, "upstream_license", return_value=self.license.read_bytes()) as license_fetch):
            for incorrect in ({"event": "pull_request"}, {"event": "workflow_dispatch"}, {"status": "in_progress"},
                              {"conclusion": "startup_failure"}, {"head_repository": {"full_name": "fork/patina-iptv"}}):
                event.write_text(json.dumps({"workflow_run": run | incorrect}))
                with self.assertRaises(ValueError):
                    releases.publish_staged(staging)
            publish.assert_not_called()
            event.write_text(json.dumps({"workflow_run": run}))
            self.assertTrue(releases.prepare(staging))
            license_fetch.assert_called_once_with(run["head_sha"])
            self.assertEqual(json.loads((artifact / releases.MANIFEST).read_text()), json.loads(self.manifest.read_text()))
            releases.publish_staged(staging)
            publish.assert_called_once_with(self.tag, artifact, run["head_sha"])


class AndroidBundleTests(unittest.TestCase):
    def test_bundle_only_installs_the_requested_abi_and_rejects_other_entries(self):
        bundle_spec = importlib.util.spec_from_file_location(
            'bundle', Path(__file__).with_name('nsh-android-bundle.py'))
        bundle = importlib.util.module_from_spec(bundle_spec)
        bundle_spec.loader.exec_module(bundle)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / 'source'
            for name in bundle.entries('x86_64'):
                path = source / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(f'synthetic {name}'.encode())
            archive = root / 'runtime.tar.gz'
            bundle.pack(source, 'x86_64', archive)
            first = archive.read_bytes()
            for name in bundle.entries('x86_64'):
                os.utime(source / name, (1234567890, 1234567890))
            bundle.pack(source, 'x86_64', archive)
            self.assertEqual(first, archive.read_bytes())
            output = root / 'restored'
            with self.assertRaisesRegex(ValueError, 'requested ABI'):
                bundle.unpack(output, 'arm64-v8a', archive)
            bundle.unpack(output, 'x86_64', archive)
            for name in bundle.entries('x86_64'):
                self.assertEqual((source / name).read_bytes(), (output / name).read_bytes())
            with tarfile.open(archive, 'w:gz') as staged:
                staged.add(source / 'classes.jar', arcname='../outside')
            with self.assertRaisesRegex(ValueError, 'requested ABI'):
                bundle.unpack(output, 'x86_64', archive)
            self.assertFalse((root / 'outside').exists())


if __name__ == "__main__":
    unittest.main()
