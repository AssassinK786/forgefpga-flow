#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Runs the Python tools/routing_graph.py once for a fixed set of invocations and stores stdout (.out) and exit
# status (.rc) under rust/golden_extra/routing_graph/ (run from the repo root). `export` is stored as md5+size.
set -u
D=rust/golden_extra/routing_graph; mkdir -p $D
PY=${PYTHON:-python3}
run() { n=$1; shift; $PY tools/routing_graph.py "$@" > $D/$n.out 2>/dev/null; echo $? > $D/$n.rc; }
run summary summary
run layout layout
run node_sm node 0
run node_sm2 node 12345
run node_pin node 40960
run node_unknown node 999999
run site_clb site 0,0L0
run site_mem site 1,2L1
run site_iob site 5,0L6
run site_bad site foo
run site_none site 99,99L0
run path_a path 0 40960
run path_b path 40960 0
run path_c path 0 5000
run path_same path 7 7
run path_none path 40960 999999
run noargs
$PY tools/routing_graph.py export -o $D/export.json 2>/dev/null
md5sum < $D/export.json | cut -d' ' -f1 > $D/export.md5; wc -c < $D/export.json > $D/export.size; rm $D/export.json
