#!/usr/bin/env python3
"""The sources of a release's notes, and the gate that every one is covered.

Pull requests never edit CHANGELOG.md. A release-prep pull request writes the
release's section from the pull requests merged since the last tag
(docs/release.md, "Release notes"):

  changelog-sources.py [--root DIR] list  [--version V] [--since TAG] [--ref REF] [--output PATH] [--compact]
  changelog-sources.py [--root DIR] check [--version V] [--since TAG] [--ref REF]
                                          [--changelog PATH | --changelog-ref REF]
  changelog-sources.py [--root DIR] guard --branch NAME --same-repository true|false

`list` writes JSON: each merged pull request's number, title, labels, body and
Release note (from `gh pr view`), the CHANGELOG.md lines its merge added, and
any entries still under `## [Unreleased]`; `--compact` trims it for reading.
`check` needs only git: every pull request merged since the tag is cited by an
entry of `## [V]` or carries a skip record there, and every citation and skip
names one of them. `guard` runs on a pull request's merge commit: only a
release-prep branch may change CHANGELOG.md, and it must cover its release.

Conventions, all inside the `## [V]` section:

- An entry is a top-level `- ` or `* ` bullet with visible text. It ends with
  an HTML comment naming the pull requests it describes, `<!-- #812 -->` or
  `<!-- #812 #815 -->`, so the rendered changelog and the update summary show
  no numbers. No other comment cites anything.
- A pull request with no user-facing change goes into a skip record, one per
  line with its reason:
      <!-- skipped:
      #803 tests only
      #812 CI: Windows lane split
      -->
- `<!-- since: vX.Y.Z -->` (or --since) widens the release to every pull request since an
  earlier tag, for a release prepared after a tag that never shipped.
- `## [Unreleased]` is gone or empty: its entries belong to a version.

The pull requests of a release are the first-parent commits of REF since the
tag: merge commits ("Merge pull request #N from owner/branch") and squash
merges (a subject ending in "(#N)"). A release preparation is not a pull
request to cover: a commit whose CHANGELOG.md change adds a `## [<version>]`
heading, or the merge of a `release/v<version>` branch of the repository's
owner (never a fork) that changes CHANGELOG.md. Other commits are direct
commits, pushed straight to master (rebase merging is disabled): they are
listed and reported but cannot be cited. VERSION defaults to the
workspace version; the tag defaults to the newest `v<digit>` tag reachable
from REF other than `v<VERSION>`, and for a stable version the newest stable
tag, so a stable section covers its betas too.
"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

sys.path.insert(0, str(Path(__file__).resolve().parent))
import changelog_sections  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
CHANGELOG = "CHANGELOG.md"
SEMVER = r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)(?:-alpha\.[1-9][0-9]*|-beta\.[1-9][0-9]*)?"
RELEASE_BRANCH = re.compile(rf"release/v({SEMVER})")
MERGE = re.compile(r"Merge pull request #([0-9]+) from (\S+)")
SQUASH = re.compile(r".*\(#([0-9]+)\)")
CITATION = re.compile(r"\s*(#[0-9]+(?:[\s,]+#[0-9]+)*)\s*")  # the content of a trailing comment
SKIP_LINE = re.compile(r"#([0-9]+)\s+(\S.*)")
SINCE = re.compile(r"since:\s*(\S+)")
COMPACT_BODY = 600


def git(*arguments, cwd=ROOT):
    command = ["git", "-c", "log.showSignature=false", "-c", "core.quotePath=false",
               "-c", "i18n.logOutputEncoding=UTF-8", *arguments]
    return subprocess.run(command, cwd=cwd, check=True, capture_output=True, encoding="utf-8").stdout


def workspace_version(root=ROOT):
    return tomllib.loads((Path(root) / "Cargo.toml").read_text())["workspace"]["package"]["version"]


def tag_exists(tag, cwd=ROOT):
    return subprocess.run(["git", "rev-parse", "--verify", "--quiet", f"refs/tags/{tag}"],
                          cwd=cwd, capture_output=True).returncode == 0


def default_since(version, ref="HEAD", cwd=ROOT):
    """The newest `v<digit>` tag on the first-parent history of `ref` that is
    not `v<version>`; for a stable version, the newest stable tag."""
    # First-parent, as the coverage walk is: a tag on a merged side branch is not a release of `ref`.
    arguments = ["describe", "--first-parent", "--tags", "--abbrev=0", "--match", "v[0-9]*",
                 "--exclude", f"v{version}"]
    if "-" not in version:
        arguments += ["--exclude", "v*-beta.*", "--exclude", "v*-alpha.*"]
    try:
        return git(*arguments, ref, cwd=cwd).strip()
    except subprocess.CalledProcessError as error:
        raise ValueError(f"no earlier release tag is reachable from {ref}; pass --since") from error


def added_lines(commit, cwd=ROOT):
    """The nonblank CHANGELOG.md lines a first-parent commit added."""
    diff = git("diff", "--no-color", "--no-ext-diff", "--unified=0", f"{commit}^1", commit, "--", CHANGELOG, cwd=cwd)
    return [line[1:] for line in diff.splitlines()
            if line.startswith("+") and not line.startswith("+++") and line[1:].strip()]


def changelog_at(commit, cwd=ROOT):
    """CHANGELOG.md as committed at `commit`, or "" where it does not exist."""
    try:
        return git("show", f"{commit}:{CHANGELOG}", cwd=cwd)
    except subprocess.CalledProcessError:
        return ""


def versions(text):
    """The versions with a real `## [<version>]` section (not one inside a
    comment or fenced code)."""
    return {section.name for section in changelog_sections.Changelog(text).sections
            if section.name and re.fullmatch(SEMVER, section.name)}


def added_sections(commit, cwd=ROOT):
    """The versions whose section a first-parent commit adds, sorted."""
    return sorted(versions(changelog_at(commit, cwd)) - versions(changelog_at(f"{commit}^1", cwd)))


def changes_changelog(commit, cwd=ROOT):
    return bool(git("diff", "--name-only", f"{commit}^1", commit, "--", CHANGELOG, cwd=cwd).strip())


def repository_owner(cwd=ROOT):
    """The owner of the GitHub repository: from the `origin` remote, which
    every checkout has, else from GITHUB_REPOSITORY_OWNER; None if neither."""
    try:
        url = git("remote", "get-url", "origin", cwd=cwd).strip()
    except subprocess.CalledProcessError:
        url = ""
    match = re.search(r"github\.com[:/]([^/]+)/[^/]+?(?:\.git)?/?$", url)
    return match[1] if match else os.environ.get("GITHUB_REPOSITORY_OWNER") or None


def is_preparation(entry, branch, owner, cwd=ROOT):
    """A release preparation: its CHANGELOG.md change adds a real version section,
    or it is the merge of a `release/v<version>` branch of this repository
    (not a fork) that changes CHANGELOG.md, such as a follow-up that refreshes
    a prepared section."""
    if entry["changelog_lines"] and added_sections(entry["commit"], cwd):
        return True
    if branch is None or owner is None:
        return False
    branch_owner, _, name = branch.partition("/")
    return (branch_owner.lower() == owner.lower() and RELEASE_BRANCH.fullmatch(name) is not None
            and changes_changelog(entry["commit"], cwd))


def merged(since, ref="HEAD", cwd=ROOT, owner=None):
    """(pull requests, release preparations, direct commits) on the first-parent
    history of `ref` since `since`, oldest first. Each carries its commit,
    subject, number (None for a direct commit) and added changelog lines.
    `owner` defaults to the repository's (repository_owner)."""
    owner = owner or repository_owner(cwd)
    log = git("log", "--first-parent", "--reverse", "--format=%H%x00%P%x00%s", f"{since}..{ref}", cwd=cwd)
    pulls, preparations, direct, seen = [], [], [], set()
    for line in log.split("\n"):
        if not line:
            continue
        commit, parents, subject = line.split("\0", 2)
        merge = MERGE.match(subject) if len(parents.split()) > 1 else None
        squash = None if merge else SQUASH.fullmatch(subject)
        number = int((merge or squash)[1]) if merge or squash else None
        entry = {"number": number, "commit": commit, "subject": subject, "changelog_lines": added_lines(commit, cwd)}
        if is_preparation(entry, merge[2] if merge else None, owner, cwd):
            preparations.append(entry)
        elif number is None:
            direct.append(entry)
        elif number not in seen:
            seen.add(number)
            pulls.append(entry)
    return pulls, preparations, direct


