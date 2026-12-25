//! `for i in 1..8 { … }` round whole lines: the lines written once for each number, before they
//! are parsed. A name made in it with the number in brackets (`part blade[i]`, `slot[i] = cut …`)
//! is one name for each: `blade[3]` is the part `blade3`, inside the block and after it. With two
//! counters (`for i in 1..3, j in 1..4`) `hole[i][j]` is `hole1_2`.
//!
//! ```text
//! for i in 1..8 {
//!   part blade[i] material PETG { body = … spin i * 45 }
//! }
//! assembly {
//!   for i in 1..8 { blade[i] hinge at {x: 26 * cos(i * 45), y: 26 * sin(i * 45)} along +z }
//! }
//! ```
//!
//! In quotes, `"{i}"` is the number too, and `"{i * 5}"` what it comes to:
//! `n[i] = cut text("{i}", …) on drum.side(i)`.
//!
//! `for i in 1..8 if i != 3 {` leaves some out.
//!
//! Over a list, with the number (from 1) if two names are given:
//! `for i, day in ["Mon", "Tue"] { part lid[i] { … name = cut text(day) } }`.
//!
//! (A list's `[for i in 0..7: …]` is an expression, and is read later.)

use crate::diag::{Diag, Span};
use crate::lexer::{SAME_LINE, Tok, Token};
use std::collections::{HashMap, HashSet};

/// The most lines a block may come to.
const MOST: usize = 500;

/// What a file knows of the ones it brings in, for its `for` lines.
#[derive(Clone, Debug, Default)]
pub struct Elsewhere {
    /// Names (`wheel3`) that a `for` makes in the files it includes and uses.
    pub made: HashSet<String>,
    /// The files it uses: a `for` may count over their plain numbers and lists, and their
    /// functions can be called.
    pub used: Vec<String>,
}

pub(crate) fn expand(mut tokens: Vec<Token>, there: &Elsewhere) -> Result<Vec<Token>, Diag> {
    let made = &there.made;
    crate::scope::parts(&mut tokens);
    if !(0..tokens.len()).any(|k| opens(&tokens, k)) {
        return Ok(if made.is_empty() { tokens } else { named(tokens, made) });
    }
    let mut consts = Known { nums: HashMap::new(), lists: HashMap::new(), again: std::rc::Rc::default() };
    for t in there.used.iter().filter_map(|u| crate::lexer::lex(u).ok()) {
        let own = consts_of(&t, &consts.nums);
        consts.nums.extend(own);
        consts.lists.extend(lists(&t));
    }
    let own = consts_of(&tokens, &consts.nums);
    consts.nums.extend(own);
    consts.lists.extend(lists(&tokens));
    let tokens = pairs(tokens);
    consts.again = std::rc::Rc::new(crate::scope::again(&tokens, |k| opens(&tokens, k)));
    let mut out = Vec::with_capacity(tokens.len());
    let mut made = made.clone();
    blocks(&tokens, &consts, &mut out, &mut made)?;
    Ok(named(out, &made))
}

/// `for i in 1..3, j in 1..2 {` as `for i in 1..3: for j in 1..2 {`.
fn pairs(mut t: Vec<Token>) -> Vec<Token> {
    let (mut k, mut inside) = (0, 0i32);
    while k < t.len() {
        match t[k].tok {
            Tok::Sym("(" | "[") => inside += 1,
            Tok::Sym(")" | "]") => inside -= 1,
            _ => {}
        }
        if inside == 0 && opens(&t, k) {
            let (mut depth, mut j) = (0i32, k + 3);
            while j < t.len() {
                match t[j].tok {
                    Tok::Sym("(" | "[") => depth += 1,
                    Tok::Sym(")" | "]") => depth -= 1,
                    Tok::Sym("{" | ":") | Tok::Newline { .. } | Tok::Eof if depth == 0 => break,
                    Tok::Sym(",") if depth == 0 && j > k + 2 && matches!(t.get(j + 1).map(|x| &x.tok), Some(Tok::Ident(_))) && matches!(t.get(j + 2).map(|x| &x.tok), Some(Tok::Ident(w)) if w == "in") => {
                        let span = t[j].span;
                        t.splice(j..=j, [Token { tok: Tok::Sym(":"), span }, Token { tok: Tok::Ident("for".into()), span }]);
                        // (Past the next one's name and `in`: there may be a third.)
                        j += 3;
                    }
                    _ => {}
                }
                j += 1;
            }
        }
        k += 1;
    }
    t
}

