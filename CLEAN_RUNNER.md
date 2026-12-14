# Clean-runner check for the native tools

The native nextpnr-himbaechel must run on a machine without the build dependencies (apt packages,
Homebrew, MSYS2). `.github/workflows/build.yml` proves it: the `native` job builds and installs
the tool, `bundle-native.sh` makes the installed tree relocatable and uploads it as the
`toolchain-<OS>` artifact, and the `clean` job downloads it on a fresh runner of the same OS and
runs the whole flow (Yosys from YoWASP on PyPI, nextpnr from the tree). The `compare` job then
checks that every bitstream is byte-identical to the container's. Runner images stay pinned
(ubuntu-24.04, macos-15, windows-2025).

## What each clean job does

| OS | Bundled by bundle-native.sh | Clean runner |
|---|---|---|
| Linux | boost_program_options, boost_iostreams, libstdc++, libgcc_s, libz, libbz2, liblzma, libzstd into `lib/`; `patchelf --set-rpath '$ORIGIN/../lib'` (glibc is left to the host) | `libboost*` and `libeigen3*` are purged from the image, `ldd` shows every library resolving inside the tree |
| macOS | boost_program_options, boost_iostreams, boost_container, boost_random, liblzma, libzstd into `lib/`; `install_name_tool` to `@rpath` / `@loader_path`, rpath `@executable_path/../lib`; re-signed ad hoc with `codesign -s -` | `/opt/homebrew` is moved away (so no `brew`, no coreutils), `otool -L` is printed |
| Windows | `libstdc++-6.dll`, `libgcc_s_seh-1.dll`, `libwinpthread-1.dll` next to the .exe (Boost is already static in the MSYS2 build) | `C:\msys64` is renamed away, the exe is first started from plain PowerShell with only the tree and System32 on PATH, then the flow runs under Git Bash (not MSYS2) |

Changes outside the workflow: `steps.sh` falls back to a Python `timeout` when the system has none
(macOS ships no `timeout`; before this the flow needed Homebrew coreutils).

Not a "static link" on Linux and macOS: libraries are bundled and relocated instead. For Windows,
shipping the three runtime DLLs was enough, so nextpnr was not relinked statically.

## Results

Run on the fork, branch `clean-runner`: https://github.com/AssassinK786/forgefpga-flow/actions/runs/49219186199 (all jobs green). The bitstream of every build,
container, native and clean, on Linux, macOS and Windows, has the same SHA-256
(`453a56534f758cee...`).

Intermediate runs: the first runs failed only because a submodule pointer was committed by mistake
(fixed, nextpnr is at the pinned commit); the macOS and Windows clean jobs went green on their
first run.
