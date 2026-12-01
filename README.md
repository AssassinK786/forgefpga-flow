# forgefpga-flow

An open toolchain for the Renesas ForgeFPGA SLG47910: Yosys, nextpnr and the
bitstream tools, from Verilog to the SPI bitstream a board loads.

    git clone --recurse-submodules https://github.com/Project-Inkwell/forgefpga-flow
    ./forgefpga-flow/flow.sh <top> <pins> <out dir> <source.v>...

`flow.sh` builds the toolchain's container image the first time (podman, or
`ENGINE=docker`), then writes `<out dir>/bitstream_spi.bin`.

Without a container, `ENGINE=native` runs the same flow on the host's Yosys and a
nextpnr built once by `./install-native.sh` (needs cmake, ninja, Boost, Eigen3,
Python 3 and Yosys):

    ./forgefpga-flow/install-native.sh
    ENGINE=native ./forgefpga-flow/flow.sh <top> <pins> <out dir> <source.v>...

The image the Shrike loads is `bitstream_spi.bin` (46,408 bytes); `bitstream_mcu.bin`
is an intermediate with check words.

On Windows, run the same commands in an MSYS2 **UCRT64** shell (`pacman -S git make
mingw-w64-ucrt-x86_64-{gcc,cmake,ninja,boost,eigen3,python}`):

- Yosys must be 0.70 or newer: MSYS2's packaged Yosys 0.66 maps designs differently
  (blink: 46 LUTs instead of 64), which gives a different, untested image. With Yosys 0.70 the
  Windows build reproduces the Linux `bitstream_spi.bin` byte for byte. MSYS2 packages only 0.66
  so far, so build 0.70 from source with CMake (put its `bin` first on PATH).
- `install-native.sh` turns CMake IPO (LTO) off there: with it, linking `bbasm` fails with
  every MinGW GCC tried (11.4 to 17). Set `USE_IPO=ON` to override.
- Paths may contain spaces; in native mode on Windows the paths inside the Yosys script are
  given as `C:/...` (`cygpath -m`), as a native Yosys does not read MSYS paths there.
- In a fork, the relative submodule URLs point at the fork: set them before cloning the
  submodules, e.g. `git config submodule.nextpnr.url https://github.com/Project-Inkwell/nextpnr.git`
  (and `submodule.db.url` for `forgefpga-db.git`).

A pin file puts each port on a pin:

    set_clk clk     W0          # the 50 MHz on-chip oscillator
    set_io  LED     GPIO16      # a GPIO pad
    set_io  clk_en  0 25        # any pad, by its coordinates (the oscillator's enable)

For the Vicharak Shrike, see [open-shrike](https://github.com/Project-Inkwell/open-shrike).

This project is not affiliated with, endorsed by, or sponsored by Renesas
Electronics. Renesas and ForgeFPGA are trademarks of their respective owners,
used here only to describe the hardware this flow targets.
