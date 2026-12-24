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
CHIPDB=$REPO/db/slg47910/graph.json

export FORGEFPGA=$REPO/db

if [[ -f vhdl_sources.txt ]]; then
    "$PYTHON" "$TOOLS/vhdl_synth.py" --top "$TOP" --out vhdl_synth.v --list vhdl_sources.txt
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
    "$PYTHON" "$TOOLS/run_timeout.py" "${NEXTPNR_TIMEOUT:-200}" nextpnr-himbaechel --device slg47910 -o pins="$PINS" \
        -o placement=placement_raw.json -o routing=routing_raw.json --json netlist.json \
        -o speed="$speed" --freq "${FREQ:-50}" --timing-allow-fail --seed $seed > nextpnr.log 2>&1 &&
        "$PYTHON" "$TOOLS/hb_emit.py" "$CHIPDB" placement_raw.json routing_raw.json placement.json routing.json 2> tools.log &&
        "$PYTHON" "$TOOLS/route_bits.py" routing.json -o route.bin --lut-inputs lut_inputs.json 2>> tools.log && break
    [[ $seed == 3 ]] && { tail -30 nextpnr.log; cat tools.log; exit 1; }
done

"$PYTHON" "$TOOLS/emit_sdc.py" placement.json -o placed.sdc --lut-inputs lut_inputs.json
"$PYTHON" "$TOOLS/pack.py" placed.sdc -o bitstream.bin --route-template route.bin --mcu bitstream_mcu.bin > pack.log
"$PYTHON" "$TOOLS/mcu_image.py" bitstream_mcu.bin bitstream_spi.bin

grep -E 'Unmapped|Coverage' pack.log || true

# Each clock's Fmax after routing: at the corner placed and routed for, with its target, and at the
# other corners, on the same routes.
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
