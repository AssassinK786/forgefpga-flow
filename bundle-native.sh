#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Makes the installed tree from install-native.sh (build/native) relocatable: copies the shared
# libraries nextpnr-himbaechel needs, other than the operating system's own, into <tree>/lib and
# points the binary at them, so the tree runs on a machine without the build dependencies
# (Homebrew, MSYS2, apt packages).
#   usage: ./bundle-native.sh <installed tree> [<destination>]
# With a destination, the tree is copied there first and the original is left alone.

set -euo pipefail
SRC=${1:?usage: $0 <installed tree> [<destination>]}
if [[ -n ${2:-} ]]; then
	rm -rf "$2"
	mkdir -p "$(dirname "$2")"
	cp -a "$SRC" "$2"
	TREE=$2
else
	TREE=$SRC
fi
TREE=$(cd "$TREE" && pwd)
BIN=$TREE/bin/nextpnr-himbaechel
[[ $OSTYPE == msys* || $OSTYPE == cygwin* ]] && BIN+=.exe
mkdir -p "$TREE/lib"

case $OSTYPE in
linux*)
	# Libraries that come with glibc or the kernel are left to the host.
	skip='^(linux-vdso|ld-linux.*|libc|libm|libpthread|libdl|librt|libutil|libresolv)\.so'
	ldd "$BIN" | awk '/=> \//{print $1, $3}' | while read -r name path; do
		[[ $name =~ $skip ]] && continue
		cp -L "$path" "$TREE/lib/$name"
	done
	# The bundled libraries may need each other, so they get the same rpath.
	for f in "$TREE"/lib/*.so*; do
		[[ -e $f ]] && patchelf --set-rpath '$ORIGIN' "$f"
	done
	patchelf --set-rpath '$ORIGIN/../lib' "$BIN"
	# Anything left that is not a glibc library and not found in the tree is a bug.
	ldd "$BIN" | tee "$TREE/ldd.txt"
	! grep -E 'not found' "$TREE/ldd.txt"
	;;
*)
	echo "bundle-native.sh: $OSTYPE is not supported yet" >&2
	exit 1
	;;
esac
echo "Bundled into $TREE"
