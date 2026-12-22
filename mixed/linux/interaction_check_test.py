"""Focused failure controls for the opt-in packaged interaction check."""

import io
import json
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import interaction_check


class InteractionCheckTests(unittest.TestCase):
    def test_native_selection_requires_exactly_one_native_release(self):
        native = {
            "reason": "compiler-artifact", "target": {"name": "iptv-app", "kind": ["bin"]},
            "profile": {"opt_level": "3", "debug_assertions": False, "test": False},
            "manifest_path": str(interaction_check.package_check.ROOT / "crates/iptv-app/Cargo.toml"),
            "features": [], "executable": "/private/release/iptv-app",
        }
        choose = interaction_check.native_artifact
        self.assertEqual(choose([{}, native]), Path(native["executable"]))
        for records in ([], [native, native], [dict(native, profile={})],
                        [dict(native, executable=None)], [dict(native, features=["mixed-ui"])],
                        [dict(native, features=["test-support"])],
                        [dict(native, features=["work-ledger"])], [dict(native, manifest_path="/other")],
                        [dict(native, target={"name": "other", "kind": ["bin"]})]):
            with self.subTest(records=records), self.assertRaises(ValueError):
                choose(records)

    def test_rollback_is_explicit_and_in_the_same_sandbox(self):
        ordinary = interaction_check.sandbox_command(Path("/private/work"))
        rollback = interaction_check.sandbox_command(Path("/private/work"), rollback=True)
        self.assertEqual(rollback, [*ordinary, "--rollback"])

    def test_rejects_extracted_binary_different_from_verified_builder(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "patina"
            binary.write_bytes(b"verified executable")
            bundle = root / "bundle.js"
            bundle.write_bytes(b"embedded bundle")
            manifest = {
                "profile": "release", "opt_level": "3", "debug_assertions": False,
                "features": ["mixed-ui"], "binary": binary.name,
                "binary_sha256": interaction_check.package_check.sha256_file(binary),
                "bundle_sha256": interaction_check.package_check.sha256_file(bundle),
            }
            (root / "artifact.json").write_text(json.dumps(manifest))
            archive = root / "archive.tar.gz"
            with tarfile.open(archive, "w:gz") as package:
                payload = b"different executable"
                member = tarfile.TarInfo("opt/patina/patina")
                member.size = len(payload)
                package.addfile(member, io.BytesIO(payload))
            work = root / "work"
            work.mkdir()
            with (
                mock.patch.object(interaction_check.package_check, "verify_embedded_binary"),
                mock.patch.object(interaction_check.package_check, "verify_extracted_package") as verify,
                self.assertRaisesRegex(ValueError, "Extracted executable differs"),
            ):
                interaction_check.prepare(binary, archive, work)
            verify.assert_not_called()

    def test_rejects_copy_when_digest_changes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root / "source"
            source.write_bytes(b"original")
            with (
                mock.patch.object(interaction_check.package_check, "sha256_file", side_effect=["old", "new"]),
                self.assertRaisesRegex(ValueError, "Input changed during copy"),
            ):
                interaction_check.copy_checked(source, root / "destination")

    def test_sandbox_is_explicitly_offline_and_has_no_host_display(self):
        command = interaction_check.sandbox_command(Path("/private/work"))
        self.assertEqual(command[0], "bwrap")
        for flag in ("--unshare-net", "--unshare-pid", "--unshare-ipc", "--clearenv"):
            self.assertIn(flag, command)
        self.assertIn("/scratch/home", command)
        self.assertNotIn("DISPLAY", command)
        self.assertNotIn("DBUS_SESSION_BUS_ADDRESS", command)
        self.assertNotIn("LD_LIBRARY_PATH", command)
        self.assertNotIn("/home", command)
        self.assertEqual(command[command.index("--bind") + 1:command.index("--bind") + 3],
                         ["/private/work", "/scratch"])
        self.assertEqual(command.count("--bind"), 1)


if __name__ == "__main__":
    unittest.main()