/// `let n = 8`, `let m = floor((length - 10) / n)`: every value that comes to one plain number,
/// worked out from the ones `known` already and from each other.
fn consts_of(tokens: &[Token], known: &HashMap<String, f64>) -> HashMap<String, f64> {
    let mut lines: Vec<(&str, &[Token])> = Vec::new();
    let mut own = 0;
    for (k, t) in tokens.iter().enumerate() {
        if let Tok::Newline { indent } = t.tok {
            own = indent;
        }
        let [Token { tok: Tok::Ident(kw), .. }, Token { tok: Tok::Ident(n), .. }, Token { tok: Tok::Sym("="), .. }, ..] = &tokens[k..] else { continue };
        if kw != "param" && kw != "let" {
            continue;
        }
        // Up to the end of its line, with the deeper lines that carry it on (`in 1..9`, a
        // param's range, and its words are not part of it).
        let from = k + 3;
        let end = (from..tokens.len())
            .find(|&j| match &tokens[j].tok {
                Tok::Newline { indent } => *indent <= own,
                Tok::Ident(w) => w == "in",
                Tok::Eof | Tok::Str(_) | Tok::Sym("}") => true,
                _ => false,
            })
            .unwrap_or(tokens.len());
        lines.push((n, &tokens[from..end]));
    }
    let mut all = known.clone();
    // (One of its own is not the one of that name outside.)
    lines.iter().for_each(|l| {
        all.remove(l.0);
    });
    let mut consts = HashMap::new();
    loop {
        let before = consts.len();
        lines.retain(|(n, v)| match value(v, &all) {
            Some(v) => {
                all.insert(n.to_string(), v);
                consts.insert(n.to_string(), v);
                false
            }
            None => true,
        });
        if consts.len() == before {
            return consts;
        }
    }
}

/// What is known before the build: the values that are one number, and those that are a list
/// (the words of each item).
struct Known {
    nums: HashMap<String, f64>,
    lists: HashMap<String, Vec<Vec<Token>>>,
    /// The `let` names more than one loop has.
    again: std::rc::Rc<crate::scope::Again>,
}

/// `let days = ["Mon", "Tue"]`: every value written as a list.
fn lists(t: &[Token]) -> HashMap<String, Vec<Vec<Token>>> {
    let mut out = HashMap::new();
    for (k, w) in t.windows(4).enumerate() {
        if let [Token { tok: Tok::Ident(kw), .. }, Token { tok: Tok::Ident(n), .. }, Token { tok: Tok::Sym("="), .. }, Token { tok: Tok::Sym("["), .. }] = w
            && kw == "let"
            && let Some((v, _)) = items(t, k + 3)
        {
            out.insert(n.clone(), v);
        }
    }
    out
}

/// The items of the list that opens at `k`, and where it closes.
fn items(t: &[Token], k: usize) -> Option<(Vec<Vec<Token>>, usize)> {
    let (mut out, mut one, mut depth) = (Vec::new(), Vec::new(), 0);
    for (j, x) in t.iter().enumerate().skip(k) {
        match x.tok {
            Tok::Sym("[" | "(" | "{") => depth += 1,
            Tok::Sym("]" | ")" | "}") => depth -= 1,
            Tok::Eof => return None,
            _ => {}
        }
        if j == k || matches!(x.tok, Tok::Newline { .. }) {
            continue;
        }
        let end = depth == 0;
        if end || depth == 1 && x.tok == Tok::Sym(",") {
            if !one.is_empty() {
                out.push(std::mem::take(&mut one));
            }
            if end {
                return Some((out, j));
            }
            continue;
        }
        one.push(x.clone());
    }
    None
}

