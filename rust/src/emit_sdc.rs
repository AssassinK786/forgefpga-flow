// SPDX-License-Identifier: GPL-3.0-or-later
//! tools/emit_sdc.py, first half (R7a): constants and helper functions up to `collect_clock_sources` /
//! `resolve_shared_clock_domain`, plus `land_on_lut_inputs`. The SDC text is built in a `String` (Python's file `f`).
//! Python's UnsupportedBackendFeature is `E::Unsupported` (main prints `ERROR: ...`, exit 2); every other Python
//! exception (KeyError, ...) is `E::Other`.
#![allow(dead_code)]

use crate::bitgen::bitstream::Image;
use crate::bitgen::{coords, database};
use crate::hb_emit::Od;
use crate::ojson::Value;
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;
use std::sync::OnceLock;

#[derive(Debug, PartialEq)]
pub enum E {
    Unsupported(String),
    Other(String),
}
pub type R<T> = Result<T, E>;

impl From<String> for E {
    fn from(s: String) -> E {
        E::Other(s)
    }
}
impl From<&str> for E {
    fn from(s: &str) -> E {
        E::Other(s.to_string())
    }
}
fn unsup<T>(m: String) -> R<T> {
    Err(E::Unsupported(m))
}

pub type Lands = HashMap<(i64, i64, i64), i64>;
pub type Bit = (i64, i64, i64); // (word or reg, bit, value)

const L1_SX_TO_L0: [(i64, i64); 4] = [(0, 2), (1, 3), (2, 10), (3, 11)];

pub fn site_to_rbb(sx: i64, sy: i64, site_type: &str) -> R<(i64, i64)> {
    let mut sx = sx;
    if site_type == "L1" {
        sx = L1_SX_TO_L0.iter().find(|(a, _)| *a == sx).ok_or_else(|| format!("KeyError: {sx}"))?.1;
    }
    Ok((3 * sy + 1, 2 * sx + 2))
}

pub fn dedicated_pin(sl: i64, k: i64) -> i64 {
    assert!((0..=3).contains(&k), "AssertionError");
    sl * 6 + k
}

pub const SLICE_LETTER: [&str; 4] = ["A", "B", "C", "D"];

pub fn warn(msg: &str) {
    eprintln!("WARNING: {msg}");
}

// ---- Python-ish value access ----
fn key_err(k: &str) -> E {
    E::Other(format!("KeyError: '{k}'"))
}
pub fn req<'a>(v: &'a Value, k: &str) -> R<&'a Value> {
    v.get(k).ok_or_else(|| key_err(k))
}
/// int(x) for the JSON types a placement field can have.
pub fn to_int(v: &Value) -> R<i64> {
    match v {
        Value::Int(i) => Ok(*i as i64),
        Value::Bool(b) => Ok(*b as i64),
        Value::Float(f) => Ok(f.parse::<f64>().map_err(|e| e.to_string())?.trunc() as i64),
        Value::Str(s) => s.trim().parse::<i64>().map_err(|_| E::Other(format!("ValueError: invalid literal for int() with base 10: {}", py_repr(s)))),
        _ => Err(E::Other("TypeError: int() argument must be a string or a number".into())),
    }
}
pub fn req_int(v: &Value, k: &str) -> R<i64> {
    to_int(req(v, k)?)
}
/// int(v.get(k, default))
pub fn get_int(v: &Value, k: &str, default: i64) -> R<i64> {
    match v.get(k) {
        Some(x) => to_int(x),
        None => Ok(default),
    }
}
pub fn get_truthy(v: &Value, k: &str) -> bool {
    v.get(k).map_or(false, |x| x.truthy())
}
pub fn get_str<'a>(v: &'a Value, k: &str) -> R<&'a str> {
    match v.get(k) {
        Some(Value::Str(s)) => Ok(s),
        Some(_) => Err("TypeError: expected a string".into()),
        None => Ok(""),
    }
}
pub fn py_repr(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut o = String::new();
    o.push(q);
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
            c => o.push(c),
        }
    }
    o.push(q);
    o
}
fn repr_ints(v: &[i64]) -> String {
    format!("[{}]", v.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", "))
}
fn repr_strs(v: &[String]) -> String {
    format!("[{}]", v.iter().map(|s| py_repr(s)).collect::<Vec<_>>().join(", "))
}
fn list_int(v: &Value, k: &str) -> R<Vec<i64>> {
    req(v, k)?.arr().ok_or_else(|| E::Other(format!("TypeError: '{k}' is not a list")))?.iter().map(to_int).collect()
}
fn at(v: &[i64], i: usize) -> R<i64> {
    v.get(i).copied().ok_or_else(|| E::Other("IndexError: list index out of range".into()))
}
fn land(lands: &Lands, sx: i64, sy: i64, pin: i64) -> R<i64> {
    lands.get(&(sx, sy, pin)).copied().ok_or_else(|| E::Other(format!("KeyError: ({sx}, {sy}, {pin})")))
}
/// `1 << n` (Python ints are unbounded; the values here are < 64)
fn shl(n: i64) -> R<i64> {
    if !(0..63).contains(&n) {
        return Err(E::Other("ValueError: shift count out of range".into()));
    }
    Ok(1i64 << n)
}

// (ram_mode, lut_ipt_sel, active slices, init slices {slice: index})
struct Spec {
    ram_mode: i64,
    lut_ipt_sel: i64,
    active: &'static [i64],
    init_slices: &'static [(i64, i64)],
}
fn distram_spec(rt: &str) -> Option<Spec> {
    let s = |ram_mode, lut_ipt_sel, active, init_slices| Some(Spec { ram_mode, lut_ipt_sel, active, init_slices });
    match rt {
        "RAM32X1S" => s(1, 0, &[3][..], &[(3, 0)][..]),
        "RAM64X1S" => s(2, 0, &[2, 3], &[(2, 0), (3, 1)]),
        "RAM128X1S" => s(3, 0, &[0, 1, 2, 3], &[(0, 0), (1, 1), (2, 2), (3, 3)]),
        "RAM32X1D" => s(1, 8, &[2, 3], &[(2, 0), (3, 0)]),
        "RAM64X1D" => s(2, 4, &[0, 1, 2, 3], &[(0, 0), (1, 1), (2, 0), (3, 1)]),
        "RAM32M_BP" => s(1, 14, &[0, 1, 2, 3], &[(0, 0), (1, 1), (2, 2), (3, 3)]),
        "SRL16E" => s(0, 8, &[3], &[(3, 0)]),
        "SRLC32E" => s(0, 8, &[2, 3], &[(2, 1), (3, 0)]),
        _ => None,
    }
}
const LUT_ON_BITS: [[(i64, i64, i64, i64); 2]; 4] = [
    [(0, 0, 6, 25), (0, 1, 10, 22)],
    [(1, 0, 6, 25), (1, 1, 10, 22)],
    [(1, 2, 6, 25), (1, 1, 10, 29)],
    [(0, 2, 6, 25), (0, 1, 10, 29)],
];
const RAM_XOR_TILE: [(i64, i64); 4] = [(0, 0), (1, 0), (1, 2), (0, 2)];

pub type ClockSources = Od<i64, Value>;

pub fn word_bit(x: i64, y: i64, bl: i64, wl: i64) -> (i64, i64) {
    coords::trace_to_word_bit(x, y, bl, wl)
}

fn nvm(f: &mut String, wb: (i64, i64), value: i64) {
    emit_direct_nvm_bit(f, wb.0, wb.1, value);
}

/// Python's int(str, 0)
fn int_base0(s: &str) -> R<u128> {
    let t = s.trim().replace('_', "");
    let bad = || E::Other(format!("ValueError: invalid literal for int() with base 0: {}", py_repr(s)));
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r.to_string()),
        None => (false, t.strip_prefix('+').unwrap_or(&t).to_string()),
    };
    let l = t.to_ascii_lowercase();
    let v = if let Some(h) = l.strip_prefix("0x") {
        u128::from_str_radix(h, 16)
    } else if let Some(o) = l.strip_prefix("0o") {
        u128::from_str_radix(o, 8)
    } else if let Some(b) = l.strip_prefix("0b") {
        u128::from_str_radix(b, 2)
    } else if l.len() > 1 && l.starts_with('0') && l.chars().any(|c| c != '0') {
        return Err(bad());
    } else {
        l.parse::<u128>()
    }
    .map_err(|_| bad())?;
    if neg && v != 0 {
        return Err(E::Other("ValueError: negative init".into()));
    }
    Ok(v)
}

