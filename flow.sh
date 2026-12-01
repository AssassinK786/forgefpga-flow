#!/usr/bin/env bash
set -euo pipefail

[[ $# -ge 4 ]] || { echo "usage: $0 <top> <pins> <out dir> <source>..." >&2; exit 1; }
REPO=$(cd "$(dirname "$0")" && pwd)
TOP=$1
PINS=$(realpath "$2")
OUT=$(realpath -m "$3")
shift 3
ENGINE=${ENGINE:-podman}
# Paths go into the FLOW script quoted (%q for the shell, "..." for Yosys), so folders with spaces work.
# Native on Windows (MSYS2/Cygwin): Yosys is a Windows program and does not translate MSYS paths inside
# its -p script, so those paths are given in mixed form (C:/...).
ypath() {
    case $ENGINE:$OSTYPE in native:msys*|native:cygwin*) cygpath -m "$1" ;; *) printf '%s' "$1" ;; esac
}
YSRCS=""
MOUNTS=(-v "$(dirname "$PINS"):$(dirname "$PINS"):ro")
for src in "$@"; do
    YSRCS+="\"$(ypath "$(realpath "$src")")\" "
    MOUNTS+=(-v "$(dirname "$(realpath "$src")"):$(dirname "$(realpath "$src")"):ro")
done
SYNTH=$REPO/synth
YSYNTH=$(ypath "$SYNTH")
TOOLS=$(printf %q "$REPO/tools")
CHIPDB=$(printf %q "$REPO/build/chipdb.json")
QPINS=$(printf %q "$PINS")
IMAGE=${IMAGE:-localhost/forgefpga-flow}
[[ -d $REPO/db/slg47910 ]] || { echo "the submodules are missing: git submodule update --init" >&2; exit 1; }
mkdir -p "$OUT" "$REPO/build"

FLOW="
export FORGEFPGA=$(printf %q "$REPO/db")
[[ -f $CHIPDB ]] || python3 $TOOLS/gen_chipdb.py -o $CHIPDB
yosys -q -l yosys.log -p 'read_verilog -lib -specify +/xilinx/cells_sim.v +/xilinx/cells_xtra.v; read_verilog -lib \"$YSYNTH/bram_cells.v\"; read_verilog -sv $YSRCS; hierarchy -top $TOP; proc; flatten; tribuf -logic; synth -top $TOP -flatten -run :fine; memory_libmap -lib \"$YSYNTH/brams.txt\"; techmap -map \"$YSYNTH/bram_map.v\"; techmap -map +/techmap.v -map +/xilinx/arith_map.v -D LUT_SIZE=6; synth -lut 6 -run fine:; dfflegalize -cell \$_SDFFE_PP0P_ 0 -cell \$_SDFFE_PP1P_ 1 -cell \$_DFFE_PP0P_ 0 -cell \$_DFFE_PP1P_ 1 -cell \$_DLATCH_PP0_ x; opt_merge; abc -lut 6; opt_merge; techmap -map \"$YSYNTH/latch_map.v\"; techmap -D LUT_WIDTH=6 -map +/xilinx/lut_map.v -map +/xilinx/ff_map.v; clean; blackbox =* =A:top %d; write_json netlist.json'
for seed in 1 2 3; do
  : > tools.log
  timeout \${NEXTPNR_TIMEOUT:-200} nextpnr-himbaechel --device slg47910 -o pins=$QPINS -o placement=placement_raw.json \
    -o routing=routing_raw.json --json netlist.json --freq \${FREQ:-50} --timing-allow-fail --seed \$seed > nextpnr.log 2>&1 &&
    python3 $TOOLS/hb_emit.py $CHIPDB placement_raw.json routing_raw.json placement.json routing.json 2> tools.log &&
    python3 $TOOLS/route_bits.py routing.json -o route.bin --lut-inputs lut_inputs.json 2>> tools.log && break
  [[ \$seed == 3 ]] && { tail -30 nextpnr.log; cat tools.log; exit 1; }
done
python3 $TOOLS/emit_sdc.py placement.json -o placed.sdc --lut-inputs lut_inputs.json
python3 $TOOLS/pack.py placed.sdc -o bitstream.bin --route-template route.bin --mcu bitstream_mcu.bin > pack.log
python3 $TOOLS/mcu_image.py bitstream_mcu.bin bitstream_spi.bin
grep -E 'Unmapped|Coverage' pack.log || true
"

if [[ $ENGINE == native ]]; then
    # No container: host Yosys plus a nextpnr-himbaechel built with -DHIMBAECHEL_UARCH=slg47910
    # (./install-native.sh builds it into build/native; NEXTPNR_BIN overrides).
    NEXTPNR_BIN=${NEXTPNR_BIN:-$REPO/build/native/bin}
    [[ -d $NEXTPNR_BIN ]] && export PATH="$NEXTPNR_BIN:$PATH"
    command -v nextpnr-himbaechel > /dev/null || { echo "native: nextpnr-himbaechel not found: run ./install-native.sh (or set NEXTPNR_BIN)" >&2; exit 1; }
    (cd "$OUT" && bash -euo pipefail -c "$FLOW")
    echo "$OUT/bitstream_spi.bin"
    exit 0
fi

# Always the container's tools, never whatever Yosys/nextpnr is on the host's PATH.
"$ENGINE" image inspect "$IMAGE" > /dev/null 2>&1 || "$ENGINE" build -t "$IMAGE" -f "$REPO/Containerfile" "$REPO"
user=(--userns=keep-id)
[[ $ENGINE == docker ]] && user=(--user "$(id -u):$(id -g)")
"$ENGINE" run --rm --init "${user[@]}" -e NEXTPNR_TIMEOUT -e FREQ "${MOUNTS[@]}" -v "$REPO:$REPO" -v "$OUT:$OUT" -w "$OUT" "$IMAGE" bash -euo pipefail -c "$FLOW"
echo "$OUT/bitstream_spi.bin"