/// Whether a block starts at `k`: `for i in` first on its line (or in its braces).
fn opens(t: &[Token], k: usize) -> bool {
    let first = k == 0 || matches!(t[k - 1].tok, Tok::Newline { .. } | Tok::Sym("{") | Tok::Sym("}"));
    let word = |j: usize| if let Some(Tok::Ident(w)) = t.get(j).map(|t| &t.tok) { Some(w.as_str()) } else { None };
    let two = t.get(k + 2).is_some_and(|t| t.tok == Tok::Sym(","));
    first && word(k) == Some("for") && word(k + 1).is_some() && (word(k + 2) == Some("in") || two && word(k + 3).is_some() && word(k + 4) == Some("in"))
}

fn blocks(t: &[Token], known: &Known, out: &mut Vec<Token>, made: &mut HashSet<String>) -> Result<(), Diag> {
    let mut k = 0;
    // (Inside brackets a `for` at the start of a line is an item of the list.)
    let mut inside = 0i32;
    while k < t.len() {
        match t[k].tok {
            Tok::Sym("(" | "[") => inside += 1,
            Tok::Sym(")" | "]") => inside -= 1,
            _ => {}
        }
        if inside > 0 || !opens(t, k) {
            out.push(t[k].clone());
            k += 1;
            continue;
        }
        let start = t[k].span;
        let consts = &known.nums;
        let two = t[k + 2].tok == Tok::Sym(",");
        let Tok::Ident(var) = &t[k + 1].tok else { unreachable!() };
        let from = if two { k + 5 } else { k + 3 };
        let eg = "e.g. `for i in 1..8 {` with the lines to repeat below it and `}` after them, or one line: `for i in 1..8: rib[i] = …`";
        // (`for i in 1..8: rib[i] = …`: one line, after a colon.)
        let Some(open) = (if t.get(from).is_some_and(|x| x.tok == Tok::Sym("[")) { items(t, from).map_or(from, |x| x.1) } else { from }..t.len()).take_while(|&j| !matches!(t[j].tok, Tok::Newline { .. } | Tok::Eof)).find(|&j| matches!(t[j].tok, Tok::Sym("{" | ":"))) else {
            return Err(Diag::error("E0101", "a `for` round lines needs `{` at the end of its line", start).fix(eg));
        };
        // `if i % 5 != 0`: only those of them.
        let only = (from..open).find(|&j| matches!(&t[j].tok, Tok::Ident(w) if w == "if"));
        let when = only.map(|j| &t[j + 1..open]);
        let range = &t[from..only.unwrap_or(open)];
        // Over a list: its items, in place of the second name (or of the only one).
        let over = match range {
            [Token { tok: Tok::Sym("["), .. }, ..] => items(t, from).map(|x| x.0),
            [Token { tok: Tok::Ident(n), .. }] => known.lists.get(n).cloned(),
            _ => None,
        };
        let named = if two && let Tok::Ident(w) = &t[k + 3].tok { w } else { var };
        let dots = range.iter().position(|x| x.tok == Tok::Sym(".."));
        if over.is_none() && (dots.is_none() || two) {
            return Err(Diag::error("E0101", "`for` counts over a range, or goes through a list", t[from].span).fix("e.g. `for i in 1..8 {`, `for i, day in [\"Mon\", \"Tue\"] {` (i is 1, 2), or the name of a `let` written as a list"));
        }
        let whole = |part: &[Token]| {
            value(part, consts).filter(|v| v.fract() == 0.0).ok_or_else(|| {
                let at = part.first().map_or(start, |p| p.span.to(part[part.len() - 1].span));
                Diag::error("E0303", "`for` round lines counts in whole numbers known before the build", at).fix("write the numbers, or a `let` or `param` that comes to one plain whole number: `let n = 8`, `let n = floor((length - 10) / 8)` (no lengths with a unit in it, and nothing measured on a part). Copies of one feature need no such number: `at [for i in 0..n: {x: i * 8, y: 0}]`")
            })
        };
        let (lo, hi) = match (&over, dots) {
            (Some(v), _) => (1, v.len() as i64),
            (None, Some(dots)) => (whole(&range[..dots])? as i64, whole(&range[dots + 1..])? as i64),
            (None, None) => unreachable!("said above"),
        };
        // Its end.
        let mut depth = 0i32;
        let outer = (0..k).rev().find_map(|j| if let Tok::Newline { indent } = t[j].tok { Some(indent) } else { None }).unwrap_or(0);
        let line = t[open].tok == Tok::Sym(":");
        let Some(close) = (open + line as usize..t.len()).find(|&j| {
            if line {
                // (With the deeper lines that carry it on.)
                match t[j].tok {
                    Tok::Sym("{" | "(" | "[") => depth += 1,
                    Tok::Sym("}" | ")" | "]") if depth > 0 => depth -= 1,
                    Tok::Sym("}") | Tok::Eof => return true,
                    Tok::Newline { indent } => return depth == 0 && indent <= outer,
                    _ => {}
                }
                return false;
            }
            match t[j].tok {
                Tok::Sym("{") => depth += 1,
                Tok::Sym("}") => depth -= 1,
                _ => {}
            }
            depth == 0
        // (The line may be all of what an outer one repeats.)
        }).or(line.then_some(t.len())) else {
            return Err(Diag::error("E0105", "this `for` is not closed", start).fix("add `}` after the last line it repeats"));
        };
        let body = &t[open + 1..close];
        // `for h in … { h = cut … }`: the one name for both would be its number.
        if let Some(j) = (0..body.len()).find(|&j| {
            matches!(&body[j].tok, Tok::Ident(w) if w == var || w == named)
                && matches!(body.get(j + 1).map(|x| &x.tok), Some(Tok::Sym("=")))
                && j.checked_sub(1).is_none_or(|b| matches!(body[b].tok, Tok::Newline { .. } | Tok::Sym("{")))
        }) && let Tok::Ident(w) = &body[j].tok
        {
            return Err(Diag::error("E0101", format!("`{w}` is what this `for` counts with, so nothing in it can be called `{w}` too"), body[j].span)
                .fix(format!("another name for one of them, and a number for each copy: `for i in …`, `{w}[i] = …`")));
        }
        let lines = body.iter().filter(|x| matches!(x.tok, Tok::Newline { .. })).count().max(1);
        if hi < lo {
            return Err(Diag::error("E0303", format!("`for {var} in {lo}..{hi}` counts down: nothing is repeated"), start.to(t[open].span)).fix("the first number is the lower one, and both ends count: `1..8` is eight times"));
        }
        let times = (hi - lo + 1) as usize;
        if times * lines > MOST {
            return Err(Diag::error("E0303", format!("`for {var} in {lo}..{hi}` makes {} lines ({times} times {lines}): {MOST} is the most", times * lines), start.to(t[open].span))
                .fix("many copies of one shape are one line, with a list of places: `ticks = add box(0.4, 3, h: 1) on b.top at [for i in 0..100: {x: i * 2, y: 0}]`, and a shape that changes from copy to copy is one outline with `for` in its points"));
        }
        // Lines in a `for` are indented like those round it (a deeper line would carry on the one before).
        let inner = body.iter().find_map(|x| if let Tok::Newline { indent } = x.tok { Some(indent).filter(|i| *i != SAME_LINE) } else { None }).filter(|_| !line).unwrap_or(outer);
        for n in lo..=hi {
            let mut copy: Vec<Token> = Vec::with_capacity(body.len() + 1);
            copy.push(Token { tok: Tok::Newline { indent: outer }, span: start });
            let item: Option<&[Token]> = over.as_ref().map(|v| v[n as usize - 1].as_slice());
            let counted = item.is_none() || two;
            if let Some(when) = when {
                let mut c = consts.clone();
                if counted {
                    c.insert(var.clone(), n as f64);
                }
                if let Some([Token { tok: Tok::Num(v, None), .. }]) = item {
                    c.insert(named.clone(), *v);
                }
                match holds(when, &c) {
                    Some(true) => {}
                    Some(false) => continue,
                    None => {
                        let at = when.first().map_or(start, |p| p.span.to(when[when.len() - 1].span));
                        return Err(Diag::error("E0303", "`if` after a `for` round lines compares whole numbers known before the build", at).fix("e.g. `for i in 1..20 if i % 5 != 0 {`"));
                    }
                }
            }
            for (j, x) in body.iter().enumerate() {
                // Not a field or an argument that happens to have its name.
                let stands = crate::scope::stands(body, j) && !crate::scope::way(body, j);
                if let (Some(it), Tok::Ident(w)) = (item, &x.tok)
                    && w == named
                    && stands
                {
                    // More than one word (`-3`, `2 * r`) keeps to itself.
                    let own = it.len() > 1 && !matches!(it[0].tok, Tok::Sym("[" | "{"));
                    if own {
                        copy.push(Token { tok: Tok::Sym("("), span: x.span });
                    }
                    copy.extend(it.iter().map(|t| Token { tok: t.tok.clone(), span: x.span }));
                    if own {
                        copy.push(Token { tok: Tok::Sym(")"), span: x.span });
                    }
                    continue;
                }
                let tok = match &x.tok {
                    Tok::Ident(w) if counted && w == var && stands => Tok::Num(n as f64, None),
                    // `text("{i}")`: the number in words.
                    Tok::Str(w) if w.contains('{') => {
                        let mut w = w.clone();
                        if counted {
                            w = in_braces(&w, var, &n.to_string());
                        }
                        // (`-45` is two words.)
                        if let Some([Token { tok: Tok::Sym("-"), .. }, Token { tok: Tok::Num(v, None), .. }]) = item {
                            w = in_braces(&w, named, &(-v).to_string());
                        }
                        if let Some([Token { tok, .. }]) = item {
                            let said = match tok {
                                Tok::Str(s) => s.clone(),
                                Tok::Num(v, None) => v.to_string(),
                                _ => String::new(),
                            };
                            // (A param's name in the list, `for i, d in [d_open, 20]`: that param.)
                            if let Tok::Ident(p) = tok {
                                w = in_braces(&w.replace(&format!("{{{named}}}"), &format!("{{{p}}}")), named, p);
                            } else if matches!(tok, Tok::Num(..)) {
                                w = in_braces(&w, named, &said);
                            } else if !said.is_empty() {
                                w = w.replace(&format!("{{{named}}}"), &said);
                            }
                        }
                        Tok::Str(w)
                    }
                    Tok::Newline { indent: SAME_LINE } => Tok::Newline { indent: SAME_LINE },
                    Tok::Newline { indent } => Tok::Newline { indent: (outer + indent).saturating_sub(inner) },
                    t => t.clone(),
                };
                copy.push(Token { tok, span: x.span });
            }
            // Its own `let`s, and what they say about the loops inside it (`let n = i`).
            crate::scope::pass(&mut copy, n, start, &known.again);
            let from = out.len();
            let own = consts_of(&copy, &known.nums);
            if own.is_empty() {
                blocks(&copy, known, out, made)?;
            } else {
                let mut inside = Known { nums: known.nums.clone(), lists: known.lists.clone(), again: known.again.clone() };
                inside.nums.extend(own);
                inside.lists.extend(lists(&copy));
                blocks(&copy, &inside, out, made)?;
            }
            // The names it makes.
            for j in from..out.len() {
                let Tok::Ident(w) = &out[j].tok else { continue };
                if !matches!(out.get(j + 1).map(|t| &t.tok), Some(Tok::Sym("["))) {
                    continue;
                }
                let Some((v, end)) = indices(out, j + 1).pop() else {
                    // `x[i, j] = …`: a name has one number.
                    let named = matches!(&out[j - 1].tok, Tok::Newline { .. }) || matches!(&out[j - 1].tok, Tok::Ident(k) if matches!(k.as_str(), "part" | "let" | "param"));
                    let close = (j + 2..out.len()).take_while(|&e| !matches!(out[e].tok, Tok::Newline { .. } | Tok::Eof | Tok::Sym("[" | "("))).find(|&e| out[e].tok == Tok::Sym("]"));
                    if let (true, Some(end)) = (named, close)
                        && out[j + 2..end].iter().any(|x| x.tok == Tok::Sym(","))
                        && (matches!(&out[j - 1].tok, Tok::Ident(_)) || out.get(end + 1).is_some_and(|x| x.tok == Tok::Sym("=")))
                    {
                        return Err(Diag::error("E0101", format!("`{w}[…, …]` has two numbers: a name takes one"), out[j].span.to(out[end].span))
                            .fix(format!("work one number out of the two: with `for i in 1..3, j in 1..4 {{` it is `{w}[(i - 1) * 4 + j]`, and `{w}5` is then the first of the second row")));
                    }
                    // `up[-2] = …`: said here, or the parser would only miss an `=`.
                    if matches!(out[j - 1].tok, Tok::Newline { .. })
                        && let Some(end) = (j + 2..out.len()).take_while(|&e| !matches!(out[e].tok, Tok::Newline { .. } | Tok::Eof)).find(|&e| out[e].tok == Tok::Sym("]"))
                        && value(&out[j + 2..end], &HashMap::new()).is_some_and(|v| v < 0.0)
                    {
                        return Err(Diag::error("E0303", format!("`{w}[{}]`: the numbers in names are 0 or more", value(&out[j + 2..end], &HashMap::new()).unwrap_or(0.0)), out[j].span.to(out[end].span))
                            .fix("count from 1 and work the place out from it: `for i in 1..5: up[i] = … at {x: (i - 3) * 10}`"));
                    }
                    continue;
                };
                let after_kind = j > 0 && matches!(&out[j - 1].tok, Tok::Ident(k) if matches!(k.as_str(), "part" | "let" | "param"));
                let line = j > 0 && matches!(out[j - 1].tok, Tok::Newline { .. }) && matches!(out.get(end + 1).map(|t| &t.tok), Some(Tok::Sym("=")));
                if after_kind || line {
                    made.insert(format!("{w}{v}"));
                }
            }
        }
        if line {
            k = close;
            if t.get(k).is_some_and(|x| x.tok == Tok::Sym("}")) {
                out.push(Token { tok: Tok::Newline { indent: outer }, span: t[k].span });
            }
            continue;
        }
        if !matches!(t.get(close + 1).map(|t| &t.tok), Some(Tok::Newline { .. } | Tok::Eof)) {
            out.push(Token { tok: Tok::Newline { indent: outer }, span: t[close].span });
        }
        k = close + 1;
    }
    Ok(())
}