pub fn emit_distram_rbb(f: &mut String, prefix: &str, rbb_x: i64, rbb_y: i64, ram: &Value, lands: &Lands, clock_sources: &ClockSources) -> R<()> {
    let rt = req(ram, "ram_type")?.str().ok_or("TypeError: ram_type")?;
    let Some(spec) = distram_spec(rt) else { return unsup(format!("{prefix}: unsupported distributed RAM type {}", py_repr(rt))) };
    if ![6, 8, 22, 24].contains(&rbb_y) {
        return unsup(format!("{prefix}: distributed RAM {rt} placed on non-memory row {rbb_y}"));
    }
    let (sx, sy) = (req_int(ram, "sx")?, req_int(ram, "sy")?);
    let m5_pins = list_int(ram, "m5_pins")?;
    let xi_pins = list_int(ram, "xi_pins")?;
    let xi_inv: Vec<i64> = match ram.get("xi_inverted") {
        Some(_) => list_int(ram, "xi_inverted")?,
        None => vec![0, 0, 0, 0],
    };
    let we_sel = land(lands, sx, sy, req_int(ram, "we_pin")?)?;
    let unused_m5_mask = 1i64 << if we_sel == 0 { 1 } else { 0 };
    let is_srl = rt == "SRL16E" || rt == "SRLC32E";
    let ch_mask = |pin: i64| -> R<i64> { if pin >= 0 { shl(land(lands, sx, sy, pin)?) } else { Ok(1) } };

    for sl in 0..4usize {
        let letter = SLICE_LETTER[sl];
        let m5 = if at(&m5_pins, sl)? >= 0 { ch_mask(m5_pins[sl])? } else { unused_m5_mask };
        emit_mux_sel(f, prefix, &format!("MUX_{letter}5"), m5, 4);
        let m6 = if (rt == "RAM64X1S" || rt == "SRLC32E") && (sl == 2 || sl == 3) {
            ch_mask(at(&xi_pins, 2)?)?
        } else if rt == "RAM128X1S" {
            ch_mask(at(&xi_pins, 2)?)?
        } else if rt == "RAM64X1D" {
            ch_mask(if sl == 0 || sl == 1 { at(&xi_pins, 0)? } else { at(&xi_pins, 2)? })?
        } else if rt == "RAM32M_BP" {
            ch_mask(at(&xi_pins, sl)?)?
        } else {
            1
        };
        emit_mux_sel(f, prefix, &format!("MUX_{letter}6"), m6, 4);
        writeln!(f, "set_case_analysis 0 {prefix}/{letter}6_TIE").unwrap();
        if at(&xi_pins, sl)? >= 0 {
            emit_mux_sel_with_xor(f, prefix, &format!("MUX_{letter}I"), shl(land(lands, sx, sy, xi_pins[sl])?)?, at(&xi_inv, sl)?, 5);
        } else {
            emit_mux_sel_with_xor(f, prefix, &format!("MUX_{letter}I"), 16, 1, 5);
        }
    }
    emit_mux_sel_with_xor(f, prefix, "MUX_CE", 16, 0, 5);
    writeln!(f, "set_case_analysis 0 {prefix}/MUX_CE/CIN").unwrap();
    emit_mux_sel_with_xor(f, prefix, "MUX_SR", 1, 1, 5);
    writeln!(f, "set_case_analysis 0 {prefix}/QasyncSRen").unwrap();
    writeln!(f, "set_case_analysis 0 {prefix}/OQasyncSRen").unwrap();

    let init_val: u128 = match ram.get("init") {
        None => 0,
        Some(Value::Str(s)) => int_base0(s)?,
        Some(v) => to_int(v)? as u128,
    };
    for sl in 0..4i64 {
        let idx = spec.init_slices.iter().find(|(s, _)| *s == sl).map(|(_, i)| *i);
        let chunk: u128 = match idx {
            Some(i) if is_srl => {
                let s16 = ((init_val >> (16 * i)) & 0xFFFF) as u16;
                let rev = s16.reverse_bits() as u128;
                (rev | (rev << 16)) << 32
            }
            Some(i) => ((init_val >> (32 * i)) & 0xFFFF_FFFF) << 32,
            None => 0,
        };
        for bit in 0..64 {
            let bc_idx = (3 - sl) * 64 + bit;
            writeln!(f, "set_case_analysis {} {prefix}/BC[{bc_idx}]", (chunk >> bit) & 1).unwrap();
        }
    }
    for bit in 0..3 {
        writeln!(f, "set_case_analysis {} {prefix}/WE_SEL[{bit}]", (we_sel >> bit) & 1).unwrap();
    }
    for bit in 0..5 {
        writeln!(f, "set_case_analysis {} {prefix}/LUT_IPT_SEL[{bit}]", (spec.lut_ipt_sel >> bit) & 1).unwrap();
    }
    let clk_sel = get_int(ram, "clk_domain", 0)?;
    if clk_sel == 1 && !clock_sources.map.contains_key(&1) {
        return unsup(format!("{prefix}: Clock_1 selected but no dedicated N1 clock source is constrained"));
    }
    writeln!(f, "set_case_analysis {clk_sel} {prefix}/CLK_SEL").unwrap();

    nvm(f, word_bit(rbb_y, rbb_x + 1, 4, 30), spec.ram_mode & 1);
    nvm(f, word_bit(rbb_y, rbb_x + 1, 4, 31), (spec.ram_mode >> 1) & 1);
    for sl in 0..4usize {
        let lut_on = if spec.active.contains(&(sl as i64)) { 0 } else { 1 };
        for (dx, dy, bl, wl) in LUT_ON_BITS[sl] {
            nvm(f, word_bit(rbb_y + dx, rbb_x + dy, bl, wl), lut_on);
        }
    }
    nvm(f, word_bit(rbb_y + 1, rbb_x + 1, 4, 30), 1);
    nvm(f, word_bit(rbb_y + 1, rbb_x, 9, 29), 0);
    nvm(f, word_bit(rbb_y + 1, rbb_x, 10, 30), 0);
    nvm(f, word_bit(rbb_y + 1, rbb_x + 1, 4, 29), get_int(ram, "we_pol", 1)?);
    let xor_mat: Vec<Vec<i64>> = match ram.get("xor") {
        Some(x) => x.arr().ok_or("TypeError: xor")?.iter().map(|r| r.arr().ok_or_else(|| E::from("TypeError: xor row"))?.iter().map(to_int).collect::<R<Vec<_>>>()).collect::<R<_>>()?,
        None => vec![vec![0; 5]; 4],
    };
    for sl in 0..4usize {
        let (dx, dy) = RAM_XOR_TILE[sl];
        for k in 0..5usize {
            let val = if spec.active.contains(&(sl as i64)) {
                if k == 4 && is_srl && at(&m5_pins, sl)? < 0 {
                    // Undriven MUX_x5 idles high on the left half (rbb_x <= 13) and low on the right half (rbb_x >= 16)
                    if rbb_x >= 16 { 1 } else { 0 }
                } else {
                    at(xor_mat.get(sl).ok_or("IndexError: list index out of range")?, k)?
                }
            } else if k == 4 && rbb_x >= 16 {
                1
            } else {
                0
            };
            nvm(f, word_bit(rbb_y + dx, rbb_x + dy, 4, 26 + k as i64), val);
        }
    }
    Ok(())
}

pub const CLOCK_MUX_DEFAULT_8: [i64; 4] = [0, 0, 0, 0];
pub const CLOCK_MUX_DEFAULT_9: [i64; 4] = [0, 1, 1, 0];
/// The GPIOs whose configuration bits are not at their own number's place.
pub fn gpio_config_slot(g: i64) -> i64 {
    match g {
        16 => 18,
        18 => 16,
        _ => g,
    }
}
/// (token, domain) -> (mux index, bits)
pub const CLOCK_SOURCE_MUX_BITS: [((&str, i64), (i64, [i64; 4])); 9] = [
    (("W0", 0), (8, [0, 0, 0, 0])),
    (("W0", 1), (9, [0, 0, 0, 0])),
    (("W1", 0), (8, [1, 0, 0, 0])),
    (("W1", 1), (9, [1, 0, 0, 0])),
    (("N0", 0), (8, [0, 0, 1, 0])),
    (("N0", 1), (9, [0, 0, 1, 0])),
    (("N1", 1), (9, [1, 0, 1, 0])),
    (("E0", 1), (9, [0, 1, 1, 0])),
    (("E1", 1), (9, [1, 1, 1, 0])),
];
pub fn clock_source_mux_bits(token: &str, domain: i64) -> Option<(i64, [i64; 4])> {
    CLOCK_SOURCE_MUX_BITS.iter().find(|((t, d), _)| *t == token && *d == domain).map(|(_, v)| *v)
}
/// _CLOCK_INPUT_CODE: token -> bits (the last entry per token wins, as in the dict comprehension)
pub fn clock_input_code(token: &str) -> Option<[i64; 4]> {
    CLOCK_SOURCE_MUX_BITS.iter().filter(|((t, _), _)| *t == token).last().map(|(_, (_, b))| *b)
}
pub const E0_CLOCK_BITS: [(i64, i64, i64, i64); 8] = [(15, 13, 6, 25), (16, 13, 6, 25), (15, 14, 4, 26), (16, 14, 4, 26), (15, 15, 6, 25), (16, 15, 6, 25), (15, 17, 4, 26), (16, 17, 4, 26)];
pub const OSC_CTRL_EN_BITS: [Bit; 1] = [(13, 13, 0)];
const EAST_PAD_ENABLE_TILE: [(i64, (i64, i64)); 11] = [(4, (4, 9)), (5, (5, 9)), (6, (6, 9)), (8, (8, 9)), (9, (8, 10)), (22, (22, 9)), (23, (22, 10)), (24, (24, 9)), (25, (24, 10)), (26, (26, 9)), (27, (27, 9))];
const WEST_PAD_TILE: [(i64, (i64, i64)); 10] = [(6, (6, 9)), (7, (6, 10)), (8, (8, 9)), (9, (8, 10)), (10, (10, 9)), (12, (12, 9)), (22, (22, 9)), (23, (22, 10)), (24, (24, 9)), (25, (24, 10))];

fn tile_lookup(t: &[(i64, (i64, i64))], k: i64) -> Option<(i64, i64)> {
    t.iter().find(|(a, _)| *a == k).map(|(_, v)| *v)
}

pub fn permute_init(init: u128, perm: &[Vec<i64>]) -> u128 {
    let mut new_init = 0u128;
    for addr in 0..64u32 {
        let mut log_addr = 0u32;
        for bit in 0..6usize {
            if (addr >> bit) & 1 != 0 {
                for &logical in &perm[bit] {
                    if logical >= 0 {
                        log_addr |= 1 << logical;
                    }
                }
            }
        }
        if (init >> log_addr) & 1 != 0 {
            new_init |= 1 << addr;
        }
    }
    new_init
}

/// -> (perm, mux5_pin, mux6_pin); each perm slot is a list (Python: an int or a tuple), [-1] = unused.
pub fn assign_pins(sl: i64, pins: &[i64]) -> R<(Vec<Vec<i64>>, i64, i64)> {
    let ded: Vec<i64> = (0..4).map(|k| dedicated_pin(sl, k)).collect();
    let (mut on_dedicated, mut on_nondedicated) = (Vec::new(), Vec::new());
    for k in 0..6usize {
        let pin = at(pins, k)?;
        if pin < 0 {
            continue;
        }
        if ded.contains(&pin) {
            on_dedicated.push((k as i64, pin, pin - sl * 6));
        } else {
            on_nondedicated.push((k as i64, pin));
        }
    }
    let mut perm: Vec<Vec<i64>> = vec![vec![-1]; 6];
    for (log_k, _pin, ded_slot) in on_dedicated {
        let slot = &mut perm[ded_slot as usize];
        if *slot == vec![-1] {
            *slot = vec![log_k];
        } else {
            slot.push(log_k);
        }
    }
    let (mut mux5_pin, mut mux6_pin) = (-1, -1);
    for (log_k, pin) in on_nondedicated {
        if pin % 6 == 4 && mux5_pin < 0 {
            perm[4] = vec![log_k];
            mux5_pin = pin;
        } else if pin % 6 == 5 && mux6_pin < 0 {
            perm[5] = vec![log_k];
            mux6_pin = pin;
        } else {
            return unsup(format!("slice {}: input on pin {pin} has no way into its LUT", SLICE_LETTER[sl as usize]));
        }
    }
    Ok((perm, mux5_pin, mux6_pin))
}

