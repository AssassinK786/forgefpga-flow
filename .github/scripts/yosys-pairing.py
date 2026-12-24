#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Adapted from scripts/yosys-pairing.py of openXC7/distribution (GPL-3.0): the API reader and the
# release/suite lookup are theirs, cut down to what a release started by hand needs. Their scheduling
# rules (waiting for late suites, counting failed runs) are left out for now.
"""Pick the YosysHQ oss-cad-suite release a build of this repository is paired with.

    yosys-pairing.py choose [--date YYYY-MM-DD]

Writes `key=value` lines (GITHUB_OUTPUT style) and a one-line reason on stderr:

    date=2026-12-23        the YosysHQ release: the tag of our release, and the date in every file name
    yyyymmdd=20261223      the same, as the suites and our archives spell it
    suite-<platform>=true  which of the three suites that release has

Without --date it is the newest YosysHQ release that has all three suites (looking back
LOOKBACK_DAYS days); with --date, that release, which must have them. Releases are fetched by their
tag, so there is no list to page through. GH_TOKEN or GITHUB_TOKEN is used when set.
"""

import argparse
import datetime as dt
import json
import os
import re
import sys
import urllib.error
import urllib.request

YOSYS_REPO = "YosysHQ/oss-cad-suite-build"
# Asset oss-cad-suite-<platform>-<YYYYMMDD>.tgz
SUITES = ("linux-x64", "darwin-arm64", "windows-x64")
LOOKBACK_DAYS = 14
DATE = re.compile(r"\d{4}-\d{2}-\d{2}")


def get(path):
    """GET on api.github.com: the decoded body, or None for a 404."""
    request = urllib.request.Request(
        f"https://api.github.com/{path}",
        headers={"Accept": "application/vnd.github+json", "User-Agent": "forgefpga-flow-pairing"},
    )
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    if token:
        request.add_header("Authorization", f"Bearer {token}")
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            return json.loads(response.read() or b"null")
    except urllib.error.HTTPError as error:
        if error.code != 404:
            raise
        return None


def suite_release(date):
    """{date, suites: {platform: present?}} for the YosysHQ release `date`, or None."""
    body = get(f"repos/{YOSYS_REPO}/releases/tags/{date}")
    if not body or body.get("draft") or not body.get("published_at"):
        return None
    digits = date.replace("-", "")
    present = {a["name"] for a in body.get("assets", []) if a.get("state") == "uploaded"}
    return {"date": date, "suites": {p: f"oss-cad-suite-{p}-{digits}.tgz" in present for p in SUITES}}


def newest():
    """The newest release with all three suites, from tomorrow back LOOKBACK_DAYS days."""
    day = dt.datetime.now(dt.timezone.utc).date() + dt.timedelta(days=1)
    for _ in range(LOOKBACK_DAYS + 1):
        found = suite_release(day.isoformat())
        if found and all(found["suites"].values()):
            return found
        day -= dt.timedelta(days=1)
    return None


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("command", choices=("choose",))
    parser.add_argument("--date", default="", help="the YosysHQ release to use (default: the newest)")
    args = parser.parse_args(argv)

    if args.date:
        if not DATE.fullmatch(args.date):
            raise SystemExit(f"--date {args.date!r} is not YYYY-MM-DD")
        release = suite_release(args.date)
        if release is None:
            raise SystemExit(f"YosysHQ has no release {args.date}")
        missing = [p for p, v in release["suites"].items() if not v]
        if missing:
            raise SystemExit(f"YosysHQ release {args.date} has no suite for {', '.join(missing)}")
    else:
        release = newest()
        if release is None:
            raise SystemExit(f"no YosysHQ release with all three suites in the last {LOOKBACK_DAYS} days")

    print(f"date={release['date']}")
    print(f"yyyymmdd={release['date'].replace('-', '')}")
    for platform, present in release["suites"].items():
        print(f"suite-{platform}={str(present).lower()}")
    print(f"YosysHQ oss-cad-suite {release['date']}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
