#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
import argparse
import json
import re
import struct
import sys
from collections import defaultdict
from pathlib import Path
SCRIPT_DIR = Path(__file__).parent
PROJECT_ROOT = SCRIPT_DIR.parent
sys.path.insert(0, str(PROJECT_ROOT))
from bitgen import coords
from bitgen.database import DB
DEFAULT_TEMPLATE = DB / 'template.bin'
DEFAULT_DB = DB
BITSTREAM_WORDS = 11264
NVM_WORDS = 15
_SUPPLEMENTAL_DB_MAPPINGS = {'RBB_16_24/MUX_A5/ASEL': {'word_idx': 6162, 'bit': 9, 'x': 17, 'y': 16, 'pos': 2, 'inverted': False}, 'RBB_16_24/MUX_A5/BSEL': {'word_idx': 6173, 'bit': 9, 'x': 17, 'y': 17, 'pos': 2, 'inverted': True}, 'RBB_16_24/MUX_A5/CSEL': {'word_idx': 6184, 'bit': 9, 'x': 17, 'y': 18, 'pos': 2, 'inverted': False}, 'RBB_16_24/MUX_A5/DSEL': {'word_idx': 6195, 'bit': 9, 'x': 17, 'y': 19, 'pos': 2, 'inverted': False}, 'RBB_16_24/MUX_A6/ASEL': {'word_idx': 6206, 'bit': 12, 'x': 17, 'y': 20, 'pos': 2, 'inverted': False}, 'RBB_16_24/MUX_A6/BSEL': {'word_idx': 6217, 'bit': 12, 'x': 17, 'y': 21, 'pos': 2, 'inverted': True}, 'RBB_16_24/MUX_A6/CSEL': {'word_idx': 6228, 'bit': 12, 'x': 17, 'y': 22, 'pos': 2, 'inverted': False}, 'RBB_16_24/MUX_A6/DSEL': {'word_idx': 6239, 'bit': 12, 'x': 17, 'y': 23, 'pos': 2, 'inverted': False}, 'RBB_16_24/MUX_CI/ASEL': {'word_idx': 6261, 'bit': 11, 'x': 17, 'y': 25, 'pos': 2, 'inverted': False}, 'RBB_16_24/MUX_CI/BSEL': {'word_idx': 6272, 'bit': 11, 'x': 17, 'y': 26, 'pos': 2, 'inverted': True}, 'RBB_16_24/MUX_CI/CSEL': {'word_idx': 6283, 'bit': 11, 'x': 17, 'y': 27, 'pos': 2, 'inverted': False}, 'RBB_16_24/MUX_CI/DSEL': {'word_idx': 6294, 'bit': 11, 'x': 17, 'y': 28, 'pos': 2, 'inverted': False}, 'RBB_16_24/MUX_CI/ESEL': {'word_idx': 6305, 'bit': 11, 'x': 17, 'y': 29, 'pos': 2, 'inverted': False}, 'RBB_16_24/MUX_CI/XOR': {'word_idx': 6316, 'bit': 11, 'x': 17, 'y': 30, 'pos': 2, 'inverted': False}}

def xyp_to_word(x, y, pos):
    return x * 32 * 11 + y * 11 + pos

def word_to_xyp(word_idx):
    pos = word_idx % 11
    rem = word_idx // 11
    y = rem % 32
    x = rem // 32
    return (x, y, pos)
Y_PERM = {0: 0, 1: 3, 2: 1, 3: 2}
_POS_TABLE = [9, 9, 8, 7, 7, 6, 5, 5, 4, 3, 3, 2, 1, 1]
_BC_BRAM_ROW28_POS0_X = {4, 10, 13, 16}
_BC_BRAM_ROW28_POS0_FAMILIES = {(0, 1), (1, 0), (2, 1), (3, 0)}

def _bc_base_bit(ri):
    group = ri // 4
    sub = ri % 4
    pair_idx = ri // 2
    is_q = pair_idx % 4 == 1
    return (7 + 6 * sub + 8 * group + 2 * int(is_q)) % 32

def _bc_chunk_bits(ri, is_q):
    c0 = _bc_base_bit(ri)
    sub = ri % 4
    if is_q:
        return (c0, (c0 + 1) % 32, (c0 - 2) % 32, (c0 - 2) % 32)
    elif sub == 0:
        return (c0, (c0 + 19) % 32, (c0 + 17) % 32, (c0 + 18) % 32)
    elif sub == 1:
        return (c0, (c0 + 19) % 32, (c0 + 1) % 32, (c0 + 2) % 32)
    else:
        return (c0, (c0 + 3) % 32, (c0 + 1) % 32, (c0 + 2) % 32)

def bc_to_bitstream(rbb_x, rbb_row, bc_idx):
    if rbb_row < 2 or rbb_row > 28 or rbb_row % 2 != 0:
        return None
    ri = (rbb_row - 2) // 2
    pair_idx = ri // 2
    is_q = pair_idx % 4 == 1
    pos_main = _POS_TABLE[ri]
    slice_idx = bc_idx // 64
    local_idx = bc_idx % 64
    chunk = local_idx // 16
    pos_in_chunk = local_idx % 16
    block = pos_in_chunk // 4
    offset = pos_in_chunk % 4
    if ri == 0:
        if slice_idx in (0, 2) and chunk == 0 or (slice_idx in (1, 3) and chunk == 1):
            pos = pos_main + 1
        else:
            pos = pos_main
    elif ri == 13:
        if slice_idx in (0, 2) and chunk == 1 or (slice_idx in (1, 3) and chunk == 0):
            pos = pos_main - 1
        else:
            pos = pos_main
    else:
        pos = pos_main
    if rbb_row == 28 and rbb_x in _BC_BRAM_ROW28_POS0_X and ((slice_idx, chunk) in _BC_BRAM_ROW28_POS0_FAMILIES):
        pos = 0
    a_bits = _bc_chunk_bits(ri, is_q)
    if is_q:
        c0 = a_bits[0]
        slice_bits = {0: a_bits, 1: (c0, (c0 + 1) % 32, (c0 - 1) % 32, (c0 - 1) % 32), 2: ((c0 - 1) % 32, (c0 - 2) % 32, c0, c0), 3: ((c0 - 1) % 32, (c0 - 2) % 32, (c0 + 1) % 32, (c0 + 1) % 32)}
        bit = slice_bits[slice_idx][chunk]
    elif slice_idx in (0, 2):
        bit = a_bits[chunk]
    else:
        swapped = (1, 0, 3, 2)
        bit = a_bits[swapped[chunk]]
    if is_q:
        x_offset = 0 if chunk < 2 else 2
    else:
        x_offset = 2 if slice_idx < 2 else 0
    if is_q:
        if chunk == 3:
            y_base = 16
        elif chunk == 2:
            y_base = 0
        elif slice_idx in (0, 2):
            y_base = 16
        else:
            y_base = 0
        if chunk >= 2:
            y = y_base + block * 4 + offset
        else:
            y = y_base + block * 4 + Y_PERM[offset]
    else:
        if slice_idx in (0, 2):
            y_base = 16
        else:
            y_base = 0
        y = y_base + block * 4 + Y_PERM[offset]
    x = rbb_x + x_offset
    word_idx = xyp_to_word(x, y, pos)
    return (word_idx, bit, False)

