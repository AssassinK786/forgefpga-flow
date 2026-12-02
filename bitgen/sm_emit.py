# SPDX-License-Identifier: GPL-3.0-or-later

from . import sm_routing, sm_writer, bitstream, coords, rgraph, slice_output
from .database import DB
_TMPL = str(DB / 'template.bin')
_G = None

def _sm_name(key):
    lvl, d, br, idx = key
    return f'{d}{lvl}B{br}N{idx}'

def value_for(key, src, timed, tval=0, has_1u=False, active=True):
    level, direction, branch, ni = key
    if src is None:
        return None
    s_lvl, s_dir, s_br, s_idx = src
    s_down = 1 if s_dir == 'D' else 0
    if level == 5 and direction == 'U':
        return sm_writer.level5_up_value(s_lvl, s_br, s_idx)
    if level == 0 and direction == 'D':
        return sm_writer.level0_down_value(s_lvl, s_br, s_idx, s_down)
    if level == 5 and direction == 'D':
        return sm_writer.level5_down(branch, s_lvl, s_br, s_idx, s_down)
    if level == 3 and direction == 'D':
        return sm_writer.level3_down(branch, s_lvl, s_br, s_idx, s_down)
    if level == 1 and direction == 'D':
        if s_lvl == 1 and s_dir == 'U':
            return sm_writer.level1_down(s_br, active)
        if s_lvl == 4:
            return sm_writer.level1_down_src4(s_br, s_down)
        if s_lvl == 5 and s_dir == 'D':
            return sm_writer.level1_down_src5(s_br, s_idx)
        if s_lvl == 3:
            return sm_writer.level1_down_src3(s_br, s_down, timed)
        return None
    if level == 4 and direction == 'D':
        r = sm_writer.level4_down(s_lvl, s_down, s_br, s_idx, branch, crit_of_edge=lambda e: 0.0)
        if r is None:
            return None
        s1, s2 = r
        if s_lvl == 5 and s_dir == 'D' and (s_br > 0):
            s1 = s_br - 1 if timed else 0
        return sm_writer.level4_down_value(branch, s1, s2)
    return sm_routing.compute_select(level, direction, branch, ni, _sm_name(src), tval)

def resolve_source(g, tile, key, net_set, dest=None, mux2net=None, net=None):
    node = g.sm_at(*tile).get(key)
    if node is None:
        return None
    preds = [g.nodes[p] for p, _ in g.radj.get(node.nid, []) if g.is_sm(p) and p in net_set]
    if not preds:
        return None

    def on_net(p):
        return mux2net is not None and mux2net.get(((p.x, p.y), p.key)) == net
    if dest is not None:
        feeders = [p for p in preds if dest.get(((p.x, p.y), p.key)) == tile]
        if feeders:
            return next((p for p in feeders if on_net(p)), feeders[0]).key
    same = [p for p in preds if (p.x, p.y) == tile]
    if same:
        return next((p for p in same if on_net(p)), same[0]).key
    return preds[0].key

def _selval(words, x, y, key):
    v = 0
    for i, (bl, wl) in enumerate(sm_routing.SM_BL_WL[key]):
        wi, bit = coords.trace_to_word_bit(x, y, bl, wl)
        v |= (words[wi] >> bit & 1) << i
    return v

def _write_value(img, x, y, key, val):
    for i, (bl, wl) in enumerate(sm_routing.SM_BL_WL[key]):
        img.set_trace_bit(x, y, bl, wl, val >> i & 1)
CLOCK_CORNER_TILE = (0, 31)
CLOCK_CORNER_OUT_TILE = (1, 31)
IDLE_ON_LEVEL1 = ((0, 'D'),)
IDLE_ON_LEVEL5 = ((1, 'D'), (3, 'D'))

