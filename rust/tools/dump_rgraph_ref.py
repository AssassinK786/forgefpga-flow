#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Reference values of bitgen/rgraph.py on the real graph.json -> rust/golden_extra/rgraph_ref.json
(run from the repo root; consumed by `cargo test`)."""
import json, sys
sys.path.insert(0, ".")
from bitgen import rgraph
M = (1 << 64) - 1
g = rgraph.load()
def chk(adj):
    h = 1469598103934665603
    for src in sorted(adj):
        for pos, (d, w) in enumerate(adj[src]):
            h = ((h ^ (src * 1000003 + d * 7919 + w * 31 + pos)) * 1099511628211) & M
    return h
nodes = [[n.nid, n.x, n.y] + ([n.direction, n.level, n.branch, n.index, n.sm_name] if hasattr(n, "direction") else [n.site, n.pin]) for n in g.nodes]
ref = {"n_nodes": len(g.nodes), "n_sm": g._n_sm, "cols": g.cols, "rows": g.rows, "adj_srcs": len(g.adj), "radj_dsts": len(g.radj),
       "adj_chk": str(chk(g.adj)), "radj_chk": str(chk(g.radj)),
       "nodes": nodes[::97] + nodes[-5:],
       "is_sm": [[i, g.is_sm(i)] for i in (0, 40959, 40960, 48543)],
       "adj_sample": [[s, g.adj.get(s, [])] for s in (0, 1, 500, 40959, 40960, 45000)],
       "sm_at": [[x, y, sorted([list(k), n.nid] for k, n in g.sm_at(x, y).items())] for x, y in ((0, 0), (16, 16), (31, 31), (99, 0))],
       "pins_at": [[x, y, [[p.nid, p.site, p.pin] for p in g.pins_at(x, y)]] for x, y in ((3, 2), (0, 0), (16, 16), (31, 5))]}
json.dump(ref, open("rust/golden_extra/rgraph_ref.json", "w"), separators=(",", ":"))
