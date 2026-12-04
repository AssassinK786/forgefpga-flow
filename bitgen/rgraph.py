# SPDX-License-Identifier: GPL-3.0-or-later

import json
import re
from dataclasses import dataclass, field
_SM_NAME = re.compile('^([UD])(\\d+)B(\\d+)N(\\d+)$')
_PIN_NAME = re.compile('^SP_L(\\d+)_(\\d+)_(\\d+)_p(\\d+)$')

def _graph_path():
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
    _n_sm: int = 0

    def is_sm(self, nid):
        return nid < self._n_sm

    def sm_at(self, x, y):
        return {n.key: n for n in self.nodes[:self._n_sm] if n.x == x and n.y == y}

    def pins_at(self, x, y):
        return [n for n in self.nodes[self._n_sm:] if n.x == x and n.y == y]

def _node(wire):
    nid, x, y, name = (wire['id'], wire['x'], wire['y'], wire['name'])
    m = _SM_NAME.match(name)
    if m:
        return SMNode(nid, x, y, m.group(1), int(m.group(2)), int(m.group(3)), int(m.group(4)))
    m = _PIN_NAME.match(name)
    if not m:
        raise ValueError(f'bad wire name {name!r} at node {nid}')
    return PinNode(nid, x, y, f'{m.group(2)},{m.group(3)}L{m.group(1)}', int(m.group(4)))
_LOAD_CACHE = {}

def load(path=None):
    path = path or _graph_path()
    if path in _LOAD_CACHE:
        return _LOAD_CACHE[path]
    with open(path) as f:
        data = json.load(f)
    nodes = [_node(w) for w in data['wires']]
    if any(n.nid != i for i, n in enumerate(nodes)):
        raise ValueError(f'{path}: wires not numbered in order')
    n_sm = sum(1 for n in nodes if isinstance(n, SMNode))
    adj, radj = ({}, {})
    for p in data['pips']:
        src, dst, w = (p['src'], p['dst'], p['cost'])
        adj.setdefault(src, []).append((dst, w))
        radj.setdefault(dst, []).append((src, w))
    g = RGraph(nodes=nodes, adj=adj, radj=radj, cols=data['grid']['width'], rows=data['grid']['height'], _n_sm=n_sm)
    _LOAD_CACHE[path] = g
    return g
