"""Shared TSX bundle resolution and validation for desktop preview and shot tools."""
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from mixed.desktop_artifact import (  # noqa: E402
    SCREENS_ENTRY,
    verify_bundle_payload,
)

UI_BUNDLE_ENV = "PATINA_PREVIEW_UI_BUNDLE"
RENDERERS = ("mixed-screens", "previous-tsx")
RENDERER_CONFIG = {
    "mixed-screens": {
        "features": "test-support,mixed-screens",
        "entry": SCREENS_ENTRY,
    },
    "previous-tsx": {
        "features": "test-support,mixed-screens",
        "entry": None,
    },
}


def validate_ui_bundle(path, renderer):
    """Checks that `path` is a non-empty .js bundle passing mixed/desktop_artifact.py."""
    bundle = Path(path)
    if bundle.suffix != ".js":
        raise SystemExit(f"{bundle}: expected a .js UI bundle for --renderer {renderer}")
    if not bundle.is_file():
        raise SystemExit(f"{bundle}: UI bundle not found for --renderer {renderer}")
    try:
        payload = bundle.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as error:
        raise SystemExit(f"{bundle}: cannot read UI bundle: {error}") from error
    if not payload.strip():
        raise SystemExit(f"{bundle}: UI bundle is empty")
    try:
        verify_bundle_payload(payload, subject=f"preview ({renderer})")
    except ValueError as error:
        raise SystemExit(f"{bundle}: {error}") from error


def verify_nsh_cli(cli, root=ROOT):
    """Fails closed unless `cli --version` matches `root/nsh.rev`."""
    rev_file = Path(root) / "nsh.rev"
    try:
        revision = rev_file.read_text(encoding="utf-8").strip()
    except OSError as error:
        raise SystemExit(f"cannot read pinned NSH revision {rev_file}: {error}") from error
    if not re.fullmatch(r"[0-9a-f]{7,40}", revision):
        raise SystemExit(f"invalid pinned NSH revision in {rev_file}: {revision!r}")
    try:
        version = subprocess.check_output(
            [cli, "--version"], text=True, stderr=subprocess.STDOUT, timeout=30
        ).strip()
    except (OSError, subprocess.SubprocessError) as error:
        raise SystemExit(f"cannot inspect NSH CLI version at {cli}: {error}") from error
    match = re.fullmatch(r"nsh \S+ \(([0-9a-f]{7,40})(?: nightly \d{4}-\d{2}-\d{2})?\)", version)
    if not match or not revision.startswith(match.group(1)):
        raise SystemExit(f"NSH CLI at {cli} ({version}) does not match nsh.rev ({revision})")
    return cli


def nsh_cli(platform_name=None, root=ROOT):
    """Finds the pinned NSH CLI used to compile TSX preview bundles, or returns None."""
    is_windows = platform_name == "windows" or (platform_name is None and sys.platform == "win32")
    configured = os.environ.get("NSH_CLI")
    if configured:
        candidate = Path(configured).resolve()
        if candidate.is_file() and (is_windows or os.access(candidate, os.X_OK)):
            return verify_nsh_cli(str(candidate), root=root)
        raise SystemExit(f"NSH_CLI points to a missing or non-executable file: {configured}")
    name = "nsh.exe" if is_windows else "nsh"
    sibling = (Path(root).parent / "nsh-patina/target/release" / name).resolve()
    if sibling.is_file() and (is_windows or os.access(sibling, os.X_OK)):
        return verify_nsh_cli(str(sibling), root=root)
    found = shutil.which("nsh")
    if found is None:
        return None
    return verify_nsh_cli(str(Path(found).resolve()), root=root)


def prepare_ui_bundle(
    renderer,
    ui_bundle,
    no_build,
    *,
    target,
    tool_name,
    platform_name=None,
    root=ROOT,
    run=None,
):
    """Resolve current Screens or restore the pinned previous bundle without compiling."""
    if renderer not in RENDERERS:
        raise SystemExit(f"unsupported renderer {renderer!r}")
    target = Path(os.path.abspath(target))
    if renderer == "previous-tsx":
        if ui_bundle is not None:
            raise SystemExit("--ui-bundle cannot be combined with --renderer previous-tsx")
        # Even --no-build must authenticate the previous release, never trust a cached JS file.
        platform = platform_name or {"linux": "linux", "darwin": "macos", "win32": "windows"}.get(sys.platform)
        if platform not in ("linux", "macos", "windows"):
            raise SystemExit("previous-tsx needs a desktop platform")
        target.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix=".restore-", dir=target.parent) as stage:
            staged = Path(stage) / "bundle.js"
            try:
                subprocess.run(
                    [sys.executable, "tools/ci/verified_ui.py", "restore", platform, str(staged)],
                    cwd=root, check=True,
                )
            except (OSError, subprocess.CalledProcessError) as error:
                raise SystemExit(f"cannot restore previous-tsx for {platform}: {error}") from error
            validate_ui_bundle(staged, renderer)
            os.replace(staged, target)
        return target
    if ui_bundle is not None:
        resolved = Path(ui_bundle).resolve()
        validate_ui_bundle(resolved, renderer)
        return resolved
    if no_build:
        if not target.is_file():
            raise SystemExit(
                f"no {renderer} UI bundle is built yet at {target}; "
                "run without --no-build or pass --ui-bundle PATH"
            )
        validate_ui_bundle(target, renderer)
        return target
    if target.is_file() or target.is_symlink():
        target.unlink()
    elif target.exists():
        raise SystemExit(f"{target}: expected a file for the preview bundle")
    cli = nsh_cli(platform_name=platform_name, root=root)
    if cli is None:
        raise SystemExit(
            f"{tool_name} with --renderer {renderer} needs the nsh CLI "
            "(set NSH_CLI, build ../nsh-patina/target/release/nsh, pass --ui-bundle PATH, "
            "or use --renderer previous-tsx)"
        )
    entry = RENDERER_CONFIG[renderer]["entry"]
    target.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".bundle-", dir=target.parent) as stage:
        check = [cli, "check", entry]
        if tsc := os.environ.get("NSH_TSC"):
            check.extend(["--tsc", tsc])
        for command in (check, [cli, "build", entry, "-o", stage]):
            if run is not None:
                code, output = run(command, cwd=root)
                if code != 0:
                    if output:
                        print(output, file=sys.stderr, end="")
                    raise SystemExit(f"failed to compile {entry} for --renderer {renderer}")
            else:
                try:
                    subprocess.run(command, cwd=root, check=True)
                except (OSError, subprocess.CalledProcessError) as error:
                    raise SystemExit(
                        f"failed to compile {entry} for --renderer {renderer}"
                    ) from error
        staged = Path(stage) / "bundle.js"
        validate_ui_bundle(staged, renderer)
        os.replace(staged, target)
    return target
