#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Dumps reference values of the Python bitgen core modules to rust/golden_extra/core_ref.json
(consumed by `cargo test`). Run from the repo root: python3 rust/tools/dump_core_ref.py"""
import json, os, sys, tempfile, random
sys.path.insert(0, ".")
from bitgen import coords, delay_model, slice_output, sm_routing, bitstream

ref = {}
ref["coords"] = [[x, y, bl, wl, *coords.trace_to_bs(x, y, bl, wl), *coords.trace_to_word_bit(x, y, bl, wl)]
                 for x in range(-2, 34) for y in (0, 5, 31) for bl in range(-2, 13) for wl in (0, 1, 17, 31)]
ref["bs_to_word_idx"] = [[a, b, c, coords.bs_to_word_idx(a, b, c)] for a in (0, 1, 7, 31) for b in (0, 3, 31) for c in (0, 5, 10)]
ref["formula"] = [[p, slice_output.formula_bit_27_14(p)] for p in range(-3, 40)]
ref["argmin"] = [[v, delay_model.argmin(v)] for v in ([], [3], [1, 1, 0.5, 0.5], [2, 1, 1, 0], [0, 0, 0], [5, 4, 3, 2.5, 9], [-1, -1])]
crit = lambda seed: (lambda e: ((e[0] * 7 + e[1] * 13 + e[2] * 3 + e[3] + seed) % 11) / 4)
ref["slots"] = [[seed, delay_model.slot_scores(delay_model.FOUR_DOWN_SLOTS, crit(seed)),
                 delay_model.resolve_slots(delay_model.FOUR_DOWN_SLOTS, crit(seed))] for seed in range(60)]
names = set()
for d in sm_routing._SOURCE_BITS.values():
    names |= set(d)
names = sorted(names) + ["U13B1N0", "D1B0N0", "U5B0N0", "ZZ", "", "N0"]
sel = []
for level in (0, 1, 2, 3, 4, 5, 6, 13):
    for dr in "DU":
        for br in (0, 1, 2):
            for node in range(0, 6):
                for n in names:
                    for dv in (0, 1, 2, 0x22, 0x1f, 0x8000, 0xffff):
                        sel.append([level, dr, br, node, n, dv, sm_routing.compute_select(level, dr, br, node, n, dv)])
ref["select"] = sel
rnd = random.Random(1)
ops = [[rnd.randint(-1, 32), rnd.randint(0, 31), rnd.randint(-1, 11), rnd.randint(0, 31), rnd.randint(0, 1)] for _ in range(3000)]
img = bitstream.Image()
for o in ops:
    img.set_trace_bit(*o)
img2 = bitstream.Image(img.words)
for o in ops[:100]:
    img2.set_trace_bit(o[0], o[1], o[2], o[3], 1 - o[4])
img2.set_word_bit(-1, 3, 1); img2.set_word_bit(coords.WORDS, 3, 1)
nz = lambda im: [[i, w] for i, w in enumerate(im.words) if w]
with tempfile.NamedTemporaryFile(delete=False) as f:
    f.write(img.to_bytes())  # a trailing partial word makes Python raise struct.error
t = bitstream.Image.from_template(f.name); os.unlink(f.name)
ref["image"] = {"ops": ops, "nonzero": nz(img), "nonzero2": nz(img2), "diff": img.diff(img2), "template_len": len(t.words),
                "template_same": t.words == img.words,
                "bits": [[i, b, img.get_word_bit(i, b)] for i in (0, 1, 100, 5000, 11263, -1, -2) for b in (0, 7, 8, 31)]}
json.dump(ref, open("rust/golden_extra/core_ref.json", "w"), separators=(",", ":"))