pub fn emit_mux_sel(f: &mut String, prefix: &str, mux_name: &str, value: i64, n_bits: usize) {
    const SEL: [&str; 5] = ["ASEL", "BSEL", "CSEL", "DSEL", "ESEL"];
    for i in 0..n_bits {
        let bit = (value >> i) & 1;
        writeln!(f, "set_case_analysis {bit} {prefix}/{mux_name}/{}", SEL[i]).unwrap();
        writeln!(f, "set_case_analysis {} {prefix}/{mux_name}/{}b", 1 - bit, SEL[i]).unwrap();
    }
}

pub fn emit_mux_sel_with_xor(f: &mut String, prefix: &str, mux_name: &str, value: i64, xor_val: i64, n_bits: usize) {
    emit_mux_sel(f, prefix, mux_name, value, n_bits);
    writeln!(f, "set_case_analysis {xor_val} {prefix}/{mux_name}/XOR").unwrap();
    writeln!(f, "set_case_analysis {} {prefix}/{mux_name}/XORb", 1 - xor_val).unwrap();
}

pub fn emit_direct_nvm_bit(f: &mut String, reg: i64, bit: i64, value: i64) {
    if reg < 15 {
        writeln!(f, "set_case_analysis {value} TILE_00/NVM_R{reg}_B{bit}").unwrap();
    } else {
        writeln!(f, "set_case_analysis {value} TILE_00/RAW_W{reg}_B{bit}").unwrap();
    }
}

pub fn input_bits(row: i64, col: i64, k: i64, bram: bool, in_ff: bool, in_ff_domain: i64) -> R<Vec<Bit>> {
    let wl = if k == 0 { if in_ff { 24 } else { 16 } } else if row.rem_euclid(3) == 1 { 17 } else { 23 };
    if bram {
        let (w, b) = word_bit(col, row, 9, wl);
        return Ok(vec![(w, b, 0)]);
    }
    let tiles: &[(i64, (i64, i64))] = if row == 0 { &WEST_PAD_TILE } else if row == 31 { &EAST_PAD_ENABLE_TILE } else { &[] };
    let Some((tile, bl)) = tile_lookup(tiles, col) else { return unsup(format!("input {k} of pad RBB_{row}_{col} is not RE-backed")) };
    let (w, b) = word_bit(tile, row, bl, wl);
    let mut bits = vec![(w, b, 0)];
    if in_ff && k == 0 {
        let (w, b) = word_bit(col, row, 4, 26);
        bits.push((w, b, in_ff_domain));
    }
    Ok(bits)
}

fn template() -> R<&'static Image> {
    static T: OnceLock<Result<Image, String>> = OnceLock::new();
    T.get_or_init(|| Image::from_template(&database::db_dir().join("template.bin"))).as_ref().map_err(|e| E::Other(e.clone()))
}

pub fn template_bit(x: i64, y: i64, bl: i64, wl: i64) -> R<i64> {
    let (word, bit) = word_bit(x, y, bl, wl);
    let t = template()?;
    if t.words.len() != coords::WORDS as usize {
        return Err(E::Other("struct.error: unpack requires a buffer of 45056 bytes".into()));
    }
    Ok(t.get_word_bit(word, bit as u32) as i64)
}

pub fn held_control_bits(held: &Value) -> R<Vec<Bit>> {
    let (x, y, out, value) = (req_int(held, "x")?, req_int(held, "y")?, req_int(held, "out")?, req_int(held, "value")?);
    let wl = if out == 0 { 6 } else if y.rem_euclid(3) == 1 { 14 } else { 13 };
    let where_ = (x, y, 9, wl);
    // RBB_31_0 (0, 31) is zeroed in template.bin; _CHIP_LEVEL_BASELINE_FIXUPS sets its idle polarity bit to 1.
    let base = if (x, y) == (0, 31) { 1 } else { template_bit(where_.0, where_.1, where_.2, where_.3)? };
    let a = word_bit(x, y, 8 - out, 1);
    let b = word_bit(where_.0, where_.1, where_.2, where_.3);
    Ok(vec![(a.0, a.1, 0), (b.0, b.1, base ^ value)])
}

pub fn control_pad(iob: &Value) -> R<(Vec<(&'static str, i64)>, Vec<Bit>)> {
    let (gx, gy) = (req_int(iob, "gx")?, req_int(iob, "gy")?);
    let b0 = if get_truthy(iob, "net") { get_int(iob, "pad_in_d0_branch", -1)? } else { -1 };
    let b1 = if get_truthy(iob, "oe_net") { get_int(iob, "oe_d0_branch", -1)? } else { -1 };
    let branches = [b0, b1];
    let free = [0, 2, 1, 3].into_iter().find(|b| !branches.contains(b)).ok_or("StopIteration")?;
    let pick = |b: i64| 1i64 << if b >= 0 { b } else { free };
    let muxes = vec![("MUX_O0", pick(b0)), ("MUX_O1", pick(b1)), ("MUX_CE", 1 << free), ("MUX_SR", 1 << free)];
    let mut bits = Vec::new();
    for out in 0..2usize {
        if branches[out] >= 0 {
            let a = word_bit(gy, gx, 8 - out as i64, 1);
            bits.push((a.0, a.1, 0));
            let wl = if out == 0 { 6 } else if gx.rem_euclid(3) == 1 { 14 } else { 13 };
            let b = word_bit(gy, gx, 9, wl);
            bits.push((b.0, b.1, 1));
        }
    }
    Ok((muxes, bits))
}

/// -> (mux_o0, mux_o1, shared)
pub fn derive_edge_iob_output_muxes(iob: &Value) -> R<(i64, i64, i64)> {
    let gx = get_int(iob, "gx", -1)?;
    let gy = get_int(iob, "gy", -1)?;
    if gx != 0 && gx != 31 {
        return unsup(format!("IOB at ({gx},{gy}) is no row-0 or row-31 pad"));
    }
    let data_branch = get_int(iob, "pad_in_d0_branch", -1)?;
    if data_branch < 0 {
        return unsup(format!("IOB at ({gx},{gy}) has no pad_in_d0_branch in placement"));
    }
    let oe_branch = if get_truthy(iob, "oe_net") { get_int(iob, "oe_d0_branch", -1)? } else { -1 };
    let shared_b = (0..4).filter(|b| *b != data_branch && *b != oe_branch).min().ok_or("ValueError: min() arg is an empty sequence")?;
    let shared = 1i64 << shared_b;
    Ok((1i64 << data_branch, if oe_branch >= 0 { 1i64 << oe_branch } else { shared }, shared))
}

pub fn derive_edge_iob_output_nvm_bits(iob: &Value) -> R<Vec<Bit>> {
    let gx = get_int(iob, "gx", -1)?;
    let gy = get_int(iob, "gy", -1)?;
    let tiles: &[(i64, (i64, i64))] = if gx == 31 { &EAST_PAD_ENABLE_TILE } else if gx == 0 && gy != 25 { &WEST_PAD_TILE } else { &[] };
    if let Some((et, ebl)) = tile_lookup(tiles, gy) {
        let shared = derive_edge_iob_output_muxes(iob)?.2;
        let shift = (gx.rem_euclid(3) == 1) as i64;
        let driven_oe = get_truthy(iob, "oe_net");
        let mut lane4: Vec<(i64, i64)>;
        if driven_oe {
            // O1 is driven by a pad-only LUT (non-inverting wl=13+shift=1, template default).
            // SR and CE rest on `shared`: branches A(1)/C(4) match template; B(2)/D(8) invert.
            lane4 = if shared == 2 || shared == 8 { vec![(21 + shift, 1), (30, 0)] } else { vec![] };
        } else {
            if shared != 1 && shared != 2 {
                return unsup(format!("output at ({gx},{gy}): unexpected idle branch {shared}"));
            }
            lane4 = if shared == 1 { vec![(13 + shift, 0)] } else { vec![(21 + shift, 1), (30, 0)] };
            if gx == 0 && shared != 1 {
                lane4.push((13, 0));
            }
        }
        let out_ff = get_truthy(iob, "out_ff");
        let mut bits: Vec<Bit> = Vec::new();
        let mut push = |wb: (i64, i64), v: i64| bits.push((wb.0, wb.1, v));
        push(word_bit(gy, gx, 7, 1), driven_oe as i64);
        push(word_bit(gy, gx, 8, 1), if out_ff { 0 } else { 1 });
        push(word_bit(gy, gx, 4, 26), to_int(req(iob, "domain")?)?);
        push(word_bit(et, gx, ebl, 25), 0);
        for (wl, v) in lane4 {
            push(word_bit(et, gx, ebl, wl), v);
        }
        return Ok(bits);
    }
    if gx == 31 {
        return unsup(format!("east-edge output at (31,{gy}) is not RE-backed (GPIO8-18 are)"));
    }
    Ok(if (gx, gy) == (0, 25) { OSC_CTRL_EN_BITS.to_vec() } else { vec![] })
}

pub fn ff_is_set_type(ff_type: &str) -> bool {
    ff_type == "FDSE" || ff_type == "FDPE"
}

pub fn validate_ff(ff: &Value, prefix: &str) -> R<()> {
    let ft = ff.get("ff_type").filter(|v| v.truthy());
    let ff_type = match ft {
        Some(v) => v.str().ok_or("TypeError: ff_type")?,
        None => "FDRE",
    };
    if !["FDRE", "FDSE", "FDCE", "FDPE"].contains(&ff_type) {
        return unsup(format!("{prefix}: unknown FF type {ff_type}"));
    }
    if get_truthy(ff, "is_c_inverted") {
        return unsup(format!("{prefix}: IS_C_INVERTED is not supported; vendor RE shows the fabric FFs ignore per-FF clock inversion"));
    }
    if get_int(ff, "init", 0)? != 0 && !ff_is_set_type(ff_type) {
        return unsup(format!("{prefix}: {ff_type} INIT=1: a clearing flip-flop starts at 0"));
    }
    Ok(())
}

pub fn resolve_shared_ff_control(ffs: &[&Value], prefix: &str, pin_key: &str, net_key: &str, default_pin: i64, mux_name: &str) -> R<i64> {
    if ffs.is_empty() {
        return Ok(default_pin);
    }
    let mut pins = BTreeSet::new();
    let mut nets = BTreeSet::new();
    for ff in ffs {
        let p = get_int(ff, pin_key, -1)?;
        if p >= 0 {
            pins.insert(p);
        }
        if let Some(n) = ff.get(net_key).filter(|v| v.truthy()) {
            nets.insert(n.str().ok_or("TypeError: net")?.to_string());
        }
    }
    let (pins, nets): (Vec<i64>, Vec<String>) = (pins.into_iter().collect(), nets.into_iter().collect());
    if pins.len() > 1 {
        return unsup(format!("{prefix}: conflicting shared {mux_name} selections {} across slices", repr_ints(&pins)));
    }
    if nets.len() > 1 {
        return unsup(format!("{prefix}: conflicting shared {mux_name} nets {} across slices", repr_strs(&nets)));
    }
    if nets == ["$PACKER_VCC"] && mux_name == "MUX_CE" {
        return Ok(16);
    }
    if nets == ["$PACKER_GND"] && mux_name == "MUX_SR" {
        return Ok(1);
    }
    Ok(pins.first().copied().unwrap_or(default_pin))
}

pub fn collect_clock_sources(placement: &Value) -> R<ClockSources> {
    let mut sources: ClockSources = Od::new();
    let Some(clocks) = placement.get("clocks") else { return Ok(sources) };
    for clock in clocks.arr().ok_or("TypeError: clocks")? {
        let token = get_str(clock, "token")?;
        if token.is_empty() {
            continue;
        }
        let domain = get_int(clock, "domain", 0)?;
        if clock_source_mux_bits(token, domain).is_none() {
            return unsup(format!("clock source {} on domain {domain} is not known", py_repr(token)));
        }
        if let Some(current) = sources.map.get(&domain) {
            let same_net = get_str(current, "net")? == get_str(clock, "net")?;
            let same_token = get_str(current, "token")? == token;
            if !(same_net && same_token) {
                return unsup(format!("multiple dedicated clock sources target Clock_{domain}: {} and {token}", get_str(current, "token")?));
            }
            continue;
        }
        sources.entry(domain, || clock.clone());
    }
    Ok(sources)
}

pub fn resolve_shared_clock_domain(clk_items: &[Value], prefix: &str) -> R<i64> {
    if clk_items.is_empty() {
        return Ok(0);
    }
    let mut domains = BTreeSet::new();
    let mut nets = BTreeSet::new();
    for item in clk_items {
        domains.insert(get_int(item, "clk_domain", 0)?);
        if let Some(n) = item.get("clk_net").filter(|v| v.truthy()) {
            nets.insert(n.str().ok_or("TypeError: clk_net")?.to_string());
        }
    }
    let (domains, nets): (Vec<i64>, Vec<String>) = (domains.into_iter().collect(), nets.into_iter().collect());
    if domains.len() > 1 {
        return unsup(format!("{prefix}: conflicting shared clock domains {} across slices", repr_ints(&domains)));
    }
    if nets.len() > 1 {
        return unsup(format!("{prefix}: conflicting shared CLK nets {} across slices", repr_strs(&nets)));
    }
    let domain = domains.first().copied().unwrap_or(0);
    if domain != 0 && domain != 1 {
        return unsup(format!("{prefix}: unsupported clock domain {domain}"));
    }
    Ok(domain)
}

/// Python land_on_lut_inputs: rewrites each LUT's `pins` in place and returns placement['control_lands'].
pub fn land_on_lut_inputs(placement: &mut Value, routed: &[[i64; 4]]) -> R<Lands> {
    let mut lands: Lands = HashMap::new();
    let mut control: Lands = HashMap::new();
    for &[sx, sy, pin, k] in routed {
        if pin < 100 {
            lands.insert((sx, sy, pin), pin - pin.rem_euclid(6) + k);
        } else {
            control.insert((sx, sy, pin - 100), k);
        }
    }
    let Some(Value::Arr(luts)) = placement.get_mut("luts") else { return Err(key_err("luts")) };
    for cell in luts.iter_mut() {
        let (sx, sy) = (req_int(cell, "sx")?, req_int(cell, "sy")?);
        let pins = list_int(cell, "pins")?;
        let new: Vec<Value> = pins.iter().map(|&p| Value::Int(if p >= 0 { lands.get(&(sx, sy, p)).copied().unwrap_or(p) } else { p } as i128)).collect();
        cell.set("pins", Value::Arr(new));
    }
    Ok(control)
}

// ---- R7b: emit_sdc() body, main ----
type Dict<'a> = Od<i64, &'a Value>;

struct Rbb<'a> {
    luts: Dict<'a>,
    ffs: Dict<'a>,
    offs: Dict<'a>,
    distram: Option<&'a Value>,
}
impl<'a> Rbb<'a> {
    fn new() -> Self {
        Rbb { luts: Od::new(), ffs: Od::new(), offs: Od::new(), distram: None }
    }
}

