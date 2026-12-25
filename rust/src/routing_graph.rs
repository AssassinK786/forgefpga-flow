// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of tools/routing_graph.py (developer tool: summary, export, node, site, path, layout).
//! Output text is byte-identical to the Python's. Dicts keep insertion order in Python: Vec + index maps here.

use crate::bitgen::rgraph::{read_graph_file, GraphFile};
use regex::Regex;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet};
use std::fmt::Write as _;

pub struct RoutingNode {
    pub node_id: i64,
    pub gx: i64,
    pub gy: i64,
    pub sm_name: String,
}
pub struct SitePinNode {
    pub node_id: i64,
    pub gx: i64,
    pub gy: i64,
    pub site_x: i64,
    pub site_y: i64,
    pub site_type: i64,
    pub pin_index: i64,
}

type Edges = HashMap<i64, Vec<(i64, i64)>>;

pub struct Graph {
    pub num_nodes: usize,
    pub num_edges: usize,
    pub routing: Vec<RoutingNode>, // insertion order
    pub routing_ix: HashMap<i64, usize>,
    pub sitepin: Vec<SitePinNode>,
    pub sitepin_ix: HashMap<i64, usize>,
    pub out_edges: Edges,
    pub in_edges: Edges,
    pub grid_to_routing: HashMap<(i64, i64), BTreeMap<String, i64>>,
    pub site_to_pins: HashMap<(i64, i64, i64), BTreeMap<i64, i64>>,
}

impl Graph {
    fn r(&self, id: i64) -> Option<&RoutingNode> {
        self.routing_ix.get(&id).map(|&i| &self.routing[i])
    }
    fn s(&self, id: i64) -> Option<&SitePinNode> {
        self.sitepin_ix.get(&id).map(|&i| &self.sitepin[i])
    }
    fn sp_start(&self) -> i64 {
        self.sitepin.iter().map(|n| n.node_id).min().unwrap_or(self.num_nodes as i64)
    }
    fn out(&self, id: i64) -> &[(i64, i64)] {
        self.out_edges.get(&id).map_or(&[], |v| v.as_slice())
    }
    fn inp(&self, id: i64) -> &[(i64, i64)] {
        self.in_edges.get(&id).map_or(&[], |v| v.as_slice())
    }
}

fn insert_ordered<T>(v: &mut Vec<T>, ix: &mut HashMap<i64, usize>, id: i64, n: T) {
    match ix.get(&id) {
        Some(&i) => v[i] = n, // Python dict: same key keeps its position, value replaced
        None => {
            ix.insert(id, v.len());
            v.push(n);
        }
    }
}

pub fn build(data: &GraphFile) -> Result<Graph, String> {
    let pin = Regex::new(r"^SP_L(\d+)_(\d+)_(\d+)_p(\d+)$").unwrap();
    let num = |s: &str| s.parse::<i64>().map_err(|e| format!("{s}: {e}"));
    let (mut routing, mut routing_ix, mut sitepin, mut sitepin_ix) = (Vec::new(), HashMap::new(), Vec::new(), HashMap::new());
    for w in &data.wires {
        if let Some(m) = pin.captures(&w.name) {
            let n = SitePinNode { node_id: w.id, gx: w.x, gy: w.y, site_x: num(&m[2])?, site_y: num(&m[3])?, site_type: num(&m[1])?, pin_index: num(&m[4])? };
            insert_ordered(&mut sitepin, &mut sitepin_ix, w.id, n);
        } else {
            let n = RoutingNode { node_id: w.id, gx: w.x, gy: w.y, sm_name: w.name.clone() };
            insert_ordered(&mut routing, &mut routing_ix, w.id, n);
        }
    }
    let (mut out_edges, mut in_edges): (Edges, Edges) = (HashMap::new(), HashMap::new());
    for p in &data.pips {
        out_edges.entry(p.src).or_default().push((p.dst, p.cost));
        in_edges.entry(p.dst).or_default().push((p.src, p.cost));
    }
    let mut g = Graph {
        num_nodes: data.wires.len(),
        num_edges: data.pips.len(),
        routing,
        routing_ix,
        sitepin,
        sitepin_ix,
        out_edges,
        in_edges,
        grid_to_routing: HashMap::new(),
        site_to_pins: HashMap::new(),
    };
    for n in &g.routing {
        g.grid_to_routing.entry((n.gx, n.gy)).or_default().insert(n.sm_name.clone(), n.node_id);
    }
    for n in &g.sitepin {
        g.site_to_pins.entry((n.site_x, n.site_y, n.site_type)).or_default().insert(n.pin_index, n.node_id);
    }
    Ok(g)
}

