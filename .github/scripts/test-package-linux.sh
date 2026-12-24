#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Runs the flow with a tree bundled by bundle-native.sh in a minimal container, which has none of the
# build dependencies: only Python, and the Yosys of oss-cad-suite SUITE_DATE (YYYY-MM-DD, required), are added.
#   usage: test-package-linux.sh <bundled tree> <top> <pins.pcf> <out dir> <source>...
# Paths are relative to the repository. IMAGE=... picks the image (default: ubuntu:24.04).
# ARCHIVE=1: <bundled tree> is an unpacked release archive (make-archive.sh), and the flow runs from
# its own copy (bin/forgefpga-flow) instead of this repository's.

set -euo pipefail
[[ $# -ge 5 ]] || {
	echo "usage: $0 <bundled tree> <top> <pins.pcf> <out dir> <source>..." >&2
	exit 1
}

if [[ -z ${IN_CONTAINER:-} ]]; then
	cd "$(dirname "$0")/../.."
	exec docker run --rm --init -v "$PWD:/repo" -w /repo -e IN_CONTAINER=1 -e ARCHIVE="${ARCHIVE:-}" -e SUITE_DATE="${SUITE_DATE:?SUITE_DATE=YYYY-MM-DD}" \
		-e OWNER="$(id -u):$(id -g)" "${IMAGE:-ubuntu:24.04}" bash ".github/scripts/$(basename "$0")" "$@"
fi

TREE=$1 OUT=$4
shift
# Hand what root writes here back to the user.
trap 'chown -R "$OWNER" "$OUT" 2>/dev/null || true' EXIT
export PYTHONDONTWRITEBYTECODE=1 DEBIAN_FRONTEND=noninteractive

# The binary has to start before anything is installed.
ldd "$TREE/bin/nextpnr-himbaechel"
"$TREE/bin/nextpnr-himbaechel" --version

apt-get update -q
apt-get install -qy --no-install-recommends python3 python3-venv ca-certificates curl
python3 -m venv /opt/python
suite_bin=$(.github/scripts/install-suite.sh linux-x64 "$SUITE_DATE" /opt/suite | tail -n 1)
export PATH=$suite_bin:/opt/python/bin:$PATH
yosys -V

if [[ -n ${ARCHIVE:-} ]]; then
	"$TREE/bin/forgefpga-flow" "$@"
else
	NEXTPNR_BIN=$PWD/$TREE/bin ENGINE=native ./flow.sh "$@"
fi