fn dict_set<'a>(d: &mut Dict<'a>, k: i64, v: &'a Value) {
    *d.entry(k, || v) = v;
}
fn dget<'a>(d: &Dict<'a>, k: i64) -> Option<&'a Value> {
    d.map.get(&k).copied()
}
fn letter(sl: i64) -> R<&'static str> {
    // Python's SLICE_LETTER[sl] (negative indexes wrap; the slices are 0..3 in practice)
    let i = if sl < 0 { sl + 4 } else { sl };
    if (0..4).contains(&i) {
        Ok(SLICE_LETTER[i as usize])
    } else {
        Err(E::Other("IndexError: list index out of range".into()))
    }
}
/// `ff.get(key) not in (None, '', *others)`
fn net_not_in(ff: &Value, key: &str, others: &[&str]) -> bool {
    match ff.get(key) {
        None | Some(Value::Null) => false,
        Some(Value::Str(s)) => !s.is_empty() && !others.contains(&s.as_str()),
        Some(_) => true,
    }
}
fn net_set(ffs: &[&Value], key: &str) -> R<BTreeSet<String>> {
    let mut s = BTreeSet::new();
    for ff in ffs {
        if let Some(n) = ff.get(key).filter(|v| v.truthy()) {
            s.insert(n.str().ok_or("TypeError: net")?.to_string());
        }
    }
    Ok(s)
}
fn arr_of<'a>(p: &'a Value, k: &str) -> R<&'a [Value]> {
    match p.get(k) {
        Some(Value::Arr(a)) => Ok(a),
        Some(_) => Err(E::Other(format!("TypeError: '{k}' is not a list"))),
        None => Ok(&[]),
    }
}

