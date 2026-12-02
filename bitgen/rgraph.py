# SPDX-License-Identifier: GPL-3.0-or-later

import os
import re
from dataclasses import dataclass, field
_SM_NAME = re.compile('^([UD])(\\d+)B(\\d+)N(\\d+)$')

def _graph_dir():
    from bitgen.database import GRAPH
    return str(GRAPH)

@dataclass
class SMNode:
    nid: int
    x: int
    y: int
    direction: str
    level: int
    branch: int
    index: int

    @property
    def sm_name(self):
        return f'{self.direction}{self.level}B{self.branch}N{self.index}'

    @property
    def key(self):
        return (self.level, self.direction, self.branch, self.index)

@dataclass
class PinNode:
    nid: int
    x: int
    y: int
    site: str
    pin: int

@dataclass
class RGraph:
    nodes: list = field(default_factory=list)
    adj: dict = field(default_factory=dict)
    radj: dict = field(default_factory=dict)
    cols: int = 0
    rows: int = 0
    fixed_io: list = field(default_factory=list)
    _n_sm: int = 0

    def is_sm(self, nid):
        return nid < self._n_sm

    def sm_at(self, x, y):
        return {n.key: n for n in self.nodes[:self._n_sm] if n.x == x and n.y == y}

    def pins_at(self, x, y):
        return [n for n in self.nodes[self._n_sm:] if n.x == x and n.y == y]

def _parse_sm_line(nid, line):
    xy, name = line.split(None, 1)
    x, y = (int(v) for v in xy.split(','))
    m = _SM_NAME.match(name.strip())
    if not m:
        raise ValueError(f'bad SM name {name!r} at node {nid}')
    d, lvl, br, idx = (m.group(1), int(m.group(2)), int(m.group(3)), int(m.group(4)))
    return SMNode(nid, x, y, d, lvl, br, idx)

def _parse_pin_line(nid, line):
    parts = line.split()
    x, y = (int(v) for v in parts[0].split(','))
    site = parts[1]
    pin = int(parts[2]) if len(parts) > 2 else -1
    return PinNode(nid, x, y, site, pin)
_LOAD_CACHE = {}

def load(graph_dir=None):
    gd = graph_dir or _graph_dir()
    if gd in _LOAD_CACHE:
        return _LOAD_CACHE[gd]
    sm_lines = open(os.path.join(gd, 'minplacer.rnode2sm_def')).read().splitlines()
    pin_lines = open(os.path.join(gd, 'minplacer.rnode2sitepin_def')).read().splitlines()
    n_sm = len(sm_lines)
    nodes = [None] * (n_sm + len(pin_lines))
    for i, ln in enumerate(sm_lines):
        nodes[i] = _parse_sm_line(i, ln)
    for j, ln in enumerate(pin_lines):
        nodes[n_sm + j] = _parse_pin_line(n_sm + j, ln)
    adj, radj = ({}, {})
    src = -1
    with open(os.path.join(gd, 'minplacer.rgraph_def')) as f:
        for line in f:
            line = line.rstrip('\n')
            if not line:
                continue
            if line.startswith('++'):
                src += 1
                body = line[2:]
            elif line.startswith('+'):
                head, body = line[1:].split('>', 1)
                src = int(head)
            else:
                body = line
            dst_s, w_s = body.split('=', 1)
            dst, w = (int(dst_s), int(w_s))
            adj.setdefault(src, []).append((dst, w))
            radj.setdefault(dst, []).append((src, w))
    g = RGraph(nodes=nodes, adj=adj, radj=radj, _n_sm=n_sm)
    chip = open(os.path.join(gd, 'minplacer.chip_def')).read().splitlines()
    if chip:
        m = re.match('(\\d+)x(\\d+)', chip[0])
        if m:
            g.cols, g.rows = (int(m.group(1)), int(m.group(2)))
    for ln in chip[1:]:
        if ln.startswith('FIXEDIO='):
            g.fixed_io.append(tuple((int(v) for v in ln[len('FIXEDIO='):].split(','))))
    _LOAD_CACHE[gd] = g
    return g
