"""Generate a guide comparison and package the approved API 5 design."""

import hashlib
import json
from pathlib import Path
import shlex
import shutil
import subprocess
import sys

import package_view

KIT = Path(__file__).resolve().parent
QUESTIONS = {
    "priority": ("Compare several channels or read about one programme?", ("compare", "read")),
    "input": ("Which control do you use most?", ("remote", "touch", "keyboard", "mouse")),
    "density": ("Fit more rows or use larger text?", ("compact", "large")),
    "accent": ("Follow Patina or pick a highlight?", ("system", "mint", "amber")),
}
LAYOUTS = {"schedule": "grid", "details": "panel"}
COLORS = {"mint": "#94e5cc", "amber": "#ffca72"}


def options(answers, layout):
    size = (19 if answers["density"] == "large" else 15) + (2 if answers["input"] == "remote" else 0)
    tokens = {"bodySize": size, "target": 52 if answers["input"] == "touch" else 48}
    if answers["accent"] in COLORS:
        tokens["accent"] = COLORS[answers["accent"]]
    return {"details": layout == "details", "size": size, "tokens": tokens,
            "height": max(tokens["target"] + 6, size * 3 + 8)}


def render(answers):
    template = (KIT / "studio/Plugin.tsx.in").read_text(encoding="utf-8")
    files = {"styles.css": (KIT / "studio/styles.css").read_text(encoding="utf-8")}
    for layout in LAYOUTS:
        config = json.dumps(options(answers, layout), sort_keys=True)
        files[layout + ".tsx"] = template.replace("__DESIGN__", config)
    # The browser study uses generated listings. Native previews use the actual TSX.
    profile = options(answers, "schedule")
    color = profile["tokens"].get("accent", "#a7d8ff")
    style = f"""
<style>
#playing,.tag{{color:{color}}}
.row[aria-current=true]{{background:#233943;box-shadow:inset 4px 0 {color};color:white}}
.row[aria-current=true] span:first-child{{color:{color}}}
.row{{font-size:{profile['size']}px;min-height:{profile['height']}px}}
button:focus-visible{{outline-color:{color}}}
</style>"""
    page = (KIT / "starter/guide-review.html").read_text(encoding="utf-8")
    hint = {"remote": "Use Up and Down", "keyboard": "Use the arrow keys",
            "touch": "Tap a row", "mouse": "Click a row"}[answers["input"]]
    task = f"{hint} to find what follows doubles on Field 2. Keep North playing."
    page = page.replace("Keep the news playing. Try both layouts. Which one helps you find your way back?", task)
    page = page.replace("Switch layouts at any time. The programme, focus and playback stay the same.",
                        "Tell your agent which layout you want to build. The app controls playback and Back.")
    files["review.html"] = page.replace("</style>", "</style>" + style, 1)
    return files


def new_folder(path, write):
    path.mkdir()
    try:
        write(path)
    except BaseException:
        shutil.rmtree(path)
        raise


def create(folder, answers):
    files = render(answers)

    def save(path):
        for name, body in files.items():
            (path / name).write_bytes(body.encode())
        brief = {"version": 1, "answers": answers, "sdk": (KIT / "sdk.pin").read_text().strip()}
        (path / "brief.json").write_text(json.dumps(brief, indent=2) + "\n", encoding="utf-8")

    new_folder(folder, save)


def recommended(answers):
    return "schedule" if answers["priority"] == "compare" else "details"


def interview(args, ask):
    answers = {key: getattr(args, key) or ask(prompt, choices)
               for key, (prompt, choices) in QUESTIONS.items()}
    folder = args.session.absolute()
    create(folder, answers)
    first = recommended(answers)
    print("Schedule compares current and next titles. Details adds a focused summary above fewer rows.")
    print(f"Try {first.title()} first. Keep North playing and find what follows doubles on Field 2.")
    for layout in sorted(LAYOUTS, key=lambda name: name != first):
        print(layout.title(), (folder / "review.html").as_uri() + "#" + LAYOUTS[layout])
        print(shlex.join(["python3", "-B", str(KIT / "design.py"), "preview",
                          str(folder / (layout + ".tsx")), "--interactive"]))
    print("Simulated playback. The host controls OK and Back. Ask which layout to build before continuing.")
    print(shlex.join(["python3", "-B", str(KIT / "design.py"), "build", str(folder),
                      "--choose", "LAYOUT", "--id", "local.my-guide", "--output", "my-guide"]))


