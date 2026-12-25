// SPDX-License-Identifier: GPL-3.0-or-later
//! bitgen/sm_writer.py: the select values of the switch-matrix multiplexers. Pure functions of small integers;
//! `None` is Python's None. Python list indexing past the end would raise IndexError (a panic here); the callers
//! only pass branch/index values taken from the routing graph, which stay in range.

use super::delay_model::{self, Edge};

fn bits(lanes: &[i64]) -> i64 {
    lanes.iter().enumerate().map(|(i, b)| b << i).sum()
}

pub fn level0_down_value(src_level: i64, src_branch: i64, src_index: i64, src_down: i64) -> Option<i64> {
    let mut lanes = [0i64, 1, 0, 0, 0];
    if src_down == 1 && src_level == 1 {
        if src_branch == 0 && src_index < 2 {
            lanes[src_index as usize] ^= 1;
        } else if src_branch < 4 {
            lanes[(src_branch + 1) as usize] ^= 1;
        } else {
            return None;
        }
    } else {
        return None;
    }
    Some(bits(&lanes))
}

pub fn level4_down(
    src_level: i64,
    src_down: i64,
    src_branch: i64,
    src_field4: i64,
    dest_branch: i64,
    crit_of_edge: Option<&dyn Fn(&Edge) -> f64>,
    s1_override: Option<i64>,
) -> Option<(i64, i64)> {
    if src_level == 1 && src_down == 0 {
        return Some((src_branch, 2));
    }
    if src_level == 3 && src_down == 0 {
        return Some((if src_branch > 3 { 1 } else { 0 }, 1));
    }
    if src_level == 5 && src_down == 1 && src_branch == 0 {
        return Some((src_field4 + 2, 1));
    }
    if src_level == 5 && src_down == 1 && src_branch > 0 {
        let s2 = if src_branch == 3 { 0 } else { src_branch + 2 };
        if let Some(o) = s1_override {
            return Some((o, s2));
        }
        let crit = crit_of_edge?;
        let s1 = delay_model::resolve_slots(&delay_model::FOUR_DOWN_SLOTS, crit) as i64;
        return Some((s1, s2));
    }
    if src_level == 4 && src_down == 0 && src_branch != dest_branch {
        if let Some(o) = s1_override {
            return Some((o, 5));
        }
        let Some(crit) = crit_of_edge else { return Some((0, 5)) };
        let s1 = delay_model::resolve_slots(&delay_model::FOUR_DOWN_SLOTS, crit) as i64;
        return Some((s1, 5));
    }
    None
}

pub fn level4_down_value(_dest_branch: i64, stage1_lane: Option<i64>, stage2_lane: Option<i64>) -> i64 {
    let mut s1 = [0i64, 1, 0, 0];
    let mut s2 = [0i64, 1, 0, 0, 0, 0];
    if let Some(l) = stage1_lane {
        if (0..4).contains(&l) {
            s1[l as usize] ^= 1;
        }
    }
    if let Some(l) = stage2_lane {
        if (0..6).contains(&l) {
            s2[l as usize] ^= 1;
        }
    }
    let lanes: Vec<i64> = s1.iter().chain(s2.iter()).copied().collect();
    bits(&lanes)
}

const L1D_STAGE2_ACTIVE: i64 = 10;

pub fn level1_down(src_branch: i64, active: bool) -> Option<i64> {
    if active {
        let s1 = match src_branch {
            0 => 3,
            1 => 0,
            2 => 6,
            3 => 10,
            _ => return None,
        };
        return Some(s1 | L1D_STAGE2_ACTIVE << 5);
    }
    match src_branch {
        0 => Some(3),
        1 => Some(6),
        2 => Some(10),
        3 => Some(18),
        _ => None,
    }
}

pub fn level1_down_src5(src_branch: i64, src_index: i64) -> Option<i64> {
    if src_index == 1 {
        return Some(0);
    }
    level1_down(src_branch, false)
}

pub fn level1_down_src4(src_branch: i64, src_down: i64) -> i64 {
    let mut s1 = [0i64, 1, 0, 0, 0];
    let mut s2 = [0i64, 1, 0, 0, 0];
    let s2lane;
    if src_down == 0 {
        s1[if src_branch < 4 { 2 } else { 3 }] ^= 1;
        s2lane = 2;
    } else {
        s1[4] ^= 1;
        s2lane = if src_branch > 3 { 2 } else { 3 };
    }
    s2[s2lane] ^= 1;
    bits(&s1) | bits(&s2) << 5
}

pub fn level1_down_src3(src_branch: i64, src_down: i64, timed: bool) -> i64 {
    if src_down == 0 {
        let s1 = if src_branch < 4 { 3 } else { 0 };
        let s2 = 2 ^ 1 << 2;
        return s1 | s2 << 5;
    }
    let lane = if timed && src_branch < 4 { src_branch - 1 } else { 0 };
    assert!(lane >= 0, "ValueError: negative shift count");
    let s1 = 2 ^ 1 << lane;
    let s2 = 2 ^ 1 << (if src_branch < 4 { 0 } else { 4 });
    s1 | s2 << 5
}

