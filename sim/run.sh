#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later

# Runs a simulation in the current folder; sim.sh invokes it there, with sim_verilog.txt and
# sim_vhdl.txt listing the sources. Writes <top>.fst.
# Usage:
#   run.sh <testbench top>

set -euo pipefail

SIM=$(cd "$(dirname "$0")" && pwd)
REPO=$(dirname "$SIM")
TOP=$1
WAVE=$TOP.fst
STD=${GHDL_STD:-08}
read -ra EXTRA <<<"${GHDL_FLAGS:-}"

mapfile -t VERILOG <sim_verilog.txt
mapfile -t VHDL <sim_vhdl.txt
rm -f "$WAVE"

if [[ ${#VERILOG[@]} -eq 0 ]]; then
	# VHDL only: GHDL, with the model of the chip's PLL (sim/slg_cells.vhd).
	rm -rf sim_work
	mkdir sim_work
	common=(--std="$STD" -fsynopsys --workdir=sim_work "${EXTRA[@]}")
	# Import, then make: GHDL finds the order the files have to be analysed in.
	ghdl -i "${common[@]}" "$SIM/slg_cells.vhd" "${VHDL[@]}"
	ghdl -m "${common[@]}" "$TOP"
	ghdl --elab-run "${common[@]}" "$TOP" --fst="$WAVE"
	exit 0
fi

# Verilog, or mixed: the VHDL becomes Verilog through GHDL (as for synthesis), which needs the
# testbench in Verilog.
if [[ ${#VHDL[@]} -gt 0 ]]; then
	if grep -qiE "^[[:space:]]*entity[[:space:]]+$TOP[[:space:]]+is" "${VHDL[@]}"; then
		echo "sim: $TOP is a VHDL entity: a design with Verilog in it needs a Verilog testbench" >&2
		exit 1
	fi
	python3 "$REPO/tools/vhdl_synth.py" --top "$TOP" --out sim_vhdl.v --list sim_vhdl.txt
	VERILOG+=(sim_vhdl.v)
fi

# Record every signal of the testbench, unless it does that itself.
roots=(-s "$TOP")
if ! grep -qE '^[^/]*\$dumpvars[[:space:]]*[(;]' "${VERILOG[@]}"; then
	printf 'module sim_dump;\n\tinitial begin\n\t\t$dumpfile("%s");\n\t\t$dumpvars(0, %s);\n\tend\nendmodule\n' \
		"$WAVE" "$TOP" >sim_dump.v
	VERILOG+=(sim_dump.v)
	roots+=(-s sim_dump)
else
	echo "sim: the testbench calls \$dumpvars itself, so it chooses what is recorded and where" >&2
fi

# Models of the primitives a design may instantiate: the chip's own (sim/slg_cells.v), and the
# Xilinx-style cells the flow maps to (RAM32M, SRL16E, ...), from Yosys when it is there.
libs=(-l "$SIM/slg_cells.v")
yshare=
if command -v yosys-config >/dev/null; then
	yshare=$(yosys-config --datdir 2>/dev/null || true)
fi
if [[ ! -f $yshare/xilinx/cells_sim.v ]]; then
	for d in /opt/yowasp/lib/python3*/site-packages/yowasp_yosys/share; do
		[[ -f $d/xilinx/cells_sim.v ]] && yshare=$d
	done
fi
[[ -f $yshare/xilinx/cells_sim.v ]] && libs+=(-l "$yshare/xilinx/cells_sim.v")

# timescale.v first: 1 ns units for every file that does not set its own `timescale.
iverilog -g2012 -o sim.vvp "${roots[@]}" "${libs[@]}" "$SIM/timescale.v" "${VERILOG[@]}"
vvp -n sim.vvp -fst
