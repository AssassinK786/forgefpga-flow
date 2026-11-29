# forgefpga-flow

An open toolchain for the Renesas ForgeFPGA SLG47910: Yosys, nextpnr and the
bitstream tools, from Verilog to the SPI bitstream a board loads.

    git clone --recurse-submodules https://github.com/Project-Inkwell/forgefpga-flow
    ./forgefpga-flow/flow.sh <top> <pins> <out dir> <source.v>...

`flow.sh` builds the toolchain's container image the first time (podman, or
`ENGINE=docker`), then writes `<out dir>/bitstream_spi.bin`.

A pin file puts each port on a pin:

    set_clk clk     W0          # the 50 MHz on-chip oscillator
    set_io  LED     GPIO16      # a GPIO pad
    set_io  clk_en  0 25        # any pad, by its coordinates (the oscillator's enable)

For the Vicharak Shrike, see [open-shrike](https://github.com/Project-Inkwell/open-shrike).

This project is not affiliated with, endorsed by, or sponsored by Renesas
Electronics. Renesas and ForgeFPGA are trademarks of their respective owners,
used here only to describe the hardware this flow targets.
