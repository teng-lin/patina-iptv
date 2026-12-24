"""Exercise the provider and SDK in the Linux app job, reusing the mixed-pilot harness."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
SDK = ROOT / "tools/screen-sdk"
PROVIDER = "host::native::provider::"
SUMMARY = re.compile(r"^test result: ok\. (\d+) passed; 0 failed; 0 ignored; ", re.M)


def launcher_tests():
    suite = unittest.TestSuite(unittest.defaultTestLoader.discover(str(SDK), pattern=name)
                               for name in ("test_launch_view.py", "test_default_install.py"))
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    if not result.wasSuccessful() or not result.testsRun or result.skipped:
        raise RuntimeError("launcher suite failed, skipped or empty")


def kit_tests(env):
    # Resolve the existing compiler before the kit isolates its HOME.
    kit = SDK / "kit"
    compiler = subprocess.run(
        [sys.executable, "-B", str(kit / "offline.py")], env=env,
        check=True, text=True, stdout=subprocess.PIPE, timeout=30,
    ).stdout.strip()
    offline_env = dict(env, NSH_TSC=compiler)
    subprocess.run([sys.executable, "-B", "-m", "unittest", "discover", "-s", str(kit)],
                   env=offline_env, check=True, timeout=300)
    subprocess.run([sys.executable, "-B", str(SDK / "test_components.py")],
                   env=offline_env, check=True, timeout=420)
    subprocess.run([sys.executable, "-B", str(kit / "check_examples.py")],
                   env=offline_env, check=True, timeout=420)
    subprocess.run([sys.executable, "-B", str(ROOT / "mixed/test-guide-services.py")],
                   env=offline_env, check=True, timeout=120)
    subprocess.run([sys.executable, "-B", str(ROOT / "mixed/test-pressroom.py")],
                   env=offline_env, check=True, timeout=120)
    for check in ("mixed/test-ui-updates.py", "tools/ci/test-publish-ui.py"):
        subprocess.run([sys.executable, "-B", str(ROOT / check)],
                       env=offline_env, check=True, timeout=180)
    # Execution requires a private network namespace. Validate the manifest
    # on every runner and run the isolated journeys on a suitable Linux host.
    subprocess.run([sys.executable, "-B", str(SDK / "journeys/qualify.py"), "--check"],
                   env=offline_env, check=True, timeout=120)


def checked_output(command, env):
    result = subprocess.run(command, cwd=ROOT, env=env, text=True, stdout=subprocess.PIPE, timeout=780)
    print(result.stdout, end="", flush=True)
    result.check_returncode()
    return result.stdout


def check_provider(output):
    # The module disappears outside Linux debug builds with provider-lab.
    counts = SUMMARY.findall(output)
    passed = re.findall(r"^test (\S+) \.\.\. ok$", output, re.M)
    if (counts != [str(len(passed))] or len(set(passed)) != len(passed)
            or not all(name.startswith(PROVIDER) for name in passed)
            or PROVIDER + "tests::credential_only_reaches_an_exact_get_including_query" not in passed):
        raise RuntimeError("missing provider tests or authenticated GET regression")


def check_layouts(output):
    # test.sh checks the named workflows with --list before running five groups.
    if SUMMARY.findall(output) != ["3", "1", "3", "3", "3"]:
        raise RuntimeError("expected one passing case for the backdrop and three each for Atlas, withdrawal, Beacon and builtin")


def main(manifest):
    app = Path(json.loads(manifest.read_text(encoding="utf-8"))["app"])
    if not app.is_file():
        raise FileNotFoundError(app)
    env = dict(os.environ, NSH_CLI=os.environ["NSH"], PATINA_MPV_LIB=os.environ["IPTV_RS_MPV_LIB_DIR"])
    launcher_tests()
    # The preceding Settings check populated the pinned compiler cache.
    kit_tests(env)
    # Settings uses a monolithic bundle. Local Plugin.js imports need the split build.
    subprocess.run(["bash", "mixed/run.sh", "--split-desktop"], cwd=ROOT, env=env, check=True, timeout=120)
    bundle = ROOT / "target/mixed/split-desktop/bundle.js"
    check_layouts(checked_output(["bash", "tools/screen-sdk/test.sh", str(app), str(bundle)], env))
    check_provider(checked_output([
        "cargo", "test", "--locked", "-p", "iptv-app", "--lib", "--features",
        "mixed-pilot,provider-lab", PROVIDER, "--", "--format=pretty", "--color=never",
    ], env))


if __name__ == "__main__":
    main(Path(sys.argv[1]))
