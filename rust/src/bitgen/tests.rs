// SPDX-License-Identifier: GPL-3.0-or-later
//! Compares the ported core modules with reference values dumped from the Python
//! (rust/tools/dump_core_ref.py -> rust/golden_extra/core_ref.json).

use super::*;
use serde_json::Value;

fn reference() -> Value {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/golden_extra/core_ref.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}
fn i(v: &Value) -> i64 {
    v.as_i64().unwrap()
}

#[test]
fn coords_match_python() {
    let r = reference();
    let rows = r["coords"].as_array().unwrap();
    assert!(rows.len() > 6000);
    for row in rows {
        let (x, y, bl, wl) = (i(&row[0]), i(&row[1]), i(&row[2]), i(&row[3]));
        let t = coords::trace_to_bs(x, y, bl, wl);
        assert_eq!([t.0, t.1, t.2, t.3], [i(&row[4]), i(&row[5]), i(&row[6]), i(&row[7])], "bs {x} {y} {bl} {wl}");
        let w = coords::trace_to_word_bit(x, y, bl, wl);
        assert_eq!([w.0, w.1], [i(&row[8]), i(&row[9])], "wb {x} {y} {bl} {wl}");
    }
    for row in r["bs_to_word_idx"].as_array().unwrap() {
        assert_eq!(coords::bs_to_word_idx(i(&row[0]), i(&row[1]), i(&row[2])), i(&row[3]));
    }
}

#[test]
fn slice_output_and_argmin() {
    let r = reference();
    for row in r["formula"].as_array().unwrap() {
        assert_eq!(slice_output::formula_bit_27_14(i(&row[0])), i(&row[1]));
    }
    for row in r["argmin"].as_array().unwrap() {
        let v: Vec<f64> = row[0].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        assert_eq!(delay_model::argmin(&v) as i64, i(&row[1]), "{v:?}");
    }
}

#[test]
fn delay_model_slots() {
    let r = reference();
    for row in r["slots"].as_array().unwrap() {
        let seed = i(&row[0]);
        let crit = move |e: &delay_model::Edge| ((e.0 * 7 + e.1 * 13 + e.2 * 3 + e.3 + seed).rem_euclid(11)) as f64 / 4.0;
        let scores = delay_model::slot_scores(&delay_model::FOUR_DOWN_SLOTS, &crit);
        let want: Vec<f64> = row[1].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        assert_eq!(scores, want, "seed {seed}");
        assert_eq!(delay_model::resolve_slots(&delay_model::FOUR_DOWN_SLOTS, &crit) as i64, i(&row[2]), "seed {seed}");
    }
}

#[test]
fn compute_select_matches_python() {
    let r = reference();
    let rows = r["select"].as_array().unwrap();
    assert!(rows.len() > 20000);
    let mut some = 0;
    for row in rows {
        let (l, d, b, n) = (i(&row[0]), row[1].as_str().unwrap().chars().next().unwrap(), i(&row[2]), i(&row[3]));
        let got = sm_routing::compute_select(l, d, b, n, row[4].as_str().unwrap(), i(&row[5]));
        let want = row[6].as_i64();
        assert_eq!(got, want, "{row}");
        some += want.is_some() as usize;
    }
    assert!(some > 1000, "only {some} non-None results: weak test");
}

#[test]
fn image_matches_python() {
    let r = reference();
    let im = &r["image"];
    let mut a = bitstream::Image::new();
    for o in im["ops"].as_array().unwrap() {
        a.set_trace_bit(i(&o[0]), i(&o[1]), i(&o[2]), i(&o[3]), i(&o[4]) != 0);
    }
    let nz = |img: &bitstream::Image| -> Vec<(usize, u32)> { img.words.iter().enumerate().filter(|(_, w)| **w != 0).map(|(k, w)| (k, *w)).collect() };
    let want = |v: &Value| -> Vec<(usize, u32)> { v.as_array().unwrap().iter().map(|p| (i(&p[0]) as usize, i(&p[1]) as u32)).collect() };
    assert_eq!(nz(&a), want(&im["nonzero"]));
    let mut b = bitstream::Image::from_words(&a.words);
    for o in &im["ops"].as_array().unwrap()[..100] {
        b.set_trace_bit(i(&o[0]), i(&o[1]), i(&o[2]), i(&o[3]), i(&o[4]) == 0);
    }
    b.set_word_bit(-1, 3, true);
    b.set_word_bit(coords::WORDS, 3, true);
    assert_eq!(nz(&b), want(&im["nonzero2"]));
    let d: Vec<(usize, u32)> = a.diff(&b);
    let wd: Vec<(usize, u32)> = im["diff"].as_array().unwrap().iter().map(|p| (i(&p[0]) as usize, i(&p[1]) as u32)).collect();
    assert_eq!(d, wd);
    // bytes round trip
    let t = bitstream::Image::from_bytes(&a.to_bytes()).unwrap();
    assert_eq!(t.words.len() as i64, i(&im["template_len"]));
    assert_eq!(t == a, im["template_same"].as_bool().unwrap());
    assert!(bitstream::Image::from_bytes(&[1, 2, 3]).is_err());
    for p in im["bits"].as_array().unwrap() {
        assert_eq!(a.get_word_bit(i(&p[0]), i(&p[1]) as u32) as i64, i(&p[2]), "{p}");
    }
}

