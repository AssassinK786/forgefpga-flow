#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Packs a tree bundled by bundle-native.sh, together with the flow itself, into a release archive:
#   <prefix>-<platform>-<YYYYMMDD>.tgz  with  bin/ lib/ share/ BUILD-INFO.json  at its root
#     bin/nextpnr-himbaechel[.exe]   the bundled binary (its libraries in lib/)
#     bin/forgefpga-flow             runs the flow with that binary: forgefpga-flow <top> <pins.pcf> <out> <sources>...
#     share/nextpnr/                 as installed by install-native.sh
#     share/forgefpga-flow/          flow.sh, steps.sh, lib.sh, the Python tools and the device database
# The date is the commit's, so every platform of one build gets the same name.
#   usage: make-archive.sh <bundled tree> <platform> <destination dir>
# ARCHIVE_PREFIX=... changes the name (default: forgefpga-toolchain).

set -euo pipefail
TREE=${1:?usage: $0 <bundled tree> <platform> <destination dir>}
PLATFORM=${2:?usage: $0 <bundled tree> <platform> <destination dir>}
DEST=${3:?usage: $0 <bundled tree> <platform> <destination dir>}
PREFIX=${ARCHIVE_PREFIX:-forgefpga-toolchain}

cd "$(dirname "$0")/../.."
DATE=$(git log -1 --format=%cd --date=format:%Y%m%d)
NAME=$PREFIX-$PLATFORM-$DATE
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
ROOT=$STAGE/root
mkdir -p "$ROOT" "$DEST"

cp -a "$TREE"/. "$ROOT"/
rm -f "$ROOT/source.rev"
mkdir -p "$ROOT/share/forgefpga-flow"
cp -a flow.sh steps.sh lib.sh reference.pcf LICENSE README.md tools synth bitgen "$ROOT/share/forgefpga-flow/"
mkdir -p "$ROOT/share/forgefpga-flow/db"
cp -a db/slg47910 db/LICENSE db/README.md "$ROOT/share/forgefpga-flow/db/"
find "$ROOT/share/forgefpga-flow" -name '__pycache__' -prune -exec rm -rf {} +

cat >"$ROOT/bin/forgefpga-flow" <<'W'
#!/usr/bin/env bash
# Runs the ForgeFPGA flow with the nextpnr-himbaechel next to this script.
#   usage: forgefpga-flow <top> <pins.pcf> <out dir> <source.{v,sv,vhd,vhdl}>...
# Needs Python 3 and Yosys on the PATH.
self=$0
while [[ -L $self ]]; do
	t=$(readlink "$self")
	[[ $t == /* ]] && self=$t || self=$(dirname "$self")/$t
done
here=$(cd "$(dirname "$self")" && pwd)
NEXTPNR_BIN=$here ENGINE=native exec "$here/../share/forgefpga-flow/flow.sh" "$@"
W
chmod +x "$ROOT/bin/forgefpga-flow"

. .github/versions.env
cat >"$ROOT/BUILD-INFO.json" <<J
{
  "name": "$NAME",
  "platform": "$PLATFORM",
  "date": "$DATE",
  "forgefpga_flow": "$(git rev-parse HEAD)",
  "nextpnr": "$(git rev-parse HEAD:nextpnr)",
  "db": "$(git rev-parse HEAD:db)",
  "yosys_tested": "yowasp-yosys==$YOWASP_YOSYS_VERSION"
}
J

tar -C "$ROOT" -czf "$DEST/$NAME.tgz" .
cp "$ROOT/BUILD-INFO.json" "$DEST/$NAME.BUILD-INFO.json"
echo "$DEST/$NAME.tgz"
