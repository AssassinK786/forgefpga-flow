// SPDX-License-Identifier: GPL-3.0-or-later
//! tools/route_bits.py: the switch-matrix bits of a routed design (route.bin) and lut_inputs.json.
//! Python `sys.exit(msg)` becomes Err("\u{1}msg") (message on stderr, exit status 1, no tool prefix).

use crate::bitgen::bitstream::Image;
use crate::bitgen::rgraph::{self, Node, RGraph};
use crate::bitgen::sm_emit::{self, EmitArgs, Hop, Key, Tile};
use crate::bitgen::{database, sm_routing};
use crate::hb_emit::Od;
use crate::ojson::{self, int, Value};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;

const N_GRAPH: i64 = 48544;
const N_SM: i64 = 40960;
const POOL_MAP: [i64; 4] = [1, 3, 0, 2];

fn exit(msg: String) -> String {
    format!("\u{1}{msg}")
}

#[derive(Deserialize)]
struct Net {
    name: String,
    pips: Vec<(i64, i64)>,
}
#[derive(Deserialize)]
struct Routing {
    nets: Vec<Net>,
    pad_nodes: Vec<(i64, String)>,
    #[serde(default)]
    compensated: Vec<String>,
    #[serde(default)]
    checked: Vec<String>,
}

fn is_const(name: &str) -> bool {
    name == "$PACKER_GND" || name == "$PACKER_VCC"
}

fn sm(g: &RGraph, n: i64) -> &rgraph::SMNode {
    match &g.nodes[n as usize] {
        Node::Sm(s) => s,
        Node::Pin(_) => panic!("AttributeError: 'PinNode' object has no attribute 'level'"),
    }
}

fn kids_of(pips: &[(i64, i64)]) -> (Od<i64, Vec<i64>>, HashSet<i64>) {
    let mut kids: Od<i64, Vec<i64>> = Od::new();
    let mut has_parent = HashSet::new();
    for &(a, b) in pips {
        kids.entry(a, Vec::new).push(b);
        has_parent.insert(b);
    }
    (kids, has_parent)
}

fn net_hops(g: &RGraph, pips: &[(i64, i64)], exit_select: &mut HashMap<(Tile, Key), i64>) -> Result<Vec<Hop>, String> {
    let (kids, has_parent) = kids_of(pips);
    let roots: Vec<i64> = kids.order.iter().copied().filter(|a| !has_parent.contains(a)).collect();
    let parent: HashMap<i64, i64> = pips.iter().map(|&(a, b)| (b, a)).collect();
    let tile = |n: i64| g.nodes[n as usize].xy();
    let (mut hops, mut order, mut seen) = (Vec::new(), VecDeque::from(roots), HashSet::new());
    while let Some(n) = order.pop_front() {
        if !seen.insert(n) {
            continue;
        }
        if let Some(k) = kids.map.get(&n) {
            order.extend(k.iter().copied());
        }
        if n >= N_SM {
            continue;
        }
        let node = sm(g, n);
        let (sx, sy) = (node.x, node.y);
        if node.level == 0 && node.direction == 'U' {
            let fanin: Vec<i64> = g.radj.get(&n).map(|v| v.iter().map(|p| p.0).collect()).unwrap_or_default();
            let par = parent.get(&n).copied();
            let pos = par.and_then(|p| fanin.iter().position(|f| *f == p));
            let Some(pos) = pos else {
                return Err(exit(format!("{}@({sx},{sy}) is not fed by a pin of its fan-in", node.sm_name())));
            };
            exit_select.insert(((sx, sy), node.key()), pos as i64);
        }
        let dests: BTreeSet<Tile> = kids.map.get(&n).map(|v| v.iter().filter(|&&k| k < N_GRAPH).map(|&k| tile(k)).collect()).unwrap_or_default();
        let dests: Vec<Tile> = if dests.is_empty() { vec![(sx, sy)] } else { dests.into_iter().collect() };
        for (dx, dy) in dests {
            hops.push(Hop { sx, sy, dx, dy, level: node.level, branch: node.branch, index: node.index, j: (node.direction == 'D') as i64 });
        }
    }
    Ok(hops)
}

