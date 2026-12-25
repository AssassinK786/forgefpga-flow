// SPDX-License-Identifier: GPL-3.0-or-later
//! bitgen/slice_output.py (its os/re imports are unused; `from bitgen.database import GRAPH` only forces the
//! database check, which callers do via database::check()).

pub fn formula_bit_27_14(port: i64) -> i64 {
    // Python's % is floor-modulo
    if port.rem_euclid(3) == 2 || port == 7 || port == 10 { 1 } else { 0 }
}