def release_note(body):
    """The PR body's Release note: None when absent or empty, "none" when the
    author said so (`none`, `None - CI only.`, `n/a`), otherwise its text."""
    body = changelog_sections.strip_comments((body or "").replace("\r\n", "\n").replace("\r", "\n"))
    match = re.search(r"(?ims)^#{2,4}[ \t]*release notes?[ \t]*$\n(.*?)(?=^#{1,4}[ \t]|\Z)", body)
    if match is None:
        return None
    # The section often runs to the end of the body, where an agent's
    # attribution footer follows it; that footer is not part of the note.
    text = re.split(r"(?im)^(?:🤖 Generated with|-{3,}[ \t]*$|Co-Authored-By:)", match[1], maxsplit=1)[0].strip()
    if not text:
        return None
    first = text.split("\n", 1)[0]
    return "none" if re.match(r"(?i)(none|n/a)\s*(?:[.:;,(\-–—]|$)", first) else text


def gh_view(number, cwd=ROOT):
    fields = "number,title,labels,body,headRefName,url"
    output = subprocess.run(["gh", "pr", "view", str(number), "--json", fields],
                            cwd=cwd, check=True, capture_output=True, encoding="utf-8").stdout
    return json.loads(output)


def sources(version, since, ref="HEAD", cwd=ROOT, view=None, changelog_text=None):
    """What the release-notes agent reads, as a JSON-ready dict."""
    view = view or (lambda number: gh_view(number, cwd))
    pulls, preparations, direct = merged(since, ref, cwd)
    records = []
    for pull in pulls:
        details = view(pull["number"])
        records.append({
            "number": pull["number"],
            "title": details.get("title", pull["subject"]),
            "labels": sorted(label["name"] for label in details.get("labels", [])),
            "url": details.get("url"),
            "branch": details.get("headRefName"),
            "release_note": release_note(details.get("body")),
            "changelog_lines": pull["changelog_lines"],
            "commit": pull["commit"],
            "body": (details.get("body") or "").replace("\r\n", "\n"),
        })
    if changelog_text is None:
        changelog_text = git("show", f"{ref}:{CHANGELOG}", cwd=cwd)
    parsed = changelog_sections.Changelog(changelog_text)
    unreleased = parsed.section("Unreleased")
    return {
        "version": version, "since": since, "ref": ref,
        "unreleased": parsed.body(unreleased).strip() if unreleased else "",
        "pull_requests": records,
        "release_preparations": [{key: entry[key] for key in ("number", "commit", "subject")} for entry in preparations],
        "direct_commits": [{key: entry[key] for key in ("commit", "subject")} for entry in direct],
    }


