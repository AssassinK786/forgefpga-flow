// SPDX-License-Identifier: GPL-3.0-or-later
//! tools/pack.py, first half (R8a): the SDC parser, the mapping database loader and the bit-placement model
//! (`pack_bitstream`). The CLI, verify, AXI permutation and MCU image are R8b (`pack.rs`).
//! Python ints are unbounded; here i64 (digit runs from the SDC are parsed saturating, which keeps every
//! comparison the Python makes). Python's `dict` insertion order is kept where it can be seen (`SdcData`).
#![allow(dead_code)]

use crate::bitgen::coords;
use crate::hb_emit::Od;
use crate::ojson::{self, Value};
use regex::Regex;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

pub const BITSTREAM_WORDS: usize = 11264;
pub const NVM_WORDS: i64 = 15;

pub type Bit3 = (i64, i64, i64); // (word_idx, bit, inverted 0/1)

pub fn xyp_to_word(x: i64, y: i64, pos: i64) -> i64 {
    x * 32 * 11 + y * 11 + pos
}
pub fn word_to_xyp(word_idx: i64) -> (i64, i64, i64) {
    let pos = word_idx.rem_euclid(11);
    let rem = word_idx.div_euclid(11);
    (rem.div_euclid(32), rem.rem_euclid(32), pos)
}

/// Python `int(digits)`, saturating.
fn pint(s: &str) -> i64 {
    s.parse::<i64>().unwrap_or(i64::MAX)
}
fn b(v: bool) -> i64 {
    v as i64
}
fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).unwrap())
}

const Y_PERM: [i64; 4] = [0, 3, 1, 2];
const POS_TABLE: [i64; 14] = [9, 9, 8, 7, 7, 6, 5, 5, 4, 3, 3, 2, 1, 1];
const BC_BRAM_ROW28_POS0_X: [i64; 4] = [4, 10, 13, 16];
const BC_BRAM_ROW28_POS0_FAMILIES: [(i64, i64); 4] = [(0, 1), (1, 0), (2, 1), (3, 0)];

fn pos_table(ri: i64) -> i64 {
    POS_TABLE[ri as usize]
}

fn bc_base_bit(ri: i64) -> i64 {
    let group = ri / 4;
    let sub = ri % 4;
    let pair_idx = ri / 2;
    let is_q = pair_idx % 4 == 1;
    (7 + 6 * sub + 8 * group + 2 * b(is_q)).rem_euclid(32)
}

fn bc_chunk_bits(ri: i64, is_q: bool) -> [i64; 4] {
    let c0 = bc_base_bit(ri);
    let sub = ri % 4;
    let m = |v: i64| v.rem_euclid(32);
    if is_q {
        [c0, m(c0 + 1), m(c0 - 2), m(c0 - 2)]
    } else if sub == 0 {
        [c0, m(c0 + 19), m(c0 + 17), m(c0 + 18)]
    } else if sub == 1 {
        [c0, m(c0 + 19), m(c0 + 1), m(c0 + 2)]
    } else {
        [c0, m(c0 + 3), m(c0 + 1), m(c0 + 2)]
    }
}

pub fn bc_to_bitstream(rbb_x: i64, rbb_row: i64, bc_idx: i64) -> Option<Bit3> {
    if rbb_row < 2 || rbb_row > 28 || rbb_row % 2 != 0 {
        return None;
    }
    let ri = (rbb_row - 2) / 2;
    let pair_idx = ri / 2;
    let is_q = pair_idx % 4 == 1;
    let pos_main = pos_table(ri);
    let slice_idx = bc_idx.div_euclid(64);
    let local_idx = bc_idx.rem_euclid(64);
    let chunk = local_idx / 16;
    let pos_in_chunk = local_idx % 16;
    let block = pos_in_chunk / 4;
    let offset = pos_in_chunk % 4;
    let mut pos = if ri == 0 {
        if ((slice_idx == 0 || slice_idx == 2) && chunk == 0) || ((slice_idx == 1 || slice_idx == 3) && chunk == 1) { pos_main + 1 } else { pos_main }
    } else if ri == 13 {
        if ((slice_idx == 0 || slice_idx == 2) && chunk == 1) || ((slice_idx == 1 || slice_idx == 3) && chunk == 0) { pos_main - 1 } else { pos_main }
    } else {
        pos_main
    };
    if rbb_row == 28 && BC_BRAM_ROW28_POS0_X.contains(&rbb_x) && BC_BRAM_ROW28_POS0_FAMILIES.contains(&(slice_idx, chunk)) {
        pos = 0;
    }
    let a_bits = bc_chunk_bits(ri, is_q);
    let m = |v: i64| v.rem_euclid(32);
    let bit;
    if is_q {
        let c0 = a_bits[0];
        let slice_bits: [[i64; 4]; 4] = [a_bits, [c0, m(c0 + 1), m(c0 - 1), m(c0 - 1)], [m(c0 - 1), m(c0 - 2), c0, c0], [m(c0 - 1), m(c0 - 2), m(c0 + 1), m(c0 + 1)]];
        bit = slice_bits.get(slice_idx as usize)?[chunk as usize];
    } else if slice_idx == 0 || slice_idx == 2 {
        bit = a_bits[chunk as usize];
    } else {
        let swapped = [1usize, 0, 3, 2];
        bit = a_bits[swapped[chunk as usize]];
    }
    let x_offset = if is_q {
        if chunk < 2 { 0 } else { 2 }
    } else if slice_idx < 2 {
        2
    } else {
        0
    };
    let y;
    if is_q {
        let y_base = if chunk == 3 {
            16
        } else if chunk == 2 {
            0
        } else if slice_idx == 0 || slice_idx == 2 {
            16
        } else {
            0
        };
        y = if chunk >= 2 { y_base + block * 4 + offset } else { y_base + block * 4 + Y_PERM[offset as usize] };
    } else {
        let y_base = if slice_idx == 0 || slice_idx == 2 { 16 } else { 0 };
        y = y_base + block * 4 + Y_PERM[offset as usize];
    }
    Some((xyp_to_word(rbb_x + x_offset, y, pos), bit, 0))
}

// ---- the mapping database ----

#[derive(Clone, Copy, Debug)]
pub struct DbMap {
    pub word_idx: i64,
    pub bit: i64,
    pub inverted: i64,
}

fn supplemental() -> Vec<(String, DbMap)> {
    // (word_idx, bit, inverted) of _SUPPLEMENTAL_DB_MAPPINGS (x, y, pos are not used)
    let r = |n: &str, w: i64, bit: i64, i: bool| (format!("RBB_16_24/{n}"), DbMap { word_idx: w, bit, inverted: b(i) });
    vec![
        r("MUX_A5/ASEL", 6162, 9, false),
        r("MUX_A5/BSEL", 6173, 9, true),
        r("MUX_A5/CSEL", 6184, 9, false),
        r("MUX_A5/DSEL", 6195, 9, false),
        r("MUX_A6/ASEL", 6206, 12, false),
        r("MUX_A6/BSEL", 6217, 12, true),
        r("MUX_A6/CSEL", 6228, 12, false),
        r("MUX_A6/DSEL", 6239, 12, false),
        r("MUX_CI/ASEL", 6261, 11, false),
        r("MUX_CI/BSEL", 6272, 11, true),
        r("MUX_CI/CSEL", 6283, 11, false),
        r("MUX_CI/DSEL", 6294, 11, false),
        r("MUX_CI/ESEL", 6305, 11, false),
        r("MUX_CI/XOR", 6316, 11, false),
    ]
}

