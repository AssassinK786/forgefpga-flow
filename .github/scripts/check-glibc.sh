#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Fails if an ELF file in <tree> needs a newer glibc than <max version>, so that a package built on
# Ubuntu 22.04 does not quietly start to need more.
#   usage: check-glibc.sh <max version, e.g. 2.35> <tree>

set -euo pipefail
MAX=${1:?usage: $0 <max version> <tree>}
TREE=${2:?usage: $0 <max version> <tree>}

worst=0.0
while IFS= read -r -d '' f; do
	[[ $(head -c 4 "$f" | od -An -c | tr -d ' ') == '177ELF' ]] || continue
	need=$(objdump -T "$f" 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -n 1)
	[[ -n $need ]] || continue
	echo "$f: glibc $need"
	[[ $(printf '%s\n%s\n' "$worst" "$need" | sort -V | tail -n 1) == "$need" ]] && worst=$need
done < <(find "$TREE" -type f -print0)

echo "needs glibc $worst at most (allowed: $MAX)"
[[ $(printf '%s\n%s\n' "$MAX" "$worst" | sort -V | tail -n 1) == "$MAX" ]] || {
	echo "the tree needs glibc $worst, newer than $MAX" >&2
	exit 1
}