/// The number in place of the name in every `{…}` of a text; what is only the number is said.
fn in_braces(text: &str, name: &str, n: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some((before, after)) = rest.split_once('{') {
        let Some((inside, left)) = after.split_once('}') else { break };
        out += before;
        rest = left;
        if inside.trim() == name {
            out += n;
            continue;
        }
        let (mut made, mut word) = (String::new(), String::new());
        for c in inside.chars().chain([' ']) {
            if c.is_alphanumeric() || c == '_' {
                word.push(c);
                continue;
            }
            if word == name && !made.ends_with('.') {
                made += &if n.starts_with('-') { format!("({n})") } else { n.to_string() };
            } else {
                made += &word;
            }
            word.clear();
            made.push(c);
        }
        made.pop();
        out += &format!("{{{made}}}");
    }
    out + rest
}

/// Whether `i % 5 != 0` holds, or several such with `and` and `or` (`and` first).
fn holds(t: &[Token], consts: &HashMap<String, f64>) -> Option<bool> {
    for (word, stops) in [("or", true), ("and", false)] {
        let mut depth = 0;
        let mut at = None;
        for (k, x) in t.iter().enumerate() {
            match &x.tok {
                Tok::Sym("(") => depth += 1,
                Tok::Sym(")") => depth -= 1,
                Tok::Ident(w) if depth == 0 && w == word => {
                    at = Some(k);
                    break;
                }
                _ => {}
            }
        }
        if let Some(k) = at {
            let (a, b) = (holds(&t[..k], consts)?, holds(&t[k + 1..], consts)?);
            return Some(if stops { a || b } else { a && b });
        }
    }
    // (All of it in brackets.)
    if let [Token { tok: Tok::Sym("("), .. }, inner @ .., Token { tok: Tok::Sym(")"), .. }] = t
        && inner.iter().any(|x| matches!(x.tok, Tok::Sym("<" | "<=" | ">" | ">=" | "==" | "!=")))
    {
        return holds(inner, consts);
    }
    let k = t.iter().position(|x| matches!(x.tok, Tok::Sym("<" | "<=" | ">" | ">=" | "==" | "!=")))?;
    let (a, b) = (value(&t[..k], consts)?, value(&t[k + 1..], consts)?);
    let same = (a - b).abs() < 1e-9;
    Some(match t[k].tok {
        Tok::Sym("<") => a < b && !same,
        Tok::Sym("<=") => a < b || same,
        Tok::Sym(">") => a > b && !same,
        Tok::Sym(">=") => a > b || same,
        Tok::Sym("==") => same,
        _ => !same,
    })
}