fn pyint(v: &Value, what: &str) -> Result<i64, String> {
    match v {
        Value::Int(i) => Ok(*i as i64),
        Value::Bool(x) => Ok(*x as i64),
        _ => Err(format!("TypeError: {what}")),
    }
}

/// load_mapping_db: `*_mappings.json` files in sorted order, then the supplemental entries (setdefault).
pub fn load_mapping_db(db_dir: &Path) -> Result<HashMap<String, DbMap>, String> {
    let mut maps = HashMap::new();
    let mut files: Vec<_> = match std::fs::read_dir(db_dir) {
        Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).map_or(false, |n| n.ends_with("_mappings.json"))).collect(),
        Err(_) => Vec::new(),
    };
    files.sort();
    for path in files {
        let parsed = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| ojson::parse(&t));
        let data = match parsed {
            Ok(d) => d,
            Err(e) => {
                eprintln!("Warning: could not load {}: {e}", path.display());
                continue;
            }
        };
        let Some(Value::Obj(ms)) = data.get("mappings") else {
            if data.get("mappings").is_some() {
                return Err("AttributeError: 'mappings' is not a dict".into());
            }
            continue;
        };
        for (sdc_path, info) in ms {
            let g = |k: &str| info.get(k).ok_or_else(|| format!("KeyError: '{k}'")).and_then(|v| pyint(v, k));
            maps.insert(sdc_path.clone(), DbMap { word_idx: g("word_idx")?, bit: g("bit")?, inverted: g("inverted")? });
        }
    }
    for (k, v) in supplemental() {
        maps.entry(k).or_insert(v);
    }
    Ok(maps)
}

pub type Formulas = HashMap<String, Value>;

pub fn load_row_formulas(db_dir: &Path) -> Formulas {
    let path = db_dir.join("row_formulas.json");
    if !path.exists() {
        return HashMap::new();
    }
    let Ok(text) = std::fs::read_to_string(&path) else { return HashMap::new() };
    let Ok(data) = ojson::parse(&text) else { return HashMap::new() };
    match data.get("formulas") {
        Some(Value::Obj(o)) => o.iter().cloned().collect(),
        _ => HashMap::new(),
    }
}

const RBB_X_LIST: [i64; 12] = [0, 1, 4, 7, 10, 13, 16, 19, 22, 25, 28, 31];
fn x_to_idx(x: i64) -> Option<i64> {
    RBB_X_LIST.iter().position(|v| *v == x).map(|i| i as i64)
}

fn fget(f: &Value, k: &str) -> Result<i64, String> {
    f.get(k).ok_or_else(|| format!("KeyError: '{k}'")).and_then(|v| pyint(v, k))
}
fn fopt(f: &Value, k: &str) -> Result<Option<i64>, String> {
    match f.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => pyint(v, k).map(Some),
    }
}

pub fn row_formula_to_bitstream(formula: &Value, rbb_x: i64) -> Result<Option<Bit3>, String> {
    let x = rbb_x + fget(formula, "x_off")?;
    let pos = fget(formula, "pos")?;
    let bit = fget(formula, "bit")?;
    let inv = fget(formula, "inv")?;
    let ty = formula.get("type").ok_or("KeyError: 'type'")?.str();
    let y;
    if ty == Some("y_constant") {
        y = fget(formula, "y")?;
    } else if ty == Some("y_parity") {
        let Some(idx) = x_to_idx(rbb_x) else { return Ok(None) };
        if idx % 2 == 0 {
            let Some(yl) = fopt(formula, "y_upper")? else { return Ok(None) };
            y = yl + 16;
        } else {
            let Some(yl) = fopt(formula, "y_lower")? else { return Ok(None) };
            y = yl;
        }
    } else {
        return Ok(None);
    }
    Ok(Some((xyp_to_word(x, y, pos), bit, inv)))
}

// ---- interior CLB muxes ----

fn sel4(s: &str) -> Option<i64> {
    match s {
        "ASEL" => Some(0),
        "BSEL" => Some(1),
        "CSEL" => Some(2),
        "DSEL" => Some(3),
        _ => None,
    }
}
fn sel6(s: &str) -> Option<i64> {
    match s {
        "ESEL" => Some(4),
        "XOR" => Some(5),
        _ => sel4(s),
    }
}
const INTERIOR_MUX_POS_5: [i64; 14] = [10, 9, 8, 7, 7, 6, 5, 5, 4, 3, 3, 2, 1, 1];
const INTERIOR_MUX_POS_6: [i64; 14] = [9, 9, 8, 7, 7, 6, 5, 5, 4, 3, 3, 2, 1, 0];
const INTERIOR_MUX_POS_OTHER: [i64; 14] = [9, 9, 8, 7, 7, 6, 5, 5, 4, 3, 3, 2, 1, 1];

fn interior_mux_row_bit(ri: i64, base_by_sub: [i64; 4]) -> i64 {
    let sub = ri % 4;
    let group = ri / 4;
    (base_by_sub[sub as usize] + 8 * group).rem_euclid(32)
}

