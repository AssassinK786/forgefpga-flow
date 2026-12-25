// SPDX-License-Identifier: GPL-3.0-or-later
//! Port of tools/run_timeout.py: run a command with a time limit. Exit status = the command's, 124 on timeout,
//! 125 bad time limit, 127 cannot start, 128+signal when the command died by a signal.
//! Difference: Python kills the child on KeyboardInterrupt; here SIGINT/SIGTERM take the default action.
//! From a terminal Ctrl-C reaches the child through the process group anyway.

use std::process::Command;
use std::time::{Duration, Instant};

/// Python's `seconds()`: s/m/h/d suffix, float, finite and >= 0.
pub fn seconds(text: &str) -> Result<f64, ()> {
    let unit = match text.chars().last() {
        Some('s') => Some(1.0),
        Some('m') => Some(60.0),
        Some('h') => Some(3600.0),
        Some('d') => Some(86400.0),
        _ => None,
    };
    let (body, mult) = match unit {
        Some(u) => (&text[..text.len() - 1], u),
        None => (text, 1.0),
    };
    // Python float() accepts surrounding whitespace and underscores between digits; Rust's parse does not.
    let value: f64 = body.trim().replace('_', "").parse().map_err(|_| ())?;
    let value = value * mult;
    if !value.is_finite() || value < 0.0 {
        return Err(());
    }
    Ok(value)
}

/// Python's format(x, "g") (6 significant digits).
pub fn fmt_g(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let e = format!("{:.5e}", v); // d.ddddde<exp>, rounded to 6 significant digits
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    if exp < -4 || exp >= 6 {
        let m = if mant.contains('.') { mant.trim_end_matches('0').trim_end_matches('.') } else { mant };
        format!("{}e{}{:02}", m, if exp < 0 { '-' } else { '+' }, exp.abs())
    } else {
        let s = format!("{:.*}", (5 - exp).max(0) as usize, v);
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
    }
}

fn strerror(e: &std::io::Error) -> String {
    let s = e.to_string();
    match s.rfind(" (os error") {
        Some(i) => s[..i].to_string(),
        None => s,
    }
}

#[cfg(unix)]
fn signal_of(st: &std::process::ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    st.signal()
}
#[cfg(not(unix))]
fn signal_of(_: &std::process::ExitStatus) -> Option<i32> {
    None
}

/// Returns the process exit status.
pub fn run(limit: &str, command: &[String]) -> i32 {
    let limit = match seconds(limit) {
        Ok(v) => v,
        Err(()) => {
            eprintln!("run_timeout.py: invalid time limit '{}'", limit);
            return 125;
        }
    };
    let mut child = match Command::new(&command[0]).args(&command[1..]).spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("run_timeout.py: {}: {}", command[0], strerror(&e));
            return 127;
        }
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                if let Some(sig) = signal_of(&st) {
                    return 128 + sig;
                }
                return st.code().unwrap_or(1);
            }
            Ok(None) => {}
            Err(e) => {
                eprintln!("run_timeout.py: {}: {}", command[0], strerror(&e));
                return 127;
            }
        }
        if limit > 0.0 && start.elapsed() >= Duration::from_secs_f64(limit) {
            let _ = child.kill();
            let _ = child.wait();
            eprintln!("run_timeout.py: {} stopped after {} s", command[0], fmt_g(limit));
            return 124;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    fn sh(s: &str) -> Vec<String> {
        vec!["sh".into(), "-c".into(), s.into()]
    }
    #[test]
    fn parse_limits() {
        assert_eq!(seconds("5"), Ok(5.0));
        assert_eq!(seconds("1.5m"), Ok(90.0));
        assert_eq!(seconds("2h"), Ok(7200.0));
        assert_eq!(seconds("1d"), Ok(86400.0));
        assert_eq!(seconds("0"), Ok(0.0));
        for bad in ["", "x", "-1", "inf", "nan", "s", "1e999"] {
            assert!(seconds(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn g_format() {
        for (v, s) in [(5.0, "5"), (0.5, "0.5"), (90.0, "90"), (1234567.0, "1.23457e+06"), (0.0001, "0.0001"), (0.00001, "1e-05"), (2.5, "2.5"), (100000.0, "100000")] {
            assert_eq!(fmt_g(v), s);
        }
    }
    #[test]
    fn exit_codes() {
        assert_eq!(run("5", &sh("exit 0")), 0);
        assert_eq!(run("5", &sh("exit 7")), 7);
        assert_eq!(run("0", &sh("exit 3")), 3);
        assert_eq!(run("abc", &sh("exit 0")), 125);
        assert_eq!(run("5", &["/nonexistent/prog".into()]), 127);
        assert_eq!(run("5", &sh("kill -9 $$")), 128 + 9);
        assert_eq!(run("5", &sh("kill -15 $$")), 128 + 15);
    }
    #[test]
    fn timeout_kills() {
        let t = Instant::now();
        assert_eq!(run("0.2", &sh("exec sleep 30")), 124);
        assert!(t.elapsed() < Duration::from_secs(5));
    }
}
