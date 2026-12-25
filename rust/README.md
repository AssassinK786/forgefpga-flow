# forgefpga-tools (Rust port of tools/*.py)

Status: **R10** (all subcommands ported, flow switched, see "R9/R10" below). Ported: `run-timeout`, `mcu-image`, `fmax-summary`, `routing-graph` (dev tool: summary/export/node/site/path/layout), and the
bitgen core as a library (`src/bitgen/`: coords, database, delay_model, slice_output, bitstream, sm_routing, rgraph).
Plan: `~/ext/forgefpga-rust-plan/PLAN.md`.

## Build / test
    cd rust && cargo build --release      # target/release/forgefpga-tools
    cargo test                            # 28 tests (reference dumps from the Python in golden_extra/, golden designs)

Subcommands (same arguments as the Python tools in steps.sh): `vhdl-synth --top T --out F --list L`,
`run-timeout SECONDS CMD...`, `hb-emit CHIPDB PLACE_RAW ROUTE_RAW PLACE_OUT ROUTE_OUT`,
`route-bits ROUTING -o BIN --lut-inputs JSON`, `emit-sdc PLACEMENT -o SDC --lut-inputs JSON`,
`pack SDC -o BIN [--route-template BIN] [--mcu BIN] [--template] [--db] [--verify] [--axi-log] [-v]`,
`mcu-image IN OUT`, `fmax-summary NEXTPNR.LOG` (the heredoc at the end of steps.sh).

