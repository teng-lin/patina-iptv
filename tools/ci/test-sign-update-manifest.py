#!/usr/bin/env python3
"""The signed update manifest: its format, signer, workflow steps and fixtures.

Every signature this signer writes must also pass the reference `minisign -V`.
CI installs the pinned minisign and sets PATINA_MINISIGN, and there a missing
binary fails the run; only a local run without minisign skips those checks.

`--write-fixtures` regenerates the synthetic fixtures the Rust verifier tests
read (crates/iptv-runtime/tests/fixtures/update-manifest), which this test
otherwise requires to be byte-for-byte what the signer writes.
"""
import argparse
import base64
import contextlib
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).parent))
import update_manifest as manifest  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = Path(__file__).with_name("sign-update-manifest.py")
FIXTURES = ROOT / "crates/iptv-runtime/tests/fixtures/update-manifest"
REPOSITORY = "teng-lin/patina-iptv"


def module(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), Path(__file__).with_name(name + ".py"))
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


def minisign():
    found = os.environ.get("PATINA_MINISIGN") or shutil.which("minisign")
    if found:
        return found
    if os.environ.get("CI") or os.environ.get("PATINA_MINISIGN") is not None:
        raise AssertionError("CI must install the pinned minisign (sign-update-manifest.py install-minisign)")
    return None


def synthetic_key(label):
    """A deterministic synthetic key: (key id, seed). Never a real key."""
    digest = hashlib.sha256(f"patina synthetic update key {label}".encode()).digest()
    return digest[:8], hashlib.sha256(digest).digest()


def public(label):
    key_id, seed = synthetic_key(label)
    return key_id, manifest.ed25519_public(seed)


def legacy_sign(data, key_id, seed, comment):
    """A non-prehashed (`Ed`) signature, which the app must refuse."""
    signature = manifest.ed25519_sign(seed, data)
    return ("untrusted comment: legacy\n" + base64.b64encode(b"Ed" + key_id + signature).decode() + "\n"
            + f"trusted comment: {comment}\n"
            + base64.b64encode(manifest.ed25519_sign(seed, signature + comment.encode())).decode() + "\n")


def release(version, platforms=("android", "windows", "macos", "linux")):
    """A synthetic release whose packages are all the bytes b"synthetic"."""
    digest = hashlib.sha256(b"synthetic").hexdigest()
    base = f"https://github.com/{REPOSITORY}/releases"
    packages = []
    for platform, kind, suffix, architectures, minimum in manifest.update_packages.formats():
        if platform not in platforms:
            continue
        entry = {"platform": platform, "format": kind, "architectures": architectures, "minimum": minimum,
                 "url": f"{base}/download/v{version}/Patina-{version}-{suffix}", "length": 9, "sha256": digest}
        if platform == "android":
            entry.update(versionCode=manifest.android_version_code(version), signing="apk")
        elif platform in ("macos", "windows"):
            entry["signing"] = "preview"
        packages.append(entry)
    return manifest.validate({
        "schema": 1, "purpose": manifest.PURPOSE, "source": "github-release", "version": version,
        "tag": f"v{version}", "commit": "a" * 40, "released": "2026-12-01",
        "notes": f"{base}/tag/v{version}",
        "summary": f"Synthetic release {version}.\n\n• Playback starts sooner.\n• Guide rows keep their focus.",
        "packages": packages,
    }, REPOSITORY)


def synthetic_appimage(version):
    """Bytes with the header the AppImage replacement checks (a 64-bit
    little-endian ELF, AppImage type 2, x86-64), then a synthetic body."""
    header = bytearray(20)
    header[0:6] = b"\x7fELF\x02\x01"
    header[8:11] = b"AI\x02"
    header[18:20] = bytes([62, 0])
    return bytes(header) + f"synthetic AppImage {version}\n".encode()


def with_appimage(value, image):
    """`value` with its AppImage package naming `image`'s length and digest."""
    for package in value["packages"]:
        if package["format"] == "appimage":
            package.update(length=len(image), sha256=hashlib.sha256(image).hexdigest())
    return manifest.validate(value, REPOSITORY)


