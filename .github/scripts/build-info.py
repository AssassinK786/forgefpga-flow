#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes BUILD-INFO.json, in the form of openXC7/distribution's release asset of that name.

    build-info.py archive --platform P --file-name F --date D --yosys-version V -o OUT
    build-info.py release --date D -o OUT  <per-archive BUILD-INFO.json>...

`archive` describes one archive (it is also packed into it); `release` merges those of every
platform into the one attached to the release. Revisions come from the environment (REV_FLOW,
REV_NEXTPNR, REV_DB) and the run from GITHUB_* when there is one. `yosys-release-tag` is the date of
the YosysHQ oss-cad-suite whose Yosys the archive was tested with, which is also our release tag.
"""

import argparse
import datetime as dt
import json
import os
import sys

PACKAGE = "forgefpga-toolchain"
DESCRIPTION = ("ForgeFPGA toolchain for the Renesas SLG47910: nextpnr-forgefpga (nextpnr-himbaechel "
               "with the slg47910 architecture), the device database and the flow that drives them")


def common(date):
    info = {
        "package-name": PACKAGE,
        "description": DESCRIPTION,
        "release-tag": date,
        "yosys-release-tag": date,
        "forgefpga-flow-revision": os.environ.get("REV_FLOW", ""),
        "nextpnr-forgefpga-revision": os.environ.get("REV_NEXTPNR", ""),
        "forgefpga-db-revision": os.environ.get("REV_DB", ""),
    }
    repo = os.environ.get("GITHUB_REPOSITORY")
    if repo:
        info.update({
            "build-repo": repo.lower(),
            "build-workflow": os.environ.get("GITHUB_WORKFLOW", ""),
            "workflow-run-id": os.environ.get("GITHUB_RUN_ID", ""),
            "workflow-run-number": os.environ.get("GITHUB_RUN_NUMBER", ""),
            "commit": os.environ.get("GITHUB_SHA", ""),
        })
    return info


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("command", choices=("archive", "release"))
    parser.add_argument("--date", required=True, help="YosysHQ release date, YYYY-MM-DD")
    parser.add_argument("--platform")
    parser.add_argument("--file-name")
    parser.add_argument("--yosys-version", default="")
    parser.add_argument("-o", "--output", required=True)
    parser.add_argument("inputs", nargs="*")
    args = parser.parse_intermixed_args(argv)

    info = common(args.date)
    now = dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%d %H:%M:%S UTC")
    if args.command == "archive":
        if not (args.platform and args.file_name):
            parser.error("archive needs --platform and --file-name")
        info["yosys-tested-version"] = args.yosys_version
        info["packages"] = {args.platform: {"file-name": args.file_name, "build-time": now}}
    else:
        packages = {}
        for path in args.inputs:
            with open(path) as f:
                part = json.load(f)
            if part.get("yosys-release-tag") != args.date:
                raise SystemExit(f"{path}: yosys-release-tag {part.get('yosys-release-tag')!r}, not {args.date}")
            packages.update(part["packages"])
            for key in ("forgefpga-flow-revision", "nextpnr-forgefpga-revision", "forgefpga-db-revision"):
                info[key] = part[key]
            info["yosys-tested-version"] = part.get("yosys-tested-version", "")
        info["packages"] = dict(sorted(packages.items()))
    with open(args.output, "w") as f:
        json.dump(info, f, indent=2)
        f.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