def reviewed(folder, layout):
    path = folder / "brief.json"
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 4096:
        raise ValueError("Expected a local brief.json from the interview.")
    brief = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=package_view.unique)
    if not isinstance(brief, dict) or type(brief.get("version")) is not int or brief["version"] != 1:
        raise ValueError("Unknown interview format.")
    answers = brief.get("answers")
    if (not isinstance(answers, dict) or answers.keys() != QUESTIONS.keys()
            or any(answers[k] not in choices for k, (_, choices) in QUESTIONS.items())):
        raise ValueError("Invalid interview choices.")
    if brief.get("sdk") != (KIT / "sdk.pin").read_text().strip():
        raise ValueError("The SDK changed. Repeat the interview in a new directory.")
    files = render(answers)
    for name, body in files.items():
        path = folder / name
        if path.is_symlink() or not path.is_file() or path.read_bytes() != body.encode():
            raise ValueError("Preview changed. Regenerate it and confirm the design again.")
    # Never execute files from the supplied session.
    return answers, files[layout + ".tsx"], files["review.html"], files["styles.css"]


def build(args):
    package_view.check_id(args.id)
    answers, source, page, styles = reviewed(args.session, args.choose)

    def assemble(folder):
        project = folder / "project"
        subprocess.run([sys.executable, "-B", KIT / "scaffold.py", project], check=True)
        config = project / "nsh.json"
        metadata = json.loads(config.read_text(encoding="utf-8"))
        metadata.update(id=args.id, name=args.choose.title() + " guide")
        config.write_text(json.dumps(metadata, indent=2) + "\n", encoding="utf-8")
        readme = project / "README.md"
        readme.write_text(readme.read_text().replace("local.guide.starter", args.id))
        (project / "Plugin.tsx").write_bytes(source.encode())
        (project / "styles.css").write_bytes(styles.encode())
        (project / "guide-review.html").write_bytes(page.encode())
        with (project / "App.test.tsx").open("a", encoding="utf-8") as tests:
            tests.write((KIT / "studio/check.tsx.in").read_text().replace(
                "__DETAIL_COUNT__", "1" if args.choose == "details" else "0"))
        package = folder / "view"
        result = subprocess.run([sys.executable, "-B", KIT / "verify.py", project, args.id, package],
                                check=True, text=True, stdout=subprocess.PIPE)
        digest = result.stdout.strip()
        name, _ = package_view.load(package, digest)
        if name != args.id:
            raise ValueError("The verified package has an unexpected ID.")
        (folder / "pin").write_text(digest + "\n")
        selection = {"id": args.id, "layout": args.choose, "answers": answers,
                     "stylesSha256": hashlib.sha256(styles.encode()).hexdigest(),
                     "sourceSha256": hashlib.sha256(source.encode()).hexdigest(), "sha256": digest}
        (folder / "selection.json").write_text(json.dumps(selection, indent=2) + "\n")

    output = args.output.absolute()
    new_folder(output, assemble)
    print("Verified guide", output / "view")
    print("Editable project", output / "project")
    print("SHA-256", (output / "pin").read_text().strip())


def main(argv, parser, ask):
    cli = parser(prog="design.py " + argv[0], allow_abbrev=False)
    cli.add_argument("session", type=Path, help="interview directory")
    if argv[0] == "interview":
        for key, (prompt, choices) in QUESTIONS.items():
            cli.add_argument("--" + key, choices=choices, help=prompt)
    else:
        cli.add_argument("--choose", choices=tuple(LAYOUTS), required=True, help="viewer's explicit choice")
        cli.add_argument("--id", required=True, help="plugin ID, for example local.my-guide")
        cli.add_argument("--output", type=Path, required=True, help="new directory for project and view")
    args = cli.parse_args(argv[1:])
    try:
        if argv[0] == "interview":
            interview(args, lambda prompt, choices: ask(cli, prompt, choices))
        else:
            build(args)
    except (ValueError, OSError, package_view.Refused, subprocess.CalledProcessError) as error:
        cli.exit(1, f"Could not complete {argv[0]}. {error}\n")
    return 0