pub fn emit_sdc(placement: &Value, lands: &Lands, f: &mut String) -> R<()> {
    let clock_sources = collect_clock_sources(placement)?;
    let mut used: std::collections::BTreeMap<(i64, i64), Rbb> = Default::default();
    fn ensure(used: &mut std::collections::BTreeMap<(i64, i64), Rbb>, v: &Value) -> R<(i64, i64)> {
        let key = site_to_rbb(req_int(v, "sx")?, req_int(v, "sy")?, get_str_or(v, "site_type", "L0")?)?;
        used.entry(key).or_insert_with(Rbb::new);
        Ok(key)
    }
    for lut in req(placement, "luts")?.arr().ok_or("TypeError: luts")? {
        let name = get_str(lut, "name")?;
        if name == "$PACKER_VCC_DRV" || name == "$PACKER_GND_DRV" {
            continue;
        }
        let key = ensure(&mut used, lut)?;
        dict_set(&mut used.get_mut(&key).unwrap().luts, req_int(lut, "slice")?, lut);
    }
    for ff in arr_of(placement, "ffs")? {
        let key = ensure(&mut used, ff)?;
        let r = used.get_mut(&key).unwrap();
        let oxq = ff.get("slot").and_then(|v| v.str()) == Some("OXQ");
        dict_set(if oxq { &mut r.offs } else { &mut r.ffs }, req_int(ff, "slice")?, ff);
    }
    for ram in arr_of(placement, "rams")? {
        let key = ensure(&mut used, ram)?;
        used.get_mut(&key).unwrap().distram = Some(ram);
    }
    let mut carries: HashMap<(i64, i64), Dict> = HashMap::new();
    for c in arr_of(placement, "carries")? {
        let key = site_to_rbb(req_int(c, "sx")?, req_int(c, "sy")?, "L0")?;
        used.entry(key).or_insert_with(Rbb::new);
        dict_set(carries.entry(key).or_insert_with(Od::new), req_int(c, "slice")?, c);
    }
    let mut muxfs: HashMap<(i64, i64), Dict> = HashMap::new();
    for m in arr_of(placement, "muxfs")? {
        let key = site_to_rbb(req_int(m, "sx")?, req_int(m, "sy")?, "L0")?;
        used.entry(key).or_insert_with(Rbb::new);
        dict_set(muxfs.entry(key).or_insert_with(Od::new), req_int(m, "slice")?, m);
    }
    let mut slice_muxes: HashMap<(i64, i64), Dict> = HashMap::new();
    for entry in arr_of(placement, "slice_muxes")? {
        let key = site_to_rbb(req_int(entry, "sx")?, req_int(entry, "sy")?, get_str_or(entry, "site_type", "L0")?)?;
        dict_set(slice_muxes.entry(key).or_insert_with(Od::new), req_int(entry, "slice")?, entry);
    }
    let mut mux_bits = [[0i64, 1, 1, 0]; 10];
    mux_bits[8] = CLOCK_MUX_DEFAULT_8;
    mux_bits[9] = CLOCK_MUX_DEFAULT_9;
    for d in &clock_sources.order {
        let clock = &clock_sources.map[d];
        let token = get_str(clock, "token")?;
        let domain = get_int(clock, "domain", 0)?;
        let (mux_idx, bits) = clock_source_mux_bits(token, domain).ok_or_else(|| E::Other(format!("KeyError: ({}, {domain})", py_repr(token))))?;
        mux_bits[mux_idx as usize] = bits;
        if token == "E0" {
            for mux in 0..8 {
                mux_bits[mux][0] = 1;
            }
            for (x, y, bl, wl) in E0_CLOCK_BITS {
                nvm(f, word_bit(x, y, bl, wl), 1);
            }
        }
    }
    for bc in arr_of(placement, "bram_clocks")? {
        let idx = req_int(bc, "mux")?;
        let token = get_str(bc, "token")?;
        let code = clock_input_code(token).ok_or_else(|| E::Other(format!("KeyError: {}", py_repr(token))))?;
        let slot = mux_bits.get_mut(if idx < 0 { (idx + 10) as usize } else { idx as usize }).ok_or("IndexError: list assignment index out of range")?;
        *slot = code;
    }
    for (mux_idx, bits) in mux_bits.iter().enumerate() {
        for (sel_bit, b) in bits.iter().enumerate() {
            writeln!(f, "set_case_analysis {b} TILE_00/CLK_{mux_idx}_{sel_bit}_SEL").unwrap();
        }
    }
    let clk9_inv = clock_sources.map.get(&1).map_or(false, |c| get_truthy(c, "inverted")) as i64;
    writeln!(f, "set_case_analysis {clk9_inv} TILE_00/CLK_9_INV").unwrap();
    let no_dict: Dict = Od::new();

    for (&(rbb_x, rbb_y), rbb) in &used {
        let prefix = format!("TILE_00/RBB_{rbb_x}_{rbb_y}");
        let prefix = prefix.as_str();
        let distram = rbb.distram;
        if let Some(ram) = distram {
            emit_distram_rbb(f, prefix, rbb_x, rbb_y, ram, lands, &clock_sources)?;
        } else {
            let (lut_slices, ff_slices, off_slices) = (&rbb.luts, &rbb.ffs, &rbb.offs);
            let site_ffs: Vec<&Value> = ff_slices.order.iter().map(|k| ff_slices.map[k]).chain(off_slices.order.iter().map(|k| off_slices.map[k])).collect();
            let is_memory_clb = [6, 8, 22, 24].contains(&rbb_y);
            for ff in &site_ffs {
                validate_ff(ff, prefix)?;
            }
            let sr_xor = 1;
            let my_carries = carries.get(&(rbb_x, rbb_y)).unwrap_or(&no_dict);
            let my_muxfs = muxfs.get(&(rbb_x, rbb_y)).unwrap_or(&no_dict);
            for sl in 0..4i64 {
                let lt = letter(sl)?;
                let lut = dget(lut_slices, sl);
                let (mut mux5_pin, mut mux6_pin);
                if let Some(lut) = lut {
                    let pins = list_int(lut, "pins")?;
                    let _init = req(lut, "init")?;
                    let (_perm, m5, m6) = assign_pins(sl, &pins)?;
                    mux5_pin = m5;
                    mux6_pin = m6;
                    if lut.has("init_lower") {
                        if mux6_pin >= 0 {
                            return unsup(format!("{prefix}: slice {lt}'s two LUTs take six inputs"));
                        }
                        writeln!(f, "set_case_analysis 0 {prefix}/{lt}6_TIE").unwrap();
                    }
                } else {
                    mux5_pin = -1;
                    mux6_pin = -1;
                }
                if mux5_pin >= 0 {
                    let l = lut.unwrap();
                    mux5_pin = shl(land(lands, req_int(l, "sx")?, req_int(l, "sy")?, mux5_pin)?)?;
                }
                if mux6_pin >= 0 {
                    let l = lut.unwrap();
                    mux6_pin = shl(land(lands, req_int(l, "sx")?, req_int(l, "sy")?, mux6_pin)?)?;
                }
                emit_mux_sel(f, prefix, &format!("MUX_{lt}5"), if mux5_pin >= 0 { mux5_pin } else { 1 }, 4);
                emit_mux_sel(f, prefix, &format!("MUX_{lt}6"), if mux6_pin >= 0 { mux6_pin } else { 1 }, 4);
                let is_carry_co = lut.map_or(false, |l| get_truthy(l, "carry_co_output"));
                let mut xor_val: i64 = if is_carry_co { 0 } else { 1 };
                let mut ff = dget(ff_slices, sl);
                let mut ff_d_pin = match ff {
                    Some(ff) => get_int(ff, "d_pin", -1)?,
                    None => -1,
                };
                let off = dget(off_slices, sl);
                if let Some(off) = off {
                    if get_int(off, "oaq_sel", 0)? == 1 && off.has("oaq_sel") {
                        let off_d = match off.get("d_pin") {
                            Some(v) => Some(to_int(v)?),
                            None => None,
                        };
                        if ff_d_pin >= 0 && off_d != Some(ff_d_pin) {
                            return unsup(format!("{prefix}: slice {lt}'s two flip-flops need XI"));
                        }
                        ff = Some(off);
                        ff_d_pin = get_int(off, "d_pin", -1)?;
                    }
                }
                let mut mux_i_pin = 16;
                let carry = dget(my_carries, sl);
                let muxf = dget(my_muxfs, sl);
                if let Some(muxf) = muxf {
                    if ff_d_pin >= 0 || carry.is_some() {
                        return unsup(format!("{prefix}: slice {lt} needs XI for a wide mux and more"));
                    }
                    mux_i_pin = shl(land(lands, req_int(muxf, "sx")?, req_int(muxf, "sy")?, req_int(muxf, "sel_pin")?)?)?;
                    xor_val = get_int(muxf, "sel_inverted", 0)?;
                } else if let Some(carry) = carry {
                    if ff_d_pin >= 0 {
                        return unsup(format!("{prefix}: slice {lt} needs XI for a carry and a flip-flop"));
                    }
                    let di = req_int(carry, "di")?;
                    if di >= 0 {
                        xor_val = 1 - di;
                    } else {
                        mux_i_pin = shl(land(lands, req_int(carry, "sx")?, req_int(carry, "sy")?, req_int(carry, "di_pin")?)?)?;
                        xor_val = get_int(carry, "di_inverted", 0)?;
                    }
                } else if ff_d_pin >= 0 {
                    let ff = ff.unwrap();
                    mux_i_pin = shl(land(lands, req_int(ff, "sx")?, req_int(ff, "sy")?, ff_d_pin)?)?;
                    xor_val = get_int(ff, "d_inverted", 0)?;
                }
                emit_mux_sel_with_xor(f, prefix, &format!("MUX_{lt}I"), mux_i_pin, xor_val, 5);
            }
            let ce_pin = resolve_shared_ff_control(&site_ffs, prefix, "ce_pin", "ce_net", 8, "MUX_CE")?;
            let sr_pin = resolve_shared_ff_control(&site_ffs, prefix, "sr_pin", "sr_net", 1, "MUX_SR")?;
            let ce_nets = net_set(&site_ffs, "ce_net")?;
            let vcc: BTreeSet<String> = ["$PACKER_VCC".to_string()].into();
            let ce_xor = if ce_nets == vcc { 1 } else { 0 };
            let site = match site_ffs.first() {
                Some(ff) => Some((req_int(ff, "sx")?, req_int(ff, "sy")?)),
                None => None,
            };
            let ce_rest: Vec<String> = ce_nets.iter().filter(|n| *n != "$PACKER_VCC").cloned().collect();
            let ce_way = if !ce_rest.is_empty() { site.and_then(|(x, y)| lands.get(&(x, y, ce_pin)).copied()) } else { None };
            let sr_nets = net_set(&site_ffs, "sr_net")?;
            let sr_rest: Vec<String> = sr_nets.iter().filter(|n| *n != "$PACKER_GND").cloned().collect();
            let sr_way = if !sr_rest.is_empty() { site.and_then(|(x, y)| lands.get(&(x, y, sr_pin)).copied()) } else { None };
            let ce_flip = site_ffs.iter().filter(|ff| net_not_in(ff, "ce_net", &["$PACKER_VCC"])).any(|ff| get_truthy(ff, "ce_inverted")) as i64;
            if !ce_rest.is_empty() && ce_way.is_none() {
                return unsup(format!("{prefix}: the enable {} is not routed to the site", repr_strs(&ce_nets.iter().cloned().collect::<Vec<_>>())));
            }
            if !sr_rest.is_empty() && sr_way.is_none() {
                return unsup(format!("{prefix}: the reset {} is not routed to the site", repr_strs(&sr_nets.iter().cloned().collect::<Vec<_>>())));
            }
            match ce_way {
                Some(w) => emit_mux_sel_with_xor(f, prefix, "MUX_CE", shl(w)?, 1 ^ ce_flip, 5),
                None => emit_mux_sel_with_xor(f, prefix, "MUX_CE", 16, ce_xor, 5),
            }
            writeln!(f, "set_case_analysis {} {prefix}/MUX_CE/CIN", if ce_way.is_none() { 0 } else { 1 }).unwrap();
            let mut inverted = site_ffs.iter().any(|ff| get_truthy(ff, "is_r_inverted"));
            inverted ^= site_ffs.iter().filter(|ff| net_not_in(ff, "sr_net", &["$PACKER_GND"])).any(|ff| get_truthy(ff, "sr_inverted"));
            match sr_way {
                Some(w) => emit_mux_sel_with_xor(f, prefix, "MUX_SR", shl(w)?, inverted as i64, 5),
                None => emit_mux_sel_with_xor(f, prefix, "MUX_SR", sr_pin, sr_xor, 5),
            }
            for (first, slices) in [("", ff_slices), ("O", off_slices)] {
                let mut asynchronous = 0;
                for sl in &slices.order {
                    let ff = slices.map[sl];
                    let kind = match ff.get("ff_type").filter(|v| v.truthy()) {
                        Some(v) => v.str().ok_or("TypeError: ff_type")?,
                        None => "FDRE",
                    };
                    let pol = (if kind == "FDSE" || kind == "FDPE" { 0 } else { 1 }) ^ get_int(ff, "d_parity", 0)?;
                    writeln!(f, "set_case_analysis {pol} {prefix}/{first}{}Qpol", letter(*sl)?).unwrap();
                    if net_not_in(ff, "sr_net", &["$PACKER_GND"]) {
                        if kind == "FDCE" || kind == "FDPE" {
                            asynchronous = 1;
                        } else {
                            writeln!(f, "set_case_analysis 1 {prefix}/{first}{}QsyncSRen", letter(*sl)?).unwrap();
                        }
                    }
                }
                writeln!(f, "set_case_analysis {asynchronous} {prefix}/{first}QasyncSRen").unwrap();
            }
            for sl in 0..4i64 {
                let lut = dget(lut_slices, sl);
                let mut new_init: u128 = if let Some(lut) = lut {
                    let pins = list_int(lut, "pins")?;
                    let (perm, _, _) = assign_pins(sl, &pins)?;
                    let init = lut_init(req(lut, "init")?)?;
                    let mut ni = permute_init(init, &perm);
                    if lut.has("init_lower") {
                        let lower = permute_init(lut_init(req(lut, "init_lower")?)?, &perm);
                        ni = (ni & !0xFFFF_FFFFu128) | (lower & 0xFFFF_FFFF);
                    }
                    ni
                } else {
                    0
                };
                if let Some(ff) = dget(ff_slices, sl) {
                    if get_truthy(ff, "is_d_inverted") {
                        if lut.is_none() {
                            return unsup(format!("{prefix}: slice {} FF has IS_D_INVERTED but no colocated LUT to absorb the inversion", letter(sl)?));
                        }
                        new_init ^= u64::MAX as u128;
                    }
                }
                for bit in 0..64 {
                    let bc_idx = (3 - sl) * 64 + bit;
                    writeln!(f, "set_case_analysis {} {prefix}/BC[{bc_idx}]", (new_init >> bit) & 1).unwrap();
                }
            }
            if is_memory_clb {
                for bit in 0..3 {
                    writeln!(f, "set_case_analysis 0 {prefix}/WE_SEL[{bit}]").unwrap();
                }
                for bit in 0..5 {
                    writeln!(f, "set_case_analysis 0 {prefix}/LUT_IPT_SEL[{bit}]").unwrap();
                }
            }
            let mut clk_items: Vec<Value> = Vec::new();
            for ff in &site_ffs {
                clk_items.push(crate::ojson::obj(vec![
                    ("clk_domain", ff.get("clk_domain").cloned().unwrap_or(Value::Int(0))),
                    ("clk_net", ff.get("clk_net").cloned().unwrap_or(Value::Str(String::new()))),
                    ("clk_pin", ff.get("clk_pin").cloned().unwrap_or(Value::Int(-1))),
                    ("clk_token", ff.get("clk_token").cloned().unwrap_or(Value::Str(String::new()))),
                ]));
            }
            let clk_domain = resolve_shared_clock_domain(&clk_items, prefix)?;
            let refs: Vec<&Value> = clk_items.iter().collect();
            let clk_pin = resolve_shared_ff_control(&refs, prefix, "clk_pin", "clk_net", 0, "CLK")?;
            if clk_domain == 0 && clk_pin != 0 && !clk_items.iter().any(|i| get_truthy(i, "clk_token")) {
                warn(&format!("{prefix}: shared CLK currently enters via site pin {clk_pin}, but CLK_SEL is still emitted as Clock_0"));
            }
            if clk_domain == 1 && !clock_sources.map.contains_key(&1) {
                return unsup(format!("{prefix}: Clock_1 selected but no dedicated N1 clock source is constrained"));
            }
            writeln!(f, "set_case_analysis {clk_domain} {prefix}/CLK_SEL").unwrap();
        }
        let sm_entries = slice_muxes.get(&(rbb_x, rbb_y)).unwrap_or(&no_dict);
        for sl in 0..4i64 {
            let entry = dget(sm_entries, sl);
            let lt = letter(sl)?;
            let gi = |k: &str, d: i64| -> R<i64> { entry.map_or(Ok(d), |e| get_int(e, k, d)) };
            let oaq_sel = gi("oaq_sel", 2)?;
            let amx_sel = gi("amx_sel", if sl == 3 { 1 } else { 2 })?;
            let aq1_sel = gi("aq1_sel", if sl == 3 { 16 } else { 32 })?;
            for (name, value, nbits) in [("OAQ_SEL", oaq_sel, 3), ("AMX_SEL", amx_sel, if sl == 3 { 4 } else { 5 }), ("AQ1_SEL", aq1_sel, if sl == 3 { 5 } else { 6 })] {
                for fb in 0..nbits {
                    writeln!(f, "set_case_analysis {} {prefix}/{name}_{lt}[{fb}]", (value >> fb) & 1).unwrap();
                }
            }
        }
        let foot = if distram.is_none() { carries.get(&(rbb_x, rbb_y)).and_then(|c| dget(c, 0)) } else { None };
        let cin_sel = match foot {
            None => 0,
            Some(foot) => match req_int(foot, "ci")? {
                0 => 0,
                1 => 1,
                _ => 3,
            },
        };
        for k in 0..2 {
            writeln!(f, "set_case_analysis {} {prefix}/CIN_SEL[{k}]", (cin_sel >> k) & 1).unwrap();
        }
        if rbb_x.rem_euclid(6) == 1 {
            nvm(f, word_bit(rbb_y + 1, rbb_x + 1, 10, 31), 0);
        }
    }
    for held in arr_of(placement, "held_controls")? {
        for (reg, bit, value) in held_control_bits(held)? {
            emit_direct_nvm_bit(f, reg, bit, value);
        }
    }
    for (block, reg) in [("N", 320), ("S", 321)] {
        let has = match placement.get("brams") {
            None => false,
            Some(Value::Str(s)) => s.contains(block),
            Some(Value::Arr(a)) => a.iter().any(|v| v.str() == Some(block)),
            Some(_) => return Err("TypeError: argument of type is not iterable".into()),
        };
        if has {
            writeln!(f, "set_case_analysis 0 TILE_00/HEADER_{reg}").unwrap();
        }
    }
    for cfg in arr_of(placement, "gpio_config")? {
        let g = req_int(cfg, "gpio")?;
        if !(0..=18).contains(&g) {
            return unsup(format!("gpio_config: invalid GPIO index {g}"));
        }
        let base = 224 + 4 * gpio_config_slot(g);
        let pullup = get_int(cfg, "pullup", -1)?;
        if pullup >= 0 {
            if ![0, 1, 2].contains(&pullup) {
                return unsup(format!("GPIO{g}: unsupported pullup mode {pullup}"));
            }
            writeln!(f, "set_case_analysis {} TILE_00/HEADER_{base}", (pullup == 2) as i64).unwrap();
            writeln!(f, "set_case_analysis {} TILE_00/HEADER_{}", (pullup >= 1) as i64, base + 1).unwrap();
        }
        let open_drain = get_int(cfg, "open_drain", -1)?;
        if open_drain >= 0 {
            writeln!(f, "set_case_analysis {} TILE_00/HEADER_{}", (open_drain != 0) as i64, base + 2).unwrap();
        }
        let drive = get_int(cfg, "drive", -1)?;
        if drive >= 0 {
            writeln!(f, "set_case_analysis {} TILE_00/HEADER_{}", (drive != 0) as i64, base + 3).unwrap();
        }
    }
    for iob in arr_of(placement, "iobs")? {
        let gx = get_int(iob, "gx", -1)?;
        let gy = get_int(iob, "gy", -1)?;
        let direction = iob.get("dir").map_or(Some("inout"), |v| v.str());
        let inputs: &[Value] = match iob.get("inputs") {
            Some(Value::Arr(a)) => a,
            Some(_) => return Err("TypeError: inputs".into()),
            None => &[],
        };
        for k in inputs {
            for (reg, bit, value) in input_bits(gx, gy, to_int(k)?, get_truthy(iob, "bram"), get_truthy(iob, "in_ff"), get_int(iob, "in_ff_domain", 0)?)? {
                emit_direct_nvm_bit(f, reg, bit, value);
            }
        }
        if direction != Some("output") {
            continue;
        }
        if get_truthy(iob, "control") {
            let (muxes, bits) = control_pad(iob)?;
            for (mux, value) in muxes {
                emit_mux_sel(f, &format!("TILE_00/RBB_{gx}_{gy}"), mux, value, 4);
            }
            for (reg, bit, value) in bits {
                emit_direct_nvm_bit(f, reg, bit, value);
            }
            continue;
        }
        if gx != 0 && gx != 31 && gy != 31 {
            continue;
        }
        let net = get_str(iob, "net")?;
        if gx == 0 && gy != 25 && (net == "$PACKER_GND" || net == "$PACKER_VCC") {
            for (reg, bit, value) in derive_edge_iob_output_nvm_bits(iob)? {
                emit_direct_nvm_bit(f, reg, bit, value);
            }
            continue;
        }
        let prefix = format!("TILE_00/RBB_{gx}_{gy}");
        let (o0, o1, shared) = derive_edge_iob_output_muxes(iob)?;
        emit_mux_sel(f, &prefix, "MUX_O0", o0, 4);
        emit_mux_sel(f, &prefix, "MUX_O1", o1, 4);
        emit_mux_sel(f, &prefix, "MUX_SR", shared, 4);
        emit_mux_sel(f, &prefix, "MUX_CE", shared, 4);
        for (reg, bit, value) in derive_edge_iob_output_nvm_bits(iob)? {
            emit_direct_nvm_bit(f, reg, bit, value);
        }
    }
    Ok(())
}