pub fn summary(g: &Graph) -> String {
    let mut o = String::new();
    let _ = writeln!(o, "=== EFLX Routing Graph Summary ===");
    let _ = writeln!(o, "Total nodes: {}", g.num_nodes);
    let _ = writeln!(o, "  Routing nodes: {} (SM switches)", g.routing.len());
    let _ = writeln!(o, "  Site pin nodes: {} (CLB/IOB pins)", g.sitepin.len());
    let _ = writeln!(o, "Total edges: {}\n", g.num_edges);
    let pts: HashSet<(i64, i64)> = g.routing.iter().map(|n| (n.gx, n.gy)).collect();
    let xs: BTreeSet<i64> = pts.iter().map(|p| p.0).collect();
    let ys: BTreeSet<i64> = pts.iter().map(|p| p.1).collect();
    let _ = writeln!(o, "Grid: {}x{} = {} points", xs.len(), ys.len(), pts.len());
    let _ = writeln!(o, "  X range: {}..{}", xs.iter().next().unwrap(), xs.iter().next_back().unwrap());
    let _ = writeln!(o, "  Y range: {}..{}\n", ys.iter().next().unwrap(), ys.iter().next_back().unwrap());
    let mut sm: BTreeMap<&str, usize> = BTreeMap::new();
    for n in &g.routing {
        *sm.entry(&n.sm_name).or_insert(0) += 1;
    }
    let _ = writeln!(o, "SM types: {}", sm.len());
    for (k, v) in &sm {
        let _ = writeln!(o, "  {k}: {v} instances");
    }
    let _ = writeln!(o);
    let mut st: BTreeMap<String, usize> = BTreeMap::new();
    for n in &g.sitepin {
        *st.entry(format!("L{}", n.site_type)).or_insert(0) += 1;
    }
    let _ = writeln!(o, "Site pin types:");
    for (k, v) in &st {
        let _ = writeln!(o, "  {k}: {v} pins");
    }
    let _ = writeln!(o);
    let mut sites: BTreeMap<String, BTreeSet<(i64, i64)>> = BTreeMap::new();
    for &(sx, sy, t) in g.site_to_pins.keys() {
        sites.entry(format!("L{t}")).or_default().insert((sx, sy));
    }
    for (k, v) in &sites {
        let _ = writeln!(o, "  {k} sites: {}", v.len());
    }
    let _ = writeln!(o);
    let deg = |e: &Edges| -> Option<(f64, usize)> {
        if e.is_empty() {
            return None;
        }
        let sum: usize = e.values().map(|v| v.len()).sum();
        Some((sum as f64 / e.len() as f64, e.values().map(|v| v.len()).max().unwrap()))
    };
    if let Some((a, m)) = deg(&g.out_edges) {
        let _ = writeln!(o, "Out-degree: avg={a:.1}, max={m}");
    }
    if let Some((a, m)) = deg(&g.in_edges) {
        let _ = writeln!(o, "In-degree:  avg={a:.1}, max={m}");
    }
    let _ = writeln!(o);
    let sp = g.sp_start();
    let (mut rs, mut sr, mut rr) = (0, 0, 0);
    for (src, edges) in &g.out_edges {
        for (dst, _) in edges {
            match (*src < sp, *dst < sp) {
                (true, true) => rr += 1,
                (true, false) => rs += 1,
                (false, true) => sr += 1,
                _ => {}
            }
        }
    }
    let _ = writeln!(o, "Edge breakdown:");
    let _ = writeln!(o, "  Routing -> Routing: {rr}");
    let _ = writeln!(o, "  Routing -> SitePin: {rs}");
    let _ = writeln!(o, "  SitePin -> Routing: {sr}");
    o
}

