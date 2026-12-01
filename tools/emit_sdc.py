#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
import json
import sys
import argparse
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from bitgen import coords
from bitgen.database import DB
_L1_SX_TO_L0 = {0: 2, 1: 3, 2: 10, 3: 11}

def site_to_rbb(sx, sy, site_type='L0'):
    if site_type == 'L1':
        sx = _L1_SX_TO_L0[sx]
    return (3 * sy + 1, 2 * sx + 2)

def dedicated_pin(sl, k):
    assert 0 <= k <= 3
    return sl * 6 + k
SLICE_LETTER = ['A', 'B', 'C', 'D']

class UnsupportedBackendFeature(RuntimeError):
    pass

def warn(msg):
    print(f'WARNING: {msg}', file=sys.stderr)

_DISTRAM_SPECS = {
    'RAM32X1S':  (1, 0, (3,),          {3: 0}),
    'RAM64X1S':  (2, 0, (2, 3),        {2: 0, 3: 1}),
    'RAM128X1S': (3, 0, (0, 1, 2, 3),  {0: 0, 1: 1, 2: 2, 3: 3}),
    'RAM32X1D':  (1, 8, (2, 3),        {2: 0, 3: 0}),
    'RAM64X1D':  (2, 4, (0, 1, 2, 3),  {0: 0, 1: 1, 2: 0, 3: 1}),
}
_LUT_ON_BITS = (
    ((0, 0, 6, 25), (0, 1, 10, 22)),
    ((1, 0, 6, 25), (1, 1, 10, 22)),
    ((1, 2, 6, 25), (1, 1, 10, 29)),
    ((0, 2, 6, 25), (0, 1, 10, 29)),
)
_RAM_XOR_TILE = ((0, 0), (1, 0), (1, 2), (0, 2))


def emit_distram_rbb(f, prefix, rbb_x, rbb_y, ram, lands, clock_sources):
    rt = ram['ram_type']
    if rt not in _DISTRAM_SPECS:
        raise UnsupportedBackendFeature(f'{prefix}: unsupported distributed RAM type {rt!r}')
    if rbb_y not in (6, 8, 22, 24):
        raise UnsupportedBackendFeature(f'{prefix}: distributed RAM {rt} placed on non-memory row {rbb_y}')
    ram_mode, lut_ipt_sel, active, init_slices = _DISTRAM_SPECS[rt]
    sx, sy = int(ram['sx']), int(ram['sy'])
    m5_pins = ram['m5_pins']
    xi_pins = ram['xi_pins']
    xi_inv = ram.get('xi_inverted', [0, 0, 0, 0])

    def ch_mask(pin):
        return 1 << lands[sx, sy, pin] if pin >= 0 else 1

    for sl in range(4):
        letter = SLICE_LETTER[sl]
        emit_mux_sel(f, prefix, f'MUX_{letter}5', ch_mask(m5_pins[sl]), 4)
        if rt == 'RAM64X1S' and sl in (2, 3):
            m6 = ch_mask(xi_pins[2])
        elif rt == 'RAM128X1S':
            m6 = ch_mask(xi_pins[2])
        elif rt == 'RAM64X1D':
            m6 = ch_mask(xi_pins[0] if sl in (0, 1) else xi_pins[2])
        else:
            m6 = 1
        emit_mux_sel(f, prefix, f'MUX_{letter}6', m6, 4)
        f.write(f'set_case_analysis 0 {prefix}/{letter}6_TIE\n')
        if xi_pins[sl] >= 0:
            emit_mux_sel_with_xor(f, prefix, f'MUX_{letter}I', 1 << lands[sx, sy, xi_pins[sl]], int(xi_inv[sl]), 5)
        else:
            emit_mux_sel_with_xor(f, prefix, f'MUX_{letter}I', 16, 1, 5)

    emit_mux_sel_with_xor(f, prefix, 'MUX_CE', 16, 0, 5)
    f.write(f'set_case_analysis 0 {prefix}/MUX_CE/CIN\n')
    emit_mux_sel_with_xor(f, prefix, 'MUX_SR', 1, 1, 5)
    f.write(f'set_case_analysis 0 {prefix}/QasyncSRen\n')
    f.write(f'set_case_analysis 0 {prefix}/OQasyncSRen\n')

    init_raw = ram.get('init', 0)
    init_val = int(init_raw, 0) if isinstance(init_raw, str) else int(init_raw)
    for sl in range(4):
        if sl in init_slices:
            chunk = ((init_val >> (32 * init_slices[sl])) & 0xFFFFFFFF) << 32
        else:
            chunk = 0
        for bit in range(64):
            bc_idx = (3 - sl) * 64 + bit
            f.write(f'set_case_analysis {chunk >> bit & 1} {prefix}/BC[{bc_idx}]\n')

    we_sel = lands[sx, sy, ram['we_pin']]
    for bit in range(3):
        f.write(f'set_case_analysis {we_sel >> bit & 1} {prefix}/WE_SEL[{bit}]\n')
    for bit in range(5):
        f.write(f'set_case_analysis {lut_ipt_sel >> bit & 1} {prefix}/LUT_IPT_SEL[{bit}]\n')

    clk_sel = int(ram.get('clk_domain', 0))
    if clk_sel == 1 and 1 not in clock_sources:
        raise UnsupportedBackendFeature(f'{prefix}: Clock_1 selected but no dedicated N1 clock source is constrained')
    f.write(f'set_case_analysis {clk_sel} {prefix}/CLK_SEL\n')

    # Direct RBB6M configuration bits (RAM_MODE, LUT_ON, WE_TIE, !WE_TIE, WEpol, XOR[4:0])
    emit_direct_nvm_bit(f, *_word_bit(rbb_y, rbb_x + 1, 4, 30), ram_mode & 1)
    emit_direct_nvm_bit(f, *_word_bit(rbb_y, rbb_x + 1, 4, 31), (ram_mode >> 1) & 1)
    for sl in range(4):
        lut_on = 0 if sl in active else 1
        for dx, dy, bl, wl in _LUT_ON_BITS[sl]:
            emit_direct_nvm_bit(f, *_word_bit(rbb_y + dx, rbb_x + dy, bl, wl), lut_on)
    emit_direct_nvm_bit(f, *_word_bit(rbb_y + 1, rbb_x + 1, 4, 30), 1)
    emit_direct_nvm_bit(f, *_word_bit(rbb_y + 1, rbb_x + 0, 9, 29), 0)
    emit_direct_nvm_bit(f, *_word_bit(rbb_y + 1, rbb_x + 0, 10, 30), 0)
    emit_direct_nvm_bit(f, *_word_bit(rbb_y + 1, rbb_x + 1, 4, 29), int(ram.get('we_pol', 1)))
    xor_mat = ram.get('xor', [[0] * 5 for _ in range(4)])
    for sl in range(4):
        dx, dy = _RAM_XOR_TILE[sl]
        for k in range(5):
            val = int(xor_mat[sl][k]) if sl in active else 0
            emit_direct_nvm_bit(f, *_word_bit(rbb_y + dx, rbb_x + dy, 4, 26 + k), val)


