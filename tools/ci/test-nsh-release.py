#!/usr/bin/env python3
"""Unit and contract tests for tools/ci/nsh-release.py and tools/ci/nsh-release.json."""
import hashlib
import http.client
import importlib.util
import io
import json
import os
from pathlib import Path
import stat
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import urllib.error
import zipfile


ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("nsh_release", Path(__file__).with_name("nsh-release.py"))
nsh_release = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(nsh_release)

SYNTHETIC_COMMIT = "0123456789abcdef0123456789abcdef01234567"
OTHER_COMMIT = "fedcba9876543210fedcba9876543210fedcba98"


def make_tar_gz(path, files, *, symlinks=None):
    with tarfile.open(path, "w:gz") as tar:
        for name, data in files.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))
        for name, target in (symlinks or {}).items():
            info = tarfile.TarInfo(name)
            info.type = tarfile.SYMTYPE
            info.linkname = target
            tar.addfile(info)
    return hashlib.sha256(path.read_bytes()).hexdigest()


def make_zip(path, files, *, symlinks=None):
    with zipfile.ZipFile(path, "w") as zf:
        for name, data in files.items():
            zf.writestr(name, data)
        for name, target in (symlinks or {}).items():
            info = zipfile.ZipInfo(name)
            info.external_attr = (stat.S_IFLNK | 0o777) << 16
            zf.writestr(info, target)
    return hashlib.sha256(path.read_bytes()).hexdigest()


class _FakeResponse:
    def __init__(self, payload):
        self._stream = io.BytesIO(payload)

    def read(self, size=-1):
        return self._stream.read(size)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self._stream.close()


class ManifestValidationTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)

    def write_manifest(self, payload):
        path = self.dir / "nsh-release.json"
        path.write_text(json.dumps(payload), encoding="utf-8")
        return path

    def test_valid_manifest_and_null_commit_fork_disable(self):
        path = self.write_manifest({
            "repository": "example-fork/nsh",
            "tag": None,
            "commit": None,
            "assets": {},
        })
        self.assertIsNone(nsh_release.load_manifest(path))

    def test_rejects_bad_repository_tag_commit_or_sha256(self):
        base = {
            "repository": "longbridge/nsh",
            "tag": "v0.9.0",
            "commit": SYNTHETIC_COMMIT,
            "assets": {
                "cli": {
                    "linux-x86_64": {
                        "name": "nsh-linux-x86_64.tar.gz",
                        "sha256": "a" * 64,
                        "member": "nsh/bin/nsh",
                    }
                }
            },
        }
        self.assertIsNotNone(nsh_release.load_manifest(self.write_manifest(base)))
        for mutated in (
            {**base, "repository": "https://evil.test/a/b"},
            {**base, "repository": "../nsh"},
            {**base, "tag": "../v0.9.0"},
            {**base, "commit": "short"},
            {**base, "assets": {"cli": {"linux-x86_64": {"name": "..", "sha256": "a" * 64, "member": "nsh/bin/nsh"}}}},
            {**base, "assets": {"cli": {"linux-x86_64": {"name": "a.tar.gz", "sha256": "zz", "member": "nsh/bin/nsh"}}}},
            {**base, "assets": {"cli": {"linux-x86_64": {"name": "a.tar.gz", "sha256": "a" * 64, "member": "../escape"}}}},
        ):
            with self.subTest(mutated=mutated):
                with self.assertRaises(ValueError):
                    nsh_release.load_manifest(self.write_manifest(mutated))

    def test_platform_aliases(self):
        self.assertEqual(nsh_release.normalize_platform("Linux-X64"), "linux-x86_64")
        self.assertEqual(nsh_release.normalize_platform("macOS-ARM64"), "macos-arm64")
        self.assertEqual(nsh_release.normalize_platform("Windows-X64"), "windows-x86_64")
        with self.assertRaises(ValueError):
            nsh_release.normalize_platform("Plan9-MIPS")


class FetchTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)

    def _manifest(self, cli_entry, android_entry=None):
        path = self.dir / "nsh-release.json"
        payload = {
            "repository": "longbridge/nsh",
            "tag": "v0.9.0",
            "commit": SYNTHETIC_COMMIT,
            "assets": {"cli": cli_entry},
        }
        if android_entry is not None:
            payload["assets"]["android"] = android_entry
        path.write_text(json.dumps(payload), encoding="utf-8")
        return path

    def test_commit_mismatch_and_disable_env_fall_back_cleanly(self):
        manifest = self._manifest({
            "linux-x86_64": {"name": "nsh-linux-x86_64.tar.gz", "sha256": "a" * 64, "member": "nsh/bin/nsh"},
        })
        dest = self.dir / "out/nsh"
        self.assertFalse(nsh_release.fetch_cli(dest, "linux-x86_64", OTHER_COMMIT, manifest_path=manifest, env={}))
        self.assertFalse(dest.exists())
        self.assertFalse(nsh_release.fetch_cli(
            dest, "linux-x86_64", SYNTHETIC_COMMIT, manifest_path=manifest, env={"IPTV_NSH_RELEASE_DISABLE": "1"}
        ))
        self.assertFalse(nsh_release.fetch_cli(
            dest, "linux-x86_64", SYNTHETIC_COMMIT, manifest_path=manifest, env={"IPTV_ALLOW_NSH_DRIFT": "1"}
        ))

    def test_fetch_cli_tar_gz_verifies_hash_and_extracts_binary(self):
        archive = self.dir / "src.tar.gz"
        digest = make_tar_gz(archive, {"nsh/bin/nsh": b"#!/bin/sh\necho ok\n", "nsh/README.md": b"ignored"})
        manifest = self._manifest({
            "linux-x86_64": {"name": "nsh-linux-x86_64.tar.gz", "sha256": digest, "member": "nsh/bin/nsh"},
        })
        dest = self.dir / "out/nsh"
        with patch.object(nsh_release.urllib.request, "urlopen", return_value=_FakeResponse(archive.read_bytes())):
            self.assertTrue(nsh_release.fetch_cli(dest, "linux-x86_64", SYNTHETIC_COMMIT, manifest_path=manifest, env={}))
        self.assertEqual(dest.read_bytes(), b"#!/bin/sh\necho ok\n")
        if os.name != "nt":
            self.assertTrue(dest.stat().st_mode & stat.S_IXUSR)

    def test_fetch_cli_zip_extracts_windows_binary(self):
        archive = self.dir / "src.zip"
        digest = make_zip(archive, {"nsh/bin/nsh.exe": b"MZ-synthetic", "nsh/README.md": b"ignored"})
        manifest = self._manifest({
            "windows-x86_64": {"name": "nsh-windows-x86_64.zip", "sha256": digest, "member": "nsh/bin/nsh.exe"},
        })
        dest = self.dir / "out/nsh.exe"
        with patch.object(nsh_release.urllib.request, "urlopen", return_value=_FakeResponse(archive.read_bytes())):
            self.assertTrue(nsh_release.fetch_cli(dest, "windows-x86_64", SYNTHETIC_COMMIT, manifest_path=manifest, env={}))
        self.assertEqual(dest.read_bytes(), b"MZ-synthetic")

    def test_fetch_cli_rejects_checksum_mismatch_and_symlinks(self):
        archive = self.dir / "bad.tar.gz"
        make_tar_gz(archive, {"nsh/bin/nsh": b"tampered"})
        manifest = self._manifest({
            "linux-x86_64": {"name": "nsh-linux-x86_64.tar.gz", "sha256": "0" * 64, "member": "nsh/bin/nsh"},
        })
        dest = self.dir / "out/nsh"
        with patch.object(nsh_release.urllib.request, "urlopen", return_value=_FakeResponse(archive.read_bytes())):
            with self.assertRaises(nsh_release.ChecksumError):
                nsh_release.fetch_cli(dest, "linux-x86_64", SYNTHETIC_COMMIT, manifest_path=manifest, env={})
        self.assertFalse(dest.exists())

        symlink_archive = self.dir / "symlink.tar.gz"
        sym_digest = make_tar_gz(symlink_archive, {}, symlinks={"nsh/bin/nsh": "/etc/passwd"})
        sym_manifest = self._manifest({
            "linux-x86_64": {"name": "nsh-linux-x86_64.tar.gz", "sha256": sym_digest, "member": "nsh/bin/nsh"},
        })
        with patch.object(nsh_release.urllib.request, "urlopen", return_value=_FakeResponse(symlink_archive.read_bytes())):
            with self.assertRaises(ValueError):
                nsh_release.fetch_cli(dest, "linux-x86_64", SYNTHETIC_COMMIT, manifest_path=sym_manifest, env={})

        zip_symlink = self.dir / "symlink.zip"
        zip_sym_digest = make_zip(zip_symlink, {}, symlinks={"nsh/bin/nsh.exe": "/etc/passwd"})
        zip_sym_manifest = self._manifest({
            "windows-x86_64": {"name": "nsh-windows-x86_64.zip", "sha256": zip_sym_digest, "member": "nsh/bin/nsh.exe"},
        })
        with patch.object(nsh_release.urllib.request, "urlopen", return_value=_FakeResponse(zip_symlink.read_bytes())):
            with self.assertRaises(ValueError):
                nsh_release.fetch_cli(dest, "windows-x86_64", SYNTHETIC_COMMIT, manifest_path=zip_sym_manifest, env={})

    def test_fetch_android_extracts_requested_abis_only(self):
        archive = self.dir / "android.tar.gz"
        digest = make_tar_gz(archive, {
            "nsh/runtime/android/release/classes.dex": b"dex-bytes",
            "nsh/runtime/android/release/lib/arm64-v8a/libnsh.so": b"arm64-so",
            "nsh/runtime/android/release/lib/armeabi-v7a/libnsh.so": b"armv7-so",
            "nsh/runtime/android/release/lib/x86_64/libnsh.so": b"x86-so",
            "nsh/runtime/android/dev/classes.dex": b"dev-ignored",
        })
        manifest = self._manifest({}, {"name": "nsh-android.tar.gz", "sha256": digest})
        dest_root = self.dir / "android-release"
        with patch.object(nsh_release.urllib.request, "urlopen", return_value=_FakeResponse(archive.read_bytes())):
            self.assertTrue(nsh_release.fetch_android(
                dest_root, ["arm64-v8a", "x86_64"], SYNTHETIC_COMMIT, manifest_path=manifest, env={}
            ))
        self.assertEqual((dest_root / "classes.dex").read_bytes(), b"dex-bytes")
        self.assertEqual((dest_root / "lib/arm64-v8a/libnsh.so").read_bytes(), b"arm64-so")
        self.assertEqual((dest_root / "lib/x86_64/libnsh.so").read_bytes(), b"x86-so")
        self.assertFalse((dest_root / "lib/armeabi-v7a/libnsh.so").exists())

        with self.assertRaises(ValueError):
            nsh_release.extract_android_archive(archive, dest_root, ["mips64"])
        incomplete = self.dir / "android-missing.tar.gz"
        make_tar_gz(incomplete, {"nsh/runtime/android/release/classes.dex": b"dex-bytes"})
        with self.assertRaises(ValueError):
            nsh_release.extract_android_archive(incomplete, dest_root, ["arm64-v8a"])
        sym_android = self.dir / "android-sym.tar.gz"
        make_tar_gz(
            sym_android,
            {"nsh/runtime/android/release/classes.dex": b"dex-bytes"},
            symlinks={"nsh/runtime/android/release/lib/arm64-v8a/libnsh.so": "/etc/passwd"},
        )
        with self.assertRaises(ValueError):
            nsh_release.extract_android_archive(sym_android, dest_root, ["arm64-v8a"])

    def test_cli_main_check_and_fetch_fallback_paths(self):
        archive = self.dir / "android.tar.gz"
        android_digest = make_tar_gz(archive, {
            "nsh/runtime/android/release/classes.dex": b"dex",
            "nsh/runtime/android/release/lib/x86_64/libnsh.so": b"so",
        })
        manifest = self._manifest(
            {"linux-x86_64": {"name": "nsh-linux-x86_64.tar.gz", "sha256": "a" * 64, "member": "nsh/bin/nsh"}},
            {"name": "nsh-android.tar.gz", "sha256": android_digest},
        )
        gh_out = self.dir / "gh-output"
        clean_env = {
            k: v for k, v in os.environ.items()
            if k not in {"IPTV_ALLOW_NSH_DRIFT", "IPTV_NSH_RELEASE_DISABLE"}
        }
        clean_env["GITHUB_OUTPUT"] = str(gh_out)
        with patch.dict(os.environ, clean_env, clear=True):
            rc = nsh_release.main([
                "check-cli", "--platform", "Linux-X64",
                "--nsh-revision", SYNTHETIC_COMMIT, "--manifest", str(manifest), "--github-output",
            ])
        self.assertEqual(rc, 0)
        self.assertEqual(gh_out.read_text(encoding="utf-8").strip(), "available=true")

        gh_out.unlink()
        with patch.dict(os.environ, clean_env, clear=True):
            rc = nsh_release.main([
                "fetch-cli", str(self.dir / "nsh"), "--platform", "Plan9-MIPS",
                "--nsh-revision", SYNTHETIC_COMMIT, "--manifest", str(manifest), "--github-output",
            ])
        self.assertEqual(rc, 0)
        self.assertEqual(gh_out.read_text(encoding="utf-8").strip(), "restored=false")

        for exc in (urllib.error.URLError("offline"), http.client.IncompleteRead(b"partial")):
            gh_out.unlink(missing_ok=True)
            with patch.dict(os.environ, clean_env, clear=True), \
                    patch.object(nsh_release.urllib.request, "urlopen", side_effect=exc):
                rc = nsh_release.main([
                    "fetch-cli", str(self.dir / "nsh"), "--platform", "Linux-X64",
                    "--nsh-revision", SYNTHETIC_COMMIT, "--manifest", str(manifest), "--github-output",
                ])
            self.assertEqual(rc, 0)
            self.assertEqual(gh_out.read_text(encoding="utf-8").strip(), "restored=false")

        gh_out.unlink(missing_ok=True)
        with patch.dict(os.environ, clean_env, clear=True), \
                patch.object(nsh_release.urllib.request, "urlopen", return_value=_FakeResponse(archive.read_bytes())):
            rc = nsh_release.main([
                "fetch-android", str(self.dir / "android-out"), "x86_64",
                "--nsh-revision", SYNTHETIC_COMMIT, "--manifest", str(manifest), "--github-output",
            ])
        self.assertEqual(rc, 0)
        self.assertEqual(gh_out.read_text(encoding="utf-8").strip(), "restored=true")

        gh_out.unlink(missing_ok=True)
        with patch.dict(os.environ, clean_env, clear=True), \
                patch.object(nsh_release.urllib.request, "urlopen", side_effect=http.client.IncompleteRead(b"partial")):
            rc = nsh_release.main([
                "fetch-android", str(self.dir / "android-out-err"), "x86_64",
                "--nsh-revision", SYNTHETIC_COMMIT, "--manifest", str(manifest), "--github-output",
            ])
        self.assertEqual(rc, 0)
        self.assertEqual(gh_out.read_text(encoding="utf-8").strip(), "restored=false")

        with patch.dict(os.environ, clean_env, clear=True), \
                patch.object(nsh_release.urllib.request, "urlopen", side_effect=lambda *_, **__: _FakeResponse(b"wrong")):
            self.assertEqual(nsh_release.main([
                "fetch-cli", str(self.dir / "nsh"), "--platform", "Linux-X64",
                "--nsh-revision", SYNTHETIC_COMMIT, "--manifest", str(manifest), "--github-output",
            ]), 2)
            self.assertEqual(nsh_release.main([
                "fetch-android", str(self.dir / "android-bad"), "x86_64",
                "--nsh-revision", SYNTHETIC_COMMIT, "--manifest", str(manifest), "--github-output",
            ]), 2)