fn get_str_or<'a>(v: &'a Value, k: &str, d: &'a str) -> R<&'a str> {
    match v.get(k) {
        Some(Value::Str(s)) => Ok(s),
        Some(_) => Err("TypeError: expected a string".into()),
        None => Ok(d),
    }
}
fn lut_init(v: &Value) -> R<u128> {
    match v {
        Value::Int(i) if *i >= 0 => Ok(*i as u128),
        Value::Int(_) => Err("negative init".into()),
        _ => Err("TypeError: unsupported operand type(s) for >>".into()),
    }
}

/// tools/emit_sdc.py main(): returns (stdout text, SDC text written (also on failure), result).
/// Err(E::Unsupported) -> "ERROR: msg", exit 2 (after the partial SDC was written).
pub struct Outcome {
    pub sdc: String,
    pub stdout: String,
    pub result: R<()>,
}

pub fn run(placement_path: &std::path::Path, output: &std::path::Path, lut_inputs: &std::path::Path) -> Outcome {
    let mut o = Outcome { sdc: String::new(), stdout: String::new(), result: Ok(()) };
    o.result = run_inner(placement_path, output, lut_inputs, &mut o.sdc, &mut o.stdout);
    o
}

fn read_json(p: &std::path::Path) -> R<Value> {
    let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    crate::ojson::parse(&text).map_err(|e| E::Other(format!("json: {e}")))
}

