#!/usr/bin/env python3
"""Run tools/emit_sdc.py and the Rust `emit-sdc` on the 13 golden designs and on mutated placements (error paths);
compare stdout, stderr (last line), exit status and the SDC file. Run from the repo root:
    python3 rust/tools/check_emit_sdc_cli.py [path/to/forgefpga-tools]"""
import copy, json, subprocess, sys, tempfile
from pathlib import Path

root = Path(__file__).resolve().parents[2]
rust = sys.argv[1] if len(sys.argv) > 1 else str(root / 'rust/target/release/forgefpga-tools')
golden = root / 'rust/golden'
designs = sorted(p.name for p in golden.iterdir() if (p / 'placement.json').exists())

def run(cmd, cwd):
    r = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    return r.returncode, r.stdout, r.stderr.strip().splitlines()[-1] if r.stderr.strip() else ''

def both(pl, lut, tmp):
    res = []
    for tag, cmd in (('py', ['python3', str(root / 'tools/emit_sdc.py')]), ('rs', [rust, 'emit-sdc'])):
        out = tmp / f'{tag}.sdc'
        out.unlink(missing_ok=True)
        rc, so, se = run(cmd + [str(pl), '-o', str(out), '--lut-inputs', str(lut)], tmp)
        so = so.replace(str(out), 'OUT')
        res.append((rc, so, se, out.read_bytes() if out.exists() else None))
    return res

def mut(name, d, fn):
    d = copy.deepcopy(d)
    fn(d)
    return name, d

def first(d, key, pred=lambda e: True):
    return next(e for e in d[key] if pred(e))

