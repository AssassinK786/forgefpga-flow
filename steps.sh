#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Runs the flow step by step. This script is invoked by flow.sh.
# Usage:
#   steps.sh <pin_mapping_file> [top]

set -euo pipefail

REPO=$(cd "$(dirname "$0")" && pwd)
PINS=$1
TOP=${2:-top}
TOOLS=$REPO/tools
# The Python the tools run with: flow.sh sets FORGEFPGA_PYTHON on the host (the oss-cad-suite's own), the
# container has python3.
PYTHON=${FORGEFPGA_PYTHON:-python3}
# Which tools implementation: tools/*.py with that Python, or the Rust binary forgefpga-tools (rust/).
# FORGEFPGA_TOOLS=python|rust|auto (default: rust when build/native/bin/forgefpga-tools runs, else python).
. "$REPO/lib.sh"
pick_tools
# tool <name> <args>...: name is the Python tool's file name without .py (the subcommand has - for _)
tool() {
    local name=$1
    shift
    if [[ $FORGEFPGA_TOOLS == rust ]]; then
        "$FORGEFPGA_TOOLS_BIN" "${name//_/-}" "$@"
    else
        "$PYTHON" "$TOOLS/$name.py" "$@"
    fi
}
CHIPDB=$REPO/db/slg47910/graph.json

export FORGEFPGA=$REPO/db

if [[ -f vhdl_sources.txt ]]; then
    tool vhdl_synth --top "$TOP" --out vhdl_synth.v --list vhdl_sources.txt
fi
yosys -q -l yosys.log -s synth.ys

# The corner (speed grade) to place and route for, SPEED: worst, the default (the vendor's worst
# case: slow silicon, 0.99 V, 85 °C), typical (1.1 V, 25 °C), or a corner's name in the database.
# The routes are timed at the other corner too, and both are printed at the end.
case ${SPEED:-worst} in
worst) speed=ss0p99v85c_RCworst ;;
typical) speed=tt1p1v25c_Typical ;;
*) speed=$SPEED ;;
esac

# Run PNR and produce the routing part of the bitstream.
# This is tried with up to three different seeds, in case one or two fail.
# NEXTPNR_TIMEOUT limits each try, in seconds (0: no limit).
for seed in 1 2 3; do

    : > tools.log
    tool run_timeout "${NEXTPNR_TIMEOUT:-200}" nextpnr-forgefpga --device slg47910 -o pins="$PINS" \
        -o placement=placement_raw.json -o routing=routing_raw.json --json netlist.json \
        -o speed="$speed" --freq "${FREQ:-50}" --timing-allow-fail --seed $seed > nextpnr.log 2>&1 &&
        tool hb_emit "$CHIPDB" placement_raw.json routing_raw.json placement.json routing.json 2> tools.log &&
        tool route_bits routing.json -o route.bin --lut-inputs lut_inputs.json 2>> tools.log && break
    [[ $seed == 3 ]] && { tail -30 nextpnr.log; cat tools.log; exit 1; }
done

tool emit_sdc placement.json -o placed.sdc --lut-inputs lut_inputs.json
tool pack placed.sdc -o bitstream.bin --route-template route.bin --mcu bitstream_mcu.bin > pack.log
tool mcu_image bitstream_mcu.bin bitstream_spi.bin

grep -E 'Unmapped|Coverage' pack.log || true

# Each clock's Fmax after routing: at the corner placed and routed for, with its target, and at the
# other corners, on the same routes.
fmax_summary() {
if [[ $FORGEFPGA_TOOLS == rust ]]; then
    "$FORGEFPGA_TOOLS_BIN" fmax-summary nextpnr.log
    return
fi
"$PYTHON" - nextpnr.log <<'PY'
import re, sys
log = open(sys.argv[1]).read()
name = lambda c: "worst case" if "worst" in c else "typical" if "ypical" in c else c
timed = re.search(r"placed and routed at corner (\S+)", log)
fmax = {}
for clock, mhz, verdict, target in re.findall(r"Max frequency for clock '([^']*)': ([\d.]+) MHz \((\w+) at ([\d.]+) MHz\)", log):
    fmax[clock] = f"{float(mhz):.1f} MHz {name(timed[1]) if timed else ''} ({verdict} at {float(target):g} MHz)"
for corner, clock, mhz in re.findall(r"at corner (\S+): Max frequency for clock '([^']*)': ([\d.]+) MHz", log):
    if clock in fmax:
        fmax[clock] += f", {float(mhz):.1f} MHz {name(corner)}"
for clock, text in fmax.items():
    print(f"  Fmax {clock}: {text}")
PY
}
fmax_summary
