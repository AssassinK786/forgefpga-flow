#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# This script sets up the build environment and runs the flow steps in steps.sh,
# in a container (podman or docker, whichever is installed) or on the host's tools (ENGINE=native).

set -euo pipefail
[[ $# -ge 4 ]] || {
	echo "usage: $0 <top> <pins.pcf> <out dir> <source.{v,sv,vhd,vhdl}>..." >&2
	exit 1
}

# Use podman if it is installed, otherwise docker. ENGINE=... picks one.
if [[ -z ${ENGINE:-} ]]; then
	if command -v podman >/dev/null; then
		ENGINE=podman
	elif command -v docker >/dev/null; then
		ENGINE=docker
	else
		echo "neither podman nor docker found: install one, or use ENGINE=native" >&2
		exit 1
	fi
fi

# The absolute path of an existing file or folder, with symlinks resolved.
# We use this function instead of realpath, since that may not work everywhere, e.g. macOS
abspath() {
	local p=$1 t
	while [[ -L $p ]]; do
		t=$(readlink "$p")
		[[ $t == /* ]] && p=$t || p=$(dirname "$p")/$t
	done
	if [[ -d $p ]]; then
		(CDPATH= cd -- "$p" && pwd -P)
	else printf '%s/%s\n' "$(CDPATH= cd -- "$(dirname "$p")" && pwd -P)" "$(basename "$p")"; fi
}

# Converts a host path into the form Yosys can open: C:/... on Windows, and in the container
# relative to the output directory (its Yosys, YoWASP, has its own /tmp).
convert_to_yosys_path() {
	case $ENGINE:$OSTYPE in
	native:msys* | native:cygwin*) cygpath -m "$1" ;;
	native:*) printf '%s' "$1" ;;
	*)
		local base=${OUT%/} up=
		while [[ $base && $1 != "$base"/* ]]; do
			base=${base%/*}
			up+=../
		done
		printf '%s' "$up${1#"$base"/}"
		;;
	esac
}

# Creates a hash of the build env (nextpnr commit, db commit, containerfile content)
# This is used so we know if we have to rebuild the tools e.g. if something changes upstream.
get_toolchain_hash() {
	{
		git -C "$REPO/nextpnr" rev-parse HEAD
		git -C "$REPO/db" rev-parse HEAD
		for f; do git hash-object "$f"; done
	} 2>/dev/null |
		git hash-object --stdin 2>/dev/null | cut -c1-12
}

REPO=$(dirname "$(abspath "$0")")
TOP=$1

[[ -f $2 ]] || {
	echo "$2: no such file" >&2
	exit 1
}
PINS=$(abspath "$2")

mkdir -p "$3"
OUT=$(abspath "$3")
shift 3

# Create lists of Verilog/SystemVerilog and VHDL source files
SOURCES=()
VERILOG_SOURCES=()
VHDL_SOURCES=()
for src; do
	[[ -f $src ]] || {
		echo "$src: no such file" >&2
		exit 1
	}
	abs=$(abspath "$src")
	SOURCES+=("$abs")
	case $abs in
	*.[vV][hH][dD] | *.[vV][hH][dD][lL]) VHDL_SOURCES+=("$abs") ;;
	*) VERILOG_SOURCES+=("$abs") ;;
	esac
done

# Check if the submodules are there
[[ -d $REPO/db/slg47910 ]] || {
	echo "the submodules are missing: git submodule update --init --recursive" >&2
	exit 1
}

# Create build directory
mkdir -p "$REPO/build"

# Create the Yosys script (synth.ys) in the output directory
ysrcs=
for src in "${VERILOG_SOURCES[@]}"; do ysrcs+="\"$(convert_to_yosys_path "$src")\" "; done
if [[ ${#VHDL_SOURCES[@]} -gt 0 ]]; then
	: >"$OUT/vhdl_sources.txt"
	for src in "${VHDL_SOURCES[@]}"; do
		if [[ $ENGINE == native && ($OSTYPE == msys* || $OSTYPE == cygwin*) ]]; then
			printf '%s\n' "$(cygpath -m "$src")" >>"$OUT/vhdl_sources.txt"
		else
			printf '%s\n' "$src" >>"$OUT/vhdl_sources.txt"
		fi
	done
	ysrcs+="\"vhdl_synth.v\" "
else
	rm -f "$OUT/vhdl_sources.txt" "$OUT/vhdl_synth.v"
fi
ys=$(<"$REPO/synth/synth.ys")
ys=${ys//@TOP@/"$TOP"}
ys=${ys//@SOURCES@/"${ysrcs% }"}
ys=${ys//@SYNTH@/"$(convert_to_yosys_path "$REPO/synth")"}
printf '%s\n' "$ys" >"$OUT/synth.ys"

# Rebuild the chipdb, when the database or the Python tools that read it have changed
[[ -z $(find "$REPO/db/slg47910" "$REPO/tools" "$REPO/bitgen" -type f \( -path "$REPO/db/*" -o -name '*.py' \) \
	-newer "$REPO/build/chipdb.json" -print -quit 2>/dev/null) ]] || rm -f "$REPO/build/chipdb.json"

if [[ $ENGINE == native ]]; then

	# When no container is used, we use the host's Yosys plus a
	# nextpnr-himbaechel built with -DHIMBAECHEL_UARCH=slg47910

	if [[ -z ${NEXTPNR_BIN:-} ]]; then
		NEXTPNR_BIN=$REPO/build/native/bin
		[[ ! -d $NEXTPNR_BIN || $(cat "$REPO/build/native/source.rev" 2>/dev/null) == "$(get_toolchain_hash)" ]] ||
			echo "native: nextpnr or db changed since ./install-native.sh last ran: run it again" >&2
	fi

	[[ -d $NEXTPNR_BIN ]] && export PATH="$NEXTPNR_BIN:$PATH"

	command -v nextpnr-himbaechel >/dev/null || {
		echo "native: nextpnr-himbaechel not found: run ./install-native.sh (or set NEXTPNR_BIN)" >&2
		exit 1
	}

	command -v yosys >/dev/null || {
		echo "native: yosys not found" >&2
		exit 1
	}

	if [[ ${#VHDL_SOURCES[@]} -gt 0 ]]; then
		command -v ghdl >/dev/null || {
			echo "native: ghdl not found (required for VHDL sources)" >&2
			exit 1
		}
	fi

	yver=$(yosys -V | sed -n 's/^Yosys 0\.\([0-9]*\).*/\1/p')
	[[ -z $yver || $yver -ge 70 ]] || {
		echo "native: Yosys 0.$yver is older than 0.70: the bitstream may differ from the tested one" >&2
	}

	(cd "$OUT" && bash "$REPO/steps.sh" "$PINS" "$TOP")
	echo "$OUT/bitstream_spi.bin"

	exit 0
fi

# Build the container image if needed. Its tag is the toolchain hash, so changes trigger a rebuild
# (and old images are removed). IMAGE=... uses a given image instead.
NAME=localhost/forgefpga-flow
PRUNE=

if [[ -z ${IMAGE:-} ]]; then
	rev=$(get_toolchain_hash "$REPO/Containerfile")
	IMAGE=$NAME:${rev:-latest}
	PRUNE=1
fi

if ! "$ENGINE" image inspect "$IMAGE" >/dev/null 2>&1; then
	"$ENGINE" build -t "$IMAGE" -f "$REPO/Containerfile" "$REPO"
	if [[ $PRUNE ]]; then
		"$ENGINE" image ls --format '{{.Repository}}:{{.Tag}}' | while read -r old; do
			[[ $old == "$NAME":* && $old != "$IMAGE" ]] && "$ENGINE" rmi "$old" >/dev/null 2>&1 || true
		done
	fi
fi

# Add container mount points for this repo, the output directory, and the input directories for
# HDL source files and pin mapping files. Each folder only once, as podman and docker refuse a folder
# mounted both read-write and read-only.
MOUNTS=()
mounted=$'\n'
add_mount() {
	[[ $mounted == *$'\n'"$1"$'\n'* ]] && return
	mounted+="$1"$'\n'
	MOUNTS+=(-v "$1:$1${2:+:$2}")
}
add_mount "$REPO"
add_mount "$OUT"
add_mount "$(dirname "$PINS")" ro
for src in "${SOURCES[@]}"; do add_mount "$(dirname "$src")" ro; done

# Run as the user, so the files written belong to them. Podman (also when installed as "docker")
# does this with keep-id, docker with the user's IDs.
if [[ $("$ENGINE" --version 2>/dev/null) == *[Pp]odman* ]]; then
	user=(--userns=keep-id)
else
	user=(--user "$(id -u):$(id -g)")
fi

"$ENGINE" run --rm --init "${user[@]}" -e NEXTPNR_TIMEOUT -e FREQ -e GHDL_STD -e GHDL_FLAGS "${MOUNTS[@]}" \
	-w "$OUT" "$IMAGE" bash "$REPO/steps.sh" "$PINS" "$TOP"

echo "$OUT/bitstream_spi.bin"
