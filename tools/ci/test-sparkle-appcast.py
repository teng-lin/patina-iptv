#!/usr/bin/env python3
"""appcast.xml is signed only for the exact DMG update.json names, and adopted
only when both of its Sparkle signatures verify (synthetic keys only)."""
import base64
import contextlib
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
SPEC = importlib.util.spec_from_file_location("sparkle_appcast", HERE / "sparkle-appcast.py")
APPCAST = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(APPCAST)
manifest = APPCAST.manifest
FIXTURE = HERE.parents[1] / "crates/iptv-runtime/tests/fixtures/update-manifest/9.8.7.json"
DMG = "Patina-9.8.7-macos-arm64.dmg"
SEED = bytes(range(32))
PUBLIC = manifest.ed25519_public(SEED)


class Appcast(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        root = Path(self.directory.name)
        self.dist, self.out = root / "dist", root / "manifest"
        self.dist.mkdir()
        self.out.mkdir()
        dmg = self.dist / DMG
        dmg.write_bytes(b"synthetic disk image " * 50)
        value = json.loads(FIXTURE.read_bytes())
        for package in value["packages"]:
            if package["platform"] == "macos":
                package.update(length=dmg.stat().st_size, sha256=manifest.digest(dmg))
        value["summary"] = "• Fixes <things> & \"more\""
        self.value = manifest.validate(value)
        self.write_manifest(self.value)
        self.key_file = root / "sparkle-public-key.txt"
        self.commit_key(PUBLIC)

    def tearDown(self):
        self.directory.cleanup()

    def write_manifest(self, value):
        for place in (self.out, self.dist):
            (place / "update.json").write_bytes(manifest.encode(value))

    def commit_key(self, public):
        text = "# comment\n" + (base64.b64encode(public).decode() + "\n" if public else "")
        self.key_file.write_text(text)

    def run_tool(self, *argv, secret=base64.b64encode(SEED).decode()):
        environment = {APPCAST.KEY_VARIABLE: secret} if secret is not None else {}
        output = io.StringIO()
        with patch.object(APPCAST, "KEY_FILE", self.key_file), patch.dict(os.environ, environment, clear=False), \
                contextlib.redirect_stdout(output):
            if secret is None:
                os.environ.pop(APPCAST.KEY_VARIABLE, None)
            APPCAST.main(list(argv))
        return output.getvalue()

    def sign(self, **kwargs):
        return self.run_tool("sign", str(self.out / "update.json"), str(self.dist), str(self.out), **kwargs)

    def adopt(self, *extra):
        return self.run_tool("adopt", str(self.dist), str(self.out), *extra)

    def refused(self, call, pattern):
        with self.assertRaises(SystemExit) as raised:
            call()
        self.assertRegex(str(raised.exception), pattern)

    def test_signed_appcast_is_adopted_and_describes_the_release(self):
        self.sign()
        self.adopt()
        feed = (self.dist / "appcast.xml").read_bytes()
        self.assertEqual(feed, (self.out / "appcast.xml").read_bytes())
        body = feed[:feed.rindex(APPCAST.MARK)]
        for text in (b"<sparkle:version>9.8.7.199</sparkle:version>",
                     b"<sparkle:shortVersionString>9.8.7</sparkle:shortVersionString>",
                     b"<sparkle:minimumSystemVersion>14.0</sparkle:minimumSystemVersion>",
                     b'url="https://github.com/teng-lin/patina-iptv/releases/download/v9.8.7/' + DMG.encode() + b'"',
                     b"&lt;things&gt; &amp; \"more\"", b'sparkle:format="plain-text"'):
            self.assertIn(text, body)
        self.assertTrue(feed.endswith(b"\n-->\n"))

    def test_the_dmg_must_be_the_one_update_json_names(self):
        (self.dist / DMG).write_bytes(b"other bytes of the same name" * 30)
        self.refused(self.sign, "differs from update.json")
        self.assertFalse((self.out / "appcast.xml").exists())

    def test_the_secret_must_match_the_committed_key(self):
        self.refused(lambda: self.sign(secret=base64.b64encode(bytes(32)).decode()), "not the private half")
        self.refused(lambda: self.sign(secret="not base64!"), "not base64")
        self.refused(lambda: self.sign(secret=None), "32-byte")

    def test_the_older_64_byte_export_is_accepted(self):
        self.sign(secret=base64.b64encode(SEED + PUBLIC).decode())
        self.adopt()
        self.refused(lambda: self.sign(secret=base64.b64encode(SEED + bytes(32)).decode()), "32-byte")

    def test_adoption_refuses_an_edited_feed(self):
        self.sign()
        path = self.out / "appcast.xml"
        feed = path.read_bytes()
        path.write_bytes(feed.replace(b"<title>Patina</title>", b"<title>Patinb</title>"))
        self.refused(self.adopt, "does not verify")
        path.write_bytes(feed[:feed.rindex(APPCAST.MARK)])
        self.refused(self.adopt, "not signed")
        self.assertFalse((self.dist / "appcast.xml").exists())

    def test_adoption_refuses_another_key_or_other_bytes(self):
        self.sign()
        self.commit_key(manifest.ed25519_public(bytes(32)))
        self.refused(self.adopt, "does not verify")
        self.commit_key(PUBLIC)
        # The DMG replaced after signing (update.json updated to match).
        (self.dist / DMG).write_bytes(b"replacement" * 40)
        value = json.loads((self.dist / "update.json").read_bytes())
        for package in value["packages"]:
            if package["platform"] == "macos":
                package.update(length=(self.dist / DMG).stat().st_size, sha256=manifest.digest(self.dist / DMG))
        (self.dist / "update.json").write_bytes(manifest.encode(value))
        self.refused(self.adopt, "DMG signature does not verify")

    def test_adoption_refuses_an_appcast_for_another_release(self):
        self.sign()
        value = json.loads((self.dist / "update.json").read_bytes())
        value["summary"] = "another summary"
        (self.dist / "update.json").write_bytes(manifest.encode(value))
        self.refused(self.adopt, "does not describe")

    def test_without_a_committed_key_there_is_no_appcast(self):
        self.commit_key(None)
        self.assertIn("no appcast", self.sign())
        self.assertFalse((self.out / "appcast.xml").exists())
        self.assertIn("no appcast", self.adopt())
        self.assertFalse((self.dist / "appcast.xml").exists())
        (self.out / "appcast.xml").write_bytes(b"stray")
        self.refused(self.adopt, "no Sparkle key is committed")

    def test_a_rehearsal_signs_with_a_throwaway_key(self):
        self.commit_key(None)
        self.run_tool("sign", str(self.out / "update.json"), str(self.dist), str(self.out), "--throwaway", secret=None)
        rehearsal = self.out / APPCAST.REHEARSAL_KEY
        self.assertNotEqual(APPCAST.public_key(rehearsal.read_text()), PUBLIC)
        self.adopt("--rehearsal-key", str(rehearsal))
        self.assertTrue((self.dist / "appcast.xml").exists())

    def test_a_release_without_a_macos_package_has_no_appcast(self):
        value = json.loads(FIXTURE.read_bytes())
        value["packages"] = [package for package in value["packages"] if package["platform"] != "macos"]
        self.write_manifest(manifest.validate(value))
        self.assertIn("no appcast", self.sign())
        self.assertIn("no appcast", self.adopt())
        (self.out / "appcast.xml").write_bytes(b"stray")
        self.refused(self.adopt, "without a macOS package")

    def test_the_published_release_is_checked_too(self):
        value = self.value
        self.assertFalse(APPCAST.check_public(self.dist, value, None))
        self.assertFalse(APPCAST.check_public(self.dist, None, PUBLIC))
        with self.assertRaisesRegex(ValueError, "lacks appcast.xml"):
            APPCAST.check_public(self.dist, value, PUBLIC)
        self.sign()
        self.adopt()
        self.assertTrue(APPCAST.check_public(self.dist, value, PUBLIC))
        with self.assertRaisesRegex(ValueError, "without a Sparkle key"):
            APPCAST.check_public(self.dist, value, None)
        with self.assertRaisesRegex(ValueError, "does not verify"):
            APPCAST.check_public(self.dist, value, manifest.ed25519_public(bytes(32)))

    def test_the_real_key_file_parses(self):
        APPCAST.committed_key()

    def pinned_sparkle(self, *members):
        """Extract `members` of the pinned Sparkle archive, or skip."""
        archive = Path(os.environ.get("PATINA_SPARKLE_ARCHIVE")
                       or HERE.parents[1] / "target/sparkle/Sparkle-2.10.1.tar.xz")
        sparkle = importlib.util.spec_from_file_location("macos_sparkle", HERE / "macos-sparkle.py")
        module = importlib.util.module_from_spec(sparkle)
        sparkle.loader.exec_module(module)
        if not archive.is_file() and os.environ.get("PATINA_SPARKLE_FETCH") == "1":
            module.download(archive)
        if not archive.is_file():
            self.skipTest("no pinned Sparkle archive (PATINA_SPARKLE_ARCHIVE, target/sparkle or PATINA_SPARKLE_FETCH=1)")
        self.assertEqual(manifest.digest(archive), module.SHA256)
        tools = Path(self.directory.name) / "sparkle"
        with tarfile.open(archive, "r:xz") as source:
            chosen = [member for member in source.getmembers()
                      if any(member.name.removeprefix("./").startswith(prefix) for prefix in members)]
            source.extractall(tools, members=chosen, filter="data")
        return tools

    def test_beta_appcast_encodes_ordered_sparkle_version_and_semver_display(self):
        beta_version = "9.9.0-beta.1"
        beta_dmg_name = f"Patina-{beta_version}-macos-arm64.dmg"
        beta_dmg = b"synthetic beta disk image"
        (self.dist / beta_dmg_name).write_bytes(beta_dmg)
        beta_manifest = {
            "schema": 1, "purpose": "patina-update-manifest", "source": "github-release",
            "version": beta_version, "tag": f"v{beta_version}", "commit": "b" * 40, "released": "2026-12-05",
            "notes": f"https://github.com/synthetic/repo/releases/tag/v{beta_version}",
            "summary": "Beta release summary.",
            "packages": [{
                "platform": "macos", "format": "dmg", "architectures": ["arm64"],
                "minimum": {"macos": "14.0"}, "signing": "signed",
                "url": f"https://github.com/synthetic/repo/releases/download/v{beta_version}/{beta_dmg_name}",
                "length": len(beta_dmg), "sha256": hashlib.sha256(beta_dmg).hexdigest(),
            }],
        }
        sig = base64.b64encode(manifest.ed25519_sign(SEED, beta_dmg)).decode()
        feed = APPCAST.sign_feed(APPCAST.render(beta_manifest, sig), SEED)
        APPCAST.check(feed, PUBLIC, beta_manifest, self.dist / beta_dmg_name)
        self.assertIn(b"<sparkle:version>9.9.0.101</sparkle:version>", feed)
        self.assertIn(b"<sparkle:shortVersionString>9.9.0-beta.1</sparkle:shortVersionString>", feed)

    @unittest.skipUnless(sys.platform == "darwin", "the pinned framework is a macOS binary")
    def test_sparkle_orders_release_versions_numerically(self):
        # CFBundleVersion and sparkle:version both use sparkle_version()
        # (macos-sparkle.py, render()); Sparkle's own comparator must order it,
        # including legacy 3-part stable builds upgrading to 4-part betas/stables.
        tools = self.pinned_sparkle("Sparkle.framework")
        program = Path(self.directory.name) / "versions"
        subprocess.run(["clang", "-fobjc-arc", "-Werror", str(HERE / "fixtures/sparkle-versions.m"),
                        "-framework", "Foundation", "-o", str(program)], check=True)
        sv = APPCAST._sparkle_version
        pairs = [
            (sv("0.1.9"), sv("0.1.10"), -1),
            (sv("0.1.13"), sv("0.1.14"), -1),
            (sv("0.9.9"), sv("0.10.0"), -1),
            (sv("0.99.99"), sv("1.0.0"), -1),
            (sv("1.2.10"), sv("1.10.2"), -1),
            (sv("0.1.14"), sv("0.1.14"), 0),
            (sv("0.1.10"), sv("0.1.9"), 1),
            # Alpha and beta ordering within the expanded train.
            (sv("0.3.0-alpha.1"), sv("0.3.0-alpha.2"), -1),
            (sv("0.3.0-alpha.99"), sv("0.3.0-beta.1"), -1),
            (sv("0.3.0-beta.1"), sv("0.3.0-beta.2"), -1),
            (sv("0.3.0-beta.2"), sv("0.3.0-beta.10"), -1),
            (sv("0.3.0-beta.10"), sv("0.3.0"), -1),
            (sv("0.3.0"), sv("0.3.1-beta.1"), -1),
            # Existing 3-part stable builds upgrade cleanly to 4-part beta or stable.
            ("0.2.2", sv("0.2.3-beta.1"), -1),
            ("0.2.2", sv("0.2.3"), -1),
            # Builds before Sparkle say CFBundleVersion 1: they never see an
            # 0.x item as newer, so the first Sparkle release is installed by hand.
            ("1", sv("0.1.15"), 1),
        ]
        output = subprocess.run([str(program), str(tools / "Sparkle.framework"),
                                 *[value for a, b, _ in pairs for value in (a, b)]],
                                check=True, capture_output=True, text=True).stdout.split()
        self.assertEqual([int(value) for value in output], [order for _, _, order in pairs])

    @unittest.skipUnless(sys.platform == "darwin", "the pinned sign_update is a macOS tool")
    def test_the_pinned_sign_update_verifies_both_signatures(self):
        tools = self.pinned_sparkle("bin/sign_update")
        sign_update = tools / "bin/sign_update"
        key = Path(self.directory.name) / "key"
        key.write_text(base64.b64encode(SEED).decode())
        self.sign()
        feed = self.out / "appcast.xml"
        subprocess.run([str(sign_update), "--verify", "--ed-key-file", str(key), str(feed)], check=True)
        signature = re.search(rb'sparkle:edSignature="([^"]+)"', feed.read_bytes())[1].decode()
        subprocess.run([str(sign_update), "--verify", "--ed-key-file", str(key), str(self.dist / DMG), signature],
                       check=True)
        tampered = Path(self.directory.name) / "tampered.xml"
        shutil.copyfile(feed, tampered)
        tampered.write_bytes(tampered.read_bytes().replace(b"9.8.7.199</sparkle:version>", b"9.8.8.99</sparkle:version>"))
        self.assertNotEqual(subprocess.run([str(sign_update), "--verify", "--ed-key-file", str(key), str(tampered)],
                                           capture_output=True).returncode, 0)


if __name__ == "__main__":
    unittest.main()
