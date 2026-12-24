#!/usr/bin/env python3
"""Make your own Live TV guide: get the tools, answer four questions, see it, build it.

  python3 my_guide.py                 start here (or carry on where you stopped)
  python3 my_guide.py show            see your guide in a browser and watch your edits appear
  python3 my_guide.py build           check and package your edits
  python3 my_guide.py try --app FILE  open it in a development build of Patina (Linux)
  python3 my_guide.py tools           only download and check the tools
"""
import argparse
import json
import mmap
import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile

if sys.version_info < (3, 10):
    sys.exit("This needs Python 3.10 or newer. Yours is " + sys.version.split()[0]
             + ". Install a newer one from https://www.python.org/downloads/ and run this again.")

import design_studio  # noqa: E402
import made_up_tv  # noqa: E402
import package_view  # noqa: E402
import toolchain  # noqa: E402

KIT = Path(__file__).resolve().parent
ROOT = KIT.parents[2]
WORDS = {
    "priority": ("When you open Live TV, what do you mostly want to do?",
                 {"compare": "Compare what is on several channels", "read": "Read about one programme at a time"}),
    "input": ("What will you control it with?",
              {"remote": "A TV remote", "touch": "My finger, on a phone or tablet",
               "keyboard": "A keyboard", "mouse": "A mouse"}),
    "density": ("How should the rows look?",
                {"compact": "More rows, smaller text", "large": "Fewer rows, larger text"}),
    "accent": ("Which highlight colour?",
               {"system": "The same as Patina", "mint": "Mint green", "amber": "Amber"}),
}
LOOKS = {"schedule": "Schedule: a list of channels with what is on now and next",
         "details": "Details: the same list, with more about the selected programme on top"}


class Stop(Exception):
    pass


def ask(question, options):
    """Return the key of the numbered option typed. Nothing is ever chosen by default."""
    print("\n" + question)
    for number, label in enumerate(options.values(), 1):
        print(f"  {number}  {label}")
    while True:
        try:
            answer = input("Type a number, or q to stop: ").strip().lower()
        except (EOFError, KeyboardInterrupt):
            raise Stop from None
        if answer == "q":
            raise Stop
        if answer.isascii() and answer.isdigit() and 1 <= int(answer) <= len(options):
            return list(options)[int(answer) - 1]
        print(f"Please type a number from 1 to {len(options)}.")


def command(*words):
    return shlex.join(["python3", str(Path(__file__).resolve()), *map(str, words)])


def tools():
    cli, tsc = toolchain.install()
    toolchain.runs(cli)
    # Use exactly these, whatever the terminal was set up with.
    os.environ.pop("NSH_RUNTIME", None)
    os.environ.update(NSH_CLI=str(cli), NSH_TSC=str(tsc))
    return cli, tsc


def quietly(step, *args):
    """Run one kit command. Show its log only when it fails."""
    print(step, flush=True)
    result = subprocess.run([sys.executable, "-B", *map(str, args)], text=True, capture_output=True, timeout=300)
    if result.returncode:
        raise toolchain.Unavailable(result.stderr + result.stdout + "\nThat did not work. The messages above say why. "
                                    "Nothing that worked before was changed.")
    return result.stdout


def preview(entry):
    print("Checking the guide and starting the preview...", flush=True)
    with tempfile.TemporaryFile("w+") as log:
        code = subprocess.call([sys.executable, "-B", KIT / "playground/launch.py", entry, "--browser"], stderr=log)
        if code:
            log.seek(0)
            print(log.read() + "\nThe preview did not work. The messages above say why.", file=sys.stderr)
    return code


def built(folder):
    """Accept a folder made here, or the output of design.py build."""
    for base in (folder / "guide", folder):
        if (base / "project/Plugin.tsx").is_file():
            return base
    raise toolchain.Unavailable(f"There is no guide in {folder} yet. Run: {command('start', folder)}")


def finished(folder):
    base = built(folder)
    print(f"\nYour guide is ready in {base}")
    print(f"  See it:     {command('show', folder)}")
    print(f"  Change it:  edit {base / 'project/Plugin.tsx'} while you see it")
    print(f"  Package it: {command('build', folder)}")
    print("The Patina app you download cannot load your own guide yet. Your Patina was not changed.")


