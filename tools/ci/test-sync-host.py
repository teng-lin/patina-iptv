#!/usr/bin/env python3
"""Narrow host tests for tools/sync-host.sh Android renderer selection and staging."""
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SYNC_HOST = ROOT / "tools/sync-host.sh"


def make_executable(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def build_fake_repo(tmp: Path, *, include_bundle: bool = True, apk_app_id: str | None = None) -> tuple[Path, Path]:
    """Create a minimal repo tree that runs the real tools/sync-host.sh against a fake nsh CLI."""
    repo = tmp / "repo"
    (repo / "tools/ci").mkdir(parents=True)
    shutil.copy2(ROOT / "tools/ci/android-verified-ui.py", repo / "tools/ci")
    shutil.copy2(SYNC_HOST, repo / "tools/sync-host.sh")
    (repo / "tools/ci/locked-build-env.sh").write_text("# stub locked env\n", encoding="utf-8")
    ndk = tmp / "ndk"
    ndk.mkdir(parents=True)
    (ndk / "NOTICE.toolchain").write_text("synthetic NDK toolchain notice\n", encoding="utf-8")
    (repo / "tools/ci/android-ndk-env.sh").write_text(
        f'export ANDROID_NDK_HOME="{ndk}"\n',
        encoding="utf-8",
    )
    make_executable(
        repo / "tools/ci/android-tunnel.sh",
        """#!/usr/bin/env bash
set -euo pipefail
jni_dir=$1
shift
for abi in "$@"; do
  mkdir -p "$jni_dir/$abi"
  printf 'tunnel-%s' "$abi" > "$jni_dir/$abi/libiptv_tunnel.so"
  printf 'cpp-%s' "$abi" > "$jni_dir/$abi/libc++_shared.so"
done
""",
    )
    stock_manifest = repo / "crates/iptv-app/nsh.json"
    stock_manifest.parent.mkdir(parents=True)
    stock_manifest.write_text(
        json.dumps({"name": "Patina", "id": "com.hantekllc.iptvrs", "schemes": ["patina"]}) + "\n",
        encoding="utf-8",
    )
    screens_manifest = repo / "mixed/android/screens/nsh.json"
    screens_manifest.parent.mkdir(parents=True)
    screens_manifest.write_text(
        json.dumps({"name": "Patina", "id": "com.hantekllc.iptvrs.mixed", "schemes": ["patina"]}) + "\n",
        encoding="utf-8",
    )

    record = tmp / "nsh-call.json"
    fake_nsh = tmp / "fake-nsh"
    make_executable(
        fake_nsh,
        f"""#!/usr/bin/env python3
import json
import os
from pathlib import Path
import sys
import zipfile

args = sys.argv[1:]
cwd = Path.cwd()
is_screens = cwd.as_posix().endswith("mixed/android/screens")
runtime_dir = "android-release" if is_screens else "android-rust-release"
abi_arg = args[args.index("--abi") + 1]
abis = [a for a in abi_arg.split(",") if a]

Path({str(record)!r}).write_text(json.dumps({{
    "cwd": str(cwd),
    "args": args,
    "PATINA_ANDROID_MIXED_UI": os.environ.get("PATINA_ANDROID_MIXED_UI"),
    "CARGO_PROFILE_RELEASE_LTO": os.environ.get("CARGO_PROFILE_RELEASE_LTO"),
    "CARGO_PROFILE_RELEASE_OPT_LEVEL": os.environ.get("CARGO_PROFILE_RELEASE_OPT_LEVEL"),
}}), encoding="utf-8")

lib_root = cwd / ".nsh/rust-describe" / runtime_dir / "lib"
for abi in abis:
    abi_dir = lib_root / abi
    abi_dir.mkdir(parents=True, exist_ok=True)
    (abi_dir / "libnsh.so").write_bytes(f"elf-{{runtime_dir}}-{{abi}}".encode())

out_dir = cwd / ".nsh/out"
out_dir.mkdir(parents=True, exist_ok=True)
apk = out_dir / "Patina.apk"
app_id = {apk_app_id!r} if {apk_app_id is not None!r} else (
    "com.hantekllc.iptvrs.mixed" if is_screens else "com.hantekllc.iptvrs"
)
with zipfile.ZipFile(apk, "w") as zf:
    zf.writestr("assets/nsh/app.json", json.dumps({{"id": app_id, "schemes": ["patina"]}}))
    if {include_bundle!r}:
        zf.writestr("assets/nsh/bundle.nshc", b"synthetic-nsh-bytecode")
""",
    )
    return repo, fake_nsh


class SyncHostTest(unittest.TestCase):
    def run_sync(self, repo: Path, fake_nsh: Path, *args: str, env_overrides: dict[str, str | None] | None = None):
        env = dict(os.environ)
        env["NSH"] = str(fake_nsh)
        for key in ("PATINA_ANDROID_RENDERER", "ABIS", "PATINA_VPN", "PATINA_ANDROID_MIXED_UI"):
            env.pop(key, None)
        if env_overrides:
            for key, value in env_overrides.items():
                if value is None:
                    env.pop(key, None)
                else:
                    env[key] = value
        return subprocess.run(
            ["bash", str(repo / "tools/sync-host.sh"), *args],
            cwd=repo,
            timeout=30,
            env=env,
            capture_output=True,
            text=True,
        )

    def test_default_renderer_stages_mixed_screens_with_stock_identity(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            tmp = Path(tmpdir)
            repo, fake_nsh = build_fake_repo(tmp, include_bundle=True)
            result = self.run_sync(repo, fake_nsh)
            self.assertEqual(result.returncode, 0, result.stderr)

            call = json.loads((tmp / "nsh-call.json").read_text(encoding="utf-8"))
            self.assertTrue(call["cwd"].endswith("mixed/android/screens"))
            self.assertEqual(call["args"], ["package", "--target", "android", "--abi", "x86_64,arm64-v8a"])
            self.assertEqual(call["PATINA_ANDROID_MIXED_UI"], "1")

            staged = repo / "hosts/android/app/build/nsh"
            self.assertEqual((staged / "renderer").read_text(encoding="utf-8").strip(), "mixed-screens")
            self.assertEqual((staged / "assets/nsh/bundle.nshc").read_bytes(), b"synthetic-nsh-bytecode")
            app_json = json.loads((staged / "assets/nsh/app.json").read_text(encoding="utf-8"))
            self.assertEqual(app_json, {"id": "com.hantekllc.iptvrs", "schemes": ["patina"]})
            # Pilot manifest in mixed/android/screens/nsh.json must remain untouched.
            pilot_manifest = json.loads((repo / "mixed/android/screens/nsh.json").read_text(encoding="utf-8"))
            self.assertEqual(pilot_manifest["id"], "com.hantekllc.iptvrs.mixed")
            for abi in ("x86_64", "arm64-v8a"):
                self.assertTrue((staged / "jniLibs" / abi / "libnsh.so").is_file())

    def test_release_and_vpn_stage_arm_abis_and_tunnel_artifacts(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            tmp = Path(tmpdir)
            repo, fake_nsh = build_fake_repo(tmp, include_bundle=True)
            result = self.run_sync(repo, fake_nsh, "--release", env_overrides={"PATINA_VPN": "1"})
            self.assertEqual(result.returncode, 0, result.stderr)

            call = json.loads((tmp / "nsh-call.json").read_text(encoding="utf-8"))
            self.assertEqual(call["args"], ["package", "--target", "android", "--abi", "arm64-v8a,armeabi-v7a"])
            self.assertEqual(call["CARGO_PROFILE_RELEASE_LTO"], "fat")
            self.assertEqual(call["CARGO_PROFILE_RELEASE_OPT_LEVEL"], "s")

            staged = repo / "hosts/android/app/build/nsh"
            for abi in ("arm64-v8a", "armeabi-v7a"):
                for lib in ("libnsh.so", "libiptv_tunnel.so", "libc++_shared.so"):
                    self.assertTrue((staged / "jniLibs" / abi / lib).is_file(), (abi, lib))
            self.assertTrue((staged / "assets/notices/NDK-toolchain.txt").is_file())

    def test_previous_tsx_restores_only_verified_bytecode_even_without_rebuild(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            tmp = Path(tmpdir)
            repo, fake_nsh = build_fake_repo(tmp)
            helper = repo / "tools/ci/verified_ui.py"
            restore = """
from pathlib import Path
import sys
assert sys.argv[1:3] == ["restore", "android"]
js = Path(sys.argv[3])
assert js.is_absolute() and not js.exists() and not js.with_suffix(".nshc").exists()
js.write_bytes(b"verified-js")
"""
            helper.write_text(restore + 'js.with_suffix(".nshc").write_bytes(b"verified-bytecode")')
            env = {"PATINA_ANDROID_RENDERER": "previous-tsx"}
            staged = repo / "hosts/android/app/build/nsh"
            for args in ([], ["--no-build"]):
                if args:
                    # Reuse must work without Rust tooling and replace stale bytecode.
                    fake_nsh.unlink()
                    (repo / "tools/ci/locked-build-env.sh").write_text("exit 77\n")
                    (staged / "assets/nsh/bundle.nshc").write_bytes(b"stale")
                result = self.run_sync(repo, fake_nsh, *args, env_overrides=env)
                self.assertEqual(result.returncode, 0, result.stderr)
                call = json.loads((tmp / "nsh-call.json").read_text())
                self.assertTrue(call["cwd"].endswith("mixed/android/screens"))
                self.assertEqual(call["PATINA_ANDROID_MIXED_UI"], "1")
                self.assertEqual((staged / "renderer").read_text().strip(), "previous-tsx")
                assets = staged / "assets/nsh"
                self.assertEqual((assets / "bundle.nshc").read_bytes(), b"verified-bytecode")
                self.assertFalse((assets / "bundle.js").exists())
                self.assertEqual(json.loads((assets / "app.json").read_text())["id"], "com.hantekllc.iptvrs")

            bundle = assets / "bundle.nshc"
            verify = [sys.executable, repo / "tools/ci/android-verified-ui.py", "verify", bundle]
            subprocess.run(verify, check=True, timeout=30)
            bundle.write_bytes(b"synthetic-nsh-bytecode")
            mismatch = subprocess.run(verify, capture_output=True, text=True, timeout=30)
            self.assertNotEqual(mismatch.returncode, 0)
            self.assertIn("differs from the verified", mismatch.stderr)

            for failure in ("raise SystemExit(1)", "pass", 'js.with_suffix(".nshc").write_bytes(b"")'):
                helper.write_text(restore + failure)
                result = self.run_sync(repo, fake_nsh, "--no-build", env_overrides=env)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse((staged / "renderer").exists())

    def test_fail_closed_on_invalid_renderer_or_mismatched_assets(self):
        with tempfile.TemporaryDirectory() as tmpdir:
            tmp = Path(tmpdir)
            repo, fake_nsh = build_fake_repo(tmp, include_bundle=False)
            bad = self.run_sync(repo, fake_nsh, env_overrides={"PATINA_ANDROID_RENDERER": "bogus"})
            self.assertNotEqual(bad.returncode, 0)
            self.assertIn("unsupported PATINA_ANDROID_RENDERER=bogus", bad.stderr)

            missing_bundle = self.run_sync(repo, fake_nsh)
            self.assertNotEqual(missing_bundle.returncode, 0)
            self.assertIn("missing non-empty", missing_bundle.stderr)

        with tempfile.TemporaryDirectory() as tmpdir:
            tmp = Path(tmpdir)
            repo, fake_nsh = build_fake_repo(tmp, include_bundle=True)
            for renderer in ("rust", ""):
                result = self.run_sync(repo, fake_nsh, env_overrides={"PATINA_ANDROID_RENDERER": renderer})
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("unsupported PATINA_ANDROID_RENDERER", result.stderr)
            self.assertFalse((tmp / "nsh-call.json").exists())


if __name__ == "__main__":
    unittest.main()
