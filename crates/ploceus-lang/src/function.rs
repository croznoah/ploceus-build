//! `let hex(d, h: 5) = polygon(…, h: h)`: a function of your own, a name for something written
//! with other numbers in it each time. A call is what it stands for, with the values given put in
//! where the names are, before the lines are parsed; so it may be anything that can stand there:
//! an outline, a number, a list of points, a shape with where it goes.
//!
//! ```text
//! let hex(d) = polygon(for k in 0..5: [d / 2 * cos(k * 60), d / 2 * sin(k * 60)])
//! let area(w, t: 3) = w * t
//! part nut { body = loft(hex(10), hex(8), h: area(2)) }
//! ```

use crate::diag::{Diag, Span, suggest};
use crate::lexer::{Tok, Token};
use std::collections::HashMap;

/// How deep functions may be made of other functions.
const DEEP: usize = 24;
/// Shapes of the language's own that a function's name may hide (with [`crate::resolve::BUILTINS`]).
const SHAPES: &[&str] = &["path", "polygon", "revolve", "loft", "sweep", "spline", "stroke", "text", "gear", "ellipsoid", "sphere", "cone", "rib", "around", "curve"];
/// The most words all calls may come to.
const MOST: usize = 400_000;

#[derive(Clone)]
struct Function {
    /// Each name, with what it is when a call does not say.
    params: Vec<(String, Option<Vec<Token>>)>,
    body: Vec<Token>,
}

/// Whether a file has a function that those that use it can call.
pub fn any(src: &str) -> bool {
    crate::lexer::lex(src).is_ok_and(|t| (0..t.len()).any(|k| defines(&t, k)))
}

/// Each function a file has: the names in its brackets, and the words it is made of (what those
/// names are when a call does not say, then what it stands for), where they are written.
pub fn written(src: &str) -> Vec<(Vec<String>, Vec<Token>)> {
    let mut all = HashMap::new();
    if crate::lexer::lex(src).is_ok_and(|t| taken(&t, &mut all).is_ok()) {
        let words = |f: Function| {
            let (names, given): (Vec<String>, Vec<_>) = f.params.into_iter().unzip();
            (names, given.into_iter().flatten().flatten().chain(f.body).collect())
        };
        return all.into_values().map(words).collect();
    }
    Vec::new()
}

/// `used`: the files this one uses, whose functions count here too.
pub(crate) fn expand(t: Vec<Token>, used: &[String]) -> Result<Vec<Token>, Diag> {
    // (What is wrong in one of those is said where it is read itself.)
    let mut theirs: HashMap<String, Function> = HashMap::new();
    for t in used.iter().filter_map(|u| crate::lexer::lex(u).ok()) {
        if (0..t.len()).any(|k| defines(&t, k)) {
            let mut own = HashMap::new();
            let _ = taken(&t, &mut own);
            theirs.extend(own);
        }
    }
    if theirs.is_empty() && !(0..t.len()).any(|k| defines(&t, k)) {
        return Ok(t);
    }
    let mut all: HashMap<String, Function> = HashMap::new();
    let rest = taken(&t, &mut all)?;
    if let Some(k) = (0..t.len()).find(|&k| defines(&t, k) && matches!(&t[k + 1].tok, Tok::Ident(n) if theirs.contains_key(n))) {
        let Tok::Ident(name) = &t[k + 1].tok else { unreachable!("matched above") };
        return Err(Diag::error("E0560", format!("there are two functions called `{name}`: a file this one uses has one too"), t[k + 1].span).fix("take this one out, or give it another name"));
    }
    all.extend(theirs);
    let mut out = Vec::with_capacity(rest.len());
    calls(&rest, &all, 0, None, &mut out)?;
    Ok(out)
}

