#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# This script builds nextpnr-himbaechel for the SLG47910 on the host, for ENGINE=native (no container),
# and installs it as bin/nextpnr-forgefpga: oss-cad-suite has a nextpnr-himbaechel of its own, without the
# slg47910 architecture, and the two must not be mixed up.
# Needs a C++17 compiler, cmake, ninja, Boost (filesystem, program_options, thread, iostreams), Eigen3
# and Python 3. Running the flow natively also needs Yosys 0.70 or newer.
# Installs to build/native, PREFIX=... installs somewhere else.

set -euo pipefail
REPO=$(cd "$(dirname "$0")" && pwd)
PREFIX=${PREFIX:-$REPO/build/native}
BUILD=$REPO/build/nextpnr

# Check if the submodules are there
[[ -d $REPO/db/slg47910 ]] || {
	echo "the submodules are missing: git submodule update --init --recursive" >&2
	exit 1
}

# Turn off LTO on Windows, since linking bbasm fails with it on MinGW GCC. USE_IPO=ON turns it back on.
case $OSTYPE in
msys* | cygwin*) USE_IPO=${USE_IPO:-OFF} ;;
esac

# Configure, build and install nextpnr
cmake -S "$REPO/nextpnr" -B "$BUILD" -G Ninja \
	-DARCH=himbaechel \
	-DHIMBAECHEL_UARCH=slg47910 \
	-DHIMBAECHEL_SLG47910_DB="$REPO/db" \
	-DBUILD_PYTHON=OFF \
	-DBUILD_GUI=OFF \
	-DCMAKE_BUILD_TYPE=Release \
	-DCMAKE_INSTALL_PREFIX="$PREFIX" \
	${USE_IPO:+-DUSE_IPO=$USE_IPO}
cmake --build "$BUILD"
cmake --install "$BUILD"
for ext in "" .exe; do
	[[ -f $PREFIX/bin/nextpnr-himbaechel$ext ]] && mv -f "$PREFIX/bin/nextpnr-himbaechel$ext" "$PREFIX/bin/nextpnr-forgefpga$ext" || true
done

# Save the toolchain hash (nextpnr commit, db commit), so flow.sh knows when this has to run again
{
	git -C "$REPO/nextpnr" rev-parse HEAD
	git -C "$REPO/db" rev-parse HEAD
} 2>/dev/null |
	git hash-object --stdin 2>/dev/null | cut -c1-12 >"$PREFIX/source.rev"

# Optional: the Rust port of the flow's tools (BUILD_TOOLS=1; needs cargo), which steps.sh then prefers
[[ -z ${BUILD_TOOLS:-} ]] || PREFIX=$PREFIX "$REPO/install-tools.sh"

echo "Done. Build with: ENGINE=native ./flow.sh <top> <pins.pcf> <out dir> <source.v>..."
