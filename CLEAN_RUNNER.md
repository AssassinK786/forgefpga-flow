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

## glibc floor (Linux)

Bundling cannot carry glibc, so the `glibc` job runs the bundled tree from the `native` job in
minimal Docker images of other releases (Python and Yosys from PyPI added, no Boost or Eigen), and
compares the bitstream with the container's. The verdict on the loader comes first (`ldd`,
`nextpnr-himbaechel --version`), before anything is installed. The tree built on ubuntu-24.04 needs
at most `GLIBC_2.38`, `GLIBCXX_3.4.33`, `CXXABI_1.3.15`:

- `nextpnr-himbaechel` itself: `__isoc23_strtol` and `__isoc23_sscanf` (`GLIBC_2.38`, the C23
  variants of strtol/sscanf that glibc 2.38 headers select);
- bundled `libstdc++.so.6`: `GLIBC_2.38` (`__isoc23_strtoul`) and `GLIBC_2.36` (`arc4random`);
- bundled `libgcc_s.so.1`: `GLIBC_2.35` (`_dl_find_object`); `libzstd`, `liblzma`: 2.34;
  `libboost_iostreams`: 2.33.

| Image | glibc | Result | First missing symbol |
|---|---|---|---|
| ubuntu:24.04 | 2.39 | pass, bitstream identical | - |
| debian:13 | 2.41 | pass, bitstream identical | - |
| ubuntu:22.04 | 2.35 | fail at load | `GLIBC_2.38` (nextpnr, libstdc++), `GLIBC_2.36` (libstdc++) |
| debian:12 | 2.36 | fail at load | `GLIBC_2.38` (nextpnr, libstdc++) |
| ubuntu:20.04 | 2.31 | fail at load | `GLIBC_2.32` (nextpnr, libstdc++, liblzma), `GLIBC_2.33` (libboost_iostreams) |
| debian:11 | 2.31 | fail at load | same as ubuntu:20.04 |

So the floor of a tree built on ubuntu-24.04 is glibc 2.38: Ubuntu 24.04, Debian 13. The older images
are probes (`continue-on-error`), kept so the table stays reproducible. Even a binary built without
the `__isoc23_*` references would still be tied to 2.38 by the bundled libstdc++ from 24.04; a lower
floor means building on an older base (for example ubuntu-22.04 gives 2.35, and bundling its
libstdc++), which was not attempted. The Yosys side was not part of the question: where the loader
check passes, Yosys comes from PyPI (YoWASP, WebAssembly).

Run: https://github.com/AssassinK786/forgefpga-flow/actions/runs/49277233929 (Linux and Windows
only; see the macOS note).

## macOS job cancelled on PR #5

Upstream run 49245079085: `native (macos-15)` shows `cancelled` after exactly 15m0s, with no steps
and no runner assigned (`runner_name` empty, `steps: []`), while the other jobs of the run took
1 to 2 minutes. The workflow has no `timeout-minutes`, and nothing in the branch changes how long
the job takes (the same job on upstream `main` ran 1m5s with a cold cache). It is a job that never
got a macOS runner and was cancelled by GitHub after waiting 15 minutes, not a build that ran too
long. The same thing happened on the fork the same afternoon (run 49272876760, macOS job queued for
15 minutes then cancelled), while the macOS job of the fork's earlier run 49219186199 passed.
No change to the workflow is needed: the job passes when a runner is available, and a re-run does it.
