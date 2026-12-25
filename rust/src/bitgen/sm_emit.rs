// SPDX-License-Identifier: GPL-3.0-or-later
//! bitgen/sm_emit.py: the switch-matrix writes of a routed design. Python dict/set iteration order is kept where it
//! can change the result (`used`, `writes`: insertion-ordered); sets whose order cannot matter are plain sets.

use super::bitstream::Image;
use super::rgraph::{Node, RGraph};
use super::{coords, database, slice_output, sm_routing, sm_writer};
use crate::hb_emit::Od;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub type Key = (i64, char, i64, i64);
pub type Tile = (i64, i64);

#[derive(Clone, Copy, Debug)]
pub struct Hop {
    pub sx: i64,
    pub sy: i64,
    pub dx: i64,
    pub dy: i64,
    pub level: i64,
    pub branch: i64,
    pub index: i64,
    pub j: i64,
}

pub fn template_path() -> std::path::PathBuf {
    database::db_dir().join("template.bin")
}

pub fn sm_name(k: Key) -> String {
    format!("{}{}B{}N{}", k.1, k.0, k.2, k.3)
}

pub fn node_key(g: &RGraph, nid: i64) -> Key {
    match &g.nodes[nid as usize] {
        Node::Sm(s) => s.key(),
        Node::Pin(_) => panic!("AttributeError: 'PinNode' object has no attribute 'key'"),
    }
}

pub fn value_for(key: Key, src: Option<Key>, timed: bool, tval: i64, active: bool) -> Option<i64> {
    let (level, direction, branch, ni) = key;
    let src = src?;
    let (s_lvl, s_dir, s_br, s_idx) = src;
    let s_down = if s_dir == 'D' { 1 } else { 0 };
    if level == 5 && direction == 'U' {
        return sm_writer::level5_up_value(s_lvl, s_br, s_idx);
    }
    if level == 0 && direction == 'D' {
        return sm_writer::level0_down_value(s_lvl, s_br, s_idx, s_down);
    }
    if level == 5 && direction == 'D' {
        return sm_writer::level5_down(branch, s_lvl, s_br, s_idx, s_down);
    }
    if level == 3 && direction == 'D' {
        return sm_writer::level3_down(branch, s_lvl, s_br, s_idx, s_down);
    }
    if level == 1 && direction == 'D' {
        if s_lvl == 1 && s_dir == 'U' {
            return sm_writer::level1_down(s_br, active);
        }
        if s_lvl == 4 {
            return Some(sm_writer::level1_down_src4(s_br, s_down));
        }
        if s_lvl == 5 && s_dir == 'D' {
            return sm_writer::level1_down_src5(s_br, s_idx);
        }
        if s_lvl == 3 {
            return Some(sm_writer::level1_down_src3(s_br, s_down, timed));
        }
        return None;
    }
    if level == 4 && direction == 'D' {
        let zero = |_: &super::delay_model::Edge| 0.0;
        let (mut s1, s2) = sm_writer::level4_down(s_lvl, s_down, s_br, s_idx, branch, Some(&zero), None)?;
        if s_lvl == 5 && s_dir == 'D' && s_br > 0 {
            s1 = if timed { s_br - 1 } else { 0 };
        }
        return Some(sm_writer::level4_down_value(branch, Some(s1), Some(s2)));
    }
    sm_routing::compute_select(level, direction, branch, ni, &sm_name(src), tval)
}

/// {tile: {key: nid}} for the SM nodes; a later node with the same key wins (like Python's sm_at).
pub struct SmIndex {
    map: HashMap<Tile, HashMap<Key, i64>>,
}

impl SmIndex {
    pub fn new(g: &RGraph) -> Self {
        let mut map: HashMap<Tile, HashMap<Key, i64>> = HashMap::new();
        for n in &g.nodes[..g.n_sm] {
            if let Node::Sm(s) = n {
                map.entry((s.x, s.y)).or_default().insert(s.key(), s.nid);
            }
        }
        SmIndex { map }
    }
    pub fn get(&self, t: Tile, k: Key) -> Option<i64> {
        self.map.get(&t).and_then(|m| m.get(&k)).copied()
    }
}

