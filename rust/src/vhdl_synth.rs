// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of tools/vhdl_synth.py: VHDL sources to Verilog via the external `ghdl` program.
//! Exit status as in Python: 0 ok / empty source list, ghdl's own status when it fails (captured output is replayed
//! on stderr), 1 when no synthesizable entity is found or on an uncaught Python exception (missing list file, no ghdl...).

use regex::Regex;
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Python str.splitlines(keepends=True)
fn splitlines_keepends(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let b: Vec<(usize, char)> = s.char_indices().collect();
    let mut i = 0;
    while i < b.len() {
        let (pos, c) = b[i];
        if matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}') {
            let mut end = pos + c.len_utf8();
            if c == '\r' && i + 1 < b.len() && b[i + 1].1 == '\n' {
                end += 1;
                i += 1;
            }
            out.push(&s[start..end]);
            start = end;
        }
        i += 1;
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

fn splitlines(s: &str) -> Vec<&str> {
    splitlines_keepends(s)
        .into_iter()
        .map(|l| l.trim_end_matches(|c| matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}')))
        .collect()
}

/// Python's str.strip() whitespace
fn pystrip(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || ('\x1c'..='\x1f').contains(&c))
}

/// Python subprocess text mode: universal newlines
fn decode(b: &[u8]) -> String {
    String::from_utf8_lossy(b).replace("\r\n", "\n").replace('\r', "\n")
}

/// Err(code) = exit with this status (message already printed)
fn run_ghdl(args: &[String], capture: bool) -> Result<String, i32> {
    let mut cmd = Command::new("ghdl");
    cmd.args(args);
    if capture {
        let res = match cmd.output() {
            Ok(r) => r,
            Err(e) => return Err(spawn_fail(e)),
        };
        if !res.status.success() {
            let so = decode(&res.stdout);
            let se = decode(&res.stderr);
            let mut err = std::io::stderr();
            if !so.is_empty() {
                let _ = err.write_all(so.as_bytes());
            }
            if !se.is_empty() {
                let _ = err.write_all(se.as_bytes());
            }
            return Err(status_code(&res.status));
        }
        Ok(decode(&res.stdout))
    } else {
        let st = match cmd.stdin(Stdio::inherit()).status() {
            Ok(s) => s,
            Err(e) => return Err(spawn_fail(e)),
        };
        if !st.success() {
            return Err(status_code(&st));
        }
        Ok(String::new())
    }
}

/// Python's sys.exit(returncode): a negative code (death by signal) becomes returncode & 0xff
fn status_code(st: &std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = st.signal() {
            return (-sig) & 0xff;
        }
    }
    st.code().unwrap_or(1) & 0xff
}

fn spawn_fail(e: std::io::Error) -> i32 {
    // Python: uncaught FileNotFoundError / PermissionError, traceback, status 1
    let s = e.to_string();
    let s = s.rfind(" (os error").map(|i| &s[..i]).unwrap_or(&s).to_string();
    eprintln!("Traceback (most recent call last):\nOSError: {s}: 'ghdl'");
    1
}

pub fn split_verilog_modules(text: &str) -> Vec<(Option<String>, String)> {
    let re_mod = Regex::new(r"^\s*module\s+(\\?\S+)").unwrap();
    let re_end = Regex::new(r"^\s*endmodule\b").unwrap();
    let mut chunks = Vec::new();
    let mut cur = String::new();
    let mut have_cur = false;
    let mut mod_name: Option<String> = None;
    for line in splitlines_keepends(text) {
        if mod_name.is_none() {
            if let Some(m) = re_mod.captures(line) {
                mod_name = Some(m[1].trim_end_matches('(').to_string());
            }
        }
        cur.push_str(line);
        have_cur = true;
        if re_end.is_match(line) {
            chunks.push((mod_name.take(), std::mem::take(&mut cur)));
            have_cur = false;
        }
    }
    if have_cur && splitlines_keepends(&cur).iter().any(|l| !pystrip(l).is_empty()) {
        chunks.push((mod_name, cur));
    }
    chunks
}

fn write_out(path: &Path, text: &str) -> Result<(), i32> {
    std::fs::write(path, text).map_err(|e| {
        eprintln!("Traceback (most recent call last):\nOSError: {}: '{}'", e, path.display());
        1
    })
}

pub fn run(top: &str, out: &Path, src_list: &Path) -> i32 {
    match run_inner(top, out, src_list) {
        Ok(()) => 0,
        Err(c) => c,
    }
}

