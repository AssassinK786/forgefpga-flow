// SPDX-License-Identifier: GPL-3.0-or-later
//! Insertion-ordered JSON value that reads and writes like Python's json module (dict order kept; `json.dump`
//! default separators, `indent=1`, ensure_ascii). Ints are i128 (Python ints are unbounded; the tools only need
//! 64-bit LUT inits). Floats are kept as their source text (no tool of the flow produces them).
//! Written instead of serde_json's `preserve_order` feature, which would pull in indexmap (a new crate).

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i128),
    Float(String),
    Str(String),
    Arr(Vec<Value>),
    Obj(Vec<(String, Value)>),
}

impl Value {
    pub fn get(&self, k: &str) -> Option<&Value> {
        match self {
            Value::Obj(o) => o.iter().find(|(a, _)| a == k).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn get_mut(&mut self, k: &str) -> Option<&mut Value> {
        match self {
            Value::Obj(o) => o.iter_mut().find(|(a, _)| a == k).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn has(&self, k: &str) -> bool {
        self.get(k).is_some()
    }
    /// d[k] = v: replace in place or append.
    pub fn set(&mut self, k: &str, v: Value) {
        if let Value::Obj(o) = self {
            if let Some(e) = o.iter_mut().find(|(a, _)| a == k) {
                e.1 = v;
            } else {
                o.push((k.to_string(), v));
            }
        }
    }
    /// d.pop(k)
    pub fn pop(&mut self, k: &str) -> Option<Value> {
        if let Value::Obj(o) = self {
            if let Some(i) = o.iter().position(|(a, _)| a == k) {
                return Some(o.remove(i).1);
            }
        }
        None
    }
    pub fn int(&self) -> Option<i128> {
        match self {
            Value::Int(i) => Some(*i),
            Value::Bool(b) => Some(*b as i128),
            _ => None,
        }
    }
    pub fn str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn arr(&self) -> Option<&Vec<Value>> {
        match self {
            Value::Arr(a) => Some(a),
            _ => None,
        }
    }
    /// Python truthiness.
    pub fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Int(i) => *i != 0,
            Value::Float(f) => f.parse::<f64>().map(|x| x != 0.0).unwrap_or(true),
            Value::Str(s) => !s.is_empty(),
            Value::Arr(a) => !a.is_empty(),
            Value::Obj(o) => !o.is_empty(),
        }
    }
    pub fn from_u128(v: u128) -> Value {
        Value::Int(v as i128)
    }
}

pub fn obj(items: Vec<(&str, Value)>) -> Value {
    Value::Obj(items.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}
pub fn int<T: Into<i128>>(v: T) -> Value {
    Value::Int(v.into())
}
pub fn string(s: &str) -> Value {
    Value::Str(s.to_string())
}

// ---- parser ----
struct P<'a> {
    s: &'a [u8],
    i: usize,
}

pub fn parse(text: &str) -> Result<Value, String> {
    let mut p = P { s: text.as_bytes(), i: 0 };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.i != p.s.len() {
        return Err(p.err("Extra data"));
    }
    Ok(v)
}

impl<'a> P<'a> {
    fn err(&self, m: &str) -> String {
        format!("json.decoder.JSONDecodeError: {m}: char {}", self.i)
    }
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn lit(&mut self, w: &str, v: Value) -> Result<Value, String> {
        if self.s[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            Ok(v)
        } else {
            Err(self.err("Expecting value"))
        }
    }
    fn value(&mut self) -> Result<Value, String> {
        match self.s.get(self.i) {
            None => Err(self.err("Expecting value")),
            Some(b'{') => {
                self.i += 1;
                let mut o: Vec<(String, Value)> = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(Value::Obj(o));
                }
                loop {
                    self.ws();
                    if self.s.get(self.i) != Some(&b'"') {
                        return Err(self.err("Expecting property name enclosed in double quotes"));
                    }
                    let k = self.string()?;
                    self.ws();
                    if self.s.get(self.i) != Some(&b':') {
                        return Err(self.err("Expecting ':' delimiter"));
                    }
                    self.i += 1;
                    self.ws();
                    let v = self.value()?;
                    // duplicate key: Python keeps the first position, the last value
                    if let Some(e) = o.iter_mut().find(|(a, _)| *a == k) {
                        e.1 = v;
                    } else {
                        o.push((k, v));
                    }
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Value::Obj(o));
                        }
                        _ => return Err(self.err("Expecting ',' delimiter")),
                    }
                }
            }
            Some(b'[') => {
                self.i += 1;
                let mut a = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(Value::Arr(a));
                }
                loop {
                    self.ws();
                    a.push(self.value()?);
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Value::Arr(a));
                        }
                        _ => return Err(self.err("Expecting ',' delimiter")),
                    }
                }
            }
            Some(b'"') => Ok(Value::Str(self.string()?)),
            Some(b't') => self.lit("true", Value::Bool(true)),
            Some(b'f') => self.lit("false", Value::Bool(false)),
            Some(b'n') => self.lit("null", Value::Null),
            Some(b'-') | Some(b'0'..=b'9') => {
                let st = self.i;
                if self.s[self.i] == b'-' {
                    self.i += 1;
                }
                let d0 = self.i;
                while self.i < self.s.len() && self.s[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == d0 {
                    self.i = st;
                    return Err(self.err("Expecting value"));
                }
                let mut float = false;
                if self.s.get(self.i) == Some(&b'.') && self.s.get(self.i + 1).map_or(false, |c| c.is_ascii_digit()) {
                    float = true;
                    self.i += 1;
                    while self.i < self.s.len() && self.s[self.i].is_ascii_digit() {
                        self.i += 1;
                    }
                }
                if matches!(self.s.get(self.i), Some(b'e') | Some(b'E')) {
                    let mut j = self.i + 1;
                    if matches!(self.s.get(j), Some(b'+') | Some(b'-')) {
                        j += 1;
                    }
                    if self.s.get(j).map_or(false, |c| c.is_ascii_digit()) {
                        float = true;
                        while j < self.s.len() && self.s[j].is_ascii_digit() {
                            j += 1;
                        }
                        self.i = j;
                    }
                }
                let t = std::str::from_utf8(&self.s[st..self.i]).unwrap();
                if float {
                    Ok(Value::Float(t.to_string()))
                } else {
                    t.parse::<i128>().map(Value::Int).map_err(|_| self.err("integer out of range"))
                }
            }
            _ => Err(self.err("Expecting value")),
        }
    }
    fn hex4(&mut self) -> Result<u32, String> {
        let h = self.s.get(self.i..self.i + 4).and_then(|b| std::str::from_utf8(b).ok()).and_then(|t| u32::from_str_radix(t, 16).ok());
        match h {
            Some(v) => {
                self.i += 4;
                Ok(v)
            }
            None => Err(self.err("Invalid \\uXXXX escape")),
        }
    }
    fn string(&mut self) -> Result<String, String> {
        self.i += 1; // opening quote
        let mut out: Vec<u8> = Vec::new();
        loop {
            let Some(&c) = self.s.get(self.i) else { return Err(self.err("Unterminated string")) };
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).map_err(|_| self.err("invalid utf-8")),
                b'\\' => {
                    let Some(&e) = self.s.get(self.i) else { return Err(self.err("Unterminated string")) };
                    self.i += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let mut cp = self.hex4()?;
                            if (0xD800..0xDC00).contains(&cp) && self.s.get(self.i) == Some(&b'\\') && self.s.get(self.i + 1) == Some(&b'u') {
                                let save = self.i;
                                self.i += 2;
                                let lo = self.hex4()?;
                                if (0xDC00..0xE000).contains(&lo) {
                                    cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                } else {
                                    self.i = save;
                                }
                            }
                            char::from_u32(cp).unwrap_or('\u{fffd}') // lone surrogate: not representable in a Rust String
                        }
                        _ => return Err(self.err("Invalid \\escape")),
                    };
                    let mut b = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut b).as_bytes());
                }
                c if c < 0x20 => return Err(self.err("Invalid control character")),
                c => out.push(c),
            }
        }
    }
}

