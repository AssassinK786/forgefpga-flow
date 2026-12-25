#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Builds forgefpga-tools, the Rust port of the flow's tools (tools/*.py, see rust/README.md), and installs it as
# bin/forgefpga-tools in build/native (PREFIX=... installs somewhere else). steps.sh then runs it instead of the
# Python tools (FORGEFPGA_TOOLS=python goes back to them). Needs cargo (rustup.rs); builds offline once the
# crates are in ~/.cargo, the crates are serde, serde_json, clap and regex.
# Run it by hand, or with BUILD_TOOLS=1 ./install-native.sh.

set -euo pipefail
REPO=$(cd "$(dirname "$0")" && pwd)
PREFIX=${PREFIX:-$REPO/build/native}

command -v cargo >/dev/null || {
	echo "install-tools.sh: cargo not found: install Rust (https://rustup.rs), or use the Python tools" >&2
	exit 1
}
cargo build --release --locked --manifest-path "$REPO/rust/Cargo.toml" ${CARGO_JOBS:+-j "$CARGO_JOBS"}
mkdir -p "$PREFIX/bin"
for ext in "" .exe; do
	[[ -f $REPO/rust/target/release/forgefpga-tools$ext ]] &&
		install -m 755 "$REPO/rust/target/release/forgefpga-tools$ext" "$PREFIX/bin/forgefpga-tools$ext"
done
echo "Installed $PREFIX/bin/forgefpga-tools"