pub fn interior_mux_to_bitstream(rbb_x: i64, rbb_row: i64, signal: &str) -> Option<Bit3> {
    static R_SYNC: OnceLock<Regex> = OnceLock::new();
    static R_TIE: OnceLock<Regex> = OnceLock::new();
    static R_SECOND: OnceLock<Regex> = OnceLock::new();
    static R_CIN: OnceLock<Regex> = OnceLock::new();
    static R_MUX: OnceLock<Regex> = OnceLock::new();
    if rbb_x == 0 || rbb_x == 31 {
        return None;
    }
    if rbb_row < 2 || rbb_row > 28 || rbb_row % 2 != 0 {
        return None;
    }
    let ri = (rbb_row - 2) / 2;
    let x = rbb_x + 1;
    let letter_idx = |s: &str| "ABCD".find(s).unwrap() as i64;
    if let Some(c) = re(&R_SYNC, r"^([ABCD])Q(syncSRen|pol)$").captures(signal) {
        let sl = letter_idx(&c[1]);
        let (base, k) = if sl % 2 == 0 { (315, 2) } else { (326, 0) };
        let idx = base - 26 * ri + 16 * ((ri + k).div_euclid(4));
        return Some((xyp_to_word(rbb_x + if sl < 2 { 0 } else { 2 }, b(&c[2] == "pol"), idx.div_euclid(32)), idx.rem_euclid(32), 0));
    }
    if let Some(c) = re(&R_TIE, r"^([ABCD])6_TIE$").captures(signal) {
        let sl = letter_idx(&c[1]);
        let idx = 316 - 26 * ri + 16 * ((ri + 1).div_euclid(4)) + if sl % 2 != 0 { 9 } else { 0 };
        return Some((xyp_to_word(rbb_x + if sl < 2 { 0 } else { 2 }, 1, idx.div_euclid(32)), idx.rem_euclid(32), 0));
    }
    if let Some(c) = re(&R_SECOND, r"^O([ABCD])Q(syncSRen|pol)$").captures(signal) {
        let (base, k) = match &c[1] {
            "A" => (315, 2),
            "B" => (326, 0),
            "C" => (316, 1),
            _ => (325, 1),
        };
        let idx = base - 26 * ri + 16 * ((ri + k).div_euclid(4));
        return Some((xyp_to_word(x, b(&c[2] == "pol"), idx.div_euclid(32)), idx.rem_euclid(32), 0));
    }
    let ri_u = ri as usize;
    if signal == "OQasyncSRen" {
        return Some((xyp_to_word(x, 24, INTERIOR_MUX_POS_OTHER[ri_u]), interior_mux_row_bit(ri, [24, 14, 20, 26]) + 1, 0));
    }
    if signal == "QasyncSRen" {
        let lane = interior_mux_row_bit(ri, [24, 14, 20, 26]);
        return Some(if rbb_x % 6 == 1 { (xyp_to_word(x, 24, INTERIOR_MUX_POS_OTHER[ri_u]), lane, 0) } else { (xyp_to_word(x, 31, INTERIOR_MUX_POS_OTHER[ri_u]), lane + 1, 0) });
    }
    if let Some(c) = re(&R_CIN, r"^CIN_SEL\[([01])\]$").captures(signal) {
        let n: i64 = c[1].parse().unwrap();
        return Some((xyp_to_word(x, 17, INTERIOR_MUX_POS_OTHER[ri_u]), interior_mux_row_bit(ri, [24, 14, 20, 26]) + (1 - n), 0));
    }
    if signal == "MUX_CE/CIN" {
        return Some((xyp_to_word(x, 31, INTERIOR_MUX_POS_OTHER[ri_u]), interior_mux_row_bit(ri, [24, 14, 20, 26]), 0));
    }
    let c = re(&R_MUX, r"^(MUX_[ABCD][56]|MUX_[ABCD]I|MUX_CE|MUX_SR)/(ASEL|BSEL|CSEL|DSEL|ESEL|XOR)$").captures(signal)?;
    let (mux_name, sel) = (&c[1], &c[2]);
    let idx = x_to_idx(rbb_x)?;
    let inverted = b(sel == "BSEL");
    let five = [("MUX_A5", (0, 0)), ("MUX_B5", (4, 4)), ("MUX_C5", (8, 8)), ("MUX_D5", (12, 12))];
    let six = [("MUX_A6", (0, 4)), ("MUX_B6", (4, 8)), ("MUX_C6", (8, 12))];
    if let Some((_, (y_lower, y_upper))) = five.iter().find(|(n, _)| *n == mux_name) {
        let sel_offset = sel4(sel)?;
        let pos = INTERIOR_MUX_POS_5[ri_u];
        let bit = interior_mux_row_bit(ri, [7, 13, 19, 25]);
        let y = (if idx % 2 == 0 { y_upper + 16 } else { *y_lower }) + sel_offset;
        return Some((xyp_to_word(x, y, pos), bit, inverted));
    }
    if let Some((_, (y_lower, y_upper))) = six.iter().find(|(n, _)| *n == mux_name) {
        let sel_offset = sel4(sel)?;
        let pos = INTERIOR_MUX_POS_6[ri_u];
        let bit = interior_mux_row_bit(ri, [26, 0, 22, 28]);
        let y = (if idx % 2 == 0 { y_upper + 16 } else { *y_lower }) + sel_offset;
        return Some((xyp_to_word(x, y, pos), bit, inverted));
    }
    if mux_name == "MUX_D6" {
        let sel_offset = sel4(sel)?;
        let pos = INTERIOR_MUX_POS_5[ri_u];
        let bit = interior_mux_row_bit(ri, [7, 13, 19, 25]);
        let y = [12, 16][(idx % 2) as usize] + sel_offset;
        return Some((xyp_to_word(x, y, pos), bit, inverted));
    }
    let sel_offset = sel6(sel)?;
    let pos = INTERIOR_MUX_POS_OTHER[ri_u];
    let bit = if ["MUX_AI", "MUX_CI", "MUX_SR"].contains(&mux_name) { interior_mux_row_bit(ri, [25, 15, 21, 27]) } else { interior_mux_row_bit(ri, [24, 14, 20, 26]) };
    let const_y = match mux_name {
        "MUX_AI" | "MUX_BI" => 18,
        "MUX_CI" | "MUX_DI" => 25,
        _ => 11, // MUX_CE, MUX_SR
    };
    Some((xyp_to_word(x, const_y + sel_offset, pos), bit, inverted))
}

// ---- SDC parser ----

/// dict[str, int] in insertion order (a repeated key keeps its first position, takes the last value)
pub type SdcData = Od<String, i64>;

pub fn parse_sdc_text(text: &str) -> SdcData {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = re(&R, r"^set_case_analysis\s+([01])\s+TILE_00/(.*)");
    let mut result: SdcData = Od::new();
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    for line in text.split('\n') {
        if let Some(m) = r.captures(line.trim()) {
            let v: i64 = m[1].parse().unwrap();
            *result.entry(m[2].to_string(), || v) = v;
        }
    }
    result
}

pub fn parse_sdc(path: &Path) -> Result<SdcData, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = String::from_utf8(bytes).map_err(|e| format!("UnicodeDecodeError: {e}"))?;
    Ok(parse_sdc_text(&text))
}

// ---- direct NVM / raw words ----

pub fn direct_nvm_to_bitstream(signal: &str) -> Option<(i64, i64, i64)> {
    static R_NVM: OnceLock<Regex> = OnceLock::new();
    static R_RAW: OnceLock<Regex> = OnceLock::new();
    if let Some(m) = re(&R_NVM, r"^NVM_R(\d+)_B(\d+)$").captures(signal) {
        let (reg, bit) = (pint(&m[1]), pint(&m[2]));
        if !(0 <= reg && reg < NVM_WORDS && 0 <= bit && bit < 32) {
            return None;
        }
        return Some((reg, bit, 0));
    }
    let m = re(&R_RAW, r"^RAW_W(\d+)_B(\d+)$").captures(signal)?;
    let (word, bit) = (pint(&m[1]), pint(&m[2]));
    if !(0 <= word && word < BITSTREAM_WORDS as i64 && 0 <= bit && bit < 32) {
        return None;
    }
    Some((word, bit, 0))
}