def is_sitewide_ram32x1d(ram):
    return ram.get('ram_type') == 'RAM32X1D' and ram.get('layout') == 'rbb6m_single'

def is_native_ram32m_half(ram):
    return ram.get('ram_type') == 'RAM32M' and ram.get('layout') == 'ram32m_native_half'

def emit_sitewide_ram32x1d_muxes(f, prefix):
    emit_mux_sel(f, prefix, 'MUX_A5', 2, 4)
    emit_mux_sel(f, prefix, 'MUX_B5', 2, 4)
    emit_mux_sel(f, prefix, 'MUX_C5', 4, 4)
    emit_mux_sel(f, prefix, 'MUX_D5', 1, 4)
    for letter in SLICE_LETTER:
        emit_mux_sel(f, prefix, f'MUX_{letter}6', 1, 4)
    emit_mux_sel_with_xor(f, prefix, 'MUX_AI', 16, 1, 5)
    emit_mux_sel_with_xor(f, prefix, 'MUX_BI', 16, 1, 5)
    emit_mux_sel_with_xor(f, prefix, 'MUX_CI', 2, 0, 5)
    emit_mux_sel_with_xor(f, prefix, 'MUX_DI', 2, 0, 5)
    emit_mux_sel_with_xor(f, prefix, 'MUX_CE', 1, 0, 5)
    emit_mux_sel_with_xor(f, prefix, 'MUX_SR', 1, 0, 5)

def derive_ram32x1d_bc(ram, lut_slices):
    bc = 0
    for sl in (0, 1):
        lut = lut_slices.get(sl)
        if lut is not None:
            perm, _, _ = assign_pins(sl, lut['pins'])
            chunk = permute_init(lut['init'], perm)
        else:
            chunk = 4294967295 << 32
        bc |= chunk << 128 + (1 - sl) * 64
    init = int(ram.get('init', 0)) & 4294967295
    ram_init_chunk = 0
    if init & 1:
        ram_init_chunk |= 1431655765
    if init & 2:
        ram_init_chunk |= 2863311530
    bc |= ram_init_chunk << 32
    bc |= ram_init_chunk << 96
    return bc
SITEWIDE_RAM32X1D_LUT_IPT_SEL = 8
_CLOCK_MUX_DEFAULTS = {8: [0, 0, 0, 0], 9: [0, 1, 1, 0]}
_CLOCK_SOURCE_MUX_BITS = {('W0', 0): (8, [0, 0, 0, 0]), ('W0', 1): (9, [0, 0, 0, 0]), ('W1', 0): (8, [1, 0, 0, 0]), ('N0', 0): (8, [0, 0, 1, 0]), ('N1', 1): (9, [1, 0, 1, 0]), ('E0', 1): (9, [0, 1, 1, 0]), ('E1', 1): (9, [1, 1, 1, 0])}
_CLOCK_INPUT_CODE = {token: bits for (token, _), (_, bits) in _CLOCK_SOURCE_MUX_BITS.items()}
_E0_CLOCK_BITS = [(15, 13, 6, 25), (16, 13, 6, 25), (15, 14, 4, 26), (16, 14, 4, 26), (15, 15, 6, 25), (16, 15, 6, 25), (15, 17, 4, 26), (16, 17, 4, 26)]
_OSC_CTRL_EN_BITS = [(13, 13, 0)]
_EAST_PAD_ENABLE_TILE = {4: (4, 9), 5: (5, 9), 6: (6, 9), 8: (8, 9), 9: (8, 10), 22: (22, 9), 23: (22, 10), 24: (24, 9), 25: (24, 10), 26: (26, 9), 27: (27, 9)}

def _word_bit(x, y, bl, wl):
    return coords.trace_to_word_bit(x, y, bl, wl)
_SITEWIDE_RAM32X1D_WE_BY_WA_INDEX = {0: 3, 1: 2, 2: 1, 3: 3, 4: 1}
_SITEWIDE_RAM32X1D_WE_BY_DPRA_INDEX = {3: 1}
_SITEWIDE_RAM32X1D_WE_BY_INDEPENDENT_PIN = {23: 1, 6: 2, 9: 3}

def derive_sitewide_ram32x1d_we_sel(ram):
    we_net = ram.get('we_net', '')
    if not we_net:
        return 1
    d_net = ram.get('d_net', '')
    if d_net and d_net == we_net:
        return 0
    for idx, net in enumerate(ram.get('wa_nets', [])):
        if net and net == we_net:
            value = _SITEWIDE_RAM32X1D_WE_BY_WA_INDEX.get(idx)
            if value is None:
                raise UnsupportedBackendFeature(f'site-wide RAM32X1D WE alias on WA{idx} is not yet modeled')
            return value
    for idx, net in enumerate(ram.get('dpra_nets', [])):
        if net and net == we_net:
            value = _SITEWIDE_RAM32X1D_WE_BY_DPRA_INDEX.get(idx)
            if value is None:
                raise UnsupportedBackendFeature(f'site-wide RAM32X1D WE alias on DPRA{idx} is not yet modeled')
            return value
    we_pin = ram.get('we_pin', -1)
    value = _SITEWIDE_RAM32X1D_WE_BY_INDEPENDENT_PIN.get(we_pin)
    if value is None:
        raise UnsupportedBackendFeature(f'site-wide RAM32X1D independent WE on site pin {we_pin} is not yet modeled')
    return value

def derive_sitewide_ram32x1d_lut_ipt_sel(ram):
    del ram
    return SITEWIDE_RAM32X1D_LUT_IPT_SEL

def derive_sitewide_ram32x1d_clk_sel(ram):
    domain = int(ram.get('clk_domain', 0))
    if domain not in (0, 1):
        raise UnsupportedBackendFeature(f'site-wide RAM32X1D uses unsupported clock domain {domain}')
    return domain

