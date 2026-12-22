#!/usr/bin/env python3
"""Tests for tools/ci/shipped-features.py, without running Cargo."""
import importlib.util
import io
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("shipped_features", ROOT / "tools/ci/shipped-features.py")
shipped = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(shipped)

# Trimmed from real `cargo tree -e normal,features --prefix none -f '{p}|{f}'`
# output of the app with and without test-support.
CLEAN = """\
iptv-app v0.2.5 (/w/crates/iptv-app)|
iptv-import feature "default"
iptv-import v0.2.5 (/w/crates/iptv-import)|
iptv-net v0.2.5 (/w/crates/iptv-net)|vpn
iptv-net v0.2.5 (/w/crates/iptv-net)|vpn (*)
iptv-runtime feature "native"
iptv-runtime v0.2.5 (/w/crates/iptv-runtime)|default,native
tokio v1.48.0|rt,sync
"""
CLEAN_ANDROID_SCREENS = """\
patina-android-mixed-screens v0.1.0 (/w/mixed/android/screens/bridge)|
iptv-app feature "mixed-screens"
iptv-app v0.2.5 (/w/crates/iptv-app)|mixed-screens,mixed-ui
iptv-import feature "default"
iptv-import v0.2.5 (/w/crates/iptv-import)|
iptv-net v0.2.5 (/w/crates/iptv-net)|vpn
iptv-runtime feature "native"
iptv-runtime v0.2.5 (/w/crates/iptv-runtime)|default,native
"""
TEST_BUILD = """\
iptv-app v0.2.5 (/w/crates/iptv-app)|test-support,work-ledger
iptv-import feature "work-ledger"
iptv-import v0.2.5 (/w/crates/iptv-import)|work-ledger
iptv-net v0.2.5 (/w/crates/iptv-net)|test-support,vpn,work-ledger (*)
iptv-runtime feature "test-pin-cost"
iptv-runtime v0.2.5 (/w/crates/iptv-runtime)|native,test-pin-cost,test-support,work-ledger
iptv-test-headless v0.2.5 (/w/crates/iptv-test-headless)|boundary-audit
"""


class Runner:
    """A fake `subprocess.run` answering each query from `answer(argv)`."""

    def __init__(self, answer):
        self.answer = answer
        self.calls = []

    def __call__(self, argv, **_):
        self.calls.append(argv)
        return subprocess.CompletedProcess(argv, 0, stdout=self.answer(argv), stderr="")


def is_control(argv):
    return "iptv-app/test-support" in argv


def is_android_screens(argv):
    return any("mixed/android/screens" in part or part.endswith("/android/Cargo.toml") for part in argv)


def clean_for(argv):
    return CLEAN_ANDROID_SCREENS if is_android_screens(argv) else CLEAN


