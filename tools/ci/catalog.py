#!/usr/bin/env python3
"""Read the interface catalog and optionally write one browser package file per language.

Each non-English package file contains English source and translated text,
separated by a tab. en.tsv contains every English source, one per line.
"""
import argparse
from pathlib import Path
import re


def tags(i18n_rs):
    source = i18n_rs.read_text(encoding="utf-8")
    table = re.search(r"pub const LANGUAGES: &\[Language\] = &\[(.*?)\n\];", source, re.S)
    if not table:
        raise ValueError(f"{i18n_rs}: no LANGUAGES table")
    return re.findall(r'tag: "([^"]+)"', table.group(1))


def catalog(messages, languages):
    files = {tag: [] for tag in languages}
    missing = []
    seen = set()
    with messages.open(encoding="utf-8") as stream:
        for number, line in enumerate(stream, 1):
            columns = line.rstrip("\n").split("\t")
            source = columns[0]
            if (len(columns) > len(languages) or not source.strip() or source in seen
                    or any(text and not text.strip() for text in columns[1:])):
                raise ValueError(f"{messages}:{number}: invalid or duplicate catalog row {source!r}")
            seen.add(source)
            files[languages[0]].append(source)
            untranslated = []
            for index, tag in enumerate(languages[1:], 1):
                text = columns[index] if index < len(columns) else ""
                if text:
                    files[tag].append(f"{source}\t{text}")
                else:
                    untranslated.append(tag)
            if untranslated:
                missing.append(f"{number}: {source} ({', '.join(untranslated)})")
    return files, missing


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("messages", type=Path)
    parser.add_argument("i18n_rs", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("out", type=Path, nargs="?")
    mode.add_argument("--check", action="store_true", help="list incomplete rows")
    mode.add_argument("--require-complete", action="store_true", help="fail if any row is incomplete")
    args = parser.parse_args()
    try:
        files, missing = catalog(args.messages, tags(args.i18n_rs))
        if args.out is not None:
            args.out.mkdir(parents=True, exist_ok=True)
            for tag, lines in files.items():
                (args.out / f"{tag}.tsv").write_text(
                    "".join(f"{line}\n" for line in lines), encoding="utf-8", newline="\n"
                )
        elif missing:
            print(f"{len(missing)} catalog rows have missing translations:")
            print("\n".join(missing))
            return int(args.require_complete)
        else:
            print("Every catalog row has all translations.")
    except (OSError, ValueError) as error:
        parser.exit(1, f"{error}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