/// `[3]`, `[2 + 1]` at `k`: the whole number in it and where it ends.
fn index(t: &[Token], k: usize) -> Option<(i64, usize)> {
    if t.get(k)?.tok != Tok::Sym("[") {
        return None;
    }
    let end = (k + 1..t.len()).take_while(|&j| !matches!(t[j].tok, Tok::Newline { .. } | Tok::Eof)).find(|&j| t[j].tok == Tok::Sym("]"))?;
    let v = value(&t[k + 1..end], &HashMap::new()).filter(|v| v.fract() == 0.0 && *v >= 0.0)?;
    Some((v as i64, end))
}

/// `[2]`, `[2][3]`, …: how each stretch from `k` goes on from a name (`2`, `2_3`), shortest first,
/// and where it ends.
fn indices(t: &[Token], k: usize) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    let mut k = k;
    while let Some((v, end)) = index(t, k) {
        out.push((out.last().map_or(v.to_string(), |p| format!("{}_{v}", p.0)), end));
        k = end + 1;
    }
    out
}

/// `blade[3]` as the name `blade3`, wherever a block made one.
fn named(t: Vec<Token>, made: &HashSet<String>) -> Vec<Token> {
    let mut out = Vec::with_capacity(t.len());
    let mut k = 0;
    while k < t.len() {
        if let Tok::Ident(w) = &t[k].tok
            && let Some((v, end)) = indices(&t, k + 1).into_iter().rfind(|(v, _)| made.contains(&format!("{w}{v}")))
        {
            out.push(Token { tok: Tok::Ident(format!("{w}{v}")), span: Span { start: t[k].span.start, end: t[end].span.end } });
            k = end + 1;
            continue;
        }
        out.push(t[k].clone());
        k += 1;
    }
    out
}

