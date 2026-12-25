#!/bin/bash
# Runs the post-nextpnr part of steps.sh purely with forgefpga-tools, from placement_raw.json/routing_raw.json of
# every ok golden design to bitstream_spi.bin, and compares every file with the golden one.
# Usage: rust/chain.sh [--bin PATH] [design...]
HERE=$(cd "$(dirname "$0")" && pwd)
BIN=$HERE/target/release/forgefpga-tools
[ "$1" = --bin ] && { BIN=$2; shift 2; }
CHIPDB=$HERE/../db/slg47910/graph.json
designs=${*:-$(awk '$2=="ok"{print $1}' "$HERE/golden/STATUS.txt")}
bad=0
for d in $designs; do
    g=$HERE/golden/$d
    w=$(mktemp -d)
    ( cd "$w" &&
      "$BIN" hb-emit "$CHIPDB" "$g/placement_raw.json" "$g/routing_raw.json" placement.json routing.json 2> tools.log &&
      "$BIN" route-bits routing.json -o route.bin --lut-inputs lut_inputs.json 2>> tools.log &&
      "$BIN" emit-sdc placement.json -o placed.sdc --lut-inputs lut_inputs.json > emit.out &&
      "$BIN" pack placed.sdc -o bitstream.bin --route-template route.bin --mcu bitstream_mcu.bin > pack.log &&
      "$BIN" mcu-image bitstream_mcu.bin bitstream_spi.bin ) || { echo "$d: a step FAILED"; bad=1; continue; }
    res=OK
    for f in placement.json routing.json route.bin lut_inputs.json placed.sdc bitstream.bin bitstream_mcu.bin bitstream_spi.bin pack.log; do
        cmp -s "$w/$f" "$g/$f" || { res="DIFF($f)"; bad=1; }
    done
    echo "$d: $res"
    rm -rf "$w"
done
exit $bad
