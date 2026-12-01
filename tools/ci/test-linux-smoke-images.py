#!/usr/bin/env python3
import contextlib
import importlib.util
import io
from pathlib import Path
import re
import shlex
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


def load(name: str, path: str):
    spec = importlib.util.spec_from_file_location(name, ROOT / path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


images = load("linux_smoke_images", "tools/ci/linux-smoke-images.py")
plan = load("validation_plan", "tools/ci/validation-plan.py")
# Smoke tooling the images add beside Patina's declared runtime dependencies.
TOOLS = {
    "rpm": {"python3", "xwininfo", "xorg-x11-server-Xvfb", "xorg-x11-xauth", "dbus-x11", "procps-ng"},
    "pacman": {"python", "xorg-xwininfo", "xorg-server-xvfb", "xorg-xauth", "dbus", "procps-ng"},
}


def package_dependencies(format_name: str) -> list[str]:
    script = (ROOT / "tools/ci/package-linux.sh").read_text()
    line = re.search(rf"(?m)^\s*{format_name}\) deps=\((.*)\);", script).group(1)
    names = (re.split(r"\s*[<>=]", dependency, maxsplit=1)[0]
             for dependency in re.findall(r"--depends '([^']+)'|--depends (\S+)", line) for dependency in dependency if dependency)
    # The base images provide glibc.
    return sorted(set(names) - {"glibc"})


def installed(format_name: str) -> set[str]:
    text = images.dockerfile(format_name).read_text().replace("\\\n", " ")
    command = re.search(r"(?m)^RUN (?:dnf install -y|pacman -Syu --noconfirm) (.*?) &&", text).group(1)
    return set(shlex.split(command))


class Tags(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.context = Path(self.directory.name)
        (self.context / "helper.sh").write_text("echo one\n")
        (self.context / "Dockerfile.demo-smoke").write_text("FROM scratch\nCOPY helper.sh /helper.sh\n")

    def tearDown(self):
        self.directory.cleanup()

    def test_tags_follow_the_dockerfile_and_the_files_it_copies(self):
        first = images.digest("demo", self.context)
        self.assertEqual(first, images.digest("demo", self.context))
        (self.context / "helper.sh").write_text("echo two\n")
        second = images.digest("demo", self.context)
        self.assertNotEqual(first, second)
        (self.context / "Dockerfile.demo-smoke").write_text("FROM scratch\nCOPY helper.sh /helper.sh\nRUN true\n")
        self.assertNotIn(images.digest("demo", self.context), (first, second))

    def test_executable_bit_changes_the_tag(self):
        first = images.digest("demo", self.context)
        (self.context / "helper.sh").chmod(0o755)
        self.assertNotEqual(first, images.digest("demo", self.context))

    def test_unrelated_context_files_do_not_change_the_tag(self):
        first = images.digest("demo", self.context)
        (self.context / "smoke-desktop.py").write_text("print()\n")
        self.assertEqual(first, images.digest("demo", self.context))

    def test_reference_is_the_shared_repository(self):
        self.assertRegex(images.ref("demo", self.context), r"^ghcr\.io/teng-lin/patina-smoke:demo-[0-9a-f]{16}$")
        self.assertEqual(images.names(self.context), ["demo"])
        with self.assertRaises(SystemExit):
            images.ref("missing", self.context)

    def test_missing_copied_file_is_refused(self):
        (self.context / "helper.sh").unlink()
        with self.assertRaises(SystemExit):
            images.digest("demo", self.context)

    def test_copy_parsing(self):
        text = ("FROM a AS b\nCOPY --chown=0:0 one.sh \\\n  two.sh /dst/\nADD three.txt /x\n"
                "COPY --from=b /built /built\nRUN echo COPY not.sh /x\n# COPY comment.sh /x\n")
        self.assertEqual(images.copied_sources(text), ["one.sh", "two.sh", "three.txt"])
        self.assertEqual(images.copied_sources('COPY --chmod=755 ["a b.sh", "/c.sh", "/dst/"]\n'), ["a b.sh", "c.sh"])
        self.assertEqual(images.copied_sources('COPY\t["d.sh", "/dst/"]\n\n'), ["d.sh"])
        for source in ("*.sh", "https://example.invalid/file"):
            with self.subTest(source=source), self.assertRaises(SystemExit):
                images.copied_sources(f"COPY {source} /x\n")


class Prepare(unittest.TestCase):
    def setUp(self):
        self.calls = []
        self.original = images.run, images.build

    def tearDown(self):
        images.run, images.build = self.original

    def fake(self, succeeding: set[str]):
        def run(command, quiet=False):
            self.calls.append(command[1])
            return command[1] in succeeding
        images.run = run
        images.build = lambda name, image, pull: self.calls.append("build")

    def test_pulled_image_is_used(self):
        self.fake({"pull"})
        images.prepare("rpm")
        self.assertEqual(self.calls, ["pull"])

    def test_local_copy_is_used_before_a_rebuild(self):
        self.fake({"image"})
        images.prepare("rpm")
        self.assertEqual(self.calls, ["pull", "image"])

    def test_missing_image_is_built(self):
        self.fake(set())
        images.prepare("rpm")
        self.assertEqual(self.calls, ["pull", "image", "build"])

    def test_ubuntu_image_builds_through_the_runner_mirrors(self):
        commands = []
        images.run = lambda command, quiet=False: commands.append(command) or True
        images.build = self.original[1]
        for name in ("appimage", "rpm"):
            images.build(name, "image", pull=True)
        appimage, rpm = commands
        self.assertEqual(appimage[2], "--build-arg")
        self.assertTrue(appimage[3].startswith("APT_MIRRORS="))
        self.assertNotIn("--build-arg", rpm)
        self.assertIn("--pull", rpm)

    def test_publish_if_missing_skips_an_existing_tag(self):
        self.fake({"manifest", "push"})
        with contextlib.redirect_stderr(io.StringIO()):
            images.publish("rpm", if_missing=True)
        self.assertEqual(self.calls, ["manifest"])
        self.calls.clear()
        images.publish("rpm")
        self.assertEqual(self.calls, ["build", "push"])


class Repository(unittest.TestCase):
    def test_every_image_is_published(self):
        workflow = (ROOT / ".github/workflows/smoke-images.yml").read_text()
        matrix = re.search(r"(?m)^ +image: \[(.*)\]$", workflow).group(1)
        self.assertEqual(sorted(name.strip() for name in matrix.split(",")), images.names())
        for path in ("tools/ci/**", ".github/workflows/smoke-images.yml"):
            self.assertIn(f"      - {path}\n", workflow)
        self.assertIn("packages: write", workflow)
        self.assertIn("IF_MISSING: ${{ github.event_name == 'push' && 'true' || '' }}", workflow)
        self.assertIn("cron:", workflow)

    def test_image_inputs_select_linux_packaging(self):
        # The publish workflow watches tools/ci; PRs must also run the smoke.
        for name in images.names():
            dockerfile = images.dockerfile(name)
            for source in [dockerfile.name, *images.copied_sources(dockerfile.read_text())]:
                path = f"tools/ci/{source}"
                with self.subTest(path=path):
                    platforms = [entry["platform"] for entry in plan.select([path])["package_matrix"]["include"]]
                    self.assertIn("linux", platforms)

    def test_every_image_runs_prebuilt_and_offline(self):
        check = (ROOT / "tools/ci/check-linux-packages.sh").read_text()
        self.assertIn('python3 tools/ci/linux-smoke-images.py prepare "$1"', check)
        self.assertIn("--network=none", check)
        self.assertNotIn("docker build", check)
        for name in images.names():
            self.assertRegex(check, rf"(?m)^smoke {name}\b")

    def test_smoke_script_is_mounted_not_baked_in(self):
        for name in images.names():
            text = images.dockerfile(name).read_text()
            self.assertNotIn("smoke-desktop.py /", text.split("ENTRYPOINT", 1)[0], name)

    def test_images_hold_exactly_the_declared_runtime_dependencies(self):
        # --network=none forbids fetching a missing dependency, and an extra
        # one would hide a dependency the package stopped declaring.
        for format_name in ("rpm", "pacman"):
            with self.subTest(format=format_name):
                declared = set(package_dependencies(format_name))
                self.assertTrue(declared)
                self.assertEqual(installed(format_name) - TOOLS[format_name], declared - TOOLS[format_name])
                self.assertLessEqual(declared, installed(format_name))

    def test_installs_never_reach_a_repository(self):
        self.assertIn("dnf install -y --disablerepo='*' /packages/*.rpm", images.dockerfile("rpm").read_text())
        self.assertIn("pacman -U --noconfirm /packages/", images.dockerfile("pacman").read_text())


if __name__ == "__main__":
    unittest.main()