fn run_inner(top: &str, out: &Path, src_list: &Path) -> Result<(), i32> {
    let bytes = std::fs::read(src_list).map_err(|e| {
        eprintln!("Traceback (most recent call last):\nOSError: {}: '{}'", e, src_list.display());
        1
    })?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let sources: Vec<String> = splitlines(&text).into_iter().map(pystrip).filter(|l| !l.is_empty()).map(String::from).collect();
    if sources.is_empty() {
        return Ok(());
    }
    let std = std::env::var("GHDL_STD").unwrap_or_else(|_| "08".into());
    let extra_flags: Vec<String> = match std::env::var("GHDL_FLAGS") {
        Ok(v) => shlex_split(&v)?,
        Err(_) => Vec::new(),
    };
    let workdir = "ghdl_work";
    if Path::new(workdir).exists() {
        let _ = std::fs::remove_dir_all(workdir);
    }
    std::fs::create_dir(workdir).map_err(|e| {
        eprintln!("Traceback (most recent call last):\nOSError: {e}: '{workdir}'");
        1
    })?;
    let mut common = vec![format!("--std={std}"), "-fsynopsys".to_string(), format!("--workdir={workdir}")];
    common.extend(extra_flags);

    let mut a = vec!["-a".to_string()];
    a.extend(common.iter().cloned());
    a.extend(sources.iter().cloned());
    run_ghdl(&a, false)?;

    let dir_out = run_ghdl(&["--dir".into(), format!("--std={std}"), format!("--workdir={workdir}")], true)?;
    let re_ent = Regex::new(r"^entity\s+(\S+)").unwrap();
    let re_arch = Regex::new(r"^architecture\s+\S+\s+of\s+(\S+)").unwrap();
    let mut entities: Vec<String> = Vec::new();
    let mut arch_entities: HashSet<String> = HashSet::new();
    for line in splitlines(&dir_out) {
        let l = pystrip(line);
        if let Some(m) = re_ent.captures(l) {
            entities.push(m[1].to_string());
        }
        if let Some(m) = re_arch.captures(l) {
            arch_entities.insert(m[1].to_string());
        }
    }

    let synth = |ent: &str| -> Result<String, i32> {
        let mut a = vec!["--synth".to_string()];
        a.extend(common.iter().cloned());
        a.push("--out=verilog".into());
        a.push(ent.to_string());
        run_ghdl(&a, true)
    };

    let top_lower = top.to_lowercase();
    if entities.contains(&top_lower) {
        let mut out_v = synth(&top_lower)?;
        if top != top_lower {
            let re = Regex::new(&format!(r"(?m)^(\s*module\s+){}\b", regex::escape(&top_lower))).unwrap();
            out_v = re.replace(&out_v, |c: &regex::Captures| format!("{}{}", &c[1], top)).into_owned();
        }
        write_out(out, &out_v)?;
    } else {
        let targets: Vec<&String> = entities.iter().filter(|e| arch_entities.contains(*e)).collect();
        if targets.is_empty() {
            eprint!("vhdl_synth: no synthesizable VHDL entities found\n");
            return Err(1);
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut pieces: Vec<String> = Vec::new();
        for ent in targets {
            let out_v = synth(ent)?;
            for (name, block) in split_verilog_modules(&out_v) {
                let fresh = match &name {
                    None => true,
                    Some(n) => !seen.contains(n),
                };
                if fresh {
                    if let Some(n) = name {
                        seen.insert(n);
                    }
                    pieces.push(block);
                }
            }
        }
        write_out(out, &pieces.join("\n"))?;
    }
    Ok(())
}

/// shlex.split (POSIX mode): whitespace separation, '..' literal, ".." with \ escapes of " \ $ ` newline, bare \ escapes
fn shlex_split(s: &str) -> Result<Vec<String>, i32> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut it = s.chars().peekable();
    let bad = || {
        eprintln!("Traceback (most recent call last):\nValueError: No closing quotation");
        1
    };
    while let Some(c) = it.next() {
        match c {
            ' ' | '\t' | '\n' | '\r' => {
                if in_word {
                    out.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            '\'' => {
                in_word = true;
                loop {
                    match it.next() {
                        Some('\'') => break,
                        Some(ch) => cur.push(ch),
                        None => return Err(bad()),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match it.next() {
                        Some('"') => break,
                        Some('\\') => match it.next() {
                            Some(n) if matches!(n, '"' | '\\') => cur.push(n),
                            Some(n) => {
                                cur.push('\\');
                                cur.push(n)
                            }
                            None => return Err(bad()),
                        },
                        Some(ch) => cur.push(ch),
                        None => return Err(bad()),
                    }
                }
            }
            '\\' => {
                in_word = true;
                match it.next() {
                    Some(n) => cur.push(n),
                    None => {
                        eprintln!("Traceback (most recent call last):\nValueError: No escaped character");
                        return Err(1);
                    }
                }
            }
            _ => {
                in_word = true;
                cur.push(c);
            }
        }
    }
    if in_word {
        out.push(cur);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_modules() {
        let t = "module a (x);\nendmodule\nmodule \\b (y);\nendmodule\n";
        let v = split_verilog_modules(t);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].0.as_deref(), Some("a"));
        assert_eq!(v[1].0.as_deref(), Some("\\b"));
    }
    #[test]
    fn shlex() {
        assert_eq!(shlex_split("-a 'b c' \"d\\\"e\" f\\ g").unwrap(), vec!["-a", "b c", "d\"e", "f g"]);
    }
}
