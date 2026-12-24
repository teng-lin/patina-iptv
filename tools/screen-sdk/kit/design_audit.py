"""Check a guide comparison report offline. Only the author can attest to observations."""
import argparse
import json
from pathlib import Path
import sys


def example_side(description):
    return dict(description=description, status="untested", observed_exit=None,
                unintended_tune=None, evidence=[])


EXAMPLE = {
    "task": "Find what follows the match on B while keeping A playing.",
    "primary_input": "remote",
    "journeys": [{
        "name": "Down to B, look ahead, then Back",
        "expected_exit": "Live TV on A",
        "before": example_side("Previous guide with time above the grid"),
        "after": example_side("Show start time beside the focused title"),
    }],
}


def unique_object(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate JSON key")
    return obj


def require(condition, message):
    if not condition:
        raise ValueError(message)


def text_field(obj, key, prefix=""):
    value = obj.get(key)
    require(isinstance(value, str) and value.strip().casefold() not in ("", "untested", "tbd"),
            f"{prefix}{key} needs text")
    return value.strip()


def check_file(report, name, field):
    require(isinstance(name, str) and name.strip() and not set("\\:\0").intersection(name),
            f"{field} needs a relative file path using /")
    path = report.parent
    for part in name.split("/"):
        require(part not in ("", ".", ".."), f"{field} must stay under the report directory")
        path /= part
        require(not path.is_symlink(), f"{field} cannot use symlinks")
    require(path.resolve().is_relative_to(report.parent) and path.is_file()
            and not path.samefile(report) and path.stat().st_size > 0,
            f"{field} needs a nonempty file separate from the report")


def check_side(report, side, prefix, expected):
    require(isinstance(side, dict), f"{prefix} needs an object")
    text_field(side, "description", prefix)
    status = side.get("status")
    require(status in ("verified", "manual", "untested"),
            f"{prefix}status must be verified, manual or untested")
    files = side.get("evidence")
    require(isinstance(files, list), f"{prefix}evidence needs a list of paths")
    for index, name in enumerate(files):
        check_file(report, name, f"{prefix}evidence[{index}]")
    if status == "untested":
        require(side.get("observed_exit") is None and side.get("unintended_tune") is None,
                f"{prefix}untested observations must be null")
    else:
        require(files, f"{prefix}evidence needs at least one file")
        require(side.get("observed_exit") == expected, f"{prefix}observed_exit differs from expected_exit")
        require(side.get("unintended_tune") is False, f"{prefix}unintended_tune must be false")
    return status


def audit(report):
    require(report.is_file(), "expected a JSON report file")
    data = json.loads(report.read_text(encoding="utf-8"), object_pairs_hook=unique_object)
    require(isinstance(data, dict), "expected a report object")
    text_field(data, "task")
    text_field(data, "primary_input")
    journeys = data.get("journeys")
    require(isinstance(journeys, list) and journeys, "journeys needs a nonempty list")
    pending = []
    for index, journey in enumerate(journeys):
        prefix = f"journeys[{index}]."
        require(isinstance(journey, dict), f"journeys[{index}] needs an object")
        text_field(journey, "name", prefix)
        expected = text_field(journey, "expected_exit", prefix)
        for key in ("before", "after"):
            status = check_side(report, journey.get(key), prefix + key + ".", expected)
            if status != "verified":
                pending.append(f"{prefix}{key} is {status}")
    require(not pending, "incomplete review\n" + "\n".join(pending))
    return len(journeys)


def main(argv=None):
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog="For each side, record observed_exit matching expected_exit, unintended_tune=false "
               "and evidence paths relative to the report. Manual and untested checks stay open. "
               "Use verified only for checks supported by the evidence.")
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--example", action="store_true", help="print an untested JSON template")
    group.add_argument("report", nargs="?", type=Path, metavar="REPORT.json")
    args = parser.parse_args(argv)
    if args.example:
        print(json.dumps(EXAMPLE, indent=2))
        return 0
    try:
        count = audit(args.report.resolve())
    except (OSError, ValueError, RuntimeError) as error:
        print(f"audit: {error}", file=sys.stderr)
        return 1
    print(f"Journeys reported verified: {count}. Checked report fields and file presence only.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
