#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Compares the bitstreams of the Build workflow with the container's, and writes a table to the job
# summary (or to the terminal).
#   usage: compare-bitstreams.sh <folder with the bitstream-* artifacts>
# Same Yosys, same nextpnr and db commits: Linux builds must reproduce the container's bitstream
# exactly. macOS and Windows have compilers and libraries of their own, so a difference there is
# reported, not failed.

set -euo pipefail
DIR=${1:?usage: $0 <folder with the bitstream-* artifacts>}
SUMMARY=${GITHUB_STEP_SUMMARY:-/dev/stdout}

bitstream() { find "$DIR/bitstream-$1" -name bitstream_spi.bin | head -n 1; }
hash() { sha256sum "$1" | cut -c1-16; }

ref=$(bitstream container)
[[ -n $ref ]] || {
	echo "::error::no bitstream from the container"
	exit 1
}
{
	echo "| build | sha256 | same as container |"
	echo "|---|---|---|"
	echo "| container | \`$(hash "$ref")\` | - |"
} >>"$SUMMARY"

status=0
for path in "$DIR"/bitstream-*/; do
	build=$(basename "$path")
	build=${build#bitstream-}
	[[ $build != container ]] || continue
	f=$(bitstream "$build")
	if [[ -z $f ]]; then
		echo "::error::$build: no bitstream in the artifact"
		status=1
		continue
	fi
	if cmp -s "$ref" "$f"; then
		same=yes
	else
		same=NO
		if [[ $build == *-Linux ]]; then
			echo "::error::$build bitstream differs from the container's"
			status=1
		else
			echo "::warning::$build bitstream differs from the container's"
		fi
	fi
	echo "| $build | \`$(hash "$f")\` | $same |" >>"$SUMMARY"
done
exit $status
