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
CHIPDB=$REPO/build/chipdb.json

export FORGEFPGA=$REPO/db

[[ -f $CHIPDB ]] || python3 "$TOOLS/gen_chipdb.py" -o "$CHIPDB"
if [[ -f vhdl_sources.txt ]]; then
    python3 "$TOOLS/vhdl_synth.py" --top "$TOP" --out vhdl_synth.v --list vhdl_sources.txt
fi
yosys -q -l yosys.log -s synth.ys

# Run PNR and produce the routing part of the bitstream.
# This is tried with up to three different seeds, in case one or two fail.
for seed in 1 2 3; do

    : > tools.log
    timeout "${NEXTPNR_TIMEOUT:-200}" nextpnr-himbaechel --device slg47910 -o pins="$PINS" \
        -o placement=placement_raw.json -o routing=routing_raw.json --json netlist.json \
        --freq "${FREQ:-50}" --timing-allow-fail --seed $seed > nextpnr.log 2>&1 &&
        python3 "$TOOLS/hb_emit.py" "$CHIPDB" placement_raw.json routing_raw.json placement.json routing.json 2> tools.log &&
        python3 "$TOOLS/route_bits.py" routing.json -o route.bin --lut-inputs lut_inputs.json 2>> tools.log && break
    [[ $seed == 3 ]] && { tail -30 nextpnr.log; cat tools.log; exit 1; }
done

python3 "$TOOLS/emit_sdc.py" placement.json -o placed.sdc --lut-inputs lut_inputs.json
python3 "$TOOLS/pack.py" placed.sdc -o bitstream.bin --route-template route.bin --mcu bitstream_mcu.bin > pack.log
python3 "$TOOLS/mcu_image.py" bitstream_mcu.bin bitstream_spi.bin

grep -E 'Unmapped|Coverage' pack.log || true