def validate_sitewide_ram32x1d(ram, prefix):
    init = int(ram.get('init', 0)) & 4294967295
    if init & ~3:
        raise UnsupportedBackendFeature(f'{prefix}: site-wide RAM32X1D INIT=0x{init:08X} uses INIT[31:2], but the vendor-observed single-RBB mode only preserves INIT[1:0]')

def validate_native_ram32m_site(ram_slices, lut_slices, ff_slices, prefix):
    if len(ram_slices) != 4:
        raise UnsupportedBackendFeature(f'{prefix}: native RAM32M half must occupy all four slice RAM bels')
    if lut_slices:
        raise UnsupportedBackendFeature(f'{prefix}: native RAM32M half cannot share its RBB with LUT cells')
    if ff_slices:
        raise UnsupportedBackendFeature(f'{prefix}: native RAM32M half cannot share its RBB with FF cells')
    groups = {ram.get('ram32m_group', '') for ram in ram_slices.values()}
    if len(groups) != 1 or '' in groups:
        raise UnsupportedBackendFeature(f'{prefix}: native RAM32M half has inconsistent grouping metadata')
    bitplanes = {int(ram.get('ram32m_bitplane', -1)) for ram in ram_slices.values()}
    if len(bitplanes) != 1 or next(iter(bitplanes)) not in (0, 1):
        raise UnsupportedBackendFeature(f'{prefix}: native RAM32M half has inconsistent bitplane metadata')

def permute_init(init, perm):
    new_init = 0
    for addr in range(64):
        log_addr = 0
        for bit in range(6):
            if addr >> bit & 1:
                for logical in perm[bit] if isinstance(perm[bit], tuple) else (perm[bit],):
                    if logical >= 0:
                        log_addr |= 1 << logical
        if init >> log_addr & 1:
            new_init |= 1 << addr
    return new_init

def assign_pins(sl, pins):
    ded_pins = set((dedicated_pin(sl, k) for k in range(4)))
    on_dedicated = []
    on_nondedicated = []
    for k in range(6):
        if pins[k] < 0:
            continue
        pin = pins[k]
        if pin in ded_pins:
            ded_slot = pin - sl * 6
            on_dedicated.append((k, pin, ded_slot))
        else:
            on_nondedicated.append((k, pin))
    perm = [-1] * 6
    for log_k, pin, ded_slot in on_dedicated:
        perm[ded_slot] = log_k if perm[ded_slot] == -1 else (perm[ded_slot] if isinstance(perm[ded_slot], tuple) else (perm[ded_slot],)) + (log_k,)
    mux5_pin = -1
    mux6_pin = -1
    for log_k, pin in on_nondedicated:
        if pin % 6 == 4 and mux5_pin < 0:
            perm[4], mux5_pin = (log_k, pin)
        elif pin % 6 == 5 and mux6_pin < 0:
            perm[5], mux6_pin = (log_k, pin)
        else:
            raise UnsupportedBackendFeature(f'slice {SLICE_LETTER[sl]}: input on pin {pin} has no way into its LUT')
    return (perm, mux5_pin, mux6_pin)

def emit_mux_sel(f, prefix, mux_name, value, n_bits=4):
    sel_names = ['ASEL', 'BSEL', 'CSEL', 'DSEL', 'ESEL']
    for i in range(n_bits):
        bit = value >> i & 1
        f.write(f'set_case_analysis {bit} {prefix}/{mux_name}/{sel_names[i]}\n')
        f.write(f'set_case_analysis {1 - bit} {prefix}/{mux_name}/{sel_names[i]}b\n')

def emit_mux_sel_with_xor(f, prefix, mux_name, value, xor_val=0, n_bits=5):
    emit_mux_sel(f, prefix, mux_name, value, n_bits)
    f.write(f'set_case_analysis {xor_val} {prefix}/{mux_name}/XOR\n')
    f.write(f'set_case_analysis {1 - xor_val} {prefix}/{mux_name}/XORb\n')

def emit_direct_nvm_bit(f, reg, bit, value):
    if reg < 15:
        f.write(f'set_case_analysis {value} TILE_00/NVM_R{reg}_B{bit}\n')
    else:
        f.write(f'set_case_analysis {value} TILE_00/RAW_W{reg}_B{bit}\n')
_WEST_PAD_TILE = {6: (6, 9), 7: (6, 10), 8: (8, 9), 9: (8, 10), 10: (10, 9), 12: (12, 9), 22: (22, 9), 23: (22, 10), 24: (24, 9), 25: (24, 10)}

def input_bits(row, col, k, bram=False):
    wl = 16 if k == 0 else 17 if row % 3 == 1 else 23
    if bram:
        return [(*_word_bit(col, row, 9, wl), 0)]
    tiles = _WEST_PAD_TILE if row == 0 else _EAST_PAD_ENABLE_TILE if row == 31 else {}
    if col not in tiles:
        raise UnsupportedBackendFeature(f'input {k} of pad RBB_{row}_{col} is not RE-backed')
    tile, bl = tiles[col]
    return [(*_word_bit(tile, row, bl, wl), 0)]
_TEMPLATE = None

def _template_bit(x, y, bl, wl):
    global _TEMPLATE
    if _TEMPLATE is None:
        import struct
        _TEMPLATE = struct.unpack('<11264I', (DB / 'template.bin').read_bytes())
    word, bit = _word_bit(x, y, bl, wl)
    return _TEMPLATE[word] >> bit & 1

def held_control_bits(held):
    x, y, out, value = (int(held[k]) for k in ('x', 'y', 'out', 'value'))
    where = (x, y, 9, 6 if out == 0 else 14 if y % 3 == 1 else 13)
    # RBB_31_0 (0, 31) is zeroed in template.bin; _CHIP_LEVEL_BASELINE_FIXUPS sets its idle polarity bit to 1.
    base = 1 if (x, y) == (0, 31) else _template_bit(*where)
    return [(*_word_bit(x, y, 8 - out, 1), 0), (*_word_bit(*where), base ^ value)]