class RepositoryContractTests(unittest.TestCase):
    def test_tracked_manifest_and_ci_wiring(self):
        manifest = nsh_release.load_manifest()
        rev = nsh_release.read_nsh_rev()
        if manifest is not None and manifest["commit"] == rev:
            for plat in ("linux-x86_64", "macos-arm64", "windows-x86_64"):
                self.assertIn(plat, manifest["assets"]["cli"])
            self.assertIn("android", manifest["assets"])
        else:
            self.assertEqual(nsh_release.resolve_cli_asset("linux-x86_64", rev), (None, None))
            self.assertEqual(nsh_release.resolve_android_asset(rev), (None, None))
        nsh_cli_action = (ROOT / ".github/actions/nsh-cli/action.yml").read_text(encoding="utf-8")
        self.assertIn("tools/ci/nsh-release.py fetch-cli", nsh_cli_action)
        self.assertIn("if: inputs.cache == 'true' && github.workflow != 'Release'", nsh_cli_action)
        android_action = (ROOT / ".github/actions/android/action.yml").read_text(encoding="utf-8")
        self.assertIn("tools/ci/nsh-release.py fetch-android", android_action)
        self.assertIn("if: inputs.cache != '' && github.workflow != 'Release'", android_action)
        validation = (ROOT / ".github/workflows/validation.yml").read_text(encoding="utf-8")
        self.assertIn("tools/ci/nsh-release.py check-cli", validation)


if __name__ == "__main__":
    unittest.main()
