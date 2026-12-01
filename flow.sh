#!/usr/bin/env bash
# Verilog to the SLG47910's SPI bitstream, <out dir>/bitstream_spi.bin. The steps are tools/steps.sh
# and synth/synth.ys; this sets them up and runs them in the container (podman, or ENGINE=docker) or on
# the host's tools (ENGINE=native).
set -euo pipefail
[[ $# -ge 4 ]] || { echo "usage: $0 <top> <pins> <out dir> <source>..." >&2; exit 1; }
ENGINE=${ENGINE:-podman}

# The absolute path of an existing file or folder, symlinks resolved. Not realpath: it differs between
# systems (macOS's has no -m, for one).
abspath() {
    local p=$1 t
    while [[ -L $p ]]; do t=$(readlink "$p"); [[ $t == /* ]] && p=$t || p=$(dirname "$p")/$t; done
    if [[ -d $p ]]; then (CDPATH= cd -- "$p" && pwd -P)
    else printf '%s/%s\n' "$(CDPATH= cd -- "$(dirname "$p")" && pwd -P)" "$(basename "$p")"; fi
}
# A path as Yosys gets it in synth.ys (quoted there, so folders with spaces work).
# Native on Windows (MSYS2/Cygwin): Yosys is a Windows program and does not translate MSYS paths in its
# scripts, so they are given in mixed form (C:/...).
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
# What the tools are built from: the nextpnr and db checkouts, and any files given (the Containerfile).
srcrev() {
    { git -C "$REPO/nextpnr" rev-parse HEAD; git -C "$REPO/db" rev-parse HEAD; for f; do git hash-object "$f"; done; } 2> /dev/null |
        git hash-object --stdin 2> /dev/null | cut -c1-12
}

REPO=$(dirname "$(abspath "$0")")
TOP=$1
[[ -f $2 ]] || { echo "$2: no such file" >&2; exit 1; }
PINS=$(abspath "$2")
mkdir -p "$3"
OUT=$(abspath "$3")
shift 3
SOURCES=()
for src; do
    [[ -f $src ]] || { echo "$src: no such file" >&2; exit 1; }
    SOURCES+=("$(abspath "$src")")
done
[[ -d $REPO/db/slg47910 ]] || { echo "the submodules are missing: git submodule update --init --recursive" >&2; exit 1; }
mkdir -p "$REPO/build"

# The Yosys script: synth/synth.ys with this design's top and sources filled in.
ysrcs=
for src in "${SOURCES[@]}"; do ysrcs+="\"$(ypath "$src")\" "; done
ys=$(< "$REPO/synth/synth.ys")
ys=${ys//@TOP@/"$TOP"}
ys=${ys//@SOURCES@/"${ysrcs% }"}
ys=${ys//@SYNTH@/"$(ypath "$REPO/synth")"}
printf '%s\n' "$ys" > "$OUT/synth.ys"

# The chipdb is made again when the database or the Python tools that read it have changed since.
[[ -z $(find "$REPO/db/slg47910" "$REPO/tools" "$REPO/bitgen" -type f \( -path "$REPO/db/*" -o -name '*.py' \) \
    -newer "$REPO/build/chipdb.json" -print -quit 2> /dev/null) ]] || rm -f "$REPO/build/chipdb.json"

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
    (cd "$OUT" && bash "$REPO/tools/steps.sh" "$PINS")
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
# The container sees the repository, the out dir and the folders of the pins and sources, at the same paths.
MOUNTS=(-v "$REPO:$REPO" -v "$OUT:$OUT" -v "$(dirname "$PINS"):$(dirname "$PINS"):ro")
for src in "${SOURCES[@]}"; do MOUNTS+=(-v "$(dirname "$src"):$(dirname "$src"):ro"); done
user=(--userns=keep-id)
[[ $ENGINE == docker ]] && user=(--user "$(id -u):$(id -g)")
"$ENGINE" run --rm --init "${user[@]}" -e NEXTPNR_TIMEOUT -e FREQ "${MOUNTS[@]}" -w "$OUT" "$IMAGE" \
    bash "$REPO/tools/steps.sh" "$PINS"
echo "$OUT/bitstream_spi.bin"