fn is_header(signal: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    re(&R, r"^HEADER_(\d+)$").is_match(signal)
}

// ---- clock muxes ----

fn clk_mux_bits(x: i64, y: i64, layout: char) -> [(i64, i64, i64); 3] {
    let places = if layout == 'a' { [(6, 25), (4, 26), (4, 27)] } else { [(4, 26), (4, 27), (4, 28)] };
    let mut out = [(0, 0, 0); 3];
    for (i, (bl, wl)) in places.iter().enumerate() {
        let (w, b_) = coords::trace_to_word_bit(x, y, *bl, *wl);
        out[i] = (w, b_, 0);
    }
    out
}

fn clk_mux_map() -> &'static HashMap<String, Bit3> {
    static M: OnceLock<HashMap<String, Bit3>> = OnceLock::new();
    M.get_or_init(|| {
        let mut m: HashMap<String, Bit3> = HashMap::new();
        for (k, v) in [("CLK_8_0_SEL", (5912, 17)), ("CLK_8_2_SEL", (5934, 19)), ("CLK_9_0_SEL", (5912, 14)), ("CLK_9_1_SEL", (5923, 12)), ("CLK_9_2_SEL", (5934, 12)), ("CLK_9_INV", (5956, 12))] {
            m.insert(k.to_string(), (v.0, v.1, 0));
        }
        for (mux, (x, y, layout)) in [(4, (16, 13, 'a')), (5, (16, 14, 'b')), (6, (15, 15, 'a')), (7, (15, 17, 'b'))] {
            for (sel, place) in clk_mux_bits(x, y, layout).iter().enumerate() {
                m.insert(format!("CLK_{mux}_{sel}_SEL"), *place);
            }
        }
        m
    })
}
fn clk_mux_default(sig: &str) -> bool {
    // names CLK_<0-9>_<0-3>_SEL that have no entry in the map
    static R: OnceLock<Regex> = OnceLock::new();
    if let Some(c) = re(&R, r"^CLK_(\d)_(\d)_SEL$").captures(sig) {
        let (n, m) = (c[1].parse::<i64>().unwrap(), c[2].parse::<i64>().unwrap());
        return n < 10 && m < 4 && !clk_mux_map().contains_key(sig);
    }
    false
}

// ---- edge muxes ----

const EDGE_MUX_ROW_BITS: [(i64, i64); 32] = [
    (10, 17), (10, 12), (10, 7), (9, 26), (9, 13), (9, 0), (8, 19), (8, 20), (7, 25), (7, 26), (7, 15), (7, 2), (6, 21), (6, 8), (5, 27), (5, 30),
    (5, 1), (5, 4), (4, 23), (4, 10), (3, 29), (3, 16), (3, 3), (3, 4), (2, 9), (2, 10), (1, 31), (1, 18), (1, 5), (0, 24), (0, 11), (0, 6),
];
fn edge_y_base(mux: &str, east: bool) -> i64 {
    match mux {
        "MUX_O0" => 2,
        "MUX_O1" => if east { 10 } else { 9 },
        "MUX_SR" => if east { 18 } else { 17 },
        _ => 26, // MUX_CE
    }
}
fn west_y_base(mux: &str) -> i64 {
    edge_y_base(mux, false)
}
const EDGE_MUX_RE: &str = r"^(MUX_O[01]|MUX_SR|MUX_CE)/(A|B|C|D)SEL(b?)$";
fn sel_offset(c: char) -> i64 {
    "ABCD".find(c).unwrap() as i64
}
fn sel_inverted(c: char) -> bool {
    c == 'B'
}

pub fn edge_mux_to_bitstream(rbb_x: i64, rbb_row: i64, signal: &str) -> Option<Bit3> {
    static R: OnceLock<Regex> = OnceLock::new();
    if rbb_x != 0 && rbb_x != 31 {
        return side_iob_mux_to_bitstream(rbb_x, rbb_row, signal);
    }
    if !(0..32).contains(&rbb_row) {
        return None;
    }
    let (pos, bit) = EDGE_MUX_ROW_BITS[rbb_row as usize];
    let c = re(&R, EDGE_MUX_RE).captures(signal)?;
    let mux_name = &c[1];
    let sel = c[2].chars().next().unwrap();
    let is_complement = !c[3].is_empty();
    let y = edge_y_base(mux_name, rbb_x == 31) + sel_offset(sel);
    Some((xyp_to_word(rbb_x, y, pos), bit, b(sel_inverted(sel) ^ is_complement)))
}

pub fn side_iob_mux_to_bitstream(row: i64, col: i64, signal: &str) -> Option<Bit3> {
    static R: OnceLock<Regex> = OnceLock::new();
    if ![0, 1, 30, 31].contains(&col) || !(0 < row && row < 31) {
        return None;
    }
    let c = re(&R, EDGE_MUX_RE).captures(signal)?;
    let mux_name = &c[1];
    let sel = c[2].chars().next().unwrap();
    let wl = west_y_base(mux_name) + sel_offset(sel) + b(row % 3 == 1 && (mux_name == "MUX_O1" || mux_name == "MUX_SR"));
    let (word, bit) = coords::trace_to_word_bit(col, row, 9, wl);
    Some((word, bit, b(sel_inverted(sel) ^ !c[3].is_empty())))
}

pub fn edge_mux_is_template_default(rbb_x: i64, rbb_row: i64, signal: &str, value: i64) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    if (rbb_x != 0 && rbb_x != 31) || ![0, 1, 30, 31].contains(&rbb_row) {
        return false;
    }
    let Some(c) = re(&R, EDGE_MUX_RE).captures(signal) else { return false };
    let sel = c[2].chars().next().unwrap();
    let is_complement = !c[3].is_empty();
    let default_value = b(sel == 'A') ^ b(is_complement);
    value == default_value
}

const EAST_EDGE_CLK_SEL: [(i64, (i64, i64)); 3] = [(7, (8, 11)), (8, (8, 4)), (10, (7, 10))];
const WEST_EDGE_CLK_SEL: [(i64, (i64, i64)); 7] = [(8, (8, 4)), (9, (7, 17)), (10, (7, 10)), (15, (5, 19)), (17, (4, 25)), (18, (4, 18)), (19, (4, 15))];
fn lk(t: &[(i64, (i64, i64))], k: i64) -> Option<(i64, i64)> {
    t.iter().find(|(a, _)| *a == k).map(|(_, v)| *v)
}

