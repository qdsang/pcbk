//! L0: S-expression engine.
//!
//! KiCad's `.kicad_pcb` / `.kicad_sch` are plain S-expressions. We need a
//! parser that round-trips faithfully and a writer that emits byte-stable
//! output (same input -> same bytes), because determinism is the whole point.

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Sexp {
    Atom(String),
    Str(String),
    List(Vec<Sexp>),
}

impl Sexp {
#[allow(dead_code)]
    pub fn atom<S: Into<String>>(s: S) -> Self {
        Sexp::Atom(s.into())
    }
#[allow(dead_code)]
    pub fn string<S: Into<String>>(s: S) -> Self {
        Sexp::Str(s.into())
    }
#[allow(dead_code)]
    pub fn num(v: f64) -> Self {
        Sexp::Atom(fmt_num(v))
    }
#[allow(dead_code)]
    pub fn list(items: Vec<Sexp>) -> Self {
        Sexp::List(items)
    }

    pub fn as_atom(&self) -> Option<&str> {
        match self {
            Sexp::Atom(s) => Some(s.as_str()),
            Sexp::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Sexp]> {
        match self {
            Sexp::List(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        self.as_atom().and_then(|s| s.parse::<f64>().ok())
    }

    /// First atom of a list, e.g. `footprint` for `(footprint "Lib:X" ...)`.
    pub fn head(&self) -> Option<&str> {
        self.as_list()?.first().and_then(|s| s.as_atom())
    }

    /// First direct child list whose head equals `key`.
    pub fn child(&self, key: &str) -> Option<&Sexp> {
        self.as_list()?.iter().find(|s| s.head() == Some(key))
    }

    /// All direct child lists whose head equals `key`.
    pub fn children(&self, key: &str) -> Vec<&Sexp> {
        match self.as_list() {
            Some(v) => v.iter().filter(|s| s.head() == Some(key)).collect(),
            None => Vec::new(),
        }
    }

    /// The n-th scalar argument after the head: `(at 10 20)` -> arg(1) == 10.
    pub fn arg(&self, n: usize) -> Option<&Sexp> {
        self.as_list()?.get(n)
    }

    pub fn arg_f64(&self, n: usize) -> Option<f64> {
        self.arg(n).and_then(|s| s.as_f64())
    }

    pub fn arg_str(&self, n: usize) -> Option<&str> {
        self.arg(n).and_then(|s| s.as_atom())
    }

#[allow(dead_code)]
    pub fn to_string_pretty(&self) -> String {
        let mut out = String::new();
        write_sexp(self, 0, &mut out);
        out
    }
}

/// Format a float the way KiCad does: trim trailing zeros, never emit `-0`.
pub fn fmt_num(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    if v == 0.0 {
        return "0".to_string();
    }
    let mut s = format!("{:.6}", v);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".to_string();
    }
    s
}

#[derive(Debug, Clone)]
pub struct ParseError {
    pub pos: usize,
    pub msg: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "parse error at byte {}: {}", self.pos, self.msg)
    }
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    depth: usize,
}

pub fn parse(src: &str) -> Result<Sexp, ParseError> {
    let mut p = Parser {
        s: src.as_bytes(),
        i: 0,
        depth: 0,
    };
    p.skip_ws();
    let v = p.value()?;
    p.skip_ws();
    if p.i != p.s.len() {
        return Err(ParseError {
            pos: p.i,
            msg: "trailing garbage after top-level expression".into(),
        });
    }
    Ok(v)
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.i < self.s.len() {
            let c = self.s[self.i];
            // whitespace plus a defensive skip of stray NULs / BOM remnants
            if c.is_ascii_whitespace() || c == 0 {
                self.i += 1;
            } else {
                break;
            }
        }
    }

    fn err<T>(&self, msg: &str) -> Result<T, ParseError> {
        Err(ParseError {
            pos: self.i,
            msg: msg.to_string(),
        })
    }

    fn value(&mut self) -> Result<Sexp, ParseError> {
        self.skip_ws();
        if self.i >= self.s.len() {
            return self.err("unexpected end of input");
        }
        match self.s[self.i] {
            b'(' => self.list(),
            b'"' => self.string(),
            b')' => self.err("unexpected ')'"),
            _ => self.atom(),
        }
    }

    fn list(&mut self) -> Result<Sexp, ParseError> {
        self.i += 1; // consume '('
        self.depth += 1;
        if self.depth > 512 {
            return self.err("nesting too deep");
        }
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.i >= self.s.len() {
                return self.err("unterminated list");
            }
            if self.s[self.i] == b')' {
                self.i += 1;
                break;
            }
            items.push(self.value()?);
        }
        self.depth -= 1;
        Ok(Sexp::List(items))
    }

    fn string(&mut self) -> Result<Sexp, ParseError> {
        self.i += 1; // consume '"'
        let mut buf: Vec<u8> = Vec::new();
        while self.i < self.s.len() {
            let c = self.s[self.i];
            self.i += 1;
            match c {
                b'"' => return Ok(Sexp::Str(String::from_utf8_lossy(&buf).into_owned())),
                b'\\' => {
                    if self.i >= self.s.len() {
                        return self.err("dangling escape in string");
                    }
                    let e = self.s[self.i];
                    self.i += 1;
                    match e {
                        b'n' => buf.push(b'\n'),
                        b't' => buf.push(b'\t'),
                        b'r' => buf.push(b'\r'),
                        b'"' => buf.push(b'"'),
                        b'\\' => buf.push(b'\\'),
                        other => {
                            buf.push(b'\\');
                            buf.push(other);
                        }
                    }
                }
                _ => buf.push(c),
            }
        }
        self.err("unterminated string")
    }

    fn atom(&mut self) -> Result<Sexp, ParseError> {
        let start = self.i;
        while self.i < self.s.len() {
            let c = self.s[self.i];
            if c.is_ascii_whitespace() || c == b'(' || c == b')' || c == b'"' {
                break;
            }
            self.i += 1;
        }
        if start == self.i {
            return self.err("empty atom");
        }
        Ok(Sexp::Atom(
            String::from_utf8_lossy(&self.s[start..self.i]).into_owned(),
        ))
    }
}

#[allow(dead_code)]
fn write_sexp(s: &Sexp, indent: usize, out: &mut String) {
    match s {
        Sexp::Atom(a) => out.push_str(a),
        Sexp::Str(t) => {
            out.push('"');
            for ch in t.chars() {
                match ch {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\t' => out.push_str("\\t"),
                    _ => out.push(ch),
                }
            }
            out.push('"');
        }
        Sexp::List(v) => {
            out.push('(');
            let multiline = v.iter().any(|x| matches!(x, Sexp::List(_)));
            for (i, item) in v.iter().enumerate() {
                if i > 0 {
                    if multiline {
                        out.push('\n');
                        for _ in 0..=indent {
                            out.push_str("  ");
                        }
                    } else {
                        out.push(' ');
                    }
                }
                write_sexp(item, indent + 1, out);
            }
            out.push(')');
        }
    }
}