def fixtures():
    current, successor, unknown = synthetic_key("current"), synthetic_key("successor"), synthetic_key("unknown")
    older, newer = manifest.encode(release("9.8.7")), manifest.encode(release("9.8.8", ("android",)))
    beta = manifest.encode(release("9.9.0-beta.1", ("android",)))
    image = synthetic_appimage("9.8.7")
    appimage = manifest.encode(with_appimage(release("9.8.7"), image))
    files = {
        # Signed bytes: a checkout that converts line endings (Windows) would
        # break every signature, so git keeps these files byte for byte.
        ".gitattributes": "# Signed bytes: a line-ending conversion on checkout would break every signature.\n* -text\n",
        "keys.txt": "# Synthetic test keys: the current key, then its successor.\n"
                    + "".join(manifest.public_key_line(key_id, manifest.ed25519_public(seed)) + "\n"
                              for key_id, seed in (current, successor)),
        "9.8.7.json": older,
        "9.8.7.json.minisig": manifest.sign(older, *current, manifest.trusted_comment("9.8.7")),
        "9.8.8.json": newer,
        # A planned rotation: the successor key signs the next release.
        "9.8.8.json.minisig": manifest.sign(newer, *successor, manifest.trusted_comment("9.8.8")),
        "9.9.0-beta.1.json": beta,
        "9.9.0-beta.1.json.minisig": manifest.sign(beta, *current, manifest.trusted_comment("9.9.0-beta.1")),
        "9.8.7.legacy.minisig": legacy_sign(older, *current, manifest.trusted_comment("9.8.7")),
        "9.8.7.other-version.minisig": manifest.sign(older, *current, manifest.trusted_comment("9.8.8")),
        "9.8.7.other-purpose.minisig": manifest.sign(older, *current, "patina-sparkle-appcast v1 9.8.7"),
        "9.8.7.unknown-key.minisig": manifest.sign(older, *unknown, manifest.trusted_comment("9.8.7")),
        # 9.8.7 whose AppImage is a synthetic image an update can replace
        # the running one with.
        "9.8.7.appimage.json": appimage,
        "9.8.7.appimage.json.minisig": manifest.sign(appimage, *current, manifest.trusted_comment("9.8.7")),
        "Patina-9.8.7-linux-x86_64.AppImage": image,
    }
    return {name: value.encode() if isinstance(value, str) else value for name, value in files.items()}


class Ed25519(unittest.TestCase):
    def test_rfc_8032_test_vectors(self):
        # RFC 8032 section 7.1, tests 1 and 2.
        for seed, public_key, message, signature in (
                ("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
                 "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a", "",
                 "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"),
                ("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb",
                 "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c", "72",
                 "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00")):
            seed, message = bytes.fromhex(seed), bytes.fromhex(message)
            self.assertEqual(manifest.ed25519_public(seed).hex(), public_key)
            self.assertEqual(manifest.ed25519_sign(seed, message).hex(), signature)
            self.assertTrue(manifest.ed25519_verify(bytes.fromhex(public_key), message, bytes.fromhex(signature)))
            self.assertFalse(manifest.ed25519_verify(bytes.fromhex(public_key), message + b"x", bytes.fromhex(signature)))


