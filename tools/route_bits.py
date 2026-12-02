#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later

"""The switch-matrix bits of a routed design."""
import argparse
import json
import re
import struct
import sys
from pathlib import Path
ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
from bitgen import bitstream, rgraph, sm_emit
from bitgen.database import DB
N_GRAPH = 48544
N_SM = 40960
CONSTANT_NETS = {'$PACKER_GND', '$PACKER_VCC'}
CLOCK_SELECTS = {(5912, 17), (5934, 19)}

def load_clock_entry():
    return [tuple(x) for x in json.loads((DB / 'clock_w0.json').read_text()) if tuple(x[:2]) not in CLOCK_SELECTS]

def net_hops(g, pips, exit_select):
    kids, has_parent = ({}, set())
    for a, b in pips:
        kids.setdefault(a, []).append(b)
        has_parent.add(b)
    roots = [a for a in kids if a not in has_parent]
    parent = {b: a for a, b in pips}

    def tile(n):
        node = g.nodes[n]
        return (node.x, node.y)
    hops, order, seen = ([], list(roots), set())
    while order:
        n = order.pop(0)
        if n in seen:
            continue
        seen.add(n)
        order.extend(kids.get(n, []))
        if n >= N_SM:
            continue
        node = g.nodes[n]
        sx, sy = (node.x, node.y)
        if node.level == 0 and node.direction == 'U':
            fanin = [p for p, _w in g.radj.get(n, [])]
            if parent.get(n) not in fanin:
                sys.exit(f'{node.sm_name}@({sx},{sy}) is not fed by a pin of its fan-in')
            exit_select[(sx, sy), node.key] = fanin.index(parent[n])
        dests = {tile(k) for k in kids.get(n, []) if k < N_GRAPH}
        for dx, dy in sorted(dests) or [(sx, sy)]:
            hops.append({'sx': sx, 'sy': sy, 'dx': dx, 'dy': dy, 'level': node.level, 'branch': node.branch, 'index': node.index, 'j': int(node.direction == 'D')})
    return hops
POOL_MAP = (1, 3, 0, 2)

def pool_inputs(g, routing):
    by_site_pin = {}
    for node in g.nodes[N_SM:]:
        by_site_pin.setdefault((node.site, node.pin), []).append(node.nid)
    out = []
    for net in routing['nets']:
        parent = {b: a for a, b in net['pips']}
        for dst, src in parent.items():
            if not N_SM <= dst < N_GRAPH or not src < N_SM:
                continue
            pin = g.nodes[dst]
            if pin.pin >= 24:
                continue
            site = pin.site
            if pin.pin % 6 >= 4:
                sx, sy = (int(v) for v in re.match('(\\d+),(\\d+)', site).groups())
                if re.match('\\d+,\\d+L0', site):
                    out.append([sx, sy, 100 + pin.pin, g.nodes[src].branch])
                continue
            fanin = [f for n in by_site_pin[site, pin.pin - pin.pin % 6] for f, _w in g.radj.get(n, [])]
            if len(fanin) == 1:
                continue
            if src not in fanin:
                sys.exit(f'pool pin {pin.pin} of {site} fed by a node outside its fan-in')
            sx, sy = (int(v) for v in re.match('(\\d+),(\\d+)', site).groups())
            out.append([sx, sy, pin.pin, POOL_MAP[fanin.index(src)]])
    return out

def inverting_paths(g, routing, virtual):
    out = []
    for net in routing['nets']:
        if net['name'] in CONSTANT_NETS:
            continue
        kids, has_parent = ({}, set())
        for a, b in net['pips']:
            kids.setdefault(a, []).append(b)
            has_parent.add(b)
        stack = [(r, 0) for r in kids if r not in has_parent]
        while stack:
            n, k = stack.pop()
            if n < N_SM and g.nodes[n].level == 13 and (g.nodes[n].direction == 'U'):
                k += 1
            if n not in kids:
                if k % 2:
                    out.append((net['name'], virtual.get(n, str(n)), k))
                continue
            stack.extend(((c, k) for c in kids[n]))
    return out

