"""Source dependency additions must invalidate a stale generated runner lock."""
import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location(
    "package_lock", Path(__file__).with_name("check-package-lock.py"))
checks = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checks)


class SourceIdentities(unittest.TestCase):
    def test_missing_new_name_version_and_checksum_are_rejected(self):
        app = {"name": "synthetic-app", "version": "1.0.0"}
        dependency = {"name": "synthetic-resource-compiler", "version": "2.0.0",
                      "source": "registry+https://example.test/index", "checksum": "a" * 64}
        for packages in ([app], [app, dict(dependency, version="1.0.0")],
                         [app, dict(dependency, checksum="b" * 64)]):
            with self.subTest(packages=packages):
                with self.assertRaisesRegex(SystemExit, "synthetic-resource-compiler 2.0.0"):
                    checks.validate_source_identities(packages, [app, dependency])

    def test_runner_only_packages_and_extra_versions_are_allowed(self):
        dependency = {"name": "synthetic-dependency", "version": "2.0.0"}
        checks.validate_source_identities(
            [dependency, dict(dependency, version="1.0.0"),
             {"name": "synthetic-runner", "version": "1.0.0"}], [dependency])


class MemberDependencies(unittest.TestCase):
    REGISTRY = "registry+https://example.test/index"
    STORE = ("synthetic-store", "1.0.0", None)
    CODEC = ("synthetic-codec", "2.0.0", REGISTRY)

    def runner_lock(self, *app_dependencies):
        return [
            {"name": "synthetic-app", "version": "1.0.0",
             "dependencies": sorted(app_dependencies)},
            {"name": "synthetic-store", "version": "1.0.0"},
            {"name": "synthetic-codec", "version": "1.0.0", "source": self.REGISTRY},
            {"name": "synthetic-codec", "version": "2.0.0", "source": self.REGISTRY},
            # A registry package's list follows the runner's own features.
            {"name": "synthetic-runner-dependency", "version": "1.0.0",
             "source": self.REGISTRY, "dependencies": ["synthetic-store"]},
        ]

    def test_matching_lists_pass(self):
        checks.validate_member_dependencies(
            self.runner_lock("synthetic-codec 2.0.0", "synthetic-store"),
            {("synthetic-app", "1.0.0"): {self.STORE, self.CODEC}})

    def test_a_dev_dependency_turned_normal_is_rejected(self):
        # The identity is in both locks already; only the edge is new.
        with self.assertRaisesRegex(SystemExit, r"synthetic-app \(\+synthetic-store 1.0.0\)"):
            checks.validate_member_dependencies(
                self.runner_lock("synthetic-codec 2.0.0"),
                {("synthetic-app", "1.0.0"): {self.STORE, self.CODEC}})

    def test_a_removed_or_moved_dependency_is_rejected(self):
        with self.assertRaisesRegex(SystemExit, r"\+synthetic-codec 2.0.0, -synthetic-codec 1.0.0"):
            checks.validate_member_dependencies(
                self.runner_lock("synthetic-codec 1.0.0", "synthetic-store"),
                {("synthetic-app", "1.0.0"): {self.STORE, self.CODEC}})
        with self.assertRaisesRegex(SystemExit, r"-synthetic-store 1.0.0"):
            checks.validate_member_dependencies(
                self.runner_lock("synthetic-codec 2.0.0", "synthetic-store"),
                {("synthetic-app", "1.0.0"): {self.CODEC}})

    def test_registry_and_runner_only_packages_are_not_compared(self):
        checks.validate_member_dependencies(
            self.runner_lock("synthetic-store"),
            {("synthetic-app", "1.0.0"): {self.STORE},
             ("synthetic-unpackaged", "1.0.0"): {self.CODEC}})

    def test_iptv_web_is_validated_with_default_metadata_and_rejects_stale_bridge_edges(self):
        self.assertEqual(
            checks.METADATA_COMMAND,
            ("cargo", "metadata", "--locked", "--format-version", "1"),
        )
        self.assertNotIn("iptv-web", checks.UNPACKAGED_MEMBERS)
        core = ("iptv-core", "1.0.0", None)
        packaged = [
            {"name": "iptv-web", "version": "1.0.0", "dependencies": ["iptv-core", "iptv-nav"]},
            {"name": "iptv-core", "version": "1.0.0"},
            {"name": "iptv-nav", "version": "1.0.0"},
        ]
        with self.assertRaisesRegex(SystemExit, r"iptv-web \(-iptv-nav 1\.0\.0\)"):
            checks.validate_member_dependencies(packaged, {("iptv-web", "1.0.0"): {core}})


class AndroidScreensRunnerLock(unittest.TestCase):
    def test_android_screens_resolves_the_bridge_feature_graph(self):
        self.assertEqual(
            checks.ANDROID_SCREENS_METADATA_COMMAND,
            (*checks.METADATA_COMMAND, "--features", "iptv-app/mixed-screens"),
        )

    def test_requires_android_screens_bridge_and_generated_runner_packages(self):
        bridge = {"name": "patina-android-mixed-screens", "version": "0.1.0"}
        runner = {"name": "nsh-app-patina-android-mixed-screens-23e70098-android", "version": "0.0.0"}
        checks.validate_android_screens_runner_packages([bridge, runner])
        with self.assertRaisesRegex(SystemExit, "patina-android-mixed-screens"):
            checks.validate_android_screens_runner_packages([runner])
        with self.assertRaisesRegex(SystemExit, "Android Screens runner package"):
            checks.validate_android_screens_runner_packages([bridge])


if __name__ == "__main__":
    unittest.main()
