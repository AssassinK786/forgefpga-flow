// SPDX-License-Identifier: GPL-3.0-or-later
//! bitgen/sm_routing.py (tables in sm_tables.rs, generated from the Python by rust/tools/gen_sm_tables.py)

use super::sm_tables::{ENABLE_BITS, SM_BL_WL, SOURCE_BITS};

pub fn sm_bl_wl(level: i64, dir: char, branch: i64, node: i64) -> Option<&'static [(i64, i64)]> {
    SM_BL_WL.iter().find(|(k, _)| *k == (level, dir, branch, node)).map(|(_, v)| *v)
}

fn source_bits(level: i64, dir: char, branch: i64) -> Option<&'static [(&'static str, i64)]> {
    let find = |b| SOURCE_BITS.iter().find(|(k, _)| *k == (level, dir, b)).map(|(_, v)| *v);
    find(branch).or_else(|| find(-1)) // 3-tuple key first, then the (level, direction) key
}

fn source_key(sm_name: &str) -> &str {
    sm_name.strip_suffix("N0").unwrap_or(sm_name)
}

fn default_src_bit(default_value: i64, enable_bits: &[i64]) -> i64 {
    for i in 0..16 {
        if enable_bits.contains(&i) {
            continue;
        }
        if (default_value >> i) & 1 != 0 {
            return i;
        }
    }
    0
}

pub fn compute_select(level: i64, dir: char, branch: i64, node_index: i64, source_sm_name: &str, default_value: i64) -> Option<i64> {
    let src_bits = source_bits(level, dir, branch)?;
    let key = source_key(source_sm_name);
    let src_bit = src_bits.iter().find(|(n, _)| *n == key)?.1;
    let nbits = sm_bl_wl(level, dir, branch, node_index).map_or(5, |v| v.len());
    let enable_bits: &[i64] = ENABLE_BITS.iter().find(|(n, _)| *n == nbits).map_or(&[1], |(_, v)| *v);
    let mut base = default_value;
    if base == 0 {
        let min_src = src_bits.iter().map(|(_, b)| *b).min().unwrap();
        base = enable_bits.iter().fold(0, |a, e| a + (1 << e)) | (1 << min_src);
    }
    let dsb = default_src_bit(base, enable_bits);
    Some(base ^ (1 << dsb) ^ (1 << src_bit))
}
