#!/usr/bin/env python3
"""Reference values for the emit_sdc helper unit tests (R7a): the helper functions of tools/emit_sdc.py run on the
golden placements (after land_on_lut_inputs and the gx/gy swap, as main() does) and on synthetic argument grids.
Usage: gen_emit_sdc_ref.py <repo root> > rust/golden_extra/emit_sdc_ref.json"""
import hashlib, io, itertools, json, random, sys
from pathlib import Path
ROOT = Path(sys.argv[1]).resolve()
sys.path.insert(0, str(ROOT)); sys.path.insert(0, str(ROOT / 'tools'))
import emit_sdc as E

def run(fn, *a):
    try:
        return {"ok": fn(*a)}
    except E.UnsupportedBackendFeature as e:
        return {"unsupported": str(e)}
    except Exception as e:
        return {"other": type(e).__name__}

def text(fn, *a):
    f = io.StringIO()
    try:
        fn(f, *a)
    except E.UnsupportedBackendFeature as e:
        return {"unsupported": str(e)}
    except Exception as e:
        return {"other": type(e).__name__}
    t = f.getvalue()
    return {"ok": [len(t), hashlib.md5(t.encode()).hexdigest()]}

def norm(x):
    if isinstance(x, tuple):
        return [norm(i) for i in x]
    if isinstance(x, list):
        return [norm(i) for i in x]
    return x

out = {}
for d in sorted((ROOT / 'rust/golden').iterdir()):
    if not (d / 'placement.json').exists() or not (d / 'lut_inputs.json').exists():
        continue
    p = json.load(open(d / 'placement.json'))
    E.land_on_lut_inputs(p, json.load(open(d / 'lut_inputs.json')))
    for iob in p.get('iobs', []):
        iob['gx'], iob['gy'] = iob['gy'], iob['gx']
    r = {}
    r['luts_pins'] = [l['pins'] for l in p['luts']]
    r['control_lands'] = sorted([list(k) + [v] for k, v in p['control_lands'].items()])
    r['assign'] = []
    for l in p['luts']:
        sl = l['slice']
        a = run(lambda: E.assign_pins(sl, l['pins']))
        if 'ok' in a:
            perm, m5, m6 = a['ok']
            a = {"ok": [norm(perm), m5, m6]}
            a['init'] = [hex(E.permute_init(l['init'], perm))]
            if 'init_lower' in l:
                a['init'].append(hex(E.permute_init(l['init_lower'], perm)))
        r['assign'].append(a)
    lands = p.get('control_lands', {})
    cs = run(E.collect_clock_sources, p)
    r['clock_sources'] = {"ok": {str(k): v['token'] for k, v in cs['ok'].items()}} if 'ok' in cs else cs
    srcs = cs.get('ok', {})
    r['rams'] = []
    for ram in p.get('rams', []):
        rx, ry = E.site_to_rbb(ram['sx'], ram['sy'], ram.get('site_type', 'L0'))
        r['rams'].append(text(E.emit_distram_rbb, f'TILE_00/RBB_{rx}_{ry}', rx, ry, ram, lands, srcs))
    r['iobs'] = []
    for iob in p.get('iobs', []):
        e = {}
        e['inputs'] = [run(E.input_bits, iob['gx'], iob['gy'], k, bool(iob.get('bram')), bool(iob.get('in_ff')), int(iob.get('in_ff_domain', 0))) for k in iob.get('inputs', [])]
        e['control_pad'] = run(E.control_pad, iob) if iob.get('control') else None
        e['muxes'] = run(E.derive_edge_iob_output_muxes, iob)
        e['nvm'] = run(E.derive_edge_iob_output_nvm_bits, iob)
        r['iobs'].append(e)
    r['held'] = [run(E.held_control_bits, h) for h in p.get('held_controls', [])]
    r['ffs'] = [run(E.validate_ff, ff, 'P') for ff in p.get('ffs', [])]
    sites = {}
    for ff in p.get('ffs', []):
        sites.setdefault((ff['sx'], ff['sy']), []).append(ff)
    r['shared'] = []
    for site, ffs in sorted(sites.items()):
        items = [{'clk_domain': ff.get('clk_domain', 0), 'clk_net': ff.get('clk_net', ''), 'clk_pin': ff.get('clk_pin', -1), 'clk_token': ff.get('clk_token', '')} for ff in ffs]
        r['shared'].append([run(E.resolve_shared_ff_control, ffs, 'P', 'ce_pin', 'ce_net', 8, 'MUX_CE'), run(E.resolve_shared_ff_control, ffs, 'P', 'sr_pin', 'sr_net', 1, 'MUX_SR'), run(E.resolve_shared_clock_domain, items, 'P'), run(E.resolve_shared_ff_control, items, 'P', 'clk_pin', 'clk_net', 0, 'CLK')])
    out[d.name] = r