def _corner_writes(g):
    t = CLOCK_CORNER_TILE
    src5 = (5, 'D', 1, 0)
    out = []
    out.append((t, (1, 'D', 0, 1), sm_writer.level1_down_src5(1, 0)))
    out.append((t, (0, 'D', 0, 0), sm_writer.level0_down_value(1, 1, 0, 1)))
    out.append((t, (1, 'U', 0, 0), 3))
    out += _apparatus_writes(t, enabled=True, src=src5)
    for br in (0, 1, 3):
        out.append((CLOCK_CORNER_OUT_TILE, (0, 'U', br, 0), slice_output.formula_bit_27_14(0)))
    return out

def _apparatus_writes(tile, enabled, src):
    on = 3 if enabled else 0
    out = []
    for br in (1, 4):
        out.append((tile, (3, 'U', br, 0), on))
    for br in (2, 5):
        out.append((tile, (4, 'U', br, 0), on))
    s1, s2 = (0, 3) if enabled else (1, 0)
    for br in (2, 5):
        out.append((tile, (4, 'D', br, 0), sm_writer.level4_down_value(br, s1, s2)))
    root = sm_writer.level5_up_value(1, 0, 0) if enabled else sm_writer.level5_up_value(1, 1, 0)
    for ni in (0, 1):
        out.append((tile, (5, 'U', 0, ni), root))
    return out