## Golden outputs
`golden/<design>/` holds one run of the Python flow per `tests/*` design (`STATUS.txt`: ok/FAIL per design):
placement_raw.json, routing_raw.json (inputs of hb_emit), placement.json, routing.json, route.bin,
lut_inputs.json, placed.sdc, bitstream.bin, bitstream_mcu.bin, bitstream_spi.bin, pack.log (pack's stdout),
fmax_summary.txt, nextpnr.log, vhdl_sources.txt / vhdl_synth.v (VHDL designs), pins.pcf, flow.out.
(The Yosys netlist.json is not kept: 14 MB per design, no Python tool reads it.)

Regenerate (needs yosys >= 0.70, ghdl, the `db` submodule, and a nextpnr-forgefpga built from the commit the
`nextpnr` submodule pins; an older binary writes LUT `init` as a number and hb_emit.py then fails):

    NEXTPNR_BIN=/path/to/folder/with/nextpnr-forgefpga FORGEFPGA_PYTHON=python3 rust/gen_golden.sh [design...]

The flow is deterministic (re-run of blink, srl, vhdl_mixed gave identical files; only the times in
nextpnr.log differ).

## Compare
    rust/compare.py [--bin PATH] [step...]

Runs `forgefpga-tools <step>` on the golden inputs of every ok design and compares the outputs (JSON as
parsed data, so key order does not matter; everything else byte for byte; pack's stdout against pack.log,
fmax-summary's against fmax_summary.txt). Exit 0 only if all match. 
`run-timeout` has no golden files (it wraps nextpnr).

## Extra references (no flow golden files)
`golden_extra/` is made from the Python once, by scripts in `tools/` (run from the repo root):
- `core_ref.json` (`tools/dump_core_ref.py`): coords / formula / delay_model / compute_select / Image values, read by `cargo test`.
- `rgraph_ref.json` (`tools/dump_rgraph_ref.py`): rgraph on the real graph.json (counts, adjacency checksum, samples); the test is skipped if `db/` is missing.
- `routing_graph/` (`tools/gen_routing_graph_ref.sh`): stdout + exit status of 16 `routing_graph.py` invocations, `export` as md5 + size; `compare.py routing-graph` checks them.
- `sm_writer_ref.json` (`tools/gen_sm_writer_ref.py <root>`): every sm_writer function over an argument grid (~20k rows, None kept as null).
- `emit_sdc_ref.json` (`tools/gen_emit_sdc_ref.py <root>`): the emit_sdc helper functions on the 13 golden placements (after land_on_lut_inputs + gx/gy swap) and on synthetic grids; the SDC text of every distributed RAM as length + md5.
- `pack_ref.json` (`tools/gen_pack_ref.py <root>`): FNV-64 hash + count of ~1.8M calls of every pack.py mapping function (bc, interior mux, edge/side mux, rbb clk, we_sel, slice muxes, lut_ipt, direct nvm, clock map, all 2574 row formulas x 32 x); read by `cargo test`.
- `src/bitgen/sm_tables.rs` is generated from `bitgen/sm_routing.py` by `tools/gen_sm_tables.py`.

Known differences to Python: `run-timeout` does not kill the child on SIGINT (Python's KeyboardInterrupt does); `rgraph::load` has no per-path cache;
`Image::from_bytes` returns Err (Python: struct.error) for a size that is not a multiple of 4. `database` looks for `db/` above the crate directory
unless `$FORGEFPGA` is set (R10 decides the final lookup for an installed binary).

## Ported so far (R0-R8)
- `hb-emit` (R4, `src/hb_emit.rs`, `src/ojson.rs`): output is **byte-identical** to the Python for all 13 designs (placement.json indent=1, routing.json compact). `ojson.rs` is a small insertion-ordered JSON value (Python dict order, `json.dump` separators, ensure_ascii) written instead of enabling serde_json's `preserve_order`, which would pull in `indexmap` (not an allowed crate). Python's uncaught exceptions (KeyError, the `ident` AssertionError, ...) end as message on stderr + exit status 1.
- `route-bits` (R5, `src/route_bits.rs`, `src/bitgen/sm_emit.rs`): route.bin, lut_inputs.json, stdout and the stderr "crosses N inverting ..." lines are byte-identical on all 13 designs, also with the compensation lists stripped (the error path: 7 lines + the `sys.exit` text, exit 1). `sys.exit(msg)` is Err("\u{1}msg") = message only, exit 1. Python dict order is kept where it can change the result (`used`, `writes`).
- `bitgen/sm_writer.py` (planned as R6) had to be ported before route-bits (sm_emit imports it): `src/bitgen/sm_writer.rs`, tested against ~20k Python rows.
- `emit-sdc` (R7a+R7b, `src/emit_sdc.rs`, CLI in `main.rs::emit_sdc_main`): placed.sdc byte-identical on 13/13. `UnsupportedBackendFeature` ends as `ERROR: msg` on stderr, exit 2; any other Python exception as its message, exit 1. As in Python the SDC file is written (partial) before the error is reported. `rust/tools/check_emit_sdc_cli.py` runs Python and Rust on the 13 designs plus ~250 mutated placements (every UnsupportedBackendFeature message that can be reached from a placement edit) and compares stdout, exit status, stderr (exit 2) and the SDC bytes: all equal.
- `pack` (R8a+R8b): `src/pack_model.rs` (SDC parser, mapping DB / row formulas, every bit-placement function, `pack_bitstream`) and `src/pack.rs` (CLI, report, `--verify`, `--axi-log`, AXI permutation, check words, MCU image). bitstream.bin, bitstream_mcu.bin and stdout (= pack.log) byte-identical on 13/13 (`compare.py pack` runs it with relative file names in a work directory, as steps.sh does). `rust/tools/check_pack_cli.py` compares ~50 option/SDC variants (verify match and mismatch, short reference, -v with unmapped signals, route claims, bad header bit, missing db/template, empty SDC) with the Python: stdout, exit status and every written file equal.
- `rust/chain.sh`: hb-emit, route-bits, emit-sdc, pack, mcu-image run in Rust only from placement_raw.json/routing_raw.json; every intermediate and final file equals the golden one on 13/13.
Known differences (pack): digit runs in SDC names are parsed as i64 (saturating), Python ints are unbounded; a JSON error in a `*_mappings.json` prints Rust's parse message in the `Warning:` line (Python's JSONDecodeError text); `collect_lut_ipt_values` (result unused in Python) is not ported; Python tracebacks become `message` + exit 1.
Not covered by a test: the `sys.exit` paths of `pool_inputs`/`followed_enables` in route_bits (no golden design reaches them), Python `IndexError` cases (panic here, exit 101 instead of 1; unreachable on a valid graph).

## R9: vhdl-synth, R10: the flow uses the binary
- `vhdl-synth` (`src/vhdl_synth.rs`): same CLI and behaviour as `tools/vhdl_synth.py`; `ghdl` stays an external program. `GHDL_STD` (default 08) and `GHDL_FLAGS` (shlex-split) are read as in Python; empty list = exit 0 without output; ghdl failure = ghdl's status (captured output replayed on stderr); no entity = `vhdl_synth: no synthesizable VHDL entities found`, exit 1; top renamed to its original case by a regex on the first `module` line. `compare.py vhdl-synth` equal on vhdl_bram and vhdl_mixed; a CLI cross-check against the Python (top is entity / upper-case entity / mixed / empty list / missing source / missing list / VHDL syntax error / GHDL_STD / GHDL_FLAGS / unwritable output) gives equal stdout, status and output file. Only the text of Python tracebacks (missing list file, bad GHDL_FLAGS quoting, unwritable --out) and of argparse usage errors differs; status is equal.
- Flow switch: `steps.sh` runs every tool through `tool <name>`; `lib.sh: pick_tools` sets `FORGEFPGA_TOOLS`: `python` (tools/*.py with `$FORGEFPGA_PYTHON`), `rust`, or unset/`auto` = rust if `$FORGEFPGA_TOOLS_BIN` (default `build/native/bin/forgefpga-tools[.exe]`) exists and `--version` runs, else python (`rust` without a working binary is an error). The Fmax summary uses `fmax-summary` in rust mode, the heredoc in python mode. `flow.sh` (native) reports which one it uses and needs a Python only for the python mode.
- Build: `./install-tools.sh` (`cargo build --release --locked`, copies to `build/native/bin`, `PREFIX=` / `CARGO_JOBS=` honoured); `BUILD_TOOLS=1 ./install-native.sh` calls it after nextpnr. Not on by default, so CI and users without cargo are unchanged.
- Database: `$FORGEFPGA` (steps.sh exports `$REPO/db`), else the first `db/slg47910` found walking up from the executable, else the crate's parent `db/`.
- Regression (`ENGINE=native NEXTPNR_BIN=... tests/run.sh --keep DIR`): 13/13 PASS with `FORGEFPGA_TOOLS=python` and with `FORGEFPGA_TOOLS=rust`; every bitstream.bin, bitstream_mcu.bin, bitstream_spi.bin, route.bin, placed.sdc, placement.json, routing.json, lut_inputs.json, pack.log identical between the two runs and equal to golden bitstream_spi.bin. Python 49 s, Rust 33 s for the 13 designs.
- Not run: the container engine (ENGINE=docker as CI does; no forgefpga image here). In the container steps.sh finds the host-built binary through the mounted repo and falls back to Python if it does not run there (glibc).
- Windows (MSYS2 UCRT64 job): the binary would need Rust there, e.g. `rustup`/`pacman -S mingw-w64-ucrt-x86_64-rust` in the workflow, `./install-tools.sh` (produces `forgefpga-tools.exe`, which pick_tools looks for) and a CI run to check run-timeout (Windows signal/exit semantics untested) and path handling (`C:/` paths from `host_tool_path`). Until then the job has no binary and auto mode uses the Python.