def control_pad(iob):
    gx, gy = (int(iob['gx']), int(iob['gy']))
    branches = [int(iob.get('pad_in_d0_branch', -1)) if iob.get('net') else -1, int(iob.get('oe_d0_branch', -1)) if iob.get('oe_net') else -1]
    # Prefer same-row branches (0, 2) for unused/held outputs so their idle D0 polarity matches the pad's row in template.bin.
    free = next(b for b in (0, 2, 1, 3) if b not in branches)
    muxes = {'MUX_O0': 1 << (branches[0] if branches[0] >= 0 else free), 'MUX_O1': 1 << (branches[1] if branches[1] >= 0 else free), 'MUX_CE': 1 << free, 'MUX_SR': 1 << free}
    bits = []
    for out in (0, 1):
        if branches[out] >= 0:
            bits.append((*_word_bit(gy, gx, 8 - out, 1), 0))
            bits.append((*_word_bit(gy, gx, 9, 6 if out == 0 else 14 if gx % 3 == 1 else 13), 1))
    return (muxes, bits)

def derive_edge_iob_output_muxes(iob):
    gx = int(iob.get('gx', -1))
    gy = int(iob.get('gy', -1))
    if gx not in (0, 31):
        raise UnsupportedBackendFeature(f'IOB at ({gx},{gy}) is no row-0 or row-31 pad')
    data_branch = int(iob.get('pad_in_d0_branch', -1))
    if data_branch < 0:
        raise UnsupportedBackendFeature(f'IOB at ({gx},{gy}) has no pad_in_d0_branch in placement')
    oe_branch = int(iob.get('oe_d0_branch', -1)) if iob.get('oe_net') else -1
    shared = 1 << min(set(range(4)) - {data_branch, oe_branch})
    return (1 << data_branch, 1 << oe_branch if oe_branch >= 0 else shared, shared)

def derive_edge_iob_output_nvm_bits(iob):
    key = (int(iob.get('gx', -1)), int(iob.get('gy', -1)))
    gx, gy = key
    tiles = _EAST_PAD_ENABLE_TILE if gx == 31 else _WEST_PAD_TILE if gx == 0 and gy != 25 else {}
    if gy in tiles:
        et, ebl = tiles[gy]
        shared = derive_edge_iob_output_muxes(iob)[2]
        shift = int(gx % 3 == 1)
        driven_oe = bool(iob.get('oe_net'))
        if driven_oe:
            # O1 is driven by a pad-only LUT (non-inverting wl=13+shift=1, template default).
            # SR and CE rest on `shared`: branches A(1)/C(4) match template; B(2)/D(8) invert.
            lane4 = [(21 + shift, 1), (30, 0)] if shared in (2, 8) else []
        else:
            if shared not in (1, 2):
                raise UnsupportedBackendFeature(f'output at ({gx},{gy}): unexpected idle branch {shared}')
            lane4 = [(13 + shift, 0)] if shared == 1 else [(21 + shift, 1), (30, 0)]
            if gx == 0 and shared != 1:
                lane4.append((13, 0))
        return [(*_word_bit(gy, gx, 7, 1), int(driven_oe)), (*_word_bit(gy, gx, 8, 1), 1), (*_word_bit(gy, gx, 4, 26), int(iob['domain'])), (*_word_bit(et, gx, ebl, 25), 0)] + [(*_word_bit(et, gx, ebl, wl), v) for wl, v in lane4]
    if gx == 31:
        raise UnsupportedBackendFeature(f'east-edge output at (31,{gy}) is not RE-backed (GPIO8-18 are)')
    return _OSC_CTRL_EN_BITS if key == (0, 25) else []

def ff_is_set_type(ff_type):
    return ff_type in ('FDSE', 'FDPE')

def validate_ff(ff, prefix):
    ff_type = ff.get('ff_type') or 'FDRE'
    if ff_type not in ('FDRE', 'FDSE', 'FDCE', 'FDPE'):
        raise UnsupportedBackendFeature(f'{prefix}: unknown FF type {ff_type}')
    if ff.get('is_c_inverted', 0):
        raise UnsupportedBackendFeature(f'{prefix}: IS_C_INVERTED is not supported; vendor RE shows the fabric FFs ignore per-FF clock inversion')
    if int(ff.get('init', 0)) != 0 and (not ff_is_set_type(ff_type)):
        raise UnsupportedBackendFeature(f'{prefix}: {ff_type} INIT=1: a clearing flip-flop starts at 0')

def resolve_shared_ff_control(ffs, prefix, pin_key, net_key, default_pin, mux_name):
    if not ffs:
        return default_pin
    pins = sorted({ff.get(pin_key, -1) for ff in ffs if ff.get(pin_key, -1) >= 0})
    nets = sorted({ff.get(net_key, '') for ff in ffs if ff.get(net_key)})
    if len(pins) > 1:
        raise UnsupportedBackendFeature(f'{prefix}: conflicting shared {mux_name} selections {pins} across slices')
    if len(nets) > 1:
        raise UnsupportedBackendFeature(f'{prefix}: conflicting shared {mux_name} nets {nets} across slices')
    if nets == ['$PACKER_VCC'] and mux_name == 'MUX_CE':
        return 16
    if nets == ['$PACKER_GND'] and mux_name == 'MUX_SR':
        return 1
    pin = pins[0] if pins else default_pin
    return pin

def collect_clock_sources(placement):
    sources = {}
    for clock in placement.get('clocks', []):
        token = clock.get('token', '')
        if not token:
            continue
        domain = int(clock.get('domain', 0))
        if (token, domain) not in _CLOCK_SOURCE_MUX_BITS:
            raise UnsupportedBackendFeature(f'clock source {token!r} on domain {domain} is not known')
        current = sources.get(domain)
        if current is not None:
            same_net = current.get('net', '') == clock.get('net', '')
            same_token = current.get('token', '') == token
            if not (same_net and same_token):
                raise UnsupportedBackendFeature(f"multiple dedicated clock sources target Clock_{domain}: {current.get('token', '')} and {token}")
            continue
        sources[domain] = clock
    return sources

def resolve_shared_clock_domain(clk_items, prefix):
    if not clk_items:
        return 0
    domains = sorted({int(item.get('clk_domain', 0)) for item in clk_items})
    nets = sorted({item.get('clk_net', '') for item in clk_items if item.get('clk_net')})
    if len(domains) > 1:
        raise UnsupportedBackendFeature(f'{prefix}: conflicting shared clock domains {domains} across slices')
    if len(nets) > 1:
        raise UnsupportedBackendFeature(f'{prefix}: conflicting shared CLK nets {nets} across slices')
    domain = domains[0] if domains else 0
    if domain not in (0, 1):
        raise UnsupportedBackendFeature(f'{prefix}: unsupported clock domain {domain}')
    return domain