def load_mapping_db(db_dir):
    mappings = {}
    for json_path in sorted(db_dir.glob('*_mappings.json')):
        try:
            data = json.loads(json_path.read_text())
        except (json.JSONDecodeError, OSError) as e:
            print(f'Warning: could not load {json_path}: {e}', file=sys.stderr)
            continue
        for sdc_path, info in data.get('mappings', {}).items():
            mappings[sdc_path] = {'word_idx': info['word_idx'], 'bit': info['bit'], 'inverted': info['inverted']}
    for sdc_path, info in _SUPPLEMENTAL_DB_MAPPINGS.items():
        mappings.setdefault(sdc_path, {'word_idx': info['word_idx'], 'bit': info['bit'], 'inverted': info['inverted']})
    return mappings
RBB_X_LIST = [0, 1, 4, 7, 10, 13, 16, 19, 22, 25, 28, 31]
_X_TO_IDX = {x: i for i, x in enumerate(RBB_X_LIST)}

def load_row_formulas(db_dir):
    path = db_dir / 'row_formulas.json'
    if not path.exists():
        return {}
    try:
        data = json.loads(path.read_text())
        return data.get('formulas', {})
    except (json.JSONDecodeError, OSError):
        return {}

def row_formula_to_bitstream(formula, rbb_x):
    x = rbb_x + formula['x_off']
    pos = formula['pos']
    bit = formula['bit']
    inv = formula['inv']
    if formula['type'] == 'y_constant':
        y = formula['y']
    elif formula['type'] == 'y_parity':
        idx = _X_TO_IDX.get(rbb_x)
        if idx is None:
            return None
        if idx % 2 == 0:
            y_local = formula.get('y_upper')
            if y_local is None:
                return None
            y = y_local + 16
        else:
            y = formula.get('y_lower')
            if y is None:
                return None
    else:
        return None
    word_idx = xyp_to_word(x, y, pos)
    return (word_idx, bit, inv)
_INTERIOR_MUX_SEL4 = {'ASEL': 0, 'BSEL': 1, 'CSEL': 2, 'DSEL': 3}
_INTERIOR_MUX_SEL6 = {**_INTERIOR_MUX_SEL4, 'ESEL': 4, 'XOR': 5}
_INTERIOR_MUX_POS_5 = [10, 9, 8, 7, 7, 6, 5, 5, 4, 3, 3, 2, 1, 1]
_INTERIOR_MUX_POS_6 = [9, 9, 8, 7, 7, 6, 5, 5, 4, 3, 3, 2, 1, 0]
_INTERIOR_MUX_POS_OTHER = [9, 9, 8, 7, 7, 6, 5, 5, 4, 3, 3, 2, 1, 1]
_INTERIOR_MUX_5_BASES = {'MUX_A5': (0, 0), 'MUX_B5': (4, 4), 'MUX_C5': (8, 8), 'MUX_D5': (12, 12)}
_INTERIOR_MUX_6_BASES = {'MUX_A6': (0, 4), 'MUX_B6': (4, 8), 'MUX_C6': (8, 12)}
_INTERIOR_MUX_D6_Y = (12, 16)
_INTERIOR_MUX_CONST_Y = {'MUX_AI': 18, 'MUX_BI': 18, 'MUX_CI': 25, 'MUX_DI': 25, 'MUX_CE': 11, 'MUX_SR': 11}
_INTERIOR_MUX_RE = re.compile('^(MUX_[ABCD][56]|MUX_[ABCD]I|MUX_CE|MUX_SR)/(ASEL|BSEL|CSEL|DSEL|ESEL|XOR)$')

def _interior_mux_row_bit(ri, base_by_sub):
    sub = ri % 4
    group = ri // 4
    return (base_by_sub[sub] + 8 * group) % 32