// ---- writer ----
fn esc(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e && (c as u32) != 0x7f => {
                let mut b = [0u16; 2];
                for u in c.encode_utf16(&mut b) {
                    out.push_str(&format!("\\u{:04x}", u));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// json.dumps(v) (indent None) or json.dumps(v, indent=n).
pub fn dumps(v: &Value, indent: Option<usize>) -> String {
    let mut out = String::new();
    w(v, indent, 0, &mut out);
    out
}

fn w(v: &Value, indent: Option<usize>, lvl: usize, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(i) => out.push_str(&i.to_string()),
        Value::Float(f) => out.push_str(f),
        Value::Str(s) => esc(s, out),
        Value::Arr(a) if a.is_empty() => out.push_str("[]"),
        Value::Obj(o) if o.is_empty() => out.push_str("{}"),
        Value::Arr(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                sep(i, indent, lvl + 1, out);
                w(x, indent, lvl + 1, out);
            }
            close(indent, lvl, out, ']');
        }
        Value::Obj(o) => {
            out.push('{');
            for (i, (k, x)) in o.iter().enumerate() {
                sep(i, indent, lvl + 1, out);
                esc(k, out);
                out.push_str(": ");
                w(x, indent, lvl + 1, out);
            }
            close(indent, lvl, out, '}');
        }
    }
}

fn sep(i: usize, indent: Option<usize>, lvl: usize, out: &mut String) {
    match indent {
        Some(n) => {
            if i > 0 {
                out.push(',');
            }
            out.push('\n');
            out.push_str(&" ".repeat(n * lvl));
        }
        None => {
            if i > 0 {
                out.push_str(", ");
            }
        }
    }
}

fn close(indent: Option<usize>, lvl: usize, out: &mut String, c: char) {
    if let Some(n) = indent {
        out.push('\n');
        out.push_str(&" ".repeat(n * lvl));
    }
    out.push(c);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_python_format() {
        let src = r#"{"b": [1, 2, {"z": null, "a": true}], "a": "x\u00e9\n\"", "e": [], "o": {}}"#;
        let v = parse(src).unwrap();
        // ensure_ascii: é -> \u00e9
        assert_eq!(dumps(&v, None), src);
        let ind = dumps(&v, Some(1));
        assert!(ind.starts_with("{\n \"b\": [\n  1,\n  2,\n  {\n   \"z\": null"));
        assert!(ind.contains("\"e\": [],\n \"o\": {}\n}"));
        assert_eq!(parse(&ind).unwrap(), v);
    }

    #[test]
    fn dict_semantics() {
        let mut v = parse(r#"{"a": 1, "b": 2, "a": 3}"#).unwrap();
        assert_eq!(dumps(&v, None), r#"{"a": 3, "b": 2}"#);
        v.set("a", int(9));
        v.set("c", int(1));
        assert_eq!(v.pop("b"), Some(Value::Int(2)));
        assert_eq!(dumps(&v, None), r#"{"a": 9, "c": 1}"#);
    }

    #[test]
    fn astral_and_bigint() {
        let v = parse(r#"["\ud83d\ude00", 18446744073709551615]"#).unwrap();
        assert_eq!(dumps(&v, None), r#"["\ud83d\ude00", 18446744073709551615]"#);
    }
}