def emit_sdc(placement, out_file):
    with open(out_file, 'w') as f:
        clock_sources = collect_clock_sources(placement)
        used_rbbs = {}

        def ensure_rbb(sx, sy, site_type='L0'):
            rbb_x, rbb_y = site_to_rbb(sx, sy, site_type)
            key = (rbb_x, rbb_y)
            if key not in used_rbbs:
                used_rbbs[key] = {'luts': {}, 'ffs': {}, 'offs': {}, 'rams': {}}
            return key

        def _is_constant_driver_lut(lut):
            name = lut.get('name', '')
            return name in ('$PACKER_VCC_DRV', '$PACKER_GND_DRV')
        for lut in placement['luts']:
            if _is_constant_driver_lut(lut):
                continue
            key = ensure_rbb(lut['sx'], lut['sy'], lut.get('site_type', 'L0'))
            used_rbbs[key]['luts'][lut['slice']] = lut
        for ff in placement.get('ffs', []):
            key = ensure_rbb(ff['sx'], ff['sy'], ff.get('site_type', 'L0'))
            used_rbbs[key]['offs' if ff.get('slot') == 'OXQ' else 'ffs'][ff['slice']] = ff
        for ram in placement.get('rams', []):
            key = ensure_rbb(ram['sx'], ram['sy'], ram.get('site_type', 'L0'))
            if 'slice' in ram:
                used_rbbs[key]['rams'][ram['slice']] = ram
            else:
                used_rbbs[key]['distram'] = ram
        carries = {}
        for c in placement.get('carries', []):
            carries.setdefault(ensure_rbb(c['sx'], c['sy']), {})[c['slice']] = c
        muxfs = {}
        for m in placement.get('muxfs', []):
            muxfs.setdefault(ensure_rbb(m['sx'], m['sy']), {})[m['slice']] = m
        slice_muxes_by_rbb = {}
        for entry in placement.get('slice_muxes', []):
            sx = int(entry['sx'])
            sy = int(entry['sy'])
            site_type = entry.get('site_type', 'L0')
            rx, ry = site_to_rbb(sx, sy, site_type)
            slice_muxes_by_rbb.setdefault((rx, ry), {})[int(entry['slice'])] = entry
        native_ram32m_groups = {}
        for ram in placement.get('rams', []):
            if not is_native_ram32m_half(ram):
                continue
            group = ram.get('ram32m_group', '')
            native_ram32m_groups.setdefault(group, []).append(ram)
        for group, rams in native_ram32m_groups.items():
            if not group:
                raise UnsupportedBackendFeature('native RAM32M placement is missing ram32m_group metadata')
            if len(rams) != 8:
                raise UnsupportedBackendFeature(f'RAM32M group {group!r} exports {len(rams)} slice cells, expected 8')
            coords_by_bitplane = {}
            for bitplane in (0, 1):
                halves = {(int(r['sx']), int(r['sy'])) for r in rams if int(r.get('ram32m_bitplane', -1)) == bitplane}
                if len(halves) != 1:
                    raise UnsupportedBackendFeature(f'RAM32M group {group!r} does not collapse to one site per bitplane')
                coords_by_bitplane[bitplane] = next(iter(halves))
            sx0, sy0 = coords_by_bitplane[0]
            sx1, sy1 = coords_by_bitplane[1]
            if sx0 != sx1 or sy1 != sy0 + 1:
                raise UnsupportedBackendFeature(f'RAM32M group {group!r} is not placed as adjacent horizontal L1 halves')
        mux_bits = {mux_idx: [0, 1, 1, 0] for mux_idx in range(10)}
        mux_bits[8] = _CLOCK_MUX_DEFAULTS[8][:]
        mux_bits[9] = _CLOCK_MUX_DEFAULTS[9][:]
        for clock in clock_sources.values():
            mux_idx, bits = _CLOCK_SOURCE_MUX_BITS[clock['token'], int(clock.get('domain', 0))]
            mux_bits[mux_idx] = bits[:]
            if clock['token'] == 'E0':
                for mux in range(8):
                    mux_bits[mux][0] = 1
                for where in _E0_CLOCK_BITS:
                    emit_direct_nvm_bit(f, *_word_bit(*where), 1)
        for bram_clock in placement.get('bram_clocks', []):
            mux_bits[int(bram_clock['mux'])] = _CLOCK_INPUT_CODE[bram_clock['token']][:]
        for mux_idx in range(10):
            bits = mux_bits[mux_idx]
            for sel_bit in range(4):
                f.write(f'set_case_analysis {bits[sel_bit]} TILE_00/CLK_{mux_idx}_{sel_bit}_SEL\n')
        f.write('set_case_analysis 0 TILE_00/CLK_9_INV\n')
        MEMORY_CLB_ROWS = {6, 8, 22, 24}
        for rbb_x, rbb_y in sorted(used_rbbs.keys()):
            prefix = f'TILE_00/RBB_{rbb_x}_{rbb_y}'
            distram = used_rbbs[rbb_x, rbb_y].get('distram')
            if distram is not None:
                emit_distram_rbb(f, prefix, rbb_x, rbb_y, distram, placement.get('control_lands', {}), clock_sources)
                sm_entries = slice_muxes_by_rbb.get((rbb_x, rbb_y), {})
                for sl in range(4):
                    entry = sm_entries.get(sl, {})
                    letter = SLICE_LETTER[sl]
                    oaq_sel = int(entry.get('oaq_sel', 2))
                    amx_sel = int(entry.get('amx_sel', 1 if sl == 3 else 2))
                    aq1_sel = int(entry.get('aq1_sel', 16 if sl == 3 else 32))
                    for name, value, nbits in (('OAQ_SEL', oaq_sel, 3), ('AMX_SEL', amx_sel, 4 if sl == 3 else 5), ('AQ1_SEL', aq1_sel, 5 if sl == 3 else 6)):
                        for fb in range(nbits):
                            f.write(f'set_case_analysis {value >> fb & 1} {prefix}/{name}_{letter}[{fb}]\n')
                for k in range(2):
                    f.write(f'set_case_analysis 0 {prefix}/CIN_SEL[{k}]\n')
                if rbb_x % 6 == 1:
                    emit_direct_nvm_bit(f, *_word_bit(rbb_y + 1, rbb_x + 1, 10, 31), 0)
                continue
            lut_slices = used_rbbs[rbb_x, rbb_y]['luts']
            ff_slices = used_rbbs[rbb_x, rbb_y]['ffs']
            off_slices = used_rbbs[rbb_x, rbb_y]['offs']
            site_ffs = list(ff_slices.values()) + list(off_slices.values())
            ram_slices = used_rbbs[rbb_x, rbb_y]['rams']
            is_memory_clb = rbb_y in MEMORY_CLB_ROWS
            sitewide_rams = [ram for ram in ram_slices.values() if is_sitewide_ram32x1d(ram)]
            sitewide_ram = sitewide_rams[0] if sitewide_rams else None
            native_ram32m_rams = [ram for ram in ram_slices.values() if is_native_ram32m_half(ram)]
            if len(sitewide_rams) > 1:
                raise UnsupportedBackendFeature(f'{prefix}: multiple site-wide RAM32X1D placements in one RBB are not legal')
            if sitewide_ram is not None and len(ram_slices) != 1:
                raise UnsupportedBackendFeature(f'{prefix}: mixed site-wide RAM32X1D and slice-local RAM/SRL placement is not supported')
            if sitewide_ram is not None and any((sl not in (0, 1) for sl in lut_slices)):
                raise UnsupportedBackendFeature(f'{prefix}: site-wide RAM32X1D only supports colocated helper LUTs on slices A/B')
            if sitewide_ram is not None and ff_slices:
                raise UnsupportedBackendFeature(f'{prefix}: site-wide RAM32X1D unexpectedly shares an RBB with FF cells')
            if sitewide_ram is not None:
                validate_sitewide_ram32x1d(sitewide_ram, prefix)
            if native_ram32m_rams:
                if len(native_ram32m_rams) != len(ram_slices):
                    raise UnsupportedBackendFeature(f'{prefix}: native RAM32M half cannot mix with other RAM/SRL placements')
                validate_native_ram32m_site(ram_slices, lut_slices, ff_slices, prefix)
            for ff in site_ffs:
                validate_ff(ff, prefix)
            sr_xor = 1
            if sitewide_ram is not None:
                emit_sitewide_ram32x1d_muxes(f, prefix)
            else:
                for sl in range(4):
                    letter = SLICE_LETTER[sl]
                    lut = lut_slices.get(sl)
                    ram = ram_slices.get(sl)
                    is_carry = lut is not None and lut.get('carry_mode', False)
                    if ram is not None:
                        pins = ram['pins']
                        init = ram['init']
                        perm, mux5_pin, mux6_pin = assign_pins(sl, pins)
                        new_init = permute_init(init, perm)
                    elif lut is not None:
                        pins = lut['pins']
                        init = lut['init']
                        perm, mux5_pin, mux6_pin = assign_pins(sl, pins)
                        new_init = permute_init(init, perm)
                        if 'init_lower' in lut:
                            if mux6_pin >= 0:
                                raise UnsupportedBackendFeature(f"{prefix}: slice {letter}'s two LUTs take six inputs")
                            f.write(f'set_case_analysis 0 {prefix}/{letter}6_TIE\n')
                    else:
                        mux5_pin = -1
                        mux6_pin = -1
                        new_init = 0
                    cell = ram if ram is not None else lut
                    lands = placement.get('control_lands', {})
                    if mux5_pin >= 0:
                        mux5_pin = 1 << lands[cell['sx'], cell['sy'], mux5_pin]
                    if mux6_pin >= 0:
                        mux6_pin = 1 << lands[cell['sx'], cell['sy'], mux6_pin]
                    mux5_val = mux5_pin if mux5_pin >= 0 else 1
                    emit_mux_sel(f, prefix, f'MUX_{letter}5', mux5_val, 4)
                    mux6_val = mux6_pin if mux6_pin >= 0 else 1
                    emit_mux_sel(f, prefix, f'MUX_{letter}6', mux6_val, 4)
                    is_carry_co = lut is not None and lut.get('carry_co_output', False)
                    xor_val = 0 if is_carry_co or ram is not None else 1
                    ff = ff_slices.get(sl)
                    ff_d_pin = ff.get('d_pin', -1) if ff is not None else -1
                    off = off_slices.get(sl)
                    if off is not None and off.get('oaq_sel') == 1:
                        if ff_d_pin >= 0 and off.get('d_pin') != ff_d_pin:
                            raise UnsupportedBackendFeature(f"{prefix}: slice {letter}'s two flip-flops need XI")
                        ff, ff_d_pin = (off, off.get('d_pin', -1))
                    mux_i_pin = 16
                    carry = carries.get((rbb_x, rbb_y), {}).get(sl)
                    muxf = muxfs.get((rbb_x, rbb_y), {}).get(sl)
                    if muxf is not None:
                        if ff_d_pin >= 0 or carry is not None:
                            raise UnsupportedBackendFeature(f'{prefix}: slice {letter} needs XI for a wide mux and more')
                        mux_i_pin = 1 << placement['control_lands'][muxf['sx'], muxf['sy'], muxf['sel_pin']]
                        xor_val = muxf.get('sel_inverted', 0)
                    elif carry is not None:
                        if ff_d_pin >= 0:
                            raise UnsupportedBackendFeature(f'{prefix}: slice {letter} needs XI for a carry and a flip-flop')
                        if carry['di'] >= 0:
                            xor_val = 1 - carry['di']
                        else:
                            mux_i_pin = 1 << placement['control_lands'][carry['sx'], carry['sy'], carry['di_pin']]
                            xor_val = carry.get('di_inverted', 0)
                    elif ff_d_pin >= 0:
                        mux_i_pin = 1 << placement['control_lands'][ff['sx'], ff['sy'], ff_d_pin]
                        xor_val = ff.get('d_inverted', 0)
                    emit_mux_sel_with_xor(f, prefix, f'MUX_{letter}I', mux_i_pin, xor_val, 5)
            if sitewide_ram is None:
                ce_pin = resolve_shared_ff_control(site_ffs, prefix, 'ce_pin', 'ce_net', 8, 'MUX_CE')
                sr_pin = resolve_shared_ff_control(site_ffs, prefix, 'sr_pin', 'sr_net', 1, 'MUX_SR')
                ce_nets = {ff.get('ce_net', '') for ff in site_ffs if ff.get('ce_net')}
                ce_xor = 1 if ce_nets == {'$PACKER_VCC'} else 0
                control = placement.get('control_lands', {})
                site = next(((ff['sx'], ff['sy']) for ff in site_ffs), (None, None))
                ce_way = control.get((*site, ce_pin)) if ce_nets - {'$PACKER_VCC'} else None
                sr_nets = {ff.get('sr_net', '') for ff in site_ffs if ff.get('sr_net')}
                sr_way = control.get((*site, sr_pin)) if sr_nets - {'$PACKER_GND'} else None
                ce_flip = int(any((ff.get('ce_inverted', 0) for ff in site_ffs if ff.get('ce_net') not in (None, '', '$PACKER_VCC'))))
                if ce_nets - {'$PACKER_VCC'} and ce_way is None:
                    raise UnsupportedBackendFeature(f'{prefix}: the enable {sorted(ce_nets)} is not routed to the site')
                if sr_nets - {'$PACKER_GND'} and sr_way is None:
                    raise UnsupportedBackendFeature(f'{prefix}: the reset {sorted(sr_nets)} is not routed to the site')
                emit_mux_sel_with_xor(f, prefix, 'MUX_CE', 16 if ce_way is None else 1 << ce_way, 1 ^ ce_flip if ce_way is not None else ce_xor, 5)
                f.write(f'set_case_analysis {(0 if ce_way is None else 1)} {prefix}/MUX_CE/CIN\n')
                inverted = any((ff.get('is_r_inverted', 0) for ff in site_ffs))
                inverted ^= any((ff.get('sr_inverted', 0) for ff in site_ffs if ff.get('sr_net') not in (None, '', '$PACKER_GND')))
                emit_mux_sel_with_xor(f, prefix, 'MUX_SR', sr_pin if sr_way is None else 1 << sr_way, int(inverted) if sr_way is not None else sr_xor, 5)
                for first, slices in (('', ff_slices), ('O', off_slices)):
                    asynchronous = 0
                    for sl, ff in slices.items():
                        kind = ff.get('ff_type') or 'FDRE'
                        pol = (0 if kind in ('FDSE', 'FDPE') else 1) ^ ff.get('d_parity', 0)
                        f.write(f'set_case_analysis {pol} {prefix}/{first}{SLICE_LETTER[sl]}Qpol\n')
                        if ff.get('sr_net') not in (None, '', '$PACKER_GND'):
                            if kind in ('FDCE', 'FDPE'):
                                asynchronous = 1
                            else:
                                f.write(f'set_case_analysis 1 {prefix}/{first}{SLICE_LETTER[sl]}QsyncSRen\n')
                    f.write(f'set_case_analysis {asynchronous} {prefix}/{first}QasyncSRen\n')
            if sitewide_ram is not None:
                bc_image = derive_ram32x1d_bc(sitewide_ram, lut_slices)
                for bit in range(256):
                    val = bc_image >> bit & 1
                    f.write(f'set_case_analysis {val} {prefix}/BC[{bit}]\n')
            else:
                for sl in range(4):
                    ram = ram_slices.get(sl)
                    lut = lut_slices.get(sl)
                    if ram is not None:
                        pins = ram['pins']
                        init = ram['init']
                        perm, _, _ = assign_pins(sl, pins)
                        new_init = permute_init(init, perm)
                    elif lut is not None:
                        pins = lut['pins']
                        init = lut['init']
                        perm, _, _ = assign_pins(sl, pins)
                        new_init = permute_init(init, perm)
                        if 'init_lower' in lut:
                            lower = permute_init(lut['init_lower'], perm)
                            new_init = new_init & ~4294967295 | lower & 4294967295
                    else:
                        new_init = 0
                    ff = ff_slices.get(sl)
                    if ff is not None and ff.get('is_d_inverted', 0):
                        if lut is None and ram is None:
                            raise UnsupportedBackendFeature(f'{prefix}: slice {SLICE_LETTER[sl]} FF has IS_D_INVERTED but no colocated LUT to absorb the inversion')
                        new_init ^= (1 << 64) - 1
                    for bit in range(64):
                        bc_idx = (3 - sl) * 64 + bit
                        val = new_init >> bit & 1
                        f.write(f'set_case_analysis {val} {prefix}/BC[{bc_idx}]\n')
            if is_memory_clb:
                if sitewide_ram is not None:
                    we_sel_val = derive_sitewide_ram32x1d_we_sel(sitewide_ram)
                elif ram_slices:
                    we_sel_val = 1
                else:
                    we_sel_val = 0
                for bit in range(3):
                    val = we_sel_val >> bit & 1
                    f.write(f'set_case_analysis {val} {prefix}/WE_SEL[{bit}]\n')
            if is_memory_clb:
                if sitewide_ram is not None:
                    ipt_sel_val = derive_sitewide_ram32x1d_lut_ipt_sel(sitewide_ram)
                elif ram_slices:
                    ipt_sel_val = SITEWIDE_RAM32X1D_LUT_IPT_SEL
                else:
                    ipt_sel_val = 0
                for bit in range(5):
                    val = ipt_sel_val >> bit & 1
                    f.write(f'set_case_analysis {val} {prefix}/LUT_IPT_SEL[{bit}]\n')
            clk_items = [{'clk_domain': ff.get('clk_domain', 0), 'clk_net': ff.get('clk_net', ''), 'clk_pin': ff.get('clk_pin', -1), 'clk_token': ff.get('clk_token', '')} for ff in site_ffs]
            for ram in ram_slices.values():
                clk_items.append({'clk_domain': ram.get('clk_domain', 0), 'clk_pin': ram.get('wclk_pin', -1), 'clk_net': ram.get('wclk_net', ''), 'clk_token': ram.get('clk_token', '')})
            clk_domain = resolve_shared_clock_domain(clk_items, prefix)
            clk_pin = resolve_shared_ff_control(clk_items, prefix, 'clk_pin', 'clk_net', 0, 'CLK')
            if sitewide_ram is not None:
                clk_sel_val = derive_sitewide_ram32x1d_clk_sel(sitewide_ram)
            else:
                clk_sel_val = clk_domain
                if clk_sel_val == 0 and clk_pin != 0 and (not any((item.get('clk_token') for item in clk_items))):
                    warn(f'{prefix}: shared CLK currently enters via site pin {clk_pin}, but CLK_SEL is still emitted as Clock_0')
            if clk_sel_val == 1 and 1 not in clock_sources:
                raise UnsupportedBackendFeature(f'{prefix}: Clock_1 selected but no dedicated N1 clock source is constrained')
            f.write(f'set_case_analysis {clk_sel_val} {prefix}/CLK_SEL\n')
            sm_entries = slice_muxes_by_rbb.get((rbb_x, rbb_y), {})
            for sl in range(4):
                entry = sm_entries.get(sl, {})
                letter = SLICE_LETTER[sl]
                oaq_sel = int(entry.get('oaq_sel', 2))
                amx_sel = int(entry.get('amx_sel', 1 if sl == 3 else 2))
                aq1_sel = int(entry.get('aq1_sel', 16 if sl == 3 else 32))
                for name, value, nbits in (('OAQ_SEL', oaq_sel, 3), ('AMX_SEL', amx_sel, 4 if sl == 3 else 5), ('AQ1_SEL', aq1_sel, 5 if sl == 3 else 6)):
                    for fb in range(nbits):
                        f.write(f'set_case_analysis {value >> fb & 1} {prefix}/{name}_{letter}[{fb}]\n')
            foot = carries.get((rbb_x, rbb_y), {}).get(0)
            cin_sel = 0 if foot is None or foot['ci'] == 0 else 1 if foot['ci'] == 1 else 3
            for k in range(2):
                f.write(f'set_case_analysis {cin_sel >> k & 1} {prefix}/CIN_SEL[{k}]\n')
            if rbb_x % 6 == 1:
                emit_direct_nvm_bit(f, *_word_bit(rbb_y + 1, rbb_x + 1, 10, 31), 0)
        for held in placement.get('held_controls', []):
            for reg, bit, value in held_control_bits(held):
                emit_direct_nvm_bit(f, reg, bit, value)
        for block, reg in (('N', 320), ('S', 321)):
            if block in placement.get('brams', ''):
                f.write(f'set_case_analysis 0 TILE_00/HEADER_{reg}\n')
        for cfg in placement.get('gpio_config', []):
            g = int(cfg['gpio'])
            if not 0 <= g <= 18:
                raise UnsupportedBackendFeature(f'gpio_config: invalid GPIO index {g}')
            base = 224 + 4 * g
            pullup = int(cfg.get('pullup', -1))
            if pullup >= 0:
                if pullup not in (0, 1, 2):
                    raise UnsupportedBackendFeature(f'GPIO{g}: unsupported pullup mode {pullup}')
                f.write(f'set_case_analysis {int(pullup == 2)} TILE_00/HEADER_{base}\n')
                f.write(f'set_case_analysis {int(pullup >= 1)} TILE_00/HEADER_{base + 1}\n')
            open_drain = int(cfg.get('open_drain', -1))
            if open_drain >= 0:
                f.write(f'set_case_analysis {int(bool(open_drain))} TILE_00/HEADER_{base + 2}\n')
            drive = int(cfg.get('drive', -1))
            if drive >= 0:
                f.write(f'set_case_analysis {int(bool(drive))} TILE_00/HEADER_{base + 3}\n')
        for iob in placement.get('iobs', []):
            gx = int(iob.get('gx', -1))
            gy = int(iob.get('gy', -1))
            direction = iob.get('dir', 'inout')
            for k in iob.get('inputs', []):
                for reg, bit, value in input_bits(gx, gy, k, bool(iob.get('bram'))):
                    emit_direct_nvm_bit(f, reg, bit, value)
            if direction != 'output':
                continue
            if iob.get('control'):
                muxes, bits = control_pad(iob)
                for mux, value in muxes.items():
                    emit_mux_sel(f, f'TILE_00/RBB_{gx}_{gy}', mux, value, 4)
                for reg, bit, value in bits:
                    emit_direct_nvm_bit(f, reg, bit, value)
                continue
            if gx not in (0, 31) and gy != 31:
                continue
            net = iob.get('net', '')
            if gx == 0 and gy != 25 and (net in ('$PACKER_GND', '$PACKER_VCC')):
                for reg, bit, value in derive_edge_iob_output_nvm_bits(iob):
                    emit_direct_nvm_bit(f, reg, bit, value)
                continue
            prefix = f'TILE_00/RBB_{gx}_{gy}'
            mux_o0, mux_o1, shared = derive_edge_iob_output_muxes(iob)
            emit_mux_sel(f, prefix, 'MUX_O0', mux_o0, 4)
            emit_mux_sel(f, prefix, 'MUX_O1', mux_o1, 4)
            emit_mux_sel(f, prefix, 'MUX_SR', shared, 4)
            emit_mux_sel(f, prefix, 'MUX_CE', shared, 4)
            for reg, bit, value in derive_edge_iob_output_nvm_bits(iob):
                emit_direct_nvm_bit(f, reg, bit, value)

