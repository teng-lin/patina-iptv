"""Focused failure controls for the opt-in packaged interaction check."""

import hashlib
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


PREVIOUS = b"verified previous JS"
CURRENT = b"current JS"
HOST = b"\x7fELF " + interaction_check.RELEASE_MARKER + b" " + interaction_check.SCREENS_MARKER


class InteractionCheckTests(unittest.TestCase):
    def setUp(self):
        pin = mock.patch("tools.ci.verified_ui.verified_files", return_value={"js": PREVIOUS})
        self.pin = pin.start()
        self.addCleanup(pin.stop)

    @staticmethod
    def artifact(binary):
        return {
            "reason": "compiler-artifact", "target": {"name": "iptv-app", "kind": ["bin"]},
            "profile": {"opt_level": "3", "debug_assertions": False, "test": False},
            "manifest_path": str(interaction_check.package_check.ROOT / "crates/iptv-app/Cargo.toml"),
            "features": ["mixed-screens"], "executable": str(binary),
        }

    def test_previous_selection_requires_exactly_one_screens_release(self):
        previous = self.artifact("/private/release/iptv-app")
        choose = interaction_check.previous_artifact
        self.assertEqual(choose([{}, previous]), Path(previous["executable"]))
        for records in ([], [previous, previous], [dict(previous, profile={})],
                        [dict(previous, executable=None)], [dict(previous, features=[])],
                        [dict(previous, features=["mixed-screens", "test-support"])],
                        [dict(previous, features=["test-support"])],
                        [dict(previous, features=["work-ledger"])], [dict(previous, manifest_path="/other")],
                        [dict(previous, target={"name": "other", "kind": ["bin"]})]):
            with self.subTest(records=records), self.assertRaises(ValueError):
                choose(records)

    def test_previous_build_uses_only_restored_js_and_checks_both_snapshots(self):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            (work / "builder").mkdir()
            (work / "builder/bundle.js").write_bytes(CURRENT)
            current = work / "extract/opt/patina/patina"
            current.parent.mkdir(parents=True)
            current.write_bytes(HOST + CURRENT)

            def build(cmd, *, env, **kwargs):
                self.assertEqual(cmd[cmd.index("--features") + 1], "mixed-screens")
                self.assertIn("--locked", cmd)
                self.assertIn("--release", cmd)
                self.assertEqual(Path(env["PATINA_COMPILED_UI"]).read_bytes(), PREVIOUS)
                self.assertNotIn("PATINA_TSX_HUB", env)
                binary = Path(cmd[cmd.index("--target-dir") + 1]) / "release/iptv-app"
                binary.parent.mkdir()
                binary.write_bytes(HOST + PREVIOUS)
                return mock.Mock(stdout=json.dumps(self.artifact(binary)))

            def stage(binary, lib, directory, archive):
                self.assertEqual(lib, current.parent / "lib")
                staged = directory / "opt/patina/patina"
                staged.parent.mkdir(parents=True)
                staged.write_bytes(binary.read_bytes())
                with tarfile.open(archive, "w:gz") as package:
                    package.add(staged, "opt/patina/patina")

            with (
                mock.patch.dict("os.environ", CARGO_TARGET_DIR=str(work), PATINA_TSX_HUB="1"),
                mock.patch.object(interaction_check.subprocess, "run", side_effect=build),
                mock.patch.object(interaction_check.package_check, "stage_package", side_effect=stage),
                mock.patch.object(interaction_check.package_check, "verify_extracted_package"),
                mock.patch.object(interaction_check.rollback_check, "verify_previous_binary",
                                  create=True, return_value=hashlib.sha256(PREVIOUS).hexdigest()) as check,
            ):
                interaction_check.prepare_rollback(work)
            self.pin.assert_called_once_with("linux")
            self.assertEqual(check.call_args_list, [
                mock.call(work / path, work / "builder/bundle.js")
                for path in ("builder/previous-patina", "previous/opt/patina/patina")
            ])

    def test_pin_failure_never_starts_a_build(self):
        self.pin.side_effect = ValueError("unapproved snapshot")
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(interaction_check.subprocess, "run") as build:
            with self.assertRaisesRegex(ValueError, "unapproved snapshot"):
                interaction_check.prepare_rollback(Path(tmp))
            build.assert_not_called()

    def test_driver_previous_edit_and_restart_require_saved_value(self):
        with mock.patch.dict(sys.modules, {"gi": mock.Mock(), "gi.repository": mock.Mock()}):
            import interaction_driver as driver

        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "settings.json"

            def save(value):
                path.write_text(json.dumps({"global": {"appearance.accent": "amber", "appearance.ui_transparency": value}}))

            save(70)
            app = mock.Mock()
            app.poll.return_value = None
            node = mock.MagicMock()
            clicks = []

            def matching(desktop, name, role, prefix):
                if role == "button":
                    clicks.append(name)
                return node

            def click(x, y):
                if clicks[-1] == "Keep":
                    save(75)

            with (
                mock.patch.object(driver, "SETTINGS_PATH", path),
                mock.patch.object(driver, "matching", side_effect=matching),
                mock.patch.object(driver, "XInput") as inputs,
            ):
                inputs.return_value.click.side_effect = click
                driver.exercise(None, app, "edit-previous")
                self.assertIn("Video showing through screens · 70 %", clicks)
                self.assertEqual(clicks[-3:], ["+", "Keep", "Video showing through screens · 75 %"])
                clicks.clear()
                driver.exercise(None, app, "verify-previous")
                self.assertEqual(clicks[-1], "Video showing through screens · 75 %")
                save(70)
                with self.assertRaisesRegex(RuntimeError, "Expected stored transparency 75"):
                    driver.exercise(None, app, "verify-previous")

    def test_rollback_is_explicit_and_in_the_same_sandbox(self):
        ordinary = interaction_check.sandbox_command(Path("/private/work"))
        rollback = interaction_check.sandbox_command(Path("/private/work"), rollback=True)
        self.assertEqual(rollback, [*ordinary, "--rollback"])

    def test_rollback_recovers_to_the_current_package_from_each_saved_value(self):
        with mock.patch.dict(sys.modules, {"gi": mock.Mock(), "gi.repository": mock.Mock()}):
            import interaction_driver as driver

        self.assertEqual([package for package, _ in driver.phases(False)], ["extract"] * 3)
        plan = driver.phases(True)
        self.assertEqual([package for package, _ in plan], ["extract"] * 3 + ["previous"] * 2 + ["extract"] * 2)
        # Every launch must find the value the launch before it stored.
        value = interaction_check.SETTINGS["global"]["appearance.ui_transparency"]
        for package, phase in plan[1:]:
            self.assertEqual(driver.INITIAL[phase], value)
            value = driver.EDITED.get(phase, value)
        # Both packages change the value, and a restart follows each change.
        self.assertEqual({package for package, phase in plan if phase in driver.EDITED}, {"extract", "previous"})
        for (package, phase), (following, check) in zip(plan, plan[1:]):
            if phase in driver.EDITED:
                self.assertEqual((following, check in driver.EDITED), (package, False))

    def test_buttons_match_under_both_accessibility_role_names(self):
        with mock.patch.dict(sys.modules, {"gi": mock.Mock(), "gi.repository": mock.Mock()}):
            import interaction_driver as driver

        for role, found in (("button", True), ("push button", True), ("label", False)):
            node = mock.MagicMock()
            node.get_name.return_value, node.get_role_name.return_value = "Keep", role
            node.get_child_count.return_value = 0
            bounds = node.get_component_iface.return_value.get_extents.return_value
            bounds.width = bounds.height = 10
            with self.subTest(role=role):
                self.assertEqual(driver.matching(node, "Keep", "button") is node, found)

    def test_store_check_rejects_lost_channels_and_changed_migrations(self):
        with mock.patch.dict(sys.modules, {"gi": mock.Mock(), "gi.repository": mock.Mock()}):
            import interaction_driver as driver

        state = {"schema": 35, "migrations": 35, "sources": 1, "channels": "Synthetic Channel"}
        self.assertEqual(driver.check_store(state, None), state)
        self.assertEqual(driver.check_store(state, dict(state)), state)
        for change in ({"sources": 0}, {"channels": ""}, {"schema": 34}, {"migrations": 36}):
            with self.subTest(change=change), self.assertRaises(RuntimeError):
                driver.check_store(dict(state, **change), state)
        with tempfile.TemporaryDirectory() as tmp:
            plain = Path(tmp) / "iptv.sqlite"
            plain.write_bytes(b"SQLite format 3\0 synthetic")
            with self.assertRaisesRegex(RuntimeError, "not encrypted"):
                driver.read_store(plain, "00")

    def test_packages_install_only_in_an_offline_container(self):
        with mock.patch.dict(sys.modules, {"gi": mock.Mock(), "gi.repository": mock.Mock()}):
            import interaction_driver as driver

        command = interaction_check.container_command(Path("/private/work"), "local-image")
        self.assertEqual(command[:3], ["docker", "run", "--rm"])
        self.assertEqual(command[command.index("--network") + 1], "none")
        self.assertEqual(command[command.index("--pull") + 1], "never")
        self.assertEqual([command[i + 1] for i, arg in enumerate(command) if arg == "--volume"], ["/private/work:/scratch"])
        self.assertNotIn("--privileged", command)
        self.assertEqual(command[-1], "--installed-rollback")
        with (
            mock.patch.object(driver.Path, "exists", return_value=False),
            mock.patch.object(driver.subprocess, "run") as run,
            self.assertRaisesRegex(RuntimeError, "outside a container"),
        ):
            driver.install(Path("/scratch/previous.deb"), Path("/opt/patina/Patina"), "0" * 64)
        run.assert_not_called()

    def test_rejects_extracted_binary_different_from_verified_builder(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "patina"
            binary.write_bytes(b"verified executable")
            bundle = root / "bundle.js"
            bundle.write_bytes(b"embedded bundle")
            manifest = {
                "profile": "release", "entry": "mixed/Lab.tsx", "opt_level": "3", "debug_assertions": False,
                "features": ["mixed-screens"], "binary": binary.name,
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

    def test_prepare_rejects_obsolete_screens_selector_argument(self):
        with self.assertRaises(TypeError):
            interaction_check.prepare(Path("/p/patina"), Path("/p/a.tar.gz"), Path("/p/w"), screens=False)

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
        self.assertNotIn("/opt", command)

        deb_cmd = interaction_check.sandbox_command(Path("/private/work"), deb_rollback=True)
        self.assertEqual(deb_cmd.count("--bind"), 1)
        opt_idx = deb_cmd.index("/opt")
        self.assertEqual(deb_cmd[opt_idx - 2:opt_idx + 1], ["--symlink", "/scratch/current", "/opt"])
        self.assertEqual(deb_cmd[-1], "--deb-rollback")
        with self.assertRaisesRegex(ValueError, "Cannot combine"):
            interaction_check.sandbox_command(Path("/private/work"), rollback=True, deb_rollback=True)

    def _write_synthetic_deb(
        self,
        root: Path,
        name: str,
        *,
        mixed: bool,
        marker=None,
        control_version="0.2.5~beta.6",
        app_version="0.2.5-beta.6",
        stamp="deb",
        launcher_text=None,
        binary_bytes=None,
        lib_bytes=b"\x7fELF fake-libmpv",
        extra_tar_member=None,
    ):
        import subprocess

        stage = root / f"stage-{name}"
        stage.mkdir(parents=True, exist_ok=True)
        if binary_bytes is None:
            binary_bytes = HOST + (CURRENT if mixed else PREVIOUS)
        if marker is None:
            marker = {
                "renderer": "mixed-screens" if mixed else "previous-tsx", "binary": "Patina",
                "bundle_sha256": hashlib.sha256(CURRENT if mixed else PREVIOUS).hexdigest(),
            }
        if launcher_text is None:
            launcher_text = '#!/bin/sh\nset -e\ncd /opt/patina\nexec "./Patina" "$@"\n'

        control_tar = stage / "control.tar.gz"
        with tarfile.open(control_tar, "w:gz") as tf:
            ctrl = f"Package: patina\nVersion: {control_version}\nArchitecture: amd64\n".encode("utf-8")
            info = tarfile.TarInfo("./control")
            info.size = len(ctrl)
            tf.addfile(info, io.BytesIO(ctrl))

        data_tar = stage / "data.tar.gz"
        with tarfile.open(data_tar, "w:gz") as tf:
            def add_file(rel, data, mode=0o644):
                ti = tarfile.TarInfo(rel)
                ti.size = len(data)
                ti.mode = mode
                tf.addfile(ti, io.BytesIO(data))

            add_file("./usr/bin/patina", launcher_text.encode("utf-8"), 0o755)
            add_file("./opt/patina/Patina", binary_bytes, 0o755)
            add_file("./opt/patina/lib/libmpv.so.2", lib_bytes, 0o644)
            if stamp is not None:
                add_file("./opt/patina/patina-package", f"{stamp}\n".encode("utf-8"), 0o644)
            add_file(
                "./opt/patina/nsh/app.json",
                json.dumps({"name": "Patina", "id": "com.hantekllc.iptvrs", "version": app_version}).encode("utf-8"),
                0o644,
            )
            add_file(
                "./opt/patina/patina-renderer.json",
                json.dumps(marker).encode("utf-8"),
                0o644,
            )
            if extra_tar_member is not None:
                extra_tar_member(tf)

        deb_binary = stage / "debian-binary"
        deb_binary.write_text("2.0\n", encoding="utf-8")
        deb_path = root / f"{name}.deb"
        subprocess.run(
            ["ar", "rcs", str(deb_path), str(deb_binary), str(control_tar), str(data_tar)],
            check=True,
            timeout=15,
        )
        return deb_path, hashlib.sha256(deb_path.read_bytes()).hexdigest(), hashlib.sha256(binary_bytes).hexdigest()

    def test_deb_member_must_be_one_exact_archive_name(self):
        for prefix in ("control.tar", "data.tar"):
            with self.subTest(prefix=prefix):
                name = prefix + ".gz"
                self.assertEqual(interaction_check._single_member([name], prefix, prefix), name)
                for members in ([name, name], [prefix + ".old"], [prefix + "/nested"], [prefix + "*"]):
                    with self.subTest(members=members), self.assertRaises(ValueError):
                        interaction_check._single_member(members, prefix, prefix)

    def test_rollback_rejects_identical_js_before_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            (work / "builder").mkdir()
            (work / "builder/bundle.js").write_bytes(PREVIOUS)
            with mock.patch.object(interaction_check.subprocess, "run") as build:
                with self.assertRaisesRegex(ValueError, "identical"):
                    interaction_check.prepare_rollback(work)
                build.assert_not_called()

    def test_deb_rollback_rejects_relabelled_or_unverified_js(self):
        for mixed, payload, marker in (
            (True, CURRENT, {"renderer": "mixed-screens", "binary": "Patina",
                             "bundle_sha256": hashlib.sha256(PREVIOUS).hexdigest()}),
            (True, PREVIOUS, None), (True, CURRENT + PREVIOUS, None),
            (False, CURRENT, None), (False, PREVIOUS, {"renderer": "rust"}),
            (False, PREVIOUS, {"renderer": "previous-tsx", "binary": "Patina", "bundle_sha256": "0" * 64}),
        ):
            with self.subTest(mixed=mixed, payload=payload, marker=marker), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                deb, sha, _ = self._write_synthetic_deb(
                    root, "bad", mixed=mixed, binary_bytes=HOST + payload, marker=marker,
                )
                with self.assertRaises(ValueError):
                    interaction_check.prepare_deb_package(deb, sha, root / "w/pkg", root / "w", expect_previous=not mixed)

    def test_deb_rollback_prepare_validates_deb_pins_and_writes_targets(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            mixed_deb, mixed_deb_sha, mixed_bin_sha = self._write_synthetic_deb(root, "mixed", mixed=True)
            previous_deb, previous_deb_sha, previous_bin_sha = self._write_synthetic_deb(
                root, "previous", mixed=False, control_version="0.2.5~beta.5", app_version="0.2.5-beta.5"
            )
            work = root / "work"
            work.mkdir()
            interaction_check.prepare_deb_rollback(
                mixed_deb, mixed_deb_sha, previous_deb, previous_deb_sha, work,
                mixed_version="0.2.5-beta.6", previous_version="0.2.5-beta.5",
            )
            targets = json.loads((work / "deb-targets.json").read_text(encoding="utf-8"))
            self.assertEqual(targets, {
                "extract": {"binary": "Patina", "sha256": mixed_bin_sha},
                "previous": {"binary": "Patina", "sha256": previous_bin_sha},
            })

    def test_deb_rollback_rejects_altered_package_data_even_with_unchanged_elf(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            elf = HOST + CURRENT
            orig_deb, orig_deb_sha, _ = self._write_synthetic_deb(
                root, "orig", mixed=True, binary_bytes=elf, lib_bytes=b"\x7fELF original-lib",
            )
            tampered_deb, _, _ = self._write_synthetic_deb(
                root, "tampered", mixed=True, binary_bytes=elf, lib_bytes=b"\x7fELF altered-lib!",
            )
            # Same ELF bytes, altered shared library inside .deb -> rejected BEFORE extraction!
            with (
                mock.patch.object(interaction_check, "extract_deb_payload") as extract,
                self.assertRaisesRegex(ValueError, "DEB SHA-256 mismatch"),
            ):
                interaction_check.prepare_deb_package(
                    tampered_deb, orig_deb_sha, root / "w/extract", root / "w", expect_previous=False,
                )
            extract.assert_not_called()
            # Original pinned DEB succeeds.
            interaction_check.prepare_deb_package(
                orig_deb, orig_deb_sha, root / "ok/extract", root / "ok", expect_previous=False,
            )

    def test_deb_rollback_fails_closed_on_stamp_launcher_version_markers_and_unsafe_tar(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            # 1. Wrong updater stamp
            bad_stamp, bad_stamp_sha, _ = self._write_synthetic_deb(root, "bad-stamp", mixed=True, stamp="rpm")
            with self.assertRaisesRegex(ValueError, "patina-package stamp"):
                interaction_check.prepare_deb_package(
                    bad_stamp, bad_stamp_sha, root / "w1/extract", root / "w1", expect_previous=False,
                )

            # 2. Tampered launcher
            bad_launcher, bad_launcher_sha, _ = self._write_synthetic_deb(
                root, "bad-launcher", mixed=True, launcher_text="#!/bin/sh\nexec /bin/true\n",
            )
            with self.assertRaisesRegex(ValueError, "Launcher missing"):
                interaction_check.prepare_deb_package(
                    bad_launcher, bad_launcher_sha, root / "w2/extract", root / "w2", expect_previous=False,
                )

            # 3. Control version vs nsh/app.json mismatch
            bad_ver, bad_ver_sha, _ = self._write_synthetic_deb(
                root, "bad-ver", mixed=True, control_version="0.2.5~beta.9", app_version="0.2.5-beta.6",
            )
            with self.assertRaisesRegex(ValueError, "does not match nsh/app.json"):
                interaction_check.prepare_deb_package(
                    bad_ver, bad_ver_sha, root / "w3/extract", root / "w3", expect_previous=False,
                )

            # 4. Renderer marker mismatch (native binary passed as mixed)
            native_as_mixed, native_deb_sha, _ = self._write_synthetic_deb(
                root, "native-as-mixed", mixed=False, binary_bytes=b"\x7fELF native",
            )
            with self.assertRaisesRegex(ValueError, "lacks expected screens/release markers"):
                interaction_check.prepare_deb_package(
                    native_as_mixed, native_deb_sha, root / "w4/extract", root / "w4", expect_previous=False,
                )

            # 5. Unsafe tar path traversal rejected by filter="data"
            def add_escape(tf):
                ti = tarfile.TarInfo("../escape.txt")
                ti.size = 3
                tf.addfile(ti, io.BytesIO(b"bad"))

            unsafe_deb, unsafe_sha, _ = self._write_synthetic_deb(
                root, "unsafe", mixed=True, extra_tar_member=add_escape,
            )
            with self.assertRaisesRegex(ValueError, "Unsafe or unreadable DEB payload"):
                interaction_check.prepare_deb_package(
                    unsafe_deb, unsafe_sha, root / "w5/extract", root / "w5", expect_previous=False,
                )

    def test_parse_args_enforces_mutually_exclusive_modes(self):
        with self.assertRaises(SystemExit):
            interaction_check.parse_args([])
        with self.assertRaises(SystemExit):
            interaction_check.parse_args(["--screens", "--binary", "a", "--archive", "b"])
        with self.assertRaises(SystemExit):
            interaction_check.parse_args(["--binary", "a", "--archive", "b", "--install-image", "image"])
        with self.assertRaises(SystemExit):
            interaction_check.parse_args(["--rollback"])
        with self.assertRaises(SystemExit):
            interaction_check.parse_args(["--binary", "a", "--rollback"])
        with self.assertRaises(SystemExit):
            interaction_check.parse_args(["--archive", "b", "--rollback"])
        with self.assertRaises(SystemExit):
            interaction_check.parse_args(["--binary", "a", "--archive", "b", "--mixed-deb", "c"])
        with self.assertRaises(SystemExit):
            interaction_check.parse_args([
                "--rollback", "--mixed-deb", "m.deb", "--mixed-deb-sha256", "a" * 64,
                "--previous-deb", "n.deb", "--previous-deb-sha256", "b" * 64,
            ])
        args = interaction_check.parse_args([
            "--mixed-deb", "m.deb", "--mixed-deb-sha256", "a" * 64,
            "--previous-deb", "n.deb", "--previous-deb-sha256", "b" * 64,
        ])
        self.assertTrue(args.deb_rollback)
        self.assertFalse(args.rollback)
        staged_only = interaction_check.parse_args(["--binary", "a", "--archive", "b"])
        self.assertFalse(staged_only.rollback)
        self.assertFalse(staged_only.deb_rollback)
        staged = interaction_check.parse_args(["--binary", "a", "--archive", "b", "--rollback"])
        self.assertTrue(staged.rollback)
        self.assertFalse(staged.deb_rollback)


if __name__ == "__main__":
    unittest.main()