class Signatures(unittest.TestCase):
    def setUp(self):
        self.key = synthetic_key("current")
        self.keys = [public("current")]
        self.data = manifest.encode(release("9.8.7"))
        self.signature = manifest.sign(self.data, *self.key, manifest.trusted_comment("9.8.7"))

    def test_a_signature_verifies_with_its_exact_trusted_comment(self):
        self.assertEqual(manifest.check_signed(self.data, self.signature, self.keys)["version"], "9.8.7")
        self.assertEqual(manifest.verify(self.data, self.signature, self.keys), "patina-update-manifest v1 9.8.7")

    def test_every_alteration_is_refused(self):
        lines = self.signature.splitlines()
        other = manifest.sign(self.data, *synthetic_key("unknown"), manifest.trusted_comment("9.8.7"))
        cases = {
            "wrong key": (self.data, other, self.keys),
            "no key": (self.data, self.signature, []),
            "tampered manifest": (self.data.replace(b"9.8.7", b"9.8.9", 1), self.signature, self.keys),
            "tampered digest": (self.data.replace(hashlib.sha256(b"synthetic").hexdigest().encode(), b"0" * 64),
                                self.signature, self.keys),
            "edited trusted comment": (self.data, "\n".join([*lines[:2], "trusted comment: patina-update-manifest v1 9.9.9",
                                                             lines[3]]) + "\n", self.keys),
            "legacy": (self.data, legacy_sign(self.data, *self.key, manifest.trusted_comment("9.8.7")), self.keys),
            "other version": (self.data, manifest.sign(self.data, *self.key, manifest.trusted_comment("9.8.8")), self.keys),
            "other purpose": (self.data, manifest.sign(self.data, *self.key, "something v1 9.8.7"), self.keys),
            "truncated": (self.data, "\n".join(lines[:3]), self.keys),
        }
        for name, (data, signature, keys) in cases.items():
            with self.subTest(name), self.assertRaises((manifest.SignatureError, ValueError)):
                manifest.check_signed(data, signature, keys)

    def test_the_successor_key_verifies_once_listed(self):
        signature = manifest.sign(self.data, *synthetic_key("successor"), manifest.trusted_comment("9.8.7"))
        with self.assertRaises(manifest.SignatureError):
            manifest.check_signed(self.data, signature, self.keys)
        manifest.check_signed(self.data, signature, [*self.keys, public("successor")])

    def test_key_files(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "keys.txt"
            path.write_text("# only comments\n\n")
            self.assertEqual(manifest.read_keys(path), [])
            line = manifest.public_key_line(*public("current"))
            path.write_text(f"# current\n{line}\n")
            self.assertEqual(manifest.read_keys(path), [public("current")])
            for text in (f"{line}\n{line}\n", "\n".join(manifest.public_key_line(*public(n)) for n in "abc"), "RWQ=\n"):
                path.write_text(text)
                with self.subTest(text), self.assertRaises(manifest.SignatureError):
                    manifest.read_keys(path)
        # The committed file parses, and holds at most the current key and its successor.
        self.assertLessEqual(len(manifest.read_keys()), 2)

    def test_secret_keys(self):
        key_id, seed = self.key
        text = manifest.secret_key_text(key_id, seed)
        self.assertEqual(manifest.parse_secret_key(text), (key_id, seed))
        data = bytearray(base64.b64decode(text.splitlines()[1]))
        encrypted = bytearray(data)
        encrypted[2:4] = b"Sc"
        corrupted = bytearray(data)
        corrupted[100] ^= 1
        for name, value in (("encrypted", encrypted), ("corrupted", corrupted)):
            with self.subTest(name), self.assertRaises(manifest.SignatureError):
                manifest.parse_secret_key(base64.b64encode(value).decode())
        for text in ("", "untrusted comment: x\n", "RWQ=\n"):
            with self.subTest(text), self.assertRaises(manifest.SignatureError):
                manifest.parse_secret_key(text)

    def test_the_reference_minisign_accepts_what_this_signer_writes_and_the_reverse(self):
        binary = minisign()
        if binary is None:
            self.skipTest("minisign is not installed (CI always installs the pinned release)")
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            (work / "update.json").write_bytes(self.data)
            (work / "update.json.minisig").write_text(self.signature)
            (work / "key.pub").write_text("untrusted comment: synthetic\n" + manifest.public_key_line(*self.keys[0]) + "\n")
            result = subprocess.run([binary, "-V", "-p", str(work / "key.pub"), "-m", str(work / "update.json")],
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("patina-update-manifest v1 9.8.7", result.stdout)
            # A key minisign generates signs what this verifier accepts, and the reverse.
            subprocess.run([binary, "-G", "-W", "-p", str(work / "made.pub"), "-s", str(work / "made.key")],
                           check=True, capture_output=True)
            made = manifest.parse_public_key((work / "made.pub").read_text().splitlines()[1])
            self.assertEqual(manifest.parse_secret_key((work / "made.key").read_text())[0], made[0])
            subprocess.run([binary, "-S", "-s", str(work / "made.key"), "-m", str(work / "update.json"),
                            "-x", str(work / "made.minisig"), "-t", manifest.trusted_comment("9.8.7")],
                           check=True, capture_output=True, stdin=subprocess.DEVNULL)
            self.assertEqual(manifest.check_signed(self.data, (work / "made.minisig").read_text(), [made])["tag"], "v9.8.7")


class Records(unittest.TestCase):
    def test_validation_refuses_what_the_app_refuses(self):
        valid = release("9.8.7")
        manifest.validate(valid, REPOSITORY)
        cases = [
            ("purpose", "other"), ("schema", 2), ("version", "9.8"), ("tag", "v9.8.8"), ("commit", "a" * 39),
            ("released", "2026-13-01"), ("released", "1 Dec 2026"), ("summary", "x" * 601), ("summary", None),
            ("notes", "https://example.invalid/tag/v9.8.7"), ("packages", []),
        ]
        for field, value in cases:
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                manifest.validate({**valid, field: value})
        with self.assertRaises(ValueError):
            manifest.validate(valid, "synthetic/other")
        for field, value in (("signing", None), ("versionCode", 2), ("minimum", {}), ("architectures", "x86"),
                             ("sha256", "b" * 63), ("length", 0), ("length", 2**31 + 1),
                             ("url", "https://example.invalid/file")):
            changed = json.loads(json.dumps(valid))
            changed["packages"][0][field] = value
            with self.subTest(package=field, value=value), self.assertRaises(ValueError):
                manifest.validate(changed)
        duplicated = json.loads(json.dumps(valid))
        duplicated["packages"].append(duplicated["packages"][0])
        with self.assertRaises(ValueError):
            manifest.validate(duplicated)
        self.assertEqual(len(manifest.summary("", "9.8.7")), 0)
        # The app reads at most 64 KiB; a larger manifest fails in CI, not on devices.
        with self.assertRaises(ValueError):
            manifest.encode({**valid, "padding": "x" * manifest.MAX_MANIFEST})

    def test_the_summary_is_plain_text_from_the_changelog_section(self):
        changelog = ("# Changelog\n\n## [Unreleased]\n\n- Not yet.\n\n## [9.8.7] - 2026-12-01\n\n### Fixed\n\n"
                     "- **Playback** starts sooner ([#1](https://example.invalid/1)).\n- Uses `less` memory.\n\n"
                     "## [9.8.6] - 2026-11-01\n\n- Older.\n")
        self.assertEqual(manifest.summary(changelog, "9.8.7"),
                         "Fixed\n\n• Playback starts sooner (#1).\n• Uses less memory.")
        self.assertEqual(manifest.summary(changelog, "9.9.9"), "")
        long = "## [9.8.7]\n\n" + "- word " * 200
        text = manifest.summary(long, "9.8.7")
        self.assertLessEqual(len(text), manifest.SUMMARY_LIMIT)
        self.assertTrue(text.endswith("…"))


def write_package(directory, version, suffix, data=b"synthetic"):
    (directory / f"Patina-{version}-{suffix}").write_bytes(data)


class Workflow(unittest.TestCase):
    """The stage, sign and adopt steps the release workflow runs."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.work = Path(self.tmp.name)
        self.dist = self.work / "dist"
        self.dist.mkdir()
        for suffix in ("android-tablet-tv.apk", "windows-x86_64-setup.exe", "linux-x86_64.deb"):
            write_package(self.dist, "9.8.7", suffix)
        (self.dist / "candidate-manifest.json").write_text("{}")
        self.signing = self.work / "signing-status"
        self.signing.mkdir()
        for platform, signed in (("windows", True), ("macos", False)):
            (self.signing / f"{platform}.json").write_text(json.dumps({"platform": platform, "signed": signed}))
        self.changelog = self.work / "CHANGELOG.md"
        self.changelog.write_text("## [9.8.7] - 2026-12-01\n\n- Synthetic change.\n")
        self.keys = self.work / "keys.txt"
        self.keys.write_text("")
        self.secret = manifest.secret_key_text(*synthetic_key("current"))

    def tool(self, *arguments, key=None, rehearsal=False):
        environment = {"PATH": os.environ["PATH"], "REHEARSAL": "true" if rehearsal else "false"}
        if key is not None:
            environment["UPDATE_MANIFEST_KEY"] = key
        return subprocess.run([sys.executable, str(SCRIPT), "--keys", str(self.keys), *arguments],
                              capture_output=True, text=True, env=environment)

    def stage(self, tag="v9.8.7", **options):
        return self.tool("stage", str(self.dist), tag, str(self.signing), str(self.changelog), str(self.work / "manifest"),
                         "--repository", REPOSITORY, "--commit", "b" * 40, "--released", "2026-12-01", **options)

    def adopt(self, *extra, tag="v9.8.7", **options):
        return self.tool("adopt", str(self.dist), str(self.work / "manifest"), tag, str(self.signing),
                         "--repository", REPOSITORY, "--commit", "b" * 40, *extra, **options)

    def list_key(self):
        self.keys.write_text("# current\n" + manifest.public_key_line(*public("current")) + "\n")

    def test_without_a_committed_key_nothing_is_signed_or_published(self):
        result = self.stage()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "sign=false\n")
        staged = json.loads((self.work / "manifest/update.json").read_text())
        self.assertEqual([p["format"] for p in staged["packages"]], ["apk", "exe", "deb"])
        self.assertEqual(staged["packages"][1]["signing"], "signed")
        self.assertEqual(staged["summary"], "• Synthetic change.")
        self.assertEqual(staged["commit"], "b" * 40)
        result = self.adopt()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse((self.dist / "update.json").exists())
        # A signature without a committed key is a mistake, not a release.
        (self.work / "manifest/update.json.minisig").write_text("synthetic")
        self.assertNotEqual(self.adopt().returncode, 0)

    def test_a_committed_key_or_a_rehearsal_signs(self):
        self.list_key()
        self.assertEqual(self.stage().stdout, "sign=true\n")

    def test_a_rehearsal_names_the_workspace_version_under_its_throwaway_tag(self):
        version = module("version")
        import tomllib
        workspace = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
        version.android_version_code(workspace)
        for suffix in ("android-tablet-tv.apk",):
            write_package(self.dist, workspace, suffix)
        result = self.stage("rehearsal-1001", rehearsal=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        # A rehearsal signs, with a throwaway key, even before a key is committed.
        self.assertEqual(result.stdout, "sign=true\n")
        self.assertEqual(json.loads((self.work / "manifest/update.json").read_text())["tag"], f"v{workspace}")

    def sign(self, tag="v9.8.7", **options):
        binary = minisign()
        if binary is None:
            self.skipTest("minisign is not installed (CI always installs the pinned release)")
        return self.tool("sign", str(self.work / "manifest/update.json"), tag, "--minisign", binary, **options)

    def test_sign_then_adopt_with_the_committed_key(self):
        self.list_key()
        self.assertEqual(self.stage().returncode, 0)
        result = self.sign(key=self.secret)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn(self.secret.splitlines()[1], result.stdout + result.stderr)
        result = self.adopt()
        self.assertEqual(result.returncode, 0, result.stderr)
        data = (self.dist / "update.json").read_bytes()
        manifest.check_signed(data, (self.dist / "update.json.minisig").read_text(), manifest.read_keys(self.keys))
        # Adopted files are released, the signature outside SHA256SUMS.
        publish = module("publish-release")
        self.assertIn("update.json", [path.name for path in publish.assets(self.dist)])
        self.assertNotIn("update.json.minisig", [path.name for path in publish.assets(self.dist)])
        self.assertEqual([path.name for path in publish.signatures(self.dist)], ["update.json.minisig"])

    def test_signing_refuses_a_missing_or_unlisted_key_and_another_tag(self):
        self.list_key()
        self.assertEqual(self.stage().returncode, 0)
        for key, tag, message in ((None, "v9.8.7", "UPDATE_MANIFEST_KEY is not set"),
                                  ("", "v9.8.7", "UPDATE_MANIFEST_KEY is not set"),
                                  (manifest.secret_key_text(*synthetic_key("unknown")), "v9.8.7", "not one of the keys"),
                                  (self.secret, "v9.8.8", "this run releases v9.8.8")):
            with self.subTest(message=message):
                result = self.sign(tag, key=key)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)
                self.assertFalse((self.work / "manifest/update.json.minisig").exists())

    def test_a_rehearsal_signs_with_a_throwaway_key_and_adopts_with_it(self):
        self.assertEqual(self.stage().returncode, 0)
        binary = minisign()
        if binary is None:
            self.skipTest("minisign is not installed (CI always installs the pinned release)")
        result = self.tool("sign", str(self.work / "manifest/update.json"), "v9.8.7", "--minisign", binary,
                           "--throwaway", str(self.work / "manifest"), key="ignored-in-a-rehearsal")
        self.assertEqual(result.returncode, 0, result.stderr)
        throwaway = self.work / "manifest/rehearsal-update-manifest.pub"
        # Only a rehearsal trusts the throwaway key.
        self.assertNotEqual(self.adopt().returncode, 0)
        self.list_key()
        self.assertNotEqual(self.adopt().returncode, 0)
        result = self.adopt("--rehearsal-key", str(throwaway))
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_adopt_refuses_a_manifest_that_does_not_describe_these_packages(self):
        self.list_key()
        self.assertEqual(self.stage().returncode, 0)
        self.assertEqual(self.sign(key=self.secret).returncode, 0)
        for change in ("bytes", "missing", "signing"):
            with self.subTest(change):
                dist = self.dist
                saved = {path.name: path.read_bytes() for path in dist.iterdir()}
                status = (self.signing / "windows.json").read_text()
                if change == "bytes":
                    write_package(dist, "9.8.7", "linux-x86_64.deb", b"different")
                elif change == "missing":
                    (dist / "Patina-9.8.7-linux-x86_64.deb").unlink()
                else:
                    (self.signing / "windows.json").write_text(json.dumps({"platform": "windows", "signed": False}))
                result = self.adopt()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("does not describe the packages", result.stderr)
                self.assertFalse((dist / "update.json").exists())
                for path in list(dist.iterdir()):
                    path.unlink()
                for name, data in saved.items():
                    (dist / name).write_bytes(data)
                (self.signing / "windows.json").write_text(status)
        # A committed key without a signed manifest stops the release.
        (self.work / "manifest/update.json.minisig").unlink()
        self.assertIn("needs update.json and its signature", self.adopt().stderr)

    def test_the_key_is_only_used_for_a_commit_on_master(self):
        repository = self.work / "repository"
        repository.mkdir()
        def git(*arguments):
            return subprocess.run(["git", "-C", str(repository), *arguments], check=True,
                                  capture_output=True, text=True).stdout.strip()
        git("init", "-q", "-b", "master")
        for name, value in (("user.name", "Synthetic"), ("user.email", "synthetic@example.invalid"),
                            ("commit.gpgsign", "false")):
            git("config", name, value)
        git("commit", "-q", "--allow-empty", "-m", "merged")
        merged = git("rev-parse", "HEAD")
        git("update-ref", "refs/remotes/origin/master", merged)
        git("checkout", "-q", "-b", "unmerged")
        git("commit", "-q", "--allow-empty", "-m", "unmerged")
        unmerged = git("rev-parse", "HEAD")

        def check(commit):
            return subprocess.run([sys.executable, str(SCRIPT), "on-master", commit], cwd=repository,
                                  capture_output=True, text=True)
        self.assertEqual(check(merged).returncode, 0, check(merged).stderr)
        for commit in (unmerged, "f" * 40, "HEAD", "master"):
            with self.subTest(commit=commit):
                result = check(commit)
                self.assertNotEqual(result.returncode, 0)
                self.assertTrue("not on origin/master" in result.stderr or "full commit SHA" in result.stderr,
                                result.stderr)
        git("update-ref", "-d", "refs/remotes/origin/master")
        self.assertNotEqual(check(merged).returncode, 0, "no origin/master fails closed")

    def test_minisign_download_retries_transient_failures_with_a_fresh_request(self):
        import email.message
        import io as stream_io
        import urllib.error
        tool = module("sign-update-manifest")
        url = tool.MINISIGN_RELEASE + "minisign-0.12-linux.tar.gz"

        class Response(stream_io.BytesIO):
            def __init__(self, data, final="https://release-assets.githubusercontent.com/asset"):
                super().__init__(data)
                self.final = final

            def geturl(self):
                return self.final

        def failing(code):
            return urllib.error.HTTPError(url, code, "jwt:expired" if code == 618 else "error",
                                          email.message.Message(), None)

        def opener(outcomes):
            requests = []

            def open_url(request, timeout):
                requests.append((request, timeout))
                outcome = outcomes.pop(0)
                if isinstance(outcome, Exception):
                    raise outcome
                return outcome
            return open_url, requests

        # Run 46565787112: the signed asset URL answered 618 jwt:expired.
        open_url, requests = opener([failing(618), TimeoutError("read timed out"), Response(b"archive")])
        sleeps = []
        with contextlib.redirect_stderr(stream_io.StringIO()) as log:
            self.assertEqual(tool.download(url, open_url, sleeps.append), b"archive")
        self.assertEqual(sleeps, [5, 15])
        self.assertEqual(len(requests), 3)
        self.assertEqual(len({id(request) for request, _ in requests}), 3, "each attempt is a new request")
        self.assertTrue(all(request.full_url == url and timeout == 60 for request, timeout in requests))
        self.assertIn("618", log.getvalue())

        for code in (404, 410):
            open_url, requests = opener([failing(code)])
            with self.subTest(code=code), self.assertRaises(urllib.error.HTTPError) as raised:
                tool.download(url, open_url, sleeps.append)
            raised.exception.close()
            self.assertEqual(len(requests), 1)

        open_url, requests = opener([failing(503)] * 4)
        sleeps = []
        with contextlib.redirect_stderr(stream_io.StringIO()), self.assertRaises(urllib.error.HTTPError) as raised:
            tool.download(url, open_url, sleeps.append)
        raised.exception.close()
        self.assertEqual((len(requests), sleeps), (4, [5, 15, 45]))

        open_url, _ = opener([Response(b"archive", final="http://example.test/asset")])
        with self.assertRaisesRegex(SystemExit, "away from HTTPS"):
            tool.download(url, open_url, sleeps.append)

    def test_installed_minisign_must_match_its_pin_whatever_the_attempt(self):
        tool = module("sign-update-manifest")
        calls = []
        with tempfile.TemporaryDirectory() as directory, \
                mock.patch.object(tool.platform, "system", return_value="Linux"), \
                mock.patch.object(tool.platform, "machine", return_value="x86_64"):
            arguments = argparse.Namespace(dest=str(Path(directory) / "minisign"))
            with self.assertRaisesRegex(SystemExit, "pinned SHA-256"):
                tool.install_minisign(arguments, fetch=lambda url: calls.append(url) or b"not the pinned archive")
            self.assertEqual(calls, [tool.MINISIGN_RELEASE + "minisign-0.12-linux.tar.gz"])
            self.assertFalse(Path(arguments.dest).exists())

    def test_install_minisign_pins_each_supported_runner(self):
        tool = module("sign-update-manifest")
        self.assertEqual(set(tool.MINISIGN), {("Linux", "x86_64"), ("Darwin", "arm64")})
        for name, digest, member in tool.MINISIGN.values():
            self.assertRegex(digest, r"^[0-9a-f]{64}$")
            self.assertTrue(name.startswith("minisign-0.12-"))
            self.assertTrue(member.endswith("minisign"))


class Publication(unittest.TestCase):
    def test_signatures_stay_out_of_checksums_and_provenance_but_are_released(self):
        publish = module("publish-release")
        provenance = module("build-provenance")
        with tempfile.TemporaryDirectory() as directory:
            dist = Path(directory)
            (dist / "update.json").write_text("{}")
            (dist / "update.json.minisig").write_text("signature")
            lines = publish.write_checksums(dist)
            self.assertEqual([line.split()[1] for line in lines], ["update.json"])
            publish.verify_checksums(dist)
            self.assertEqual([path.name for path in publish.signatures(dist)], ["update.json.minisig"])
            calls = []
            provenance.verify(dist, "synthetic/repo", "a" * 40, "refs/tags/v9.8.7",
                              lambda command, check: calls.append(Path(command[3]).name))
            self.assertEqual(calls, ["SHA256SUMS", "update.json"])
            # Only update.json.minisig is treated as a signature; any other
            # .minisig is an ordinary file, listed and attested like the rest.
            (dist / "other.minisig").write_text("signature")
            self.assertIn("other.minisig", [path.name for path in publish.assets(dist)])
            self.assertEqual([path.name for path in publish.signatures(dist)], ["update.json.minisig"])
            calls.clear()
            provenance.verify(dist, "synthetic/repo", "a" * 40, "refs/tags/v9.8.7",
                              lambda command, check: calls.append(Path(command[3]).name))
            self.assertIn("other.minisig", calls)
            self.assertNotIn("update.json.minisig", calls)
            # The manifest signature is never released without its manifest.
            (dist / "update.json").unlink()
            with self.assertRaises(SystemExit):
                publish.signatures(dist)

    def test_verify_published_checks_the_public_manifest(self):
        verifier = module("verify-public-release")
        with tempfile.TemporaryDirectory() as directory:
            dist = Path(directory) / "dist"
            dist.mkdir()
            write_package(dist, "9.8.7", "android-tablet-tv.apk")
            signing = Path(directory)
            for platform, signed in (("windows", True), ("macos", False)):
                (signing / f"{platform}.json").write_text(json.dumps({"platform": platform, "signed": signed}))
            keys = [public("current")]
            self.assertIsNone(verifier.check_manifest(dist, REPOSITORY, "v9.8.7", "a" * 40, signing, []))
            with self.assertRaises(ValueError):
                verifier.check_manifest(dist, REPOSITORY, "v9.8.7", "a" * 40, signing, keys)
            value = manifest.manifest(dist, REPOSITORY, "v9.8.7", "a" * 40, lambda _: True, "2026-12-01", "Synthetic.")
            data = manifest.encode(value)
            (dist / "update.json").write_bytes(data)
            (dist / "update.json.minisig").write_text(
                manifest.sign(data, *synthetic_key("current"), manifest.trusted_comment("9.8.7")))
            with self.assertRaises(ValueError):
                verifier.check_manifest(dist, REPOSITORY, "v9.8.7", "a" * 40, signing, [])
            self.assertEqual(verifier.check_manifest(dist, REPOSITORY, "v9.8.7", "a" * 40, signing, keys)["version"], "9.8.7")
            for name, change in (("other commit", ("b" * 40, keys)), ("other key", ("a" * 40, [public("successor")]))):
                with self.subTest(name), self.assertRaises((ValueError, manifest.SignatureError)):
                    verifier.check_manifest(dist, REPOSITORY, "v9.8.7", change[0], signing, change[1])
            write_package(dist, "9.8.7", "android-tablet-tv.apk", b"different")
            with self.assertRaises(ValueError):
                verifier.check_manifest(dist, REPOSITORY, "v9.8.7", "a" * 40, signing, keys)


class Fixtures(unittest.TestCase):
    def test_the_rust_fixtures_are_what_this_signer_writes(self):
        expected = fixtures()
        self.assertEqual(sorted(path.name for path in FIXTURES.iterdir()), sorted(expected),
                         "regenerate with tools/ci/test-sign-update-manifest.py --write-fixtures")
        for name, data in expected.items():
            with self.subTest(name):
                self.assertEqual((FIXTURES / name).read_bytes(), data,
                                 "regenerate with tools/ci/test-sign-update-manifest.py --write-fixtures")


if __name__ == "__main__":
    if "--write-fixtures" in sys.argv:
        if FIXTURES.exists():
            shutil.rmtree(FIXTURES)
        FIXTURES.mkdir(parents=True)
        for name, data in fixtures().items():
            (FIXTURES / name).write_bytes(data)
        print(f"wrote {FIXTURES}")
    else:
        unittest.main()