pub fn rbb_clk_sel_to_bitstream(rbb_x: i64, rbb_row: i64, signal: &str) -> Option<Vec<Bit3>> {
    if signal != "CLK_SEL" {
        return None;
    }
    if rbb_row == 1 {
        return Some(vec![(xyp_to_word(rbb_x, 26, 10), 23, 0)]);
    }
    if rbb_row == 0 && rbb_x != 0 && rbb_x != 31 {
        return Some(vec![(xyp_to_word(rbb_x, 26, 10), 28, 0)]);
    }
    if rbb_row == 30 && rbb_x != 0 && rbb_x != 31 {
        return Some(vec![(xyp_to_word(rbb_x, 26, 0), 22, 0)]);
    }
    if rbb_x == 0 {
        if let Some((pos, bit)) = lk(&WEST_EDGE_CLK_SEL, rbb_row) {
            return Some(vec![(xyp_to_word(0, 26, pos), bit, 0)]);
        }
    }
    if rbb_x == 31 {
        if let Some((pos, bit)) = lk(&EAST_EDGE_CLK_SEL, rbb_row) {
            return Some(vec![(xyp_to_word(31, 26, pos), bit, 0)]);
        }
    }
    if [1, 4, 7, 10, 13, 16, 19, 22, 25, 28].contains(&rbb_x) && (2..=28).contains(&rbb_row) && rbb_row % 2 == 0 {
        let ri = (rbb_row - 2) / 2;
        let bit_idx = 324 - 26 * ri + 16 * ((ri + 1) / 4);
        return Some(vec![(xyp_to_word(rbb_x + 1, 25, bit_idx / 32), bit_idx % 32, 0)]);
    }
    None
}

const MEMORY_CLB_ROWS: [i64; 4] = [6, 8, 22, 24];

fn we_sel_pos_bit(rbb_row: i64) -> (i64, i64) {
    let ri = (rbb_row - 2) / 2;
    let bc_abs = pos_table(ri) * 32 + bc_base_bit(ri);
    let we_abs = bc_abs - 10;
    (we_abs.div_euclid(32), we_abs.rem_euclid(32))
}

pub fn we_sel_to_bitstream(rbb_x: i64, rbb_row: i64, signal: &str) -> Option<Vec<Bit3>> {
    static R: OnceLock<Regex> = OnceLock::new();
    if !MEMORY_CLB_ROWS.contains(&rbb_row) {
        return None;
    }
    let m = re(&R, r"^WE_SEL\[(\d+)\]").captures(signal)?;
    let sel_bit = pint(&m[1]);
    if sel_bit > 2 {
        return None;
    }
    let (pos, bit) = we_sel_pos_bit(rbb_row);
    Some(vec![(xyp_to_word(rbb_x + 1, 26 + sel_bit, pos), bit, 0)])
}

pub fn memory_clb_logic_bits(rbb_x: i64, rbb_row: i64) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    for dx in 0..2 {
        for dy in [0, 2] {
            for wl in 26..31 {
                out.push(coords::trace_to_word_bit(rbb_row + dx, rbb_x + dy, 4, wl));
            }
        }
    }
    out.push(coords::trace_to_word_bit(rbb_row + 1, rbb_x + 1, 4, 30));
    out
}

fn row_class_shift(ri: i64) -> i64 {
    let is_q = (ri / 2) % 4 == 1;
    if is_q {
        0
    } else if ri % 4 == 0 {
        18
    } else {
        2
    }
}
fn slice_c_shift(ri: i64) -> i64 {
    let is_q = (ri / 2) % 4 == 1;
    if is_q {
        1
    } else if ri % 4 == 0 || ri % 4 == 1 {
        19
    } else {
        3
    }
}
fn slice_d_shift(ri: i64) -> i64 {
    if (ri / 2) % 4 == 1 { -2 } else { 0 }
}
fn slice_pos_bit(slice_idx: i64, ri: i64) -> Option<(i64, i64)> {
    let c0 = bc_base_bit(ri);
    let mut pos = pos_table(ri);
    let bit;
    match slice_idx {
        0 => bit = (c0 + row_class_shift(ri)).rem_euclid(32),
        1 => bit = (c0 + row_class_shift(ri) - 1).rem_euclid(32),
        2 => {
            bit = (c0 + slice_c_shift(ri)).rem_euclid(32);
            if ri == 13 {
                pos -= 1;
            }
        }
        3 => {
            bit = (c0 + slice_d_shift(ri)).rem_euclid(32);
            if ri == 0 {
                pos += 1;
            }
        }
        _ => return None,
    }
    Some((pos, bit))
}

const AQ1_SEL_Y_BASE: [((i64, i64), i64); 8] = [((0, 1), 0), ((0, 4), 0), ((1, 1), 0), ((1, 4), 0), ((2, 1), 18), ((2, 4), 8), ((3, 1), 24), ((3, 4), 3)];
const AMX_SEL_Y_BASE: [((i64, i64), i64); 8] = [((0, 1), 6), ((0, 4), 6), ((1, 1), 6), ((1, 4), 6), ((2, 1), 24), ((2, 4), 3), ((3, 1), 20), ((3, 4), 8)];
const OAQ_SEL_Y_BASE: [((i64, i64), i64); 8] = [((0, 1), 15), ((0, 4), 17), ((1, 1), 12), ((1, 4), 14), ((2, 1), 29), ((2, 4), 0), ((3, 1), 29), ((3, 4), 0)];

fn xmux_to_bitstream(rbb_x: i64, rbb_row: i64, slice_idx: i64, field_bit: i64, y_base_table: &[((i64, i64), i64)], oaq_lane: bool) -> Option<Bit3> {
    if rbb_row < 2 || rbb_row > 28 || rbb_row % 2 != 0 {
        return None;
    }
    let xc = rbb_x.rem_euclid(6);
    if xc != 1 && xc != 4 {
        return None;
    }
    let y_base = y_base_table.iter().find(|(k, _)| *k == (slice_idx, xc))?.1;
    let ri = (rbb_row - 2) / 2;
    let lane = if oaq_lane { if slice_idx == 3 { 3 } else if (0..3).contains(&slice_idx) { 2 } else { slice_idx } } else { slice_idx };
    let (pos, bit) = slice_pos_bit(lane, ri)?;
    let y_bs = (y_base + field_bit).rem_euclid(32);
    Some((xyp_to_word(rbb_x + 1, y_bs, pos), bit, b(field_bit == 1)))
}

pub fn aq1_sel_to_bitstream(x: i64, row: i64, sl: i64, fb: i64) -> Option<Bit3> {
    xmux_to_bitstream(x, row, sl, fb, &AQ1_SEL_Y_BASE, false)
}
pub fn amx_sel_to_bitstream(x: i64, row: i64, sl: i64, fb: i64) -> Option<Bit3> {
    xmux_to_bitstream(x, row, sl, fb, &AMX_SEL_Y_BASE, false)
}
pub fn oaq_sel_to_bitstream(x: i64, row: i64, sl: i64, fb: i64) -> Option<Bit3> {
    xmux_to_bitstream(x, row, sl, fb, &OAQ_SEL_Y_BASE, true)
}

const LUT_IPT_SEL_POS_BIT: [(i64, (i64, i64)); 4] = [(6, (8, 30)), (8, (8, 4)), (22, (3, 14)), (24, (2, 20))];