fn run_inner(placement_path: &std::path::Path, output: &std::path::Path, lut_inputs: &std::path::Path, sdc: &mut String, out: &mut String) -> R<()> {
    let mut placement = read_json(placement_path)?;
    let routed_v = read_json(lut_inputs)?;
    let mut routed: Vec<[i64; 4]> = Vec::new();
    for row in routed_v.arr().ok_or("TypeError: lut_inputs")? {
        let a = row.arr().ok_or("TypeError: lut_inputs row")?;
        if a.len() != 4 {
            return Err(E::Other("ValueError: wrong number of values to unpack".into()));
        }
        routed.push([to_int(&a[0])?, to_int(&a[1])?, to_int(&a[2])?, to_int(&a[3])?]);
    }
    let lands = land_on_lut_inputs(&mut placement, &routed)?;
    if let Some(Value::Arr(iobs)) = placement.get_mut("iobs") {
        for iob in iobs.iter_mut() {
            let (gx, gy) = (iob.get("gx").cloned(), iob.get("gy").cloned());
            let (Some(gx), Some(gy)) = (gx, gy) else { return Err(key_err(if iob.has("gy") { "gx" } else { "gy" })) };
            iob.set("gx", gy);
            iob.set("gy", gx);
        }
    }
    // Python opens the output before emitting: the file exists (partial) on any failure
    let r = emit_sdc(&placement, &lands, sdc);
    std::fs::write(output, sdc.as_bytes()).map_err(|e| format!("{}: {e}", output.display()))?;
    r?;
    writeln!(out, "Wrote SDC to {}", output.display()).unwrap();
    let n_luts = arr_of(&placement, "luts")?.len();
    let n_ffs = arr_of(&placement, "ffs")?.len();
    let n_rams = arr_of(&placement, "rams")?.len();
    let mut rbbs = BTreeSet::new();
    for l in arr_of(&placement, "luts")?.iter().chain(arr_of(&placement, "ffs")?).chain(arr_of(&placement, "rams")?) {
        rbbs.insert(site_to_rbb(req_int(l, "sx")?, req_int(l, "sy")?, get_str_or(l, "site_type", "L0")?)?);
    }
    writeln!(out, "  {n_luts} LUTs, {n_ffs} FFs, {n_rams} RAMs across {} RBBs", rbbs.len()).unwrap();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value as J};

    fn res<T>(r: R<T>, f: impl FnOnce(T) -> J) -> J {
        match r {
            Ok(v) => json!({ "ok": f(v) }),
            Err(E::Unsupported(m)) => json!({ "unsupported": m }),
            Err(E::Other(_)) => json!({ "other": null }),
        }
    }
    fn bits(b: Vec<Bit>) -> J {
        J::Array(b.into_iter().map(|(a, b, c)| json!([a, b, c])).collect())
    }
    /// Python perm slots: an int, or a tuple when two logical inputs share a pin
    fn perm_json(p: &[Vec<i64>]) -> J {
        J::Array(p.iter().map(|s| if s.len() == 1 { json!(s[0]) } else { json!(s) }).collect())
    }
    fn hex(v: u128) -> String {
        format!("{v:#x}")
    }
    fn text(r: R<()>, f: String) -> J {
        res(r, |_| json!([f.len(), format!("{:032x}", md5(f.as_bytes()))]))
    }
    /// normalise the Python side: errors other than UnsupportedBackendFeature carry the exception type name
    fn norm(v: &mut J) {
        match v {
            J::Object(o) => {
                if o.contains_key("other") {
                    o.insert("other".into(), J::Null);
                }
                for x in o.values_mut() {
                    norm(x);
                }
            }
            J::Array(a) => a.iter_mut().for_each(norm),
            _ => {}
        }
    }

    // minimal MD5 (the reference stores md5 of the SDC text; no crate for that)
    fn md5(data: &[u8]) -> u128 {
        let s: [u32; 64] = [7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21];
        let k: Vec<u32> = (0..64).map(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32).collect();
        let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
        let mut m = data.to_vec();
        m.push(0x80);
        while m.len() % 64 != 56 {
            m.push(0);
        }
        m.extend_from_slice(&((data.len() as u64) * 8).to_le_bytes());
        for chunk in m.chunks(64) {
            let w: Vec<u32> = chunk.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
            let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
            for i in 0..64 {
                let (mut f, g) = match i / 16 {
                    0 => ((b & c) | (!b & d), i),
                    1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                    2 => (b ^ c ^ d, (3 * i + 5) % 16),
                    _ => (c ^ (b | !d), (7 * i) % 16),
                };
                f = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(w[g]);
                a = d;
                d = c;
                c = b;
                b = b.wrapping_add(f.rotate_left(s[i]));
            }
            a0 = a0.wrapping_add(a);
            b0 = b0.wrapping_add(b);
            c0 = c0.wrapping_add(c);
            d0 = d0.wrapping_add(d);
        }
        let mut out = [0u8; 16];
        out[0..4].copy_from_slice(&a0.to_le_bytes());
        out[4..8].copy_from_slice(&b0.to_le_bytes());
        out[8..12].copy_from_slice(&c0.to_le_bytes());
        out[12..16].copy_from_slice(&d0.to_le_bytes());
        u128::from_be_bytes(out)
    }

    #[test]
    fn md5_known() {
        assert_eq!(format!("{:032x}", md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(format!("{:032x}", md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
    }

    fn dump_design(dir: &std::path::Path) -> J {
        let mut p = crate::ojson::parse(&std::fs::read_to_string(dir.join("placement.json")).unwrap()).unwrap();
        let routed: Vec<[i64; 4]> = serde_json::from_slice(&std::fs::read(dir.join("lut_inputs.json")).unwrap()).unwrap();
        let lands = land_on_lut_inputs(&mut p, &routed).unwrap();
        if let Some(Value::Arr(iobs)) = p.get_mut("iobs") {
            for iob in iobs {
                let (gx, gy) = (iob.get("gx").unwrap().clone(), iob.get("gy").unwrap().clone());
                iob.set("gx", gy);
                iob.set("gy", gx);
            }
        }
        let list = |k: &str| -> Vec<Value> { p.get(k).and_then(|v| v.arr()).cloned().unwrap_or_default() };
        let luts = list("luts");
        let mut r = serde_json::Map::new();
        r.insert("luts_pins".into(), J::Array(luts.iter().map(|l| J::Array(list_int(l, "pins").unwrap().into_iter().map(|x| json!(x)).collect())).collect()));
        let mut cl: Vec<Vec<i64>> = lands.iter().map(|(k, v)| vec![k.0, k.1, k.2, *v]).collect();
        cl.sort();
        r.insert("control_lands".into(), json!(cl));
        r.insert(
            "assign".into(),
            J::Array(
                luts.iter()
                    .map(|l| {
                        let sl = req_int(l, "slice").unwrap();
                        let pins = list_int(l, "pins").unwrap();
                        match assign_pins(sl, &pins) {
                            Ok((perm, m5, m6)) => {
                                let init = match l.get("init") {
                                    Some(Value::Int(i)) => *i as u128,
                                    _ => panic!(),
                                };
                                let mut inits = vec![hex(permute_init(init, &perm))];
                                if let Some(Value::Int(i)) = l.get("init_lower") {
                                    inits.push(hex(permute_init(*i as u128, &perm)));
                                }
                                json!({ "ok": [perm_json(&perm), m5, m6], "init": inits })
                            }
                            Err(e) => res::<()>(Err(e), |_| J::Null),
                        }
                    })
                    .collect(),
            ),
        );
        let cs = collect_clock_sources(&p);
        let srcs = match &cs {
            Ok(s) => s,
            Err(_) => &Od::new(),
        };
        let cs_json = match &cs {
            Ok(s) => json!({ "ok": s.order.iter().map(|k| (k.to_string(), s.map[k].get("token").unwrap().str().unwrap().to_string())).collect::<std::collections::BTreeMap<_, _>>() }),
            Err(E::Unsupported(m)) => json!({ "unsupported": m }),
            Err(_) => json!({ "other": null }),
        };
        r.insert("clock_sources".into(), cs_json);
        let mut rams = Vec::new();
        for ram in list("rams") {
            let (rx, ry) = site_to_rbb(req_int(&ram, "sx").unwrap(), req_int(&ram, "sy").unwrap(), get_str(&ram, "site_type").map(|s| if s.is_empty() { "L0" } else { s }).unwrap()).unwrap();
            let mut f = String::new();
            let rr = emit_distram_rbb(&mut f, &format!("TILE_00/RBB_{rx}_{ry}"), rx, ry, &ram, &lands, srcs);
            rams.push(text(rr, f));
        }
        r.insert("rams".into(), J::Array(rams));
        let mut iobs = Vec::new();
        for iob in list("iobs") {
            let (gx, gy) = (req_int(&iob, "gx").unwrap(), req_int(&iob, "gy").unwrap());
            let inputs: Vec<J> = iob
                .get("inputs")
                .and_then(|v| v.arr())
                .map(|a| a.iter().map(|k| res(input_bits(gx, gy, to_int(k).unwrap(), get_truthy(&iob, "bram"), get_truthy(&iob, "in_ff"), get_int(&iob, "in_ff_domain", 0).unwrap()), bits)).collect())
                .unwrap_or_default();
            let cp = if get_truthy(&iob, "control") {
                res(control_pad(&iob), |(m, b)| json!([m.into_iter().map(|(k, v)| (k.to_string(), v)).collect::<std::collections::BTreeMap<_, _>>(), bits(b)]))
            } else {
                J::Null
            };
            iobs.push(json!({ "inputs": inputs, "control_pad": cp,
                "muxes": res(derive_edge_iob_output_muxes(&iob), |(a, b, c)| json!([a, b, c])),
                "nvm": res(derive_edge_iob_output_nvm_bits(&iob), bits) }));
        }
        r.insert("iobs".into(), J::Array(iobs));
        r.insert("held".into(), J::Array(list("held_controls").iter().map(|h| res(held_control_bits(h), bits)).collect()));
        let ffs = list("ffs");
        r.insert("ffs".into(), J::Array(ffs.iter().map(|ff| res(validate_ff(ff, "P"), |_| J::Null)).collect()));
        let mut sites: std::collections::BTreeMap<(i64, i64), Vec<&Value>> = Default::default();
        for ff in &ffs {
            sites.entry((req_int(ff, "sx").unwrap(), req_int(ff, "sy").unwrap())).or_default().push(ff);
        }
        let mut shared = Vec::new();
        for (_, fs) in sites {
            let items: Vec<Value> = fs
                .iter()
                .map(|ff| {
                    crate::ojson::obj(vec![
                        ("clk_domain", ff.get("clk_domain").cloned().unwrap_or(Value::Int(0))),
                        ("clk_net", ff.get("clk_net").cloned().unwrap_or(Value::Str(String::new()))),
                        ("clk_pin", ff.get("clk_pin").cloned().unwrap_or(Value::Int(-1))),
                        ("clk_token", ff.get("clk_token").cloned().unwrap_or(Value::Str(String::new()))),
                    ])
                })
                .collect();
            let iv: Vec<&Value> = items.iter().collect();
            shared.push(json!([
                res(resolve_shared_ff_control(&fs, "P", "ce_pin", "ce_net", 8, "MUX_CE"), |v| json!(v)),
                res(resolve_shared_ff_control(&fs, "P", "sr_pin", "sr_net", 1, "MUX_SR"), |v| json!(v)),
                res(resolve_shared_clock_domain(&items, "P"), |v| json!(v)),
                res(resolve_shared_ff_control(&iv, "P", "clk_pin", "clk_net", 0, "CLK"), |v| json!(v))
            ]));
        }
        r.insert("shared".into(), J::Array(shared));
        J::Object(r)
    }

    #[test]
    fn matches_python_reference() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        if !database::graph_path().is_file() {
            eprintln!("skipped: no chip database (template.bin)");
            return;
        }
        let mut want: J = serde_json::from_slice(&std::fs::read(root.join("golden_extra/emit_sdc_ref.json")).unwrap()).unwrap();
        norm(&mut want);
        let mut n = 0;
        for (name, w) in want.as_object().unwrap() {
            if name == "synthetic" {
                continue;
            }
            let got = dump_design(&root.join("golden").join(name));
            for (k, wv) in w.as_object().unwrap() {
                assert_eq!(&got[k], wv, "{name}: {k}");
            }
            n += 1;
        }
        assert_eq!(n, 13);
    }

    fn ctx(v: &Value) -> J {
        let _ = v;
        J::Null
    }

    #[test]
    fn synthetic_grids() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        if !database::graph_path().is_file() {
            return;
        }
        let mut want: J = serde_json::from_slice(&std::fs::read(root.join("golden_extra/emit_sdc_ref.json")).unwrap()).unwrap();
        norm(&mut want);
        let syn = &want["synthetic"];
        // input_bits
        for row in syn["input_bits"].as_array().unwrap() {
            let a: Vec<i64> = row[0].as_array().unwrap().iter().map(|v| v.as_i64().or_else(|| v.as_bool().map(|b| b as i64)).unwrap()).collect();
            assert_eq!(res(input_bits(a[0], a[1], a[2], a[3] != 0, a[4] != 0, a[5]), bits), row[1], "input_bits{:?}", row[0]);
        }
        for row in syn["site_to_rbb"].as_array().unwrap() {
            let a = row[0].as_array().unwrap();
            let r = site_to_rbb(a[0].as_i64().unwrap(), a[1].as_i64().unwrap(), a[2].as_str().unwrap());
            assert_eq!(res(r, |(x, y)| json!([x, y])), row[1], "site_to_rbb{:?}", row[0]);
        }
        for row in syn["permute"].as_array().unwrap() {
            let init = u128::from_str_radix(&row[0].as_str().unwrap()[2..], 16).unwrap();
            let perm: Vec<Vec<i64>> = row[1].as_array().unwrap().iter().map(|s| if s.is_array() { s.as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect() } else { vec![s.as_i64().unwrap()] }).collect();
            assert_eq!(hex(permute_init(init, &perm)), row[2].as_str().unwrap());
        }
        let mut errs = 0;
        for row in syn["assign"].as_array().unwrap() {
            let pins: Vec<i64> = row[1].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
            let got = res(assign_pins(row[0].as_i64().unwrap(), &pins), |(p, a, b)| json!([perm_json(&p), a, b]));
            errs += got.get("unsupported").is_some() as i32;
            assert_eq!(got, row[2], "assign_pins{:?}", row[1]);
        }
        assert!(errs > 50, "{errs}");
        let mut s = String::new();
        emit_mux_sel_with_xor(&mut s, "P/R", "MUX_A5", 5, 0, 4);
        assert_eq!(s, syn["mux"][0].as_str().unwrap());
        let mut s = String::new();
        emit_mux_sel_with_xor(&mut s, "P/R", "MUX_AI", 16, 1, 5);
        assert_eq!(s, syn["mux"][1].as_str().unwrap());
        let mut s = String::new();
        emit_mux_sel_with_xor(&mut s, "P/R", "MUX_CE", 0b10110, 0, 5);
        emit_mux_sel_with_xor(&mut s, "P/R", "MUX_SR", 1, 1, 5);
        assert_eq!(s, format!("{}{}", syn["mux"][2].as_str().unwrap(), syn["mux"][3].as_str().unwrap()));
        let mut s = String::new();
        emit_direct_nvm_bit(&mut s, 14, 3, 1);
        emit_direct_nvm_bit(&mut s, 15, 3, 0);
        emit_direct_nvm_bit(&mut s, 320, 31, 1);
        assert_eq!(s, syn["nvm"].as_str().unwrap());
        // failure messages
        let o = |t: &str, d: i64, n: &str| crate::ojson::obj(vec![("token", crate::ojson::string(t)), ("domain", crate::ojson::int(d)), ("net", crate::ojson::string(n))]);
        let cases: Vec<Vec<Value>> = vec![
            vec![o("W0", 0, "a"), o("W0", 0, "a")],
            vec![o("W0", 0, "a"), o("W1", 0, "a")],
            vec![o("Q9", 0, "")],
            vec![o("N1", 0, "")],
            vec![o("", 0, "")],
            vec![],
        ];
        for (i, c) in cases.into_iter().enumerate() {
            let p = crate::ojson::obj(vec![("clocks", Value::Arr(c))]);
            let got = match collect_clock_sources(&p) {
                Ok(s) => json!({ "ok": s.order.iter().map(|k| (k.to_string(), s.map[k].get("token").unwrap().str().unwrap().to_string())).collect::<std::collections::BTreeMap<_, _>>() }),
                Err(E::Unsupported(m)) => json!({ "unsupported": m }),
                Err(_) => json!({ "other": null }),
            };
            let w = &syn["clock_fail"][i];
            if w.get("ok").is_some() {
                // Python returned the clock dicts; compare the key sets only
                assert_eq!(got["ok"].as_object().unwrap().keys().collect::<Vec<_>>(), w["ok"].as_object().unwrap().keys().collect::<Vec<_>>(), "clock case {i}");
            } else {
                assert_eq!(&got, w, "clock case {i}");
            }
        }
        let jo = |pairs: Vec<(&str, Value)>| crate::ojson::obj(pairs);
        let (a1, a2) = (jo(vec![("ce_pin", crate::ojson::int(1))]), jo(vec![("ce_pin", crate::ojson::int(2))]));
        let (n1, n2) = (jo(vec![("ce_net", crate::ojson::string("a"))]), jo(vec![("ce_net", crate::ojson::string("b"))]));
        let vcc = jo(vec![("ce_net", crate::ojson::string("$PACKER_VCC"))]);
        let gnd = jo(vec![("sr_net", crate::ojson::string("$PACKER_GND"))]);
        let sh = [
            res(resolve_shared_ff_control(&[&a1, &a2], "P", "ce_pin", "ce_net", 8, "MUX_CE"), |v| json!(v)),
            res(resolve_shared_ff_control(&[&n1, &n2], "P", "ce_pin", "ce_net", 8, "MUX_CE"), |v| json!(v)),
            res(resolve_shared_ff_control(&[&vcc], "P", "ce_pin", "ce_net", 8, "MUX_CE"), |v| json!(v)),
            res(resolve_shared_ff_control(&[&gnd], "P", "sr_pin", "sr_net", 1, "MUX_SR"), |v| json!(v)),
            res(resolve_shared_ff_control(&[&gnd], "P", "sr_pin", "sr_net", 1, "MUX_CE"), |v| json!(v)),
            res(resolve_shared_clock_domain(&[jo(vec![("clk_domain", crate::ojson::int(0))]), jo(vec![("clk_domain", crate::ojson::int(1))])], "P"), |v| json!(v)),
            res(resolve_shared_clock_domain(&[jo(vec![("clk_domain", crate::ojson::int(2))])], "P"), |v| json!(v)),
            res(resolve_shared_clock_domain(&[jo(vec![("clk_net", crate::ojson::string("a"))]), jo(vec![("clk_net", crate::ojson::string("b"))])], "P"), |v| json!(v)),
        ];
        for (i, g) in sh.iter().enumerate() {
            assert_eq!(g, &syn["shared_fail"][i], "shared case {i}");
        }
        let ffs = [
            jo(vec![("ff_type", crate::ojson::string("FDRE"))]),
            jo(vec![]),
            jo(vec![("ff_type", crate::ojson::string("FDXX"))]),
            jo(vec![("is_c_inverted", crate::ojson::int(1))]),
            jo(vec![("ff_type", crate::ojson::string("FDCE")), ("init", crate::ojson::int(1))]),
            jo(vec![("ff_type", crate::ojson::string("FDSE")), ("init", crate::ojson::int(1))]),
            jo(vec![("ff_type", crate::ojson::string("FDPE")), ("init", crate::ojson::string("1"))]),
        ];
        for (i, ff) in ffs.iter().enumerate() {
            assert_eq!(res(validate_ff(ff, "P"), |_| J::Null), json!({ "ok": null }).as_object().map(|_| syn["validate_ff"][i].clone()).unwrap().as_object().map(|o| if o.contains_key("ok") { json!({"ok": null}) } else { syn["validate_ff"][i].clone() }).unwrap(), "validate_ff {i}");
        }
        let _ = ctx;
    }
}