def compact(record):
    """The list without what an agent need not read: labels, Release note,
    changelog lines and the start of each body, comments removed."""
    pulls = []
    for pull in record["pull_requests"]:
        body = re.sub(r"\n{3,}", "\n\n", changelog_sections.strip_comments(pull["body"])).strip()
        if len(body) > COMPACT_BODY:
            body = body[:COMPACT_BODY - 1].rstrip() + "…"
        pulls.append({key: pull[key] for key in ("number", "title", "labels", "release_note", "changelog_lines")}
                     | {"body": body})
    return {**record, "pull_requests": pulls}


def since_record(parsed, section):
    """The tag named by the section's `<!-- since: TAG -->` record, or None."""
    found = [match[1] for comment in (parsed.section_comments(section) if section else [])
             if (match := SINCE.fullmatch(comment.strip()))]
    if len(found) > 1:
        raise ValueError("the section has more than one since record")
    return found[0] if found else None


def coverage_errors(changelog_text, version, pulls):
    """Every way `## [version]` fails to cover `pulls` ({number: subject}) exactly."""
    errors = []
    parsed = changelog_sections.Changelog(changelog_text)
    try:
        unreleased = parsed.section("Unreleased")
        section = parsed.section(version)
    except ValueError as error:
        return [str(error)]
    if unreleased is not None and any(line.strip() and not line.startswith("#")
                                       for line in parsed.visible(unreleased).splitlines()):
        errors.append(f"## [Unreleased] still has entries: move them into ## [{version}]")
    if section is None:
        return errors + [f"{CHANGELOG} has no ## [{version}] section"]
    skipped, cited = {}, set()
    for comment in parsed.section_comments(section):
        content = comment.strip()
        if not content.startswith("skipped:"):
            continue
        for line in content[len("skipped:"):].splitlines():
            if not line.strip():
                continue
            match = SKIP_LINE.fullmatch(line.strip())
            if match is None:
                errors.append(f"skip record line {line.strip()!r} is not '#N reason'")
                continue
            number = int(match[1])
            if number in skipped:
                errors.append(f"#{number} is skipped twice")
            skipped[number] = match[2]
    entries = parsed.entries(section)
    if not entries:
        errors.append(f"## [{version}] has no entries")
    for entry in entries:
        citation = CITATION.fullmatch(entry.citation or "")
        if not entry.text:
            errors.append(f"an entry of ## [{version}] has no visible text")
        elif citation is None:
            errors.append(f"entry {entry.text[:70]!r} does not end with a citation such as <!-- #123 -->")
        else:
            cited.update(int(number) for number in re.findall(r"#([0-9]+)", citation[1]))
    for number in sorted(cited & skipped.keys()):
        errors.append(f"#{number} is both cited and skipped")
    for number in sorted((cited | skipped.keys()) - pulls.keys()):
        errors.append(f"#{number} is cited or skipped but was not merged in this release")
    for number in sorted(pulls.keys() - cited - skipped.keys()):
        errors.append(f"#{number} ({pulls[number]}) has no entry and no skip record")
    return errors