pub fn sel_val(words: &[u32], x: i64, y: i64, key: Key) -> i64 {
    let mut v = 0i64;
    for (i, (bl, wl)) in sm_routing::sm_bl_wl(key.0, key.1, key.2, key.3).expect("KeyError: SM_BL_WL").iter().enumerate() {
        let (wi, bit) = coords::trace_to_word_bit(x, y, *bl, *wl);
        let n = words.len() as i64;
        let j = if wi < 0 { wi + n } else { wi };
        assert!(j >= 0 && j < n, "IndexError: list index out of range");
        v |= (((words[j as usize] >> bit) & 1) as i64) << i;
    }
    v
}

fn write_value(img: &mut Image, x: i64, y: i64, key: Key, val: i64) {
    for (i, (bl, wl)) in sm_routing::sm_bl_wl(key.0, key.1, key.2, key.3).unwrap().iter().enumerate() {
        img.set_trace_bit(x, y, *bl, *wl, (val >> i) & 1 != 0);
    }
}

type Write = (Tile, Key, i64);

fn corner_writes() -> Vec<Write> {
    let t = (0, 31);
    let out_t = (1, 31);
    let mut out: Vec<Write> = vec![
        (t, (1, 'D', 0, 1), sm_writer::level1_down_src5(1, 0).unwrap()),
        (t, (0, 'D', 0, 0), sm_writer::level0_down_value(1, 1, 0, 1).unwrap()),
        (t, (1, 'U', 0, 0), 3),
    ];
    out.extend(apparatus_writes(t, true));
    for br in [0, 1, 3] {
        out.push((out_t, (0, 'U', br, 0), slice_output::formula_bit_27_14(0)));
    }
    out
}