/// The functions in `t` put in `all`, and the words without them.
fn taken(t: &[Token], all: &mut HashMap<String, Function>) -> Result<Vec<Token>, Diag> {
    let mut rest = Vec::with_capacity(t.len());
    let mut k = 0;
    while k < t.len() {
        if !defines(t, k) {
            rest.push(t[k].clone());
            k += 1;
            continue;
        }
        let Tok::Ident(name) = &t[k + 1].tok else { unreachable!("`defines` said so") };
        let at = t[k + 1].span;
        let (params, close) = params(t, k + 2, name)?;
        if t.get(close + 1).map(|x| &x.tok) != Some(&Tok::Sym("=")) {
            return Err(Diag::error("E0101", format!("`let {name}(…)` needs `=` and what it stands for"), at.to(t[close].span)).fix(format!("e.g. `let {name}(d, h: 5) = cylinder(d: d, h: h)`, then `body = {name}(12)`")));
        }
        let end = line_end(t, k, close + 2);
        let body: Vec<Token> = without_breaks(&t[close + 2..end]);
        if body.is_empty() {
            return Err(Diag::error("E0101", format!("`let {name}(…) =` stands for nothing"), at).fix("write what it stands for after the `=`"));
        }
        if all.insert(name.clone(), Function { params, body }).is_some() {
            return Err(Diag::error("E0560", format!("there are two functions called `{name}`"), at).fix("give one another name: a function counts for the whole file"));
        }
        k = end;
    }
    Ok(rest)
}

/// Whether `let name(` starts at `k`.
fn defines(t: &[Token], k: usize) -> bool {
    let first = k == 0 || matches!(t[k - 1].tok, Tok::Newline { .. } | Tok::Sym("{" | "}"));
    first && matches!(&t[k].tok, Tok::Ident(w) if w == "let") && matches!(t.get(k + 1).map(|x| &x.tok), Some(Tok::Ident(_))) && matches!(t.get(k + 2).map(|x| &x.tok), Some(Tok::Sym("(")))
}

/// Where the line that starts at `k` ends, from `j` on: with the deeper lines that carry it on.
fn line_end(t: &[Token], k: usize, j: usize) -> usize {
    let own = (0..k).rev().find_map(|i| if let Tok::Newline { indent } = t[i].tok { Some(indent) } else { None }).unwrap_or(0);
    let mut depth = 0;
    (j..t.len())
        .find(|&i| {
            match t[i].tok {
                Tok::Sym("(" | "[" | "{") => depth += 1,
                Tok::Sym("}") if depth == 0 => return true,
                Tok::Sym(")" | "]" | "}") => depth -= 1,
                Tok::Newline { indent } => return depth == 0 && indent <= own,
                Tok::Eof => return true,
                _ => {}
            }
            false
        })
        .unwrap_or(t.len())
}

/// Without the line breaks that only carry the line on.
fn without_breaks(t: &[Token]) -> Vec<Token> {
    let mut braces = 0;
    t.iter()
        .filter(|x| {
            match x.tok {
                Tok::Sym("{") => braces += 1,
                Tok::Sym("}") => braces -= 1,
                _ => {}
            }
            braces > 0 || !matches!(x.tok, Tok::Newline { .. })
        })
        .cloned()
        .collect()
}

/// What stands between the brackets that open at `k`, split at its commas, and where they close.
fn between(t: &[Token], k: usize) -> Option<(Vec<Vec<Token>>, usize)> {
    let (mut out, mut one, mut depth) = (Vec::new(), Vec::new(), 0);
    for (j, x) in t.iter().enumerate().skip(k) {
        match x.tok {
            Tok::Sym("(" | "[" | "{") => depth += 1,
            Tok::Sym(")" | "]" | "}") => depth -= 1,
            Tok::Eof => return None,
            _ => {}
        }
        let end = depth == 0;
        if j == k {
            continue;
        }
        if end || depth == 1 && x.tok == Tok::Sym(",") {
            if !one.is_empty() {
                out.push(std::mem::take(&mut one));
            }
            if end {
                return Some((out, j));
            }
        } else if !(depth == 1 && matches!(x.tok, Tok::Newline { .. })) {
            one.push(x.clone());
        }
    }
    None
}

/// `name: …`, `name = …`: the name, and what follows it.
fn labelled(t: &[Token]) -> Option<(&str, &[Token])> {
    match t {
        [Token { tok: Tok::Ident(n), .. }, Token { tok: Tok::Sym(":" | "="), .. }, rest @ ..] => Some((n, rest)),
        _ => None,
    }
}

