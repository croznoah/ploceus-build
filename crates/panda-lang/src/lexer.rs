//! Tokens. Newlines are significant (one feature per line); a line indented deeper than the
//! statement it follows continues that statement, and newlines inside ( ) [ ] are ignored.

use crate::diag::{Diag, Span};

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

const SYMS: &[&str] = &["..", "<=", ">=", "==", "!=", "=", "(", ")", "{", "}", "[", "]", ",", ":", ".", "+", "-", "*", "/", "@", "<", ">"];

/// Unit words that bind to a preceding number literal.
pub const UNITS: &[&str] = &["mm", "cm", "m", "inch", "deg", "rad", "mm2", "cm2", "mm3", "cm3", "ml", "N", "kg", "g"];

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
            b'0'..=b'9' => {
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
                let word = &src[ws..j];
                if UNITS.contains(&word) {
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
                // Metric screw sizes with a decimal (`M2.5`, `M1.6`) are one word.
                if b[start] == b'M'
                    && i - start >= 2
                    && b[start + 1..i].iter().all(|c| c.is_ascii_digit())
                    && i + 1 < b.len()
                    && b[i] == b'.'
                    && b[i + 1].is_ascii_digit()
                {
                    i += 1;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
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
                        ';' => "statements end at the end of the line; remove the ;",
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