def validate_since(since, version, ref="HEAD", cwd=ROOT):
    """`since`, once it is a `v<digit>` release tag no newer than the default
    previous tag: an explicit range may only widen a release, never narrow it."""
    if not re.fullmatch(r"v[0-9]\S*", since) or not tag_exists(since, cwd):
        raise ValueError(f"{since!r} is not a release tag (v<version>)")
    tagged, last = (git("rev-parse", f"{name}^{{commit}}", cwd=cwd).strip() for name in (f"refs/tags/{since}", ref))
    if tagged == last or subprocess.run(["git", "merge-base", "--is-ancestor", tagged, last],
                                        cwd=cwd, capture_output=True).returncode != 0:
        raise ValueError(f"{since} is not an earlier commit of {ref}'s history")
    try:
        default = default_since(version, ref, cwd)
    except ValueError:
        return since  # No earlier tag to compare with: the first release.
    ancestor = subprocess.run(["git", "merge-base", "--is-ancestor", f"refs/tags/{since}", f"refs/tags/{default}"],
                              cwd=cwd, capture_output=True).returncode == 0
    if not ancestor:
        raise ValueError(f"{since} must be {default} or older: a range can only widen a release")
    return since


def release_range(version, ref, cwd, changelog_text, since=None):
    """The previous tag: an explicit one, else the section's since record,
    else the default. Either override may only widen the release."""
    if since is None:
        parsed = changelog_sections.Changelog(changelog_text)
        since = since_record(parsed, parsed.section(version))
    if since is None:
        return default_since(version, ref, cwd)
    return validate_since(since, version, ref, cwd)