#[allow(clippy::type_complexity)]
fn params(t: &[Token], k: usize, name: &str) -> Result<(Vec<(String, Option<Vec<Token>>)>, usize), Diag> {
    let eg = format!("e.g. `let {name}(d, h: 5) = cylinder(d: d, h: h)`: names, some with what they are when a call does not say");
    let Some((items, close)) = between(t, k) else {
        return Err(Diag::error("E0101", format!("the brackets of `let {name}(` are not closed"), t[k].span).fix(eg));
    };
    let mut out: Vec<(String, Option<Vec<Token>>)> = Vec::new();
    for it in items {
        let (n, default) = match (labelled(&it), &it[..]) {
            (Some((n, v)), _) if !v.is_empty() => (n.to_string(), Some(v.to_vec())),
            (None, [Token { tok: Tok::Ident(n), .. }]) => (n.clone(), None),
            _ => return Err(Diag::error("E0101", format!("`let {name}(…)` takes names in its brackets"), it[0].span).fix(eg)),
        };
        if out.iter().any(|p| p.0 == n) {
            return Err(Diag::error("E0560", format!("`{n}` is twice in the brackets of `{name}`"), it[0].span));
        }
        out.push((n, default));
    }
    Ok((out, close))
}

/// Whether what is put in somewhere needs brackets of its own: a sum, a product.
fn sums(t: &[Token]) -> bool {
    // (A direction, `-x`, is one word.)
    if matches!(t, [Token { tok: Tok::Sym("+" | "-"), .. }, Token { tok: Tok::Ident(_) | Tok::Num(..), .. }]) {
        return matches!(&t[1].tok, Tok::Num(..));
    }
    let mut depth = 0;
    t.iter().any(|x| {
        match x.tok {
            Tok::Sym("(" | "[" | "{") => depth += 1,
            Tok::Sym(")" | "]" | "}") => depth -= 1,
            // (Words of its own line, `at {…}`, `along -y`: not a value.)
            _ => {}
        }
        depth == 0 && matches!(x.tok, Tok::Sym("+" | "-" | "*" | "/" | "%"))
    })
}

/// Whether it is a value and not a shape with where it goes (`box(…) at {…} along -y`).
fn value(t: &[Token]) -> bool {
    let mut depth = 0;
    !t.windows(2).any(|w| {
        match w[0].tok {
            Tok::Sym("(" | "[" | "{") => depth += 1,
            Tok::Sym(")" | "]" | "}") => depth -= 1,
            _ => {}
        }
        depth == 0 && !matches!(w[0].tok, Tok::Sym("(" | "[" | "{" | "+" | "-" | "*" | "/" | "%")) && matches!(w[1].tok, Tok::Ident(_))
    })
}

/// Whether it is one call and nothing else: `polygon([0, 0], …)`, with no height of its own.
fn one_shape(t: &[Token]) -> bool {
    matches!(t.first().map(|x| &x.tok), Some(Tok::Ident(_)))
        && t.get(1).is_some_and(|x| x.tok == Tok::Sym("("))
        && between(t, 1).is_some_and(|(given, close)| close + 1 == t.len() && !given.is_empty() && !given.iter().any(|g| labelled(g).is_some_and(|l| l.0 == "h")))
}

