#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Makes the installed tree from install-native.sh (build/native) relocatable: copies the shared
# libraries nextpnr-forgefpga (nextpnr-himbaechel for the slg47910, renamed) needs, other than the operating system's own, into <tree>/lib and
# points the binary at them, so the tree runs on a machine without the build dependencies
# (Homebrew, MSYS2, apt packages).
#   usage: ./bundle-native.sh <installed tree> [<destination>]
# With a destination, the tree is copied there first and the original is left alone; the
# destination must not exist yet.

set -euo pipefail
SRC=${1:?usage: $0 <installed tree> [<destination>]}
if [[ -n ${2:-} ]]; then
	if [[ -e $2 || -L $2 ]]; then
		echo "bundle-native.sh: $2 already exists" >&2
		exit 1
	fi
	mkdir -p "$(dirname "$2")"
	cp -a "$SRC" "$2"
	TREE=$2
else
	TREE=$SRC
fi
TREE=$(cd "$TREE" && pwd)
BIN=$TREE/bin/nextpnr-forgefpga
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
	if grep -q 'not found' "$TREE/ldd.txt"; then
		echo "bundle-native.sh: some libraries are missing from the tree" >&2
		exit 1
	fi
	;;
darwin*)
	# Every dylib outside /usr/lib and /System (Homebrew's boost, zstd, ...), and what they need in turn,
	# is copied to lib/. The binary finds them through @executable_path/../lib, the libraries through
	# @loader_path.
	non_system() { otool -L "$1" | awk 'NR>1{print $1}' | grep -vE '^(/usr/lib/|/System/|@)' || true; }
	queue=("$BIN")
	while [[ ${#queue[@]} -gt 0 ]]; do
		f=${queue[0]}
		queue=("${queue[@]:1}")
		for dep in $(non_system "$f"); do
			name=$(basename "$dep")
			if [[ ! -e $TREE/lib/$name ]]; then
				cp -L "$dep" "$TREE/lib/$name"
				chmod u+w "$TREE/lib/$name"
				install_name_tool -id "@rpath/$name" "$TREE/lib/$name"
				install_name_tool -add_rpath @loader_path "$TREE/lib/$name"
				queue+=("$TREE/lib/$name")
			fi
			install_name_tool -change "$dep" "@rpath/$name" "$f"
		done
	done
	install_name_tool -add_rpath @executable_path/../lib "$BIN"
	# Editing invalidates the signature, and arm64 binaries must be signed: ad hoc.
	for f in "$TREE"/lib/*.dylib "$BIN"; do codesign --force -s - "$f"; done
	otool -L "$BIN" "$TREE"/lib/*.dylib | tee "$TREE/otool.txt"
	if grep -qE '^[[:space:]]+/(opt|usr/local)/' "$TREE/otool.txt"; then
		echo "bundle-native.sh: some libraries still point outside the tree" >&2
		exit 1
	fi
	;;
msys* | cygwin*)
	# The DLLs of the MSYS2 toolchain (libstdc++, libgcc, winpthread, boost, zlib, ...) go next to the
	# executable, where Windows looks first. Windows' own DLLs (C:\\Windows) are left to the host.
	ldd "$BIN" | awk '/=> \//{print $1, $3}' | while read -r name path; do
		case ${path,,} in /c/windows/* | /windows/*) continue ;; esac
		# Already in the tree (copied next to the .exe before bundling, so ldd resolves it there): keep it.
		[[ -e $TREE/bin/$name ]] && continue
		cp -L "$path" "$TREE/bin/$name"
	done
	# Carry in what the copied DLLs need, until nothing new turns up.
	for _ in 1 2 3; do
		for dll in "$TREE"/bin/*.dll; do
			ldd "$dll" | awk '/=> \//{print $1, $3}' | while read -r name path; do
				case ${path,,} in /c/windows/* | /windows/*) continue ;; esac
				[[ -e $TREE/bin/$name ]] || cp -L "$path" "$TREE/bin/$name"
			done
		done
	done
	ls "$TREE/bin" | tee "$TREE/dlls.txt"
	;;
*)
	echo "bundle-native.sh: $OSTYPE is not supported yet" >&2
	exit 1
	;;
esac
echo "Bundled into $TREE"
