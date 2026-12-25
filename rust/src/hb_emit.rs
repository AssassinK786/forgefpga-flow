// SPDX-License-Identifier: GPL-3.0-or-later
//! tools/hb_emit.py: nextpnr raw placement/routing json -> placement.json / routing.json, 1:1 with the Python
//! (dict key order, int formatting, the order of `compensated`/`checked`). Errors are reported like an uncaught
//! Python exception would end (message on stderr, exit 1).

use crate::ojson::{self, int, obj, string, Value};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::Path;

type R<T> = Result<T, String>;

fn key_err(k: &str) -> String {
    format!("KeyError: '{k}'")
}
fn req<'a>(v: &'a Value, k: &str) -> R<&'a Value> {
    v.get(k).ok_or_else(|| key_err(k))
}
fn req_int(v: &Value, k: &str) -> R<i64> {
    req(v, k)?.int().map(|i| i as i64).ok_or_else(|| format!("TypeError: '{k}' is not an int"))
}
fn req_str<'a>(v: &'a Value, k: &str) -> R<&'a str> {
    req(v, k)?.str().ok_or_else(|| format!("TypeError: '{k}' is not a string"))
}
fn arr_mut<'a>(v: &'a mut Value, k: &str) -> R<&'a mut Vec<Value>> {
    match v.get_mut(k) {
        Some(Value::Arr(a)) => Ok(a),
        Some(_) => Err(format!("TypeError: '{k}' is not a list")),
        None => Err(key_err(k)),
    }
}
fn take_arr(v: &mut Value, k: &str, optional: bool) -> R<Vec<Value>> {
    match v.get_mut(k) {
        Some(Value::Arr(a)) => Ok(std::mem::take(a)),
        Some(_) => Err(format!("TypeError: '{k}' is not a list")),
        None if optional => Ok(Vec::new()),
        None => Err(key_err(k)),
    }
}

fn parse_hex(s: &str) -> R<u128> {
    let t = s.trim();
    let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
    u128::from_str_radix(t, 16).map_err(|_| format!("ValueError: invalid literal for int() with base 16: '{s}'"))
}

/// Python dict of tuple -> ordered dict: first insertion fixes the position, later sets replace the value.
pub(crate) struct Od<K: std::hash::Hash + Eq + Clone, V> {
    pub order: Vec<K>,
    pub map: HashMap<K, V>,
}
impl<K: std::hash::Hash + Eq + Clone, V> Od<K, V> {
    pub fn new() -> Self {
        Od { order: Vec::new(), map: HashMap::new() }
    }
    pub fn entry(&mut self, k: K, default: impl FnOnce() -> V) -> &mut V {
        if !self.map.contains_key(&k) {
            self.order.push(k.clone());
            self.map.insert(k.clone(), default());
        }
        self.map.get_mut(&k).unwrap()
    }
}

type Mux = Od<&'static str, i64>;
fn mux_set(m: &mut Mux, k: &'static str, v: i64) {
    *m.entry(k, || 0) = v;
}

struct Re {
    ident: Regex,
    luto: Regex,
    ffq: Regex,
    lutin: Regex,
    ram_we: Regex,
    ffd: Regex,
    ctl: Regex,
    pad_oe: Regex,
    d0b: Regex,
}

fn caps_i(c: &regex::Captures, i: usize) -> R<i64> {
    c[i].parse::<i64>().map_err(|e| format!("ValueError: {e}"))
}

fn u13_hops(parent: &HashMap<&str, &str>, wire: &str) -> R<i64> {
    let mut w = wire;
    let mut hops = 0;
    while let Some(p) = parent.get(w) {
        w = p;
        let tail = w.rsplit_once('/').ok_or("IndexError: list index out of range")?.1;
        hops += tail.starts_with("U13") as i64;
    }
    Ok(hops)
}

fn max_pin(lut: &Value) -> R<Option<usize>> {
    let pins = req(lut, "pins")?.arr().ok_or("TypeError: pins")?;
    let mut best = None;
    for (i, p) in pins.iter().enumerate() {
        if p.int().ok_or("TypeError: pin")? >= 0 {
            best = Some(i);
        }
    }
    Ok(best)
}

fn sh(v: u128, by: u128) -> u128 {
    if by >= 128 {
        0
    } else {
        v >> by
    }
}

