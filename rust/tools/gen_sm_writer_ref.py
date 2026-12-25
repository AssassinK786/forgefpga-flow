#!/usr/bin/env python3
"""Reference values for the sm_writer unit test: every function of bitgen/sm_writer.py over a grid of arguments.
Usage: gen_sm_writer_ref.py <repo root> > rust/golden_extra/sm_writer_ref.json   (run from anywhere)"""
import itertools, json, sys
sys.path.insert(0, sys.argv[1])
from bitgen import sm_writer as w
out = []
R = range
def rec(name, args, v):
    out.append([name, list(args), list(v) if isinstance(v, tuple) else v])
for a in itertools.product(R(0, 3), R(0, 7), R(0, 4), R(0, 2)):
    rec("level0_down_value", a, w.level0_down_value(*a))
for br in R(-1, 9):
    for act in (False, True):
        rec("level1_down", (br, act), w.level1_down(br, act))
for a in itertools.product(R(-1, 9), R(0, 4)):
    rec("level1_down_src5", a, w.level1_down_src5(*a))
for a in itertools.product(R(0, 8), R(0, 2)):
    rec("level1_down_src4", a, w.level1_down_src4(*a))
for a in itertools.product(R(0, 8), R(0, 2), (False, True)):
    if a == (0, 1, True):
        continue  # Python: ValueError (negative shift count); the flow never passes timed=True
    rec("level1_down_src3", a, w.level1_down_src3(*a))
for a in itertools.product(R(0, 8), R(0, 15), R(0, 8), R(0, 4), R(0, 2)):
    rec("level3_down", a, w.level3_down(*a))
for a in itertools.product(R(0, 15), R(0, 8), R(0, 4)):
    rec("level5_up_value", a, w.level5_up_value(*a))
for a in itertools.product(R(0, 8), R(0, 15), R(0, 8), R(0, 6), R(0, 2)):
    rec("level5_down", a, w.level5_down(*a))
for a in itertools.product(R(0, 15), R(0, 2), R(0, 8), R(0, 4), R(0, 8)):
    for mode in ("none", "zero", "ovr"):
        if mode == "none":
            r = w.level4_down(*a)
        elif mode == "zero":
            r = w.level4_down(*a, crit_of_edge=lambda e: 0.0)
        else:
            r = w.level4_down(*a, s1_override=2)
        rec("level4_down:" + mode, a, r)
for a in itertools.product(R(0, 8), (None, -1, 0, 1, 2, 3, 4), (None, -1, 0, 1, 2, 3, 4, 5, 6)):
    rec("level4_down_value", a, w.level4_down_value(*a))
json.dump(out, sys.stdout, separators=(",", ":"))
