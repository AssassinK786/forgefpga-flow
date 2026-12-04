#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later

import argparse
import json
import os
import re
import sys
from dataclasses import dataclass, field, asdict
from typing import Optional
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
from bitgen.database import GRAPH
GRAPH_PATH = str(GRAPH)
_PIN_NAME = re.compile('^SP_L(\\d+)_(\\d+)_(\\d+)_p(\\d+)$')

@dataclass
class RoutingNode:
    node_id: int
    grid_x: int
    grid_y: int
    sm_name: str

@dataclass
class SitePinNode:
    node_id: int
    grid_x: int
    grid_y: int
    site_x: int
    site_y: int
    site_type: int
    pin_index: int

@dataclass
class Edge:
    src: int
    dst: int
    cost: int

@dataclass
class RoutingGraph:
    num_nodes: int = 0
    num_edges: int = 0
    num_routing_nodes: int = 0
    num_sitepin_nodes: int = 0
    routing_nodes: dict = field(default_factory=dict)
    sitepin_nodes: dict = field(default_factory=dict)
    out_edges: dict = field(default_factory=dict)
    in_edges: dict = field(default_factory=dict)
    grid_to_routing: dict = field(default_factory=dict)
    site_to_pins: dict = field(default_factory=dict)

def build_graph(path=None):
    path = path or GRAPH_PATH
    with open(path) as f:
        data = json.load(f)
    routing_nodes, sitepin_nodes = ({}, {})
    for w in data['wires']:
        nid, x, y, name = (w['id'], w['x'], w['y'], w['name'])
        m = _PIN_NAME.match(name)
        if m:
            sitepin_nodes[nid] = SitePinNode(node_id=nid, grid_x=x, grid_y=y, site_x=int(m.group(2)), site_y=int(m.group(3)), site_type=int(m.group(1)), pin_index=int(m.group(4)))
        else:
            routing_nodes[nid] = RoutingNode(node_id=nid, grid_x=x, grid_y=y, sm_name=name)
    out_edges, in_edges = ({}, {})
    for p in data['pips']:
        src, dst, cost = (p['src'], p['dst'], p['cost'])
        out_edges.setdefault(src, []).append((dst, cost))
        in_edges.setdefault(dst, []).append((src, cost))
    graph = RoutingGraph(num_nodes=len(data['wires']), num_edges=len(data['pips']), num_routing_nodes=len(routing_nodes), num_sitepin_nodes=len(sitepin_nodes), routing_nodes=routing_nodes, sitepin_nodes=sitepin_nodes, out_edges=out_edges, in_edges=in_edges)
    _build_lookups(graph)
    return graph

def _build_lookups(graph):
    for nid, node in graph.routing_nodes.items():
        key = (node.grid_x, node.grid_y)
        if key not in graph.grid_to_routing:
            graph.grid_to_routing[key] = {}
        graph.grid_to_routing[key][node.sm_name] = nid
    for nid, node in graph.sitepin_nodes.items():
        key = (node.site_x, node.site_y, node.site_type)
        if key not in graph.site_to_pins:
            graph.site_to_pins[key] = {}
        graph.site_to_pins[key][node.pin_index] = nid

