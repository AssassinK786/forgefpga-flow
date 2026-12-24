# forgefpga-flow

An open toolchain for the Renesas ForgeFPGA SLG47910: Yosys, GHDL, nextpnr and
the bitstream tools, from Verilog, SystemVerilog, or VHDL (including mixed
designs) to the SPI bitstream a board loads.

    git clone --recurse-submodules https://github.com/Project-Inkwell/forgefpga-flow
    ./forgefpga-flow/flow.sh <top> <pins.pcf> <out dir> <source.{v,sv,vhd,vhdl}>...

`flow.sh` runs in podman or docker, whichever is installed (podman is used by default;
`ENGINE=docker` selects docker instead). It builds the toolchain's container image the first
time, and again when nextpnr, db or the `Containerfile` change, then writes
`<out dir>/bitstream_spi.bin`.

When updating an existing checkout, run `git submodule update --init --recursive`
and rebuild native installations with `./install-native.sh`. The bitstream tools
require the pinned nextpnr's placement format with hexadecimal LUT truth tables
and a `d_source` wire name for each flip-flop.

# VHDL support

`.vhd` and `.vhdl` files are synthesized through GHDL (`ghdl --synth`, defaulting
to VHDL-2008 via `GHDL_STD=08`; override with `GHDL_STD=93` or extra `GHDL_FLAGS`)
and fed into Yosys, so pure VHDL and mixed VHDL/Verilog projects work out of the
box — including BRAM/LUTRAM inference and `falling_edge(clk)`. Note that GHDL
lowercases unescaped VHDL entity and port names, so use lowercase names in your
PCF for VHDL ports (or VHDL extended identifiers such as `\LED\`).

# Simulation

    ./forgefpga-flow/sim.sh <testbench top> <out dir> <source.{v,sv,vhd,vhdl}>...

runs a testbench and writes its waveform to `<out dir>/<testbench top>.fst`, for a viewer
such as Surfer or GTKWave. Verilog runs in Icarus Verilog, VHDL in GHDL. In a mixed design
GHDL first turns the VHDL into Verilog (as for synthesis), so it needs a Verilog testbench,
and the waveform shows only the ports of the VHDL parts. Like `flow.sh`, it runs in the
container, or with `ENGINE=native` on the host's `iverilog` and `ghdl`.

Every signal is recorded, so a Verilog testbench needs no `$dumpfile` or `$dumpvars`, and
files without a `` `timescale `` use 1 ns. The testbench ends the simulation (`$finish`, in
VHDL `std.env.finish`). `sim/slg_cells.v` and `sim/slg_cells.vhd` model `SLG_PLL` (its
clock from the 50 MHz oscillator; the lock time is not modelled), and the Xilinx-style
cells (`RAM32M`, `SRL16E`, ...) use Yosys's simulation models.

# Usage without container

Without a container, `ENGINE=native` runs the same flow on the host's Yosys and a
nextpnr built once by `./install-native.sh` (needs cmake, ninja, Boost, Eigen3,
Python 3, Yosys 0.70 or newer, and `ghdl` if building VHDL sources):

    ./forgefpga-flow/install-native.sh
    ENGINE=native ./forgefpga-flow/flow.sh <top> <pins.pcf> <out dir> <source.v>...

The image the Shrike loads is `bitstream_spi.bin` (46,408 bytes); `bitstream_mcu.bin`
is an intermediate with check words.

# Windows usage

On Windows, run the same commands in an MSYS2 **UCRT64** shell (`pacman -S git make
mingw-w64-ucrt-x86_64-{gcc,cmake,ninja,boost,eigen3,python}`):

- Build Yosys 0.70+ from source (its `bin` must be on your `PATH`).
  Note: MSYS2 ships Yosys 0.66, which behaves slightly differently than 0.70+. Be aware of that.
- `install-native.sh` builds nextpnr without LTO on Windows, as linking `bbasm` fails with
  MinGW GCC. You can use `USE_IPO=ON` to turn it back on.

# CI

`.github/workflows/ci.yml` runs the regression suite in the container. `.github/workflows/build.yml`
builds the toolchain and runs the blink example three ways: in the container, natively on Linux,
macOS and Windows (MSYS2), and compares each native bitstream with the container's. The bitstreams
are uploaded as artifacts. nextpnr and the database are pinned by this repository's submodule commits
and Yosys by `.github/versions.env`; to bump nextpnr and the database run
`git submodule update --remote nextpnr db` and commit.

# Packaging

`./bundle-native.sh build/native <destination>` copies the native build and the libraries it needs
into a folder that runs on a machine without the build dependencies. CI tests it in a minimal container
on Linux, and on clean macOS and Windows runners for releases or when the workflow is started by hand.
On Linux the C library stays the host's, so the package is built on Ubuntu 22.04 (CI's `ubuntu-22.04`
runner) and needs glibc 2.35 or newer: Ubuntu 22.04 and later, Debian 12 and later. CI checks the glibc
symbols of every binary and library (`.github/scripts/check-glibc.sh`) and runs the package in an
`ubuntu:22.04` container.