/// A sum of products of plain numbers and named ones, or `if … then … else …` of such.
fn value(t: &[Token], consts: &HashMap<String, f64>) -> Option<f64> {
    if let Some(Tok::Ident(w)) = t.first().map(|x| &x.tok)
        && w == "if"
    {
        // (With an `if` inside its `then`, the `else` that is its own.)
        let mut deep = 0;
        let word = |x: &Token| if let Tok::Ident(w) = &x.tok { w.clone() } else { String::new() };
        let then = t.iter().position(|x| word(x) == "then")?;
        let other = (then + 1..t.len()).find(|&k| {
            match word(&t[k]).as_str() {
                "if" => deep += 1,
                "else" if deep == 0 => return true,
                "else" => deep -= 1,
                _ => {}
            }
            false
        })?;
        return if holds(&t[1..then], consts)? { value(&t[then + 1..other], consts) } else { value(&t[other + 1..], consts) };
    }
    fn atom(t: &[Token], k: &mut usize, c: &HashMap<String, f64>) -> Option<f64> {
        let x = &t.get(*k)?.tok;
        *k += 1;
        match x {
            Tok::Num(v, None) => Some(*v),
            Tok::Ident(n) if t.get(*k).is_some_and(|x| x.tok == Tok::Sym("(")) => {
                *k += 1;
                let mut given = vec![sum(t, k, c)?];
                while t.get(*k)?.tok == Tok::Sym(",") {
                    *k += 1;
                    given.push(sum(t, k, c)?);
                }
                (t.get(*k)?.tok == Tok::Sym(")")).then(|| *k += 1)?;
                match (n.as_str(), &given[..]) {
                    ("floor" | "round_down", [x]) => Some((x + 1e-9).floor()),
                    ("ceil" | "round_up", [x]) => Some((x - 1e-9).ceil()),
                    ("abs", [x]) => Some(x.abs()),
                    ("min", v) => v.iter().copied().reduce(f64::min),
                    ("max", v) => v.iter().copied().reduce(f64::max),
                    _ => None,
                }
            }
            Tok::Ident(n) => c.get(n).copied(),
            Tok::Sym("-") => atom(t, k, c).map(|v| -v),
            Tok::Sym("(") => {
                let v = sum(t, k, c)?;
                (t.get(*k)?.tok == Tok::Sym(")")).then(|| *k += 1)?;
                Some(v)
            }
            _ => None,
        }
    }
    fn product(t: &[Token], k: &mut usize, c: &HashMap<String, f64>) -> Option<f64> {
        let mut v = atom(t, k, c)?;
        while let Some(Tok::Sym(s @ ("*" | "/" | "%"))) = t.get(*k).map(|t| &t.tok) {
            *k += 1;
            let w = atom(t, k, c)?;
            v = match *s {
                "*" => v * w,
                "/" => v / w,
                _ => v.rem_euclid(w),
            };
        }
        Some(v)
    }
    fn sum(t: &[Token], k: &mut usize, c: &HashMap<String, f64>) -> Option<f64> {
        let mut v = product(t, k, c)?;
        while let Some(Tok::Sym(s @ ("+" | "-"))) = t.get(*k).map(|t| &t.tok) {
            *k += 1;
            let w = product(t, k, c)?;
            v = if *s == "+" { v + w } else { v - w };
        }
        Some(v)
    }
    let mut k = 0;
    sum(t, &mut k, consts).filter(|_| k == t.len())
}

