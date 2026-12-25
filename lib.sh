# SPDX-License-Identifier: GPL-3.0-or-later

# Shared by flow.sh and sim.sh: which engine to use, paths, and running a command in the toolchain's
# container. Both set REPO (this folder) before calling anything here.

# Use podman if it is installed, otherwise docker. ENGINE=... picks one (or native: the host's tools).
pick_engine() {
	[[ -z ${ENGINE:-} ]] || return 0
	if command -v podman >/dev/null; then
		ENGINE=podman
	elif command -v docker >/dev/null; then
		ENGINE=docker
	else
		echo "neither podman nor docker found: install one, or use ENGINE=native" >&2
		exit 1
	fi
}

# Sets FORGEFPGA_PYTHON, the Python the flow's tools run with, for the host's tools (ENGINE=native):
#   1. FORGEFPGA_PYTHON, if set;
#   2. the oss-cad-suite's own, next to nextpnr (NEXTPNR_BIN) or next to Yosys: bin/tabbypy3 on Linux and
#      macOS, lib/python3.exe on Windows (the folder above bin/);
#   3. python3 (or python) on the PATH.
pick_python() {
	local dir p
	if [[ -z ${FORGEFPGA_PYTHON:-} ]]; then
		for dir in "${NEXTPNR_BIN:-}" "$(dirname "$(command -v yosys 2>/dev/null || echo .)")"; do
			[[ -d $dir ]] || continue
			dir=$(cd "$dir" && pwd)
			for p in "$dir/tabbypy3" "$dir/../lib/python3.exe"; do
				[[ -f $p && -x $p ]] && FORGEFPGA_PYTHON=$p && break 2
			done
		done
	fi
	if [[ -z ${FORGEFPGA_PYTHON:-} ]]; then
		FORGEFPGA_PYTHON=$(command -v python3 2>/dev/null || command -v python 2>/dev/null) || {
			echo "native: no Python found: put the oss-cad-suite's bin/ on the PATH, or set FORGEFPGA_PYTHON" >&2
			return 1
		}
	fi
	export FORGEFPGA_PYTHON
}

# Sets FORGEFPGA_TOOLS to rust or python: which implementation of the flow's tools (tools/*.py or the
# forgefpga-tools binary, see rust/) steps.sh runs. FORGEFPGA_TOOLS=python|rust forces one (rust without
# the binary is an error); otherwise (auto, the default) it is rust when the binary is there and runs
# on this machine, else python. The binary is FORGEFPGA_TOOLS_BIN, by default build/native/bin/forgefpga-tools
# (install-tools.sh puts it there). Needs REPO.
pick_tools() {
	local bin=${FORGEFPGA_TOOLS_BIN:-} want=${FORGEFPGA_TOOLS:-auto}
	if [[ -z $bin ]]; then
		for bin in "$REPO/build/native/bin/forgefpga-tools" "$REPO/build/native/bin/forgefpga-tools.exe"; do
			[[ -f $bin ]] && break
		done
		[[ -f $bin ]] || bin=
	fi
	case $want in
	python) FORGEFPGA_TOOLS=python ;;
	rust | auto)
		if [[ -f $bin && -x $bin ]] && "$bin" --version >/dev/null 2>&1; then
			FORGEFPGA_TOOLS=rust
			FORGEFPGA_TOOLS_BIN=$bin
			export FORGEFPGA_TOOLS_BIN
		elif [[ $want == rust ]]; then
			echo "FORGEFPGA_TOOLS=rust: no working forgefpga-tools binary at ${bin:-$REPO/build/native/bin/forgefpga-tools}: run ./install-tools.sh (or set FORGEFPGA_TOOLS_BIN)" >&2
			return 1
		else
			FORGEFPGA_TOOLS=python
		fi
		;;
	*)
		echo "FORGEFPGA_TOOLS must be python, rust or auto (not $want)" >&2
		return 1
		;;
	esac
	export FORGEFPGA_TOOLS
}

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

# A host path as the native tools on Windows take it (C:/...); elsewhere, and in the container, as is.
host_tool_path() {
	if [[ $ENGINE == native && ($OSTYPE == msys* || $OSTYPE == cygwin*) ]]; then
		cygpath -m "$1"
	else
		printf '%s\n' "$1"
	fi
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

# Build the container image if needed, and set IMAGE to it. Its tag is the toolchain hash, so changes
# trigger a rebuild (and old images are removed). IMAGE=... uses a given image instead.
ensure_image() {
	local name=localhost/forgefpga-flow prune= rev old
	if [[ -z ${IMAGE:-} ]]; then
		rev=$(get_toolchain_hash "$REPO/Containerfile")
		IMAGE=$name:${rev:-latest}
		prune=1
	fi

	if ! "$ENGINE" image inspect "$IMAGE" >/dev/null 2>&1; then
		"$ENGINE" build -t "$IMAGE" -f "$REPO/Containerfile" "$REPO"
		if [[ $prune ]]; then
			"$ENGINE" image ls --format '{{.Repository}}:{{.Tag}}' | while read -r old; do
				[[ $old == "$name":* && $old != "$IMAGE" ]] && "$ENGINE" rmi "$old" >/dev/null 2>&1 || true
			done
		fi
	fi
}

# Runs a command in the container, in <work dir>:
#   container_run <work dir> <read-only dir>... -- <command>...
# This repo and the work dir are mounted read-write, the other dirs read-only, each at its own path.
# Each folder only once, as podman and docker refuse a folder mounted both read-write and read-only.
container_run() {
	local work=$1 mounted=$'\n' mounts=() user dir
	shift
	add_mount() {
		[[ $mounted == *$'\n'"$1"$'\n'* ]] && return
		mounted+="$1"$'\n'
		mounts+=(-v "$1:$1${2:+:$2}")
	}
	add_mount "$REPO"
	add_mount "$work"
	while [[ $1 != -- ]]; do
		add_mount "$1" ro
		shift
	done
	shift

	# Run as the user, so the files written belong to them. Podman (also when installed as "docker")
	# does this with keep-id, docker with the user's IDs.
	if [[ $("$ENGINE" --version 2>/dev/null) == *[Pp]odman* ]]; then
		user=(--userns=keep-id)
	else
		user=(--user "$(id -u):$(id -g)")
	fi

	"$ENGINE" run --rm --init "${user[@]}" -e NEXTPNR_TIMEOUT -e FREQ -e SPEED -e GHDL_STD -e GHDL_FLAGS \
		"${mounts[@]}" -w "$work" "$IMAGE" "$@"
}