fn site_xy(site: &str) -> (i64, i64) {
    let (a, rest) = site.split_once(',').unwrap();
    let b: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    (a.parse().unwrap(), b.parse().unwrap())
}

fn pool_inputs(g: &RGraph, routing: &Routing) -> Result<Value, String> {
    let mut by_site_pin: HashMap<(&str, i64), Vec<i64>> = HashMap::new();
    for node in &g.nodes[N_SM as usize..] {
        if let Node::Pin(p) = node {
            by_site_pin.entry((p.site.as_str(), p.pin)).or_default().push(p.nid);
        }
    }
    let mut out = Vec::new();
    for net in &routing.nets {
        let mut parent: Od<i64, i64> = Od::new();
        for &(a, b) in &net.pips {
            *parent.entry(b, || 0) = a;
        }
        for dst in &parent.order {
            let src = parent.map[dst];
            if !(N_SM <= *dst && *dst < N_GRAPH) || src >= N_SM {
                continue;
            }
            let pin = match &g.nodes[*dst as usize] {
                Node::Pin(p) => p,
                _ => continue,
            };
            if pin.pin >= 24 {
                continue;
            }
            let site = pin.site.as_str();
            if pin.pin % 6 >= 4 {
                let (sx, sy) = site_xy(site);
                if site.rsplit_once('L').map_or(false, |(_, l)| l == "0") {
                    out.push(Value::Arr(vec![int(sx), int(sy), int(100 + pin.pin), int(sm(g, src).branch)]));
                }
                continue;
            }
            let ids = by_site_pin.get(&(site, pin.pin - pin.pin % 6)).ok_or_else(|| format!("KeyError: ('{site}', {})", pin.pin - pin.pin % 6))?;
            let fanin: Vec<i64> = ids.iter().flat_map(|n| g.radj.get(n).map(|v| v.as_slice()).unwrap_or(&[]).iter().map(|f| f.0)).collect();
            if fanin.len() == 1 {
                continue;
            }
            let Some(pos) = fanin.iter().position(|f| *f == src) else {
                return Err(exit(format!("pool pin {} of {site} fed by a node outside its fan-in", pin.pin)));
            };
            let (sx, sy) = site_xy(site);
            out.push(Value::Arr(vec![int(sx), int(sy), int(pin.pin), int(POOL_MAP[pos])]));
        }
    }
    Ok(Value::Arr(out))
}

fn inverting_paths(g: &RGraph, routing: &Routing, virt: &HashMap<i64, &str>) -> Vec<(String, String, i64)> {
    let mut out = Vec::new();
    for net in &routing.nets {
        if is_const(&net.name) {
            continue;
        }
        let (kids, has_parent) = kids_of(&net.pips);
        let mut stack: Vec<(i64, i64)> = kids.order.iter().filter(|r| !has_parent.contains(r)).map(|&r| (r, 0)).collect();
        while let Some((n, mut k)) = stack.pop() {
            if n < N_SM && sm(g, n).level == 13 && sm(g, n).direction == 'U' {
                k += 1;
            }
            match kids.map.get(&n) {
                None => {
                    if k % 2 != 0 {
                        out.push((net.name.clone(), virt.get(&n).map_or_else(|| n.to_string(), |s| s.to_string()), k));
                    }
                }
                Some(c) => stack.extend(c.iter().map(|&c| (c, k))),
            }
        }
    }
    out
}