pub fn level3_down(dest_branch: i64, src_level: i64, src_branch: i64, src_index: i64, src_down: i64) -> Option<i64> {
    if src_level == 1 && src_down == 0 {
        if src_branch >= 6 {
            return None;
        }
        let mut lanes = [0i64, 1, 0, 0, 0, 0, 0, 1, 1, 0];
        lanes[src_branch as usize] ^= 1;
        return Some(bits(&lanes));
    }
    if src_level == 4 && src_down == 0 {
        let mut lanes = [0i64, 1, 0, 0, 0, 0, 0, 1, 1, 0];
        lanes[if src_branch < 4 { 4 } else { 5 }] ^= 1;
        return Some(bits(&lanes));
    }
    if src_level == 3 && src_down == 0 {
        if src_branch == dest_branch {
            return None;
        }
        let mut lanes = [0i64, 1, 0, 0, 0, 0, 0, 0, 0, 0];
        lanes[0] ^= 1;
        return Some(bits(&lanes));
    }
    if src_level == 4 && src_down == 1 {
        let mut lanes = [0i64, 1, 0, 0, 0, 0, 0, 1, 0, 0];
        lanes[0] ^= 1;
        lanes[if src_branch < 4 { 6 } else { 9 }] ^= 1;
        return Some(bits(&lanes));
    }
    if src_level != 5 || src_down != 1 {
        return None;
    }
    let mut lanes = [0i64, 1, 0, 0, 0, 0, 0, 0, 0, 0];
    let lane;
    if src_branch == 0 {
        if src_index >= 2 {
            return None;
        }
        lane = src_index + 1;
    } else if src_branch <= 3 {
        lane = src_branch + 2;
    } else {
        return None;
    }
    if !(0..6).contains(&lane) {
        return None;
    }
    lanes[lane as usize] ^= 1;
    Some(bits(&lanes))
}

pub fn level5_up_value(src_level: i64, src_branch: i64, src_index: i64) -> Option<i64> {
    let mut lanes = [0i64, 1, 0, 0, 0, 1, 0, 0];
    if src_level != 1 || src_index != 0 {
        if src_level != 3 || src_index != 0 {
            if src_level != 4 || src_index != 0 {
                return None;
            }
            if src_branch < 4 {
                lanes[0] = 1;
            } else {
                lanes[7] = 1;
            }
        } else if src_branch < 4 {
            lanes[4] = 1;
        } else {
            lanes[5] = 0;
        }
    } else if src_branch == 0 {
        lanes[6] = 1;
    } else {
        lanes[src_branch as usize] = 1 - lanes[src_branch as usize];
    }
    Some(bits(&lanes))
}

pub fn level5_down(dest_branch: i64, src_level: i64, src_branch: i64, src_index: i64, src_down: i64) -> Option<i64> {
    if src_down != 0 {
        return None;
    }
    let (mut lanes, off): (Vec<i64>, [(i64, i64); 4]) = if dest_branch != 0 {
        (vec![0, 1, 0, 0, 0, 0, 1, 0, 0, 0], [(5, 0), (4, 2), (2, 6), (1, 8)])
    } else {
        (vec![0, 1, 0, 0, 0, 1, 0, 0], [(5, 0), (4, 2), (2, 4), (1, 6)])
    };
    let lane = if src_level == 5 {
        src_index
    } else if src_level == 13 {
        let d = off.iter().find(|(b, _)| *b == src_branch)?.1;
        src_index + d
    } else {
        return None;
    };
    if lane < 0 || lane >= lanes.len() as i64 {
        return None;
    }
    lanes[lane as usize] ^= 1;
    Some(bits(&lanes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn matches_python_reference() {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("golden_extra/sm_writer_ref.json");
        let rows: Vec<Value> = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
        let (mut n, mut nones) = (0, 0);
        for row in &rows {
            let name = row[0].as_str().unwrap();
            let a: Vec<i64> = row[1].as_array().unwrap().iter().map(|v| v.as_i64().or_else(|| v.as_bool().map(|b| b as i64)).unwrap_or(-99)).collect();
            let got: Value = match name {
                "level0_down_value" => level0_down_value(a[0], a[1], a[2], a[3]).into(),
                "level1_down" => level1_down(a[0], a[1] != 0).into(),
                "level1_down_src5" => level1_down_src5(a[0], a[1]).into(),
                "level1_down_src4" => level1_down_src4(a[0], a[1]).into(),
                "level1_down_src3" => level1_down_src3(a[0], a[1], a[2] != 0).into(),
                "level3_down" => level3_down(a[0], a[1], a[2], a[3], a[4]).into(),
                "level5_up_value" => level5_up_value(a[0], a[1], a[2]).into(),
                "level5_down" => level5_down(a[0], a[1], a[2], a[3], a[4]).into(),
                "level4_down:none" => level4_down(a[0], a[1], a[2], a[3], a[4], None, None).map(|(x, y)| vec![x, y]).into(),
                "level4_down:zero" => level4_down(a[0], a[1], a[2], a[3], a[4], Some(&|_: &delay_model::Edge| 0.0), None).map(|(x, y)| vec![x, y]).into(),
                "level4_down:ovr" => level4_down(a[0], a[1], a[2], a[3], a[4], None, Some(2)).map(|(x, y)| vec![x, y]).into(),
                "level4_down_value" => {
                    let o = |i: usize| row[1][i].as_i64();
                    level4_down_value(a[0], o(1), o(2)).into()
                }
                _ => panic!("unknown function {name}"),
            };
            assert_eq!(got, row[2], "{name}{:?}", row[1]);
            n += 1;
            nones += row[2].is_null() as usize;
        }
        assert!(n > 20000 && nones > 1000, "{n} rows, {nones} None");
    }
}