def followed_enables(g, routing, virtual, words):
    on_net = {n for net in routing['nets'] for pip in net['pips'] for n in pip if n < N_SM}
    template = bitstream.Image.from_template(sm_emit._TMPL).words
    moved = []

    def selected(nid):
        node = g.nodes[nid]
        held = sm_emit._selval(words, node.x, node.y, node.key)
        return [p for p, _ in g.radj.get(nid, []) if g.is_sm(p) and sm_emit.value_for(node.key, g.nodes[p].key, False, tval=held, active=True) == held]
    driven_oe = {virtual[b][:-len('/OE')] for net in routing['nets'] for _a, b in net['pips'] if virtual.get(b, '').endswith('/OE')}
    out = []
    for net in routing['nets']:
        parent = {b: a for a, b in net['pips']}
        for a, b in net['pips']:
            if not virtual.get(b, '').endswith('/PAD') or parent.get(a, N_SM) >= N_SM:
                continue
            if virtual[b][:-len('/PAD')] in driven_oe:
                continue
            data = g.nodes[parent[a]].key[2]
            enable = next((m for m, _ in g.radj[a] if g.is_sm(m) and g.nodes[m].key[2] == (1 if data == 0 else 0)))
            front = [enable]
            for _ in range(2):
                if front and front[0] not in on_net:
                    node = g.nodes[front[0]]
                    if sm_emit._selval(words, node.x, node.y, node.key) != sm_emit._selval(template, node.x, node.y, node.key):
                        moved.append((virtual[b], node.sm_name))
                    front = selected(front[0])
            out += [(virtual[b], g.nodes[n].sm_name) for n in front if n in on_net]
    return (out, moved)

def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument('routing')
    ap.add_argument('-o', '--output', required=True)
    ap.add_argument('--lut-inputs', required=True, help='where to write which LUT input each routed pool pin lands on')
    args = ap.parse_args()
    routing = json.loads(Path(args.routing).read_text())
    g = rgraph.load()
    nets, exit_select = ({}, {})
    for i, net in enumerate(routing['nets']):
        if net['name'] in CONSTANT_NETS:
            continue
        hops = net_hops(g, [tuple(p) for p in net['pips']], exit_select)
        if hops:
            nets[i] = hops
    virtual = {i: name for i, name in routing['pad_nodes']}
    compensated = set(routing.get('compensated', [])) | set(routing.get('checked', []))
    bad = False
    for net, sink, k in inverting_paths(g, routing, virtual):
        if sink in compensated:
            continue
        kind = sink.rsplit('/', 1)[-1]
        print(f'route_bits: {net} -> {sink} crosses {k} inverting level-13-up hop(s)' + ('' if kind == 'PAD' else ' -- the LUT would see its input inverted'), file=sys.stderr)
        bad |= kind != 'PAD'
    if bad:
        sys.exit('route_bits: inverted LUT inputs are not compensated yet')
    base = bitstream.Image.from_template(sm_emit._TMPL)
    for w, b, v in load_clock_entry():
        base.words[w] = base.words[w] | 1 << b if v else base.words[w] & ~(1 << b)
    image, n = sm_emit.emit_design(g, nets, bound_ports={}, input_tiles=set(), image=base, exit_select=exit_select)
    words = image.words
    followed, moved = followed_enables(g, routing, virtual, words)
    for pad, wire in followed:
        sys.exit(f'route_bits: the enable of {pad} would follow the net on {wire}: every line it could rest on is in use')
    for pad, wire in moved:
        sys.exit(f'route_bits: the enable of {pad} would leave the line it is known to hold on: a net is on the one {wire} rests on')
    Path(args.output).write_bytes(struct.pack(f'<{len(words)}I', *words))
    Path(args.lut_inputs).write_text(json.dumps(pool_inputs(g, routing)))
    print(f'route_bits: {len(nets)} nets, {sum((len(h) for h in nets.values()))} hops, {n} SM nodes written -> {args.output}')
if __name__ == '__main__':
    main()