/// Compact JSON exactly as Python's json.dump(separators=(',', ':')); wire names are ASCII.
pub fn export_json(g: &Graph) -> String {
    let q = |s: &str| serde_json::to_string(s).unwrap();
    let mut o = String::new();
    let _ = write!(o, "{{\"num_nodes\":{},\"num_edges\":{},\"num_routing_nodes\":{},\"num_sitepin_nodes\":{},\"routing_nodes\":{{", g.num_nodes, g.num_edges, g.routing.len(), g.sitepin.len());
    for (i, n) in g.routing.iter().enumerate() {
        let _ = write!(o, "{}\"{}\":{{\"grid_x\":{},\"grid_y\":{},\"sm_name\":{}}}", if i > 0 { "," } else { "" }, n.node_id, n.gx, n.gy, q(&n.sm_name));
    }
    o.push_str("},\"sitepin_nodes\":{");
    for (i, n) in g.sitepin.iter().enumerate() {
        let _ = write!(
            o,
            "{}\"{}\":{{\"grid_x\":{},\"grid_y\":{},\"site_x\":{},\"site_y\":{},\"site_type\":{},\"pin_index\":{}}}",
            if i > 0 { "," } else { "" },
            n.node_id, n.gx, n.gy, n.site_x, n.site_y, n.site_type, n.pin_index
        );
    }
    o.push_str("},\"edges\":[");
    let mut srcs: Vec<i64> = g.out_edges.keys().copied().collect();
    srcs.sort();
    let mut first = true;
    for s in srcs {
        for (d, c) in &g.out_edges[&s] {
            let _ = write!(o, "{}{{\"src\":{s},\"dst\":{d},\"cost\":{c}}}", if first { "" } else { "," });
            first = false;
        }
    }
    o.push_str("]}");
    o
}

fn node_label(g: &Graph, id: i64) -> String {
    if let Some(n) = g.r(id) {
        format!("[routing ({},{}) {}]", n.gx, n.gy, n.sm_name)
    } else if let Some(n) = g.s(id) {
        format!("[sitepin ({},{}) site=({},{})L{} pin={}]", n.gx, n.gy, n.site_x, n.site_y, n.site_type, n.pin_index)
    } else {
        "[unknown]".into()
    }
}

pub fn node(g: &Graph, id: i64) -> String {
    let mut o = String::new();
    if let Some(n) = g.r(id) {
        let _ = writeln!(o, "Node {id}: Routing node\n  Grid: ({}, {})\n  SM: {}", n.gx, n.gy, n.sm_name);
    } else if let Some(n) = g.s(id) {
        let _ = writeln!(o, "Node {id}: Site pin node\n  Grid: ({}, {})\n  Site: ({}, {}) L{}\n  Pin: {}", n.gx, n.gy, n.site_x, n.site_y, n.site_type, n.pin_index);
    } else {
        let _ = writeln!(o, "Node {id}: unknown (no metadata)");
    }
    let (out, inp) = (g.out(id), g.inp(id));
    let _ = writeln!(o, "  Out-edges ({}):", out.len());
    let mut s = out.to_vec();
    s.sort();
    for (d, c) in s {
        let _ = writeln!(o, "    -> {d} (cost={c}) {}", node_label(g, d));
    }
    let _ = writeln!(o, "  In-edges ({}):", inp.len());
    let mut s = inp.to_vec();
    s.sort();
    for (d, c) in s {
        let _ = writeln!(o, "    <- {d} (cost={c}) {}", node_label(g, d));
    }
    o
}

/// (stdout text, exit status)
pub fn site(g: &Graph, spec: &str) -> (String, i32) {
    let re = Regex::new(r"^(\d+),(\d+)L(\d+)").unwrap();
    let Some(m) = re.captures(spec) else {
        return (format!("Bad site spec: {} (expected X,YLT e.g. 0,0L0)\n", py_repr(spec)), 1);
    };
    let (sx, sy, st): (i64, i64, i64) = (m[1].parse().unwrap(), m[2].parse().unwrap(), m[3].parse().unwrap());
    let pins = match g.site_to_pins.get(&(sx, sy, st)) {
        Some(p) if !p.is_empty() => p,
        _ => return (format!("No pins found for site ({sx},{sy})L{st}\n"), 1),
    };
    let mut o = format!("Site ({sx},{sy})L{st}: {} pins\n", pins.len());
    for (idx, &nid) in pins {
        let n = g.s(nid).unwrap();
        let (out, inp) = (g.out(nid), g.inp(nid));
        let dir = if !out.is_empty() && inp.is_empty() {
            "OUT"
        } else if !inp.is_empty() && out.is_empty() {
            "IN"
        } else {
            "BIDIR"
        };
        let _ = writeln!(o, "  pin {idx:2}: node {nid}, grid ({},{}), {dir}, {} out, {} in", n.gx, n.gy, out.len(), inp.len());
    }
    (o, 0)
}