def land_on_lut_inputs(placement, routed):
    lands = {(sx, sy, pin): pin - pin % 6 + k for sx, sy, pin, k in routed if pin < 100}
    placement['control_lands'] = {(sx, sy, pin - 100): k for sx, sy, pin, k in routed if pin >= 100}
    for cell in placement['luts'] + placement.get('rams', []):
        if 'pins' in cell:
            cell['pins'] = [lands.get((cell['sx'], cell['sy'], p), p) if p >= 0 else p for p in cell['pins']]

def main():
    parser = argparse.ArgumentParser(description='Convert nextpnr placement to SDC')
    parser.add_argument('placement', help='Placement JSON from nextpnr')
    parser.add_argument('-o', '--output', required=True, help='Output SDC file')
    parser.add_argument('--lut-inputs', required=True, help='route_bits output: the LUT input each routed pool pin lands on')
    args = parser.parse_args()
    with open(args.placement) as f:
        placement = json.load(f)
    with open(args.lut_inputs) as f:
        land_on_lut_inputs(placement, json.load(f))
    for iob in placement.get('iobs', []):
        iob['gx'], iob['gy'] = (iob['gy'], iob['gx'])
    try:
        emit_sdc(placement, args.output)
    except UnsupportedBackendFeature as exc:
        print(f'ERROR: {exc}', file=sys.stderr)
        sys.exit(2)
    print(f'Wrote SDC to {args.output}')
    n_luts = len(placement['luts'])
    n_ffs = len(placement.get('ffs', []))
    n_rams = len(placement.get('rams', []))
    n_rbbs = len(set([site_to_rbb(l['sx'], l['sy'], l.get('site_type', 'L0')) for l in placement['luts']] + [site_to_rbb(ff['sx'], ff['sy'], ff.get('site_type', 'L0')) for ff in placement.get('ffs', [])] + [site_to_rbb(r['sx'], r['sy'], r.get('site_type', 'L0')) for r in placement.get('rams', [])]))
    print(f'  {n_luts} LUTs, {n_ffs} FFs, {n_rams} RAMs across {n_rbbs} RBBs')
if __name__ == '__main__':
    main()
