#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Downloads YosysHQ's oss-cad-suite of one release and unpacks it into <dest>/oss-cad-suite, whose
# bin/ has the Yosys the flow is tested with (and the suite's own Python, see forgefpga-flow).
#   usage: install-suite.sh <suite platform: linux-x64|darwin-arm64|windows-x64> <YYYY-MM-DD> <dest>
# Prints the path of the suite's bin/ on its last line.

set -euo pipefail
PLATFORM=${1:?usage: $0 <linux-x64|darwin-arm64|windows-x64> <YYYY-MM-DD> <dest>}
DATE=${2:?usage: $0 <platform> <YYYY-MM-DD> <dest>}
DEST=${3:?usage: $0 <platform> <YYYY-MM-DD> <dest>}

# Git Bash: RUNNER_TEMP is "D:\a\_temp"; tar -C cannot open that form, so use the POSIX path (/d/a/_temp).
[[ $OSTYPE == msys* || $OSTYPE == cygwin* ]] && command -v cygpath >/dev/null && DEST=$(cygpath -u "$DEST")

NAME=oss-cad-suite-$PLATFORM-${DATE//-/}.tgz
mkdir -p "$DEST"
curl -fsSL --retry 5 --retry-delay 10 -o "$DEST/$NAME" \
	"https://github.com/YosysHQ/oss-cad-suite-build/releases/download/$DATE/$NAME"
# On Windows (Git Bash) GNU tar takes "D:/..." for a remote host ("host:path"): --force-local.
# (bsdtar on macOS has no such option.)
force_local=()
[[ $OSTYPE == msys* || $OSTYPE == cygwin* ]] && force_local=(--force-local)
tar ${force_local[@]+"${force_local[@]}"} -xzf "$DEST/$NAME" -C "$DEST"
rm -f "$DEST/$NAME"
[[ -d $DEST/oss-cad-suite/bin ]] || {
	echo "$NAME has no oss-cad-suite/bin" >&2
	exit 1
}
echo "$DEST/oss-cad-suite/bin"
