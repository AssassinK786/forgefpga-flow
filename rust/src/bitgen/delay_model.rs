// SPDX-License-Identifier: GPL-3.0-or-later
//! bitgen/delay_model.py

pub type Edge = (i64, i64, i64, i64);
pub type Slot = [Edge; 2];

/// Index of the first smallest value (strict <); 0 for an empty list.
pub fn argmin(values: &[f64]) -> usize {
    if values.is_empty() {
        return 0;
    }
    let (mut best_i, mut best) = (0, values[0]);
    for (i, &v) in values.iter().enumerate().skip(1) {
        if v < best {
            best_i = i;
            best = v;
        }
    }
    best_i
}

pub const FOUR_DOWN_SLOTS: [Slot; 4] = [
    [(3, 1, 0, 0), (1, 0, 0, 0)],
    [(3, 4, 0, 0), (1, 1, 0, 0)],
    [(5, 0, 0, 1), (1, 2, 0, 0)],
    [(5, 0, 1, 1), (1, 3, 0, 0)],
];

/// max() over a slot; Python's max keeps the first of equal values.
pub fn slot_scores(slots: &[Slot], crit: &dyn Fn(&Edge) -> f64) -> Vec<f64> {
    slots
        .iter()
        .map(|s| {
            let mut m = crit(&s[0]);
            for e in &s[1..] {
                let c = crit(e);
                if c > m {
                    m = c;
                }
            }
            m
        })
        .collect()
}

pub fn resolve_slots(slots: &[Slot], crit: &dyn Fn(&Edge) -> f64) -> usize {
    argmin(&slot_scores(slots, crit))
}
