// SPDX-License-Identifier: GPL-3.0-or-later
//! bitgen/database.py: location of the SLG47910 device database. $FORGEFPGA, else the repo's `db` folder:
//! found by walking up from the executable (build/native/bin/, rust/target/release/ ... both lie inside the repo, or
//! in an installed tree with db/ beside bin/), else the crate's parent (the build tree), else that path as the
//! error message. steps.sh also sets FORGEFPGA=$REPO/db, so the flow never depends on the search.

use std::path::{Path, PathBuf};

pub fn forgefpga_dir() -> PathBuf {
    match std::env::var_os("FORGEFPGA") {
        Some(v) if !v.is_empty() => PathBuf::from(v), // Python: `os.environ.get(..) or default`
        _ => default_db(),
    }
}

fn default_db() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        let mut d = exe.canonicalize().unwrap_or(exe);
        while d.pop() {
            if d.join("db/slg47910").is_dir() {
                return d.join("db");
            }
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("db")
}

pub fn db_dir() -> PathBuf {
    forgefpga_dir().join("slg47910")
}

pub fn graph_path() -> PathBuf {
    db_dir().join("graph.json")
}

/// Python raises SystemExit(message) at import when graph.json is missing.
pub fn check() -> Result<PathBuf, String> {
    let g = graph_path();
    if !g.is_file() {
        return Err(format!(
            "no SLG47910 device database at {}: set FORGEFPGA to a Project-Inkwell/forgefpga-db checkout",
            db_dir().display()
        ));
    }
    Ok(g)
}
