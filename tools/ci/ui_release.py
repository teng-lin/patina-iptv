"""Stage a signed, versioned NSH feed locally. Never upload or select a channel."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
from urllib.parse import urlsplit

import publish_ui
from ui_contract import app_id
from ui_updater import validate


def release(args):
    config = validate(args.config, app_id(args.platform))
    if args.build <= config["build"]:
        raise ValueError("The UI build must exceed the embedded build")
    url = urlsplit(args.base_url)
    if url.scheme != "https" or not url.hostname or url.username is not None or url.query or url.fragment:
        raise ValueError("Require a public HTTPS package base URL without credentials")
    output = args.directory.absolute()
    output.parent.mkdir(parents=True, exist_ok=True)
    if output.is_symlink() or output.exists():
        raise ValueError("Choose a new output directory")
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        work = Path(tmp)
        dest = work / "feed"
        package = dest / f"{config['id']}-{args.build}.nshpkg"
        publish_ui.publish(argparse.Namespace(**vars(args), out=package))
        manifest = {"id": config["id"], "name": "Patina", "version": args.version,
                    "build": args.build, "updater": {k: config[k] for k in ("publicKey", "packages", "url")}}
        (work / "nsh.json").write_text(json.dumps(manifest), encoding="utf-8")
        # The CLI resolves the entry before reading metadata. It never builds
        # it here. The already-signed package is the input to update-manifest.
        (work / "App.tsx").touch()
        subprocess.run([publish_ui.executable("NSH_CLI"), "update-manifest",
                        "--entry", work, "--key", args.manifest_key.resolve(strict=True),
                        "--package", package, "--base-url", args.base_url, "--out", dest],
                       check=True, timeout=90)
        # NSH checks the certificate against the installed roots and verifies
        # the manifest signature against the installed public key.
        if not (dest / "latest.json.sig").is_file():
            raise ValueError("Missing manifest signature")
        output.mkdir()
        try:
            for path in (package, dest / "latest.json.sig", dest / "latest.json"):
                path.rename(output / path.name)
        except OSError:
            shutil.rmtree(output)
            raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("config", "key", "cert", "manifest-key", "directory"):
        parser.add_argument("--" + flag, required=True, type=Path)
    parser.add_argument("--guides", type=Path, help="Bundle pinned Cinema and UHF from this ZIP directory")
    parser.add_argument("--platform", choices=publish_ui.ENTRIES, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--build", required=True, type=int)
    parser.add_argument("--base-url", required=True)
    try:
        release(parser.parse_args())
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        parser.error(str(error))
