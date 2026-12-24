"""Resolve the pinned CLI's local compiler before staging changes HOME."""
import os
from pathlib import Path
import platform
import shutil
import sys

if __package__:  # test_components.py imports this as kit.offline.
    from . import toolchain
else:
    import toolchain


def compiler():
    if os.environ.get("NSH_TSC"):
        path = Path(os.environ["NSH_TSC"]).expanduser()
    else:
        base = (Path.home() / "Library/Caches" if sys.platform == "darwin"
                else Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")))
        cache = Path(os.environ.get("NSH_CACHE", base / "nsh"))
        arch = {"x86_64": "x64", "aarch64": "arm64"}.get(platform.machine(), platform.machine())
        path = cache / f"typescript-7.0.2-{sys.platform}-{arch}" / "package/lib/tsc"
        fetched = None if path.is_file() or os.environ.get("NSH_CACHE") else toolchain.installed()
        path = fetched[1] if fetched else path
    if not path.is_file() or not os.access(path, os.X_OK):
        raise SystemExit(f"Missing offline TypeScript compiler at {path}. "
                         "Set NSH_TSC to an executable TypeScript 7.0.2 compiler "
                         "or NSH_CACHE to the populated NSH cache. "
                         "To download both pinned tools, run my_guide.py tools.")
    return str(path.resolve())


def executable():
    runtime = os.environ.get("NSH_RUNTIME")
    chosen = os.environ.get("NSH_CLI") or (str(Path(runtime)/"release/nsh") if runtime else None)
    if not chosen:
        # The fetched copy has the pinned bytes. An nsh on PATH may be another version.
        fetched = toolchain.installed()
        chosen = str(fetched[0]) if fetched else "nsh"
    cli = shutil.which(chosen)
    if not cli:
        raise SystemExit("Set NSH_CLI to the pinned nsh executable, or run my_guide.py tools to download it.")
    return str(Path(cli).resolve())


if __name__ == "__main__":
    print(compiler())