def print_summary(graph):
    print(f'=== EFLX Routing Graph Summary ===')
    print(f'Total nodes: {graph.num_nodes}')
    print(f'  Routing nodes: {graph.num_routing_nodes} (SM switches)')
    print(f'  Site pin nodes: {graph.num_sitepin_nodes} (CLB/IOB pins)')
    print(f'Total edges: {graph.num_edges}')
    print()
    grid_points = set()
    for node in graph.routing_nodes.values():
        grid_points.add((node.grid_x, node.grid_y))
    xs = sorted(set((p[0] for p in grid_points)))
    ys = sorted(set((p[1] for p in grid_points)))
    print(f'Grid: {len(xs)}x{len(ys)} = {len(grid_points)} points')
    print(f'  X range: {min(xs)}..{max(xs)}')
    print(f'  Y range: {min(ys)}..{max(ys)}')
    print()
    sm_counts = {}
    for node in graph.routing_nodes.values():
        sm_counts[node.sm_name] = sm_counts.get(node.sm_name, 0) + 1
    print(f'SM types: {len(sm_counts)}')
    for name in sorted(sm_counts.keys()):
        print(f'  {name}: {sm_counts[name]} instances')
    print()
    site_types = {}
    for node in graph.sitepin_nodes.values():
        lt = f'L{node.site_type}'
        site_types[lt] = site_types.get(lt, 0) + 1
    print(f'Site pin types:')
    for lt in sorted(site_types.keys()):
        print(f'  {lt}: {site_types[lt]} pins')
    print()
    sites_by_type = {}
    for key in graph.site_to_pins:
        sx, sy, st = key
        lt = f'L{st}'
        sites_by_type.setdefault(lt, set()).add((sx, sy))
    for lt in sorted(sites_by_type.keys()):
        sites = sites_by_type[lt]
        print(f'  {lt} sites: {len(sites)}')
    print()
    out_degree = {}
    for src, edges in graph.out_edges.items():
        out_degree[src] = len(edges)
    in_degree = {}
    for dst, edges in graph.in_edges.items():
        in_degree[dst] = len(edges)
    if out_degree:
        avg_out = sum(out_degree.values()) / len(out_degree)
        max_out = max(out_degree.values())
        print(f'Out-degree: avg={avg_out:.1f}, max={max_out}')
    if in_degree:
        avg_in = sum(in_degree.values()) / len(in_degree)
        max_in = max(in_degree.values())
        print(f'In-degree:  avg={avg_in:.1f}, max={max_in}')
    print()
    routing_to_site = 0
    site_to_routing = 0
    routing_to_routing = 0
    sp_start = min(graph.sitepin_nodes.keys()) if graph.sitepin_nodes else graph.num_nodes
    for src, edges in graph.out_edges.items():
        for dst, cost in edges:
            src_is_routing = src < sp_start
            dst_is_routing = dst < sp_start
            if src_is_routing and dst_is_routing:
                routing_to_routing += 1
            elif src_is_routing and (not dst_is_routing):
                routing_to_site += 1
            elif not src_is_routing and dst_is_routing:
                site_to_routing += 1
    print(f'Edge breakdown:')
    print(f'  Routing -> Routing: {routing_to_routing}')
    print(f'  Routing -> SitePin: {routing_to_site}')
    print(f'  SitePin -> Routing: {site_to_routing}')

def export_json(graph, path):
    data = {'num_nodes': graph.num_nodes, 'num_edges': graph.num_edges, 'num_routing_nodes': graph.num_routing_nodes, 'num_sitepin_nodes': graph.num_sitepin_nodes, 'routing_nodes': {str(nid): {'grid_x': n.grid_x, 'grid_y': n.grid_y, 'sm_name': n.sm_name} for nid, n in graph.routing_nodes.items()}, 'sitepin_nodes': {str(nid): {'grid_x': n.grid_x, 'grid_y': n.grid_y, 'site_x': n.site_x, 'site_y': n.site_y, 'site_type': n.site_type, 'pin_index': n.pin_index} for nid, n in graph.sitepin_nodes.items()}, 'edges': [{'src': src, 'dst': dst, 'cost': cost} for src, edges in sorted(graph.out_edges.items()) for dst, cost in edges]}
    with open(path, 'w') as f:
        json.dump(data, f, separators=(',', ':'))
    print(f'Exported {path} ({os.path.getsize(path) / 1024 / 1024:.1f} MB)', file=sys.stderr)

def cmd_summary(args):
    graph = build_graph(args.graph)
    print_summary(graph)

def cmd_export(args):
    graph = build_graph(args.graph)
    export_json(graph, args.output)