syn = {}
syn['input_bits'] = [[list(a), run(E.input_bits, *a)] for a in itertools.product((0, 31, 5), range(0, 32, 1), range(4), (False, True), (False, True), (0, 1))]
syn['site_to_rbb'] = [[a, run(E.site_to_rbb, *a)] for a in [(sx, sy, st) for sx in range(0, 12) for sy in range(0, 10) for st in ('L0', 'L1')]]
rnd = random.Random(7)
syn['permute'] = []
for _ in range(300):
    perm = [rnd.choice([-1, rnd.randrange(6), (rnd.randrange(6), rnd.randrange(6))]) for _ in range(6)]
    init = rnd.getrandbits(64)
    syn['permute'].append([hex(init), norm(perm), hex(E.permute_init(init, perm))])
syn['assign'] = []
for sl in range(4):
    for _ in range(400):
        pins = [rnd.choice([-1, -1, sl * 6 + rnd.randrange(6), sl * 6 + rnd.randrange(4), sl * 6 + 4, sl * 6 + 5]) for _ in range(6)]
        a = run(E.assign_pins, sl, pins)
        if 'ok' in a:
            a = {"ok": [norm(a['ok'][0]), a['ok'][1], a['ok'][2]]}
        syn['assign'].append([sl, pins, a])
syn['mux'] = []
for name, v, x, n in [('MUX_A5', 5, 0, 4), ('MUX_AI', 16, 1, 5), ('MUX_CE', 0b10110, 0, 5), ('MUX_SR', 1, 1, 5)]:
    f = io.StringIO(); E.emit_mux_sel_with_xor(f, 'P/R', name, v, x, n); syn['mux'].append(f.getvalue())
f = io.StringIO(); E.emit_direct_nvm_bit(f, 14, 3, 1); E.emit_direct_nvm_bit(f, 15, 3, 0); E.emit_direct_nvm_bit(f, 320, 31, 1); syn['nvm'] = f.getvalue()
syn['clock_fail'] = [run(E.collect_clock_sources, {'clocks': c}) for c in (
    [{'token': 'W0', 'domain': 0, 'net': 'a'}, {'token': 'W0', 'domain': 0, 'net': 'a'}],
    [{'token': 'W0', 'domain': 0, 'net': 'a'}, {'token': 'W1', 'domain': 0, 'net': 'a'}],
    [{'token': 'Q9', 'domain': 0}], [{'token': 'N1', 'domain': 0}], [{'token': ''}], [])]
syn['shared_fail'] = [
    run(E.resolve_shared_ff_control, [{'ce_pin': 1}, {'ce_pin': 2}], 'P', 'ce_pin', 'ce_net', 8, 'MUX_CE'),
    run(E.resolve_shared_ff_control, [{'ce_net': 'a'}, {'ce_net': 'b'}], 'P', 'ce_pin', 'ce_net', 8, 'MUX_CE'),
    run(E.resolve_shared_ff_control, [{'ce_net': '$PACKER_VCC'}], 'P', 'ce_pin', 'ce_net', 8, 'MUX_CE'),
    run(E.resolve_shared_ff_control, [{'sr_net': '$PACKER_GND'}], 'P', 'sr_pin', 'sr_net', 1, 'MUX_SR'),
    run(E.resolve_shared_ff_control, [{'sr_net': '$PACKER_GND'}], 'P', 'sr_pin', 'sr_net', 1, 'MUX_CE'),
    run(E.resolve_shared_clock_domain, [{'clk_domain': 0}, {'clk_domain': 1}], 'P'),
    run(E.resolve_shared_clock_domain, [{'clk_domain': 2}], 'P'),
    run(E.resolve_shared_clock_domain, [{'clk_net': 'a'}, {'clk_net': 'b'}], 'P'),
]
syn['validate_ff'] = [run(E.validate_ff, ff, 'P') for ff in (
    {'ff_type': 'FDRE'}, {}, {'ff_type': 'FDXX'}, {'is_c_inverted': 1}, {'ff_type': 'FDCE', 'init': 1}, {'ff_type': 'FDSE', 'init': 1}, {'ff_type': 'FDPE', 'init': '1'})]
out['synthetic'] = syn
json.dump(out, sys.stdout, separators=(',', ':'))
