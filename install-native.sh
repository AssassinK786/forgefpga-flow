#!/usr/bin/env bash
# Build nextpnr-himbaechel (slg47910) on the host, for ENGINE=native: no container needed.
# Needs: a C++17 compiler, cmake, ninja, Boost (filesystem, program_options, thread, iostreams), Eigen3,
# Python 3 and Yosys on PATH. Installs to <repo>/build/native (override with PREFIX=...).
set -euo pipefail
REPO=$(cd "$(dirname "$0")" && pwd)
PREFIX=${PREFIX:-$REPO/build/native}
# LTO (CMake IPO) fails to link bbasm with MinGW GCC (Boost wrapexcept thunks), so it is off on Windows.
case $OSTYPE in msys*|cygwin*) USE_IPO=${USE_IPO:-OFF} ;; esac
[[ -d $REPO/db/slg47910 ]] || { echo "the submodules are missing: git submodule update --init --recursive" >&2; exit 1; }
cmake -S "$REPO/nextpnr" -B "$REPO/build/nextpnr" -G Ninja -DARCH=himbaechel -DHIMBAECHEL_UARCH=slg47910 \
    -DHIMBAECHEL_SLG47910_DB="$REPO/db" -DBUILD_PYTHON=OFF -DBUILD_GUI=OFF -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX="$PREFIX" ${USE_IPO:+-DUSE_IPO=$USE_IPO}
cmake --build "$REPO/build/nextpnr"
cmake --install "$REPO/build/nextpnr"
# What it was built from, for flow.sh to tell when this needs to run again.
{ git -C "$REPO/nextpnr" rev-parse HEAD; git -C "$REPO/db" rev-parse HEAD; } 2> /dev/null |
    git hash-object --stdin 2> /dev/null | cut -c1-12 > "$PREFIX/source.rev"
echo "Done. Build with: ENGINE=native ./flow.sh <top> <pins> <out dir> <source>..."
