//! A `let` written in a part, or in a `for` round lines, belongs to it: two parts can each have
//! their own `let wall = …`, and every pass of a loop its own `let w = …`. Done on the words,
//! before anything is parsed: where a name is written more than once, each owner's gets a name
//! of its own (`wallˑlid`), which is said as it was written ([`plain`]).

use crate::lexer::{Tok, Token};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// Between a name and whose it is. No name can be written with it.
const MARK: char = 'ˑ';

/// The name as it was written.
pub fn written(name: &str) -> &str {
    name.split(MARK).next().unwrap_or(name)
}

/// Whose it is: `lid` of `wallˑlid`, when it is a part's own.
pub fn owner(name: &str) -> Option<&str> {
    name.split_once(MARK).map(|x| x.1)
}

/// A text with every such name as it was written.
pub fn plain(text: &str) -> Cow<'_, str> {
    if !text.contains(MARK) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut skip = false;
    for c in text.chars() {
        if c == MARK {
            skip = true;
        } else if !(skip && (c.is_alphanumeric() || c == '_')) {
            skip = false;
            out.push(c);
        }
    }
    Cow::Owned(out)
}

/// Whether the word at `j` stands for a value: not a field (`p.wall`), nor the name of an
/// argument or a coordinate (`h: 3`).
pub(crate) fn stands(t: &[Token], j: usize) -> bool {
    let before = j.checked_sub(1).map(|k| &t[k].tok);
    if before == Some(&Tok::Sym(".")) {
        return false;
    }
    if !matches!(t.get(j + 1).map(|t| &t.tok), Some(Tok::Sym(":"))) {
        return true;
    }
    // `for i in 0..n: …`, `for p in pts: …`.
    matches!(before, Some(Tok::Sym(".." | "+" | "-" | "*" | "/" | "%"))) || matches!(before, Some(Tok::Ident(w)) if w == "in")
}

/// Whether the word at `j` is a way to go, `along +x`, `print: -y`, though there is an `x` or `y` of its own there.
pub(crate) fn way(t: &[Token], j: usize) -> bool {
    let word = |k: usize| if let Some(Tok::Ident(w)) = t.get(k).map(|t| &t.tok) { w.as_str() } else { "" };
    matches!(word(j), "x" | "y" | "z")
        && j >= 2
        && matches!(t[j - 1].tok, Tok::Sym("+" | "-"))
        && (matches!(word(j - 2), "along" | "toward" | "slide" | "hinge" | "around") || t[j - 2].tok == Tok::Sym("(") && j >= 3 && word(j - 3) == "side" || t[j - 2].tok == Tok::Sym(":") && j >= 3 && word(j - 3) == "print")
}

/// The names of the `let`s in `t[from..to]` (not those with a number, `let w[i] = …`, which are
/// told apart by it), with where each is.
fn lets(t: &[Token], from: usize, to: usize) -> Vec<(String, usize)> {
    (from..to.min(t.len()).saturating_sub(2))
        .filter_map(|k| match (&t[k].tok, &t[k + 1].tok, &t[k + 2].tok) {
            (Tok::Ident(l), Tok::Ident(n), Tok::Sym("=")) if l == "let" => Some((n.clone(), k + 1)),
            _ => None,
        })
        .collect()
}

/// Give the names `own` in `t[from..to]` to `whose`.
fn give(t: &mut [Token], from: usize, to: usize, own: &HashSet<String>, whose: &str) {
    for j in from..to.min(t.len()) {
        if let Tok::Ident(w) = &t[j].tok
            && own.contains(w)
            && stands(t, j)
            && !way(t, j)
        {
            let w = format!("{w}{MARK}{whose}");
            t[j].tok = Tok::Ident(w);
        }
    }
}

/// Each part's own `let`s, where the name is written somewhere else in the file too.
pub(crate) fn parts(t: &mut [Token]) {
    let mut times: HashMap<String, usize> = HashMap::new();
    for w in t.windows(3) {
        if let [Token { tok: Tok::Ident(k), .. }, Token { tok: Tok::Ident(n), .. }, Token { tok: Tok::Sym("="), .. }] = w
            && (k == "let" || k == "param")
        {
            *times.entry(n.clone()).or_default() += 1;
        }
    }
    if times.values().all(|&n| n < 2) {
        return;
    }
    let mut k = 0;
    while k + 1 < t.len() {
        let first = k == 0 || matches!(t[k - 1].tok, Tok::Newline { .. } | Tok::Sym("{" | "}"));
        let (true, Tok::Ident(kw), Tok::Ident(name)) = (first, &t[k].tok, &t[k + 1].tok) else {
            k += 1;
            continue;
        };
        if kw != "part" {
            k += 1;
            continue;
        }
        let name = name.clone();
        let Some(open) = (k + 2..t.len()).take_while(|&j| !matches!(t[j].tok, Tok::Newline { .. } | Tok::Eof)).find(|&j| t[j].tok == Tok::Sym("{")) else {
            k += 2;
            continue;
        };
        let mut depth = 0;
        let close = (open..t.len())
            .find(|&j| {
                match t[j].tok {
                    Tok::Sym("{") => depth += 1,
                    Tok::Sym("}") => depth -= 1,
                    _ => {}
                }
                depth == 0
            })
            .unwrap_or(t.len());
        let own: HashSet<String> = lets(t, open, close).into_iter().map(|x| x.0).filter(|n| times[n] > 1).collect();
        if !own.is_empty() {
            give(t, open, close, &own, &name);
        }
        k = close.max(k + 1);
    }
}

/// `let` names written more than once in a file with loops, and which loop starts where: two
/// loops may each have an `n` of their own.
#[derive(Debug, Default)]
pub(crate) struct Again {
    names: HashSet<String>,
    loops: HashMap<usize, usize>,
}

pub(crate) fn again(t: &[Token], opens: impl Fn(usize) -> bool) -> Again {
    let mut times: HashMap<String, usize> = HashMap::new();
    for (n, _) in lets(t, 0, t.len()) {
        *times.entry(written(&n).to_string()).or_default() += 1;
    }
    times.retain(|_, n| *n > 1);
    if times.is_empty() {
        return Again::default();
    }
    let loops = (0..t.len()).filter(|&k| opens(k)).enumerate().map(|(nth, k)| (t[k].span.start as usize, nth)).collect();
    Again { names: times.into_keys().collect(), loops }
}

/// One pass of a `for` round lines: its `let`s are its own.
pub(crate) fn pass(t: &mut [Token], n: i64, at: crate::Span, again: &Again) {
    let own: HashSet<String> = lets(t, 0, t.len()).into_iter().map(|x| x.0).collect();
    if !own.is_empty() {
        let n = match again.loops.get(&(at.start as usize)) {
            Some(nth) if own.iter().any(|w| again.names.contains(written(w))) => format!("{n}_for{nth}"),
            _ => n.to_string(),
        };
        let end = t.len();
        // (A pass of the loop round this one has marked it already: `wˑ1` is `wˑ1_2` here.)
        for tok in t.iter_mut().take(end) {
            if let Tok::Ident(w) = &tok.tok
                && w.contains(MARK)
                && own.contains(w)
            {
                tok.tok = Tok::Ident(format!("{w}_{n}"));
            }
        }
        let bare: HashSet<String> = own.into_iter().filter(|w| !w.contains(MARK)).collect();
        give(t, 0, end, &bare, &n);
    }
}