pub fn lut_ipt_sel_to_bitstream(rbb_x: i64, rbb_row: i64, signal: &str) -> Option<Bit3> {
    static R: OnceLock<Regex> = OnceLock::new();
    let m = re(&R, r"^LUT_IPT_SEL\[([0-3])\]$").captures(signal)?;
    let (pos, bit) = lk(&LUT_IPT_SEL_POS_BIT, rbb_row)?;
    Some((xyp_to_word(rbb_x + 1, 26 + pint(&m[1]), pos), bit, 0))
}

fn lut_ipt_sel_is_known_fixed_shape(rbb_row: i64, signal: &str, value: i64) -> bool {
    lk(&LUT_IPT_SEL_POS_BIT, rbb_row).is_some() && signal == "LUT_IPT_SEL[4]" && value == 0
}

fn default_skip_signal(rbb_x: i64, rbb_row: i64, signal: &str) -> bool {
    (rbb_x, rbb_row) == (16, 28) && signal == "MUX_D6/BSEL"
}

pub const CHIP_LEVEL_BASELINE_FIXUPS: [(usize, u32, bool); 13] = [
    (10933, 16, true), (10988, 17, true), (11032, 17, true), (11043, 17, true), (11076, 17, true), (11098, 12, true), (11120, 17, true),
    (11131, 17, true), (11164, 17, false), (11208, 17, true), (11208, 28, true), (11219, 17, true), (11252, 17, true),
];

#[derive(Default, Debug)]
pub struct Stats {
    pub total_sdc: usize,
    pub packed_formulaic: usize,
    pub packed_interior_mux: usize,
    pub packed_row_formula: usize,
    pub packed_db: usize,
    pub packed_clk: usize,
    pub packed_direct_nvm: usize,
    pub packed_edge_mux: usize,
    pub packed_rbb_clk: usize,
    pub packed_we_sel: usize,
    pub packed_lut_ipt: usize,
    pub packed_slice_mux: usize,
    pub skipped_slice_mux_uncovered: usize,
    pub packed_default_skip: usize,
    pub skipped_complement: usize,
    pub unmapped: usize,
    pub unmapped_signals: Vec<String>,
    pub route_words_copied: usize,
}

fn set_bit(words: &mut [u32], w: i64, bit: i64, v: bool) -> Result<(), String> {
    let slot = usize::try_from(w).ok().and_then(|i| words.get_mut(i)).ok_or("IndexError: list index out of range")?;
    if !(0..32).contains(&bit) {
        return Err("ValueError: bit out of range".into());
    }
    if v {
        *slot |= 1 << bit;
    } else {
        *slot &= !(1 << bit);
    }
    Ok(())
}

pub fn pack_bitstream(sdc_data: &SdcData, template_words: &[u32], db_mappings: &HashMap<String, DbMap>, row_formulas: &Formulas, route_template_words: Option<&[u32]>, route_claims: Option<&[(i64, i64, i64)]>) -> Result<(Vec<u32>, Stats), String> {
    static R_SELC: OnceLock<Regex> = OnceLock::new();
    static R_XORC: OnceLock<Regex> = OnceLock::new();
    static R_RBB: OnceLock<Regex> = OnceLock::new();
    static R_CLK: OnceLock<Regex> = OnceLock::new();
    static R_SLM: OnceLock<Regex> = OnceLock::new();
    static R_BC: OnceLock<Regex> = OnceLock::new();
    let mut words: Vec<u32> = template_words.to_vec();
    for (w, bit, v) in CHIP_LEVEL_BASELINE_FIXUPS {
        set_bit(&mut words, w as i64, bit as i64, v)?;
    }
    let mut stats = Stats { total_sdc: sdc_data.order.len(), ..Default::default() };
    if let Some(rt) = route_template_words {
        for wi in 0..words.len().min(rt.len()).min(template_words.len()) {
            let diff = rt[wi] ^ template_words[wi];
            if diff != 0 {
                words[wi] = (words[wi] & !diff) | (rt[wi] & diff);
                stats.route_words_copied += 1;
            }
        }
    }
    let sel_complement = re(&R_SELC, r"^(.+SEL)b$");
    let xor_complement = re(&R_XORC, r"^(.+XOR)b$");
    let rbb_re = re(&R_RBB, r"^RBB_(\d+)_(\d+)/(.*)");
    let clk_re = re(&R_CLK, r"^CLK_\d+_\d+_SEL$|^CLK_\d+_INV$");
    let slm_re = re(&R_SLM, r"^(AQ1|AMX|OAQ)_SEL_([ABCD])\[(\d+)\]");
    let bc_re = re(&R_BC, r"^(RBB_(\d+)_(\d+))/BC\[(\d+)\]");
    let get = |k: &str| sdc_data.map.get(k).copied();

    let mut sorted: Vec<(&String, i64)> = sdc_data.map.iter().map(|(k, v)| (k, *v)).collect();
    sorted.sort();
    let direct_nvm_overrides: Vec<(Bit3, i64)> = sorted.iter().filter_map(|(p, v)| direct_nvm_to_bitstream(p).map(|d| (d, *v))).collect();

    // `apply_bit` ignores out-of-range word/bit (returns False)
    let apply = |words: &mut Vec<u32>, w: i64, bit: i64, inv: i64, value: i64| {
        if w < 0 || w >= words.len() as i64 || !(0..32).contains(&bit) {
            return;
        }
        let _ = set_bit(words, w, bit, (value ^ inv) != 0);
    };

    for (sdc_path, value) in sorted {
        let sdc_path: &str = sdc_path;
        let cm = sel_complement.captures(sdc_path).or_else(|| xor_complement.captures(sdc_path));
        if let Some(cm) = cm {
            if sdc_data.map.contains_key(&cm[1]) {
                stats.skipped_complement += 1;
                continue;
            }
        }
        if let Some(m) = db_mappings.get(sdc_path) {
            apply(&mut words, m.word_idx, m.bit, m.inverted, value);
            stats.packed_db += 1;
            continue;
        }
        if clk_re.is_match(sdc_path) {
            if let Some((w, bit, inv)) = clk_mux_map().get(sdc_path) {
                apply(&mut words, *w, *bit, *inv, value);
                stats.packed_clk += 1;
                continue;
            } else if clk_mux_default(sdc_path) {
                stats.packed_clk += 1;
                continue;
            }
        }
        if direct_nvm_to_bitstream(sdc_path).is_some() {
            stats.packed_direct_nvm += 1;
            continue;
        }
        if is_header(sdc_path) {
            stats.packed_direct_nvm += 1;
            continue;
        }
        let rbb = rbb_re.captures(sdc_path).map(|m| (pint(&m[1]), pint(&m[2]), m.get(3).unwrap().as_str()));
        if let Some((rbb_x, rbb_row, signal)) = rbb {
            if default_skip_signal(rbb_x, rbb_row, signal) {
                stats.packed_default_skip += 1;
                continue;
            }
            if let Some((w, bit, inv)) = edge_mux_to_bitstream(rbb_x, rbb_row, signal) {
                apply(&mut words, w, bit, inv, value);
                stats.packed_edge_mux += 1;
                continue;
            }
            if edge_mux_is_template_default(rbb_x, rbb_row, signal, value) {
                stats.packed_edge_mux += 1;
                continue;
            }
            if let Some(result) = rbb_clk_sel_to_bitstream(rbb_x, rbb_row, signal) {
                for (w, bit, inv) in result {
                    apply(&mut words, w, bit, inv, value);
                }
                stats.packed_rbb_clk += 1;
                continue;
            }
            if let Some(result) = we_sel_to_bitstream(rbb_x, rbb_row, signal) {
                for (w, bit, inv) in result {
                    apply(&mut words, w, bit, inv, value);
                }
                let prefix = &sdc_path[..sdc_path.len() - signal.len()];
                if signal == "WE_SEL[0]" && !(0..3).any(|i| get(&format!("{prefix}WE_SEL[{i}]")).map_or(false, |v| v != 0)) {
                    for (w, bit) in memory_clb_logic_bits(rbb_x, rbb_row) {
                        apply(&mut words, w, bit, 0, 0);
                    }
                }
                stats.packed_we_sel += 1;
                continue;
            }
            if let Some(m) = slm_re.captures(signal) {
                let slice_idx = "ABCD".find(&m[2]).unwrap() as i64;
                let fb = pint(&m[3]);
                let result = match &m[1] {
                    "AQ1" => aq1_sel_to_bitstream(rbb_x, rbb_row, slice_idx, fb),
                    "AMX" => amx_sel_to_bitstream(rbb_x, rbb_row, slice_idx, fb),
                    _ => oaq_sel_to_bitstream(rbb_x, rbb_row, slice_idx, fb),
                };
                match result {
                    Some((w, bit, inv)) => {
                        apply(&mut words, w, bit, inv, value);
                        stats.packed_slice_mux += 1;
                    }
                    None => stats.skipped_slice_mux_uncovered += 1,
                }
                continue;
            }
            if let Some((w, bit, inv)) = lut_ipt_sel_to_bitstream(rbb_x, rbb_row, signal) {
                apply(&mut words, w, bit, inv, value);
                stats.packed_lut_ipt += 1;
                continue;
            }
            if lut_ipt_sel_is_known_fixed_shape(rbb_row, signal, value) {
                stats.packed_lut_ipt += 1;
                continue;
            }
            if !row_formulas.is_empty() && rbb_x != 0 && rbb_x != 31 {
                if let Some(formula) = row_formulas.get(&format!("{rbb_row}:{signal}")).filter(|f| f.truthy()) {
                    if let Some((w, bit, inv)) = row_formula_to_bitstream(formula, rbb_x)? {
                        apply(&mut words, w, bit, inv, value);
                        stats.packed_row_formula += 1;
                        continue;
                    }
                }
            }
            if let Some((w, bit, inv)) = interior_mux_to_bitstream(rbb_x, rbb_row, signal) {
                apply(&mut words, w, bit, inv, value);
                stats.packed_interior_mux += 1;
                continue;
            }
        }
        if let Some(m) = bc_re.captures(sdc_path) {
            if let Some((w, bit, inv)) = bc_to_bitstream(pint(&m[2]), pint(&m[3]), pint(&m[4])) {
                apply(&mut words, w, bit, inv, value);
                stats.packed_formulaic += 1;
                continue;
            }
        }
        stats.unmapped += 1;
        stats.unmapped_signals.push(sdc_path.to_string());
    }
    for ((w, bit, inv), value) in direct_nvm_overrides {
        apply(&mut words, w, bit, inv, value);
    }
    if let Some(claims) = route_claims {
        for &(w, bit, v) in claims {
            set_bit(&mut words, w, bit, v != 0)?;
        }
    }
    if sdc_uses_west_iob(sdc_data) {
        words[68] &= !(1 << 10);
    }
    Ok((words, stats))
}