fn followed_enables(g: &RGraph, idx: &sm_emit::SmIndex, routing: &Routing, virt: &HashMap<i64, &str>, words: &[u32]) -> Result<(Vec<(String, String)>, Vec<(String, String)>), String> {
    let _ = idx;
    let on_net: HashSet<i64> = routing.nets.iter().flat_map(|n| n.pips.iter().flat_map(|p| [p.0, p.1])).filter(|n| *n < N_SM).collect();
    let template = Image::from_template(&sm_emit::template_path())?.words;
    let mut moved = Vec::new();
    let selected = |nid: i64| -> Vec<i64> {
        let node = sm(g, nid);
        let held = sm_emit::sel_val(words, node.x, node.y, node.key());
        g.radj
            .get(&nid)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
            .iter()
            .filter(|(p, _)| g.is_sm(*p) && sm_emit::value_for(node.key(), Some(sm(g, *p).key()), false, held, true) == Some(held))
            .map(|(p, _)| *p)
            .collect()
    };
    let virt_s = |b: i64| virt.get(&b).copied().unwrap_or("");
    let driven_oe: HashSet<&str> = routing.nets.iter().flat_map(|n| n.pips.iter()).filter(|(_, b)| virt_s(*b).ends_with("/OE")).map(|(_, b)| &virt_s(*b)[..virt_s(*b).len() - 3]).collect();
    let mut out = Vec::new();
    for net in &routing.nets {
        let parent: HashMap<i64, i64> = net.pips.iter().map(|&(a, b)| (b, a)).collect();
        for &(a, b) in &net.pips {
            if !virt_s(b).ends_with("/PAD") || parent.get(&a).copied().unwrap_or(N_SM) >= N_SM {
                continue;
            }
            let vb = virt[&b];
            if driven_oe.contains(&vb[..vb.len() - 4]) {
                continue;
            }
            let data = sm(g, parent[&a]).branch;
            let want = if data == 0 { 1 } else { 0 };
            let enable = g
                .radj
                .get(&a)
                .ok_or("KeyError: radj")?
                .iter()
                .map(|m| m.0)
                .find(|&m| g.is_sm(m) && sm(g, m).branch == want)
                .ok_or("RuntimeError: generator raised StopIteration")?;
            let mut front = vec![enable];
            for _ in 0..2 {
                if !front.is_empty() && !on_net.contains(&front[0]) {
                    let node = sm(g, front[0]);
                    if sm_emit::sel_val(words, node.x, node.y, node.key()) != sm_emit::sel_val(&template, node.x, node.y, node.key()) {
                        moved.push((vb.to_string(), node.sm_name()));
                    }
                    front = selected(front[0]);
                }
            }
            for n in front {
                if on_net.contains(&n) {
                    out.push((vb.to_string(), sm(g, n).sm_name()));
                }
            }
        }
    }
    Ok((out, moved))
}

const CLOCK_SELECTS: [(i64, i64); 2] = [(5912, 17), (5934, 19)];

fn load_clock_entry() -> Result<Vec<(i64, i64, i64)>, String> {
    let p = database::db_dir().join("clock_w0.json");
    let v: Vec<Vec<i64>> = serde_json::from_slice(&std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?).map_err(|e| format!("{}: {e}", p.display()))?;
    v.into_iter()
        .filter(|x| !CLOCK_SELECTS.contains(&(x[0], x[1])))
        .map(|x| if x.len() == 3 { Ok((x[0], x[1], x[2])) } else { Err("ValueError: clock_w0 entry is not (word, bit, value)".to_string()) })
        .collect()
}

