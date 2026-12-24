#!/usr/bin/env python3
"""Browse the local Patina design system, try a trusted guide or check a journey report."""

import argparse
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent


def sections(filename):
    """Use the same headings and examples as the human reference."""
    text = (ROOT / filename).read_text(encoding="utf-8")
    result = {}
    for chunk in text.split("\n## ")[1:]:
        title, _, body = chunk.partition("\n")
        result[title] = body.strip()
    return result


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    if argv[:1] == ["audit"]:
        import design_audit
        return design_audit.main(argv[1:])
    cli = argparse.ArgumentParser(description=__doc__)
    commands = cli.add_subparsers(dest="command", required=True)
    docs = sections("DESIGN.md")
    inputs = {name.lower(): body for name, body in sections("CONTROLS.md").items()}
    inputs.update(desktop="Keyboard\n\n" + inputs["keyboard"] + "\n\nMouse\n\n" + inputs["mouse"],
                  mobile=inputs["touch"], tv=inputs["remote"])
    controls = commands.add_parser("controls", help="look up input conventions and a walkthrough")
    controls.add_argument("mode", nargs="?", choices=inputs)
    names = [name for name in docs if name not in ("Tokens", "Themes", "Patterns")]
    commands.add_parser("components", help="list the documented controls")
    commands.add_parser("component", help="look up an import and interaction contract").add_argument(
        "name", choices=names)
    for section in ("tokens", "themes", "patterns"):
        commands.add_parser(section, help="show " + section + " and examples")
    preview = commands.add_parser("preview", help="run gallery or trusted API 5 guide in NSH")
    preview.add_argument("entry", nargs="?", type=Path, default=ROOT / "gallery/Guide.tsx")
    preview.add_argument("--interactive", action="store_true", help="open the NSH development host")
    commands.add_parser("audit", help="validate a journey report or print --example")
    args = cli.parse_args(argv)
    if args.command == "preview":
        return subprocess.call([
            sys.executable, "-B", ROOT / "playground/launch.py", args.entry.absolute(),
            *(["--interactive"] if args.interactive else []),
        ])
    if args.command == "controls":
        print(inputs[args.mode] if args.mode else (ROOT / "CONTROLS.md").read_text(encoding="utf-8"))
    elif args.command == "components":
        for name in names:
            print(name, "—", docs[name].splitlines()[0])
    elif args.command == "component":
        print('import { ' + args.name + ' } from "patina-sdk";\n')
        print(docs[args.name])
    else:
        print(docs[args.command.title()])
    return 0


if __name__ == "__main__":
    sys.exit(main())
