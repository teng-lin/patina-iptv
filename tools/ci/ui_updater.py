"""Build-time public OTA configuration. No runtime URL or key overrides."""
import base64
import json
import re
from pathlib import Path
from urllib.parse import urlsplit


def check_key(key):
    if not isinstance(key, str) or len(base64.b64decode(key, validate=True)) != 32:
        raise ValueError("expected a base64 NSH public key")


def validate(source: Path, identity: str):
    config = json.loads(source.read_bytes())
    return check_config(config, identity)


def check_config(config, identity):
    fields = {"id", "version", "build", "url", "publicKey", "packages"}
    if not isinstance(config, dict) or config.keys() != fields or config["id"] != identity:
        raise ValueError("expected a pinned updater for the current UI contract")
    build = config["build"]
    if type(build) is not int or not 0 < build < 2**64:
        raise ValueError("expected a positive NSH build")
    if not isinstance(config["version"], str) or not re.fullmatch(
            r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", config["version"]):
        raise ValueError("expected a shipped version X.Y.Z")
    url = config["url"]
    feed = urlsplit(url if isinstance(url, str) else "")
    if (feed.scheme != "https" or not feed.hostname or feed.username is not None
            or feed.query or feed.fragment or not feed.path.endswith("/latest.json")):
        raise ValueError("expected HTTPS URL ending in /latest.json without credentials")
    check_key(config["publicKey"])
    packages = config["packages"]
    if not isinstance(packages, dict) or packages.keys() != {"roots"}:
        raise ValueError("expected pinned NSH package roots")
    roots = packages["roots"]
    if not isinstance(roots, list) or not roots:
        raise ValueError("missing NSH package roots")
    for key in roots:
        check_key(key)

    return config


if __name__ == "__main__":
    import argparse
    from ui_contract import app_id

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=("desktop", "android"))
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--validate", type=Path)
    parser.add_argument("--url")
    parser.add_argument("--root", type=Path)
    parser.add_argument("--manifest-key", type=Path)
    parser.add_argument("--version")
    parser.add_argument("--build", type=int)
    args = parser.parse_args()
    identity = app_id(args.platform)
    if args.validate:
        config = validate(args.validate, identity)
        args.output.write_text(json.dumps(config), encoding="utf-8")
    else:
        if not args.root or not args.manifest_key:
            parser.error("provide --root and --manifest-key public files")
        if any(path.suffix != ".pub" or path.resolve().suffix != ".pub"
               for path in (args.root, args.manifest_key)):
            parser.error("only use NSH .pub files for the host configuration")
        config = dict(id=identity, version=args.version, build=args.build, url=args.url,
                      publicKey=args.manifest_key.read_text().strip(),
                      packages={"roots": [args.root.read_text().strip()]})
        check_config(config, identity)
        with args.output.open("x", encoding="utf-8") as output:
            json.dump(config, output)
    print(identity)
