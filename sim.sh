#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Simulates a testbench and records its waveform, <out dir>/<testbench top>.fst, for a viewer such
# as Surfer or GTKWave. Runs sim/run.sh in the container (podman or docker, whichever is installed)
# or on the host's tools (ENGINE=native: Icarus Verilog for Verilog, GHDL for VHDL).
#
#   sim.sh <testbench top> <out dir> <source.{v,sv,vhd,vhdl}>...
#
# The sources are the testbench and the design. Verilog goes through Icarus Verilog, VHDL through
# GHDL; a mixed design needs a Verilog testbench, and its VHDL is turned into Verilog by GHDL (so
# the waveform shows the VHDL parts' ports, not their inner signals). Verilog testbenches need no
# $dumpfile or $dumpvars: every signal is recorded. A testbench ends the simulation itself
# ($finish in Verilog, std.env.finish in VHDL).

set -euo pipefail
[[ $# -ge 3 ]] || {
	echo "usage: $0 <testbench top> <out dir> <source.{v,sv,vhd,vhdl}>..." >&2
	exit 1
}

# Where this script is, with symlinks resolved, for lib.sh.
self=$0
while [[ -L $self ]]; do
	t=$(readlink "$self")
	[[ $t == /* ]] && self=$t || self=$(dirname "$self")/$t
done
. "$(dirname "$self")/lib.sh"
pick_engine

REPO=$(dirname "$(abspath "$0")")
TOP=$1
mkdir -p "$2"
OUT=$(abspath "$2")
shift 2

# The sources, one list for each language, written to the output directory for sim/run.sh.
SOURCES=()
: >"$OUT/sim_verilog.txt"
: >"$OUT/sim_vhdl.txt"
for src; do
	[[ -f $src ]] || {
		echo "$src: no such file" >&2
		exit 1
	}
	abs=$(abspath "$src")
	SOURCES+=("$abs")
	case $abs in
	*.[vV][hH][dD] | *.[vV][hH][dD][lL]) host_tool_path "$abs" >>"$OUT/sim_vhdl.txt" ;;
	*) host_tool_path "$abs" >>"$OUT/sim_verilog.txt" ;;
	esac
done

if [[ $ENGINE == native ]]; then
	if [[ -s $OUT/sim_verilog.txt ]]; then
		command -v iverilog >/dev/null || {
			echo "native: iverilog (Icarus Verilog) not found" >&2
			exit 1
		}
	fi
	if [[ -s $OUT/sim_vhdl.txt ]]; then
		command -v ghdl >/dev/null || {
			echo "native: ghdl not found (required for VHDL sources)" >&2
			exit 1
		}
	fi
	(cd "$OUT" && bash "$REPO/sim/run.sh" "$TOP")
else
	ensure_image
	dirs=()
	for src in "${SOURCES[@]}"; do dirs+=("$(dirname "$src")"); done
	container_run "$OUT" "${dirs[@]}" -- bash "$REPO/sim/run.sh" "$TOP"
fi

[[ -f $OUT/$TOP.fst ]] || {
	echo "sim: the simulation wrote no $OUT/$TOP.fst" >&2
	exit 1
}
echo "$OUT/$TOP.fst"
