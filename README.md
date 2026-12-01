# forgefpga-flow

An open toolchain for the Renesas ForgeFPGA SLG47910: Yosys, nextpnr and the
bitstream tools, from Verilog to the SPI bitstream a board loads.

    git clone --recurse-submodules https://github.com/Project-Inkwell/forgefpga-flow
    ./forgefpga-flow/flow.sh <top> <pins> <out dir> <source.v>...

`flow.sh` runs in podman or docker, whichever is installed (podman if both;
`ENGINE=docker` picks docker). It builds the toolchain's container image the first
time, and again when nextpnr, db or the `Containerfile` change, then writes
`<out dir>/bitstream_spi.bin`.

# Usage without container

Without a container, `ENGINE=native` runs the same flow on the host's Yosys and a
nextpnr built once by `./install-native.sh` (needs cmake, ninja, Boost, Eigen3,
Python 3 and Yosys 0.70 or newer):

    ./forgefpga-flow/install-native.sh
    ENGINE=native ./forgefpga-flow/flow.sh <top> <pins> <out dir> <source.v>...

The image the Shrike loads is `bitstream_spi.bin` (46,408 bytes); `bitstream_mcu.bin`
is an intermediate with check words.

# Windows usage

On Windows, run the same commands in an MSYS2 **UCRT64** shell (`pacman -S git make
mingw-w64-ucrt-x86_64-{gcc,cmake,ninja,boost,eigen3,python}`):

- Build Yosys 0.70+ from source (its `bin` must be on your `PATH`).
  Note: MSYS2 ships Yosys 0.66, which behaves slightly differently than 0.70+. Be aware of that.
- `install-native.sh` builds nextpnr without LTO on Windows, as linking `bbasm` fails with
  MinGW GCC. You can use `USE_IPO=ON` to turn it back on.

# How pin-mapping works

A pin file puts each port on a pin:

    set_clk clk     W0          # the 50 MHz on-chip oscillator
    set_io  LED     GPIO16      # a GPIO pad
    set_io  clk_en  0 25        # any pad, by its coordinates (the oscillator's enable)

For the Vicharak Shrike, see [open-shrike](https://github.com/Project-Inkwell/open-shrike).

# Disclaimer

This project is not affiliated with, endorsed by, or sponsored by Renesas
Electronics. Renesas and ForgeFPGA are trademarks of their respective owners,
used here only to describe the hardware this flow targets.