fails = 0
with tempfile.TemporaryDirectory() as t:
    tmp = Path(t)
    for des in designs:
        res = both(golden / des / 'placement.json', golden / des / 'lut_inputs.json', tmp)
        ok = res[0] == res[1]
        fails += not ok
        print(f'{des}: {"OK" if ok else "MISMATCH"} rc={res[0][0]}')
    # synthetic failure cases on blink (ffs, luts) and iob_ff / pll
    cases = []
    for des in ('blink', 'iob_ff', 'distram', 'pll', 'io_tristate', 'bram', 'muxf_latch', 'srl', 'ram32m', 'negedge_clk', 'vhdl_mixed'):
        base = json.load(open(golden / des / 'placement.json'))
        def add(name, fn):
            try:
                cases.append((des, *mut(name, base, fn)))
            except StopIteration:
                pass
        add('ff-type', lambda d: first(d, 'ffs').update(ff_type='BAD'))
        add('ff-cinv', lambda d: first(d, 'ffs').update(is_c_inverted=1))
        add('ff-init1-clr', lambda d: first(d, 'ffs').update(ff_type='FDCE', init=1))
        add('ff-dinv-nolut', lambda d: (first(d, 'ffs').update(is_d_inverted=1), d['luts'].clear()))
        add('ff-clkdom2', lambda d: first(d, 'ffs').update(clk_domain=2))
        add('ff-clkdom1', lambda d: first(d, 'ffs').update(clk_domain=1))
        add('ff-ce-unrouted', lambda d: first(d, 'ffs').update(ce_net='some_en', ce_pin=3))
        add('ff-sr-unrouted', lambda d: first(d, 'ffs').update(sr_net='some_rst', sr_pin=2))
        add('gpio-bad', lambda d: d['gpio_config'].append({'gpio': 19}))
        add('gpio-pullup', lambda d: d['gpio_config'].append({'gpio': 3, 'pullup': 7}))
        add('gpio-ok', lambda d: d['gpio_config'].append({'gpio': 16, 'pullup': 2, 'open_drain': 1, 'drive': 0}))
        add('clock-unknown', lambda d: d['clocks'].append({'token': 'ZZ', 'domain': 0, 'net': 'x'}))
        add('clock-multi', lambda d: d['clocks'].extend([{'token': 'N1', 'domain': 1, 'net': 'a'}, {'token': 'E1', 'domain': 1, 'net': 'b'}]))
        add('clock-E0', lambda d: d['clocks'].append({'token': 'E0', 'domain': 1, 'net': 'a', 'inverted': 1}))
        add('lut-init-lower6', lambda d: first(d, 'luts', lambda l: l['name'][0] != '$').update(init_lower=5, pins=[4, 5, 0, 1, 2, 3]))
        add('lut-init-lower', lambda d: first(d, 'luts', lambda l: l['name'][0] != '$').update(init_lower=5))
        add('lut-pin-bad', lambda d: first(d, 'luts', lambda l: l['name'][0] != '$').update(pins=[100 % 6 + 2 * 6 + 4, -1, -1, -1, -1, -1]))
        add('lut-six', lambda d: (lambda l: l.update(init_lower=5, pins=[l['slice'] * 6 + 4, l['slice'] * 6 + 5, -1, -1, -1, -1]))(first(d, 'luts', lambda l: l['name'][0] != '$')))
        add('lut-five-lands', lambda d: (lambda l: l.update(pins=[l['slice'] * 6 + 4, -1, -1, -1, -1, -1]))(first(d, 'luts', lambda l: l['name'][0] != '$')))
        add('ff-xi-two', lambda d: (lambda f: (f.update(slot='OXQ', oaq_sel=1, d_pin=3), d['ffs'].append(dict(f, slot='XQ', d_pin=4))))(first(d, 'ffs')))
        add('carry-xi', lambda d: first(d, 'carries').update(di=-1, di_pin=2))
        add('lut-nokey', lambda d: first(d, 'luts', lambda l: l['name'][0] != '$').pop('init'))
        add('iob-no-branch', lambda d: first(d, 'iobs', lambda i: i.get('dir') == 'output').pop('pad_in_d0_branch', None))
        add('iob-inputs', lambda d: first(d, 'iobs').update(inputs=[0, 1]))
        add('iob-inputs-bad', lambda d: first(d, 'iobs').update(inputs=[0], gx=5, gy=5))
        add('brams-S', lambda d: d.update(brams='NS'))
        add('brams-badclock', lambda d: d.setdefault('bram_clocks', []).append({'mux': 3, 'token': 'QQ'}))
        add('ram-type', lambda d: first(d, 'rams').update(ram_type='RAMX'))
        add('ram-row', lambda d: first(d, 'rams').update(sy=0))
        add('muxf-ff', lambda d: first(d, 'muxfs').update(slice=first(d, 'ffs')['slice'], sx=first(d, 'ffs')['sx'], sy=first(d, 'ffs')['sy']))
        add('carry-ff', lambda d: first(d, 'carries').update(sx=first(d, 'ffs')['sx'], sy=first(d, 'ffs')['sy'], slice=first(d, 'ffs')['slice']))
        add('no-luts-key', lambda d: d.pop('luts'))
    for des, name, d in cases:
        pl = tmp / 'mut.json'
        json.dump(d, open(pl, 'w'), indent=1)
        res = both(pl, golden / des / 'lut_inputs.json', tmp)
        ok = res[0] == res[1]
        # a Python traceback ends in "KeyError: ..." etc; the Rust message is its own: compare exit status/stdout/SDC, and
        # stderr only for UnsupportedBackendFeature (exit 2)
        if not ok and res[0][0] == res[1][0] == 1 and res[0][1] == res[1][1] and res[0][3] == res[1][3]:
            ok = True
            note = ' (traceback text differs)'
        else:
            note = ''
        fails += not ok
        print(f'{des}/{name}: {"OK" if ok else "MISMATCH"} rc={res[0][0]} {res[0][2][:90]}{note}')
        if not ok:
            print('  py', res[0][:3]); print('  rs', res[1][:3])
sys.exit(1 if fails else 0)
