#!/usr/bin/env python3
"""Reference for the pack.py mapping functions: for each function a grid of calls, hashed (FNV-1a 64 over a
canonical text of every call and result) -> golden_extra/pack_ref.json. Run from the repo root:
    python3 rust/tools/gen_pack_ref.py [root]"""
import json, sys
from pathlib import Path
root = Path(sys.argv[1] if len(sys.argv) > 1 else '.').resolve()
sys.path.insert(0, str(root / 'tools'))
sys.path.insert(0, str(root))
import pack
from bitgen.database import DB

def fnv(h, s):
    for c in s.encode():
        h = ((h ^ c) * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return h

def fmt(r):
    if r is None:
        return 'N'
    if isinstance(r, bool):
        return str(int(r))
    if isinstance(r, list):
        return '[' + ';'.join(fmt(x) for x in r) + ']'
    return ','.join(str(int(v)) for v in r)

def grid(fn, calls):
    h = 0xcbf29ce484222325
    n = 0
    samples = []
    for args in calls:
        r = fn(*args)
        line = f'{args!r}->{fmt(r)}\n'.replace("'", '"')
        h = fnv(h, line)
        if n % 997 == 0:
            samples.append(line.strip())
        n += 1
    return {'n': n, 'fnv': h, 'samples': samples[:12]}

XS = pack.RBB_X_LIST
ALLX = list(range(0, 32))
ROWS = list(range(0, 32))
sels = ['ASEL', 'BSEL', 'CSEL', 'DSEL', 'ESEL', 'XOR']
muxes = [f'MUX_{l}{k}' for l in 'ABCD' for k in '56I'] + ['MUX_CE', 'MUX_SR', 'MUX_O0', 'MUX_O1', 'MUX_Z9']
sigs = [f'{m}/{s}' for m in muxes for s in sels]
sigs += [f'{m}/{s}b' for m in muxes for s in ('ASEL', 'BSEL', 'CSEL', 'DSEL', 'XOR')]
sigs += [f'{l}Q{k}' for l in 'ABCD' for k in ('syncSRen', 'pol')] + [f'O{l}Q{k}' for l in 'ABCD' for k in ('syncSRen', 'pol')]
sigs += [f'{l}6_TIE' for l in 'ABCD'] + ['QasyncSRen', 'OQasyncSRen', 'CIN_SEL[0]', 'CIN_SEL[1]', 'CIN_SEL[2]', 'MUX_CE/CIN', 'garbage', 'CLK_SEL', 'WE_SEL[0]', 'WE_SEL[2]', 'WE_SEL[3]', 'WE_SEL[10]', 'WE_SEL[1]x']
sigs += [f'{f}_SEL_{l}[{b}]' for f in ('AQ1', 'AMX', 'OAQ') for l in 'ABCD' for b in range(7)]
sigs += [f'LUT_IPT_SEL[{b}]' for b in range(6)]
ref = {}
ref['bc'] = grid(pack.bc_to_bitstream, [(x, r, i) for x in XS + [2, 5] for r in ROWS for i in range(256)])
ref['interior'] = grid(pack.interior_mux_to_bitstream, [(x, r, s) for x in ALLX for r in ROWS for s in sigs])
ref['edge'] = grid(pack.edge_mux_to_bitstream, [(x, r, s) for x in ALLX for r in ROWS for s in sigs])
ref['side_iob'] = grid(pack.side_iob_mux_to_bitstream, [(x, r, s) for x in ALLX for r in ROWS for s in sigs])
ref['edge_default'] = grid(lambda x, r, s, v: pack.edge_mux_is_template_default(x, r, s, v), [(x, r, s, v) for x in (0, 1, 31) for r in ROWS for s in sigs for v in (0, 1)])
ref['rbb_clk'] = grid(pack.rbb_clk_sel_to_bitstream, [(x, r, s) for x in ALLX for r in ROWS for s in ('CLK_SEL', 'CLK_SELx')])
ref['we_sel'] = grid(pack.we_sel_to_bitstream, [(x, r, s) for x in ALLX for r in ROWS for s in sigs])
ref['aq1'] = grid(pack.aq1_sel_to_bitstream, [(x, r, s, f) for x in ALLX for r in ROWS for s in range(5) for f in range(7)])
ref['amx'] = grid(pack.amx_sel_to_bitstream, [(x, r, s, f) for x in ALLX for r in ROWS for s in range(5) for f in range(7)])
ref['oaq'] = grid(pack.oaq_sel_to_bitstream, [(x, r, s, f) for x in ALLX for r in ROWS for s in range(5) for f in range(7)])
ref['lut_ipt'] = grid(pack.lut_ipt_sel_to_bitstream, [(x, r, s) for x in ALLX for r in ROWS for s in sigs])
ref['memory_clb_logic'] = grid(lambda x, r: [tuple(t) + (0,) for t in pack.memory_clb_logic_bits(x, r)], [(x, r) for x in XS for r in (6, 8, 22, 24)])
dn = ['NVM_R0_B0', 'NVM_R14_B31', 'NVM_R15_B0', 'NVM_R3_B32', 'RAW_W0_B0', 'RAW_W11263_B31', 'RAW_W11264_B0', 'RAW_W5_B32', 'HEADER_200', 'junk', 'NVM_R1_B2x']
ref['direct_nvm'] = grid(pack.direct_nvm_to_bitstream, [(s,) for s in dn])
# clock mux map: every CLK_<n>_<m>_SEL, CLK_<n>_INV
clk = [f'CLK_{n}_{m}_SEL' for n in range(12) for m in range(5)] + [f'CLK_{n}_INV' for n in range(12)]
ref['clk_map'] = grid(lambda s: pack._CLK_MUX_MAP.get(s), [(s,) for s in clk])
ref['clk_default'] = grid(lambda s: (1, 0, 0) if s in pack._CLK_MUX_DEFAULT else None, [(s,) for s in clk])
# all row formulas x all x
formulas = json.load(open(DB / 'row_formulas.json'))['formulas']
calls = [(k, x) for k in sorted(formulas) for x in ALLX]
ref['row_formula'] = grid(lambda k, x: pack.row_formula_to_bitstream(formulas[k], x), calls)
out = root / 'rust/golden_extra/pack_ref.json'
json.dump(ref, open(out, 'w'), indent=1)
print(out, {k: v['n'] for k, v in ref.items()})