def emit_design(g, nets, bound_ports, input_tiles, timed=False, image=None, driver_pin=None, exit_select=None):
    global _G
    if g is None:
        if _G is None:
            _G = rgraph.load()
        g = _G
    if image is None:
        image = bitstream.Image.from_template(_TMPL)
    tmpl_words = bitstream.Image.from_template(_TMPL).words
    used, dest, mux2net, net_nodes = ({}, {}, {}, {})
    for nid, hops in nets.items():
        delivered = {}
        nodes = set()
        for h in hops:
            ft, tt = ((h['sx'], h['sy']), (h['dx'], h['dy']))
            key = (h['level'], 'D' if h['j'] else 'U', h['branch'], h['index'])
            m = g.sm_at(*ft).get(key)
            feeds = delivered.get(ft, [])
            into = {p for p, _ in g.radj.get(m.nid, [])} if m is not None else set()
            fed = [k for t, k in feeds if g.sm_at(*t).get(k) is not None and g.sm_at(*t)[k].nid in into]
            used[ft, key] = fed[-1] if fed else feeds[-1][1] if feeds else None
            delivered.setdefault(tt, []).append((ft, key))
            dest[ft, key] = tt
            mux2net[ft, key] = nid
            if m is not None:
                nodes.add(m.nid)
                for a, _ in g.adj.get(m.nid, []) + g.radj.get(m.nid, []):
                    if g.is_sm(a) and (g.nodes[a].x, g.nodes[a].y) == tt:
                        nodes.add(a)
        net_nodes[nid] = net_nodes.get(nid, set()) | nodes
    writes = {}
    onetile_1u = {t for t, k in used if k[0] == 1 and k[1] == 'U'}
    active_l1d, bounce_l1d = (set(), set())
    for nid, hops in nets.items():
        down_tiles = {(h['sx'], h['sy']) for h in hops if h['level'] == 0 and h['j'] == 1}
        bounce_tiles = {(h['sx'], h['sy']) for h in hops if h['level'] == 1 and h['j'] == 0 and ((h['sx'], h['sy']) == (h['dx'], h['dy']))}
        for h in hops:
            if h['level'] != 1 or h['j'] != 1:
                continue
            k = ((h['sx'], h['sy']), (1, 'D', h['branch'], h['index']))
            if (h['sx'], h['sy']) in down_tiles:
                active_l1d.add(k)
            if (h['sx'], h['sy']) in bounce_tiles:
                bounce_l1d.add(k)
    for (tile, key), rsrc in used.items():
        x, y = tile
        if key not in sm_routing.SM_BL_WL:
            continue
        src = rsrc
        if key[1] == 'D' and key[0] in (0, 5) and (rsrc is not None) and (rsrc[1] == 'D') and (rsrc[2] == 0) and (rsrc[0] == key[0]):
            this_net = mux2net.get((tile, key))
            src = resolve_source(g, tile, key, net_nodes.get(this_net, set()), dest, mux2net, this_net) or rsrc
        if key[0] == 0 and key[1] == 'U':
            if tile in input_tiles:
                writes[tile, key] = 1 - x % 2
            else:
                pin = (exit_select or {}).get((tile, key))
                if pin is None:
                    pin = (driver_pin or {}).get(mux2net.get((tile, key)))
                writes[tile, key] = pin if pin is not None else 1 - y % 2
            continue
        v = value_for(key, src, timed, tval=_selval(tmpl_words, x, y, key), has_1u=tile in onetile_1u, active=key[0] == 1 and key[1] == 'D' and (src is not None) and (src[0] == 1) and (src[1] == 'U') or (tile, key) in active_l1d)
        if v is not None:
            writes[tile, key] = v
    exit_tiles = {t for t, k in used if k[0] == 0 and k[1] == 'U'}
    climb_tiles = {t for t, k in used if k[0] == 1 and k[1] == 'U'}
    for x, y in exit_tiles & climb_tiles:
        for br in range(4):
            k = (1, 'U', br, 0)
            if g.sm_at(x, y).get(k) is None or ((x, y), k) in used:
                continue
            writes.setdefault(((x, y), k), 0)
    for (tile, key), rsrc in used.items():
        if key[:2] != (1, 'D'):
            continue
        if rsrc is not None and rsrc[0] >= 3:
            state = True
        elif (tile, key) in bounce_l1d:
            state = False
        else:
            continue
        for t, k, v in _apparatus_writes(tile, state, rsrc or (1, 'U', 0, 0)):
            if (t, k) not in used:
                writes.setdefault((t, k), v)
    longline_tiles = {t for t, k in used if k[0] == 13}
    for tile, key in list(used):
        if key[0] == 5 and key[1] == 'U' and (tile in longline_tiles):
            for t, k, v in _apparatus_writes(tile, False, None):
                if (t, k) not in used and (k[0], k[1]) != (4, 'D'):
                    writes.setdefault((t, k), v)
    on_net = {g.sm_at(*t)[k].nid for t, k in used if g.sm_at(*t).get(k) is not None}
    for nid in on_net:
        level, direction = g.nodes[nid].key[:2]
        if direction != 'D' or level not in (1, 5):
            continue
        for m, _ in g.adj.get(nid, []):
            if not g.is_sm(m) or m in on_net:
                continue
            mux = g.nodes[m]
            if mux.key[:2] not in (IDLE_ON_LEVEL1 if level == 1 else IDLE_ON_LEVEL5) or mux.key not in sm_routing.SM_BL_WL:
                continue
            free = [g.nodes[p].key for p, _ in g.radj.get(m, []) if g.is_sm(p) and p not in on_net and (g.nodes[p].key[:2] == (level, 'D'))]
            if free:
                writes.setdefault(((mux.x, mux.y), mux.key), value_for(mux.key, free[0], timed, active=False))
    for t, k, v in _corner_writes(g):
        writes.setdefault((t, k), v)
    for (x, y, br), port in bound_ports.items():
        k = (0, 'U', br, 0)
        if ((x, y), k) in used:
            continue
        writes.setdefault(((x, y), k), slice_output.formula_bit_27_14(port))
    for x, y in input_tiles:
        for br in range(4):
            k = (0, 'U', br, 0)
            if g.sm_at(x, y).get(k) is not None:
                writes.setdefault(((x, y), k), x % 2)
    n = 0
    for ((x, y), key), v in writes.items():
        if key not in sm_routing.SM_BL_WL:
            continue
        _write_value(image, x, y, key, v)
        n += 1
    return (image, n)