## Release archives

A release is made for one release of YosysHQ's oss-cad-suite, and named after its date: the tag is
`YYYY-MM-DD` (say `2026-12-23`) and CI attaches one archive per platform, `BUILD-INFO.json` and
`SHA256SUMS`. The suite's date is not the commit's: every archive was tested with that suite's Yosys, and
`BUILD-INFO.json` (the same form as openXC7's) gives its date as `yosys-release-tag`. Start it by hand
on main (Actions, Build, with `date` and `publish`); without a date the newest suite with all three
platforms is used. `.github/scripts/yosys-pairing.py` picks the suite and is adapted from openXC7's
(GPL-3.0). The archives:

    forgefpga-toolchain-linux-x86-64-<YYYYMMDD>.tgz
    forgefpga-toolchain-darwin-arm64-<YYYYMMDD>.tgz
    forgefpga-toolchain-windows-amd64-<YYYYMMDD>.tgz

Each has `bin/`, `lib/` and `share/` at its root, like openXC7's toolchain archives:
`bin/nextpnr-forgefpga` (its libraries in `lib/`), `bin/forgefpga-flow`, which runs the flow with that
binary (`forgefpga-flow <top> <pins.pcf> <out dir> <sources>...`), `bin/forgefpga-flow.cmd` on Windows
(it finds a bash for the script: next to itself, on the PATH or Git for Windows'), `share/forgefpga-flow/` with the flow scripts, tools and device database, and `BUILD-INFO.json`
with the revisions and `yosys-release-tag`. Before they are attached, every archive is unpacked and
its own `forgefpga-flow` is run, on a clean runner (Linux in a minimal container), and the bitstream must
equal the container build's. `.github/scripts/make-archive.sh` builds them; the name prefix is
`ARCHIVE_PREFIX` in `.github/workflows/build.yml`.

The flow needs Yosys, and runs its Python tools with the oss-cad-suite's own Python, not a `python3` it
has to find: `bin/tabbypy3` on Linux and macOS, `lib/python3.exe` on Windows, looked for next to
`nextpnr-forgefpga` (the archive unpacked into the suite) and next to `yosys` (the suite's `bin/` on the
PATH). `FORGEFPGA_PYTHON=...` picks another; without a suite, `python3` on the PATH is used.

### The name of the binary

The nextpnr of this flow is `nextpnr-himbaechel` built with the `slg47910` architecture, and it is installed
as `nextpnr-forgefpga` (`install-native.sh`, the Containerfile, the archives): oss-cad-suite has a
`nextpnr-himbaechel` of its own, without `slg47910`, and with both on the PATH the wrong one could run.
The flow calls `nextpnr-forgefpga` only. Before this change the binary kept its upstream name; an old
`build/native` has to be rebuilt with `./install-native.sh`. Its option `--device slg47910` is unchanged.

# How pin-mapping works

[reference.pcf](reference.pcf) lists everything a pin file can set, ready to copy.

The pin file is a PCF, the format of the iCE40 tools (`set_io`, `-nowarn`,
`set_frequency`), with this chip's pins:

    set_io clk     W0           # the 50 MHz on-chip oscillator
    set_io LED     GPIO16       # a GPIO pad (GPIO0-18)
    set_io clk_en  OSC_CTRL_EN  # the oscillator's enable
    set_io x       RBB_0_25     # any pad, by the vendor's name RBB_<row>_<col>

GPIO0-18 support per-pin electrical options on `set_io` (placed before or after
`<port> <pin>`): `-pullup <no|yes|1x|2x>` (default `1x`), `-pullup_resistor <1x|2x>`,
`-drive <1x|2x>` (default `1x`), `-open_drain`, and `-push_pull` (default), as
well as tristate outputs and bidirectional `inout` ports.

`-pullup 1x` turns on one built-in pull-up resistor, `-pullup 2x` a second one in parallel,
so 2x pulls about twice as hard (`yes` is `1x`, `no` turns both off). The resistance depends
on the I/O voltage (VDDIO); typical values, with the range in brackets:

| VDDIO | `-pullup 1x`       | `-pullup 2x`      |
|-------|--------------------|-------------------|
| 1.8 V | 190 kΩ (124–256)   | 95 kΩ (64–127)    |
| 2.5 V | 119 kΩ (79–165)    | 59 kΩ (40–82)     |
| 3.3 V | 87 kΩ (62–115)     | 44 kΩ (32–57)     |

`-drive 2x` likewise adds a second output driver to the pin. These settings are fixed once the
bitstream is loaded; only the output and its enable can change while the design runs.
Source: SLG47910 datasheet, Rev 1.06, section 3.3.2 and Table 8.

The clock inputs are W0 (the oscillator), W1 (the PLL), N0 and N1; `negedge`
flip-flops and `IS_WCLK_INVERTED`/`IS_CLK_INVERTED` RAM/SRL primitives are
supported automatically via the inverted clock domain (`CLK_9_INV`). The PLL can
be driven either by instantiating the `SLG_PLL` blackbox primitive (no manual
`PLL_*` PCF lines required) or via the vendor's `PLL_CTRL_EN`/`PLL_LOCK` pin
names. Both block RAM (4 Kbit `SLG_BRAM` slices) and distributed memory
(`RAM32X1S`, `RAM64X1S`, `RAM128X1S`, `RAM32X1D`, `RAM64X1D`, `RAM32M`,
`SRL16E`, `SRLC32E` on the 40 memory-row sites) are supported; Verilog memories
infer BRAM or LUTRAM automatically, and edge GPIO flip-flops pack into dedicated
IOB registers (opt out per register with `(* IOB = "FALSE" *)`). A port the design
does not have is a warning, so one file can list all of a board's pins.
`set_frequency clk 50` sets a clock's target for the timing check (default:
50 MHz, or `FREQ=...`). An `SLG_PLL` is checked against the datasheet's limits
(FBDIV 16-400, VCO 500-2000 MHz, PFD at least 5 MHz, POSTDIV1 at least POSTDIV2),
and its clock is timed at the frequency it runs at unless a `set_frequency` names it.

# Timing

The vendor's timing comes in two corners: the worst case (`ss0p99v85c_RCworst`: slow
silicon, 0.99 V, 85 °C), which every chip meets, and the typical (`tt1p1v25c_Typical`:
1.1 V, 25 °C), about twice as fast. The flow places and routes for the worst case, times
the same routes at both, and prints each clock's Fmax at the end:

    Fmax clk: 34.6 MHz worst case (FAIL at 50 MHz), 64.8 MHz typical

