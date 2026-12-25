//! Tokens. Newlines are significant (one feature per line); a line indented deeper than the
//! statement it follows continues that statement, and newlines inside ( ) [ ] are ignored.

use crate::diag::{Diag, Span};

/// The indent of a `;`: it ends a statement whatever the indents, and starts no line.
pub const SAME_LINE: usize = usize::MAX;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Ident(String),
    /// Number, with a unit word written directly after it (`3 mm`, `30deg`), if any.
    Num(f64, Option<String>),
    Str(String),
    /// A line break; `indent` is the indentation of the next non-blank line.
    Newline { indent: usize },
    Sym(&'static str),
    Eof,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

const SYMS: &[&str] = &["..", "<=", ">=", "==", "!=", "=", "(", ")", "{", "}", "[", "]", ",", ":", ".", "+", "-", "*", "/", "%", "@", "<", ">"];

/// Unit words that bind to a preceding number literal (a few of them; every unit
/// [`crate::units::is_unit`] reads binds, including compounds like `N*mm` and `g/cm3`).
pub const UNITS: &[&str] = &["mm", "cm", "m", "inch", "deg", "rad", "mm2", "cm2", "mm3", "cm3", "ml", "N", "kg", "g", "MPa", "degC", "s", "h"];

pub fn lex(src: &str) -> Result<Vec<Token>, Diag> {
    let b = src.as_bytes();
    let mut i = 0;
    let mut out: Vec<Token> = Vec::new();
    while i < b.len() {
        let c = b[i];
        match c {
            b' ' | b'\t' | b'\r' => i += 1,
            b'\n' => {
                let start = i;
                // Collapse blank and comment-only lines; record the next real line's indent.
                let mut j = i;
                let indent;
                loop {
                    j += 1;
                    let line_start = j;
                    while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
                        j += 1;
                    }
                    let ind = j - line_start;
                    if j < b.len() && b[j] == b'\n' {
                        continue;
                    }
                    if j + 1 < b.len() && b[j] == b'/' && b[j + 1] == b'/' {
                        while j < b.len() && b[j] != b'\n' {
                            j += 1;
                        }
                        if j < b.len() {
                            continue;
                        }
                    }
                    indent = ind;
                    break;
                }
                if !matches!(out.last().map(|t| &t.tok), Some(Tok::Newline { .. }) | None) {
                    out.push(Token { tok: Tok::Newline { indent }, span: Span::new(start, start + 1) });
                } else if let Some(Token { tok: Tok::Newline { indent: ind }, .. }) = out.last_mut() {
                    *ind = indent;
                }
                i = j;
            }
            // `a = box(1, 2, 3); b = …`: a statement ends there, as at the end of a line.
            b';' => {
                if !matches!(out.last().map(|t| &t.tok), Some(Tok::Newline { .. }) | None) {
                    out.push(Token { tok: Tok::Newline { indent: SAME_LINE }, span: Span::new(i, i + 1) });
                }
                i += 1;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'"' => {
                let start = i;
                i += 1;
                let mut s = String::new();
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\n' {
                        return Err(Diag::error("E0001", "string is not closed on this line", Span::new(start, i))
                            .fix("add a closing \""));
                    }
                    let ch = src[i..].chars().next().unwrap();
                    s.push(ch);
                    i += ch.len_utf8();
                }
                if i >= b.len() {
                    return Err(Diag::error("E0001", "string is not closed", Span::new(start, i)).fix("add a closing \""));
                }
                i += 1;
                out.push(Token { tok: Tok::Str(s), span: Span::new(start, i) });
            }
            // `.15`: a number without its nought, where no name or number goes before the dot.
            c if c.is_ascii_digit() || c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit) && !(i > 0 && (b[i - 1].is_ascii_alphanumeric() || matches!(b[i - 1], b'_' | b'.' | b')' | b']'))) => {
                let start = i;
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'_') {
                    i += 1;
                }
                // A '.' followed by a digit is a decimal point; '..' is a range.
                if i + 1 < b.len() && b[i] == b'.' && b[i + 1].is_ascii_digit() {
                    i += 1;
                    while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'_') {
                        i += 1;
                    }
                }
                if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
                    let mut j = i + 1;
                    if j < b.len() && (b[j] == b'-' || b[j] == b'+') {
                        j += 1;
                    }
                    if j < b.len() && b[j].is_ascii_digit() {
                        i = j;
                        while i < b.len() && b[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                }
                let text: String = src[start..i].chars().filter(|&c| c != '_').collect();
                let v: f64 = text.parse().map_err(|_| Diag::error("E0002", "malformed number", Span::new(start, i)))?;
                // Unit directly after the number, optionally after spaces.
                let mut j = i;
                while j < b.len() && b[j] == b' ' {
                    j += 1;
                }
                let ws = j;
                while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                    j += 1;
                }
                // Units joined by `*` and `/` with no spaces are one unit: `N*mm`, `g/cm3`, `m/s2`.
                if crate::units::is_unit_word(&src[ws..j]) {
                    loop {
                        let mut k = j;
                        if k + 1 < b.len() && (b[k] == b'*' || b[k] == b'/') && (b[k + 1].is_ascii_alphanumeric()) {
                            k += 1;
                            let s0 = k;
                            while k < b.len() && (b[k].is_ascii_alphanumeric() || b[k] == b'_') {
                                k += 1;
                            }
                            if crate::units::is_unit_word(&src[s0..k]) && !matches!(&src[s0..k], "degC" | "degF") && crate::units::is_unit(&src[ws..k]) {
                                j = k;
                                continue;
                            }
                        }
                        break;
                    }
                }
                let word = &src[ws..j];
                if ws < j && crate::units::is_unit(word) {
                    out.push(Token { tok: Tok::Num(v, Some(word.to_string())), span: Span::new(start, j) });
                    i = j;
                } else {
                    out.push(Token { tok: Tok::Num(v, None), span: Span::new(start, i) });
                }
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                // Metric screw sizes with a decimal (`M2.5`, `M1.6`, `M20x1.5`, `M2.5x0.45`) are one word.
                let digits = |mut k: usize| {
                    while k < b.len() && b[k].is_ascii_digit() {
                        k += 1;
                    }
                    k
                };
                let number = |k: usize| {
                    let e = digits(k);
                    if e > k && b.get(e) == Some(&b'.') && b.get(e + 1).is_some_and(u8::is_ascii_digit) { digits(e + 1) } else { e }
                };
                if b[start] == b'M' {
                    let size = number(start + 1);
                    let mut e = size;
                    while e > start + 1 && b.get(e) == Some(&b'x') && b.get(e + 1).is_some_and(u8::is_ascii_digit) {
                        e = number(e + 1);
                    }
                    // (Whole: of `M3x5.7mm` the size alone is a word.)
                    if b.get(e).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_') {
                        e = size;
                    }
                    i = i.max(e);
                }
                out.push(Token { tok: Tok::Ident(src[start..i].to_string()), span: Span::new(start, i) });
            }
            _ => {
                let rest = &src[i..];
                if let Some(s) = SYMS.iter().find(|s| rest.starts_with(**s)) {
                    out.push(Token { tok: Tok::Sym(s), span: Span::new(i, i + s.len()) });
                    i += s.len();
                } else {
                    let ch = rest.chars().next().unwrap();
                    let hint = match ch {
                        '#' => "comments start with //",
                        '\'' => "strings use double quotes",
                        '^' => "a power is `pow(x, 3)`; a square also `x * x`",
                        '?' => "one value or the other is `if a > b then 4 else 2`",
                        '|' => "either of two is `a or b`",
                        '&' => "both of two is `a and b`; or two `check` lines",
                        _ => "remove it",
                    };
                    return Err(Diag::error("E0003", format!("unexpected character `{ch}`"), Span::new(i, i + ch.len_utf8())).fix(hint));
                }
            }
        }
    }
    out.push(Token { tok: Tok::Eof, span: Span::new(src.len(), src.len()) });
    Ok(out)
}
