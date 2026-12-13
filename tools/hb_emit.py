#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later

import json
import re
import sys


def encode_ff_input(ff):
    # Keep the default XI selection for an unrouted D input.
    source = ff.pop('d_source') or 'XI'
    if ff['slot'] == 'OXQ':
        ff['oaq_sel'] = {'XI': 1, 'FFQ': 2, 'LUTLO': 4}[source]
    else:
        bit = {'XI': 1, 'CYO': 4, 'LUTO': 5}[source]
        # Slice D lacks EXTRA_IN, so the remaining select bits shift down.
        if ff['slice'] == 3:
            bit -= 1
        ff['aq1_sel'] = 1 << bit


def main():
    chipdb, placement_in, routing_in, placement_out, routing_out = sys.argv[1:]
    db = json.load(open(chipdb))
    site = {(s['x'], s['y']): s for s in db['sites'] if s['type'] == 'L0'}
    node = {(w['x'], w['y'], w['name']): w['id'] for w in db['wires']}
    placement = json.load(open(placement_in))
    held = {iob['net'] for iob in placement['iobs'] if (iob['gx'], iob['gy']) == (25, 0)}
    constant = {}
    for lut in placement['luts']:
        # Decode before testing for constant zero.
        lut['init'] = int(lut['init'], 16)
        if 'init_lower' in lut:
            lut['init_lower'] = int(lut['init_lower'], 16)
        if lut['name'].startswith('$const_') and lut['name'] + '_o' in held:
            constant[lut['name'] + '_o'] = '$PACKER_VCC' if lut['init'] else '$PACKER_GND'
    placement['luts'] = [lut for lut in placement['luts'] if lut['name'] + '_o' not in constant]
    for iob in placement['iobs']:
        iob['net'] = constant.get(iob['net'], iob['net'])
    luts_at = {(c['x'], c['y'], c['slice']): c for c in placement['luts']}
    rams_at = {(r['x'], r['y']): r for r in placement.get('rams', [])}
    for r in placement.get('rams', []):
        r['xor'] = [[0] * 5 for _ in range(4)]
        r['we_pol'] = 1
    setting = {(ff['x'], ff['y'], ff['slice'], ff['slot']) for ff in placement['ffs'] if ff['ff_type'] in ('FDSE', 'FDPE')}
    for cell in placement['luts'] + placement['ffs'] + placement['carries'] + placement['muxfs'] + placement.get('rams', []):
        s = site[cell.pop('x'), cell.pop('y')]
        cell.update(site_type='L0', sx=s['sx'], sy=s['sy'])
    muxes = {}
    for ff in placement['ffs']:
        encode_ff_input(ff)
        m = muxes.setdefault((ff['sx'], ff['sy'], ff['slice']), {})
        if ff['slot'] == 'OXQ':
            m.update(oaq_sel=ff['oaq_sel'], amx_sel=1 if ff['slice'] == 3 else 2)
        else:
            m['aq1_sel'] = ff['aq1_sel']
    for c in placement['carries']:
        if c['xmux']:
            bit = (4 if c['xmux'] == 'S' else 3) - (c['slice'] == 3)
            muxes.setdefault((c['sx'], c['sy'], c['slice']), {})['amx_sel'] = 1 << bit
    for lut in placement['luts']:
        if 'lower' in lut:
            muxes.setdefault((lut['sx'], lut['sy'], lut['slice']), {}).setdefault('amx_sel', 4 if lut['slice'] < 3 else 2)
    for m in placement['muxfs']:
        if m['xmux']:
            muxes.setdefault((m['sx'], m['sy'], m['slice']), {})['amx_sel'] = 1
    for r in placement.get('rams', []):
        rt = r['ram_type']
        if rt in ('RAM64X1S', 'SRLC32E'):
            muxes.setdefault((r['sx'], r['sy'], 2), {})['amx_sel'] = 1
        elif rt == 'RAM128X1S':
            muxes.setdefault((r['sx'], r['sy'], 1), {})['amx_sel'] = 1
        elif rt == 'RAM64X1D':
            muxes.setdefault((r['sx'], r['sy'], 0), {})['amx_sel'] = 1
            muxes.setdefault((r['sx'], r['sy'], 2), {})['amx_sel'] = 1
    placement['slice_muxes'] = [dict(sx=sx, sy=sy, site_type='L0', slice=sl, **{'oaq_sel': 2, **m}) for (sx, sy, sl), m in muxes.items()]
    for iob in placement['iobs']:
        branch = re.search('D0B(\\d+)N', iob['pad_in_sm'])
        oe = re.search('D0B(\\d+)N', iob.get('oe_sm', ''))
        iob.update(pad_in_d0_branch=int(branch.group(1)) if branch else -1, oe_d0_branch=int(oe.group(1)) if oe else -1)
    routing = json.load(open(routing_in))
    for net in routing['nets']:
        net['name'] = constant.get(net['name'], net['name'])
    base = len(db['wires'])
    virtual = {}
    pad_nodes = []

    def ident(name):
        x, y, wire = re.fullmatch('X(\\d+)Y(\\d+)/(.*)', name).groups()
        assert not wire.startswith('@'), f'{name}: the router names an alias, not its node'
        if (int(x), int(y), wire) in node:
            return node[int(x), int(y), wire]
        if name not in virtual:
            virtual[name] = base + len(pad_nodes)
            pad_nodes.append([virtual[name], name])
        return virtual[name]
    nets, data, clock = ([], [], [])
    for net in routing['nets']:
        pips = []
        for src, dst, kind in net['pips']:
            s, d = (ident(src), ident(dst))
            pips.append([s, d])
            if s < base and d < base:
                {'PIP': data, 'CLKPIP': clock}.get(kind, []).append([s, d])
        nets.append({'name': net['name'], 'pips': pips})

    def u13_hops(parent, wire):
        hops = 0
        while wire in parent:
            wire = parent[wire]
            hops += wire.rsplit('/', 1)[1].startswith('U13')
        return hops
    compensated, checked, control = ([], [], {})
    for net in routing['nets']:
        if net['name'] in constant.values():
            continue
        parent = {dst: src for src, dst, _kind in net['pips']}
        drivers = [re.fullmatch('X(\\d+)Y(\\d+)/LUTO(\\d)', src) for src, _dst, kind in net['pips'] if kind == 'OMUX']
        drivers = [d for d in drivers if d]
        from_lut = any(drivers)
        from_lut ^= any(((int(m[1]), int(m[2]), int(m[4]), 'OXQ' if m[3] else 'XQ') in setting for m in (re.fullmatch('X(\\d+)Y(\\d+)/(O?)FFQ(\\d)', src) for src, _dst, _kind in net['pips']) if m))
        for dst in list(parent):
            m = re.fullmatch('X(\\d+)Y(\\d+)/(?:LUT|RAM)I(\\d)_(\\d)', dst)
            if m:
                checked.append(dst)
                x, y, slice_, k = (int(v) for v in m.groups())
                parity = (from_lut + (k == 4) + u13_hops(parent, dst)) % 2
                if (x, y) in rams_at:
                    rt = rams_at[x, y]['ram_type']
                    if rt in ('SRL16E', 'SRLC32E'):
                        parity = (from_lut + (k < 4) + u13_hops(parent, dst)) % 2
                    rams_at[x, y]['xor'][slice_][k] = parity
                    if parity:
                        compensated.append(dst)
                elif parity:
                    lut = luts_at[x, y, slice_]
                    n = max((i for i, pin in enumerate(lut['pins']) if pin >= 0)) + 1
                    for half in ('init', 'init_lower'):
                        if half not in lut:
                            continue
                        init = lut[half]
                        flipped = init & ~((1 << (1 << n)) - 1)
                        for i in range(1 << n):
                            flipped |= (init >> (i ^ 1 << k) & 1) << i
                        lut[half] = flipped
                    compensated.append(dst)
            elif re.fullmatch('X\\d+Y\\d+/RAM_WE', dst):
                checked.append(dst)
                x, y = (int(v) for v in re.fullmatch('X(\\d+)Y(\\d+)/RAM_WE', dst).groups())
                rams_at[x, y]['we_pol'] = (from_lut + u13_hops(parent, dst) + 1) % 2
            elif re.fullmatch('X\\d+Y\\d+/O?FFD\\d', dst):
                checked.append(dst)
            elif re.fullmatch('X\\d+Y\\d+/(CE|SR|XI\\d)', dst):
                checked.append(dst)
                control[dst] = (from_lut + u13_hops(parent, dst)) % 2
            elif re.search('/(PAD|OE)$', dst) and u13_hops(parent, dst) % 2:
                lut = luts_at[tuple((int(v) for v in drivers[0].groups()))]
                n = max([i for i, pin in enumerate(lut['pins']) if pin >= 0], default=-1) + 1
                lut['init'] ^= (1 << (1 << n)) - 1 if n else (1 << 64) - 1
                compensated.append(dst)
    tile_of = {(s['sx'], s['sy']): xy for xy, s in site.items()}
    for r in placement.get('rams', []):
        x, y = tile_of[r['sx'], r['sy']]
        xi = [control.get(f'X{x}Y{y}/XI{sl}', 0) for sl in range(4)]
        if r['ram_type'] == 'SRLC32E':
            xi[2] ^= 1
        r['xi_inverted'] = xi
    for ff in placement['ffs']:
        if ff['slot'] == 'OXQ' and ff['oaq_sel'] == 2:
            x, y = tile_of[ff['sx'], ff['sy']]
            ff['d_parity'] = int((x, y, ff['slice'], 'XQ') in setting)
    for ff in placement['ffs']:
        x, y = tile_of[ff['sx'], ff['sy']]
        ff['ce_inverted'] = control.get(f'X{x}Y{y}/CE', 0)
        ff['sr_inverted'] = control.get(f'X{x}Y{y}/SR', 0)
        ff['d_inverted'] = control.get(f"X{x}Y{y}/XI{ff['slice']}", 0)
    for c in placement['carries']:
        x, y = tile_of[c['sx'], c['sy']]
        c['di_inverted'] = control.get(f"X{x}Y{y}/XI{c['slice']}", 0)
    for m in placement['muxfs']:
        x, y = tile_of[m['sx'], m['sy']]
        m['sel_inverted'] = control.get(f"X{x}Y{y}/XI{m['slice']}", 0)
    json.dump(placement, open(placement_out, 'w'), indent=1)
    json.dump({'pips': data, 'clock_pips': clock, 'pad_nodes': pad_nodes, 'nets': nets, 'compensated': compensated, 'checked': checked}, open(routing_out, 'w'))
if __name__ == '__main__':
    main()
