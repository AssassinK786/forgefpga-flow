#!/usr/bin/env bash
set -euo pipefail

[[ $# -ge 4 ]] || { echo "usage: $0 <top> <pins> <out dir> <source>..." >&2; exit 1; }
# The absolute path of an existing file or folder, symlinks resolved. Not realpath: it differs between
# systems (macOS's has no -m, for one).
abspath() {
    local p=$1 t
    while [[ -L $p ]]; do t=$(readlink "$p"); [[ $t == /* ]] && p=$t || p=$(dirname "$p")/$t; done
    if [[ -d $p ]]; then (CDPATH= cd -- "$p" && pwd -P)
    else printf '%s/%s\n' "$(CDPATH= cd -- "$(dirname "$p")" && pwd -P)" "$(basename "$p")"; fi
}
REPO=$(dirname "$(abspath "$0")")
TOP=$1
[[ -f $2 ]] || { echo "$2: no such file" >&2; exit 1; }
PINS=$(abspath "$2")
mkdir -p "$3"
OUT=$(abspath "$3")
shift 3
ENGINE=${ENGINE:-podman}
# Paths go into the FLOW script quoted (%q for the shell, "..." for Yosys), so folders with spaces work.
# Native on Windows (MSYS2/Cygwin): Yosys is a Windows program and does not translate MSYS paths inside
# its -p script, so those paths are given in mixed form (C:/...).
# Container: its Yosys (YoWASP) puts a /tmp of its own over the real one, so paths are given relative to
# $OUT, where Yosys runs.
ypath() {
    case $ENGINE:$OSTYPE in
        native:msys*|native:cygwin*) cygpath -m "$1" ;;
        native:*) printf '%s' "$1" ;;
        *) local base=${OUT%/} up=
           while [[ $base && $1 != "$base"/* ]]; do base=${base%/*}; up+=../; done
           printf '%s' "$up${1#"$base"/}" ;;
    esac
}
YSRCS=""
MOUNTS=(-v "$(dirname "$PINS"):$(dirname "$PINS"):ro")
for src in "$@"; do
    [[ -f $src ]] || { echo "$src: no such file" >&2; exit 1; }
    src=$(abspath "$src")
    YSRCS+="\"$(ypath "$src")\" "
    MOUNTS+=(-v "$(dirname "$src"):$(dirname "$src"):ro")
done
SYNTH=$REPO/synth
YSYNTH=$(ypath "$SYNTH")
TOOLS=$(printf %q "$REPO/tools")
CHIPDB=$(printf %q "$REPO/build/chipdb.json")
QPINS=$(printf %q "$PINS")
[[ -d $REPO/db/slg47910 ]] || { echo "the submodules are missing: git submodule update --init --recursive" >&2; exit 1; }
mkdir -p "$OUT" "$REPO/build"
# What the tools are built from: the nextpnr and db checkouts, and any files given (the Containerfile).
srcrev() {
    { git -C "$REPO/nextpnr" rev-parse HEAD; git -C "$REPO/db" rev-parse HEAD; for f; do git hash-object "$f"; done; } 2> /dev/null |
        git hash-object --stdin 2> /dev/null | cut -c1-12
}
# The chipdb is made again when the database or the tools that read it have changed since.
[[ -z $(find "$REPO/db/slg47910" "$REPO/tools" "$REPO/bitgen" -type f ! -name '*.pyc' -newer "$REPO/build/chipdb.json" -print -quit 2> /dev/null) ]] ||
    rm -f "$REPO/build/chipdb.json"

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
    if [[ -z ${NEXTPNR_BIN:-} ]]; then
        NEXTPNR_BIN=$REPO/build/native/bin
        [[ ! -d $NEXTPNR_BIN || $(cat "$REPO/build/native/source.rev" 2> /dev/null) == "$(srcrev)" ]] ||
            echo "native: nextpnr or db changed since ./install-native.sh last ran: run it again" >&2
    fi
    [[ -d $NEXTPNR_BIN ]] && export PATH="$NEXTPNR_BIN:$PATH"
    command -v nextpnr-himbaechel > /dev/null || { echo "native: nextpnr-himbaechel not found: run ./install-native.sh (or set NEXTPNR_BIN)" >&2; exit 1; }
    command -v yosys > /dev/null || { echo "native: yosys not found" >&2; exit 1; }
    yver=$(yosys -V | sed -n 's/^Yosys 0\.\([0-9]*\).*/\1/p')
    [[ -z $yver || $yver -ge 70 ]] ||
        echo "native: Yosys 0.$yver is older than 0.70: the bitstream may differ from the tested one" >&2
    (cd "$OUT" && bash -euo pipefail -c "$FLOW")
    echo "$OUT/bitstream_spi.bin"
    exit 0
fi

# Always the container's tools, never whatever Yosys/nextpnr is on the host's PATH.
# The image is named by what it is built from, so an update of nextpnr, db or the Containerfile builds
# a new one (and removes the old ones). IMAGE=... uses a given image instead.
NAME=localhost/forgefpga-flow
PRUNE=
if [[ -z ${IMAGE:-} ]]; then
    rev=$(srcrev "$REPO/Containerfile")
    IMAGE=$NAME:${rev:-latest}
    PRUNE=1
fi
if ! "$ENGINE" image inspect "$IMAGE" > /dev/null 2>&1; then
    "$ENGINE" build -t "$IMAGE" -f "$REPO/Containerfile" "$REPO"
    if [[ $PRUNE ]]; then
        "$ENGINE" image ls --format '{{.Repository}}:{{.Tag}}' | while read -r old; do
            [[ $old == "$NAME":* && $old != "$IMAGE" ]] && "$ENGINE" rmi "$old" > /dev/null 2>&1 || true
        done
    fi
fi
user=(--userns=keep-id)
[[ $ENGINE == docker ]] && user=(--user "$(id -u):$(id -g)")
"$ENGINE" run --rm --init "${user[@]}" -e NEXTPNR_TIMEOUT -e FREQ "${MOUNTS[@]}" -v "$REPO:$REPO" -v "$OUT:$OUT" -w "$OUT" "$IMAGE" bash -euo pipefail -c "$FLOW"
echo "$OUT/bitstream_spi.bin"