def start(folder):
    study = folder / "design"
    if (folder / "guide").exists() or (folder / "project").exists():
        return finished(folder)
    if folder.exists() and not study.is_dir():
        raise toolchain.Unavailable(f"{folder} already holds something else. Name a new folder: {command('start', 'my-tv')}")
    if not folder.parent.is_dir():
        raise toolchain.Unavailable(f"Create the folder {folder.parent} first.")
    print("Let's make your own Live TV guide. It uses made-up channels and never reads your Patina.")
    tools()
    if not study.exists():
        answers = {key: ask(question, options) for key, (question, options) in WORDS.items()}
        folder.mkdir(exist_ok=True)
        design_studio.create(study, answers)
    answers = json.loads((study / "brief.json").read_text(encoding="utf-8"))["answers"]
    first = design_studio.recommended(answers)
    order = sorted(LOOKS, key=lambda name: name != first)
    print("\nTwo designs are ready:")
    for name in order:
        print("  " + LOOKS[name] + (" (try this first)" if name == first else ""))
    menu = {("see", name): f"See {name.title()}" for name in order}
    menu.update({("build", name): f"Build {name.title()}, my choice" for name in order})
    while True:
        action, name = ask("What next?", menu)
        if action == "see":
            preview(study / (name + ".tsx"))
            continue
        quietly("Building and testing your guide...", KIT / "design.py", "build", study, "--choose", name,
                "--id", "local.my-guide", "--output", folder / "guide")
        return finished(folder)


def views(base):
    """Every package with its digest, oldest first."""
    found = [(1, base / "view", base / "pin")] if (base / "pin").is_file() else []
    for pin in base.glob("view-*.pin"):
        number = pin.stem.removeprefix("view-")
        if number.isdigit():
            found.append((int(number), base / pin.stem, pin))
    return sorted(found)


def build(folder):
    base = built(folder)
    tools()
    name = json.loads((base / "project/nsh.json").read_text(encoding="utf-8"))["id"]
    taken = [int(p.name[5:]) for p in base.glob("view-*") if p.name[5:].isdigit()]
    output = base / f"view-{max(taken, default=1) + 1}"
    digest = quietly("Checking, testing and packaging your guide...", KIT / "verify.py",
                     base / "project", name, output).strip()
    package_view.load(output, digest)
    output.with_name(output.name + ".pin").write_text(digest + "\n", encoding="utf-8")
    print(f"Packaged {output}\nIts fingerprint (SHA-256) is {digest}")


def accepts_local_guides(app):
    with app.open("rb") as file, mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as image:
        return image.find(b"PATINA_TRUST_LOCAL_VIEW") >= 0


def try_in_app(folder, app):
    base = built(folder)
    if sys.platform != "linux":
        raise toolchain.Unavailable("Trying a guide inside Patina works only on Linux for now. Use show instead.")
    if not app.is_file() or not app.stat().st_size:
        raise toolchain.Unavailable(f"There is no app at {app}.")
    if not accepts_local_guides(app):
        raise toolchain.Unavailable("This Patina cannot load your own guide. Released versions leave that out on "
                                    "purpose, because a guide runs with the app's full access. Use show instead.")
    launcher, disposable = KIT.parent / "launch_view.py", ROOT / "mixed/preview-linux.py"
    if not launcher.is_file() or not disposable.is_file():
        raise toolchain.Unavailable("Trying a guide inside Patina needs the whole Patina source folder.")
    available = views(base)
    if not available:
        raise toolchain.Unavailable(f"Package the guide first: {command('build', folder)}")
    _, package, pin = available[-1]
    if ask(f"{package.name} will run inside Patina with everything the app can do. It is not sandboxed.\n"
           "Patina opens with a temporary, empty profile that is deleted when you close it.",
           {"yes": "I trust this guide, open it", "no": "Do not open it"}) == "no":
        raise Stop
    with made_up_tv.serve() as (channels, schedule):
        print("\nIn Patina choose Add a playlist and paste these links to made-up channels.\n"
              f"  Playlist link:  {channels}\n"
              f"  Guide link:     {schedule}   (under Name and guide link)\n"
              "The channels have a schedule but no video. Close Patina when you are done.", flush=True)
        return subprocess.call([sys.executable, "-B", launcher, "--package", package, "--expect-sha256",
                                pin.read_text(encoding="utf-8").strip(), "--trust-local", "--",
                                sys.executable, "-B", disposable, "--app", app])


def main(argv=None):
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("action", nargs="?", default="start", choices=("start", "show", "build", "try", "tools"))
    cli.add_argument("folder", nargs="?", type=Path, default=Path("my-guide"), help="your guide's folder (my-guide)")
    cli.add_argument("--app", type=Path, help="with try: a development build of Patina")
    args = cli.parse_args(argv)
    if (args.action == "try") != (args.app is not None):
        cli.error("use try together with --app FILE")
    folder = args.folder.expanduser().absolute()
    try:
        if args.action == "start":
            start(folder)
        elif args.action == "show":
            entry = built(folder) / "project/Plugin.tsx"
            tools()
            return preview(entry)
        elif args.action == "build":
            build(folder)
        elif args.action == "try":
            return try_in_app(folder, args.app.expanduser().absolute())
        else:
            for name, path in zip(("NSH_CLI", "NSH_TSC"), tools()):
                print(f"export {name}={shlex.quote(str(path))}")
    except (Stop, KeyboardInterrupt):
        print("\nStopped. Run the same command to carry on.")
    except (toolchain.Unavailable, package_view.Refused, OSError, ValueError, KeyError,
            subprocess.TimeoutExpired) as error:
        print(f"\n{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