/// Python repr() of a str for the common case (single quotes unless the text has ' and no ").
fn py_repr(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut o = String::from(q);
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if c == q => {
                o.push('\\');
                o.push(c)
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                let _ = write!(o, "\\x{:02x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push(q);
    o
}

pub fn path(g: &Graph, src: i64, dst: i64) -> String {
    let mut dist: HashMap<i64, i64> = HashMap::from([(src, 0)]);
    let mut prev: HashMap<i64, i64> = HashMap::new();
    let mut heap = BinaryHeap::new();
    heap.push(Reverse((0i64, src)));
    while let Some(Reverse((d, u))) = heap.pop() {
        if u == dst {
            break;
        }
        if d > dist.get(&u).copied().unwrap_or(i64::MAX) {
            continue;
        }
        for &(v, cost) in g.out(u) {
            let nd = d + cost.max(1);
            if nd < dist.get(&v).copied().unwrap_or(i64::MAX) {
                dist.insert(v, nd);
                prev.insert(v, u);
                heap.push(Reverse((nd, v)));
            }
        }
    }
    if !prev.contains_key(&dst) && src != dst {
        return format!("No path from {src} to {dst}\n");
    }
    let mut p = vec![];
    let mut u = dst;
    while u != src {
        p.push(u);
        u = prev[&u];
    }
    p.push(src);
    p.reverse();
    let mut o = format!("Path from {src} to {dst}: {} nodes, cost={}\n", p.len(), dist[&dst]);
    for n in p {
        let _ = writeln!(o, "  {n} {}", node_label(g, n));
    }
    o
}

pub fn layout(g: &Graph) -> String {
    let mut grid: HashMap<(i64, i64), char> = HashMap::new();
    for n in &g.sitepin {
        match n.site_type {
            0 => grid.insert((n.gx, n.gy), 'C'),
            1 => grid.insert((n.gx, n.gy), 'M'),
            6 => grid.insert((n.gx, n.gy), 'I'),
            _ => None,
        };
    }
    let mut o = String::new();
    o.push_str("Chip floorplan (32x32 routing grid):\n  C=CLB, M=Memory CLB, I=IOB, .=routing only\n\n    ");
    for x in 0..32 {
        let _ = write!(o, "{x:2}");
    }
    o.push('\n');
    for y in 0..32 {
        let _ = write!(o, "{y:2}  ");
        for x in 0..32 {
            let _ = write!(o, " {}", grid.get(&(x, y)).copied().unwrap_or('.'));
        }
        o.push('\n');
    }
    o.push_str("\nCLB (L0) placement mapping:\n  Placer (X,Y) to Grid (gx,gy)\n");
    for sy in 0..10 {
        for sx in 0..14 {
            if let Some(pins) = g.site_to_pins.get(&(sx, sy, 0)) {
                if let Some(&nid) = pins.get(&0) {
                    let n = g.s(nid).unwrap();
                    let _ = writeln!(o, "  CLB({sx:2},{sy}): grid ({:2},{:2})", n.gx, n.gy);
                }
            }
        }
        if sy < 9 {
            o.push('\n');
        }
    }
    o.push_str("\nSM hierarchy (routing node types):\n  U/D = Up/Down direction\n  Level 0-1: local (within CLB pair)\n  Level 3-5: mid-range\n  Level 13: long-range (chip-spanning)\n\n");
    let (gx, gy) = (16, 16);
    let _ = writeln!(o, "SM connectivity at grid ({gx},{gy}):");
    if let Some(sms) = g.grid_to_routing.get(&(gx, gy)) {
        for (name, &nid) in sms {
            let (out, inp) = (g.out(nid), g.inp(nid));
            let reach = |edges: &[(i64, i64)]| -> i64 {
                edges.iter().filter_map(|(d, _)| g.r(*d)).map(|n| (n.gx - gx).abs() + (n.gy - gy).abs()).max().unwrap_or(0)
            };
            let _ = writeln!(o, "  {name:10}: {:2} out (reach {:2}), {:2} in (reach {:2})", out.len(), reach(out), inp.len(), reach(inp));
        }
    }
    o
}

pub fn load(path: &std::path::Path) -> Result<Graph, String> {
    build(&read_graph_file(path)?)
}
