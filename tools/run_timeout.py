#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later

# Runs a command with a time limit, the same way on Linux, macOS and Windows (macOS has no timeout(1)).
#   usage: run_timeout.py <seconds> <command> [<argument>...]
# The limit may have a suffix, as for timeout(1): s, m, h or d. 0 means no limit.
# Exits with the command's status, or with 124 if it ran out of time.

import math
import subprocess
import sys

UNITS = {"s": 1, "m": 60, "h": 3600, "d": 86400}


def seconds(text):
    unit = UNITS.get(text[-1:])
    value = float(text[:-1] if unit else text) * (unit or 1)
    if not math.isfinite(value) or value < 0:
        raise ValueError(text)
    return value


def main():
    if len(sys.argv) < 3:
        sys.exit("usage: run_timeout.py <seconds> <command> [<argument>...]")
    try:
        limit = seconds(sys.argv[1])
    except ValueError:
        print(f"run_timeout.py: invalid time limit '{sys.argv[1]}'", file=sys.stderr)
        sys.exit(125)
    command = sys.argv[2:]
    try:
        # On a timeout, run() kills the command and waits for it.
        status = subprocess.run(command, timeout=limit or None).returncode
    except subprocess.TimeoutExpired:
        print(f"run_timeout.py: {command[0]} stopped after {limit:g} s", file=sys.stderr)
        sys.exit(124)
    except OSError as e:
        print(f"run_timeout.py: {command[0]}: {e.strerror}", file=sys.stderr)
        sys.exit(127)
    # A command ended by a signal has a negative status: report it as a shell does.
    sys.exit(128 - status if status < 0 else status)


if __name__ == "__main__":
    main()
