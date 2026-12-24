#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Packs a tree bundled by bundle-native.sh, together with the flow itself, into a release archive:
#   <prefix>-<platform>-<YYYYMMDD>.tgz  with  bin/ lib/ share/ BUILD-INFO.json  at its root
#     bin/nextpnr-himbaechel[.exe]   the bundled binary (its libraries in lib/)
#     bin/forgefpga-flow             runs the flow with that binary: forgefpga-flow <top> <pins.pcf> <out> <sources>...
#     bin/forgefpga-flow.cmd         (Windows only) starts it with a bash, for users who have none on the PATH
#     share/nextpnr/                 as installed by install-native.sh
#     share/forgefpga-flow/          flow.sh, steps.sh, lib.sh, the Python tools and the device database
# The date is that of the YosysHQ oss-cad-suite release the archive was tested with, not the commit's:
# SUITE_DATE=YYYY-MM-DD (required), which also names the release, so every platform of one build gets
# the same name. YOSYS_VERSION=... is what `yosys -V` of that suite says (for BUILD-INFO.json).
#   usage: make-archive.sh <bundled tree> <platform> <destination dir>
# ARCHIVE_PREFIX=... changes the name (default: forgefpga-toolchain).

set -euo pipefail
TREE=${1:?usage: $0 <bundled tree> <platform> <destination dir>}
PLATFORM=${2:?usage: $0 <bundled tree> <platform> <destination dir>}
DEST=${3:?usage: $0 <bundled tree> <platform> <destination dir>}
PREFIX=${ARCHIVE_PREFIX:-forgefpga-toolchain}

cd "$(dirname "$0")/../.."
SUITE_DATE=${SUITE_DATE:?SUITE_DATE=YYYY-MM-DD, the YosysHQ oss-cad-suite release the archive was tested with}
[[ $SUITE_DATE =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || {
	echo "SUITE_DATE=$SUITE_DATE is not YYYY-MM-DD" >&2
	exit 1
}
DATE=${SUITE_DATE//-/}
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
# Needs Yosys on the PATH (the oss-cad-suite's, with its own Python, which the flow uses: bin/tabbypy3
# or lib/python3.exe), or next to this script. Without a suite, python3 on the PATH is used.
self=$0
while [[ -L $self ]]; do
	t=$(readlink "$self")
	[[ $t == /* ]] && self=$t || self=$(dirname "$self")/$t
done
here=$(cd "$(dirname "$self")" && pwd)
NEXTPNR_BIN=$here ENGINE=native exec "$here/../share/forgefpga-flow/flow.sh" "$@"
W
chmod +x "$ROOT/bin/forgefpga-flow"

# On Windows, bin/forgefpga-flow is a bash script and a user may have no bash on the PATH: the .cmd looks
# for one (next to itself, on the PATH, then Git for Windows) and runs the script with it.
case $PLATFORM in
windows-*)
	sed 's/$/\r/' >"$ROOT/bin/forgefpga-flow.cmd" <<'C'
@echo off
rem Runs the ForgeFPGA flow: forgefpga-flow <top> <pins.pcf> <out dir> <source.{v,sv,vhd,vhdl}>...
rem The flow is the bash script next to this file; this finds a bash for it.
setlocal
set "HERE=%~dp0"
set "BASH="
if exist "%HERE%bash.exe" set "BASH=%HERE%bash.exe"
if not defined BASH for %%B in (bash.exe) do if not "%%~$PATH:B"=="" set "BASH=%%~$PATH:B"
if not defined BASH if exist "%ProgramFiles%\Git\bin\bash.exe" set "BASH=%ProgramFiles%\Git\bin\bash.exe"
if not defined BASH if exist "%ProgramFiles(x86)%\Git\bin\bash.exe" set "BASH=%ProgramFiles(x86)%\Git\bin\bash.exe"
if not defined BASH (
  echo forgefpga-flow: no bash found: install Git for Windows, or put a bash.exe on the PATH 1>&2
  exit /b 1
)
set "HERE=%HERE:\=/%"
"%BASH%" "%HERE%forgefpga-flow" %*
exit /b %ERRORLEVEL%
C
	;;
esac

REV_FLOW=$(git rev-parse HEAD) REV_NEXTPNR=$(git rev-parse HEAD:nextpnr) REV_DB=$(git rev-parse HEAD:db) \
	python3 .github/scripts/build-info.py archive --date "$SUITE_DATE" --platform "$PLATFORM" \
	--file-name "$NAME.tgz" --yosys-version "${YOSYS_VERSION:-}" -o "$ROOT/BUILD-INFO.json"

tar -C "$ROOT" -czf "$DEST/$NAME.tgz" .
cp "$ROOT/BUILD-INFO.json" "$DEST/$NAME.BUILD-INFO.json"
echo "$DEST/$NAME.tgz"
