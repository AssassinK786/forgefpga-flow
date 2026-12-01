#!/usr/bin/env bash
# The flow's steps, run by flow.sh in <out dir> (in the container, or on the host's tools):
# synth.ys (Yosys), nextpnr, then the bitstream tools, to bitstream_spi.bin.
#
#   tools/steps.sh <pins>
set -euo pipefail
REPO=$(cd "$(dirname "$0")/.." && pwd)
PINS=$1
TOOLS=$REPO/tools
CHIPDB=$REPO/build/chipdb.json
export FORGEFPGA=$REPO/db

[[ -f $CHIPDB ]] || python3 "$TOOLS/gen_chipdb.py" -o "$CHIPDB"
yosys -q -l yosys.log -s synth.ys

# Place and route, and the routes into bits: up to three seeds, until one gets through all of it.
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
