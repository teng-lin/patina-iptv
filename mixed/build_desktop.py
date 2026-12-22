"""Build the Settings-only desktop entry and publish a verified local executable."""
import json
import mmap
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
NSH = ROOT.parent / "nsh-patina"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=NSH, text=True).strip()


def publish(stage, output):
    with (stage / "build.jsonl").open(encoding="utf-8") as log:
        app = next((m for m in map(json.loads, log)
                    if m.get("executable") and m["target"]["name"] == "iptv-app"), None)
    if not app or "mixed-ui" not in app["features"] or "test-support" in app["features"]:
        raise ValueError("Unexpected desktop artifact or features")
    binary = Path(app["executable"])
    inputs = binary.with_suffix(".d").read_text(encoding="utf-8").replace("\\", "/")
    for component in ("mixed", "device", "model/contract", "view", "editors"):
        present = f"/screens/settings_view/{component}.rs" in inputs
        if present != (component not in ("view", "editors")):
            raise ValueError(f"Unexpected Settings renderer dependency: {component}")
    for lab_only in (
        "/shell/mixed/search.rs",
        "/shell/mixed/sports.rs",
        "/shell/mixed/recordings.rs",
        "/screens/search_view/model.rs",
        "/screens/recordings_view/model.rs",
        "/screens/recordings_view/model/pilot.rs",
        "/screens/sports_view/model.rs",
        "/screens/sports_view/model/pilot.rs",
    ):
        if lab_only in inputs:
            raise ValueError(f"Unexpected experimental lab dependency in Settings-only build: {lab_only}")

    # Concurrent Cargo builds can replace the artifact before we copy it.
    # Validate the copy, then publish with a same-filesystem rename.
    candidate = stage / output.name
    shutil.copy2(binary, candidate)
    bundle = (stage / "bundle.js").read_bytes()
    with candidate.open("rb") as executable:
        with mmap.mmap(executable.fileno(), 0, access=mmap.ACCESS_READ) as image:
            if not bundle or image.find(bundle) == -1:
                raise ValueError("Desktop executable lacks the requested bundle")
    candidate.replace(output)


def main():
    os.chdir(ROOT)
    host = platform.system()
    if host not in ("Linux", "Darwin", "Windows"):
        raise SystemExit("Expected a desktop host")
    if git("rev-parse", "HEAD") != Path("nsh.rev").read_text().strip() or git(
        "status", "--porcelain", "--untracked-files=no"
    ):
        raise SystemExit("Use a clean sibling nsh-patina at the revision in nsh.rev")
    ext = ".exe" if host == "Windows" else ""
    cli = os.getenv("NSH_CLI") or str(NSH / "target/release" / ("nsh" + ext))
    directory = ROOT / "target/mixed-desktop"
    directory.mkdir(parents=True, exist_ok=True)
    output = directory / ("patina" + ext)
    flags = []
    if host == "Darwin":
        arch = {"arm64": "aarch64", "x86_64": "x86_64"}[platform.machine()]
        flags = ["--target", f"{arch}-apple-darwin"]
    with tempfile.TemporaryDirectory(dir=directory) as tmp:
        stage = Path(tmp)
        subprocess.run([cli, "check", "mixed/App.tsx"], check=True)
        subprocess.run([cli, "build", "mixed/App.tsx", "-o", stage], check=True)
        env = dict(os.environ, PATINA_COMPILED_UI=str(stage / "bundle.js"))
        env.setdefault("CARGO_TARGET_DIR", str(directory / "cargo"))
        with (stage / "build.jsonl").open("wb") as log:
            subprocess.run(["cargo", "build", "--locked", "-p", "iptv-app", "--bin",
                            "iptv-app", "--features", "mixed-ui", *flags,
                            "--message-format=json-render-diagnostics"],
                           stdout=log, env=env, check=True)
        publish(stage, output)
        # Keep the exact input available for strict Clippy and diagnostics.
        (stage / "bundle.js").replace(directory / "bundle.js")
    print(f"Built {output}")


if __name__ == "__main__":
    main()