class ShippedFeatures(unittest.TestCase):
    def test_reads_both_package_and_feature_nodes(self):
        packages = shipped.enabled(TEST_BUILD)
        self.assertEqual(packages["iptv-import"], {"work-ledger"})
        self.assertEqual(packages["iptv-net"], {"test-support", "vpn", "work-ledger"})
        self.assertEqual(shipped.enabled(CLEAN)["tokio"], {"rt", "sync"})
        self.assertEqual(shipped.enabled(CLEAN)["iptv-app"], set())
        # A feature node alone is enough.
        self.assertEqual(shipped.enabled('iptv-import feature "work-ledger"\n'),
                         {"iptv-import": {"work-ledger"}})

    def test_a_clean_graph_has_no_problems(self):
        self.assertEqual(shipped.problems(shipped.enabled(CLEAN)), [])

    def test_the_ledger_test_support_and_the_harness_are_problems(self):
        self.assertEqual(shipped.problems(shipped.enabled(TEST_BUILD)), [
            "iptv-app/test-support", "iptv-app/work-ledger", "iptv-import/work-ledger",
            "iptv-net/test-support", "iptv-net/work-ledger", "iptv-runtime/test-pin-cost",
            "iptv-runtime/test-support", "iptv-runtime/work-ledger", "package iptv-test-headless",
        ])
        # Any package's test-support, not only ours.
        self.assertEqual(shipped.problems({"some-crate": {"test-support"}}), ["some-crate/test-support"])

    def test_every_shipped_build_is_queried_and_passes_when_clean(self):
        runner = Runner(lambda argv: TEST_BUILD if is_control(argv) else clean_for(argv))
        out = io.StringIO()
        self.assertEqual(shipped.check(runner=runner, out=out), 0, out.getvalue())
        queried = [call for call in runner.calls if not is_control(call)]
        self.assertEqual(len(queried), len(shipped.builds()))
        for argv in runner.calls:
            self.assertEqual(argv[:8], ["cargo", "tree", "--locked", "-e", "normal,features",
                                        "--prefix", "none", "-f"])
            self.assertIn("--target", argv)

    def test_a_shipped_build_with_the_ledger_fails(self):
        def answer(argv):
            return TEST_BUILD if is_control(argv) or "aarch64-linux-android" in argv else clean_for(argv)
        out = io.StringIO()
        self.assertEqual(shipped.check(runner=Runner(answer), out=out), 1)
        self.assertIn("error: iptv-app on aarch64-linux-android turns on test-only features: "
                      "iptv-app/test-support", out.getvalue())

    def test_a_shipped_build_with_only_the_pin_test_cost_fails(self):
        pin_cost = CLEAN.replace("|default,native", "|default,native,test-pin-cost")
        def answer(argv):
            return TEST_BUILD if is_control(argv) else pin_cost if "aarch64-apple-ios" in argv else clean_for(argv)
        out = io.StringIO()
        self.assertEqual(shipped.check(runner=Runner(answer), out=out), 1)
        self.assertIn("error: iptv-app on aarch64-apple-ios turns on test-only features: "
                      "iptv-runtime/test-pin-cost\n", out.getvalue())

    def test_android_screens_bridge_is_queried_for_both_android_targets_alongside_rust_rollback(self):
        manifest, features = shipped.android_screens_bridge()
        self.assertEqual(manifest, "mixed/android/screens/bridge/Cargo.toml")
        self.assertEqual(features, [])
        all_builds = dict(shipped.builds())
        for target in shipped.ANDROID_TARGETS:
            # Explicit `PATINA_ANDROID_RENDERER=rust` rollback remains audited.
            self.assertIn(f"iptv-app on {target}", all_builds)
            # Production default `PATINA_ANDROID_RENDERER=mixed-screens` bridge is audited.
            screens_args = all_builds[f"patina-android-mixed-screens on {target}"]
            self.assertEqual(screens_args, ["--manifest-path", manifest, "--target", target])

    def test_android_screens_bridge_with_forbidden_feature_or_harness_fails(self):
        screens_test_build = TEST_BUILD.replace(
            "|test-support,work-ledger", "|mixed-screens,mixed-ui,test-support,work-ledger")
        def answer(argv):
            if is_control(argv):
                return TEST_BUILD
            if is_android_screens(argv) and "armv7-linux-androideabi" in argv:
                return screens_test_build
            return clean_for(argv)
        out = io.StringIO()
        self.assertEqual(shipped.check(runner=Runner(answer), out=out), 1)
        self.assertIn("error: patina-android-mixed-screens on armv7-linux-androideabi turns on "
                      "test-only features:", out.getvalue())
        self.assertIn("iptv-runtime/test-pin-cost", out.getvalue())
        self.assertIn("package iptv-test-headless", out.getvalue())

    def test_android_screens_bridge_missing_mixed_screens_feature_fails(self):
        def answer(argv):
            if is_control(argv):
                return TEST_BUILD
            return CLEAN
        out = io.StringIO()
        self.assertEqual(shipped.check(runner=Runner(answer), out=out), 1)
        self.assertIn("error: patina-android-mixed-screens on aarch64-linux-android is missing "
                      "expected production features: iptv-app/mixed-screens", out.getvalue())

    def test_android_screens_control_going_blind_fails_before_reading_shipped_builds(self):
        def answer(argv):
            if is_control(argv) and is_android_screens(argv):
                return CLEAN_ANDROID_SCREENS
            return TEST_BUILD if is_control(argv) else clean_for(argv)
        runner = Runner(answer)
        out = io.StringIO()
        self.assertEqual(shipped.check(runner=runner, out=out), 1)
        self.assertIn("patina-android-mixed-screens with test-support", out.getvalue())
        self.assertIn("proves nothing", out.getvalue())
        self.assertEqual(len(runner.calls), 2)

    def test_android_screens_runner_argument_audits_generated_runner_and_fails_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            runner_dir = Path(directory) / "rust-describe"
            manifest = runner_dir / "android" / "Cargo.toml"
            manifest.parent.mkdir(parents=True)
            manifest.write_text("[package]\nname = 'dummy'\nversion = '0.0.0'\n", encoding="utf-8")

            runner = Runner(lambda argv: TEST_BUILD if is_control(argv) else clean_for(argv))
            out = io.StringIO()
            self.assertEqual(
                shipped.check(runner=runner, out=out, android_screens_runner=runner_dir),
                0,
                out.getvalue(),
            )
            runner_calls = [call for call in runner.calls if str(manifest) in call]
            self.assertEqual(len(runner_calls), len(shipped.ANDROID_TARGETS))
            for call in runner_calls:
                self.assertIn("--no-default-features", call)
                self.assertIn("js,svg", call)

            # Missing runner manifest fails closed.
            with self.assertRaises(SystemExit):
                shipped.android_screens_runner_builds(Path(directory) / "missing")

    def test_a_control_without_the_pin_test_cost_is_blind(self):
        no_pin_cost = TEST_BUILD.replace('iptv-runtime feature "test-pin-cost"\n', "").replace(
            "native,test-pin-cost,", "native,")
        runner = Runner(lambda argv: no_pin_cost)
        out = io.StringIO()
        self.assertEqual(shipped.check(runner=runner, out=out), 1)
        self.assertIn("no iptv-runtime/test-pin-cost", out.getvalue())
        self.assertEqual(len(runner.calls), 1)

    def test_a_blind_query_fails_before_reading_any_shipped_build(self):
        runner = Runner(lambda argv: CLEAN)
        out = io.StringIO()
        self.assertEqual(shipped.check(runner=runner, out=out), 1)
        self.assertIn("proves nothing", out.getvalue())
        self.assertEqual(len(runner.calls), 1)

    def test_the_build_list_matches_the_release_recipes(self):
        names = [name for name, _ in shipped.builds()]
        for package in ("iptv-app", "patina-android-mixed-screens", "iptv-tunnel", "iptv-web"):
            self.assertTrue(any(name.startswith(package + " ") for name in names), package)
        # The app ships with nsh.json's features, which are none today.
        self.assertEqual(shipped.app_features(), [])
        self.assertIn(
            ["-p", "iptv-app", "--target", "aarch64-apple-ios", "--features", "mixed-screens,nsh-platform-ios/js"],
            [args for _, args in shipped.builds()],
        )
        # sync-host.sh --release's default ABIs, as Rust targets.
        sync_host = (ROOT / "tools/sync-host.sh").read_text(encoding="utf-8")
        abis = re.search(r'= "--release" \]; then\n(?:.*\n)*?\s*abis=\$\{ABIS:-([^}]+)\}', sync_host)[1]
        triples = {"arm64-v8a": "aarch64-linux-android", "armeabi-v7a": "armv7-linux-androideabi",
                   "x86_64": "x86_64-linux-android", "x86": "i686-linux-android"}
        # The release's Android ABI matrix (unsigned-candidate.yml).
        workflow = (ROOT / ".github/workflows/unsigned-candidate.yml").read_text(encoding="utf-8")
        matrix = re.search(r"\n\s*abi: \[([^\]]+)\]", workflow)[1]
        for abi in {*abis.split(","), *(abi.strip() for abi in matrix.split(","))}:
            self.assertIn(triples[abi], shipped.SHIPPED["iptv-app"], abi)
        # Each shipped manifest-path build exists.
        for _, arguments in shipped.builds():
            if "--manifest-path" in arguments:
                self.assertTrue((ROOT / arguments[arguments.index("--manifest-path") + 1]).is_file())