/// `t` with every call as what it stands for. `at`: where the call round it is.
fn calls(t: &[Token], all: &HashMap<String, Function>, deep: usize, at: Option<Span>, out: &mut Vec<Token>) -> Result<(), Diag> {
    let mut k = 0;
    while k < t.len() {
        let is_call = matches!(t.get(k + 1).map(|x| &x.tok), Some(Tok::Sym("("))) && (k == 0 || t[k - 1].tok != Tok::Sym("."));
        if let Tok::Str(s) = &t[k].tok
            && s.contains('{')
        {
            out.push(Token { tok: Tok::Str(in_text(s, all, deep)?), span: t[k].span });
            k += 1;
            continue;
        }
        let Some((name, f)) = (if let Tok::Ident(n) = &t[k].tok { all.get_key_value(n) } else { None }).filter(|_| is_call) else {
            out.push(t[k].clone());
            k += 1;
            continue;
        };
        let Some((given, close)) = between(t, k + 1) else {
            return Err(Diag::error("E0101", format!("the brackets of `{name}(` are not closed"), at.unwrap_or(t[k].span)));
        };
        let here = at.unwrap_or(t[k].span.to(t[close].span));
        if deep > DEEP || out.len() > MOST {
            return Err(Diag::error("E0560", format!("`{name}` is made of itself, without an end"), here).fix("a function may use other functions, not itself (nor a built-in shape by its own name: call it something else)"));
        }
        let names = || {
            let names = f.params.iter().map(|p| p.0.as_str()).collect::<Vec<_>>().join(", ");
            // (`let path(a) = …` takes the place of the language's own `path`.)
            let hides = if crate::resolve::BUILTINS.iter().chain(SHAPES).any(|b| b == name) { format!(". This is your own `let {name}(…)`, which hides the language's `{name}`: give yours another name if you meant that one") } else { String::new() };
            format!("{names}{hides}")
        };
        let mut values: Vec<Option<Vec<Token>>> = vec![None; f.params.len()];
        // `leaf(2, h: 3)` of an outline: how high it goes, handed on to the shape it is.
        let mut high: Option<Vec<Token>> = None;
        for (i, g) in given.iter().enumerate() {
            let label = if let Some((n, v)) = labelled(g) { Some((n, v)) } else { None };
            let (at_param, v) = match label {
                Some((n, v)) => match f.params.iter().position(|p| p.0 == n) {
                    Some(p) => (p, v),
                    None if n == "h" && high.is_none() && one_shape(&f.body) => {
                        let mut own = Vec::new();
                        calls(v, all, deep + 1, at, &mut own)?;
                        high = Some(own);
                        continue;
                    }
                    None => {
                        let near = suggest(n, f.params.iter().map(|p| p.0.as_str()));
                        // (`let ear(h) = spline(…)`: an outline takes these by itself.)
                        let outline = |t: &[Token]| matches!(t.first().map(|x| &x.tok), Some(Tok::Ident(w)) if matches!(w.as_str(), "polygon" | "spline" | "stroke" | "rect" | "circle" | "ellipse"));
                        if n == "grow" && outline(&f.body) {
                            return Err(Diag::error("E0560", format!("`{name}` has no `grow`"), here).fix(format!("an outline named without `({})` takes `grow:`, and `h:` or `depth:`, where it is used: `let {name} = …`", names())));
                        }
                        return Err(Diag::error("E0560", format!("`{name}` has no `{n}`"), here).fix(near.map_or(format!("it takes: {}", names()), |x| format!("did you mean `{x}`?"))));
                    }
                },
                None if i < f.params.len() => (i, &g[..]),
                None => return Err(Diag::error("E0560", format!("`{name}` takes {} value{}, got {}", f.params.len(), if f.params.len() == 1 { "" } else { "s" }, given.len()), here).fix(format!("it takes: {}", names()))),
            };
            if values[at_param].is_some() {
                return Err(Diag::error("E0560", format!("`{}` is given twice", f.params[at_param].0), here));
            }
            // (What is given may hold calls too.)
            let mut own = Vec::new();
            calls(v, all, deep + 1, at, &mut own)?;
            values[at_param] = Some(own);
        }
        let mut put: HashMap<&str, Vec<Token>> = HashMap::new();
        for ((n, default), v) in f.params.iter().zip(values) {
            match v {
                Some(v) => put.insert(n, v),
                // (What it is otherwise may be made of the ones before it.)
                None => match default {
                    Some(d) => {
                        let d = filled(d, &put);
                        put.insert(n, d)
                    }
                    None => return Err(Diag::error("E0560", format!("`{name}` needs `{n}`"), here).fix(format!("it takes: {}", names()))),
                },
            };
        }
        let body: Vec<Token> = filled(&f.body, &put).into_iter().map(|x| Token { tok: x.tok, span: here }).collect();
        let mut inside = Vec::new();
        calls(&body, all, deep + 1, Some(here), &mut inside)?;
        if let Some(h) = high {
            let end = inside.pop();
            inside.extend([Tok::Sym(","), Tok::Ident("h".into()), Tok::Sym(":")].map(|tok| Token { tok, span: here }));
            inside.extend(h);
            inside.extend(end);
        }
        // (`let ease(u) = if … else u`: what follows the call is no part of its `else`.)
        let either = matches!(inside.first().map(|x| &x.tok), Some(Tok::Ident(w)) if w == "if");
        let wrap = either || value(&inside) && sums(&inside);
        if wrap {
            out.push(Token { tok: Tok::Sym("("), span: here });
        }
        out.append(&mut inside);
        if wrap {
            out.push(Token { tok: Tok::Sym(")"), span: here });
        }
        k = close + 1;
    }
    Ok(())
}

