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


class InterviewParser(argparse.ArgumentParser):
    def error(self, message):
        # argparse normally repeats unrecognized arguments, including pasted text.
        super().error(f"Use only the choices in {self.prog} --help. No private data is needed.")


def ask(cli, question, choices):
    try:
        answer = ""
        while not answer:
            answer = input(f"{question} ({'/'.join(choices)}) ").strip().lower()
    except (EOFError, KeyboardInterrupt):
        cli.exit(2, "\nInterview cancelled. Nothing changed.\n")
    if answer not in choices:
        cli.error("invalid choice")
    return answer


def personalize(argv):
    cli = InterviewParser(prog="design.py personalize", allow_abbrev=False,
                          description="Compare two simulated guides offline. Omit a choice to be asked.")
    priorities = ("compare", "read")
    modes = ("keyboard", "mouse", "touch", "remote")
    layouts = {"schedule": "grid", "details": "panel"}
    cli.add_argument("--priority", choices=priorities, help="compare channels or read one programme")
    cli.add_argument("--input", choices=modes, help="primary input")
    cli.add_argument("--preview", choices=layouts, help="choose the starting layout")
    args = cli.parse_args(argv)

    print("Use only the listed choices. No account or playlist needed.")
    priority = args.priority or ask(cli, "Compare channels or read one programme?", priorities)
    mode = args.input or ask(cli, "Which input do you use most?", modes)
    print("A · Schedule — see more rows and compare what comes next.")
    print("B · Details — see the focused title and next start time above fewer rows.")
    if priority == "compare":
        print("Start with Schedule to compare the next shows across rows.")
    else:
        print("Start with Details to read a long title without opening a dialog.")
    choice = args.preview or ask(cli, "Which preview should open first?", layouts)
    page = ROOT / "starter/guide-review.html"
    if not page.is_file():
        cli.exit(1, "Restore starter/guide-review.html from the kit.\n")
    print(f"Open {choice.title()} in a browser. Both layouts simulate playback.")
    print(f"{page.as_uri()}#{layouts[choice]}")
    print("Keep North playing. Find what follows the match on Field. Switch layouts and repeat.")
    print("Here OK opens details. Close them, then use Back to return to North.")
    print("Close the page to discard the preview. Neither layout changes Patina.")
    print(f"Trial — use {mode} with generated listings in a disposable profile.")
    print(f'Check the controls with python3 -B "$KIT/design.py" controls {mode}.')
    print("Try Built-in first. With permission, compare a trusted installed guide in Settings")
    print("under Guide plugins if available. Apply saves the choice. Close Settings to try it.")
    print("Check playback, focus and host Back after a menu. Stop if browsing tunes or traps you.")
    print("Rollback — in Guide plugins choose Built-in and confirm it shows Active.")
    print("If blocked, restart the desktop gallery with PATINA_GUIDE_SAFE_MODE=1 for one launch.")
    print("Safe mode keeps the saved choice. Select Built-in to change it permanently.")
    return 0


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    if argv and argv[0] in ("interview", "build"):
        import design_studio
        return design_studio.main(argv, InterviewParser, ask)
    if argv[:1] == ["personalize"]:
        return personalize(argv[1:])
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
    how = preview.add_mutually_exclusive_group()
    how.add_argument("--interactive", action="store_true", help="open the NSH development host")
    how.add_argument("--browser", action="store_true", help="open the guide in a web browser instead")
    commands.add_parser("interview", help="generate two personalized mockups and native previews")
    commands.add_parser("build", help="verify and package the viewer's chosen mockup")
    commands.add_parser("personalize", help="choose a guide preview with a short offline interview")
    commands.add_parser("audit", help="validate a journey report or print --example")
    args = cli.parse_args(argv)
    if args.command == "preview":
        return subprocess.call([
            sys.executable, "-B", ROOT / "playground/launch.py", args.entry.absolute(),
            *(["--interactive"] if args.interactive else ["--browser"] if args.browser else []),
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