`SPEED=typical` places and routes for the typical corner instead (`SPEED=worst` is the
default; a corner's name from the database works too). A miss of the target is a warning,
not an error. A block RAM's read is timed at the datasheet's 22.6 ns (45 MHz) at both
corners. A pad's dedicated flip-flop (IOB FF) is timed as a fabric flip-flop is: the vendor's
data states nothing of its own for it. A path between a pin and a flip-flop in the fabric
is not timed, since nothing states when the signal arrives outside the chip. A falling-edge
flip-flop or RAM is timed on its clock's falling edge, so a path between the two edges has
half a period.

For the Vicharak Shrike, see [open-shrike](https://github.com/Project-Inkwell/open-shrike).

# Tests

Run `./tests/run.sh` (or `ENGINE=native ./tests/run.sh`) to build and verify the
regression suite covering GPIO electrical options, row-0/row-31 tristate/`inout`,
BRAM inference, distributed LUTRAM (`RAM32X1S`..`RAM64X1D`, `RAM32M`), shift
registers (`SRL16E`/`SRLC32E`), `negedge` clocks (`CLK_9_INV`), `SLG_PLL`
blackbox and manual PLL clocking, dedicated IOB flip-flops, MUXF7/F8 +
latches + fabric clock loopback, and pure/mixed VHDL via GHDL.

# License

forgefpga-flow is free software under the GNU General Public License, version 3
or (at your option) any later version: see [LICENSE](LICENSE). Its submodules have
their own: nextpnr is under the ISC license, the device database (forgefpga-db)
under CC0.

# Disclaimer

This project is not affiliated with, endorsed by, or sponsored by Renesas
Electronics. Renesas and ForgeFPGA are trademarks of their respective owners,
used here only to describe the hardware this flow targets.
