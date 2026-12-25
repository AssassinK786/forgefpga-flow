// SPDX-License-Identifier: GPL-3.0-or-later
//! The Fmax summary heredoc of steps.sh, ported 1:1.

use regex::Regex;

fn name(c: &str) -> String {
    if c.contains("worst") { "worst case".into() } else if c.contains("ypical") { "typical".into() } else { c.into() }
}

fn g(s: &str) -> String {
    crate::run_timeout::fmt_g(s.parse::<f64>().unwrap())
}

pub fn summary(log: &str) -> String {
    let timed = Regex::new(r"placed and routed at corner (\S+)").unwrap().captures(log).map(|c| c[1].to_string());
    // insertion-ordered dict
    let mut fmax: Vec<(String, String)> = Vec::new();
    let re1 = Regex::new(r"Max frequency for clock '([^']*)': ([\d.]+) MHz \((\w+) at ([\d.]+) MHz\)").unwrap();
    for c in re1.captures_iter(log) {
        let mhz: f64 = c[2].parse().unwrap();
        let text = format!("{:.1} MHz {} ({} at {} MHz)", mhz, timed.as_deref().map(name).unwrap_or_default(), &c[3], g(&c[4]));
        match fmax.iter_mut().find(|(k, _)| k == &c[1]) {
            Some(e) => e.1 = text,
            None => fmax.push((c[1].to_string(), text)),
        }
    }
    let re2 = Regex::new(r"at corner (\S+): Max frequency for clock '([^']*)': ([\d.]+) MHz").unwrap();
    for c in re2.captures_iter(log) {
        if let Some(e) = fmax.iter_mut().find(|(k, _)| k == &c[2]) {
            let mhz: f64 = c[3].parse().unwrap();
            e.1 += &format!(", {:.1} MHz {}", mhz, name(&c[1]));
        }
    }
    fmax.iter().map(|(k, t)| format!("  Fmax {k}: {t}\n")).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn two_clocks() {
        let log = "placed and routed at corner slow_worst_x\nInfo: Max frequency for clock 'a': 92.58 MHz (PASS at 50.00 MHz)\nInfo: Max frequency for clock 'b': 10.04 MHz (FAIL at 12.50 MHz)\nInfo: x: at corner tt_Typical: Max frequency for clock 'a': 179.73 MHz\n";
        assert_eq!(super::summary(log), "  Fmax a: 92.6 MHz worst case (PASS at 50 MHz), 179.7 MHz typical\n  Fmax b: 10.0 MHz worst case (FAIL at 12.5 MHz)\n");
    }
}
