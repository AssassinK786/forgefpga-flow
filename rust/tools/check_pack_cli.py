#!/usr/bin/env python3
"""Run tools/pack.py and the Rust `pack` on golden SDCs and on mutated SDCs / option sets (verify, axi-log, -v,
route claims, bad header bits, unmapped signals); compare stdout, exit status, the files written and the last stderr
line only for exit-1 cases of equal stdout (Python tracebacks differ in text). Run from the repo root:
    python3 rust/tools/check_pack_cli.py [path/to/forgefpga-tools]"""
import json, shutil, subprocess, sys, tempfile
from pathlib import Path

root = Path(__file__).resolve().parents[2]
rust = sys.argv[1] if len(sys.argv) > 1 else str(root / 'rust/target/release/forgefpga-tools')
golden = root / 'rust/golden'
designs = sorted(p.name for p in golden.iterdir() if (p / 'placed.sdc').exists())
fails = 0

def run(tag, work, args, sdc_text, ref_bin):
    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True)
    (work / 'in.sdc').write_text(sdc_text)
    shutil.copy(golden / args['design'] / 'route.bin', work / 'route.bin')
    if args.get('claims'):
        (work / 'route.bin.claims.json').write_text(json.dumps(args['claims']))
    if ref_bin is not None:
        (work / 'ref.bin').write_bytes(ref_bin)
    cmd = ['python3', str(root / 'tools/pack.py')] if tag == 'py' else [rust, 'pack']
    cmd += ['in.sdc', '-o', 'out.bin'] + args['opts']
    r = subprocess.run(cmd, cwd=work, capture_output=True, text=True)
    files = {p.name: p.read_bytes() for p in sorted(work.iterdir()) if p.name not in ('in.sdc', 'route.bin', 'ref.bin', 'route.bin.claims.json')}
    return r.returncode, r.stdout, files, (r.stderr.strip().splitlines() or [''])[-1]

def case(name, design, sdc_text, opts, ref_bin=None, claims=None):
    global fails
    with tempfile.TemporaryDirectory() as t:
        a = dict(design=design, opts=opts, claims=claims)
        py = run('py', Path(t) / 'py', a, sdc_text, ref_bin)
        rs = run('rs', Path(t) / 'rs', a, sdc_text, ref_bin)
    ok = py[:3] == rs[:3]
    if not ok and py[0] == rs[0] == 1 and py[1] == rs[1] and py[2] == rs[2]:
        ok, note = True, ' (traceback text differs)'
    else:
        note = ''
    fails += not ok
    print(f'{design}/{name}: {"OK" if ok else "MISMATCH"} rc={py[0]}{note}')
    if not ok:
        print('  py', py[0], py[3]); print('  rs', rs[0], rs[3])
        if py[1] != rs[1]:
            import difflib
            print(''.join(list(difflib.unified_diff(py[1].splitlines(1), rs[1].splitlines(1)))[:20]))

full = ['--route-template', 'route.bin', '--mcu', 'mcu.bin', '--axi-log', 'axi.log', '-v']
for d in designs:
    sdc = (golden / d / 'placed.sdc').read_text()
    ref = (golden / d / 'bitstream.bin').read_bytes()
    case('full', d, sdc, full + ['--verify', 'ref.bin'], ref)
    if d in ('blink', 'bram', 'distram', 'pll'):
        words = bytearray(ref); words[100] ^= 0xFF; words[5000] ^= 0x01; words[44000] ^= 0x80
        case('verify-mismatch', d, sdc, full + ['--verify', 'ref.bin'], bytes(words))
        case('no-route', d, sdc, ['--mcu', 'mcu.bin'])
        case('short-ref', d, sdc, ['--verify', 'ref.bin'], ref[:4000])
        extra = '\n'.join(['set_case_analysis 1 TILE_00/RBB_4_4/NOSUCH', 'set_case_analysis 0 TILE_00/foo/BC[1]', 'set_case_analysis 1 TILE_00/RBB_9_9/BC[3]',
                           'set_case_analysis 1 TILE_00/CLK_3_7_SEL', 'set_case_analysis 1 TILE_00/CLK_9_3_SEL', 'set_case_analysis 1 TILE_00/RBB_16_28/MUX_D6/BSEL',
                           'set_case_analysis 1 TILE_00/RBB_7_7/LUT_IPT_SEL[4]', 'set_case_analysis 1 TILE_00/RBB_0_5/MUX_O0/ASEL', 'set_case_analysis 1 TILE_00/RBB_1_2/MUX_O1/BSEL',
                           'set_case_analysis 1 TILE_00/RBB_0_31/MUX_SR/ASEL', 'set_case_analysis 0 TILE_00/RBB_0_30/MUX_SR/ASELb', 'set_case_analysis 1 TILE_00/RBB_2_8/WE_SEL[0]',
                           'set_case_analysis 1 TILE_00/RBB_1_8/MUX_A5/ESEL', 'set_case_analysis 1 TILE_00/NVM_R3_B4', 'set_case_analysis 0 TILE_00/RAW_W11000_B3',
                           'set_case_analysis 1 TILE_00/RAW_W99999_B3', 'set_case_analysis 1 TILE_00/HEADER_250', 'set_case_analysis 1 TILE_00/RBB_1_12/AMX_SEL_C[2]',
                           'set_case_analysis 1 TILE_00/RBB_1_12/foo', '   set_case_analysis    0   TILE_00/RBB_5_5/xyz  ', 'set_case_analysis 2 TILE_00/bad', '# comment'])
        case('extra-signals', d, sdc + '\n' + extra + '\n', full)
        case('header-bad', d, sdc + '\nset_case_analysis 1 TILE_00/HEADER_500\n', full)
        case('header-ok', d, sdc + '\nset_case_analysis 1 TILE_00/HEADER_192\nset_case_analysis 1 TILE_00/HEADER_479\nset_case_analysis 0 TILE_00/HEADER_200\n', full)
        case('west-iob', d, sdc + '\nset_case_analysis 1 TILE_00/RBB_1_9/MUX_A5/ASEL\n', full)
        case('claims', d, sdc, full, None, {'clock_fanout': [[100, 3, 1], [200, 4, 0]]})
        case('claims-bad', d, sdc, full, None, {'clock_fanout': [[99999, 3, 1]]})
        case('empty-sdc', d, '', full)
        case('db-missing', d, sdc, ['--db', '/nonexistent/db', '--mcu', 'mcu.bin'])
        case('template-missing', d, sdc, ['--template', 'nofile.bin'])
sys.exit(1 if fails else 0)
