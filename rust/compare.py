#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Runs `forgefpga-tools <step>` on the golden inputs and compares with the golden outputs byte for byte
(.json: parsed and compared with sorted keys, so only the content counts, not the key order or spacing).
Usage: compare.py [--bin PATH] [step...]   steps: vhdl-synth hb-emit route-bits emit-sdc pack mcu-image fmax-summary routing-graph
Exit 0 only when every compared step matches. run-timeout has no golden files (it wraps nextpnr): not compared."""
import json, shutil, subprocess, sys, tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
GOLD = HERE / "golden"
CHIPDB = HERE.parent / "db/slg47910/graph.json"
STEPS = ["vhdl-synth", "hb-emit", "route-bits", "emit-sdc", "pack", "mcu-image", "fmax-summary", "routing-graph"]

# step -> (needed golden files, args builder(gold, tmp), outputs (name in tmp, golden name), stdout golden or None)
def spec(step, g, w):
    if step == "vhdl-synth":
        # the golden source list keeps <repo> for the repo path: resolve it for this checkout
        (w/"vhdl_sources.txt").write_text((g/"vhdl_sources.txt").read_text().replace("<repo>", str(HERE.parent)))
        return ["vhdl-synth", "--top", "top", "--out", w/"vhdl_synth.v", "--list", w/"vhdl_sources.txt"], [("vhdl_synth.v", "vhdl_synth.v")], None
    if step == "hb-emit":
        return ["hb-emit", CHIPDB, g/"placement_raw.json", g/"routing_raw.json", w/"placement.json", w/"routing.json"], \
            [("placement.json", "placement.json"), ("routing.json", "routing.json")], None
    if step == "route-bits":
        return ["route-bits", g/"routing.json", "-o", w/"route.bin", "--lut-inputs", w/"lut_inputs.json"], \
            [("route.bin", "route.bin"), ("lut_inputs.json", "lut_inputs.json")], None
    if step == "emit-sdc":
        return ["emit-sdc", g/"placement.json", "-o", w/"placed.sdc", "--lut-inputs", g/"lut_inputs.json"], [("placed.sdc", "placed.sdc")], None
    if step == "pack":
        # as steps.sh calls it: relative names in the working directory (pack's stdout prints them)
        for f in ("placed.sdc", "route.bin"):
            shutil.copy(g/f, w/f)
        return ["pack", "placed.sdc", "-o", "bitstream.bin", "--route-template", "route.bin", "--mcu", "bitstream_mcu.bin"], \
            [("bitstream.bin", "bitstream.bin"), ("bitstream_mcu.bin", "bitstream_mcu.bin")], "pack.log"
    if step == "mcu-image":
        return ["mcu-image", g/"bitstream_mcu.bin", w/"bitstream_spi.bin"], [("bitstream_spi.bin", "bitstream_spi.bin")], None
    if step == "fmax-summary":
        return ["fmax-summary", g/"nextpnr.log"], [], "fmax_summary.txt"

def same(a: Path, b: Path):
    if a.suffix == ".json":
        return json.loads(a.read_text()) == json.loads(b.read_text())  # dict equality ignores key order
    if a.suffix == ".v":  # Verilog keeps source paths; the golden copy has <repo> for the repo path
        return a.read_text() == b.read_text().replace("<repo>", str(HERE.parent))
    return a.read_bytes() == b.read_bytes()

def routing_graph(binp):
    """Not per design: the developer tool on db/slg47910/graph.json against golden_extra/routing_graph/ (stdout, exit
    status; `export` by md5 and size). Reference made by rust/tools/gen_routing_graph_ref.sh from the Python."""
    import hashlib
    ref = HERE / "golden_extra/routing_graph"
    calls = {"summary": ["summary"], "layout": ["layout"], "node_sm": ["node", "0"], "node_sm2": ["node", "12345"],
             "node_pin": ["node", "40960"], "node_unknown": ["node", "999999"], "site_clb": ["site", "0,0L0"],
             "site_mem": ["site", "1,2L1"], "site_iob": ["site", "5,0L6"], "site_bad": ["site", "foo"],
             "site_none": ["site", "99,99L0"], "path_a": ["path", "0", "40960"], "path_b": ["path", "40960", "0"],
             "path_c": ["path", "0", "5000"], "path_same": ["path", "7", "7"], "path_none": ["path", "40960", "999999"]}
    bad = []
    for name, a in calls.items():
        p = subprocess.run([str(binp), "routing-graph"] + a, capture_output=True)
        if p.returncode != int((ref / f"{name}.rc").read_text()) or p.stdout != (ref / f"{name}.out").read_bytes():
            bad.append(name)
    with tempfile.TemporaryDirectory() as w:
        out = Path(w) / "e.json"
        p = subprocess.run([str(binp), "routing-graph", "export", "-o", str(out)], capture_output=True)
        data = out.read_bytes() if out.exists() else b""
        if hashlib.md5(data).hexdigest() != (ref / "export.md5").read_text().strip() or len(data) != int((ref / "export.size").read_text()):
            bad.append("export")
    print(f"routing-graph: {len(calls) + 1} invocations: " + ("OK" if not bad else "DIFF  [" + " ".join(bad) + "]"))
    return bool(bad)

def main():
    args = sys.argv[1:]
    binp = HERE / "target/release/forgefpga-tools"
    if args[:1] == ["--bin"]:
        binp, args = Path(args[1]), args[2:]
    steps = args or STEPS
    status = dict(l.split() for l in (GOLD/"STATUS.txt").read_text().splitlines())
    bad = 0
    for step in steps:
        if step == "routing-graph":
            bad += routing_graph(binp)
            continue
        res = []
        for d in sorted(p for p in GOLD.iterdir() if p.is_dir()):
            if status.get(d.name) != "ok":
                continue
            if step == "vhdl-synth" and not (d/"vhdl_sources.txt").exists():
                continue
            with tempfile.TemporaryDirectory() as w:
                w = Path(w)
                cmd, outs, so = spec(step, d, w)
                p = subprocess.run([str(binp)] + [str(c) for c in cmd], capture_output=True, text=True, cwd=w)
                if p.returncode != 0 and "not yet ported" in p.stderr:
                    res.append((d.name, "not ported")); continue
                ok = p.returncode == 0
                for name, gname in outs:
                    ok = ok and (w/name).exists() and same(w/name, d/gname)
                if so:
                    ok = ok and p.stdout == (d/so).read_text().replace("<repo>", str(HERE.parent))  # golden logs keep <repo> for the repo path
                res.append((d.name, "OK" if ok else "DIFF"))
        kinds = {r for _, r in res}
        print(f"{step}: {len(res)} designs: " + (", ".join(sorted(kinds)) if res else "none") +
              ("" if kinds <= {"OK"} else "  [" + " ".join(n for n, r in res if r != "OK") + "]"))
        bad += any(r != "OK" for _, r in res)
    sys.exit(1 if bad else 0)

main()
