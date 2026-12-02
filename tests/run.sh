#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Regression test suite for forgefpga-flow.
# Usage: ./tests/run.sh [--keep <dir>] [test_name...]

set -euo pipefail

REPO=$(cd "$(dirname "$0")/.." && pwd)
KEEP=""
if [[ "${1:-}" == "--keep" ]]; then
    KEEP="$2"
    shift 2
fi

if [[ -n "$KEEP" ]]; then
    OUT="$KEEP"
    mkdir -p "$OUT"
else
    OUT=$(mktemp -d)
    trap 'rm -rf "$OUT"' EXIT
fi

TESTS=("$@")
if [[ ${#TESTS[@]} -eq 0 ]]; then
    TESTS=(blink io_tristate bram distram muxf_latch pll srl negedge_clk slg_pll iob_ff ram32m vhdl_bram vhdl_mixed)
fi

pass=0
fail=0

for t in "${TESTS[@]}"; do
    echo "=== test: $t ==="
    tdir="$OUT/$t"
    srcs=()
    for f in "$REPO/tests/$t.v" "$REPO/tests/$t.vhd" "$REPO/tests/${t}"_*.v "$REPO/tests/${t}"_*.vhd; do
        [[ -f "$f" ]] && srcs+=("$f")
    done
    if ! "$REPO/flow.sh" top "$REPO/tests/$t.pcf" "$tdir" "${srcs[@]}"; then
        echo "FAIL [$t]: flow.sh exited non-zero"
        fail=$((fail + 1))
        continue
    fi

    if python3 - "$REPO" "$t" "$tdir" <<'PYEOF'
import json, os, re, sys

repo, name, tdir = sys.argv[1:4]
sys.path.insert(0, os.path.join(repo, "tools"))
import pack

spi = os.path.join(tdir, "bitstream_spi.bin")
assert os.path.getsize(spi) == 46408, f"bitstream_spi.bin size {os.path.getsize(spi)} != 46408"

pack_log = open(os.path.join(tdir, "pack.log")).read()
assert re.search(r"Unmapped:\s+0\b", pack_log), f"Unmapped signals in pack.log:\n{pack_log}"
assert "(100.0%)" in pack_log, f"Coverage not 100.0% in pack.log:\n{pack_log}"

sdc = pack.parse_sdc(os.path.join(tdir, "placed.sdc"))
pl = json.load(open(os.path.join(tdir, "placement.json")))
ylog = open(os.path.join(tdir, "yosys.log")).read()
nlog = open(os.path.join(tdir, "nextpnr.log")).read()

if name == "io_tristate":
    hdr = pack.mcu_header(sdc)
    expected = {0: 0x2, 1: 0x7, 2: 0x2, 3: 0x4, 6: 0x2, 8: 0xA, 9: 0x2, 13: 0x6, 14: 0x4, 15: 0x2,
                16: 0xA, 17: 0x0, 18: 0x3}
    for g, exp in expected.items():
        # The datasheet's register order: GPIO18, GPIO17, GPIO16 come last, in that order.
        slot = {16: 18, 18: 16}.get(g, g)
        b = hdr[4 + slot // 2]
        got = (b & 0xF) if (slot % 2 == 0) else ((b >> 4) & 0xF)
        assert got == exp, f"GPIO{g} nibble 0x{got:X} != expected 0x{exp:X}"
    # Verify row-0 inout pads and row-31 tristate output all have driven oe_net
    oe_pads = {(iob["gx"], iob["gy"]) for iob in pl["iobs"] if iob.get("oe_net")}
    for coord in ((6, 0), (7, 0), (9, 0), (23, 0), (8, 31)):
        assert coord in oe_pads, f"Expected driven OE on pad {coord}, got {sorted(oe_pads)}"

elif name == "bram":
    assert "mapping memory top.mem via $__SLG47910_BRAM_" in ylog, "Yosys did not infer SLG_BRAM"
    assert "is BRAM slice 0" in nlog, "nextpnr did not allocate BRAM slice 0"
    assert sdc.get("HEADER_320") == 0, "Expected BRAM N block enable HEADER_320=0"

elif name == "distram":
    assert "mapping memory top.mem via $__SLG47910_RAM64X1D_" in ylog, "Yosys did not infer RAM64X1D"
    assert len(pl["rams"]) == 13, f"Expected 13 distributed RAMs (5 explicit + 8 inferred), got {len(pl['rams'])}"
    types = {r["ram_type"] for r in pl["rams"]}
    assert types == {"RAM32X1S", "RAM64X1S", "RAM128X1S", "RAM32X1D", "RAM64X1D"}, f"Missing RAM types: {types}"
    for r in pl["rams"]:
        rx, ry = 3 * r["sy"] + 1, 2 * r["sx"] + 2
        for ch in "ABCD":
            assert sdc.get(f"RBB_{rx}_{ry}/{ch}6_TIE") == 0, f"Missing {ch}6_TIE=0 on RBB_{rx}_{ry}"

elif name == "muxf_latch":
    assert len(pl["muxfs"]) >= 3, f"Expected >=3 MUXF7/8 cells, got {len(pl['muxfs'])}"
    tokens = {c["token"] for c in pl["clocks"]}
    assert {"W0", "E0"} <= tokens, f"Expected W0 and E0 clocks, got {tokens}"

elif name == "pll":
    tokens = {c["token"] for c in pl["clocks"]}
    assert "W1" in tokens, f"Expected W1 PLL clock, got {tokens}"

elif name == "srl":
    types = {r["ram_type"] for r in pl["rams"]}
    assert types == {"SRL16E", "SRLC32E"}, f"Expected SRL16E & SRLC32E, got {types}"
    # Verify bit-reversed 16-bit INIT slice packing on SRL16E (0xA53C -> rev16 = 0x3CA5 in BC[63:32])
    for r in pl["rams"]:
        rx, ry = 3 * r["sy"] + 1, 2 * r["sx"] + 2
        if r["ram_type"] == "SRL16E":
            bc_hi = sum(sdc.get(f"RBB_{rx}_{ry}/BC[{32 + i}]", 0) << i for i in range(16))
            assert bc_hi == 0x3CA5, f"Expected rev16(0xA53C)=0x3CA5 in SRL16E BC[47:32], got 0x{bc_hi:04X}"

elif name == "negedge_clk":
    assert sdc.get("CLK_9_INV") == 1, f"Expected CLK_9_INV=1, got {sdc.get('CLK_9_INV')}"
    inv_clks = [c for c in pl["clocks"] if c.get("inverted")]
    assert len(inv_clks) == 1 and inv_clks[0]["domain"] == 1, f"Expected inverted domain-1 clock, got {pl['clocks']}"
    assert any(r.get("clk_domain") == 1 for r in pl["rams"]), "Expected IS_WCLK_INVERTED RAM on domain 1"

elif name == "slg_pll":
    tokens = {c["token"] for c in pl["clocks"]}
    assert {"W0", "W1"} <= tokens, f"Expected both W0 and W1 clocks, got {tokens}"
    assert "SLG_PLL" in nlog or "PLL" in nlog

elif name == "iob_ff":
    out_ffs = [i for i in pl["iobs"] if i.get("out_ff")]
    in_ffs = [i for i in pl["iobs"] if i.get("in_ff")]
    assert len(out_ffs) == 1, f"Expected 1 packed output IOB FF (out_fab opted out), got {len(out_ffs)}"
    assert len(in_ffs) == 1, f"Expected 1 packed input IOB FF, got {len(in_ffs)}"

elif name == "ram32m":
    bp = [r for r in pl["rams"] if r["ram_type"] == "RAM32M_BP"]
    assert len(bp) == 2, f"Expected 2 RAM32M_BP bitplanes, got {len(bp)}"
    assert len(pl["rams"]) == 10, f"Expected 10 total RAM sites (2 RAM32M_BP + 8 RAM32X1S), got {len(pl['rams'])}"

elif name == "vhdl_bram":
    assert "mapping memory top.mem via $__SLG47910_BRAM_" in ylog, "Yosys did not infer SLG_BRAM from VHDL"
    assert sdc.get("HEADER_320") == 0, "Expected BRAM N block enable HEADER_320=0"
    assert sdc.get("CLK_9_INV") == 1, f"Expected CLK_9_INV=1 for VHDL falling_edge, got {sdc.get('CLK_9_INV')}"

elif name == "vhdl_mixed":
    assert len(pl["ffs"]) >= 8, f"Expected >=8 FFs from VHDL counter submodule, got {len(pl['ffs'])}"
PYEOF
    then
        echo "PASS [$t]"
        pass=$((pass + 1))
    else
        echo "FAIL [$t]: post-build checks failed"
        fail=$((fail + 1))
    fi
done

echo ""
echo "Summary: $pass passed, $fail failed"
[[ $fail -eq 0 ]]