pub fn run(routing_path: &Path, output: &Path, lut_inputs: &Path, log: &mut dyn FnMut(&str)) -> Result<String, String> {
    let text = std::fs::read_to_string(routing_path).map_err(|e| format!("{}: {e}", routing_path.display()))?;
    let routing: Routing = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", routing_path.display()))?;
    let g = rgraph::load(None)?;
    let (mut nets, mut exit_select): (Vec<(usize, Vec<Hop>)>, HashMap<(Tile, Key), i64>) = (Vec::new(), HashMap::new());
    for (i, net) in routing.nets.iter().enumerate() {
        if is_const(&net.name) {
            continue;
        }
        let hops = net_hops(&g, &net.pips, &mut exit_select)?;
        if !hops.is_empty() {
            nets.push((i, hops));
        }
    }
    let virt: HashMap<i64, &str> = routing.pad_nodes.iter().map(|(i, n)| (*i, n.as_str())).collect();
    let compensated: HashSet<&str> = routing.compensated.iter().chain(routing.checked.iter()).map(|s| s.as_str()).collect();
    let mut bad = false;
    for (net, sink, k) in inverting_paths(&g, &routing, &virt) {
        if compensated.contains(sink.as_str()) {
            continue;
        }
        let kind = sink.rsplit('/').next().unwrap();
        log(&format!("route_bits: {net} -> {sink} crosses {k} inverting level-13-up hop(s){}", if kind == "PAD" { "" } else { " -- the LUT would see its input inverted" }));
        bad |= kind != "PAD";
    }
    if bad {
        return Err(exit("route_bits: inverted LUT inputs are not compensated yet".into()));
    }
    let mut base = Image::from_template(&sm_emit::template_path())?;
    for (w, b, v) in load_clock_entry()? {
        let (w, b) = (w as usize, b as u32);
        base.words[w] = if v != 0 { base.words[w] | 1 << b } else { base.words[w] & !(1 << b) };
    }
    let (bound, tiles) = (BTreeMap::new(), BTreeSet::new());
    let args = EmitArgs { nets: &nets, bound_ports: &bound, input_tiles: &tiles, timed: false, exit_select: Some(&exit_select), driver_pin: None };
    let (image, n) = sm_emit::emit_design(&g, &args, base)?;
    let words = image.words;
    let idx = sm_emit::SmIndex::new(&g);
    let (followed, moved) = followed_enables(&g, &idx, &routing, &virt, &words)?;
    if let Some((pad, wire)) = followed.first() {
        return Err(exit(format!("route_bits: the enable of {pad} would follow the net on {wire}: every line it could rest on is in use")));
    }
    if let Some((pad, wire)) = moved.first() {
        return Err(exit(format!("route_bits: the enable of {pad} would leave the line it is known to hold on: a net is on the one {wire} rests on")));
    }
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    std::fs::write(output, bytes).map_err(|e| format!("{}: {e}", output.display()))?;
    std::fs::write(lut_inputs, ojson::dumps(&pool_inputs(&g, &routing)?, None)).map_err(|e| format!("{}: {e}", lut_inputs.display()))?;
    let hops: usize = nets.iter().map(|(_, h)| h.len()).sum();
    let _ = sm_routing::sm_bl_wl;
    Ok(format!("route_bits: {} nets, {hops} hops, {n} SM nodes written -> {}", nets.len(), output.display()))
}

#[cfg(test)]
mod tests {
    /// route.bin and lut_inputs.json byte-for-byte against the Python outputs in golden/.
    #[test]
    fn golden_bytes() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        if !crate::bitgen::database::graph_path().is_file() {
            eprintln!("skipped: no chip database");
            return;
        }
        let tmp = std::env::temp_dir().join(format!("route_bits_test_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        for d in ["blink", "distram", "io_tristate"] {
            let g = root.join("golden").join(d);
            let msg = super::run(&g.join("routing.json"), &tmp.join("r.bin"), &tmp.join("l.json"), &mut |m| panic!("unexpected: {m}")).unwrap();
            assert!(msg.starts_with("route_bits: "), "{msg}");
            assert_eq!(std::fs::read(tmp.join("r.bin")).unwrap(), std::fs::read(g.join("route.bin")).unwrap(), "{d} route.bin");
            assert_eq!(std::fs::read(tmp.join("l.json")).unwrap(), std::fs::read(g.join("lut_inputs.json")).unwrap(), "{d} lut_inputs.json");
        }
        std::fs::remove_dir_all(&tmp).ok();
    }

    /// Without the compensation lists the inverted paths are reported (messages as in Python) and the tool exits 1.
    #[test]
    fn uncompensated_is_an_error() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        if !crate::bitgen::database::graph_path().is_file() {
            return;
        }
        let tmp = std::env::temp_dir().join(format!("route_bits_test2_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut r = crate::ojson::parse(&std::fs::read_to_string(root.join("golden/bram/routing.json")).unwrap()).unwrap();
        r.set("compensated", crate::ojson::Value::Arr(vec![]));
        r.set("checked", crate::ojson::Value::Arr(vec![]));
        std::fs::write(tmp.join("r.json"), crate::ojson::dumps(&r, None)).unwrap();
        let mut lines = Vec::new();
        let e = super::run(&tmp.join("r.json"), &tmp.join("r.bin"), &tmp.join("l.json"), &mut |m| lines.push(m.to_string())).unwrap_err();
        assert_eq!(e, "\u{1}route_bits: inverted LUT inputs are not compensated yet");
        assert_eq!(lines.len(), 7); // the 8th stderr line of Python is the sys.exit message
        assert!(lines.iter().all(|l| l.starts_with("route_bits: ") && l.contains(" inverting level-13-up hop(s)")));
        std::fs::remove_dir_all(&tmp).ok();
    }
}
