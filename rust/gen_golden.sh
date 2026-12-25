#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Regenerates rust/golden/<design>/ by running the Python flow (flow.sh, ENGINE=native) on every tests/*.v|*.vhd design.
# Needs: yosys >= 0.70 on PATH, ghdl (VHDL designs), nextpnr-forgefpga (set NEXTPNR_BIN to its folder),
# the db submodule checked out. Usage: rust/gen_golden.sh [design...]   (FORGEFPGA_PYTHON picks the Python)
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(dirname "$HERE")
export ENGINE=native
export FORGEFPGA_PYTHON=${FORGEFPGA_PYTHON:-python3}
designs=("$@")
[[ ${#designs[@]} -gt 0 ]] || designs=(blink io_tristate bram distram muxf_latch pll srl negedge_clk slg_pll iob_ff ram32m vhdl_bram vhdl_mixed)
# files each Python step reads or writes (inputs of one step are outputs of an earlier one)
keep=(placement_raw.json routing_raw.json placement.json routing.json route.bin lut_inputs.json
	placed.sdc bitstream.bin bitstream_mcu.bin bitstream_spi.bin pack.log nextpnr.log tools.log vhdl_sources.txt vhdl_synth.v)
mkdir -p "$HERE/golden"; touch "$HERE/golden/STATUS.txt"
for t in "${designs[@]}"; do
	srcs=()
	for f in "$REPO/tests/$t.v" "$REPO/tests/$t.vhd" "$REPO/tests/${t}"_*.v "$REPO/tests/${t}"_*.vhd; do [[ -f $f ]] && srcs+=("$f"); done
	tmp=$(mktemp -d)
	if (cd "$REPO" && nice -n 19 ./flow.sh top "tests/$t.pcf" "$tmp" "${srcs[@]}") >"$tmp/flow.out" 2>&1; then st=ok; else st=FAIL; fi
	d=$HERE/golden/$t; rm -rf "$d"; mkdir -p "$d"
	for f in "${keep[@]}" flow.out; do [[ -f $tmp/$f ]] && cp "$tmp/$f" "$d/"; done
	grep -E '^  Fmax ' "$tmp/flow.out" >"$d/fmax_summary.txt" 2>/dev/null
	cp "$REPO/tests/$t.pcf" "$d/pins.pcf"
	echo "$t $st"
	grep -v "^$t " "$HERE/golden/STATUS.txt" >"$HERE/golden/STATUS.tmp"; echo "$t $st" >>"$HERE/golden/STATUS.tmp"; mv "$HERE/golden/STATUS.tmp" "$HERE/golden/STATUS.txt"
	rm -rf "$tmp"
done