def interior_mux_to_bitstream(rbb_x, rbb_row, signal):
    if rbb_x in (0, 31):
        return None
    if rbb_row < 2 or rbb_row > 28 or rbb_row % 2 != 0:
        return None
    ri = (rbb_row - 2) // 2
    x = rbb_x + 1
    sync = re.fullmatch('([ABCD])Q(syncSRen|pol)', signal)
    if sync:
        sl = 'ABCD'.index(sync.group(1))
        base, k = (315, 2) if sl % 2 == 0 else (326, 0)
        idx = base - 26 * ri + 16 * ((ri + k) // 4)
        return (xyp_to_word(rbb_x + (0 if sl < 2 else 2), 1 if sync.group(2) == 'pol' else 0, idx // 32), idx % 32, False)
    tie = re.fullmatch('([ABCD])6_TIE', signal)
    if tie:
        sl = 'ABCD'.index(tie.group(1))
        idx = 316 - 26 * ri + 16 * ((ri + 1) // 4) + (9 if sl % 2 else 0)
        return (xyp_to_word(rbb_x + (0 if sl < 2 else 2), 1, idx // 32), idx % 32, False)
    second = re.fullmatch('O([ABCD])Q(syncSRen|pol)', signal)
    if second:
        base, k = {'A': (315, 2), 'B': (326, 0), 'C': (316, 1), 'D': (325, 1)}[second.group(1)]
        idx = base - 26 * ri + 16 * ((ri + k) // 4)
        return (xyp_to_word(x, 1 if second.group(2) == 'pol' else 0, idx // 32), idx % 32, False)
    if signal == 'OQasyncSRen':
        return (xyp_to_word(x, 24, _INTERIOR_MUX_POS_OTHER[ri]), _interior_mux_row_bit(ri, [24, 14, 20, 26]) + 1, False)
    if signal == 'QasyncSRen':
        lane = _interior_mux_row_bit(ri, [24, 14, 20, 26])
        return (xyp_to_word(x, 24, _INTERIOR_MUX_POS_OTHER[ri]), lane, False) if rbb_x % 6 == 1 else (xyp_to_word(x, 31, _INTERIOR_MUX_POS_OTHER[ri]), lane + 1, False)
    cin = re.fullmatch('CIN_SEL\\[([01])\\]', signal)
    if cin:
        return (xyp_to_word(x, 17, _INTERIOR_MUX_POS_OTHER[ri]), _interior_mux_row_bit(ri, [24, 14, 20, 26]) + (1 - int(cin.group(1))), False)
    if signal == 'MUX_CE/CIN':
        return (xyp_to_word(x, 31, _INTERIOR_MUX_POS_OTHER[ri]), _interior_mux_row_bit(ri, [24, 14, 20, 26]), False)
    match = _INTERIOR_MUX_RE.match(signal)
    if not match:
        return None
    mux_name, sel = match.groups()
    idx = _X_TO_IDX.get(rbb_x)
    if idx is None:
        return None
    inverted = sel == 'BSEL'
    if mux_name in _INTERIOR_MUX_5_BASES:
        sel_offset = _INTERIOR_MUX_SEL4.get(sel)
        if sel_offset is None:
            return None
        pos = _INTERIOR_MUX_POS_5[ri]
        bit = _interior_mux_row_bit(ri, [7, 13, 19, 25])
        y_lower, y_upper = _INTERIOR_MUX_5_BASES[mux_name]
        y = (y_upper + 16 if idx % 2 == 0 else y_lower) + sel_offset
        return (xyp_to_word(x, y, pos), bit, inverted)
    if mux_name in _INTERIOR_MUX_6_BASES:
        sel_offset = _INTERIOR_MUX_SEL4.get(sel)
        if sel_offset is None:
            return None
        pos = _INTERIOR_MUX_POS_6[ri]
        bit = _interior_mux_row_bit(ri, [26, 0, 22, 28])
        y_lower, y_upper = _INTERIOR_MUX_6_BASES[mux_name]
        y = (y_upper + 16 if idx % 2 == 0 else y_lower) + sel_offset
        return (xyp_to_word(x, y, pos), bit, inverted)
    if mux_name == 'MUX_D6':
        sel_offset = _INTERIOR_MUX_SEL4.get(sel)
        if sel_offset is None:
            return None
        pos = _INTERIOR_MUX_POS_5[ri]
        bit = _interior_mux_row_bit(ri, [7, 13, 19, 25])
        y = _INTERIOR_MUX_D6_Y[idx % 2] + sel_offset
        return (xyp_to_word(x, y, pos), bit, inverted)
    sel_offset = _INTERIOR_MUX_SEL6[sel]
    pos = _INTERIOR_MUX_POS_OTHER[ri]
    if mux_name in ('MUX_AI', 'MUX_CI', 'MUX_SR'):
        bit = _interior_mux_row_bit(ri, [25, 15, 21, 27])
    else:
        bit = _interior_mux_row_bit(ri, [24, 14, 20, 26])
    y = _INTERIOR_MUX_CONST_Y[mux_name] + sel_offset
    return (xyp_to_word(x, y, pos), bit, inverted)

def parse_sdc(sdc_path):
    result = {}
    pattern = re.compile('set_case_analysis\\s+([01])\\s+TILE_00/(.*)')
    with open(sdc_path) as f:
        for line in f:
            m = pattern.match(line.strip())
            if m:
                result[m.group(2)] = int(m.group(1))
    return result
_DIRECT_NVM_RE = re.compile('^NVM_R(\\d+)_B(\\d+)$')
_HEADER_RE = re.compile('^HEADER_(\\d+)$')
_DIRECT_RAW_RE = re.compile('^RAW_W(\\d+)_B(\\d+)$')

def direct_nvm_to_bitstream(signal):
    m = _DIRECT_NVM_RE.match(signal)
    if not m:
        m = _DIRECT_RAW_RE.match(signal)
        if not m:
            return None
        word = int(m.group(1))
        bit = int(m.group(2))
        if not (0 <= word < BITSTREAM_WORDS and 0 <= bit < 32):
            return None
        return (word, bit, False)
    reg = int(m.group(1))
    bit = int(m.group(2))
    if not (0 <= reg < NVM_WORDS and 0 <= bit < 32):
        return None
    return (reg, bit, False)

def _clk_mux_bits(x, y, layout):
    places = [(6, 25), (4, 26), (4, 27)] if layout == 'a' else [(4, 26), (4, 27), (4, 28)]
    return {sel: (*coords.trace_to_word_bit(x, y, bl, wl), False) for sel, (bl, wl) in enumerate(places)}
_CLK_MUX_MAP = {'CLK_8_0_SEL': (5912, 17, False), 'CLK_8_2_SEL': (5934, 19, False), 'CLK_9_0_SEL': (5912, 14, False), 'CLK_9_1_SEL': (5923, 12, False), 'CLK_9_2_SEL': (5934, 12, False)}
for _mux, (_x, _y, _layout) in {4: (16, 13, 'a'), 5: (16, 14, 'b'), 6: (15, 15, 'a'), 7: (15, 17, 'b')}.items():
    for _sel, _place in _clk_mux_bits(_x, _y, _layout).items():
        _CLK_MUX_MAP[f'CLK_{_mux}_{_sel}_SEL'] = _place
_CLK_MUX_DEFAULT = set()
for _n in range(10):
    for _m in range(4):
        sig = f'CLK_{_n}_{_m}_SEL'
        if sig not in _CLK_MUX_MAP:
            _CLK_MUX_DEFAULT.add(sig)
_CLK_MUX_DEFAULT.add('CLK_9_INV')
_CLK_MUX_RE = re.compile('^CLK_\\d+_\\d+_SEL$|^CLK_\\d+_INV$')
_EDGE_MUX_ROW_BITS = {0: (10, 17), 1: (10, 12), 2: (10, 7), 3: (9, 26), 4: (9, 13), 5: (9, 0), 6: (8, 19), 7: (8, 20), 8: (7, 25), 9: (7, 26), 10: (7, 15), 11: (7, 2), 12: (6, 21), 13: (6, 8), 14: (5, 27), 15: (5, 30), 16: (5, 1), 17: (5, 4), 18: (4, 23), 19: (4, 10), 20: (3, 29), 21: (3, 16), 22: (3, 3), 23: (3, 4), 24: (2, 9), 25: (2, 10), 26: (1, 31), 27: (1, 18), 28: (1, 5), 29: (0, 24), 30: (0, 11), 31: (0, 6)}
_EDGE_MUX_Y_BASE_WEST = {'MUX_O0': 2, 'MUX_O1': 9, 'MUX_SR': 17, 'MUX_CE': 26}
_EDGE_MUX_Y_BASE_EAST = {'MUX_O0': 2, 'MUX_O1': 10, 'MUX_SR': 18, 'MUX_CE': 26}
_EDGE_MUX_SEL_OFFSET = {'ASEL': 0, 'BSEL': 1, 'CSEL': 2, 'DSEL': 3}
_EDGE_MUX_INVERTED = {'ASEL': False, 'BSEL': True, 'CSEL': False, 'DSEL': False}
_EDGE_MUX_RE = re.compile('^(MUX_O[01]|MUX_SR|MUX_CE)/(A|B|C|D)SEL(b?)$')
_EDGE_MUX_DEFAULT_ROWS = {0, 1, 30, 31}
_EDGE_MUX_DEFAULT_VALUE = {'ASEL': 1, 'BSEL': 0, 'CSEL': 0, 'DSEL': 0}

def edge_mux_to_bitstream(rbb_x, rbb_row, signal):
    if rbb_x not in (0, 31):
        return side_iob_mux_to_bitstream(rbb_x, rbb_row, signal)
    row_bits = _EDGE_MUX_ROW_BITS.get(rbb_row)
    if row_bits is None:
        return None
    match = _EDGE_MUX_RE.match(signal)
    if not match:
        return None
    mux_name = match.group(1)
    sel = f'{match.group(2)}SEL'
    is_complement = bool(match.group(3))
    y_base_table = _EDGE_MUX_Y_BASE_EAST if rbb_x == 31 else _EDGE_MUX_Y_BASE_WEST
    y = y_base_table[mux_name] + _EDGE_MUX_SEL_OFFSET[sel]
    pos, bit = row_bits
    inverted = _EDGE_MUX_INVERTED[sel] ^ is_complement
    return (xyp_to_word(rbb_x, y, pos), bit, inverted)

def side_iob_mux_to_bitstream(row, col, signal):
    if col not in (0, 1, 30, 31) or not 0 < row < 31:
        return None
    match = _EDGE_MUX_RE.match(signal)
    if not match:
        return None
    mux_name, sel = (match.group(1), f'{match.group(2)}SEL')
    wl = _EDGE_MUX_Y_BASE_WEST[mux_name] + _EDGE_MUX_SEL_OFFSET[sel] + int(row % 3 == 1 and mux_name in ('MUX_O1', 'MUX_SR'))
    word, bit = coords.trace_to_word_bit(col, row, 9, wl)
    return (word, bit, _EDGE_MUX_INVERTED[sel] ^ bool(match.group(3)))

def edge_mux_is_template_default(rbb_x, rbb_row, signal, value):
    if rbb_x not in (0, 31) or rbb_row not in _EDGE_MUX_DEFAULT_ROWS:
        return False
    match = _EDGE_MUX_RE.match(signal)
    if not match:
        return False
    sel = f'{match.group(2)}SEL'
    is_complement = bool(match.group(3))
    default_value = _EDGE_MUX_DEFAULT_VALUE[sel] ^ is_complement
    return value == default_value
_EAST_EDGE_CLK_SEL = {7: (8, 11), 8: (8, 4), 10: (7, 10)}
_WEST_EDGE_CLK_SEL = {8: (8, 4), 9: (7, 17), 10: (7, 10), 15: (5, 19), 17: (4, 25), 18: (4, 18), 19: (4, 15)}

def rbb_clk_sel_to_bitstream(rbb_x, rbb_row, signal):
    if signal != 'CLK_SEL':
        return None
    if rbb_row == 1:
        return [(xyp_to_word(rbb_x, 26, 10), 23, False)]
    if rbb_row == 0 and rbb_x not in (0, 31):
        return [(xyp_to_word(rbb_x, 26, 10), 28, False)]
    if rbb_row == 30 and rbb_x not in (0, 31):
        return [(xyp_to_word(rbb_x, 26, 0), 22, False)]
    if rbb_x == 0:
        west_bits = _WEST_EDGE_CLK_SEL.get(rbb_row)
        if west_bits is not None:
            pos, bit = west_bits
            return [(xyp_to_word(0, 26, pos), bit, False)]
    if rbb_x == 31:
        east_bits = _EAST_EDGE_CLK_SEL.get(rbb_row)
        if east_bits is not None:
            pos, bit = east_bits
            return [(xyp_to_word(31, 26, pos), bit, False)]
    if rbb_x in (1, 4, 7, 10, 13, 16, 19, 22, 25, 28) and 2 <= rbb_row <= 28 and (rbb_row % 2 == 0):
        ri = (rbb_row - 2) // 2
        bit_idx = 324 - 26 * ri + 16 * ((ri + 1) // 4)
        pos = bit_idx // 32
        bit = bit_idx % 32
        return [(xyp_to_word(rbb_x + 1, 25, pos), bit, False)]
    return None
_MEMORY_CLB_ROWS = {6, 8, 22, 24}

def _we_sel_pos_bit(rbb_row):
    ri = (rbb_row - 2) // 2
    bc_pos = _POS_TABLE[ri]
    bc_c0 = _bc_base_bit(ri)
    bc_abs = bc_pos * 32 + bc_c0
    we_abs = bc_abs - 10
    return (we_abs // 32, we_abs % 32)

def we_sel_to_bitstream(rbb_x, rbb_row, signal):
    if rbb_row not in _MEMORY_CLB_ROWS:
        return None
    m = re.match('WE_SEL\\[(\\d+)\\]', signal)
    if not m:
        return None
    sel_bit = int(m.group(1))
    if sel_bit > 2:
        return None
    pos, bit = _we_sel_pos_bit(rbb_row)
    y_bs = 26 + sel_bit
    places = [(xyp_to_word(rbb_x + 1, y_bs, pos), bit, False)]
    if sel_bit == 0:
        places.append((xyp_to_word(rbb_x, y_bs, pos), bit, False))
    return places

def memory_clb_logic_bits(rbb_x, rbb_row):
    out = []
    for dx in (0, 1):
        for dy in (0, 2):
            for wl in range(26, 31):
                out.append(coords.trace_to_word_bit(rbb_row + dx, rbb_x + dy, 4, wl))
    out.append(coords.trace_to_word_bit(rbb_row + 1, rbb_x + 1, 4, 30))
    return out

def _row_class_shift(ri):
    pair_idx = ri // 2
    is_q = pair_idx % 4 == 1
    sub = ri % 4
    if is_q:
        return 0
    if sub == 0:
        return 18
    return 2

def _slice_c_shift(ri):
    pair_idx = ri // 2
    is_q = pair_idx % 4 == 1
    sub = ri % 4
    if is_q:
        return 1
    if sub in (0, 1):
        return 19
    return 3

def _slice_d_shift(ri):
    pair_idx = ri // 2
    is_q = pair_idx % 4 == 1
    return -2 if is_q else 0

def _slice_pos_bit(slice_idx, ri):
    c0 = _bc_base_bit(ri)
    pos = _POS_TABLE[ri]
    if slice_idx == 0:
        bit = (c0 + _row_class_shift(ri)) % 32
    elif slice_idx == 1:
        bit = (c0 + _row_class_shift(ri) - 1) % 32
    elif slice_idx == 2:
        bit = (c0 + _slice_c_shift(ri)) % 32
        if ri == 13:
            pos -= 1
    elif slice_idx == 3:
        bit = (c0 + _slice_d_shift(ri)) % 32
        if ri == 0:
            pos += 1
    else:
        return None
    return (pos, bit)
_AQ1_SEL_Y_BASE = {(0, 1): 0, (0, 4): 0, (1, 1): 0, (1, 4): 0, (2, 1): 18, (2, 4): 8, (3, 1): 24, (3, 4): 3}
_AMX_SEL_Y_BASE = {(0, 1): 6, (0, 4): 6, (1, 1): 6, (1, 4): 6, (2, 1): 24, (2, 4): 3, (3, 1): 20, (3, 4): 8}
_OAQ_SEL_Y_BASE = {(0, 1): 15, (0, 4): 17, (1, 1): 12, (1, 4): 14, (2, 1): 29, (2, 4): 0, (3, 1): 29, (3, 4): 0}
_OAQ_SEL_LANE_SLICE = {0: 2, 1: 2, 2: 2, 3: 3}

def _xmux_to_bitstream(rbb_x, rbb_row, slice_idx, field_bit, y_base_table, lane_slice_table=None):
    if rbb_row < 2 or rbb_row > 28 or rbb_row % 2 != 0:
        return None
    xc = rbb_x % 6
    if xc not in (1, 4):
        return None
    key = (slice_idx, xc)
    if key not in y_base_table:
        return None
    ri = (rbb_row - 2) // 2
    lane = (lane_slice_table or {}).get(slice_idx, slice_idx)
    pb = _slice_pos_bit(lane, ri)
    if pb is None:
        return None
    pos, bit = pb
    y_bs = (y_base_table[key] + field_bit) % 32
    inverted = field_bit == 1
    return (xyp_to_word(rbb_x + 1, y_bs, pos), bit, inverted)

def aq1_sel_to_bitstream(rbb_x, rbb_row, slice_idx, field_bit):
    return _xmux_to_bitstream(rbb_x, rbb_row, slice_idx, field_bit, _AQ1_SEL_Y_BASE)

def amx_sel_to_bitstream(rbb_x, rbb_row, slice_idx, field_bit):
    return _xmux_to_bitstream(rbb_x, rbb_row, slice_idx, field_bit, _AMX_SEL_Y_BASE)

def oaq_sel_to_bitstream(rbb_x, rbb_row, slice_idx, field_bit):
    return _xmux_to_bitstream(rbb_x, rbb_row, slice_idx, field_bit, _OAQ_SEL_Y_BASE, _OAQ_SEL_LANE_SLICE)
_LUT_IPT_SEL_POS_BIT = {6: (8, 30), 8: (8, 4), 22: (3, 14), 24: (2, 20)}

def lut_ipt_sel_to_bitstream(rbb_x, rbb_row, signal):
    m = re.fullmatch('LUT_IPT_SEL\\[([0-3])\\]', signal)
    if not m or rbb_row not in _LUT_IPT_SEL_POS_BIT:
        return None
    pos, bit = _LUT_IPT_SEL_POS_BIT[rbb_row]
    return (xyp_to_word(rbb_x + 1, 26 + int(m.group(1)), pos), bit, False)

def collect_lut_ipt_values(sdc_data):
    lut_ipt_re = re.compile('RBB_(\\d+)_(\\d+)/LUT_IPT_SEL\\[(\\d+)\\]')
    values = defaultdict(int)
    for sdc_path, value in sdc_data.items():
        m = lut_ipt_re.search(sdc_path)
        if not m:
            continue
        rbb_x = int(m.group(1))
        rbb_row = int(m.group(2))
        bit = int(m.group(3))
        values[rbb_x, rbb_row] |= (value & 1) << bit
    return values

def lut_ipt_sel_is_known_fixed_shape(rbb_x, rbb_row, signal, value, lut_ipt_values):
    del rbb_x, lut_ipt_values
    return rbb_row in _LUT_IPT_SEL_POS_BIT and signal == 'LUT_IPT_SEL[4]' and (value == 0)
_DEFAULT_SKIP_SIGNALS = {(16, 28): {'MUX_D6/BSEL'}}

def default_skip_signal(rbb_x, rbb_row, signal):
    signals = _DEFAULT_SKIP_SIGNALS.get((rbb_x, rbb_row))
    return signals is not None and signal in signals

def pack_bitstream(sdc_data, template_words, db_mappings, row_formulas=None, route_template_words=None, route_claims=None):
    words = list(template_words)
    if row_formulas is None:
        row_formulas = {}
    stats = {'total_sdc': len(sdc_data), 'packed_formulaic': 0, 'packed_interior_mux': 0, 'packed_row_formula': 0, 'packed_db': 0, 'packed_clk': 0, 'packed_direct_nvm': 0, 'packed_edge_mux': 0, 'packed_rbb_clk': 0, 'packed_we_sel': 0, 'packed_lut_ipt': 0, 'packed_slice_mux': 0, 'skipped_slice_mux_uncovered': 0, 'packed_default_skip': 0, 'skipped_complement': 0, 'unmapped': 0, 'unmapped_signals': [], 'route_words_copied': 0}
    if route_template_words is not None:
        for wi in range(min(len(words), len(route_template_words), len(template_words))):
            diff = route_template_words[wi] ^ template_words[wi]
            if diff:
                words[wi] ^= diff
                stats['route_words_copied'] += 1
    sel_complement_re = re.compile('(.+SEL)b$')
    xor_complement_re = re.compile('(.+XOR)b$')
    rbb_re = re.compile('RBB_(\\d+)_(\\d+)/(.*)')
    lut_ipt_values = collect_lut_ipt_values(sdc_data)

    def apply_bit(word_idx, bit, inverted, value):
        if word_idx < 0 or word_idx >= len(words) or bit < 0 or (bit > 31):
            return False
        bit_val = value ^ inverted
        if bit_val:
            words[word_idx] |= 1 << bit
        else:
            words[word_idx] &= ~(1 << bit)
        return True
    direct_nvm_overrides = []
    for sdc_path, value in sorted(sdc_data.items()):
        d = direct_nvm_to_bitstream(sdc_path)
        if d is not None:
            direct_nvm_overrides.append((d, value))
    for sdc_path, value in sorted(sdc_data.items()):
        cm = sel_complement_re.match(sdc_path) or xor_complement_re.match(sdc_path)
        if cm and cm.group(1) in sdc_data:
            stats['skipped_complement'] += 1
            continue
        if sdc_path in db_mappings:
            m = db_mappings[sdc_path]
            apply_bit(m['word_idx'], m['bit'], m['inverted'], value)
            stats['packed_db'] += 1
            continue
        if _CLK_MUX_RE.match(sdc_path):
            if sdc_path in _CLK_MUX_MAP:
                word_idx, bit, inverted = _CLK_MUX_MAP[sdc_path]
                apply_bit(word_idx, bit, inverted, value)
                stats['packed_clk'] += 1
                continue
            elif sdc_path in _CLK_MUX_DEFAULT:
                stats['packed_clk'] += 1
                continue
        direct_nvm = direct_nvm_to_bitstream(sdc_path)
        if direct_nvm:
            stats['packed_direct_nvm'] += 1
            continue
        if _HEADER_RE.match(sdc_path):
            stats['packed_direct_nvm'] += 1
            continue
        rbb_match = rbb_re.match(sdc_path)
        if rbb_match:
            rbb_x = int(rbb_match.group(1))
            rbb_row = int(rbb_match.group(2))
            signal = rbb_match.group(3)
            if default_skip_signal(rbb_x, rbb_row, signal):
                stats['packed_default_skip'] += 1
                continue
            result = edge_mux_to_bitstream(rbb_x, rbb_row, signal)
            if result:
                word_idx, bit, inverted = result
                apply_bit(word_idx, bit, inverted, value)
                stats['packed_edge_mux'] += 1
                continue
            if edge_mux_is_template_default(rbb_x, rbb_row, signal, value):
                stats['packed_edge_mux'] += 1
                continue
        if rbb_match:
            rbb_x = int(rbb_match.group(1))
            rbb_row = int(rbb_match.group(2))
            signal = rbb_match.group(3)
            result = rbb_clk_sel_to_bitstream(rbb_x, rbb_row, signal)
            if result:
                for word_idx, bit, inverted in result:
                    apply_bit(word_idx, bit, inverted, value)
                stats['packed_rbb_clk'] += 1
                continue
        if rbb_match:
            rbb_x = int(rbb_match.group(1))
            rbb_row = int(rbb_match.group(2))
            signal = rbb_match.group(3)
            result = we_sel_to_bitstream(rbb_x, rbb_row, signal)
            if result:
                for word_idx, bit, inverted in result:
                    apply_bit(word_idx, bit, inverted, value)
                prefix = sdc_path[:-len(signal)]
                if signal == 'WE_SEL[0]' and (not any((sdc_data.get(f'{prefix}WE_SEL[{i}]') for i in range(3)))):
                    for word_idx, bit in memory_clb_logic_bits(rbb_x, rbb_row):
                        apply_bit(word_idx, bit, False, 0)
                stats['packed_we_sel'] += 1
                continue
        if rbb_match:
            rbb_x = int(rbb_match.group(1))
            rbb_row = int(rbb_match.group(2))
            signal = rbb_match.group(3)
            m = re.match('(AQ1|AMX|OAQ)_SEL_([ABCD])\\[(\\d+)\\]', signal)
            if m:
                field = m.group(1)
                slice_idx = 'ABCD'.index(m.group(2))
                fb = int(m.group(3))
                fn = {'AQ1': aq1_sel_to_bitstream, 'AMX': amx_sel_to_bitstream, 'OAQ': oaq_sel_to_bitstream}[field]
                result = fn(rbb_x, rbb_row, slice_idx, fb)
                if result is not None:
                    word_idx, bit, inverted = result
                    apply_bit(word_idx, bit, inverted, value)
                    stats['packed_slice_mux'] += 1
                    continue
                else:
                    stats['skipped_slice_mux_uncovered'] += 1
                    continue
        if rbb_match:
            rbb_x = int(rbb_match.group(1))
            rbb_row = int(rbb_match.group(2))
            signal = rbb_match.group(3)
            result = lut_ipt_sel_to_bitstream(rbb_x, rbb_row, signal)
            if result:
                word_idx, bit, inverted = result
                apply_bit(word_idx, bit, inverted, value)
                stats['packed_lut_ipt'] += 1
                continue
            if lut_ipt_sel_is_known_fixed_shape(rbb_x, rbb_row, signal, value, lut_ipt_values):
                stats['packed_lut_ipt'] += 1
                continue
        if rbb_match and row_formulas:
            if rbb_x not in (0, 31):
                formula = row_formulas.get(f'{rbb_row}:{signal}')
                if formula:
                    result = row_formula_to_bitstream(formula, rbb_x)
                    if result:
                        word_idx, bit, inverted = result
                        apply_bit(word_idx, bit, inverted, value)
                        stats['packed_row_formula'] += 1
                        continue
        if rbb_match:
            rbb_x = int(rbb_match.group(1))
            rbb_row = int(rbb_match.group(2))
            signal = rbb_match.group(3)
            result = interior_mux_to_bitstream(rbb_x, rbb_row, signal)
            if result:
                word_idx, bit, inverted = result
                apply_bit(word_idx, bit, inverted, value)
                stats['packed_interior_mux'] += 1
                continue
        bc_match = re.match('(RBB_(\\d+)_(\\d+))/BC\\[(\\d+)\\]', sdc_path)
        if bc_match:
            rbb_x = int(bc_match.group(2))
            rbb_row = int(bc_match.group(3))
            bc_idx = int(bc_match.group(4))
            result = bc_to_bitstream(rbb_x, rbb_row, bc_idx)
            if result:
                word_idx, bit, inverted = result
                apply_bit(word_idx, bit, inverted, value)
                stats['packed_formulaic'] += 1
                continue
        stats['unmapped'] += 1
        stats['unmapped_signals'].append(sdc_path)
    for (word_idx, bit, inverted), value in direct_nvm_overrides:
        apply_bit(word_idx, bit, inverted, value)
    if route_template_words is not None:
        for wi in range(min(len(words), len(route_template_words), len(template_words))):
            diff = route_template_words[wi] ^ template_words[wi]
            if diff:
                words[wi] = words[wi] & ~diff | route_template_words[wi] & diff
    if route_claims:
        for w, b, v in route_claims:
            if v:
                words[w] |= 1 << b
            else:
                words[w] &= ~(1 << b)
    for w, b, v in _CHIP_LEVEL_BASELINE_FIXUPS:
        if v:
            words[w] |= 1 << b
        else:
            words[w] &= ~(1 << b)
    if _sdc_uses_west_iob(sdc_data):
        words[68] &= ~(1 << 10)
    return (words, stats)
_RBB_MUX_SEL_RE = re.compile('^RBB_(\\d+)_(\\d+)/MUX_(\\w+)/(\\w+)$')

def _sdc_uses_west_iob(sdc_data) -> bool:
    for path, val in sdc_data.items():
        if val != 1:
            continue
        m = _RBB_MUX_SEL_RE.match(path)
        if not m:
            continue
        x = int(m.group(1))
        sel = m.group(4)
        if x in (0, 1) and sel in ('ASEL', 'BSEL', 'CSEL', 'DSEL', 'ESEL'):
            return True
    return False
_CHIP_LEVEL_BASELINE_FIXUPS = ((10933, 16, 1), (10988, 17, 1), (11032, 17, 1), (11043, 17, 1), (11076, 17, 1), (11098, 12, 1), (11120, 17, 1), (11131, 17, 1), (11164, 17, 0), (11208, 17, 1), (11208, 28, 1), (11219, 17, 1), (11252, 17, 1))

def verify_bitstream(packed_words, reference_path):
    ref_data = Path(reference_path).read_bytes()
    n_ref = len(ref_data) // 4
    ref_words = list(struct.unpack(f'<{n_ref}I', ref_data))
    n_match = 0
    n_mismatch = 0
    mismatches = []
    for i in range(min(len(packed_words), len(ref_words))):
        if packed_words[i] == ref_words[i]:
            n_match += 1
        else:
            n_mismatch += 1
            x, y, pos = word_to_xyp(i)
            diff = packed_words[i] ^ ref_words[i]
            mismatches.append({'word_idx': i, 'x': x, 'y': y, 'pos': pos, 'packed': packed_words[i], 'reference': ref_words[i], 'diff_bits': [b for b in range(32) if diff >> b & 1]})
    return (n_match, n_mismatch, mismatches)
_AXI_PERM_CACHE: list[int] | None = None
_AXI_PERM_PATH = DB / 'axi_perm.bin'
_AXI_BASELINE_BITS_CACHE: list[int] | None = None
_AXI_BASELINE_PATH = DB / 'axi_perm.baseline.bin'
_MCU_PREAMBLE_ZEROS = 1280
_MCU_SYNC_WORD = 2854420241
_MCU_FIXED_HEADER = bytes([0, 0, 0, 0, 34, 34, 34, 34, 34, 34, 34, 34, 34, 34, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])

def _load_axi_perm() -> list[int]:
    global _AXI_PERM_CACHE
    if _AXI_PERM_CACHE is not None:
        return _AXI_PERM_CACHE
    if not _AXI_PERM_PATH.exists():
        raise FileNotFoundError(f'AXI permutation table not found: {_AXI_PERM_PATH}\nRun tools/rebuild_perm.py to generate it.')
    data = _AXI_PERM_PATH.read_bytes()
    if data[:4] != b'AXIP':
        raise ValueError(f'{_AXI_PERM_PATH}: bad magic')
    n = struct.unpack_from('<I', data, 4)[0]
    _AXI_PERM_CACHE = list(struct.unpack_from(f'<{n}i', data, 8))
    return _AXI_PERM_CACHE

def _load_axi_baseline_bits() -> list[int]:
    global _AXI_BASELINE_BITS_CACHE
    if _AXI_BASELINE_BITS_CACHE is not None:
        return _AXI_BASELINE_BITS_CACHE
    if not _AXI_BASELINE_PATH.exists():
        raise FileNotFoundError(f'AXI baseline not found: {_AXI_BASELINE_PATH}\nRun tools/find_axi_perm.py or rebuild tools/axi_perm.baseline.bin.')
    data = _AXI_BASELINE_PATH.read_bytes()
    if len(data) != BITSTREAM_WORDS * 4:
        raise ValueError(f'{_AXI_BASELINE_PATH}: expected {BITSTREAM_WORDS * 4} bytes, got {len(data)}')
    bits = []
    for i in range(BITSTREAM_WORDS):
        w = struct.unpack_from('>I', data, i * 4)[0]
        for b in range(31, -1, -1):
            bits.append(w >> b & 1)
    _AXI_BASELINE_BITS_CACHE = bits
    return _AXI_BASELINE_BITS_CACHE

def raw_to_axi(raw_words: list[int]) -> list[int]:
    perm = _load_axi_perm()
    baseline_bits = _load_axi_baseline_bits()
    raw_bits = []
    for w in raw_words:
        w_be = struct.unpack('>I', struct.pack('<I', w))[0]
        for b in range(31, -1, -1):
            raw_bits.append(w_be >> b & 1)
    axi_words = []
    for word_idx in range(BITSTREAM_WORDS):
        w = 0
        for bit_idx in range(32):
            axi_i = word_idx * 32 + bit_idx
            raw_j = perm[axi_i]
            if raw_j != -1:
                w = w << 1 | raw_bits[raw_j]
            else:
                w = w << 1 | baseline_bits[axi_i]
        axi_words.append(w)
    return axi_words

def crc16(words: list[int]) -> int:
    r = 0
    for w in words:
        for b in range(32):
            r ^= w >> b & 1
            r = r >> 1 ^ 55109 if r & 1 else r >> 1
    return r

def mcu_header(sdc_data) -> bytes:
    header = bytearray(_MCU_FIXED_HEADER)
    for path, value in sdc_data.items():
        m = _HEADER_RE.match(path)
        if m:
            n = int(m.group(1)) - 192
            if not 0 <= n < 8 * len(header):
                raise ValueError(f'{path}: not a header bit (192..479)')
            header[n // 8] = header[n // 8] & ~(1 << n % 8) | value << n % 8
    return bytes(header)

def axi_to_mcu(axi_words: list[int], header: bytes=_MCU_FIXED_HEADER) -> bytes:
    blocks = [list(struct.unpack('<9I', header))]
    blocks += [axi_words[i:i + 11] for i in range(0, len(axi_words), 11)]
    out = bytearray(_MCU_PREAMBLE_ZEROS) + struct.pack('>I', _MCU_SYNC_WORD)
    for block in blocks:
        out += struct.pack(f'<{len(block) + 1}I', *block, crc16(block))
    return bytes(out)

def main():
    parser = argparse.ArgumentParser(description='SLG47910 bitstream packer: SDC to .bin', formatter_class=argparse.RawDescriptionHelpFormatter, epilog='Examples:\n  # Pack from PnR SDC output\n  python3 tools/pack.py pnr_output/EFLX_case_analysis_RBB.sdc -o bitstream.bin\n\n  # Also produce MCU-format bitstream (ready to flash over serial)\n  python3 tools/pack.py pnr_output/EFLX_case_analysis_RBB.sdc -o bitstream.bin \\\n      --mcu bitstream_mcu.bin\n\n  # Pack and verify against reference bitstream\n  python3 tools/pack.py pnr_output/EFLX_case_analysis_RBB.sdc -o bitstream.bin \\\n      --verify pnr_output/EFLX_bitstream.bin\n\n  # Use custom template bitstream\n  python3 tools/pack.py design.sdc -o out.bin --template custom_empty.bin\n')
    parser.add_argument('sdc', help='SDC file with set_case_analysis entries')
    parser.add_argument('-o', '--output', required=True, help='Output .bin file')
    parser.add_argument('--template', default=str(DEFAULT_TEMPLATE), help=f'Template bitstream (default: {DEFAULT_TEMPLATE.name})')
    parser.add_argument('--db', default=str(DEFAULT_DB), help='Mapping database directory')
    parser.add_argument('--route-template', metavar='PLACER.bin', help='Copy SM routing bits (pos 0-4) from placer bitstream')
    parser.add_argument('--verify', metavar='REF.bin', help='Verify against reference bitstream')
    parser.add_argument('--mcu', metavar='OUTPUT.bin', help='Also write the MCU image, with its check words (ready to flash)')
    parser.add_argument('--axi-log', metavar='OUTPUT.log', help='Write AXI-order words to log (one 8-digit hex per line, matches vendor EFLX_bitstream_AXI.log format)')
    parser.add_argument('-v', '--verbose', action='store_true', help='Show detailed output')
    args = parser.parse_args()
    template_data = Path(args.template).read_bytes()
    n_words = len(template_data) // 4
    template_words = list(struct.unpack(f'<{n_words}I', template_data))
    print(f'Template: {args.template} ({len(template_data)} bytes, {n_words} words)')
    db_dir = Path(args.db)
    db_mappings = {}
    row_formulas = {}
    if db_dir.exists():
        db_mappings = load_mapping_db(db_dir)
        row_formulas = load_row_formulas(db_dir)
        print(f'Database: {len(db_mappings)} per-instance mappings, {len(row_formulas)} row-type formulas from {db_dir}')
    route_template_words = None
    route_claims = None
    if args.route_template:
        rt_data = Path(args.route_template).read_bytes()
        rt_n = len(rt_data) // 4
        route_template_words = list(struct.unpack(f'<{rt_n}I', rt_data))
        print(f'Route template: {args.route_template} ({len(rt_data)} bytes)')
        claims_path = Path(str(args.route_template) + '.claims.json')
        if claims_path.is_file():
            with open(claims_path) as cf:
                doc = json.load(cf)
            route_claims = [tuple(t) for t in doc.get('clock_fanout', [])]
            print(f'Route claims:  {claims_path.name} ({len(route_claims)} entries)')
    sdc_data = parse_sdc(args.sdc)
    print(f'SDC: {args.sdc} ({len(sdc_data)} signals)')
    packed_words, stats = pack_bitstream(sdc_data, template_words, db_mappings, row_formulas, route_template_words, route_claims=route_claims)
    print(f'\nPacking results:')
    print(f"  Total SDC signals:    {stats['total_sdc']}")
    print(f"  Packed (per-inst DB): {stats['packed_db']}")
    print(f"  Packed (row formula): {stats['packed_row_formula']}")
    print(f"  Packed (CLB mux):     {stats['packed_interior_mux']}")
    print(f"  Packed (BC formula):  {stats['packed_formulaic']}")
    print(f"  Packed (CLK mux):     {stats['packed_clk']}")
    print(f"  Packed (direct raw):  {stats['packed_direct_nvm']}")
    print(f"  Packed (edge mux):    {stats['packed_edge_mux']}")
    print(f"  Packed (RBB CLK_SEL): {stats['packed_rbb_clk']}")
    print(f"  Packed (WE_SEL):      {stats['packed_we_sel']}")
    print(f"  Packed (slice mux):   {stats['packed_slice_mux']}")
    if stats['skipped_slice_mux_uncovered']:
        print(f"  Skipped (slice mux):  {stats['skipped_slice_mux_uncovered']}")
    print(f"  Packed (LUT_IPT):     {stats['packed_lut_ipt']}")
    print(f"  Skipped (default):    {stats['packed_default_skip']}")
    print(f"  Skipped complements:  {stats['skipped_complement']}")
    print(f"  Unmapped:             {stats['unmapped']}")
    if stats['route_words_copied']:
        print(f"  Route words copied:   {stats['route_words_copied']}")
    total_packed = stats['packed_formulaic'] + stats['packed_db'] + stats['packed_row_formula'] + stats['packed_interior_mux'] + stats['packed_clk'] + stats['packed_direct_nvm'] + stats['packed_edge_mux'] + stats['packed_rbb_clk'] + stats['packed_we_sel'] + stats['packed_slice_mux'] + stats['skipped_slice_mux_uncovered'] + stats['packed_lut_ipt'] + stats['packed_default_skip']
    effective = stats['total_sdc'] - stats['skipped_complement']
    if effective > 0:
        pct = 100.0 * total_packed / effective
        print(f'  Coverage:             {total_packed}/{effective} ({pct:.1f}%)')
    if args.verbose and stats['unmapped_signals']:
        print(f"\n  Unmapped signals ({stats['unmapped']}):")
        cats = defaultdict(list)
        for sig in stats['unmapped_signals']:
            if '/BC[' in sig:
                cats['BC'].append(sig)
            elif 'MUX_' in sig:
                cats['MUX'].append(sig)
            elif 'CLK_' in sig:
                cats['CLK'].append(sig)
            elif 'inst_SM' in sig:
                cats['switch_matrix'].append(sig)
            else:
                cats['other'].append(sig)
        for cat, sigs in sorted(cats.items()):
            print(f'    {cat}: {len(sigs)}')
            for s in sigs[:5]:
                print(f'      {s}')
            if len(sigs) > 5:
                print(f'      ... and {len(sigs) - 5} more')
    out_data = struct.pack(f'<{len(packed_words)}I', *packed_words)
    Path(args.output).write_bytes(out_data)
    print(f'\nOutput: {args.output} ({len(out_data)} bytes)')
    if args.mcu or args.axi_log:
        axi_words = raw_to_axi(packed_words)
        if args.axi_log:
            lines = []
            for i, w in enumerate(axi_words):
                lines.append(f'{w:08x}\n')
                if i % 11 == 10:
                    lines.append('\n')
            Path(args.axi_log).write_text(''.join(lines))
            print(f'AXI log:    {args.axi_log} ({len(axi_words)} words)')
        if args.mcu:
            mcu_data = axi_to_mcu(axi_words, mcu_header(parse_sdc(args.sdc)))
            Path(args.mcu).write_bytes(mcu_data)
            print(f'MCU format: {args.mcu} ({len(mcu_data)} bytes)')
    if args.verify:
        print(f'\nVerifying against: {args.verify}')
        n_match, n_mismatch, mismatches = verify_bitstream(packed_words, args.verify)
        print(f'  Words matching:     {n_match}/{n_match + n_mismatch}')
        print(f'  Words mismatching:  {n_mismatch}')
        if mismatches:
            total_diff_bits = sum((len(m['diff_bits']) for m in mismatches))
            print(f'  Total differing bits: {total_diff_bits}')
            if args.verbose:
                print(f'\n  First {min(20, len(mismatches))} mismatches:')
                for m in mismatches[:20]:
                    print(f"    word {m['word_idx']:5d} (X={m['x']:2d}, Y={m['y']:2d}, pos={m['pos']:2d}): packed=0x{m['packed']:08X} ref=0x{m['reference']:08X} diff_bits={m['diff_bits']}")
            if n_mismatch == 0:
                print('  PERFECT MATCH!')
                return 0
            else:
                print(f'  MISMATCH: {n_mismatch} words differ')
                return 1
        else:
            print('  PERFECT MATCH!')
            return 0
    return 0
if __name__ == '__main__':
    sys.exit(main())