#[cfg(test)]
mod tests {
    use crate::ast::Item;

    fn parts(src: &str) -> Vec<String> {
        let (f, d) = crate::parser::parse(src);
        assert!(d.is_empty(), "{d:?}");
        f.items.iter().filter_map(|i| if let Item::Part(p) = i { Some(format!("{}:{}", p.name.name, p.features.iter().map(|f| f.name.name.clone()).collect::<Vec<_>>().join(","))) } else { None }).collect()
    }

    #[test]
    fn lines_are_repeated_and_named() {
        let src = "let n = 3\nfor i in 1..n {\n  part b[i] material PETG {\n    body = box(4, 4, h: i)\n    for k in 0..1 {\n      pin[k] = add cylinder(d: 1, h: 2) on body.top at {x: k, y: 0}\n    }\n    tip = fillet pin[1].top.edges 0.2\n  }\n}\npart c { a = box(1, 1, h: 1) }\ncheck gap(b[1], b[2 + 1]) >= 1\n";
        assert_eq!(parts(src), ["b1:body,pin0,pin1,tip", "b2:body,pin0,pin1,tip", "b3:body,pin0,pin1,tip", "c:a"]);
    }

    #[test]
    fn some_are_left_out_and_sums_in_texts_are_filled() {
        assert_eq!(parts("for i in 1..6 if i % 3 != 0 {\n  part b[i] { a = box(1, 1, h: 1) }\n}\nfor i, w in [4, 9] if w > 5: part c[i] { a = box(1, 1, h: 1) }\n"), ["b1:a", "b2:a", "b4:a", "b5:a", "c2:a"]);
        assert_eq!(super::in_braces("{i} of {i * 5} {pi} {a.i}", "i", "3"), "3 of {3 * 5} {pi} {a.i}");
        // `x` is the number here, and still a way to go.
        assert_eq!(parts("part p {\n  for x in 1..2 {\n    a[x] = box(1, 1, h: x) at {x: x} along +x\n  }\n}\n"), ["p:a1,a2"]);
        assert_eq!(crate::parser::parse("for i in 1..6 if w {\n}\n").1[0].code, "E0303");
    }

    #[test]
    fn copies_of_a_feature_keep_their_brackets() {
        let (f, d) = crate::parser::parse("for i in 1..2 {\n  check width(p.posts[i]) >= 3\n}\n");
        assert!(d.is_empty(), "{d:?}");
        assert_eq!(f.items.len(), 2);
    }

    #[test]
    fn a_bad_block_says_what_is_wrong() {
        for (src, code) in [("for i in 1..m {\n}\n", "E0303"), ("for i in 5..1 {\n}\n", "E0303"), ("for i in 1..5 {\n", "E0105"), ("for i in 1..5\n", "E0101")] {
            assert_eq!(crate::parser::parse(src).1[0].code, code, "{src}");
        }
    }
}
