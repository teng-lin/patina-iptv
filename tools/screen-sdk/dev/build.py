#!/usr/bin/env python3
"""Stage a private Linux reload host, optionally building it from offline inputs."""
import argparse
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile

HERE = Path(__file__).resolve().parent
PATCH = HERE / "nsh-linux-chunk-loader.patch"
CARGO = ["cargo", "build", "--locked", "-p", "iptv-app", "--features", "mixed-screens", "--bin", "iptv-app"]


def git(root, *args, **kwargs):
    return subprocess.run(["git", "--no-optional-locks", *args], cwd=root, check=True, **kwargs)


def snapshot(source, dest):
    # ls-files also lists tracked deletions. Do not resurrect them from the index.
    listed = git(source, "ls-files", "-z", "--cached", "--others", "--exclude-standard",
                 "--deduplicate", stdout=subprocess.PIPE).stdout
    for raw in listed.split(b"\0"):
        if not raw:
            continue
        name = Path(os.fsdecode(raw))
        path = source / name
        if path.resolve() != path:
            raise ValueError(f"refusing symlink in Patina source: {name}")
        try:
            info = path.lstat()
        except FileNotFoundError:
            continue
        if not stat.S_ISREG(info.st_mode):
            raise ValueError(f"expected a regular Patina source file: {name}")
        target = dest / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(path, target)
        after = path.lstat()
        if (info.st_ino, info.st_mtime_ns, info.st_size) != (after.st_ino, after.st_mtime_ns, after.st_size):
            raise ValueError(f"source changed during copy: {name}")


def stage(source, root):
    repo = source.parent / "nsh-patina"
    for checkout in (source, repo):
        top = git(checkout, "rev-parse", "--show-toplevel", stdout=subprocess.PIPE).stdout
        if Path(os.fsdecode(top).rstrip("\n")).resolve() != checkout.resolve():
            raise ValueError(f"expected a Git checkout at {checkout}")
    app = root / "app"
    nsh = root / "nsh-patina"
    app.mkdir()
    nsh.mkdir()
    snapshot(source, app)
    pin = (app / "nsh.rev").read_text().strip()
    head = git(repo, "rev-parse", "--verify", "HEAD", stdout=subprocess.PIPE).stdout.decode().strip()
    if head != pin:
        raise ValueError(f"nsh.rev requires {pin}, sibling NSH HEAD is {head}")
    # Use the checked object ID even if HEAD moves while we stage.
    with tempfile.TemporaryFile(dir=root) as archive:
        git(repo, "archive", "--format=tar", head, stdout=archive)
        archive.seek(0)
        with tarfile.open(fileobj=archive) as tree:
            tree.extractall(nsh, filter="data")
    git(nsh, "apply", "--check", PATCH)
    git(nsh, "apply", PATCH)
    return app


def build(source, app):
    if "PATINA_DEV_RELOAD_HOST" not in (app / "crates/iptv-app/build.rs").read_text():
        raise ValueError("Patina sources lack the development reload build flag")
    env = dict(os.environ, PATINA_DEV_RELOAD_HOST="1", CARGO_NET_OFFLINE="true",
               CARGO_TARGET_DIR=str(app / "target"), RUSTUP_AUTO_INSTALL="0")
    for key in ("PATINA_LINUX_RELEASE_HOST", "PATINA_MACOS_RELEASE_HOST", "CARGO_BUILD_TARGET"):
        env.pop(key, None)
    bundle = app.parent / "ui" / "bundle.js"
    if env.get("PATINA_COMPILED_UI"):
        bundle.parent.mkdir()
        shutil.copyfile(env["PATINA_COMPILED_UI"], bundle)
    else:
        # mixed/run.sh requires a live sibling .git directory. Use its split build directly.
        cli = Path(env.get("NSH_CLI") or source.parent / "nsh-patina/target/release/nsh").resolve()
        subprocess.run([cli, "build", "--split", "mixed/Lab.tsx", "-o", bundle.parent],
                       cwd=app, env=env, check=True, stdout=sys.stderr)
    if b'import("Plugin.js"' not in bundle.read_bytes():
        raise ValueError("expected a split desktop bundle importing Plugin.js")
    env["PATINA_COMPILED_UI"] = str(bundle)
    subprocess.run(CARGO, cwd=app, env=env, check=True, stdout=sys.stderr)
    binary = app / "target/debug/iptv-app"
    if not binary.is_file():
        raise ValueError(f"expected debug host at {binary}")
    return binary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stage-only", action="store_true", help="print the staged root and skip NSH and Cargo")
    parser.add_argument("--app", type=Path, default=HERE.parents[2], help="Patina checkout (default: this repo)")
    args = parser.parse_args()
    source = args.app.resolve()
    if sys.platform != "linux":
        parser.error("this debug host requires Linux")
    os.environ.update(GIT_NO_LAZY_FETCH="1", GIT_ALLOW_PROTOCOL="", GIT_OPTIONAL_LOCKS="0")
    for key in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"):
        os.environ.pop(key, None)
    parent = Path(tempfile.gettempdir()).resolve()
    if any(parent.is_relative_to(tree) for tree in (source, (source.parent / "nsh-patina").resolve())):
        parser.error("set TMPDIR outside both source trees")
    root = Path(tempfile.mkdtemp(prefix="patina-reload-", dir=parent))
    os.environ["GIT_CEILING_DIRECTORIES"] = str(root)
    try:
        app = stage(source, root)
        result = root if args.stage_only else build(source, app)
    except BaseException:
        shutil.rmtree(root)
        raise
    print(f"Private workspace retained at {root}", file=sys.stderr)
    print(result)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError, tarfile.TarError) as error:
        sys.exit(f"reload host staging or build failed: {error}")