def cmd_node(args):
    graph = build_graph(args.graph)
    nid = args.node_id
    sp_start = min(graph.sitepin_nodes.keys()) if graph.sitepin_nodes else graph.num_nodes
    if nid in graph.routing_nodes:
        n = graph.routing_nodes[nid]
        print(f'Node {nid}: Routing node')
        print(f'  Grid: ({n.grid_x}, {n.grid_y})')
        print(f'  SM: {n.sm_name}')
    elif nid in graph.sitepin_nodes:
        n = graph.sitepin_nodes[nid]
        print(f'Node {nid}: Site pin node')
        print(f'  Grid: ({n.grid_x}, {n.grid_y})')
        print(f'  Site: ({n.site_x}, {n.site_y}) L{n.site_type}')
        print(f'  Pin: {n.pin_index}')
    else:
        print(f'Node {nid}: unknown (no metadata)')
    out = graph.out_edges.get(nid, [])
    inp = graph.in_edges.get(nid, [])
    print(f'  Out-edges ({len(out)}):')
    for dst, cost in sorted(out):
        label = _node_label(graph, dst, sp_start)
        print(f'    -> {dst} (cost={cost}) {label}')
    print(f'  In-edges ({len(inp)}):')
    for src, cost in sorted(inp):
        label = _node_label(graph, src, sp_start)
        print(f'    <- {src} (cost={cost}) {label}')

def cmd_site(args):
    graph = build_graph(args.graph)
    sp_start = min(graph.sitepin_nodes.keys()) if graph.sitepin_nodes else graph.num_nodes
    m = re.match('(\\d+),(\\d+)L(\\d+)', args.site)
    if not m:
        print(f'Bad site spec: {args.site!r} (expected X,YLT e.g. 0,0L0)')
        sys.exit(1)
    sx, sy, st = (int(m.group(1)), int(m.group(2)), int(m.group(3)))
    key = (sx, sy, st)
    pins = graph.site_to_pins.get(key)
    if not pins:
        print(f'No pins found for site ({sx},{sy})L{st}')
        sys.exit(1)
    print(f'Site ({sx},{sy})L{st}: {len(pins)} pins')
    for pin_idx in sorted(pins.keys()):
        nid = pins[pin_idx]
        node = graph.sitepin_nodes[nid]
        out = graph.out_edges.get(nid, [])
        inp = graph.in_edges.get(nid, [])
        direction = 'OUT' if out and (not inp) else 'IN' if inp and (not out) else 'BIDIR'
        print(f'  pin {pin_idx:2d}: node {nid}, grid ({node.grid_x},{node.grid_y}), {direction}, {len(out)} out, {len(inp)} in')

def cmd_path(args):
    graph = build_graph(args.graph)
    sp_start = min(graph.sitepin_nodes.keys()) if graph.sitepin_nodes else graph.num_nodes
    import heapq
    src, dst = (args.src, args.dst)
    dist = {src: 0}
    prev = {}
    heap = [(0, src)]
    while heap:
        d, u = heapq.heappop(heap)
        if u == dst:
            break
        if d > dist.get(u, float('inf')):
            continue
        for v, cost in graph.out_edges.get(u, []):
            nd = d + max(cost, 1)
            if nd < dist.get(v, float('inf')):
                dist[v] = nd
                prev[v] = u
                heapq.heappush(heap, (nd, v))
    if dst not in prev and src != dst:
        print(f'No path from {src} to {dst}')
        return
    path = []
    u = dst
    while u != src:
        path.append(u)
        u = prev[u]
    path.append(src)
    path.reverse()
    print(f'Path from {src} to {dst}: {len(path)} nodes, cost={dist[dst]}')
    for nid in path:
        label = _node_label(graph, nid, sp_start)
        print(f'  {nid} {label}')