pub fn run(chipdb: &Path, placement_in: &Path, routing_in: &Path, placement_out: &Path, routing_out: &Path) -> R<()> {
    let rd = |p: &Path| std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
    let db: serde_json::Value = serde_json::from_str(&rd(chipdb)?).map_err(|e| format!("{}: {e}", chipdb.display()))?;
    // site: dict (x, y) -> L0 site; tile_of later iterates it in insertion order
    let mut site: Od<(i64, i64), (i64, i64)> = Od::new();
    for s in db["sites"].as_array().ok_or("KeyError: 'sites'")? {
        if s["type"] == "L0" {
            let g = |k: &str| s[k].as_i64().ok_or_else(|| key_err(k));
            let (x, y, sx, sy) = (g("x")?, g("y")?, g("sx")?, g("sy")?);
            *site.entry((x, y), || (0, 0)) = (sx, sy);
        }
    }
    let wires = db["wires"].as_array().ok_or("KeyError: 'wires'")?;
    let mut node: HashMap<(i64, i64, &str), i64> = HashMap::new();
    for w in wires {
        let g = |k: &str| w[k].as_i64().ok_or_else(|| key_err(k));
        node.insert((g("x")?, g("y")?, w["name"].as_str().ok_or("KeyError: 'name'")?), g("id")?);
    }
    let mut placement = ojson::parse(&rd(placement_in)?)?;
    let re = Re {
        ident: Regex::new(r"^X(\d+)Y(\d+)/(.*)$").unwrap(),
        luto: Regex::new(r"^X(\d+)Y(\d+)/LUTO(\d)$").unwrap(),
        ffq: Regex::new(r"^X(\d+)Y(\d+)/(O?)FFQ(\d)$").unwrap(),
        lutin: Regex::new(r"^X(\d+)Y(\d+)/(?:LUT|RAM)I(\d)_(\d)$").unwrap(),
        ram_we: Regex::new(r"^X(\d+)Y(\d+)/RAM_WE$").unwrap(),
        ffd: Regex::new(r"^X\d+Y\d+/O?FFD\d$").unwrap(),
        ctl: Regex::new(r"^X\d+Y\d+/(CE|SR|XI\d)$").unwrap(),
        pad_oe: Regex::new(r"/(PAD|OE)$").unwrap(),
        d0b: Regex::new(r"D0B(\d+)N").unwrap(),
    };

    let mut held: HashSet<String> = HashSet::new();
    for iob in req(&placement, "iobs")?.arr().ok_or("TypeError: iobs")? {
        if (req_int(iob, "gx")?, req_int(iob, "gy")?) == (25, 0) {
            held.insert(req_str(iob, "net")?.to_string());
        }
    }
    let mut constant: HashMap<String, &'static str> = HashMap::new();
    let mut luts = take_arr(&mut placement, "luts", false)?;
    for lut in luts.iter_mut() {
        // decode before testing for constant zero
        let init = parse_hex(req_str(lut, "init")?)?;
        lut.set("init", Value::from_u128(init));
        if let Some(l) = lut.get("init_lower") {
            let v = parse_hex(l.str().ok_or("TypeError: init_lower")?)?;
            lut.set("init_lower", Value::from_u128(v));
        }
        let name = req_str(lut, "name")?.to_string();
        if name.starts_with("$const_") && held.contains(&format!("{name}_o")) {
            constant.insert(format!("{name}_o"), if init != 0 { "$PACKER_VCC" } else { "$PACKER_GND" });
        }
    }
    let mut kept = Vec::new();
    for lut in luts {
        if !constant.contains_key(&format!("{}_o", req_str(&lut, "name")?)) {
            kept.push(lut);
        }
    }
    let mut luts = kept;
    {
        let iobs = arr_mut(&mut placement, "iobs")?;
        for iob in iobs.iter_mut() {
            let net = req_str(iob, "net")?.to_string();
            if let Some(c) = constant.get(&net) {
                iob.set("net", string(c));
            }
        }
    }
    let mut luts_at: HashMap<(i64, i64, i64), usize> = HashMap::new();
    for (i, c) in luts.iter().enumerate() {
        luts_at.insert((req_int(c, "x")?, req_int(c, "y")?, req_int(c, "slice")?), i);
    }
    let has_rams = placement.has("rams");
    let mut rams = take_arr(&mut placement, "rams", true)?;
    let mut rams_at: HashMap<(i64, i64), usize> = HashMap::new();
    for (i, r) in rams.iter().enumerate() {
        rams_at.insert((req_int(r, "x")?, req_int(r, "y")?), i);
    }
    for r in rams.iter_mut() {
        r.set("xor", Value::Arr((0..4).map(|_| Value::Arr((0..5).map(|_| int(0)).collect())).collect()));
        r.set("we_pol", int(1));
    }
    let mut ffs = take_arr(&mut placement, "ffs", false)?;
    let mut carries = take_arr(&mut placement, "carries", false)?;
    let mut muxfs = take_arr(&mut placement, "muxfs", false)?;
    let mut setting: HashSet<(i64, i64, i64, String)> = HashSet::new();
    for ff in &ffs {
        if matches!(req_str(ff, "ff_type")?, "FDSE" | "FDPE") {
            setting.insert((req_int(ff, "x")?, req_int(ff, "y")?, req_int(ff, "slice")?, req_str(ff, "slot")?.to_string()));
        }
    }
    for list in [&mut luts, &mut ffs, &mut carries, &mut muxfs, &mut rams] {
        for cell in list.iter_mut() {
            let x = cell.pop("x").ok_or_else(|| key_err("x"))?.int().ok_or("TypeError: x")? as i64;
            let y = cell.pop("y").ok_or_else(|| format!("KeyError: 'y'"))?.int().ok_or("TypeError: y")? as i64;
            let &(sx, sy) = site.map.get(&(x, y)).ok_or_else(|| format!("KeyError: ({x}, {y})"))?;
            cell.set("site_type", string("L0"));
            cell.set("sx", int(sx));
            cell.set("sy", int(sy));
        }
    }
    let mut muxes: Od<(i64, i64, i64), Mux> = Od::new();
    for ff in ffs.iter_mut() {
        // encode_ff_input
        let src = ff.pop("d_source").ok_or_else(|| key_err("d_source"))?;
        let source = if src.truthy() { src.str().ok_or("TypeError: d_source")?.to_string() } else { "XI".to_string() };
        let slot = req_str(ff, "slot")?.to_string();
        let slice = req_int(ff, "slice")?;
        if slot == "OXQ" {
            let v = match source.as_str() {
                "XI" => 1,
                "FFQ" => 2,
                "LUTLO" => 4,
                _ => return Err(format!("KeyError: '{source}'")),
            };
            ff.set("oaq_sel", int(v));
        } else {
            let mut bit: i64 = match source.as_str() {
                "XI" => 1,
                "CYO" => 4,
                "LUTO" => 5,
                _ => return Err(format!("KeyError: '{source}'")),
            };
            if slice == 3 {
                bit -= 1;
            }
            ff.set("aq1_sel", int(1i64 << bit));
        }
        let m = muxes.entry((req_int(ff, "sx")?, req_int(ff, "sy")?, slice), Mux::new);
        if slot == "OXQ" {
            mux_set(m, "oaq_sel", req_int(ff, "oaq_sel")?);
            mux_set(m, "amx_sel", if slice == 3 { 1 } else { 2 });
        } else {
            mux_set(m, "aq1_sel", req_int(ff, "aq1_sel")?);
        }
    }
    for c in carries.iter() {
        if req(c, "xmux")?.truthy() {
            let bit = (if req(c, "xmux")?.str() == Some("S") { 4 } else { 3 }) - (req_int(c, "slice")? == 3) as i64;
            let m = muxes.entry((req_int(c, "sx")?, req_int(c, "sy")?, req_int(c, "slice")?), Mux::new);
            mux_set(m, "amx_sel", 1i64 << bit);
        }
    }
    for lut in luts.iter() {
        if lut.has("lower") {
            let slice = req_int(lut, "slice")?;
            let m = muxes.entry((req_int(lut, "sx")?, req_int(lut, "sy")?, slice), Mux::new);
            m.entry("amx_sel", || if slice < 3 { 4 } else { 2 });
        }
    }
    for mf in muxfs.iter() {
        if req(mf, "xmux")?.truthy() {
            let m = muxes.entry((req_int(mf, "sx")?, req_int(mf, "sy")?, req_int(mf, "slice")?), Mux::new);
            mux_set(m, "amx_sel", 1);
        }
    }
    for r in rams.iter() {
        let (sx, sy) = (req_int(r, "sx")?, req_int(r, "sy")?);
        let slices: &[i64] = match req_str(r, "ram_type")? {
            "RAM64X1S" | "SRLC32E" => &[2],
            "RAM128X1S" => &[1],
            "RAM64X1D" => &[0, 2],
            _ => &[],
        };
        for &sl in slices {
            mux_set(muxes.entry((sx, sy, sl), Mux::new), "amx_sel", 1);
        }
    }
    let mut slice_muxes = Vec::new();
    for k in &muxes.order {
        let m = &muxes.map[k];
        let mut items = vec![("sx", int(k.0)), ("sy", int(k.1)), ("site_type", string("L0")), ("slice", int(k.2))];
        items.push(("oaq_sel", int(*m.map.get("oaq_sel").unwrap_or(&2))));
        for key in &m.order {
            if *key != "oaq_sel" {
                items.push((key, int(m.map[key])));
            }
        }
        slice_muxes.push(obj(items));
    }
    {
        let iobs = arr_mut(&mut placement, "iobs")?;
        for iob in iobs.iter_mut() {
            let branch = re.d0b.captures(req_str(iob, "pad_in_sm")?).map(|c| caps_i(&c, 1)).transpose()?;
            let oe = re.d0b.captures(iob.get("oe_sm").map(|v| v.str().unwrap_or("")).unwrap_or("")).map(|c| caps_i(&c, 1)).transpose()?;
            iob.set("pad_in_d0_branch", int(branch.unwrap_or(-1)));
            iob.set("oe_d0_branch", int(oe.unwrap_or(-1)));
        }
    }

    let mut routing = ojson::parse(&rd(routing_in)?)?;
    let base = wires.len() as i64;
    let mut virtual_: HashMap<String, i64> = HashMap::new();
    let mut pad_nodes: Vec<Value> = Vec::new();
    let (mut data, mut clock): (Vec<Value>, Vec<Value>) = (Vec::new(), Vec::new());
    let mut nets_out: Vec<Value> = Vec::new();
    {
        let nets = arr_mut(&mut routing, "nets")?;
        for net in nets.iter_mut() {
            let n = req_str(net, "name")?.to_string();
            if let Some(c) = constant.get(&n) {
                net.set("name", string(c));
            }
        }
    }
    let nets = req(&routing, "nets")?.arr().unwrap();
    let mut ident = |name: &str| -> R<i64> {
        let c = re.ident.captures(name).ok_or("AttributeError: 'NoneType' object has no attribute 'groups'")?;
        let wire = &c[3];
        if wire.starts_with('@') {
            return Err(format!("AssertionError: {name}: the router names an alias, not its node"));
        }
        if let Some(&id) = node.get(&(caps_i(&c, 1)?, caps_i(&c, 2)?, wire)) {
            return Ok(id);
        }
        if let Some(&v) = virtual_.get(name) {
            return Ok(v);
        }
        let v = base + pad_nodes.len() as i64;
        virtual_.insert(name.to_string(), v);
        pad_nodes.push(Value::Arr(vec![int(v), string(name)]));
        Ok(v)
    };
    // pips of each net as (src, dst, kind) strings
    let mut net_pips: Vec<Vec<(&str, &str, &str)>> = Vec::new();
    for net in nets {
        let mut pips = Vec::new();
        let mut out = Vec::new();
        for p in req(net, "pips")?.arr().ok_or("TypeError: pips")? {
            let a = p.arr().filter(|a| a.len() == 3).ok_or("ValueError: pip is not [src, dst, kind]")?;
            let g = |i: usize| a[i].str().ok_or("TypeError: pip entry");
            let (src, dst, kind) = (g(0)?, g(1)?, g(2)?);
            pips.push((src, dst, kind));
            let (s, d) = (ident(src)?, ident(dst)?);
            out.push(Value::Arr(vec![int(s), int(d)]));
            if s < base && d < base {
                match kind {
                    "PIP" => data.push(Value::Arr(vec![int(s), int(d)])),
                    "CLKPIP" => clock.push(Value::Arr(vec![int(s), int(d)])),
                    _ => {}
                }
            }
        }
        nets_out.push(obj(vec![("name", string(req_str(net, "name")?)), ("pips", Value::Arr(out))]));
        net_pips.push(pips);
    }
    drop(ident);

    let mut compensated: Vec<Value> = Vec::new();
    let mut checked: Vec<Value> = Vec::new();
    let mut control: HashMap<String, i64> = HashMap::new();
    let const_values = ["$PACKER_VCC", "$PACKER_GND"];
    let used_const: HashSet<&str> = constant.values().copied().collect();
    let _ = const_values;
    for (ni, net) in nets.iter().enumerate() {
        if used_const.contains(req_str(net, "name")?) {
            continue;
        }
        let pips = &net_pips[ni];
        let mut parent: HashMap<&str, &str> = HashMap::new();
        let mut order: Vec<&str> = Vec::new();
        for &(src, dst, _) in pips {
            if parent.insert(dst, src).is_none() {
                order.push(dst);
            }
        }
        let drivers: Vec<regex::Captures> = pips.iter().filter(|p| p.2 == "OMUX").filter_map(|p| re.luto.captures(p.0)).collect();
        let mut from_lut = !drivers.is_empty();
        let mut any_set = false;
        for &(src, _, _) in pips {
            if let Some(m) = re.ffq.captures(src) {
                let slot = if m[3].is_empty() { "XQ" } else { "OXQ" };
                if setting.contains(&(caps_i(&m, 1)?, caps_i(&m, 2)?, caps_i(&m, 4)?, slot.to_string())) {
                    any_set = true;
                }
            }
        }
        from_lut ^= any_set;
        let from_lut = from_lut as i64;
        for &dst in &order {
            if let Some(m) = re.lutin.captures(dst) {
                checked.push(string(dst));
                let (x, y, slice_, k) = (caps_i(&m, 1)?, caps_i(&m, 2)?, caps_i(&m, 3)?, caps_i(&m, 4)?);
                let hops = u13_hops(&parent, dst)?;
                let mut parity = (from_lut + (k == 4) as i64 + hops) % 2;
                if let Some(&ri) = rams_at.get(&(x, y)) {
                    let rt = req_str(&rams[ri], "ram_type")?;
                    if rt == "SRL16E" || rt == "SRLC32E" {
                        parity = (from_lut + (k < 4) as i64 + hops) % 2;
                    }
                    match rams[ri].get_mut("xor") {
                        Some(Value::Arr(rows)) => match rows.get_mut(slice_ as usize) {
                            Some(Value::Arr(row)) if (k as usize) < row.len() => row[k as usize] = int(parity),
                            _ => return Err("IndexError: list assignment index out of range".into()),
                        },
                        _ => return Err(key_err("xor")),
                    }
                    if parity != 0 {
                        compensated.push(string(dst));
                    }
                } else if parity != 0 {
                    let li = *luts_at.get(&(x, y, slice_)).ok_or_else(|| format!("KeyError: ({x}, {y}, {slice_})"))?;
                    let lut = &mut luts[li];
                    let n = max_pin(lut)?.ok_or("ValueError: max() iterable argument is empty")? + 1;
                    for half in ["init", "init_lower"] {
                        let Some(v) = lut.get(half) else { continue };
                        let init = v.int().ok_or("TypeError: init")? as u128;
                        let mask: u128 = (1u128 << (1u32 << n)) - 1;
                        let mut flipped = init & !mask;
                        for i in 0..(1u128 << n) {
                            flipped |= (sh(init, i ^ (1u128 << k)) & 1) << i;
                        }
                        lut.set(half, Value::from_u128(flipped));
                    }
                    compensated.push(string(dst));
                }
            } else if let Some(m) = re.ram_we.captures(dst) {
                checked.push(string(dst));
                let (x, y) = (caps_i(&m, 1)?, caps_i(&m, 2)?);
                let ri = *rams_at.get(&(x, y)).ok_or_else(|| format!("KeyError: ({x}, {y})"))?;
                rams[ri].set("we_pol", int((from_lut + u13_hops(&parent, dst)? + 1) % 2));
            } else if re.ffd.is_match(dst) {
                checked.push(string(dst));
            } else if re.ctl.is_match(dst) {
                checked.push(string(dst));
                control.insert(dst.to_string(), (from_lut + u13_hops(&parent, dst)?) % 2);
            } else if re.pad_oe.is_match(dst) && u13_hops(&parent, dst)? % 2 != 0 {
                let d = drivers.first().ok_or("IndexError: list index out of range")?;
                let key = (caps_i(d, 1)?, caps_i(d, 2)?, caps_i(d, 3)?);
                let li = *luts_at.get(&key).ok_or_else(|| format!("KeyError: {key:?}"))?;
                let lut = &mut luts[li];
                let n = max_pin(lut)?.map(|i| i as i64).unwrap_or(-1) + 1;
                let init = lut.get("init").and_then(|v| v.int()).ok_or("TypeError: init")? as u128;
                let m: u128 = if n != 0 { (1u128 << (1u32 << n)) - 1 } else { (1u128 << 64) - 1 };
                lut.set("init", Value::from_u128(init ^ m));
                compensated.push(string(dst));
            }
        }
    }
    let mut tile_of: HashMap<(i64, i64), (i64, i64)> = HashMap::new();
    for xy in &site.order {
        tile_of.insert(site.map[xy], *xy);
    }
    let tile = |v: &Value| -> R<(i64, i64)> {
        let k = (req_int(v, "sx")?, req_int(v, "sy")?);
        tile_of.get(&k).copied().ok_or_else(|| format!("KeyError: {k:?}"))
    };
    let ctl = |x: i64, y: i64, what: &str| *control.get(&format!("X{x}Y{y}/{what}")).unwrap_or(&0);
    for r in rams.iter_mut() {
        let (x, y) = tile(r)?;
        let mut xi: Vec<i64> = (0..4).map(|sl| ctl(x, y, &format!("XI{sl}"))).collect();
        if req_str(r, "ram_type")? == "SRLC32E" {
            xi[2] ^= 1;
        }
        r.set("xi_inverted", Value::Arr(xi.into_iter().map(int).collect()));
    }
    for ff in ffs.iter_mut() {
        if req_str(ff, "slot")? == "OXQ" && req_int(ff, "oaq_sel")? == 2 {
            let (x, y) = tile(ff)?;
            let hit = setting.contains(&(x, y, req_int(ff, "slice")?, "XQ".to_string()));
            ff.set("d_parity", int(hit as i64));
        }
    }
    for ff in ffs.iter_mut() {
        let (x, y) = tile(ff)?;
        let slice = req_int(ff, "slice")?;
        ff.set("ce_inverted", int(ctl(x, y, "CE")));
        ff.set("sr_inverted", int(ctl(x, y, "SR")));
        ff.set("d_inverted", int(ctl(x, y, &format!("XI{slice}"))));
    }
    for c in carries.iter_mut() {
        let (x, y) = tile(c)?;
        let v = ctl(x, y, &format!("XI{}", req_int(c, "slice")?));
        c.set("di_inverted", int(v));
    }
    for m in muxfs.iter_mut() {
        let (x, y) = tile(m)?;
        let v = ctl(x, y, &format!("XI{}", req_int(m, "slice")?));
        m.set("sel_inverted", int(v));
    }

    // put the cell lists back; slice_muxes is a new key (after all existing ones)
    placement.set("luts", Value::Arr(luts));
    placement.set("ffs", Value::Arr(ffs));
    placement.set("carries", Value::Arr(carries));
    placement.set("muxfs", Value::Arr(muxfs));
    if has_rams {
        placement.set("rams", Value::Arr(rams));
    }
    placement.set("slice_muxes", Value::Arr(slice_muxes));
    let routing_json = obj(vec![
        ("pips", Value::Arr(data)),
        ("clock_pips", Value::Arr(clock)),
        ("pad_nodes", Value::Arr(pad_nodes)),
        ("nets", Value::Arr(nets_out)),
        ("compensated", Value::Arr(compensated)),
        ("checked", Value::Arr(checked)),
    ]);
    std::fs::write(placement_out, ojson::dumps(&placement, Some(1))).map_err(|e| format!("{}: {e}", placement_out.display()))?;
    std::fs::write(routing_out, ojson::dumps(&routing_json, None)).map_err(|e| format!("{}: {e}", routing_out.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Byte-for-byte against the Python outputs stored in golden/ (one plain design, one with RAM/SRL parity cases).
    #[test]
    fn golden_bytes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let chipdb = crate::bitgen::database::graph_path();
        if !chipdb.is_file() {
            eprintln!("skipped: no chip database");
            return;
        }
        let tmp = std::env::temp_dir().join(format!("hb_emit_test_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        for d in ["blink", "ram32m", "srl", "io_tristate"] {
            let g = root.join("golden").join(d);
            super::run(&chipdb, &g.join("placement_raw.json"), &g.join("routing_raw.json"), &tmp.join("p.json"), &tmp.join("r.json")).unwrap();
            assert_eq!(std::fs::read(tmp.join("p.json")).unwrap(), std::fs::read(g.join("placement.json")).unwrap(), "{d} placement.json");
            assert_eq!(std::fs::read(tmp.join("r.json")).unwrap(), std::fs::read(g.join("routing.json")).unwrap(), "{d} routing.json");
        }
        std::fs::remove_dir_all(&tmp).ok();
    }
}