def check(version, since=None, ref="HEAD", cwd=ROOT, changelog_text=None):
    if changelog_text is None:
        changelog_text = (Path(cwd) / CHANGELOG).read_text()
    since = release_range(version, ref, cwd, changelog_text, since)
    pulls, _, direct = merged(since, ref, cwd)
    errors = coverage_errors(changelog_text, version, {pull["number"]: pull["subject"] for pull in pulls})
    for commit in direct:
        print(f"warning: direct commit {commit['commit'][:12]} {commit['subject']!r} names no pull request; "
              "it cannot be cited, so check that its change is described", file=sys.stderr)
    if not errors:
        print(f"## [{version}] covers all {len(pulls)} pull requests merged since {since}")
    return errors


def guard(branch, same_repository, cwd=ROOT):
    """Errors for a pull request, checked out as its merge commit: CHANGELOG.md
    changes only on a `release/v<version>` branch of this repository, and that
    branch's section covers its release. An untagged version covers the base
    branch's history; an already tagged one (a fix to released notes) covers
    its tag's history, never the pull requests merged after it."""
    changed = git("diff", "--name-only", "--no-renames", "HEAD^1", "HEAD", cwd=cwd).splitlines()
    if CHANGELOG not in changed:
        print(f"{CHANGELOG} unchanged")
        return []
    match = RELEASE_BRANCH.fullmatch(branch)
    if match is None or not same_repository:
        return [f"only a release-prep pull request (a release/v<version> branch of this repository) changes "
                f"{CHANGELOG}. Put the user-facing sentence in the PR's Release note instead "
                "(docs/release.md, Release notes)."]
    version, errors = match[1], []
    other = [added for added in added_sections("HEAD", cwd) if added != version]
    if other:
        errors.append(f"{branch} prepares {version} but adds ## [{', '.join(other)}]")
    if tag_exists(f"v{version}", cwd):
        ref = f"refs/tags/v{version}"
    else:
        ref = "HEAD^1"
        if workspace_version(cwd) != version:
            errors.append(f"{branch} prepares {version}, but the workspace version is {workspace_version(cwd)}")
    return errors + check(version, None, ref, cwd)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=ROOT, help="repository to read (default: this script's)")
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("list", "check"):
        command = commands.add_parser(name)
        command.add_argument("--version", help="release version (default: the workspace version)")
        command.add_argument("--since", help="previous release tag (default: the since record, else see above)")
        command.add_argument("--ref", default="HEAD", help="last commit of the release (default: HEAD)")
        if name == "list":
            command.add_argument("--output", help="write the JSON here instead of to standard output")
            command.add_argument("--compact", action="store_true", help="trim bodies and drop URLs and commits")
        else:
            source = command.add_mutually_exclusive_group()
            source.add_argument("--changelog", help=f"the changelog to check (default: {CHANGELOG})")
            source.add_argument("--changelog-ref", help=f"check {CHANGELOG} as committed at this ref")
    command = commands.add_parser("guard")
    command.add_argument("--branch", required=True)
    command.add_argument("--same-repository", required=True, choices=("true", "false"))
    arguments = parser.parse_args(argv)
    root = arguments.root
    try:
        if arguments.command == "guard":
            errors = guard(arguments.branch, arguments.same_repository == "true", root)
        elif arguments.command == "list":
            version = arguments.version or workspace_version(root)
            since = release_range(version, arguments.ref, root, changelog_at(arguments.ref, root), arguments.since)
            record = sources(version, since, arguments.ref, root)
            text = json.dumps(compact(record) if arguments.compact else record, indent=2, ensure_ascii=False) + "\n"
            if arguments.output:
                Path(arguments.output).parent.mkdir(parents=True, exist_ok=True)
                Path(arguments.output).write_text(text)
            else:
                sys.stdout.write(text)
            return 0
        else:
            version = arguments.version or workspace_version(root)
            if arguments.changelog_ref:
                changelog_text = git("show", f"{arguments.changelog_ref}:{CHANGELOG}", cwd=root)
            elif arguments.changelog:
                changelog_text = Path(arguments.changelog).read_text()
            else:
                changelog_text = None
            errors = check(version, arguments.since, arguments.ref, root, changelog_text)
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        detail = getattr(error, "stderr", "") or ""
        print(f"error: {error}\n{detail}".rstrip(), file=sys.stderr)
        return 1
    for error in errors:
        print(f"error: {error}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