def cmd_layout(args):
    graph = build_graph(args.graph)
    grid = {}
    for nid, n in graph.sitepin_nodes.items():
        key = (n.site_x, n.site_y, n.site_type)
        gx, gy = (n.grid_x, n.grid_y)
        if n.site_type == 0:
            grid[gx, gy] = f'C'
        elif n.site_type == 1:
            grid[gx, gy] = f'M'
        elif n.site_type == 6:
            grid[gx, gy] = f'I'
    print('Chip floorplan (32x32 routing grid):')
    print('  C=CLB, M=Memory CLB, I=IOB, .=routing only')
    print()
    print('    ' + ''.join((f'{x:2d}' for x in range(32))))
    for y in range(32):
        row = f'{y:2d}  '
        for x in range(32):
            ch = grid.get((x, y), '.')
            row += f' {ch}'
        print(row)
    print()
    print('CLB (L0) placement mapping:')
    print('  Placer (X,Y) to Grid (gx,gy)')
    for sy in range(10):
        for sx in range(14):
            key = (sx, sy, 0)
            pins = graph.site_to_pins.get(key, {})
            if pins and 0 in pins:
                n = graph.sitepin_nodes[pins[0]]
                print(f'  CLB({sx:2d},{sy}): grid ({n.grid_x:2d},{n.grid_y:2d})')
        if sy < 9:
            print()
    print()
    print('SM hierarchy (routing node types):')
    print('  U/D = Up/Down direction')
    print('  Level 0-1: local (within CLB pair)')
    print('  Level 3-5: mid-range')
    print('  Level 13: long-range (chip-spanning)')
    print()
    gx, gy = (16, 16)
    sms = graph.grid_to_routing.get((gx, gy), {})
    print(f'SM connectivity at grid ({gx},{gy}):')
    for sm_name in sorted(sms.keys()):
        nid = sms[sm_name]
        out = graph.out_edges.get(nid, [])
        inp = graph.in_edges.get(nid, [])
        out_grids = set()
        for dst, _ in out:
            if dst in graph.routing_nodes:
                n = graph.routing_nodes[dst]
                out_grids.add((n.grid_x, n.grid_y))
        in_grids = set()
        for src, _ in inp:
            if src in graph.routing_nodes:
                n = graph.routing_nodes[src]
                in_grids.add((n.grid_x, n.grid_y))
        out_reach = max((abs(g[0] - gx) + abs(g[1] - gy) for g in out_grids), default=0)
        in_reach = max((abs(g[0] - gx) + abs(g[1] - gy) for g in in_grids), default=0)
        print(f'  {sm_name:10s}: {len(out):2d} out (reach {out_reach:2d}), {len(inp):2d} in (reach {in_reach:2d})')

def _node_label(graph, nid, sp_start):
    if nid in graph.routing_nodes:
        n = graph.routing_nodes[nid]
        return f'[routing ({n.grid_x},{n.grid_y}) {n.sm_name}]'
    elif nid in graph.sitepin_nodes:
        n = graph.sitepin_nodes[nid]
        return f'[sitepin ({n.grid_x},{n.grid_y}) site=({n.site_x},{n.site_y})L{n.site_type} pin={n.pin_index}]'
    return '[unknown]'

def main():
    parser = argparse.ArgumentParser(description='EFLX Routing Graph Tool')
    parser.add_argument('--graph', default=GRAPH_PATH, help='The routing graph (graph.json)')
    sub = parser.add_subparsers(dest='command')
    sub.add_parser('summary', help='Print routing graph summary')
    p_export = sub.add_parser('export', help='Export graph as JSON')
    p_export.add_argument('-o', '--output', default='routing_graph.json', help='Output JSON path')
    p_node = sub.add_parser('node', help='Show node details')
    p_node.add_argument('node_id', type=int, help='Node ID to inspect')
    p_site = sub.add_parser('site', help='Show site pin details')
    p_site.add_argument('site', help='Site spec (e.g. 0,0L0)')
    p_path = sub.add_parser('path', help='Find shortest path between nodes')
    p_path.add_argument('src', type=int, help='Source node ID')
    p_path.add_argument('dst', type=int, help='Destination node ID')
    sub.add_parser('layout', help='Show chip floorplan and CLB mapping')
    args = parser.parse_args()
    commands = {'summary': cmd_summary, 'export': cmd_export, 'node': cmd_node, 'site': cmd_site, 'path': cmd_path, 'layout': cmd_layout}
    if args.command in commands:
        commands[args.command](args)
    else:
        parser.print_help()
if __name__ == '__main__':
    main()
