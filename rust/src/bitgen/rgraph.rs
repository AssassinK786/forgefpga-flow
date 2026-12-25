// SPDX-License-Identifier: GPL-3.0-or-later
//! bitgen/rgraph.py: routing graph with typed SM / site-pin nodes. (The Python caches load() per path in a
//! process-wide dict; callers here load once and keep the result, so no cache.)

use regex::Regex;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct SMNode {
    pub nid: i64,
    pub x: i64,
    pub y: i64,
    pub direction: char,
    pub level: i64,
    pub branch: i64,
    pub index: i64,
}

impl SMNode {
    pub fn sm_name(&self) -> String {
        format!("{}{}B{}N{}", self.direction, self.level, self.branch, self.index)
    }
    pub fn key(&self) -> (i64, char, i64, i64) {
        (self.level, self.direction, self.branch, self.index)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PinNode {
    pub nid: i64,
    pub x: i64,
    pub y: i64,
    pub site: String,
    pub pin: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Sm(SMNode),
    Pin(PinNode),
}

impl Node {
    pub fn nid(&self) -> i64 {
        match self {
            Node::Sm(n) => n.nid,
            Node::Pin(n) => n.nid,
        }
    }
    pub fn xy(&self) -> (i64, i64) {
        match self {
            Node::Sm(n) => (n.x, n.y),
            Node::Pin(n) => (n.x, n.y),
        }
    }
}

#[derive(Debug, Default)]
pub struct RGraph {
    pub nodes: Vec<Node>,
    pub adj: HashMap<i64, Vec<(i64, i64)>>,
    pub radj: HashMap<i64, Vec<(i64, i64)>>,
    pub cols: i64,
    pub rows: i64,
    pub n_sm: usize,
}

impl RGraph {
    pub fn is_sm(&self, nid: i64) -> bool {
        nid < self.n_sm as i64
    }
    /// {key: node} for the SM nodes at (x, y); like the Python dict, a later node with the same key wins.
    pub fn sm_at(&self, x: i64, y: i64) -> HashMap<(i64, char, i64, i64), &SMNode> {
        let mut m = HashMap::new();
        for n in &self.nodes[..self.n_sm] {
            if let Node::Sm(s) = n {
                if s.x == x && s.y == y {
                    m.insert(s.key(), s);
                }
            }
        }
        m
    }
    pub fn pins_at(&self, x: i64, y: i64) -> Vec<&PinNode> {
        self.nodes[self.n_sm..]
            .iter()
            .filter_map(|n| match n {
                Node::Pin(p) if p.x == x && p.y == y => Some(p),
                _ => None,
            })
            .collect()
    }
}

#[derive(Deserialize)]
pub struct Wire {
    pub id: i64,
    pub x: i64,
    pub y: i64,
    pub name: String,
}
#[derive(Deserialize)]
pub struct Pip {
    pub src: i64,
    pub dst: i64,
    pub cost: i64,
}
#[derive(Deserialize)]
pub struct Grid {
    pub width: i64,
    pub height: i64,
}
/// The parts of graph.json the tools use (sites etc. are skipped).
#[derive(Deserialize)]
pub struct GraphFile {
    pub grid: Grid,
    pub wires: Vec<Wire>,
    pub pips: Vec<Pip>,
}

pub fn read_graph_file(path: &Path) -> Result<GraphFile, String> {
    let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_reader(std::io::BufReader::new(f)).map_err(|e| format!("{}: {e}", path.display()))
}

fn sm_re() -> Regex {
    Regex::new(r"^([UD])(\d+)B(\d+)N(\d+)$").unwrap()
}
fn pin_re() -> Regex {
    Regex::new(r"^SP_L(\d+)_(\d+)_(\d+)_p(\d+)$").unwrap()
}

fn node(w: &Wire, sm: &Regex, pin: &Regex) -> Result<Node, String> {
    let num = |s: &str| s.parse::<i64>().map_err(|e| format!("{s}: {e}"));
    if let Some(m) = sm.captures(&w.name) {
        return Ok(Node::Sm(SMNode {
            nid: w.id,
            x: w.x,
            y: w.y,
            direction: m[1].chars().next().unwrap(),
            level: num(&m[2])?,
            branch: num(&m[3])?,
            index: num(&m[4])?,
        }));
    }
    match pin.captures(&w.name) {
        Some(m) => Ok(Node::Pin(PinNode { nid: w.id, x: w.x, y: w.y, site: format!("{},{}L{}", &m[2], &m[3], &m[1]), pin: num(&m[4])? })),
        None => Err(format!("bad wire name {:?} at node {}", w.name, w.id)),
    }
}

pub fn from_file(data: &GraphFile, path: &str) -> Result<RGraph, String> {
    let (sm, pin) = (sm_re(), pin_re());
    let nodes = data.wires.iter().map(|w| node(w, &sm, &pin)).collect::<Result<Vec<_>, _>>()?;
    if nodes.iter().enumerate().any(|(i, n)| n.nid() != i as i64) {
        return Err(format!("{path}: wires not numbered in order"));
    }
    let n_sm = nodes.iter().filter(|n| matches!(n, Node::Sm(_))).count();
    let (mut adj, mut radj): (HashMap<i64, Vec<(i64, i64)>>, HashMap<i64, Vec<(i64, i64)>>) = (HashMap::new(), HashMap::new());
    for p in &data.pips {
        adj.entry(p.src).or_default().push((p.dst, p.cost));
        radj.entry(p.dst).or_default().push((p.src, p.cost));
    }
    Ok(RGraph { nodes, adj, radj, cols: data.grid.width, rows: data.grid.height, n_sm })
}

/// Python load(path=None): default path is the database graph.json.
pub fn load(path: Option<&Path>) -> Result<RGraph, String> {
    let p = match path {
        Some(p) => p.to_path_buf(),
        None => super::database::check()?,
    };
    let data = read_graph_file(&p)?;
    from_file(&data, &p.to_string_lossy())
}
