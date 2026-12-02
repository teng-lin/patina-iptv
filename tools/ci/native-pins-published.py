#!/usr/bin/env python3
"""Fail unless every committed native pin's release assets are public.

A pin can merge before its release exists: pull requests fetch the tested
Actions artifact instead (native_candidates.py), and promote-native.yml
publishes the release after the merge. Unsigned candidate and release builds
fetch only the public release, so an unpublished pin otherwise surfaces hours
later, when a release is cut. This check makes it visible on master at once.

--unchanged-since skips pins that changed after that commit, because the push
that changed them is the one being published at the same time. If that commit
is unavailable, every pin is checked.
"""

import argparse
import sys

import native_candidates as native


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--unchanged-since", metavar="COMMIT")
    args = parser.parse_args()
    since = args.unchanged_since
    if since is not None and not native.commit_available(since):
        print(f"::notice::Commit {since or '(none)'} is not available; checking every native pin")
        since = None
    missing, skipped = native.unpublished(unchanged_since=since)
    for platform in skipped:
        print(f"::notice::The {platform} native pin changed in this push; promote-native.yml publishes it now, and the next master run checks it")
    for platform, url, code in missing:
        print(f"::error::The {platform} native pin is not published (HTTP {code}): {url}")
    if missing:
        print("::error::Unsigned candidate and release packaging fetch only published native releases. "
              "Find the failed or stuck 'Promote tested native dependencies' run for the commit that changed the pin, "
              "fix it and re-run it, or publish the verified draft (docs/ci.md, Native dependency publication).")
        return 1
    print("Every committed native pin is published" + (f" (skipped, changed in this push: {', '.join(skipped)})" if skipped else ""))
    return 0


if __name__ == "__main__":
    sys.exit(main())