fn apparatus_writes(tile: Tile, enabled: bool) -> Vec<Write> {
    let on = if enabled { 3 } else { 0 };
    let mut out = Vec::new();
    for br in [1, 4] {
        out.push((tile, (3, 'U', br, 0), on));
    }
    for br in [2, 5] {
        out.push((tile, (4, 'U', br, 0), on));
    }
    let (s1, s2) = if enabled { (0, 3) } else { (1, 0) };
    for br in [2, 5] {
        out.push((tile, (4, 'D', br, 0), sm_writer::level4_down_value(br, Some(s1), Some(s2))));
    }
    let root = if enabled { sm_writer::level5_up_value(1, 0, 0) } else { sm_writer::level5_up_value(1, 1, 0) }.unwrap();
    for ni in [0, 1] {
        out.push((tile, (5, 'U', 0, ni), root));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn resolve_source(
    g: &RGraph,
    idx: &SmIndex,
    tile: Tile,
    key: Key,
    net_set: &HashSet<i64>,
    dest: &HashMap<(Tile, Key), Tile>,
    mux2net: &HashMap<(Tile, Key), usize>,
    net: Option<usize>,
) -> Option<Key> {
    let node = idx.get(tile, key)?;
    let preds: Vec<(Tile, Key)> = g.radj.get(&node).map(|v| v.as_slice()).unwrap_or(&[]).iter().filter(|(p, _)| g.is_sm(*p) && net_set.contains(p)).map(|(p, _)| {
        let n = match &g.nodes[*p as usize] {
            Node::Sm(s) => s,
            _ => unreachable!(),
        };
        ((n.x, n.y), n.key())
    }).collect();
    if preds.is_empty() {
        return None;
    }
    let on_net = |p: &(Tile, Key)| net.is_some() && mux2net.get(p).copied() == net;
    let feeders: Vec<&(Tile, Key)> = preds.iter().filter(|p| dest.get(*p) == Some(&tile)).collect();
    if !feeders.is_empty() {
        return Some(feeders.iter().find(|p| on_net(p)).unwrap_or(&feeders[0]).1);
    }
    let same: Vec<&(Tile, Key)> = preds.iter().filter(|p| p.0 == tile).collect();
    if !same.is_empty() {
        return Some(same.iter().find(|p| on_net(p)).unwrap_or(&same[0]).1);
    }
    Some(preds[0].1)
}

const IDLE_ON_LEVEL1: [(i64, char); 1] = [(0, 'D')];
const IDLE_ON_LEVEL5: [(i64, char); 2] = [(1, 'D'), (3, 'D')];

pub struct EmitArgs<'a> {
    pub nets: &'a [(usize, Vec<Hop>)],
    pub bound_ports: &'a BTreeMap<(i64, i64, i64), i64>,
    pub input_tiles: &'a BTreeSet<Tile>,
    pub timed: bool,
    pub exit_select: Option<&'a HashMap<(Tile, Key), i64>>,
    pub driver_pin: Option<&'a HashMap<usize, i64>>,
}

/// Returns the image and the number of SM nodes written; Err = the Python exception text.
pub fn emit_design(g: &RGraph, a: &EmitArgs, mut image: Image) -> Result<(Image, usize), String> {
    let idx = SmIndex::new(g);
    let tmpl = Image::from_template(&template_path())?;
    let tmpl_words = &tmpl.words;
    let mut used: Od<(Tile, Key), Option<Key>> = Od::new();
    let mut dest: HashMap<(Tile, Key), Tile> = HashMap::new();
    let mut mux2net: HashMap<(Tile, Key), usize> = HashMap::new();
    let mut net_nodes: HashMap<usize, HashSet<i64>> = HashMap::new();
    for (nid, hops) in a.nets {
        let mut delivered: HashMap<Tile, Vec<(Tile, Key)>> = HashMap::new();
        let mut nodes: HashSet<i64> = HashSet::new();
        for h in hops {
            let (ft, tt) = ((h.sx, h.sy), (h.dx, h.dy));
            let key: Key = (h.level, if h.j != 0 { 'D' } else { 'U' }, h.branch, h.index);
            let m = idx.get(ft, key);
            let feeds = delivered.get(&ft).cloned().unwrap_or_default();
            let into: HashSet<i64> = match m {
                Some(m) => g.radj.get(&m).map(|v| v.iter().map(|p| p.0).collect()).unwrap_or_default(),
                None => HashSet::new(),
            };
            let fed: Vec<Key> = feeds.iter().filter(|(t, k)| idx.get(*t, *k).map_or(false, |n| into.contains(&n))).map(|(_, k)| *k).collect();
            let src = if let Some(l) = fed.last() {
                Some(*l)
            } else {
                feeds.last().map(|f| f.1)
            };
            *used.entry((ft, key), || None) = src;
            delivered.entry(tt).or_default().push((ft, key));
            dest.insert((ft, key), tt);
            mux2net.insert((ft, key), *nid);
            if let Some(m) = m {
                nodes.insert(m);
                let adj = g.adj.get(&m).map(|v| v.as_slice()).unwrap_or(&[]);
                let radj = g.radj.get(&m).map(|v| v.as_slice()).unwrap_or(&[]);
                for (x, _) in adj.iter().chain(radj.iter()) {
                    if g.is_sm(*x) && g.nodes[*x as usize].xy() == tt {
                        nodes.insert(*x);
                    }
                }
            }
        }
        net_nodes.entry(*nid).or_default().extend(nodes);
    }
    let mut writes: Od<(Tile, Key), Option<i64>> = Od::new();
    macro_rules! setdefault {
        ($k:expr, $v:expr) => {{
            let k = $k;
            if !writes.map.contains_key(&k) {
                writes.order.push(k);
                writes.map.insert(k, $v);
            }
        }};
    }
    let in_used = |used: &Od<(Tile, Key), Option<Key>>, t: Tile, k: Key| used.map.contains_key(&(t, k));
    let onetile_1u: HashSet<Tile> = used.order.iter().filter(|(_, k)| k.0 == 1 && k.1 == 'U').map(|(t, _)| *t).collect();
    let _ = &onetile_1u; // has_1u is unused by value_for
    let (mut active_l1d, mut bounce_l1d): (HashSet<(Tile, Key)>, HashSet<(Tile, Key)>) = (HashSet::new(), HashSet::new());
    for (_nid, hops) in a.nets {
        let down_tiles: HashSet<Tile> = hops.iter().filter(|h| h.level == 0 && h.j == 1).map(|h| (h.sx, h.sy)).collect();
        let bounce_tiles: HashSet<Tile> = hops.iter().filter(|h| h.level == 1 && h.j == 0 && (h.sx, h.sy) == (h.dx, h.dy)).map(|h| (h.sx, h.sy)).collect();
        for h in hops {
            if h.level != 1 || h.j != 1 {
                continue;
            }
            let k = ((h.sx, h.sy), (1, 'D', h.branch, h.index));
            if down_tiles.contains(&(h.sx, h.sy)) {
                active_l1d.insert(k);
            }
            if bounce_tiles.contains(&(h.sx, h.sy)) {
                bounce_l1d.insert(k);
            }
        }
    }
    let used_items: Vec<((Tile, Key), Option<Key>)> = used.order.iter().map(|k| (*k, used.map[k])).collect();
    for &((tile, key), rsrc) in &used_items {
        let (x, y) = tile;
        if sm_routing::sm_bl_wl(key.0, key.1, key.2, key.3).is_none() {
            continue;
        }
        let mut src = rsrc;
        if key.1 == 'D' && (key.0 == 0 || key.0 == 5) {
            if let Some(r) = rsrc {
                if r.1 == 'D' && r.2 == 0 && r.0 == key.0 {
                    let this_net = mux2net.get(&(tile, key)).copied();
                    let empty = HashSet::new();
                    let ns = this_net.and_then(|n| net_nodes.get(&n)).unwrap_or(&empty);
                    src = resolve_source(g, &idx, tile, key, ns, &dest, &mux2net, this_net).or(rsrc);
                }
            }
        }
        if key.0 == 0 && key.1 == 'U' {
            if a.input_tiles.contains(&tile) {
                setw(&mut writes, (tile, key), Some(1 - x.rem_euclid(2)));
            } else {
                let mut pin = a.exit_select.and_then(|e| e.get(&(tile, key)).copied());
                if pin.is_none() {
                    pin = a.driver_pin.and_then(|d| mux2net.get(&(tile, key)).and_then(|n| d.get(n)).copied());
                }
                setw(&mut writes, (tile, key), Some(pin.unwrap_or(1 - y.rem_euclid(2))));
            }
            continue;
        }
        let active = (key.0 == 1 && key.1 == 'D' && src.map_or(false, |s| s.0 == 1 && s.1 == 'U')) || active_l1d.contains(&(tile, key));
        let v = value_for(key, src, a.timed, sel_val(tmpl_words, x, y, key), active);
        if v.is_some() {
            setw(&mut writes, (tile, key), v);
        }
    }
    let exit_tiles: BTreeSet<Tile> = used.order.iter().filter(|(_, k)| k.0 == 0 && k.1 == 'U').map(|(t, _)| *t).collect();
    let climb_tiles: BTreeSet<Tile> = used.order.iter().filter(|(_, k)| k.0 == 1 && k.1 == 'U').map(|(t, _)| *t).collect();
    for &(x, y) in exit_tiles.intersection(&climb_tiles) {
        for br in 0..4 {
            let k: Key = (1, 'U', br, 0);
            if idx.get((x, y), k).is_none() || in_used(&used, (x, y), k) {
                continue;
            }
            setdefault!(((x, y), k), Some(0));
        }
    }
    for &((tile, key), rsrc) in &used_items {
        if (key.0, key.1) != (1, 'D') {
            continue;
        }
        let state = if rsrc.map_or(false, |r| r.0 >= 3) {
            true
        } else if bounce_l1d.contains(&(tile, key)) {
            false
        } else {
            continue;
        };
        for (t, k, v) in apparatus_writes(tile, state) {
            if !in_used(&used, t, k) {
                setdefault!((t, k), Some(v));
            }
        }
    }
    let longline_tiles: HashSet<Tile> = used.order.iter().filter(|(_, k)| k.0 == 13).map(|(t, _)| *t).collect();
    for &((tile, key), _) in &used_items {
        if key.0 == 5 && key.1 == 'U' && longline_tiles.contains(&tile) {
            for (t, k, v) in apparatus_writes(tile, false) {
                if !in_used(&used, t, k) && (k.0, k.1) != (4, 'D') {
                    setdefault!((t, k), Some(v));
                }
            }
        }
    }
    let on_net: HashSet<i64> = used.order.iter().filter_map(|(t, k)| idx.get(*t, *k)).collect();
    for &nid in &on_net {
        let (level, direction) = {
            let k = node_key(g, nid);
            (k.0, k.1)
        };
        if direction != 'D' || (level != 1 && level != 5) {
            continue;
        }
        for (m, _) in g.adj.get(&nid).map(|v| v.as_slice()).unwrap_or(&[]) {
            if !g.is_sm(*m) || on_net.contains(m) {
                continue;
            }
            let mux = match &g.nodes[*m as usize] {
                Node::Sm(s) => s,
                _ => continue,
            };
            let mk = mux.key();
            let idle: &[(i64, char)] = if level == 1 { &IDLE_ON_LEVEL1 } else { &IDLE_ON_LEVEL5 };
            if !idle.contains(&(mk.0, mk.1)) || sm_routing::sm_bl_wl(mk.0, mk.1, mk.2, mk.3).is_none() {
                continue;
            }
            let free: Vec<Key> = g
                .radj
                .get(m)
                .map(|v| v.as_slice())
                .unwrap_or(&[])
                .iter()
                .filter(|(p, _)| g.is_sm(*p) && !on_net.contains(p) && {
                    let k = node_key(g, *p);
                    (k.0, k.1) == (level, 'D')
                })
                .map(|(p, _)| node_key(g, *p))
                .collect();
            if let Some(f) = free.first() {
                setdefault!(((mux.x, mux.y), mk), value_for(mk, Some(*f), a.timed, 0, false));
            }
        }
    }
    for (t, k, v) in corner_writes() {
        setdefault!((t, k), Some(v));
    }
    for (&(x, y, br), &port) in a.bound_ports {
        let k: Key = (0, 'U', br, 0);
        if in_used(&used, (x, y), k) {
            continue;
        }
        setdefault!(((x, y), k), Some(slice_output::formula_bit_27_14(port)));
    }
    for &(x, y) in a.input_tiles {
        for br in 0..4 {
            let k: Key = (0, 'U', br, 0);
            if idx.get((x, y), k).is_some() {
                setdefault!(((x, y), k), Some(x.rem_euclid(2)));
            }
        }
    }
    let mut n = 0;
    for wk in &writes.order {
        let ((x, y), key) = *wk;
        if sm_routing::sm_bl_wl(key.0, key.1, key.2, key.3).is_none() {
            continue;
        }
        let v = writes.map[wk].ok_or("TypeError: unsupported operand type(s) for >>: 'NoneType' and 'int'")?;
        write_value(&mut image, x, y, key, v);
        n += 1;
    }
    Ok((image, n))
}

/// `writes[k] = v`: replace in place or append.
fn setw(writes: &mut Od<(Tile, Key), Option<i64>>, k: (Tile, Key), v: Option<i64>) {
    *writes.entry(k, || None) = v;
}