/// `text("{force(3)} N")`: the calls in a text's braces as what they stand for.
fn in_text(text: &str, all: &HashMap<String, Function>, deep: usize) -> Result<String, Diag> {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some((before, after)) = rest.split_once('{') {
        let Some((inside, left)) = after.split_once('}') else { break };
        out += before;
        rest = left;
        // (Words that are no value are said where the text is made.)
        let t: Vec<Token> = crate::lexer::lex(inside).unwrap_or_default().into_iter().filter(|x| !matches!(x.tok, Tok::Newline { .. } | Tok::Eof)).collect();
        if !t.windows(2).any(|w| matches!(&w[0].tok, Tok::Ident(n) if all.contains_key(n)) && w[1].tok == Tok::Sym("(")) {
            out += &format!("{{{inside}}}");
            continue;
        }
        let mut made = Vec::new();
        calls(&t, all, deep + 1, None, &mut made)?;
        out += &format!("{{{}}}", words(&made));
    }
    Ok(out + rest)
}

/// `t` as it would be written.
fn words(t: &[Token]) -> String {
    let mut out = String::new();
    let mut after_word = false;
    for x in t {
        let (w, word) = match &x.tok {
            Tok::Ident(w) => (w.clone(), true),
            Tok::Num(v, None) => (v.to_string(), true),
            Tok::Num(v, Some(u)) => (format!("{v} {u}"), true),
            Tok::Str(s) => (format!("\"{s}\""), true),
            Tok::Sym(s) => (s.to_string(), false),
            Tok::Newline { .. } | Tok::Eof => continue,
        };
        if word && after_word {
            out.push(' ');
        }
        out += &w;
        after_word = word;
    }
    out
}