pub fn sdc_uses_west_iob(sdc_data: &SdcData) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = re(&R, r"^RBB_(\d+)_(\d+)/MUX_(\w+)/(\w+)$");
    for path in &sdc_data.order {
        if sdc_data.map[path] != 1 {
            continue;
        }
        if let Some(m) = r.captures(path) {
            let x = pint(&m[1]);
            if (x == 0 || x == 1) && ["ASEL", "BSEL", "CSEL", "DSEL", "ESEL"].contains(&&m[4]) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value as J;

    fn fnv(h: u64, s: &str) -> u64 {
        s.bytes().fold(h, |h, c| (h ^ c as u64).wrapping_mul(0x100000001b3))
    }
    fn f3(r: Option<Bit3>) -> String {
        r.map_or("N".into(), |(a, b, c)| format!("{a},{b},{c}"))
    }
    fn fl(r: Option<Vec<Bit3>>) -> String {
        r.map_or("N".into(), |v| format!("[{}]", v.iter().map(|(a, b, c)| format!("{a},{b},{c}")).collect::<Vec<_>>().join(";")))
    }
    /// calls: (argument text as Python prints the tuple, result text)
    fn check(refj: &J, name: &str, calls: impl Iterator<Item = (String, String)>) {
        let (mut h, mut n) = (0xcbf29ce484222325u64, 0u64);
        for (args, res) in calls {
            h = fnv(h, &format!("{args}->{res}\n"));
            n += 1;
        }
        let r = &refj[name];
        assert_eq!(n, r["n"].as_u64().unwrap(), "{name}: call count");
        assert_eq!(h, r["fnv"].as_u64().unwrap(), "{name}: hash of results");
    }
    fn t3(a: i64, b: i64, c: &str) -> String {
        format!("({a}, {b}, \"{c}\")")
    }

    fn signals() -> Vec<String> {
        let sels = ["ASEL", "BSEL", "CSEL", "DSEL", "ESEL", "XOR"];
        let mut muxes: Vec<String> = Vec::new();
        for l in "ABCD".chars() {
            for k in "56I".chars() {
                muxes.push(format!("MUX_{l}{k}"));
            }
        }
        muxes.extend(["MUX_CE", "MUX_SR", "MUX_O0", "MUX_O1", "MUX_Z9"].map(String::from));
        let mut s: Vec<String> = Vec::new();
        for m in &muxes {
            for q in sels {
                s.push(format!("{m}/{q}"));
            }
        }
        for m in &muxes {
            for q in ["ASEL", "BSEL", "CSEL", "DSEL", "XOR"] {
                s.push(format!("{m}/{q}b"));
            }
        }
        for l in "ABCD".chars() {
            for k in ["syncSRen", "pol"] {
                s.push(format!("{l}Q{k}"));
            }
        }
        for l in "ABCD".chars() {
            for k in ["syncSRen", "pol"] {
                s.push(format!("O{l}Q{k}"));
            }
        }
        for l in "ABCD".chars() {
            s.push(format!("{l}6_TIE"));
        }
        s.extend(["QasyncSRen", "OQasyncSRen", "CIN_SEL[0]", "CIN_SEL[1]", "CIN_SEL[2]", "MUX_CE/CIN", "garbage", "CLK_SEL", "WE_SEL[0]", "WE_SEL[2]", "WE_SEL[3]", "WE_SEL[10]", "WE_SEL[1]x"].map(String::from));
        for f in ["AQ1", "AMX", "OAQ"] {
            for l in "ABCD".chars() {
                for b in 0..7 {
                    s.push(format!("{f}_SEL_{l}[{b}]"));
                }
            }
        }
        for b in 0..6 {
            s.push(format!("LUT_IPT_SEL[{b}]"));
        }
        s
    }

    #[test]
    fn mapping_functions_against_python() {
        let refj: J = serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/golden_extra/pack_ref.json")).unwrap()).unwrap();
        let xs_list: Vec<i64> = RBB_X_LIST.iter().copied().chain([2, 5]).collect();
        check(&refj, "bc", xs_list.iter().flat_map(|&x| (0..32).flat_map(move |r| (0..256).map(move |i| (format!("({x}, {r}, {i})"), f3(bc_to_bitstream(x, r, i)))))));
        let sigs = signals();
        let all = |f: &dyn Fn(i64, i64, &str) -> String| -> Vec<(String, String)> {
            let mut v = Vec::new();
            for x in 0..32 {
                for r in 0..32 {
                    for s in &sigs {
                        v.push((t3(x, r, s), f(x, r, s)));
                    }
                }
            }
            v
        };
        check(&refj, "interior", all(&|x, r, s| f3(interior_mux_to_bitstream(x, r, s))).into_iter());
        check(&refj, "edge", all(&|x, r, s| f3(edge_mux_to_bitstream(x, r, s))).into_iter());
        check(&refj, "side_iob", all(&|x, r, s| f3(side_iob_mux_to_bitstream(x, r, s))).into_iter());
        check(&refj, "we_sel", all(&|x, r, s| fl(we_sel_to_bitstream(x, r, s))).into_iter());
        check(&refj, "lut_ipt", all(&|x, r, s| f3(lut_ipt_sel_to_bitstream(x, r, s))).into_iter());
        let mut v = Vec::new();
        for x in [0, 1, 31] {
            for r in 0..32 {
                for s in &sigs {
                    for val in [0, 1] {
                        v.push((format!("({x}, {r}, \"{s}\", {val})"), (edge_mux_is_template_default(x, r, s, val) as i32).to_string()));
                    }
                }
            }
        }
        check(&refj, "edge_default", v.into_iter());
        let mut v = Vec::new();
        for x in 0..32 {
            for r in 0..32 {
                for s in ["CLK_SEL", "CLK_SELx"] {
                    v.push((t3(x, r, s), fl(rbb_clk_sel_to_bitstream(x, r, s))));
                }
            }
        }
        check(&refj, "rbb_clk", v.into_iter());
        for (name, f) in [("aq1", aq1_sel_to_bitstream as fn(i64, i64, i64, i64) -> Option<Bit3>), ("amx", amx_sel_to_bitstream), ("oaq", oaq_sel_to_bitstream)] {
            let mut v = Vec::new();
            for x in 0..32 {
                for r in 0..32 {
                    for s in 0..5 {
                        for fb in 0..7 {
                            v.push((format!("({x}, {r}, {s}, {fb})"), f3(f(x, r, s, fb))));
                        }
                    }
                }
            }
            check(&refj, name, v.into_iter());
        }
        let mut v = Vec::new();
        for x in RBB_X_LIST {
            for r in [6, 8, 22, 24] {
                let bits = memory_clb_logic_bits(x, r);
                v.push((format!("({x}, {r})"), format!("[{}]", bits.iter().map(|(w, b)| format!("{w},{b},0")).collect::<Vec<_>>().join(";"))));
            }
        }
        check(&refj, "memory_clb_logic", v.into_iter());
        let dn = ["NVM_R0_B0", "NVM_R14_B31", "NVM_R15_B0", "NVM_R3_B32", "RAW_W0_B0", "RAW_W11263_B31", "RAW_W11264_B0", "RAW_W5_B32", "HEADER_200", "junk", "NVM_R1_B2x"];
        check(&refj, "direct_nvm", dn.iter().map(|s| (format!("(\"{s}\",)"), f3(direct_nvm_to_bitstream(s)))));
        let mut clk: Vec<String> = Vec::new();
        for n in 0..12 {
            for m in 0..5 {
                clk.push(format!("CLK_{n}_{m}_SEL"));
            }
        }
        for n in 0..12 {
            clk.push(format!("CLK_{n}_INV"));
        }
        check(&refj, "clk_map", clk.iter().map(|s| (format!("(\"{s}\",)"), f3(clk_mux_map().get(s.as_str()).copied()))));
        check(&refj, "clk_default", clk.iter().map(|s| (format!("(\"{s}\",)"), f3(if clk_mux_default(s) { Some((1, 0, 0)) } else { None }))));
        let formulas = load_row_formulas(&database_dir());
        if !formulas.is_empty() {
            let mut keys: Vec<&String> = formulas.keys().collect();
            keys.sort();
            let mut v = Vec::new();
            for k in keys {
                for x in 0..32 {
                    v.push((format!("(\"{k}\", {x})"), f3(row_formula_to_bitstream(&formulas[k], x).unwrap())));
                }
            }
            check(&refj, "row_formula", v.into_iter());
        }
    }

    fn database_dir() -> std::path::PathBuf {
        crate::bitgen::database::db_dir()
    }

    /// pack_bitstream on the 13 golden SDCs: the words equal golden/*/bitstream.bin
    #[test]
    fn pack_bitstream_matches_golden() {
        let db = database_dir();
        let Ok(tpl) = std::fs::read(db.join("template.bin")) else { return };
        let words = |b: &[u8]| -> Vec<u32> { b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect() };
        let tw = words(&tpl);
        let maps = load_mapping_db(&db).unwrap();
        let formulas = load_row_formulas(&db);
        let gold = Path::new(env!("CARGO_MANIFEST_DIR")).join("golden");
        let mut n = 0;
        for d in std::fs::read_dir(&gold).unwrap() {
            let d = d.unwrap().path();
            if !d.join("placed.sdc").exists() || !d.join("bitstream.bin").exists() {
                continue;
            }
            let sdc = parse_sdc(&d.join("placed.sdc")).unwrap();
            let rt = words(&std::fs::read(d.join("route.bin")).unwrap());
            let (w, st) = pack_bitstream(&sdc, &tw, &maps, &formulas, Some(&rt), None).unwrap();
            assert_eq!(w, words(&std::fs::read(d.join("bitstream.bin")).unwrap()), "{}", d.display());
            assert_eq!(st.unmapped, 0, "{}", d.display());
            n += 1;
        }
        assert!(n >= 1);
    }
}