#[test]
fn database_env() {
    assert!(database::graph_path().ends_with("slg47910/graph.json"));
}

#[test]
fn rgraph_matches_python() {
    let g = match database::check() {
        Ok(_) => rgraph::load(None).unwrap(),
        Err(e) => {
            eprintln!("skipped: {e}");
            return;
        }
    };
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/golden_extra/rgraph_ref.json");
    let r: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    assert_eq!(g.nodes.len() as i64, i(&r["n_nodes"]));
    assert_eq!(g.n_sm as i64, i(&r["n_sm"]));
    assert_eq!((g.cols, g.rows), (i(&r["cols"]), i(&r["rows"])));
    assert_eq!(g.adj.len() as i64, i(&r["adj_srcs"]));
    assert_eq!(g.radj.len() as i64, i(&r["radj_dsts"]));
    let chk = |adj: &std::collections::HashMap<i64, Vec<(i64, i64)>>| -> u64 {
        let mut h: u64 = 1469598103934665603;
        let mut keys: Vec<_> = adj.keys().copied().collect();
        keys.sort();
        for s in keys {
            for (pos, (d, w)) in adj[&s].iter().enumerate() {
                h = (h ^ (s * 1000003 + d * 7919 + w * 31 + pos as i64) as u64).wrapping_mul(1099511628211);
            }
        }
        h
    };
    assert_eq!(chk(&g.adj).to_string(), r["adj_chk"].as_str().unwrap());
    assert_eq!(chk(&g.radj).to_string(), r["radj_chk"].as_str().unwrap());
    for row in r["nodes"].as_array().unwrap() {
        let n = &g.nodes[i(&row[0]) as usize];
        assert_eq!(n.xy(), (i(&row[1]), i(&row[2])));
        match n {
            rgraph::Node::Sm(s) => {
                assert_eq!((s.direction.to_string().as_str(), s.level, s.branch, s.index), (row[3].as_str().unwrap(), i(&row[4]), i(&row[5]), i(&row[6])));
                assert_eq!(s.sm_name(), row[7].as_str().unwrap());
            }
            rgraph::Node::Pin(p) => assert_eq!((p.site.as_str(), p.pin), (row[3].as_str().unwrap(), i(&row[4]))),
        }
    }
    for row in r["is_sm"].as_array().unwrap() {
        assert_eq!(g.is_sm(i(&row[0])), row[1].as_bool().unwrap());
    }
    for row in r["adj_sample"].as_array().unwrap() {
        let want: Vec<(i64, i64)> = row[1].as_array().unwrap().iter().map(|e| (i(&e[0]), i(&e[1]))).collect();
        assert_eq!(g.adj.get(&i(&row[0])).cloned().unwrap_or_default(), want);
    }
    for row in r["sm_at"].as_array().unwrap() {
        let mut got: Vec<(i64, char, i64, i64, i64)> = g.sm_at(i(&row[0]), i(&row[1])).iter().map(|(k, n)| (k.0, k.1, k.2, k.3, n.nid)).collect();
        got.sort_by_key(|k| (k.0, k.1, k.2, k.3));
        let want: Vec<_> = row[2].as_array().unwrap().iter().map(|e| (i(&e[0][0]), e[0][1].as_str().unwrap().chars().next().unwrap(), i(&e[0][2]), i(&e[0][3]), i(&e[1]))).collect();
        assert_eq!(got, want);
    }
    for row in r["pins_at"].as_array().unwrap() {
        let got: Vec<(i64, String, i64)> = g.pins_at(i(&row[0]), i(&row[1])).iter().map(|p| (p.nid, p.site.clone(), p.pin)).collect();
        let want: Vec<_> = row[2].as_array().unwrap().iter().map(|e| (i(&e[0]), e[1].as_str().unwrap().to_string(), i(&e[2]))).collect();
        assert_eq!(got, want);
    }
}

#[test]
fn rgraph_rejects_bad_names_and_order() {
    let mk = |names: &[(&str, i64)]| rgraph::GraphFile {
        grid: rgraph::Grid { width: 1, height: 1 },
        wires: names.iter().map(|(n, id)| rgraph::Wire { id: *id, x: 0, y: 0, name: n.to_string() }).collect(),
        pips: vec![],
    };
    assert!(rgraph::from_file(&mk(&[("U0B0N0", 0), ("SP_L0_1_2_p3", 1)]), "t").is_ok());
    assert_eq!(rgraph::from_file(&mk(&[("U0B0N0", 0), ("junk", 1)]), "t").unwrap_err(), "bad wire name \"junk\" at node 1");
    assert_eq!(rgraph::from_file(&mk(&[("U0B0N0", 1)]), "t").unwrap_err(), "t: wires not numbered in order");
}