/// `t` with the values in place of the names.
fn filled(t: &[Token], put: &HashMap<&str, Vec<Token>>) -> Vec<Token> {
    let mut out = Vec::with_capacity(t.len());
    for (j, x) in t.iter().enumerate() {
        match &x.tok {
            Tok::Ident(w) if crate::scope::stands(t, j) && put.contains_key(w.as_str()) => {
                let v = &put[w.as_str()];
                let either = matches!(v.first().map(|x| &x.tok), Some(Tok::Ident(w)) if w == "if");
                let wrap = either || v.len() > 1 && value(v) && sums(v);
                if wrap {
                    out.push(Token { tok: Tok::Sym("("), span: x.span });
                }
                out.extend(v.iter().cloned());
                if wrap {
                    out.push(Token { tok: Tok::Sym(")"), span: x.span });
                }
            }
            // `text("{day}")`: the word or number given; the name of a value goes on in its place.
            Tok::Str(s) if s.contains('{') => {
                let mut s = s.clone();
                for (n, v) in put {
                    let said = match &v[..] {
                        [Token { tok: Tok::Str(w), .. }] => w.clone(),
                        [Token { tok: Tok::Num(n, None), .. }] => n.to_string(),
                        [Token { tok: Tok::Ident(w), .. }] => format!("{{{w}}}"),
                        _ => continue,
                    };
                    s = s.replace(&format!("{{{n}}}"), &said);
                }
                out.push(Token { tok: Tok::Str(s), span: x.span });
            }
            _ => out.push(x.clone()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::ast::{File, Item};

    /// The features of a file's parts, without their places in the text.
    fn shapes(src: &str) -> Vec<String> {
        let (f, d): (File, _) = crate::parser::parse(src);
        assert!(d.is_empty(), "{src}: {d:?}");
        let bare = |s: String| {
            let mut out = String::new();
            let mut rest = s.as_str();
            while let Some(i) = rest.find("span: Span {") {
                out += &rest[..i];
                rest = &rest[i + rest[i..].find('}').unwrap() + 1..];
            }
            out + rest
        };
        f.items.iter().filter_map(|i| if let Item::Part(p) = i { Some(p.features.iter().map(|f| bare(format!("{f:?}"))).collect::<Vec<_>>()) } else { None }).flatten().collect()
    }

    #[test]
    fn a_call_is_what_it_stands_for() {
        for (with, without) in [
            ("let peg(d, h: 5) = cylinder(d: d, h: h)\npart p { a = peg(4) }\n", "part p { a = cylinder(d: 4, h: 5) }\n"),
            ("let peg(d, h: 2 * d) = cylinder(d: d, h: h)\npart p { a = peg(h: 9, d: w + 1) }\n", "part p { a = cylinder(d: (w + 1), h: 9) }\n"),
            ("let peg(d, h: 2 * d) = cylinder(d: d, h: h)\npart p { a = peg(3) }\n", "part p { a = cylinder(d: 3, h: (2 * 3)) }\n"),
            ("let half(x) = x / 2\npart p { a = box(half(w + 1), 3 * half(4), h: 1) }\n", "part p { a = box(((w + 1) / 2), 3 * (4 / 2), h: 1) }\n"),
            ("let half(x) = x / 2\nlet sq(x) = rect(half(x), half(half(x)))\npart p { a = sq(8) on q.top }\n", "part p { a = rect((8 / 2), ((8 / 2) / 2)) on q.top }\n"),
            ("part p {\n  let peg(x) = cylinder(d: 3, h: 2) at {x: x, y: 0}\n  a = box(9, 9, h: 1)\n  b = add peg(-3)\n}\n", "part p {\n  a = box(9, 9, h: 1)\n  b = add cylinder(d: 3, h: 2) at {x: (-3), y: 0}\n}\n"),
            ("let tri(a) = polygon([0, 0],\n  [a, 0], [0, a])\nfor i in 1..2 { part p[i] { b = tri(i) } }\n", "for i in 1..2 { part p[i] { b = polygon([0, 0], [i, 0], [0, i]) } }\n"),
            ("let ease(u) = if u < 1 then 1 else 2\npart p { a = box(ease(3) + 9, 2 * ease(if w > 1 then 0 else 4), h: 1) }\n", "part p { a = box((if 3 < 1 then 1 else 2) + 9, 2 * (if (if w > 1 then 0 else 4) < 1 then 1 else 2), h: 1) }\n"),
            ("let tag(w, n: 3) = text(\"{w} {n}\", size: n)\npart p { a = tag(\"no\") }\n", "part p { a = text(\"no 3\", size: 3) }\n"),
        ] {
            assert_eq!(shapes(with), shapes(without), "{with}");
        }
    }

    #[test]
    fn a_wrong_call_says_what_it_takes() {
        for (src, says) in [
            ("let f(d) = d\npart p { a = box(f(), 1) }\n", "needs `d`"),
            ("let f(d) = d\npart p { a = box(f(1, 2), 1) }\n", "takes 1 value, got 2"),
            ("let f(dia) = dia\npart p { a = box(f(dai: 2), 1) }\n", "has no `dai`"),
            ("let f(d) = f(d)\npart p { a = box(f(2), 1) }\n", "made of itself"),
            ("let f(d)\npart p { a = box(1, 1, h: 1) }\n", "needs `=`"),
            ("let f(3) = 3\n", "takes names"),
            ("let f(a) = a\nlet f(b) = b\n", "two functions"),
        ] {
            let d = crate::parser::parse(src).1;
            assert!(d.first().is_some_and(|d| d.message.contains(says)), "{src}: {d:?}");
        }
    }
}
