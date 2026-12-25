// SPDX-License-Identifier: GPL-3.0-or-later
//! bitgen/coords.py. Python ints use floor division/modulo; i64 with div_euclid/rem_euclid (divisor > 0) is identical.

pub const WORDS: i64 = 11264;
pub const ROWS: i64 = 1024;

/// -> (X_bs, Y_bs, pos_bs, bit_bs)
pub fn trace_to_bs(x: i64, y: i64, bl: i64, wl: i64) -> (i64, i64, i64, i64) {
    let p = if x.rem_euclid(2) == 0 || x == 1 || x == 31 { (31 - x) * 11 + (10 - bl) } else { (31 - x) * 11 + bl };
    let pos_bs = p.div_euclid(32);
    let serial = p.rem_euclid(32);
    let bit_bs = serial.div_euclid(8) * 8 + (7 - serial.rem_euclid(8));
    (y, wl, pos_bs, bit_bs)
}

pub fn bs_to_word_idx(x_bs: i64, y_bs: i64, pos_bs: i64) -> i64 {
    x_bs * 32 * 11 + y_bs * 11 + pos_bs
}

/// -> (word index, bit)
pub fn trace_to_word_bit(x: i64, y: i64, bl: i64, wl: i64) -> (i64, i64) {
    let (xb, yb, pos, bit) = trace_to_bs(x, y, bl, wl);
    (bs_to_word_idx(xb, yb, pos), bit)
}