def drift_of(line, where="release.yml:1", text=""):
    command = shipped.parse(where, line, text)
    return None if command is None else shipped.drift([command])


class ReleaseRecipe(unittest.TestCase):
    def test_reads_the_commands_the_release_runs(self):
        cargo = shipped.parse("x:1", '  "${IPTV_REAL_CARGO:-cargo}" build --locked --release -p iptv-tunnel '
                                     '--target "$target"')
        self.assertEqual((cargo.packages, cargo.targets, cargo.feature_flags), (["iptv-tunnel"], ["$target"], []))
        nsh = shipped.parse("x:1", '(cd crates/iptv-app && "$NSH" package . --target ios --icon i.png -o out)')
        self.assertEqual((nsh.packages, nsh.targets), (["iptv-app"], ["nsh:ios"]))
        tool = shipped.parse("x:1", 'cargo build --release --locked --manifest-path ../n/Cargo.toml -p nsh-cli')
        self.assertEqual(tool.packages, ["nsh-cli"])
        powershell = "$buildArgs = @('build', '--locked', '-p', 'iptv-app')\nif ($Release) { $buildArgs += '--release' }\n"
        built = shipped.parse("x:3", "        & cargo @buildArgs", powershell)
        self.assertEqual((built.packages, built.unreadable), (["iptv-app"], False))
        # Commands quoted in messages, and prose, are not commands.
        for line in ('echo "  cargo install cargo-about --version 0.9.3 --features cli --locked" >&2',
                     '"Run: cargo build --release -p nsh-cli"',
                     "description: Restore and save bulk Cargo build caches"):
            self.assertIsNone(shipped.parse("x:1", line), line)

    def test_known_builds_pass(self):
        for line in ("cargo build --locked --release -p iptv-tunnel",
                     "cargo build --locked --release -p patina-android-mixed-screens --target aarch64-linux-android",
                     "run: cargo build --release --locked --manifest-path ../nsh-patina/Cargo.toml -p nsh-cli",
                     '(cd "$app" && "$nsh" package --target android --abi "$abis")',
                     '(cd "$root/mixed/android/screens" && "$nsh" package --target android --abi "$abis")',
                     'cargo install "$TOOL_NAME" --version "$TOOL_VERSION" --locked "${args[@]}"'):
            self.assertEqual(drift_of(line), [], line)

    def test_android_screens_recipe_commands_preserve_bans(self):
        self.assertTrue(any("test-only feature" in p for p in drift_of(
            "cargo build --release -p patina-android-mixed-screens --features work-ledger")))
        self.assertNotEqual(drift_of(
            "cargo build --release -p patina-android-mixed-screens --all-features"), [])
        self.assertIn("does not list", " ".join(drift_of(
            "cargo build --release -p patina-android-mixed-screens --target x86_64-unknown-linux-gnu")))
        self.assertIn("cannot read", " ".join(drift_of(
            'cargo build --release -p patina-android-mixed-screens "$EXTRA"')))

    def test_a_test_feature_in_a_release_build_fails(self):
        # The review's mutation d3.
        found = drift_of("        run: cargo build --release -p iptv-app --features iptv-app/test-support")
        self.assertTrue(any("test-only feature" in problem for problem in found), found)
        for flags in ("-F work-ledger", "--features=iptv-runtime/test-support", "-F iptv-runtime/test-pin-cost",
                      "--all-features",
                      "--no-default-features", "--features vpn"):
            self.assertNotEqual(drift_of(f"cargo build --release -p iptv-app {flags}"), [], flags)

    def test_an_unknown_package_target_or_platform_fails(self):
        self.assertIn("neither in SHIPPED nor in TOOLS", drift_of("cargo build --release -p iptv-test-headless")[0])
        self.assertIn("builds no package", drift_of("cargo build --release")[0])
        self.assertIn("does not list", drift_of("cargo build -p iptv-tunnel --target riscv64gc-unknown-linux-gnu")[0])
        self.assertIn("NSH_PLATFORMS", drift_of('"$NSH" package --target windows .')[0])
        self.assertIn("cannot read", drift_of('cargo build -p iptv-app "${extra[@]}"')[0])

    def test_every_way_to_call_cargo_is_read(self):
        # The round-3 review's forms: each builds an unknown package, so each must fail.
        for line in ("cargo +stable build --release -p iptv-test-headless",
                     '"$CARGO" build --release -p iptv-test-headless',
                     "${CARGO} build --release -p iptv-test-headless",
                     "cargo --locked build --release -p iptv-test-headless",
                     "cargo --config net.offline=true build -p iptv-test-headless",
                     "cargo b --release -p iptv-test-headless",
                     "cargo run --release -p iptv-test-headless",
                     "cargo r -p iptv-test-headless -- --flag",
                     "cd x && cargo build -p iptv-test-headless"):
            found = drift_of(line)
            self.assertTrue(found and "iptv-test-headless" in found[0], (line, found))
        # A variable argument to a shipped build cannot be read, quoted or not.
        for line in ("cargo build --release -p iptv-app $EXTRA_FEATURES",
                     'cargo build --release -p iptv-app "$EXTRA"',
                     "cargo build -p iptv-app ${EXTRA}"):
            self.assertIn("cannot read", " ".join(drift_of(line)), line)
        # A variable as the value of a known option is fine; arguments after `--` belong to the program.
        self.assertEqual(drift_of('cargo build --release -p iptv-tunnel --target "$target" --target-dir "$dir"'), [])
        self.assertEqual(drift_of('cargo run --locked -p xtask -- android --release "${args[@]}"'), [])
        # Not a build: other subcommands, cargo-named tools, prose.
        for line in ("cargo tree -p iptv-app --features test-support", "cargo --version", "cargo-about generate x",
                     "cargo fmt --check", "tools/cargo-slot build -p x"):
            self.assertIsNone(shipped.parse("x:1", line), line)

    def test_a_powershell_array_that_cannot_be_read_whole_is_unreadable(self):
        base = "$buildArgs = @('build', '--locked', '-p', 'iptv-app')\n"
        self.assertEqual(drift_of("& cargo @buildArgs", text=base + "if ($Release) { $buildArgs += '--release' }\n"), [])
        for added in ('$buildArgs += "--features", "work-ledger"', "$buildArgs += $extraArgs"):
            found = drift_of("& cargo @buildArgs", text=base + added + "\n")
            self.assertTrue(found, added)

    def test_every_command_on_a_chained_line_is_read(self):
        found = drift_of("cargo build -p iptv-app && cargo build -p iptv-app --features work-ledger")
        self.assertTrue(any("test-only feature" in problem for problem in found), found)
        found = drift_of("cargo build -p iptv-app; cargo build -p iptv-test-headless")
        self.assertTrue(any("iptv-test-headless" in problem for problem in found), found)
        self.assertEqual(drift_of("cargo build -p iptv-app && cargo build -p iptv-tunnel"), [])

    def test_attached_option_values_are_read(self):
        # Cargo 1.99.1 takes each of these spellings (checked: it reports the feature, target or package missing).
        self.assertIn("test-only feature", " ".join(drift_of("cargo build -p iptv-app -Fwork-ledger")))
        self.assertIn("does not list", " ".join(drift_of("cargo build -p iptv-app --target=riscv64gc-unknown-linux-gnu")))
        self.assertIn("iptv-test-headless", " ".join(drift_of("cargo build -piptv-test-headless")))
        self.assertIn("x/Cargo.toml", " ".join(drift_of("cargo build --manifest-path=x/Cargo.toml")))
        self.assertEqual(drift_of('cargo build -p iptv-tunnel --target="$target"'), [])

    def test_a_separator_without_spaces_or_a_shell_keyword_still_splits(self):
        # The reviewer's line: `--all-features;` was never matched by a split on ` ; `.
        line = "if cargo build -p iptv-tunnel --release; then cargo build -p iptv-tunnel --all-features; fi"
        found = drift_of(line)
        self.assertTrue(any("--all-features" in problem for problem in found), found)
        for chain in ("cargo build -p iptv-app;cargo build -p iptv-app --features work-ledger",
                      "cargo build -p iptv-app&&cargo build -p iptv-app --features work-ledger",
                      "true||cargo build -p iptv-app --features work-ledger",
                      "echo x|cargo build -p iptv-app --features work-ledger",
                      "echo hi && cargo build -p iptv-app --features work-ledger",
                      "if true; then cargo build -p iptv-app --features work-ledger; fi",
                      "if true then cargo build -p iptv-app --features work-ledger",
                      "for t in a b; do cargo build -p iptv-app --features work-ledger; done",
                      "for t in a b do cargo build -p iptv-app --features work-ledger",
                      "if true; then :; else cargo build -p iptv-app --features work-ledger; fi",
                      "cargo build -p iptv-app & cargo build -p iptv-app --features work-ledger"):
            self.assertTrue(any("test-only feature" in problem for problem in drift_of(chain) or []), chain)
        # A separator in quotes or after a backslash, and a redirection, split nothing.
        self.assertEqual(shipped.split_chain('echo "a;b" && cargo build 2>&1 | tee x'),
                         ['echo "a;b" ', ' cargo build 2>&1 ', ' tee x'])
        self.assertEqual(shipped.split_chain("cargo build -p iptv-app &> log"), ["cargo build -p iptv-app &> log"])
        self.assertEqual(shipped.split_chain(r"cargo build -p a\;b"), [r"cargo build -p a\;b"])
        self.assertEqual(shipped.split_chain("cargo build --do-it -p x"), ["cargo build --do-it -p x"])
        self.assertEqual(drift_of("cargo build -p iptv-tunnel;cargo build -p iptv-tunnel"), [])

    def test_the_equals_spelling_of_package_is_read(self):
        # Cargo takes `-p=name` and `--package=name` as it takes `-p name`.
        for spelling in ("-p=iptv-test-headless", "--package=iptv-test-headless",
                         "-p iptv-test-headless", "--package iptv-test-headless"):
            self.assertIn("iptv-test-headless", " ".join(drift_of(f"cargo build {spelling}") or []), spelling)
        self.assertEqual(shipped.parse("x:1", "cargo build -p=iptv-tunnel").packages, ["iptv-tunnel"])
        self.assertEqual(shipped.parse("x:1", "cargo build --package=iptv-tunnel").packages, ["iptv-tunnel"])
        self.assertIn("test-only feature", " ".join(drift_of("cargo build -p=iptv-app -F=work-ledger")))

    def test_a_powershell_variable_is_matched_whatever_its_case(self):
        base = "$buildArgs = @('build', '--locked', '-p', 'iptv-app')\n"
        for added in ("$BuildArgs += '--features', 'work-ledger'", "$BUILDARGS += '--all-features'",
                      "$buildargs += '--features=iptv-runtime/test-support'"):
            found = drift_of("& cargo @buildArgs", text=base + added + "\n")
            self.assertTrue(found, added)
        # And the call may use another case than the assignment.
        found = drift_of("& cargo @BUILDARGS", text=base + "$buildArgs += '--all-features'\n")
        self.assertTrue(found)
        self.assertEqual(drift_of("& cargo @BuildArgs", text=base + "$BuildArgs += '--release'\n"), [])

    def test_a_release_action_is_read_from_action_yaml_and_a_missing_one_fails(self):
        for metadata, expected in (("action.yaml", "test-only feature"), (None, "no action.yml or action.yaml")):
            with self.subTest(metadata=metadata), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                (root / ".github/workflows").mkdir(parents=True)
                (root / shipped.RELEASE_WORKFLOW).write_text("steps:\n  - uses: ./.github/actions/tool\n")
                if metadata:
                    (root / ".github/actions/tool").mkdir(parents=True)
                    (root / ".github/actions/tool" / metadata).write_text(
                        "runs:\n  steps:\n    - run: cargo build --release -p iptv-app --features work-ledger\n")
                out = io.StringIO()
                runner = Runner(lambda argv: self.fail("no query runs while the recipe drifts"))
                self.assertEqual(shipped.check(root=root, runner=runner, out=out), 1)
                self.assertIn(expected, out.getvalue())

    def test_artifact_workflows_outside_the_release_are_named(self):
        found, called = shipped.release_files()
        for workflow, reason in shipped.OTHER_ARTIFACTS.items():
            self.assertTrue((shipped.ROOT / workflow).is_file(), workflow)
            self.assertTrue(reason, workflow)
            self.assertNotIn(workflow, found + sorted(called), f"{workflow} is in the release; drop it here")
        self.assertIn(".github/actions/android/action.yml", found)

    def test_the_recipe_is_found_through_workflows_actions_and_scripts(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            files = {
                ".github/workflows/release.yml": "jobs:\n  a:\n    uses: ./.github/workflows/unsigned-candidate.yml\n"
                                                 "  b:\n    uses: ./.github/workflows/validation.yml\n",
                ".github/workflows/unsigned-candidate.yml": "steps:\n  - uses: ./.github/actions/tool\n"
                                                            "  - run: bash tools/ci/package.sh\n",
                ".github/workflows/validation.yml": "steps:\n  - run: cargo build -p iptv-app --features test-support\n",
                ".github/actions/tool/action.yml": "runs:\n  steps:\n    - run: cargo build -p nsh-cli\n",
                "tools/ci/package.sh": "bash tools/ci/inner.sh\n",
                "tools/ci/inner.sh": "# cargo build -p commented\ncargo build --release \\\n  -p iptv-ui-preview\n",
            }
            for name, text in files.items():
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_text(text)
            found, called = shipped.release_files(root)
            self.assertNotIn(".github/workflows/validation.yml", found, "the test gate is not read")
            self.assertEqual(called, {".github/workflows/unsigned-candidate.yml", ".github/workflows/validation.yml"})
            commands = shipped.build_commands(root)
            self.assertEqual(sorted(package for command in commands for package in command.packages),
                             ["iptv-ui-preview", "nsh-cli"])
            out = io.StringIO()
            runner = Runner(lambda argv: self.fail("no query runs while the recipe drifts"))
            self.assertEqual(shipped.check(root=root, runner=runner, out=out), 1)
            self.assertIn("tools/ci/inner.sh:2", out.getvalue())

    def test_every_workflow_release_calls_is_read_or_a_named_test_gate(self):
        found, called = shipped.release_files()
        for workflow in called:
            self.assertTrue(workflow in found or workflow in shipped.TEST_GATES, workflow)
        self.assertIn(".github/workflows/unsigned-candidate.yml", found)
        # The real recipe: every package it builds is known, nothing drifts.
        commands = shipped.build_commands()
        self.assertEqual(shipped.drift(commands), [])
        packages = {package for command in commands for package in command.packages}
        self.assertTrue({"iptv-app", "iptv-tunnel", "nsh-cli"} <= packages, packages)


if __name__ == "__main__":
    unittest.main()
