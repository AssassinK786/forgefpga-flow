#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later

"""Synthesize VHDL sources to Verilog via GHDL for Yosys."""

import argparse
import os
import re
import shlex
import shutil
import subprocess
import sys
from pathlib import Path


def run_ghdl(args, capture=False):
    cmd = ["ghdl", *args]
    res = subprocess.run(cmd, capture_output=capture, text=True)
    if res.returncode != 0:
        if capture:
            if res.stdout:
                sys.stderr.write(res.stdout)
            if res.stderr:
                sys.stderr.write(res.stderr)
        sys.exit(res.returncode)
    return res.stdout if capture else ""


def split_verilog_modules(verilog_text):
    """Yield (module_name, module_text) for each module block in GHDL Verilog output."""
    chunks = []
    cur = []
    mod_name = None
    for line in verilog_text.splitlines(keepends=True):
        m = re.match(r"^\s*module\s+(\\?\S+)", line)
        if m and mod_name is None:
            mod_name = m.group(1).rstrip("(")
        cur.append(line)
        if re.match(r"^\s*endmodule\b", line):
            chunks.append((mod_name, "".join(cur)))
            cur = []
            mod_name = None
    if cur and any(l.strip() for l in cur):
        chunks.append((mod_name, "".join(cur)))
    return chunks


def main():
    ap = argparse.ArgumentParser(description="Convert VHDL sources to Verilog via GHDL")
    ap.add_argument("--top", required=True, help="Top module/entity name")
    ap.add_argument("--out", required=True, help="Output Verilog file")
    ap.add_argument("--list", dest="src_list", required=True, help="File listing VHDL source paths")
    args = ap.parse_args()

    sources = [l.strip() for l in Path(args.src_list).read_text().splitlines() if l.strip()]
    if not sources:
        sys.exit(0)

    std = os.environ.get("GHDL_STD", "08")
    extra_flags = shlex.split(os.environ.get("GHDL_FLAGS", ""))

    workdir = Path("ghdl_work")
    if workdir.exists():
        shutil.rmtree(workdir)
    workdir.mkdir()

    common = [f"--std={std}", "-fsynopsys", f"--workdir={workdir}", *extra_flags]
    run_ghdl(["-a", *common, *sources])

    dir_out = run_ghdl(["--dir", f"--std={std}", f"--workdir={workdir}"], capture=True)
    entities = []
    arch_entities = set()
    for line in dir_out.splitlines():
        m = re.match(r"^entity\s+(\S+)", line.strip())
        if m:
            entities.append(m.group(1))
        m = re.match(r"^architecture\s+\S+\s+of\s+(\S+)", line.strip())
        if m:
            arch_entities.add(m.group(1))

    top_lower = args.top.lower()
    if top_lower in entities:
        # Top is a VHDL entity (pure VHDL, or VHDL top with Verilog submodules/blackboxes).
        out_v = run_ghdl(["--synth", *common, "--out=verilog", top_lower], capture=True)
        if args.top != top_lower:
            out_v = re.sub(
                rf"^(\s*module\s+){re.escape(top_lower)}(\b)",
                rf"\g<1>{args.top}\g<2>",
                out_v,
                count=1,
                flags=re.MULTILINE,
            )
        Path(args.out).write_text(out_v)
    else:
        # Mixed design: Verilog/SV top instantiating one or more VHDL sub-entities.
        targets = [e for e in entities if e in arch_entities]
        if not targets:
            sys.stderr.write("vhdl_synth: no synthesizable VHDL entities found\n")
            sys.exit(1)
        seen = set()
        pieces = []
        for ent in targets:
            out_v = run_ghdl(["--synth", *common, "--out=verilog", ent], capture=True)
            for name, block in split_verilog_modules(out_v):
                if name is None or name not in seen:
                    if name is not None:
                        seen.add(name)
                    pieces.append(block)
        Path(args.out).write_text("\n".join(pieces))


if __name__ == "__main__":
    main()
