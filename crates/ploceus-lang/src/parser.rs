//! Recursive-descent parser. Collects every error it can (recovering at line boundaries),
//! because an agent fixes all reported problems in one edit.

use crate::ast::*;
use crate::diag::{Diag, Span, suggest};
use crate::lexer::{SAME_LINE, Tok, Token, lex};

/// Words that start a clause after a feature's shape.
pub const CLAUSE_WORDS: &[&str] = &["on", "in", "at", "through", "up_to", "tilt", "spin", "toward", "along", "repeat", "mirror", "draft", "align", "to", "joint", "nut", "hinge", "slide", "range", "with", "follows", "ratio", "continuity", "wrap", "between"];
const ITEM_WORDS: &[&str] = &["design", "use", "include", "param", "let", "part", "component", "catalog", "sketch", "assembly", "motion", "check", "require", "hardware", "weld", "glue", "datum", "tolerance", "finish", "accept", "printer", "variant", "load", "pressure", "torque", "fixed", "rests", "gravity", "loadcase", "heat", "ambient", "fan", "mounted", "drawing", "material", "group"];
/// The fields of a `catalog` besides its table.
pub const CATALOG_FIELDS: &[&str] = &["kind", "words", "group", "hole", "depth", "fit", "hex", "cutout", "corner", "sits", "look", "usual", "example", "note"];
/// Words after a load line's value: where it acts and which way.
/// What a corner's radius is called: `[34, 20, r: 14]`.
const CORNER: &[&str] = &["r", "radius", "fillet"];
/// How an `assembly` block is written.
const GOING: &str = "one line is one step: `assembly { body; make wings \"Wings\" { slide, wing_left, wing_right }; shaft, gear; wings \"From the right.\"; check \"Turn the crank: the wings flap.\" }`";
/// What `(h + 4) mm` calls: no name a design can write.
pub const IN_UNIT: &str = "in unit";
const LOAD_KINDS: &[&str] = &["load", "pressure", "torque", "fixed", "rests", "gravity", "heat", "ambient", "fan", "contact"];
const LOAD_WORDS: &[&str] = &["at", "on", "toward", "around", "cycles", "for", "in", "within", "height", "between"];
/// Words the parser reads that do nothing yet: not offered in fix lines.
const UNBUILT: &[&str] = &["joint"];
/// Words that start a clause only in a `motion` line: the joints beyond hinge and slide
/// (`ball`, `screw … lead 1.5`, `gear pinion`, `belt pulley`, `cam camshaft`, `roller: 4`,
/// `continuous`) and
/// the mates (`mate lid.rim to base.rim`, `align pcb.mount to box.pilots`).
pub const MOTION_WORDS: &[&str] = &["ball", "screw", "lead", "gear", "belt", "cam", "roller", "steps", "mate", "continuous"];

pub use crate::repeat::Elsewhere;

pub fn parse(src: &str) -> (File, Vec<Diag>) {
    parse_at(src, 0)
}

/// Parse a file whose text starts at `base` in a design's spans (a file it uses or includes):
/// every span is offset by `base`, so spans from different files never collide.
pub fn parse_at(src: &str, base: u32) -> (File, Vec<Diag>) {
    parse_knowing(src, base, &Default::default())
}

/// Parse a file that brings in others: `wheel[3]` is a part a `for` makes in one it includes, and
/// a `for` here counts over the numbers and lists of those it uses.
pub fn parse_knowing(src: &str, base: u32, there: &Elsewhere) -> (File, Vec<Diag>) {
    let tokens = match lex(src).and_then(|t| crate::function::expand(t, &there.used)).and_then(|t| crate::repeat::expand(t, there)) {
        Ok(mut t) => {
            if base > 0 {
                for tok in &mut t {
                    tok.span = Span { start: tok.span.start + base, end: tok.span.end + base };
                }
            }
            t
        }
        Err(mut d) => {
            d.span = Span { start: d.span.start + base, end: d.span.end + base };
            return (File { items: vec![] }, vec![d]);
        }
    };
    let mut p = Parser { src: src.to_string(), base, t: tokens, pos: 0, depth: 0, stmt_indent: 0, lets: vec![], diags: vec![], in_motion: false, in_hardware: false, part_name: String::new(), accepts: vec![], said_inside: vec![], closed: None };
    let mut items = p.file();
    items.append(&mut p.accepts);
    (File { items: values_first(items) }, p.diags)
}

/// A `let` that is used before it is written is moved up to where it is needed, when all it is
/// made of is params and other `let`s: values have no order of their own.
fn values_first(items: Vec<Item>) -> Vec<Item> {
    use std::collections::HashMap;
    let named = |it: &Item| match it {
        Item::Let { name, .. } => Some(name.name.clone()),
        Item::Param(p) => Some(p.name.name.clone()),
        _ => None,
    };
    let mut at: HashMap<String, usize> = HashMap::new();
    for (k, it) in items.iter().enumerate() {
        if let Some(n) = named(it) {
            at.entry(n).or_insert(k);
        }
    }
    let uses: Vec<Vec<String>> = items
        .iter()
        .map(|it| {
            let mut out = Vec::new();
            match it {
                Item::Let { value, .. } => names(value, &mut out),
                Item::Param(p) => {
                    names(&p.value, &mut out);
                    p.range.iter().for_each(|(a, b)| {
                        names(a, &mut out);
                        names(b, &mut out);
                    });
                    p.choices.iter().for_each(|c| names(c, &mut out));
                }
                _ => {}
            }
            out
        })
        .collect();
    let other: std::collections::HashSet<&str> = items.iter().filter_map(|it| if let Item::Part(p) = it { Some(p.name.name.as_str()) } else { None }).collect();
    // Item `k` and what it needs, in order; false when it goes round in a circle or needs a part.
    fn bring(k: usize, at: &HashMap<String, usize>, uses: &[Vec<String>], other: &std::collections::HashSet<&str>, done: &[bool], path: &mut Vec<usize>, out: &mut Vec<usize>) -> bool {
        if done[k] || out.contains(&k) {
            return true;
        }
        if path.contains(&k) {
            return false;
        }
        path.push(k);
        let ok = uses[k].iter().all(|n| !other.contains(n.as_str()) && at.get(n).is_none_or(|&j| bring(j, at, uses, other, done, path, out)));
        path.pop();
        if ok {
            out.push(k);
        }
        ok
    }
    // Before the first part, every value that needs no part; before a value, what it needs.
    let first_part = items.iter().position(|it| !matches!(it, Item::Design { .. } | Item::Let { .. } | Item::Param(_) | Item::Settings { .. } | Item::Include { .. } | Item::Use { .. })).unwrap_or(items.len());
    // (What an `include` brings is known only after it.)
    let brought = items[first_part..].iter().any(|it| matches!(it, Item::Include { .. } | Item::Use { .. }));
    let mut done = vec![false; items.len()];
    let mut order: Vec<usize> = Vec::new();
    for k in 0..items.len() {
        let mut early: Vec<usize> = Vec::new();
        if k == first_part && !brought {
            early.extend((k..items.len()).filter(|&j| matches!(items[j], Item::Let { .. })));
        }
        if !done[k] {
            early.extend(uses[k].iter().filter_map(|n| at.get(n).copied()).filter(|&j| j > k));
        }
        for j in early {
            let mut first = Vec::new();
            if bring(j, &at, &uses, &other, &done, &mut if k == first_part { Vec::new() } else { vec![k] }, &mut first) {
                for f in first {
                    done[f] = true;
                    order.push(f);
                }
            }
        }
        if !done[k] {
            done[k] = true;
            order.push(k);
        }
    }
    let mut items: Vec<Option<Item>> = items.into_iter().map(Some).collect();
    order.into_iter().filter_map(|k| items[k].take()).collect()
}

/// Every name a feature's line reads.
pub fn feature_uses(f: &Feature) -> Vec<String> {
    let mut out = Vec::new();
    let clauses = match &f.op {
        FeatureOp::Shape { shape, clauses, .. } => {
            names(shape, &mut out);
            clauses
        }
        FeatureOp::Dress { edges, size, clauses, .. } => {
            names(edges, &mut out);
            names(size, &mut out);
            clauses
        }
    };
    clauses.iter().filter_map(|c| c.value.as_ref()).for_each(|v| names(v, &mut out));
    out
}

/// Every name an expression reads.
fn names(e: &Expr, out: &mut Vec<String>) {
    match &e.kind {
        ExprKind::Name(n) => out.push(n.clone()),
        ExprKind::Field { base, .. } => names(base, out),
        ExprKind::Call { args, .. } => args.iter().for_each(|a| names(&a.value, out)),
        ExprKind::Index { base, index } => {
            names(base, out);
            names(index, out);
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            names(lhs, out);
            names(rhs, out);
        }
        ExprKind::Neg(x) => names(x, out),
        ExprKind::Range { lo, hi } => {
            names(lo, out);
            names(hi, out);
        }
        ExprKind::Record(fs) => fs.iter().for_each(|f| names(&f.1, out)),
        ExprKind::List(xs) => xs.iter().for_each(|x| names(x, out)),
        ExprKind::For { var, lo, hi, body } => {
            names(lo, out);
            if let Some(h) = hi {
                names(h, out);
            }
            let mut inner = Vec::new();
            names(body, &mut inner);
            out.extend(inner.into_iter().filter(|n| *n != var.name));
        }
        ExprKind::Words(w) => out.extend(w.iter().cloned()),
        ExprKind::Num { .. } | ExprKind::Str(_) | ExprKind::Bool(_) => {}
    }
}

struct Parser {
    /// The text, for words made of several tokens (`608-2RS`), and where its spans start.
    src: String,
    base: u32,
    t: Vec<Token>,
    pos: usize,
    /// Nesting of ( and [: newlines inside are ignored.
    depth: usize,
    /// Indentation of the statement being parsed: deeper lines continue it.
    stmt_indent: usize,
    diags: Vec<Diag>,
    /// The part whose block ended last.
    closed: Option<String>,
    /// Inside a `motion` block: its own clause words count too (`MOTION_WORDS`).
    in_motion: bool,
    /// In a `hardware` line, where `washer:` is a clause.
    in_hardware: bool,
    /// The part whose features are being read (for fix lines that name it).
    part_name: String,
    /// `accept` lines written inside parts: lines of the design, naming the part.
    accepts: Vec<Item>,
    /// What lines in the braces of the part being read say of it (`print: -y`).
    said_inside: Vec<(Ident, Option<Ident>)>,
    /// `let` lines written inside parts: values of the design, given before the part.
    lets: Vec<Item>,
}

type PResult<T> = Result<T, Diag>;

/// `if when then yes else no`.
fn either(when: Expr, yes: Expr, no: Expr) -> Expr {
    let span = when.span.to(yes.span).to(no.span);
    let args = [when, yes, no].into_iter().map(|value| Arg { name: None, value }).collect();
    Expr { kind: ExprKind::Call { callee: Box::new(Expr { kind: ExprKind::Name("if".into()), span }), args }, span }
}

/// The number a `for` round `at` counts with (`i` of `for i in 1..3 { …`, `for i, w in wells { …`),
/// and whether it has one: `for w in wells` has only the item.
fn looped(src: &str, at: usize) -> Option<(String, bool)> {
    let head = src.get(..at)?;
    let mut open = 0;
    for (k, c) in head.char_indices().rev() {
        match c {
            '}' => open += 1,
            '{' if open > 0 => open -= 1,
            '{' => {
                let line = head[..k].rsplit(['\n', '{', '}']).next().unwrap_or("").trim();
                if let Some((names, over)) = line.strip_prefix("for ").and_then(|r| r.split_once(" in ")) {
                    let first = names.split(',').next().unwrap_or("").trim().to_string();
                    return Some((first, names.contains(',') || over.contains("..")));
                }
            }
            _ => {}
        }
    }
    None
}

/// For an operation written without a name (`fillet body.top.edges 2`): the line to write.
fn named_line(op: &str) -> Option<String> {
    let name = match op {
        "fillet" => "soft",
        "chamfer" => "bevel",
        "shell" => "hollow",
        "cut" => "opening",
        "add" | "intersect" => "more",
        _ => return None,
    };
    Some(format!("a line of its own starts with a name: `{name} = {op} …`"))
}

/// What to write for `if … { … }` round lines.
const NO_IF: &str = "`if` picks a value, not lines: `h: if i == 2 then 10 else 4`, `at [for k in 1..4 if k != 2: {x: 10*k}]`. Lines are made or left out with `for`: `for i in 1..1 if on > 0 { … }` makes them once or not at all";

impl Parser {
    // ---- token access ----

    /// Does the newline at `i` only carry the statement on to a deeper line? A deeper line that
    /// can only be a new statement (`name = …`, `accept W0752 …`) starts one all the same.
    fn carries_on(&self, i: usize, indent: usize) -> bool {
        let starts = match (self.t.get(i + 1).map(|t| &t.tok), self.t.get(i + 2).map(|t| &t.tok)) {
            (Some(Tok::Ident(_)), Some(Tok::Sym("="))) => true,
            (Some(Tok::Ident(w)), Some(Tok::Ident(_))) => w == "accept",
            _ => false,
        };
        self.depth > 0 || (indent != SAME_LINE && indent > self.stmt_indent && !starts)
    }
    fn skip_continuations(&mut self) {
        while let Tok::Newline { indent } = self.t[self.pos].tok {
            if self.carries_on(self.pos, indent) {
                self.pos += 1;
            } else {
                break;
            }
        }
    }
    fn peek(&mut self) -> &Tok {
        self.skip_continuations();
        &self.t[self.pos].tok
    }
    fn span(&mut self) -> Span {
        self.skip_continuations();
        self.t[self.pos].span
    }
    fn prev_span(&self) -> Span {
        self.t[self.pos.saturating_sub(1)].span
    }
    /// Token after the next one (continuations skipped).
    fn peek2(&mut self) -> Tok {
        self.skip_continuations();
        let mut i = self.pos + 1;
        while let Tok::Newline { indent } = self.t[i].tok {
            if self.carries_on(i, indent) {
                i += 1;
            } else {
                break;
            }
        }
        self.t[i].tok.clone()
    }
    fn bump(&mut self) -> Token {
        self.skip_continuations();
        let t = self.t[self.pos].clone();
        if !matches!(t.tok, Tok::Eof) {
            self.pos += 1;
        }
        t
    }
    fn is_sym(&mut self, s: &str) -> bool {
        matches!(self.peek(), Tok::Sym(x) if *x == s)
    }
    fn eat_word(&mut self, w: &str) -> bool {
        let is = self.is_word(w);
        if is {
            self.bump();
        }
        is
    }

    fn is_word(&mut self, w: &str) -> bool {
        matches!(self.peek(), Tok::Ident(x) if x == w)
    }
    fn eat_sym(&mut self, s: &str) -> bool {
        if self.is_sym(s) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn expect_sym(&mut self, s: &str, ctx: &str) -> PResult<Span> {
        if self.is_sym(s) {
            Ok(self.bump().span)
        } else {
            let d = self.unexpected(&format!("`{s}` {ctx}"));
            Err(match s {
                ")" | "]" | "}" => d.fix(format!("write `{s}` before this")),
                _ => d,
            })
        }
    }
    fn ident(&mut self, what: &str) -> PResult<Ident> {
        match self.peek().clone() {
            Tok::Ident(name) => {
                let span = self.bump().span;
                Ok(Ident { name, span })
            }
            _ => Err(self.unexpected(what)),
        }
    }
    fn unexpected(&mut self, expected: &str) -> Diag {
        let span = self.span();
        let found = describe(self.peek());
        Diag::error("E0101", format!("expected {expected}, found {found}"), span)
    }
    fn at_line_end(&mut self) -> bool {
        matches!(self.peek(), Tok::Newline { .. } | Tok::Eof) || (self.is_sym("}") && self.brace_closes_block())
    }
    /// A `}` closes a block only when nothing follows it on its line; otherwise it is a stray
    /// bracket inside a statement (`at {x: 1}} through`).
    fn brace_closes_block(&self) -> bool {
        matches!(self.t.get(self.pos + 1).map(|t| &t.tok), None | Some(Tok::Newline { .. } | Tok::Eof))
    }
    /// Consume line terminators at statement level and set the next statement's indent.
    fn skip_newlines(&mut self) {
        while let Tok::Newline { indent } = self.t[self.pos].tok {
            if indent != SAME_LINE {
                self.stmt_indent = indent;
            }
            self.pos += 1;
        }
    }
    /// The unit that starts at the word `w` here with what follows it (`N*mm`), and how many tokens
    /// that is.
    fn whole_unit(&self, w: String) -> (String, usize) {
        let (mut u, mut n) = (w, 1);
        while let (Some(Tok::Sym(op @ ("*" | "/"))), Some(Tok::Ident(v))) = (self.t.get(self.pos + n).map(|t| &t.tok), self.t.get(self.pos + n + 1).map(|t| &t.tok)) {
            let more = format!("{u}{op}{v}");
            if !crate::units::is_unit(&more) {
                break;
            }
            (u, n) = (more, n + 2);
        }
        (u, n)
    }
    /// `e` in the unit `w` that stands behind it: `(h + 4) mm`, `heat watts W`.
    fn in_unit(&mut self, e: Expr, w: String) -> Expr {
        let (w, tokens) = self.whole_unit(w);
        let mut at = self.bump().span;
        for _ in 1..tokens {
            at = at.to(self.bump().span);
        }
        let span = e.span.to(at);
        let args = vec![Arg { name: None, value: e }, Arg { name: None, value: Expr { kind: ExprKind::Str(w), span: at } }];
        Expr { kind: ExprKind::Call { callee: Box::new(Expr { kind: ExprKind::Name(IN_UNIT.into()), span: at }), args }, span }
    }
    fn end_statement(&mut self, what: &str) -> PResult<()> {
        if self.at_line_end() {
            Ok(())
        } else {
            let span = self.span();
            let found = describe(self.peek());
            if let Tok::Sym(b @ (")" | "]" | "}")) = self.peek() {
                let open = match *b { ")" => "(", "]" => "[", _ => "{" };
                return Err(Diag::error("E0102", format!("`{b}` has no matching `{open}`"), span).fix(format!("remove this `{b}`, or add the missing `{open}`")));
            }
            // `<= (a + b) mm`: a unit belongs to a number.
            if let Tok::Ident(u) = self.peek().clone()
                && crate::units::is_unit(&u)
            {
                // (`(torque) N*mm`: all of it.)
                let u = self.whole_unit(u).0;
                return Err(Diag::error("E0102", format!("unexpected {found} after {what}"), span).fix(format!("a unit goes right behind a number or a bracket (`(a + b) mm`), not behind a name: leave `{u}` out where the value has its unit already (a plain length is in mm), or write `(…) {u}`")));
            }
            // `check min_wall(box) >= 2 "why"`
            if let Tok::Str(_) = self.peek()
                && matches!(what, "this item" | "this load line")
            {
                return Err(Diag::error("E0102", format!("unexpected {found} after {what}"), span).fix("no text goes here: put the reason in a comment (`// …`) at the end of the line"));
            }
            Err(Diag::error("E0102", format!("unexpected {found} after {what}"), span)
                .fix("put each feature or item on its own line, and continuation lines indented deeper"))
        }
    }
    /// Skip the rest of a broken statement.
    /// Brackets opened on the broken line are skipped whole, so a record's `}` is not taken for
    /// the end of the part (which would turn every later line into a false error).
    fn recover(&mut self) {
        self.depth = 0;
        let mut nest = 0usize;
        loop {
            match self.t[self.pos].tok {
                Tok::Eof => break,
                Tok::Newline { indent } if nest == 0 && !self.carries_on(self.pos, indent) => break,
                // A bracket never closed: the next line that begins a feature (`name = `) is
                // read as one, so one slip is one error.
                Tok::Newline { .. } if matches!((self.t.get(self.pos + 1).map(|t| &t.tok), self.t.get(self.pos + 2).map(|t| &t.tok)), (Some(Tok::Ident(_)), Some(Tok::Sym("=")))) => break,
                Tok::Sym("(" | "[" | "{") => {
                    nest += 1;
                    self.pos += 1;
                }
                Tok::Sym(")" | "]") => {
                    nest = nest.saturating_sub(1);
                    self.pos += 1;
                }
                Tok::Sym("}") if nest == 0 && self.brace_closes_block() => break,
                Tok::Sym("}") if nest == 0 => self.pos += 1,
                Tok::Sym("}") => {
                    nest -= 1;
                    self.pos += 1;
                }
                _ => self.pos += 1,
            }
        }
    }

    // ---- items ----

    fn file(&mut self) -> Vec<Item> {
        let mut items = Vec::new();
        loop {
            self.skip_newlines();
            if matches!(self.t[self.pos].tok, Tok::Eof) {
                break;
            }
            match self.item() {
                Ok(item) => {
                    items.append(&mut self.lets);
                    items.push(item);
                }
                Err(d) => {
                    self.diags.push(d);
                    self.recover();
                    if matches!(self.t[self.pos].tok, Tok::Sym("}")) {
                        self.pos += 1;
                    }
                }
            }
        }
        items
    }

    fn item(&mut self) -> PResult<Item> {
        let start = self.span();
        let kw = match self.peek().clone() {
            Tok::Ident(w) => w,
            t => {
                let extra = matches!(t, Tok::Sym("}"));
                let d = self.unexpected("an item (design, param, let, part, motion, assembly, check, require, hardware)");
                return Err(if extra { d.fix("nothing is open here: remove this `}`, or the earlier one that closed the block too soon") } else { d });
            }
        };
        let item = match kw.as_str() {
            "design" => {
                self.bump();
                let name = self.ident("a design name")?;
                let title = self.opt_str();
                Item::Design { name, title, span: start.to(self.prev_span()) }
            }
            "param" => Item::Param(self.param()?),
            "let" => {
                self.bump();
                let name = self.ident("a name")?;
                self.expect_sym("=", "after the name")?;
                let value = self.expr()?;
                Item::Let { name, value, span: start.to(self.prev_span()) }
            }
            "part" => {
                let p = self.part()?;
                self.closed = Some(p.name.name.clone());
                Item::Part(p)
            }
            // `reference phone { … }` is `part phone reference { … }`, and so with `bought`.
            w @ ("reference" | "bought") if matches!(self.peek2(), Tok::Ident(_)) => {
                let kw = Ident { name: w.into(), span: self.span() };
                let mut p = self.part()?;
                p.modifiers.insert(0, (kw, None));
                Item::Part(p)
            }
            "component" => Item::Component(self.component()?),
            "catalog" => Item::Component(self.catalog()?),
            "sketch" => self.sketch()?,
            "use" => {
                self.bump();
                let Some(path) = self.opt_str() else {
                    return Err(self.unexpected("a file name in quotes, e.g. use \"lib/fasteners.weave\""));
                };
                Item::Use { path, span: start.to(self.prev_span()) }
            }
            "include" => self.include()?,
            "motion" => self.motion()?,
            "assembly" => self.assembly()?,
            "check" | "require" => {
                self.bump();
                let expr = self.expr()?;
                let source = self.opt_source()?;
                let span = start.to(self.prev_span());
                if kw == "check" { Item::Check { expr, source, span } } else { Item::Require { expr, source, span } }
            }
            "hardware" => self.hardware()?,
            "weld" => self.weld()?,
            "glue" => self.glue()?,
            "datum" | "tolerance" | "finish" => self.precise()?,
            "accept" => self.accept()?,
            "group" => Item::Group(self.group()?),
            "printer" | "variant" => self.settings()?,
            // `material walnut { … }`, `material my_alloy from al6061 { yield: 310 MPa }`.
            "material" if matches!(self.peek2(), Tok::Ident(_) | Tok::Str(_)) => self.settings()?,
            // `heat`, `ambient` and `fan` are the thermal and airflow lines (ploceus-eval `sim`).
            "load" | "pressure" | "torque" | "fixed" | "rests" | "gravity" | "heat" | "ambient" | "fan" | "contact" => {
                let line = self.load_line()?;
                Item::Loads { case: None, span: line.span, lines: vec![line] }
            }
            "loadcase" => self.load_case()?,
            // `drawing inch`: what its drawings and flat patterns are written in.
            "drawing" => {
                let kw = self.ident("drawing")?;
                if self.is_word("in") {
                    self.bump();
                }
                let unit = self.ident("`inch` or `mm`: `drawing inch`")?;
                Item::Settings { kind: kw, name: Some(unit), fields: Vec::new(), span: start.to(self.prev_span()) }
            }
            // `mounted on wall`: nothing stands on a table.
            "mounted" => {
                let kw = self.ident("mounted")?;
                let on = if matches!(self.peek(), Tok::Ident(w) if w == "on" || w == "to" || w == "under") {
                    self.bump();
                    self.ident("what it is mounted on: wall, pole, ceiling, desk …")?
                } else {
                    return Err(self.unexpected("`on`").fix("write `mounted on wall` (or `pole`, `ceiling`, `desk`): nothing is then taken to stand on a table"));
                };
                Item::Settings { kind: kw, name: Some(on), fields: Vec::new(), span: start.to(self.prev_span()) }
            }
            other => {
                let mut d = Diag::error("E0103", format!("`{other}` does not start an item"), start);
                if let Tok::Sym("=") = self.peek2() {
                    d = d.fix(match &self.closed {
                        Some(p) => format!("features go inside a part {{ … }} block, and `{p}`'s has ended above this line: if `{other}` belongs to it, there is a `}}` too many before it; top-level values use `let` or `param`"),
                        None => "features go inside a part { … } block; top-level values use `let` or `param`".to_string(),
                    });
                } else if matches!(other, "fn" | "def" | "function" | "func") {
                    d = d.fix("a function is a `let` with its values in brackets: `let f(y) = 2*y + 1`");
                } else if let Tok::Sym("(") = self.peek2() {
                    d = d.fix(format!("what is to be checked starts with `check`: `check {other}(…)`; a shape is a feature of a part: `part p {{ body = box(…) }}`"));
                } else if let Some(s) = suggest(other, ITEM_WORDS.iter().copied()) {
                    d = d.fix(format!("did you mean `{s}`?"));
                } else {
                    d = d.fix(format!("items start with one of: {} (a part you buy: `part wheel bought {{ … }}`; what the design is for or goes on: `part phone reference {{ … }}`)", ITEM_WORDS.iter().filter(|w| !UNBUILT.contains(w)).copied().collect::<Vec<_>>().join(", ")));
                }
                return Err(d);
            }
        };
        self.end_statement("this item")?;
        Ok(item)
    }

    fn opt_str(&mut self) -> Option<String> {
        if let Tok::Str(s) = self.peek().clone() {
            self.bump();
            Some(s)
        } else {
            None
        }
    }

    fn opt_source(&mut self) -> PResult<Option<String>> {
        if self.eat_sym("@") {
            match self.peek().clone() {
                Tok::Ident(w) => {
                    self.bump();
                    Ok(Some(w))
                }
                Tok::Str(s) => {
                    self.bump();
                    Ok(Some(s))
                }
                _ => Err(self.unexpected("a source after @ (e.g. @user or @\"ISO 4032\")")),
            }
        } else {
            Ok(None)
        }
    }

    fn param(&mut self) -> PResult<Param> {
        let start = self.bump().span;
        let name = self.ident("a parameter name")?;
        self.expect_sym("=", "after the parameter name")?;
        let value = self.additive()?;
        let mut choices = Vec::new();
        let range = if self.is_word("in") {
            self.bump();
            let r = self.expr()?;
            match r.kind {
                ExprKind::Range { lo, hi } => {
                    let (mut lo, mut hi) = (*lo, *hi);
                    // `80 deg in 60..90`: plain numbers are in the unit the value is written in.
                    if let ExprKind::Num { unit: Some(u), .. } = &value.kind
                        && plain(&lo)
                        && plain(&hi)
                    {
                        in_unit(&mut lo, u);
                        in_unit(&mut hi, u);
                    }
                    Some((lo, hi))
                }
                ExprKind::List(mut items) if !items.is_empty() => {
                    if let ExprKind::Num { unit: Some(u), .. } = &value.kind {
                        items.iter_mut().filter(|e| plain(e)).for_each(|e| in_unit(e, u));
                    }
                    choices = items;
                    None
                }
                _ => return Err(Diag::error("E0104", "a parameter range is written lo..hi", r.span).fix("e.g. `in 2..6`, or the only values it may have, `in [9, 15]`")),
            }
        } else {
            None
        };
        // `in 2..5 step 1`: only those values.
        let range = match range {
            Some((lo, hi)) if self.is_word("step") => {
                let at = self.bump().span;
                let mut step = self.expr()?;
                let of = |e: &Expr| match &e.kind {
                    ExprKind::Num { value, unit } => Some((*value, unit.clone())),
                    ExprKind::Neg(of) if let ExprKind::Num { value, unit } = &of.kind => Some((-*value, unit.clone())),
                    _ => None,
                };
                if let (ExprKind::Num { unit: None, .. }, ExprKind::Num { unit: Some(u), .. }) = (&step.kind, &lo.kind) {
                    in_unit(&mut step, u);
                }
                let steps = match (of(&lo), of(&hi), of(&step)) {
                    (Some((a, u)), Some((b, v)), Some((s, w))) if u == v && v == w && s > 0.0 && b > a && (b - a) / s <= 200.0 => {
                        (0..=((b - a) / s + 1e-6).floor() as i64).map(|k| Expr { kind: ExprKind::Num { value: ((a + k as f64 * s) * 1e9).round() / 1e9, unit: u.clone() }, span: lo.span.to(step.span) }).collect::<Vec<_>>()
                    }
                    _ => {
                        return Err(Diag::error("E0104", "a range's `step` goes between plain numbers, 200 of them at most", at).fix("`param n = 3 in 2..5 step 1`; or name the values, `in [2, 3, 5]`"));
                    }
                };
                choices = steps;
                None
            }
            r => r,
        };
        let source = self.opt_source()?;
        if self.is_word("step") || self.is_word("by") {
            return Err(Diag::error("E0102", "`step` stands right behind the range", self.span())
                .fix("`param n = 4 in 2..8 step 2`; or name the only values it may have, `param n = 4 in [2, 4, 8]`"));
        }
        let doc = self.opt_str();
        Ok(Param { name, value, range, choices, source, doc, span: start.to(self.prev_span()) })
    }

    fn part(&mut self) -> PResult<Part> {
        let start = self.bump().span;
        let name = self.ident("a part name")?;
        let mut modifiers = Vec::new();
        let (mut specs, depth) = (Vec::new(), self.depth);
        if let Err(d) = self.modifiers(&name, &mut modifiers, &mut specs, false) {
            // A slip in the part's first line: its features are still read, so that one problem
            // is not followed by one for every line of the part.
            self.depth = depth;
            let open = self.features_open();
            let Some(k) = open else { return Err(d) };
            self.diags.push(d);
            self.pos = k;
        }
        self.part_name = name.name.clone();
        let features = self.feature_block();
        self.part_name.clear();
        // `print: -y` on a line of its own inside: as if on the part's first line.
        for (k, v) in std::mem::take(&mut self.said_inside) {
            if modifiers.iter().any(|(m, _)| m.name == k.name) {
                self.diags.push(Diag::error("E0108", format!("`{}` of `{}` is given twice", k.name, name.name), k.span).fix("keep the one on the part's first line, or this one"));
            } else {
                modifiers.push((k, v));
            }
        }
        Ok(Part { name, modifiers, specs, features: features?, span: start.to(self.prev_span()) })
    }

    /// What stands between a part's name and its `{`; or (`inside`) what one line in its braces
    /// says of the part, `print: -y`.
    fn modifiers(&mut self, name: &Ident, modifiers: &mut Vec<(Ident, Option<Ident>)>, specs: &mut Vec<Spec>, inside: bool) -> PResult<()> {
        let mut told = None;
        while !(self.is_sym("{") || inside && self.at_line_end()) {
            if self.is_sym("=") {
                let eq = self.bump().span;
                return Err(Diag::error("E0101", "a part's features go inside `{ … }`, not after `=`", eq)
                    .fix(format!("write `part {} bought {{ body = std.nema17() at … }}`", name.name)));
            }
            if self.is_sym("[") {
                let at = self.bump().span;
                return Err(Diag::error("E0101", format!("`part {}[…]` is for a part made in a `for`", name.name), at)
                    .fix(format!("inside `for i in 1..6 {{ … }}` write `part {0}[i]`; a part of its own is `part {0}1`, and is `{0}1` wherever it is named", name.name)));
            }
            // `material PA-CF`: a material is one word.
            if self.is_sym("-") && let Some((k, Some(m))) = modifiers.last().filter(|(k, _)| k.name == "material") {
                let _ = k;
                let rest = match self.t.get(self.pos + 1).map(|t| &t.tok) { Some(Tok::Ident(w)) => w.clone(), _ => String::new() };
                let whole = format!("{}{rest}", m.name).to_lowercase();
                return Err(self.unexpected("`{` to start the part's features").fix(format!("a material is one word, with no `-` in it: `material {whole}` (`ploceus docs materials` lists them)")));
            }
            if let (Some((k, None)), Tok::Str(t)) = (modifiers.last(), self.peek())
                && k.name == "reference"
            {
                let t = t.clone();
                return Err(self.unexpected("`{` to start the part's features").fix(format!("a `reference` takes no name of a product: `part {} reference {{ … }}`. If \"{t}\" is something to buy for the design, make it `bought \"{t}\"`", name.name)));
            }
            let key = self.ident("`{` to start the part's features")?;
            // `specs {voltage: "12 V"}`: what else is known of what is bought.
            if key.name == "specs" {
                specs.extend(self.specs()?);
                told = Some(key.span);
                continue;
            }
            // `part lid flipped`: printed upside down.
            if key.name == "flipped" {
                modifiers.push((Ident { name: "print".into(), span: key.span }, Some(Ident { name: "+z".into(), span: key.span })));
                continue;
            }
            if !matches!(key.name.as_str(), "reference" | "bought" | "fixed" | "material" | "made" | "grain" | "print" | "dropped" | "soft" | "color" | "colour" | "endless" | "weighs" | "infill" | "walls") {
                return Err(Diag::error("E0108", format!("`{}` is not something a part can be", key.name), key.span)
                    .fix("after the part's name come only `bought` (part of the design, but bought: a wheel, a motor, a shock), `specs {voltage: \"12 V\"}` (what else is known of one that is bought), `reference` (not part of the design: the table it clamps to, the phone it holds), `fixed` (immovable world geometry like a desk or wall), `material al6061`, `made: machined` (or sheet, cut, moulded, cast, printed), `grain: x` (wood), `print: -y` (the side on the bed, when not its bottom), `infill: 40` and `walls: 3` (of this print alone) and `dropped` (moved to where it comes to rest), `soft` (it gives way where others press into it: a rubber tube, a gasket, a spring arm) and `color \"#e8823a\"` (how it is drawn) and `endless: y` (a reference that goes on past the model along y, like a cable bundle or a rail): `part phone reference dropped {`, `part box material PETG color \"#e8823a\" {`"));
            }
            // Part of the design or not: it is one of the two.
            if let Some((was, _)) = modifiers.iter().find(|(k, _)| matches!((k.name.as_str(), key.name.as_str()), ("bought", "reference") | ("reference", "bought"))) {
                return Err(Diag::error("E0108", format!("`{}` is `{}` and `{}`: it is one or the other", name.name, was.name, key.name), key.span)
                    .fix("`bought` if it is still there when the finished thing is picked up and carried away (a wheel, a motor, a shock); `reference` if it is not (a table, a wall, the phone in its stand)"));
            }
            // `bought "Air shock, 190x45 mm" @"https://…"`: what to buy, and its page.
            if key.name == "bought" {
                let at = self.span();
                let name = self.opt_str().map(|s| Ident { name: s, span: at.to(self.prev_span()) });
                let named = name.is_some();
                modifiers.push((key, name));
                let at = self.span();
                if named && let Some(page) = self.opt_source()? {
                    modifiers.push((Ident { name: "page".into(), span: at }, Some(Ident { name: page, span: at.to(self.prev_span()) })));
                }
                continue;
            }
            let value = if matches!(key.name.as_str(), "color" | "colour") {
                // `color "#e8823a"`: how the part is drawn (and exported). Parts without one
                // are drawn in the default blue.
                self.eat_sym(":");
                let at = self.span();
                let Some(s) = self.opt_str() else {
                    return Err(Diag::error("E0108", "`color` takes a filament colour or a hex colour in quotes", key.span).fix("write it out, `part lid color \"galaxy black\" {` or `part lid color \"#e8823a\" {`: it cannot be worked out or picked from a list, so parts of different colours are written as parts of their own"));
                };
                // A filament colour by name (`"galaxy black"`), or a hex colour.
                let Some(hex) = parse_hex(&s).or_else(|| crate::filament::lookup(&s).map(String::from)) else {
                    let fix = match crate::filament::closest(&s) {
                        Some(near) => format!("did you mean `\"{near}\"`? A filament colour by name (`ploceus docs colours` lists them) or a hex colour like `\"#e8823a\"`"),
                        None => "a filament colour by name, like `\"galaxy black\"`, `\"signal white\"`, `\"prusa orange\"` (`ploceus docs colours` lists them), or a hex colour like `\"#e8823a\"`".into(),
                    };
                    return Err(Diag::error("E0108", format!("`\"{s}\"` is not a colour"), at).fix(fix));
                };
                let key = Ident { name: "color".into(), span: key.span };
                modifiers.push((key, Some(Ident { name: hex, span: at })));
                continue;
            } else if key.name == "weighs" {
                // `part pump bought weighs 9 kg`: what the real one weighs. (Kept in grams.)
                self.eat_sym(":");
                let at = self.span();
                // `weighs pack`, `weighs (n * 45) g`: a value of the design, worked out with them.
                if !(matches!(self.peek(), Tok::Num(..)) && matches!(self.peek2(), Tok::Sym("{") | Tok::Ident(_))) && !matches!(self.peek(), Tok::Sym("{")) {
                    let value = self.expr()?;
                    if let Tok::Ident(u) = self.peek().clone()
                        && crate::units::is_unit(&u)
                    {
                        return Err(Diag::error("E0108", format!("`{u}` stands behind a name here"), self.span()).fix(format!("a unit goes behind a number or a bracket: `weighs (…) {u}`, or `param m = 9 kg` and `weighs m`")));
                    }
                    let hidden = format!("weighs of {}", name.name);
                    let span = value.span;
                    self.lets.push(Item::Let { name: Ident { name: hidden, span }, value, span });
                    modifiers.push((key, Some(Ident { name: "=".into(), span })));
                    continue;
                }
                let grams = match self.peek() {
                    Tok::Num(x, Some(u)) => crate::units::quantity(*x, u).filter(|q| q.1 == crate::units::Dim::MASS && q.0 > 0.0).map(|q| q.0 * 1e6),
                    _ => None,
                };
                let Some(grams) = grams else {
                    return Err(Diag::error("E0108", "`weighs` takes a weight with its unit", at).fix(format!("`part {} bought weighs 9 kg {{` (g, kg, lb or oz)", name.name)));
                };
                self.bump();
                modifiers.push((key, Some(Ident { name: format!("{grams}"), span: at })));
                continue;
            } else if matches!(key.name.as_str(), "infill" | "walls") {
                // `part hook infill: 100 walls: 4`: printed otherwise than the `printer` block has the rest.
                self.eat_sym(":");
                let (at, infill) = (self.span(), key.name == "infill");
                let x = match self.peek() {
                    Tok::Num(x, None) if if infill { (0.0..=100.0).contains(x) } else { (1.0..=20.0).contains(x) && x.fract() == 0.0 } => *x,
                    _ => {
                        return Err(Diag::error("E0108", if infill { "`infill` takes a number from 0 to 100, percent of the inside filled" } else { "`walls` takes a whole number from 1 to 20, lines round the sides" }, at)
                            .fix(format!("`part {} {} {{`, a plain number (no name or sum)", name.name, if infill { "infill: 40" } else { "walls: 3" })));
                    }
                };
                self.bump();
                modifiers.push((key, Some(Ident { name: format!("{x}"), span: at })));
                continue;
            } else if key.name == "print" {
                // `print: -y`: the side of the part that lies on the bed.
                if !self.eat_sym(":") {
                    return Err(Diag::error("E0108", "`print` says which side lies on the bed", key.span).fix("`part car print: -y {`: its -y side on the bed (one of +x, -x, +y, -y, +z, -z; -z, as modelled, is the default; `flipped` is +z, upside down)"));
                }
                let at = self.span();
                let sign = if self.eat_sym("-") { "-" } else if self.eat_sym("+") { "+" } else { "" };
                // `print: tie.bottom`: lying on that flat face of its own.
                if sign.is_empty() && matches!(self.peek2(), Tok::Sym("." | "(")) {
                    modifiers.push((key, Some(self.dotted("a flat face of the part")?)));
                    continue;
                }
                let axis = self.ident("a side: +x, -x, +y, -y, +z or -z, or a flat face, `plate.bottom` (no expression)")?;
                // `print: flipped`: upside down, its top on the bed.
                if sign.is_empty() && axis.name == "flipped" {
                    modifiers.push((key, Some(Ident { name: "+z".into(), span: axis.span })));
                    continue;
                }
                // `print: bottom`, `print: top`: as it is modelled, or upside down.
                if sign.is_empty() && matches!(axis.name.as_str(), "bottom" | "top") {
                    let side = if axis.name == "top" { "+z" } else { "-z" };
                    modifiers.push((key, Some(Ident { name: side.into(), span: axis.span })));
                    continue;
                }
                // `print: auto`: the side is picked for support, strength and bed contact.
                if sign.is_empty() && axis.name == "auto" {
                    modifiers.push((key, Some(Ident { name: "auto".into(), span: axis.span })));
                    continue;
                }
                if sign.is_empty() || !matches!(axis.name.as_str(), "x" | "y" | "z") {
                    return Err(Diag::error("E0108", format!("`print: {sign}{}` is not a side", axis.name), at.to(axis.span)).fix("`print: -y` (the -y side on the bed): one of +x, -x, +y, -y, +z, -z, `flipped` (upside down), a flat face of the part (`print: body.side(+x)`), or `auto` (picked for support, strength and bed contact)"));
                }
                Some(Ident { name: format!("{sign}{}", axis.name), span: at.to(axis.span) })
            } else if key.name == "material" {
                self.eat_sym(":");
                Some(self.material_name()?)
            } else if matches!(key.name.as_str(), "made" | "grain") {
                self.eat_sym(":");
                let (what, known, ex): (_, &[&str], _) = if key.name == "made" {
                    ("a way to make a part", &["machined", "sheet", "cut", "moulded", "molded", "cast", "printed"], "`made: machined` (from a block or bar), `sheet` (bent from flat sheet), `cut` (out of flat sheet), `moulded`, `cast` or `printed`")
                } else {
                    ("a direction for the grain", &["x", "y", "z"], "`grain: x`: the way the grain runs, x, y or z (for plywood and other sheets, the way through the thickness). Left out, it runs along the part's longest edge, also of a board drawn at a slant, and a sheet lies by its thinnest")
                };
                if key.name == "grain" && self.is_sym("[") {
                    return Err(Diag::error("E0108", "a grain runs along x, y or z", self.span()).fix("leave `grain:` out: then it runs along the board's longest straight edge, whatever its slant"));
                }
                let v = self.ident(what)?;
                if !known.contains(&v.name.as_str()) {
                    let d = Diag::error("E0108", format!("`{}` is not {what}", v.name), v.span);
                    return Err(match suggest(&v.name, known.iter().copied()) {
                        Some(s) => d.fix(format!("did you mean `{}: {s}`?", key.name)),
                        None => d.fix(ex),
                    });
                }
                Some(v)
            } else if self.eat_sym(":") {
                Some(self.ident("a value")?)
            } else {
                None
            };
            modifiers.push((key, value));
        }
        if let Some(at) = told.filter(|_| !modifiers.iter().any(|(k, _)| k.name == "bought")) {
            return Err(Diag::error("E0108", format!("`specs` are of something bought, and `{}` is not", name.name), at)
                .fix(format!("`part {} bought \"its product name\" specs {{…}} {{` if it is bought; leave `specs` out if it is not", name.name)));
        }
        Ok(())
    }

    /// The `{` that opens the features of a part whose first line went wrong: not the one of its
    /// `specs`, in which it may have.
    fn features_open(&self) -> Option<usize> {
        let word = |k: usize| matches!(&self.t[k].tok, Tok::Ident(w) if w == "specs");
        let of_specs = |k: usize| k > 0 && (word(k - 1) || k > 1 && self.t[k - 1].tok == Tok::Sym(":") && word(k - 2));
        let start = (0..self.pos).rev().find(|&k| matches!(&self.t[k].tok, Tok::Ident(w) if w == "part"))?;
        let mut deep = 0;
        for k in start..self.t.len() {
            match &self.t[k].tok {
                Tok::Sym("{") if deep == 0 && !of_specs(k) => return (k >= self.pos).then_some(k),
                Tok::Sym("{") => deep += 1,
                Tok::Sym("}") if deep == 0 => return None,
                Tok::Sym("}") => deep -= 1,
                Tok::Newline { .. } if deep == 0 => return None,
                Tok::Eof => return None,
                _ => {}
            }
        }
        None
    }

    /// `{voltage: "12 V", "holding torque": "0.4 N m", load: 40 kg}`, after `specs`.
    fn specs(&mut self) -> PResult<Vec<Spec>> {
        self.eat_sym(":");
        if !self.is_sym("{") {
            return Err(self.unexpected("`{` after `specs`").fix("`specs {voltage: \"12 V\", \"holding torque\": \"0.4 N m\"}`"));
        }
        self.bump();
        self.depth += 1;
        let mut out: Vec<Spec> = Vec::new();
        while !self.is_sym("}") {
            let at = self.span();
            let name = match self.opt_str() {
                Some(s) => s.trim().to_string(),
                None => self.ident("what is known, like `voltage` or `\"holding torque\"`")?.name.replace('_', " "),
            };
            if self.is_sym("=") {
                return Err(self.unexpected("`:` after what is known").fix("`specs` has braces of its own, before the part's: `part motor bought specs {voltage: 12 V} { can = … }`"));
            }
            self.expect_sym(":", "after what is known")?;
            let mut value = match self.peek().clone() {
                Tok::Str(s) => s.trim().to_string(),
                Tok::Num(x, None) => format!("{x}"),
                Tok::Num(x, Some(u)) => format!("{x} {u}"),
                _ => return Err(self.unexpected("its value").fix(format!("a number with its unit, or words in quotes: `specs {{{name}: \"12 V\"}}`"))),
            };
            let words = !matches!(self.peek(), Tok::Str(_));
            self.bump();
            // (`12 V`, `0.4 N m`, `60 Shore A`: a unit can be one that nothing is worked out in.)
            while words && let Tok::Ident(u) = self.peek().clone() {
                value += &format!(" {u}");
                self.bump();
            }
            if !self.is_sym(",") && !self.is_sym("}") {
                return Err(self.unexpected("`,` or `}` after the value").fix("a value that is more than a number and its unit goes in quotes: `specs {supply: \"12 to 24 V\"}`"));
            }
            if name.is_empty() || value.is_empty() || out.iter().any(|s| s.name.eq_ignore_ascii_case(&name)) {
                let what = if name.is_empty() || value.is_empty() { "a spec has a name and a value".to_string() } else { format!("`{name}` is in these specs twice") };
                return Err(Diag::error("E0108", what, at.to(self.prev_span())).fix("give each once, with what it is: `specs {voltage: \"12 V\"}`; leave out what is not known"));
            }
            out.push(Spec { name, value, span: at.to(self.prev_span()) });
            if !self.eat_sym(",") {
                break;
            }
        }
        self.depth -= 1;
        self.expect_sym("}", "to close the specs")?;
        Ok(out)
    }

    /// `sketch name { [name =] expr … }`: one definition or constraint per line.
    fn sketch(&mut self) -> PResult<Item> {
        let start = self.bump().span;
        let name = self.ident("a sketch name")?;
        self.expect_sym("{", "to start the sketch")?;
        let outer = self.stmt_indent;
        let mut lines = Vec::new();
        loop {
            self.skip_newlines();
            match &self.t[self.pos].tok {
                Tok::Sym("}") => {
                    self.pos += 1;
                    break;
                }
                Tok::Eof => {
                    self.stmt_indent = outer;
                    return Err(Diag::error("E0105", "sketch is not closed", self.t[self.pos].span).fix("add `}` after the last line"));
                }
                _ => {}
            }
            let r = (|| {
                let label = if matches!(self.peek(), Tok::Ident(_)) && matches!(self.peek2(), Tok::Sym("=")) {
                    let n = self.ident("a name")?;
                    self.bump();
                    Some(n)
                } else {
                    None
                };
                let e = self.expr()?;
                self.end_statement("this sketch line")?;
                Ok((label, e))
            })();
            match r {
                Ok(l) => lines.push(l),
                Err(d) => {
                    self.diags.push(d);
                    self.recover();
                }
            }
        }
        self.stmt_indent = outer;
        Ok(Item::Sketch { name, lines, span: start.to(self.prev_span()) })
    }

    fn component(&mut self) -> PResult<Component> {
        let start = self.bump().span;
        let name = self.ident("a component name")?;
        let params = self.component_params()?;
        let features = self.feature_block()?;
        Ok(Component { name, params, features, span: start.to(self.prev_span()), catalog: None })
    }

    fn component_params(&mut self) -> PResult<Vec<(Ident, Option<Expr>)>> {
        let mut params = Vec::new();
        self.expect_sym("(", "to list the component's parameters")?;
        self.depth += 1;
        while !self.is_sym(")") {
            let p = self.ident("a parameter name")?;
            let default = if self.eat_sym(":") { Some(self.expr()?) } else { None };
            params.push((p, default));
            if !self.eat_sym(",") {
                break;
            }
        }
        self.depth -= 1;
        self.expect_sym(")", "to close the parameter list")?;
        Ok(params)
    }

    /// `catalog ball_bearing "Deep groove ball bearing" @"source" { … }`: a component that
    /// comes in sizes, bought rather than made.
    fn catalog(&mut self) -> PResult<Component> {
        const FORM: &str = "a catalog is fields (`kind: bearing`), its columns (`sizes: [bore, od, w]`), a row for each size (`\"608\": [8, 22, 7]`) and the lines that draw it (`ring = tube(od: od, id: bore, h: w)`)";
        let start = self.bump().span;
        let name = self.ident("a catalog name")?;
        let params = if self.is_sym("(") { self.component_params()? } else { Vec::new() };
        let title = self.opt_str().unwrap_or_else(|| name.name.replace('_', " "));
        let source = self.opt_source()?;
        self.expect_sym("{", "to start the catalog")?;
        let mut cat = Catalog { title, source, fields: Vec::new(), columns: Vec::new(), rows: Vec::new() };
        let mut features = Vec::new();
        let outer = self.stmt_indent;
        loop {
            self.skip_newlines();
            let line = match (&self.t[self.pos].tok, self.t.get(self.pos + 1).map(|t| &t.tok)) {
                (Tok::Sym("}"), _) => {
                    self.pos += 1;
                    break;
                }
                (Tok::Eof, _) => {
                    self.stmt_indent = outer;
                    return Err(Diag::error("E0105", "catalog is not closed", self.t[self.pos].span).fix("add `}` after its last line"));
                }
                (Tok::Str(_), _) => self.catalog_row(&mut cat),
                (Tok::Ident(_), Some(Tok::Sym(":"))) => self.catalog_field(&mut cat),
                (Tok::Ident(_), Some(Tok::Sym("="))) => self.feature().map(|f| features.push(f)),
                _ => Err(self.unexpected("a line of the catalog").fix(FORM)),
            };
            if let Err(d) = line {
                self.diags.push(d);
                self.recover();
            }
        }
        self.stmt_indent = outer;
        let span = start.to(self.prev_span());
        if features.is_empty() {
            return Err(Diag::error("E0111", format!("catalog `{}` draws nothing", name.name), name.span).fix(FORM));
        }
        for r in &cat.rows {
            if r.values.len() != cat.columns.len() {
                self.diags.push(
                    Diag::error("E0111", format!("size \"{}\" has {} values for the {} columns of `sizes`", r.size, r.values.len(), cat.columns.len()), r.span)
                        .fix("one value for each column, in order; write `none` for one its source does not give"),
                );
            }
        }
        Ok(Component { name, params, features, span, catalog: Some(Box::new(cat)) })
    }

    fn catalog_field(&mut self, cat: &mut Catalog) -> PResult<()> {
        let name = self.ident("a field name")?;
        self.bump();
        if name.name == "sizes" {
            let at = self.span();
            let ExprKind::List(xs) = self.expr()?.kind else {
                return Err(Diag::error("E0111", "`sizes:` names the columns", at).fix("e.g. `sizes: [bore, od, w]`"));
            };
            for x in xs {
                match x.kind {
                    ExprKind::Name(n) => cat.columns.push(Ident { name: n, span: x.span }),
                    _ => return Err(Diag::error("E0111", "a column of `sizes` is a name", x.span).fix("e.g. `sizes: [bore, od, w]`")),
                }
            }
        } else if !CATALOG_FIELDS.contains(&name.name.as_str()) {
            let d = Diag::error("E0111", format!("a catalog has no field `{}`", name.name), name.span);
            return Err(match suggest(&name.name, CATALOG_FIELDS.iter().copied()) {
                Some(s) => d.fix(format!("did you mean `{s}:`?")),
                None => d.fix(format!("its fields are: sizes, {}", CATALOG_FIELDS.join(", "))),
            });
        } else {
            let value = self.expr()?;
            cat.fields.push((name, value));
        }
        self.end_statement("this field")
    }

    fn catalog_row(&mut self, cat: &mut Catalog) -> PResult<()> {
        let span = self.span();
        let Tok::Str(size) = self.bump().tok else { unreachable!("looked at by the caller") };
        self.expect_sym(":", "after the size")?;
        let ExprKind::List(values) = self.expr()?.kind else {
            return Err(Diag::error("E0111", format!("size \"{size}\" needs its values in a list"), span).fix("e.g. `\"608\": [8, 22, 7]`"));
        };
        let source = self.opt_source()?;
        let span = span.to(self.prev_span());
        cat.rows.push(CatalogRow { size, values, source, span });
        self.end_statement("this size")
    }

    /// Whether the next word stands right against the one before it. (All that a call of one's
    /// own function stands for has the place of the call.)
    fn touches(&self) -> bool {
        let (next, prev) = (self.t[self.pos].span, self.prev_span());
        next.start == prev.end || next == prev
    }

    /// A word of a bought thing's name: tokens with no space between them read as written
    /// (`608-2RS`, `6x3`, `M3x5.7`, `1/4-20x1/2in`, `heat-set`). `None` when the next token
    /// starts none.
    fn spec_word(&mut self) -> Option<String> {
        self.peek();
        let from = self.pos;
        let mut i = from;
        while let Some(t) = self.t.get(i) {
            let fits = match &t.tok {
                Tok::Ident(_) | Tok::Num(..) => true,
                Tok::Sym(s) => i > from && matches!(*s, "." | "/" | "-") && matches!(self.t.get(i + 1), Some(n) if n.span.start == t.span.end && matches!(n.tok, Tok::Ident(_) | Tok::Num(..))),
                _ => false,
            };
            if !fits || (i > from && t.span.start != self.t[i - 1].span.end) {
                break;
            }
            i += 1;
        }
        if i == from {
            return None;
        }
        let (a, z) = (self.t[from].span.start - self.base, self.t[i - 1].span.end - self.base);
        self.pos = i;
        Some(self.src[a as usize..z as usize].to_string())
    }

    fn feature_block(&mut self) -> PResult<Vec<Feature>> {
        self.expect_sym("{", "to start the features")?;
        let outer = self.stmt_indent;
        let mut features = Vec::new();
        let mut accepts: Vec<Item> = Vec::new();
        loop {
            self.skip_newlines();
            match &self.t[self.pos].tok {
                Tok::Sym("}") => {
                    self.pos += 1;
                    break;
                }
                Tok::Eof => {
                    self.stmt_indent = outer;
                    return Err(Diag::error("E0105", "part is not closed", self.t[self.pos].span).fix("add `}` after the last feature"));
                }
                _ => {}
            }
            if !self.part_name.is_empty() && self.is_word("accept") && matches!(self.peek2(), Tok::Ident(_)) {
                let start = self.bump().span;
                match self.accept_rest(start).and_then(|it| self.end_statement("this `accept` line").map(|()| it)) {
                    Ok(it) => accepts.push(it),
                    Err(d) => {
                        self.diags.push(d);
                        self.recover();
                    }
                }
                continue;
            }
            // `let wall = 3` in a part: a value of the design, like one written above it.
            if !self.part_name.is_empty() && self.is_word("let") && matches!(self.peek2(), Tok::Ident(_)) {
                match self.item() {
                    Ok(it) => self.lets.push(it),
                    Err(d) => {
                        self.diags.push(d);
                        self.recover();
                    }
                }
                continue;
            }
            // `print: -y`, `infill: 40`, `color: "…"`: said of the part, on a line of its own.
            if !self.part_name.is_empty()
                && matches!(self.peek(), Tok::Ident(w) if matches!(w.as_str(), "print" | "infill" | "walls" | "made" | "grain" | "color" | "colour" | "material"))
                && matches!(self.peek2(), Tok::Sym(":"))
            {
                let name = Ident { name: self.part_name.clone(), span: self.span() };
                let mut said = Vec::new();
                match self.modifiers(&name, &mut said, &mut Vec::new(), true) {
                    Ok(()) => self.said_inside.append(&mut said),
                    Err(d) => {
                        self.diags.push(d);
                        self.recover();
                    }
                }
                continue;
            }
            match self.feature() {
                Ok(f) => features.push(f),
                Err(d) => {
                    self.diags.push(d);
                    self.recover();
                }
            }
        }
        self.stmt_indent = outer;
        // `for i in 1..4 { leg[i] = add … }` at the start of a part: the first pass makes the body
        // the others are added to.
        if let [first, rest @ ..] = &mut features[..]
            && rest.iter().any(|f| f.name.span == first.name.span)
            && let FeatureOp::Shape { mode, .. } = &mut first.op
            && *mode == Mode::Add
        {
            *mode = Mode::Base;
        }
        // `accept W0600 label "why"` in `part box`: the warning at `box.label`.
        for it in &mut accepts {
            let Item::Accept { code, path, .. } = it else { continue };
            let part = &self.part_name;
            match path {
                None => *path = Some(Ident { name: part.clone(), span: code.span }),
                Some(p) => {
                    let first = p.name.split(['.', '(', '[']).next().unwrap_or("");
                    if features.iter().any(|f: &Feature| f.name.name == first) {
                        p.name = format!("{part}.{}", p.name);
                    }
                }
            }
        }
        self.accepts.append(&mut accepts);
        Ok(features)
    }

    fn feature(&mut self) -> PResult<Feature> {
        let name = self.ident("a feature name (`name = …`)")?;
        if name.name == "accept" && matches!(self.peek(), Tok::Ident(_)) {
            // In a component (built where it is used, under other names) it names no part.
            return Err(Diag::error("E0101", "an `accept` line in a component names no part", name.span)
                .fix("move it to the top level of the design, naming the part the component is used in: `accept W0752 platform.track \"why\"`"));
        }
        if matches!(name.name.as_str(), "param" | "check" | "load" | "loadcase" | "fixed" | "rests" | "printer") && !matches!(self.peek(), Tok::Sym("=" | "[")) {
            let w = &name.name;
            return Err(Diag::error("E0101", format!("a `{w}` line stands outside the part's braces"), name.span).fix(if w == "param" {
                "move it above the part, to the top level of the design: every part may use it. A value only this part needs is `let wall = 2` here".to_string()
            } else {
                format!("move it below the part, to the top level of the design, where the part's faces are named with the part: `{}`", match w.as_str() {
                    "check" => "check min_wall(tray) >= 1.6",
                    "load" => "load 20 N on tray.lip.top toward -z",
                    "loadcase" => "loadcase pull { load 20 N on tray.lip.top toward -z }",
                    "fixed" => "fixed tray.holes",
                    "rests" => "rests tray.base.bottom",
                    _ => "printer { nozzle: 0.4 }",
                })
            }));
        }
        if !self.is_sym("=") {
            let d = self.unexpected("`=` after the feature name");
            if name.name == "if" {
                return Err(d.fix(NO_IF));
            }
            if let Some(f) = named_line(&name.name) {
                let at = (name.span.start - self.base) as usize;
                let f = match looped(&self.src, at) {
                    Some((i, true)) => f.replacen(" = ", &format!("[{i}] = "), 1) + &format!(", with the pass's number `{i}` in it, as every name made in a `for`"),
                    Some((w, false)) => f.replacen(" = ", "[i] = ", 1) + &format!(", with the pass's number in it, as every name made in a `for`: count the passes with `for i, {w} in …`"),
                    None => f,
                };
                return Err(d.fix(f));
            }
            return Err(d.fix(format!("every feature line is `{} = <shape or operation> …`", name.name)));
        }
        self.bump();
        let op = match self.peek().clone() {
            Tok::Ident(w) if w == "fillet" || w == "chamfer" => {
                let kind = self.ident("fillet or chamfer")?;
                let mut edges = self.postfix()?;
                // `fillet a.edges, b.edges 2` is `fillet [a.edges, b.edges] 2`.
                if self.is_sym(",") {
                    let mut items = vec![edges];
                    while self.eat_sym(",") {
                        items.push(self.postfix()?);
                    }
                    let span = items[0].span.to(items[items.len() - 1].span);
                    edges = Expr { kind: ExprKind::List(items), span };
                }
                let mut size = self.additive()?;
                // `2..5`: a size that varies along the edges.
                if self.eat_sym("..") {
                    let hi = self.additive()?;
                    let span = size.span.to(hi.span);
                    size = Expr { kind: ExprKind::Range { lo: Box::new(size), hi: Box::new(hi) }, span };
                }
                let clauses = self.clauses()?;
                FeatureOp::Dress { kind, edges, size, clauses }
            }
            Tok::Ident(w) if w == "blend" => {
                // `blend head to neck 3` / `blend head to neck r: 3 continuity: G1`: a smooth
                // blend along where two features meet: the fillet of `edges(head, neck)`.
                let kind = self.ident("blend")?;
                let a = self.postfix()?;
                if !matches!(self.peek(), Tok::Ident(w) if w == "to") {
                    let d = self.unexpected("`to` and the feature to blend into");
                    return Err(d.fix(format!("write `{} = blend <feature> to <feature> <size>`, e.g. `blend head to neck 3`", name.name)));
                }
                self.bump();
                let b = self.postfix()?;
                let span = a.span.to(b.span);
                let callee = Expr { kind: ExprKind::Name("edges".into()), span: a.span };
                let edges = Expr { kind: ExprKind::Call { callee: Box::new(callee), args: vec![Arg { name: None, value: a }, Arg { name: None, value: b }] }, span };
                // The size: `3`, `r: 3`, or a range `2..4`.
                if matches!(self.peek(), Tok::Ident(w) if w == "r") && matches!(self.t.get(self.pos + 1).map(|t| &t.tok), Some(Tok::Sym(":"))) {
                    self.bump();
                    self.bump();
                }
                if self.at_line_end() || self.at_clause_word() {
                    let d = self.unexpected("the blend's size");
                    return Err(d.fix(format!("give its radius: `{} = blend … to … 3`", name.name)));
                }
                let mut size = self.additive()?;
                if self.eat_sym("..") {
                    let hi = self.additive()?;
                    let span = size.span.to(hi.span);
                    size = Expr { kind: ExprKind::Range { lo: Box::new(size), hi: Box::new(hi) }, span };
                }
                let clauses = self.clauses()?;
                FeatureOp::Dress { kind, edges, size, clauses }
            }
            Tok::Ident(w) if w == "shell" => {
                // `shell <open faces> <thickness>`, or `shell <thickness>` for a closed void.
                let kind = self.ident("shell")?;
                // `shell(2, open: top)`, `shell 2 open: body.top`, `shell body 2 open …`: said once,
                // with the way it is written.
                let mut j = self.pos;
                while !matches!(self.t[j].tok, Tok::Newline { .. } | Tok::Eof) {
                    let called = j == self.pos && matches!(&self.t[j].tok, Tok::Sym("("));
                    let word = matches!(&self.t[j].tok, Tok::Ident(w) if matches!(w.as_str(), "open" | "thickness" | "wall"))
                        && j > self.pos
                        && !matches!(&self.t[j - 1].tok, Tok::Sym("." | "+" | "-" | "*" | "/" | ".."))
                        && matches!(&self.t[j + 1].tok, Tok::Sym(":" | "[") | Tok::Ident(_));
                    if called && matches!(&self.t[j + 2].tok, Tok::Sym("," | ":")) || word {
                        return Err(Diag::error("E0102", "`shell` is written without parentheses or names", self.t[j].span)
                            .fix("the faces left open first, then the wall: `hollow = shell body.top 2`; several are `shell [body.top, body.bottom] 2`, and `shell 2` alone leaves none open"));
                    }
                    j += 1;
                }
                let mut first = self.additive()?;
                // `shell a, b 2` opens several faces, like `shell [a, b] 2`.
                if matches!(self.peek(), Tok::Sym(",")) {
                    let mut items = vec![first];
                    while matches!(self.peek(), Tok::Sym(",")) {
                        self.bump();
                        items.push(self.additive()?);
                    }
                    let span = items[0].span.to(items[items.len() - 1].span);
                    first = Expr { kind: ExprKind::List(items), span };
                }
                // `shell 2..4 along z`: a wall that follows position.
                let range = |p: &mut Self, lo: Expr| -> PResult<Expr> {
                    if p.eat_sym("..") {
                        let hi = p.additive()?;
                        let span = lo.span.to(hi.span);
                        Ok(Expr { kind: ExprKind::Range { lo: Box::new(lo), hi: Box::new(hi) }, span })
                    } else {
                        Ok(lo)
                    }
                };
                let first = range(self, first)?;
                if self.at_line_end() || matches!(first.kind, ExprKind::Range { .. }) || matches!(self.peek(), Tok::Ident(w) if CLAUSE_WORDS.contains(&w.as_str())) {
                    let span = first.span;
                    let none = Expr { kind: ExprKind::List(vec![]), span };
                    let clauses = self.shell_clauses()?;
                    FeatureOp::Dress { kind, edges: none, size: first, clauses }
                } else {
                    let size = self.additive()?;
                    let size = range(self, size)?;
                    let clauses = self.shell_clauses()?;
                    FeatureOp::Dress { kind, edges: first, size, clauses }
                }
            }
            Tok::Ident(w) if w == "add" || w == "cut" || w == "intersect" => {
                self.bump();
                let mode = match w.as_str() {
                    "add" => Mode::Add,
                    "cut" => Mode::Cut,
                    _ => Mode::Intersect,
                };
                let shape = self.expr()?;
                let clauses = self.clauses()?;
                FeatureOp::Shape { mode, shape, clauses }
            }
            _ => {
                let shape = self.expr()?;
                let clauses = self.clauses()?;
                FeatureOp::Shape { mode: Mode::Base, shape, clauses }
            }
        };
        let span = name.span.to(self.prev_span());
        self.end_statement("this feature")?;
        Ok(Feature { name, op, span })
    }

    /// A shell's clauses: `with body.bottom: 4, body.side(+x): 3` gives those faces' walls
    /// their own thickness (a list of `[face, thickness]` pairs), then any others.
    fn shell_clauses(&mut self) -> PResult<Vec<Clause>> {
        let mut out = Vec::new();
        if matches!(self.peek(), Tok::Ident(w) if w == "with") {
            let kw = self.ident("with")?;
            let mut pairs = Vec::new();
            loop {
                let face = self.postfix()?;
                if !self.eat_sym(":") {
                    let d = self.unexpected("`:` and the wall's thickness after the face");
                    return Err(d.fix("write `walls = shell body.top 2 with body.bottom: 4` (the bottom wall 4 thick, the rest 2)"));
                }
                let t = self.additive()?;
                let span = face.span.to(t.span);
                pairs.push(Expr { kind: ExprKind::List(vec![face, t]), span });
                if !self.eat_sym(",") {
                    break;
                }
            }
            let span = pairs[0].span.to(pairs[pairs.len() - 1].span);
            out.push(Clause { kw, value: Some(Expr { kind: ExprKind::List(pairs), span }) });
        }
        out.extend(self.clauses()?);
        Ok(out)
    }

    fn clauses(&mut self) -> PResult<Vec<Clause>> {
        let mut out = Vec::new();
        while let Tok::Ident(w) = self.peek().clone() {
            // (Of a `hardware` line, after its clauses.)
            if self.in_hardware && w == "specs" {
                break;
            }
            if !self.is_clause_word(&w) {
                let span = self.span();
                let mut d = Diag::error("E0106", format!("`{w}` is not a clause"), span);
                // Sizes go inside the shape's parentheses, not after it.
                const SIZES: &[&str] = &["depth", "h", "height", "d", "r", "w", "t", "thickness", "width", "length"];
                let unit = matches!(w.as_str(), "deg" | "mm" | "cm" | "inch" | "g" | "kg" | "N" | "ml");
                d = if unit && self.pos > 0 && matches!(&self.t[self.pos - 1].tok, Tok::Ident(_) | Tok::Sym(")")) {
                    d.fix(format!("a unit goes with a number only (`20 {w}`): a param or a sum has its own already, so leave `{w}` out"))
                } else if self.in_motion && matches!(w.as_str(), "fixed" | "still" | "static" | "ground") {
                    d.fix("a part that stays where it is drawn needs no line here: leave this one out. What holds it against a load is a line of its own outside `motion`, `fixed plate.screws`")
                } else if w == "if" && !self.in_hardware && !self.in_motion {
                    d.fix(NO_IF)
                } else if let (false, Some(f)) = (self.in_hardware || self.in_motion, named_line(&w)) {
                    d.fix(f)
                } else if self.in_hardware && (w.contains("nut") || matches!(w.as_str(), "lock" | "nylock" | "nyloc")) {
                    d.fix("a nut on the bolt's end is `nut: lock` (or `plain`, `thin`, `flange`, `wing`, `cap`), its size the bolt's; a nut in a pocket is named by the pocket, `nut: base.traps`")
                } else if self.pos > 0 && matches!(&self.t[self.pos - 1].tok, Tok::Ident(r) if r == "repeat") {
                    d.fix(format!("`repeat` goes at the end of the feature's own line: `{w} = add … at … repeat 8 around z`"))
                } else if self.pos > 0 && matches!(&self.t[self.pos - 1].tok, Tok::Ident(a) if a == "and") {
                    d.fix("picks are not joined with `and`. The edges both ways of picking have are one pick, `body.top.edges(along: y)`; the edges of either are a list, `fillet body.top.edges, body.edges(along: z) 2`")
                } else if w == "within" {
                    d.fix("`within` narrows a face for `load`, `fixed` and `rests` only. Where an outline has several sides that look the same way, name the one this goes on by its number: `on arm.side(5)` (side k runs from point k to the next)")
                } else if w == "around" {
                    d.fix("copies turned about an axis are written `repeat 6 around z` (6 in all, about the part's z axis); on a round face, `on hub.side at around(6)`")
                } else if w.starts_with("rotate") || matches!(w.as_str(), "rotation" | "angle" | "turn" | "turned") {
                    d.fix("turned about the way it faces it is `spin 90`; leaned over it is `tilt 20 toward +x`")
                } else if SIZES.contains(&w.as_str()) {
                    d.fix(format!("sizes go inside the shape's parentheses: `cut box(20, 10, {w}: 5) on …`, `hole(d: 3, depth: 6)`"))
                } else { match suggest(&w, CLAUSE_WORDS.iter().copied()) {
                    Some(s) => d.fix(format!("did you mean `{s}`?")),
                    None => d.fix(format!("clauses are: {}", CLAUSE_WORDS.iter().filter(|w| !UNBUILT.contains(w)).copied().collect::<Vec<_>>().join(", "))),
                } };
                return Err(d);
            }
            let kw = self.ident("a clause")?;
            if !self.in_motion && matches!(kw.name.as_str(), "at" | "on" | "spin" | "tilt") && out.iter().any(|c: &Clause| c.kw.name == kw.name) {
                let fix = if kw.name == "at" { "keep one: several places are a list, `at [{x: 0, y: 5}, {x: 20, y: 5}]`, and a pattern is moved with its `center:`" } else { "keep one of them" };
                return Err(Diag::error("E0106", format!("`{}` is on this line twice", kw.name), kw.span).fix(fix));
            }
            self.eat_sym(":");
            // `continuity: G2`: a word, not a value.
            if kw.name == "continuity" {
                let Tok::Ident(w) = self.peek().clone() else {
                    let d = self.unexpected("G1 or G2 after `continuity:`");
                    return Err(d.fix("write `continuity: G2` (curvature runs on smoothly into the faces) or `continuity: G1` (a round: tangent only)"));
                };
                let span = self.span();
                self.bump();
                out.push(Clause { kw, value: Some(Expr { kind: ExprKind::Words(vec![w]), span }) });
                continue;
            }
            // `continuous` takes nothing after it.
            let value = if kw.name == "continuous" || self.at_line_end() || (self.at_clause_word() && !self.at_name_after(&kw.name)) || matches!(self.peek(), Tok::Str(_)) {
                None
            } else {
                let first = self.expr()?;
                // `at {x: -12}, {x: 12}` is the same list as `at [{x: -12}, {x: 12}]`.
                // `between base.top and wall.side(-y)`: the two faces of a corner.
                // `repeat 6 around z`: how many in all, and the axis they turn about.
                if (kw.name == "between" && self.is_word("and")) || (kw.name == "repeat" && self.is_word("around")) {
                    self.bump();
                    let second = self.expr()?;
                    let span = first.span.to(second.span);
                    Some(Expr { kind: ExprKind::List(vec![first, second]), span })
                } else if matches!(kw.name.as_str(), "at" | "as") && self.is_sym(",") {
                    let span = first.span;
                    let mut items = vec![first];
                    while self.eat_sym(",") {
                        items.push(self.expr()?);
                    }
                    Some(Expr { kind: ExprKind::List(items), span: span.to(self.prev_span()) })
                } else {
                    Some(first)
                }
            };
            out.push(Clause { kw, value });
        }
        Ok(out)
    }

    fn is_clause_word(&self, w: &str) -> bool {
        CLAUSE_WORDS.contains(&w) || (self.in_motion && MOTION_WORDS.contains(&w)) || (self.in_hardware && matches!(w, "washer" | "washers" | "depth" | "as"))
    }

    fn at_clause_word(&mut self) -> bool {
        matches!(self.peek().clone(), Tok::Ident(w) if self.is_clause_word(&w))
    }

    /// Whether the clause word that comes next is a name after all, as the value of `kw`: a part
    /// or feature may be called `screw`, `nut` or `belt` (`bar with screw`, `on nut.top`).
    fn at_name_after(&mut self, kw: &str) -> bool {
        let Tok::Ident(w) = self.peek().clone() else { return false };
        // `screw.thread`: no clause word is followed by a dot.
        if matches!(self.t.get(self.pos + 1).map(|t| &t.tok), Some(Tok::Sym("."))) {
            return true;
        }
        // `ratio lead / 360`: a number by that name.
        if kw == "ratio" || matches!(self.t.get(self.pos + 1).map(|t| &t.tok), Some(Tok::Sym("/" | "*" | "%"))) {
            return true;
        }
        // `at joint`, with `let joint = [ … ]` in the file and nothing after it that it would take.
        let ends = match self.t.get(self.pos + 1).map(|t| &t.tok) {
            None | Some(Tok::Newline { .. } | Tok::Eof | Tok::Str(_) | Tok::Sym("}")) => true,
            Some(Tok::Ident(n)) => CLAUSE_WORDS.contains(&n.as_str()),
            _ => false,
        };
        if ends && self.t.windows(3).any(|p| matches!((&p[0].tok, &p[1].tok, &p[2].tok), (Tok::Ident(k), Tok::Ident(b), Tok::Sym("=")) if (k == "let" || k == "param") && *b == w)) {
            return true;
        }
        // These name a part, so a part of the file by that name is what is meant.
        self.in_motion
            && matches!(kw, "with" | "follows" | "on" | "gear" | "belt" | "cam")
            && self.t.windows(2).any(|p| matches!((&p[0].tok, &p[1].tok), (Tok::Ident(a), Tok::Ident(b)) if a == "part" && *b == w))
    }

    fn motion(&mut self) -> PResult<Item> {
        let start = self.bump().span;
        self.expect_sym("{", "to start the motion block")?;
        let outer = self.stmt_indent;
        let mut lines = Vec::new();
        loop {
            self.skip_newlines();
            match &self.t[self.pos].tok {
                Tok::Sym("}") => {
                    self.pos += 1;
                    break;
                }
                Tok::Eof => return Err(Diag::error("E0105", "motion is not closed", self.t[self.pos].span).fix("add `}`")),
                _ => {}
            }
            self.in_motion = true;
            let r = (|| {
                if (self.is_word("let") || self.is_word("param")) && matches!(self.peek2(), Tok::Ident(_)) {
                    let w = self.ident("a word")?.name;
                    return Err(Diag::error("E0102", format!("a `{w}` does not go inside `motion`"), self.span()).fix(format!("write the `{w}` line above `motion {{`: its name can be used in here")));
                }
                let subject = self.ident("a part name")?;
                // `mate lid.rim to base.rim`, `align pcb.mount to box.pilots`: the line's word is
                // its first clause, with what moves as its value.
                let mut clauses = Vec::new();
                if (subject.name == "mate" || subject.name == "align") && !self.at_line_end() && (!self.at_clause_word() || self.at_name_after(&subject.name)) {
                    let value = self.expr()?;
                    if let Tok::Ident(w) = self.peek().clone()
                        && !self.is_clause_word(&w)
                    {
                        return Err(Diag::error("E0106", format!("`{}` needs `to` before `{w}`, what it goes to", subject.name), self.span())
                            .fix(format!("`{} lid.rim to {w}.rim`: the first thing moves, the one after `to` stays", subject.name)));
                    }
                    clauses.push(Clause { kw: subject.clone(), value: Some(value) });
                }
                clauses.extend(self.clauses()?);
                let label = self.opt_str();
                let span = subject.span.to(self.prev_span());
                self.end_statement("this motion line")?;
                Ok(Statement { subject, clauses, label, span })
            })();
            self.in_motion = false;
            match r {
                Ok(s) => lines.push(s),
                Err(d) => {
                    self.diags.push(d);
                    self.recover();
                }
            }
        }
        self.stmt_indent = outer;
        Ok(Item::Motion { lines, span: start.to(self.prev_span()) })
    }

    fn assembly(&mut self) -> PResult<Item> {
        let start = self.bump().span;
        self.expect_sym("{", "to start the assembly").map_err(|d| d.fix(GOING))?;
        let lines = self.goings("assembly")?;
        Ok(Item::Assembly { lines, span: start.to(self.prev_span()) })
    }

    /// The lines of an `assembly` block, or of a `make` in it, to its `}`.
    fn goings(&mut self, of: &str) -> PResult<Vec<Going>> {
        let outer = self.stmt_indent;
        let mut lines = vec![];
        loop {
            self.skip_newlines();
            match &self.t[self.pos].tok {
                Tok::Sym("}") => {
                    self.pos += 1;
                    break;
                }
                Tok::Eof => return Err(Diag::error("E0105", format!("{of} is not closed"), self.t[self.pos].span).fix("add `}`")),
                _ => {}
            }
            match self.going() {
                Ok(l) => lines.push(l),
                Err(d) => {
                    self.diags.push(d);
                    self.recover();
                }
            }
        }
        self.stmt_indent = outer;
        Ok(lines)
    }

    fn going(&mut self) -> PResult<Going> {
        let start = self.span();
        if self.is_word("check") && matches!(self.peek2(), Tok::Str(_)) {
            self.bump();
            let text = self.opt_str().unwrap_or_default();
            self.end_statement("what to try")?;
            return Ok(Going::Check { text, span: start.to(self.prev_span()) });
        }
        // (A part may be called `make`.)
        if self.is_word("make") && matches!(self.peek2(), Tok::Ident(_)) {
            self.bump();
            let name = self.ident("what to call what is made").map_err(|d| d.fix(GOING))?;
            let title = self.opt_str().filter(|t| !t.trim().is_empty());
            self.expect_sym("{", "after its name").map_err(|d| d.fix(GOING))?;
            let lines = self.goings("make")?;
            return Ok(Going::Make { name, title, lines, span: start.to(self.prev_span()) });
        }
        let (mut goes, mut notes) = (vec![], vec![]);
        loop {
            let mut n = self.ident("a part's name").map_err(|d| d.fix(GOING))?;
            // (`peg[2]`, of a part that no `for` made.)
            while self.is_sym("[") && matches!((self.peek2(), self.t.get(self.pos + 2).map(|t| &t.tok)), (Tok::Num(_, None), Some(Tok::Sym("]")))) {
                self.bump();
                let i = self.bump().span;
                self.bump();
                let (a, b) = ((i.start - self.base) as usize, (i.end - self.base) as usize);
                n.name = format!("{}[{}]", n.name, self.src.get(a..b).unwrap_or("0"));
                n.span = n.span.to(self.prev_span());
            }
            goes.push(n);
            notes.extend(self.opt_str().filter(|t| !t.trim().is_empty()));
            if !self.eat_sym(",") {
                break;
            }
            // (A list goes on after its comma.)
            self.skip_newlines();
            if self.is_sym("}") {
                break;
            }
        }
        if let Tok::Ident(w) = self.peek().clone() {
            let d = Diag::error("E0106", format!("`{w}` does not belong in an `assembly` line, which says what goes in in a step"), self.span());
            let (joint, last) = (self.in_motion_word(&w), &goes[goes.len() - 1].name);
            return Err(d.fix(if joint { format!("how parts move, and mates, go in a block of their own: `motion {{ {last} {w} … }}`") } else { format!("put a comma between parts that go in in one step, `{last}, {w}`, or `{w}` on the next line") }));
        }
        self.end_statement("this step")?;
        Ok(Going::Step { goes, notes, span: start.to(self.prev_span()) })
    }

    /// Whether `w` starts a clause of a `motion` line.
    fn in_motion_word(&mut self, w: &str) -> bool {
        let was = std::mem::replace(&mut self.in_motion, true);
        let is = self.is_clause_word(w);
        self.in_motion = was;
        is
    }

    /// `include "file.weave" [(param: value, …)] [as name] [on …] [at …] [spin …] [tilt …]`
    fn include(&mut self) -> PResult<Item> {
        let start = self.bump().span;
        let Some(path) = self.opt_str() else {
            return Err(self.unexpected("a file name in quotes, e.g. include \"parts/lid.weave\""));
        };
        let args = if self.is_sym("(") { self.args()? } else { Vec::new() };
        if let Some(a) = args.iter().find(|a| a.name.is_none()) {
            return Err(Diag::error("E0109", "values passed to an included file are named after its params", a.value.span).fix("write `(teeth: 24, module: 1.5)`"));
        }
        let name = if self.is_word("as") {
            self.bump();
            Some(self.ident("a name after `as`")?)
        } else {
            None
        };
        // `material al6061`, `bought`, `reference`: for each part that does not say what it is itself.
        let mut modifiers = Vec::new();
        while self.is_word("material") || self.is_word("reference") || self.is_word("bought") {
            let key = self.ident("material")?;
            let value = if key.name == "material" {
                self.eat_sym(":");
                Some(self.material_name()?)
            } else {
                None
            };
            modifiers.push((key, value));
        }
        let clauses = self.clauses()?;
        Ok(Item::Include { path, args, name, modifiers, clauses, span: start.to(self.prev_span()) })
    }

    /// `tie.bottom`, `body.side(-z)`, `holes[2]`: a name as warnings and faces are written.
    fn dotted(&mut self, what: &str) -> PResult<Ident> {
        let first = self.ident(what)?;
        let mut name = first.name;
        let mut span = first.span;
        loop {
            if self.is_sym(".") {
                self.bump();
                let next = self.ident("a name after `.`")?;
                name = format!("{name}.{}", next.name);
                span = span.to(next.span);
            } else if self.is_sym("(") || self.is_sym("[") {
                // A face or an index, as the warning writes it: `side(-z)`, `holes[2]`.
                let close = if self.is_sym("(") { ")" } else { "]" };
                name.push_str(&describe_bare(&self.bump().tok));
                self.depth += 1;
                while !self.is_sym(close) && !matches!(self.peek(), Tok::Eof | Tok::Str(_)) {
                    name.push_str(&describe_bare(&self.bump().tok));
                }
                self.depth -= 1;
                span = span.to(self.expect_sym(close, "to close it")?);
                name.push_str(close);
            } else {
                break;
            }
        }
        Ok(Ident { name, span })
    }

    /// A material's name: a word, or in quotes where it is not one (`"6061-T6"`).
    fn material_name(&mut self) -> PResult<Ident> {
        let span = self.span();
        match self.opt_str() {
            Some(name) => Ok(Ident { name, span }),
            None => self.ident("a material, like PETG, al6061 or \"6061-T6\""),
        }
    }

    /// `printer { nozzle: 0.4 mm, layer: 0.2 mm }` or `variant small { width: 40 }`: `key: value`
    /// pairs, separated by commas or line breaks.
    fn settings(&mut self) -> PResult<Item> {
        let kw = self.ident("printer, variant or material")?;
        let start = kw.span;
        let name = if kw.name == "variant" {
            Some(self.ident("a variant name, like `variant small { width: 40 }`")?)
        } else if kw.name == "material" {
            Some(self.ident("a name for the material, like `material walnut { … }`")?)
        } else {
            None
        };
        let mut fields: Vec<(Ident, Expr)> = Vec::new();
        // `from al6061`: what it is like, but for the values given.
        if kw.name == "material" && matches!(self.peek(), Tok::Ident(w) if w == "from") {
            let from = self.ident("from")?;
            let base = self.material_name()?;
            let span = base.span;
            fields.push((from, Expr { kind: ExprKind::Name(base.name), span }));
            if !self.is_sym("{") && self.at_line_end() {
                return Ok(Item::Settings { kind: kw, name, fields, span: start.to(self.prev_span()) });
            }
        }
        if !self.is_sym("{") {
            let ex = if kw.name == "material" { "`material my_alloy from al6061 { yield: 310 MPa }`, or without `from` give its density, E and yield" } else if kw.name == "variant" { "`variant small { width: 40, wall: 2 }`" } else { "`printer { nozzle: 0.4 mm, layer: 0.2 mm, bed: size(256, 256, 256), material: PETG }`" };
            return Err(self.unexpected("`{`").fix(format!("write {ex}")));
        }
        self.bump();
        let outer = self.stmt_indent;
        loop {
            self.skip_newlines();
            match &self.t[self.pos].tok {
                Tok::Sym("}") => {
                    self.pos += 1;
                    break;
                }
                Tok::Eof => {
                    self.stmt_indent = outer;
                    return Err(Diag::error("E0105", format!("`{}` is not closed", kw.name), self.t[self.pos].span).fix("add `}` after the last value"));
                }
                _ => {}
            }
            let r = (|| {
                let key = self.ident("a name, like `nozzle: 0.4 mm`")?;
                if !self.eat_sym(":") {
                    return Err(self.unexpected("`:` after the name").fix(format!("write `{}: <value>`", key.name)));
                }
                let value = self.expr()?;
                if let Some((k, _)) = fields.iter().find(|(k, _)| k.name == key.name) {
                    let _ = k;
                    return Err(Diag::error("E0201", format!("`{}` is given twice", key.name), key.span).fix("keep one of them"));
                }
                fields.push((key, value));
                // Commas between values, or one per line.
                while self.eat_sym(",") {
                    self.skip_newlines();
                    if self.is_sym("}") {
                        break;
                    }
                    // `bed: 256, 256, 256`: the bed is one value.
                    if matches!(self.peek(), Tok::Num(..)) && fields.last().is_some_and(|(k, _)| k.name == "bed") {
                        return Err(self.unexpected("one value after `bed:`").fix("write the bed as `bed: size(256, 256, 256)`: width, depth, height"));
                    }
                    let key = self.ident("a name, like `nozzle: 0.4 mm`")?;
                    if !self.eat_sym(":") {
                        return Err(self.unexpected("`:` after the name").fix(format!("write `{}: <value>`", key.name)));
                    }
                    let value = self.expr()?;
                    if fields.iter().any(|(k, _)| k.name == key.name) {
                        return Err(Diag::error("E0201", format!("`{}` is given twice", key.name), key.span).fix("keep one of them"));
                    }
                    fields.push((key, value));
                }
                if !self.at_line_end() && !self.is_sym("}") {
                    let span = self.span();
                    return Err(Diag::error("E0102", format!("unexpected {} after a value", describe(self.peek())), span).fix("separate values with commas or put one per line"));
                }
                Ok(())
            })();
            if let Err(d) = r {
                self.diags.push(d);
                self.recover();
            }
            // `{ a: 1, b: 2 }` on one line: the `}` follows the last value.
            if self.is_sym("}") && !matches!(self.t[self.pos].tok, Tok::Newline { .. }) {
                self.pos += 1;
                break;
            }
        }
        self.stmt_indent = outer;
        Ok(Item::Settings { kind: kw, name, fields, span: start.to(self.prev_span()) })
    }

    /// One load or support line: `load 20 N at hook.tip toward -z`, `pressure 0.2 MPa on
    /// tank.inside`, `torque 2 N*m on shaft.end around +z`, `fixed wall.back, wall.side(-x)`,
    /// `gravity [toward -y]`.
    fn load_line(&mut self) -> PResult<LoadLine> {
        let kind = self.ident("load, pressure, torque, fixed or gravity")?;
        let mut clauses = Vec::new();
        let value = match kind.name.as_str() {
            "fixed" | "rests" => {
                let at = self.span();
                if self.at_line_end() {
                    return Err(Diag::error("E0110", format!("`{}` needs the faces that are held", kind.name), at).fix("e.g. `fixed hook.screws` (screwed or glued there) and `rests hook.back` (lies against the wall there: it pushes back, never pulls)"));
                }
                let first = self.additive()?;
                let mut items = vec![first];
                while self.eat_sym(",") {
                    items.push(self.additive()?);
                }
                let target = if items.len() == 1 {
                    items.pop().unwrap()
                } else {
                    let span = items[0].span.to(items[items.len() - 1].span);
                    Expr { kind: ExprKind::List(items), span }
                };
                clauses.push(Clause { kw: Ident { name: "on".into(), span: at }, value: Some(target) });
                None
            }
            "gravity" if self.at_line_end() || matches!(self.peek(), Tok::Ident(w) if LOAD_WORDS.contains(&w.as_str())) || matches!(self.peek(), Tok::Str(_)) => None,
            _ => {
                if self.at_line_end() {
                    let ex = match kind.name.as_str() {
                        "pressure" => "pressure 0.2 MPa on tank.inside",
                        "torque" => "torque 2 N*m on shaft.end around +z",
                        "gravity" => "gravity, or gravity toward -y",
                        "heat" => "heat 2 W in board, or heat 60 degC on base.bottom",
                        "ambient" => "ambient 35 degC, or ambient car",
                        "fan" => "fan 40 mm on box.grille toward -x",
                        "contact" => "contact paste between chip, sink",
                        _ => "load 20 N at hook.tip toward -z",
                    };
                    return Err(self.unexpected("how much").fix(format!("e.g. `{ex}`")));
                }
                let v = self.additive()?;
                // `heat pi_watts W in pi`: a number from a param, with its unit after it.
                Some(match self.peek().clone() {
                    Tok::Ident(w) if !LOAD_WORDS.contains(&w.as_str()) && crate::units::is_unit(&w) => self.in_unit(v, w),
                    _ => v,
                })
            }
        };
        while let Tok::Ident(w) = self.peek().clone() {
            // The next load, written deeper than this one to line up with it: a line of its own.
            if LOAD_KINDS.contains(&w.as_str()) {
                break;
            }
            // (`load 20 N on hook.tip along -z`, as features say which way they go.)
            let which_way = w == "along";
            if !LOAD_WORDS.contains(&w.as_str()) && !which_way {
                let span = self.span();
                let d = Diag::error("E0110", format!("`{w}` does not go in a load line"), span);
                return Err(match suggest(&w, LOAD_WORDS.iter().copied()) {
                    Some(x) => d.fix(format!("did you mean `{x}`?")),
                    None => d.fix("a load line is `load 20 N at hook.tip toward -z`: `at` a point or face, `on` faces it spreads over, `toward` a direction, `around` an axis (torque), `cycles: 10000` times it comes and goes, `for: 1 year` it stays on"),
                });
            }
            let mut kw = self.ident("at, on, toward or around")?;
            if which_way {
                kw.name = if kind.name == "torque" { "around" } else { "toward" }.into();
            }
            self.eat_sym(":");
            if self.at_line_end() {
                return Err(self.unexpected(&format!("a value after `{}`", kw.name)));
            }
            // `within x -90..-30, z 0..20`: the stretch of the faces it is about.
            if kw.name == "within" && matches!(self.peek(), Tok::Ident(w) if matches!(w.as_str(), "x" | "y" | "z")) {
                let start = self.span();
                let mut sides = Vec::new();
                loop {
                    let axis = self.ident("x, y or z")?;
                    self.eat_sym(":");
                    sides.push((axis, self.expr()?));
                    if !self.eat_sym(",") {
                        break;
                    }
                    if !matches!(self.peek(), Tok::Ident(w) if matches!(w.as_str(), "x" | "y" | "z")) {
                        return Err(self.unexpected("`x`, `y` or `z` and its stretch").fix(format!("`within` is of the whole line: for another face with a stretch of its own, write another `{}` line", kind.name)));
                    }
                }
                clauses.push(Clause { kw, value: Some(Expr { kind: ExprKind::Record(sides), span: start.to(self.prev_span()) }) });
                continue;
            }
            let mut value = self.additive()?;
            // `load 2 kg on tray.floor, tray.lip`: one load over all of them.
            if (self.is_sym(",") || self.is_word("and")) && (kw.name == "on" || kw.name == "between") {
                let mut items = vec![value];
                while self.eat_sym(",") || kw.name == "between" && self.eat_word("and") {
                    items.push(self.additive()?);
                }
                let span = items[0].span.to(items[items.len() - 1].span);
                value = Expr { kind: ExprKind::List(items), span };
            }
            if self.is_sym(",") && kw.name == "at" {
                return Err(self.unexpected("the end of this load line").fix(format!("a load acts at one point: write a `{0}` line for each, with its share of the load, or spread one over several faces: `{0} … on a.top, a.lip`", kind.name)));
            }
            clauses.push(Clause { kw, value: Some(value) });
        }
        let label = self.opt_str();
        let span = kind.span.to(self.prev_span());
        Ok(LoadLine { kind, value, clauses, label, span })
    }

    /// `loadcase hang { load 20 N at hook.tip toward -z \n fixed wall.back }`
    fn load_case(&mut self) -> PResult<Item> {
        let start = self.bump().span;
        let name = self.ident("a load case name, like `loadcase hang { … }`")?;
        self.expect_sym("{", "to start the load case")?;
        let outer = self.stmt_indent;
        let mut lines = Vec::new();
        loop {
            self.skip_newlines();
            match &self.t[self.pos].tok {
                Tok::Sym("}") => {
                    self.pos += 1;
                    break;
                }
                Tok::Eof => {
                    self.stmt_indent = outer;
                    return Err(Diag::error("E0105", "load case is not closed", self.t[self.pos].span).fix("add `}` after the last line"));
                }
                _ => {}
            }
            let r = (|| {
                if !matches!(self.peek(), Tok::Ident(w) if LOAD_KINDS.contains(&w.as_str())) {
                    let found = describe(self.peek());
                    let span = self.span();
                    return Err(Diag::error("E0110", format!("a load case holds load lines, found {found}"), span).fix("each line is one of: load, pressure, torque, fixed, gravity, heat, ambient, fan, contact"));
                }
                let l = self.load_line()?;
                if !matches!(self.peek(), Tok::Ident(w) if LOAD_KINDS.contains(&w.as_str())) {
                    self.end_statement("this load line")?;
                }
                Ok(l)
            })();
            match r {
                Ok(l) => lines.push(l),
                Err(d) => {
                    self.diags.push(d);
                    self.recover();
                }
            }
        }
        self.stmt_indent = outer;
        Ok(Item::Loads { case: Some(name), lines, span: start.to(self.prev_span()) })
    }

    /// `accept W0752 platform.track "why"`: the code, an optional part or `part.feature`, the reason.
    /// The code may be written as the digest shows it (`warning[W0752]`), and the feature with the
    /// face a warning names (`platform.track.side(-z)`).
    fn group(&mut self) -> PResult<Group> {
        const FORM: &str = "`group drivetrain { mid_gear, axle_gear }`, or `group drivetrain \"Drive train\" { … }`: the names of parts, and groups inside it";
        let start = self.bump().span;
        let name = self.ident("what to call the group").map_err(|d| d.fix(FORM))?;
        let title = self.opt_str().filter(|t| !t.trim().is_empty());
        self.expect_sym("{", "after the group's name").map_err(|d| d.fix(FORM))?;
        let (mut parts, mut groups) = (Vec::new(), Vec::new());
        loop {
            self.skip_newlines();
            if self.eat_sym("}") {
                break;
            }
            if self.eat_sym(",") {
                continue;
            }
            // (A part may be called `group`.)
            if matches!(self.peek(), Tok::Ident(w) if w == "group") && matches!(self.peek2(), Tok::Ident(_)) {
                groups.push(self.group()?);
                continue;
            }
            parts.push(self.ident("a part's name, or `}`").map_err(|d| d.fix(FORM))?);
        }
        Ok(Group { name, title, parts, groups, span: start.to(self.prev_span()) })
    }

    fn accept(&mut self) -> PResult<Item> {
        let start = self.bump().span;
        self.accept_rest(start)
    }
    /// The rest of an `accept` line after its first word.
    fn accept_rest(&mut self, start: Span) -> PResult<Item> {
        const FORM: &str = "accept W0752 platform.track \"pin slides here; print with supports\"";
        let code = match self.peek().clone() {
            Tok::Str(s) => {
                return Err(self.unexpected("a warning's code, without quotes").fix(format!("`accept {} … \"why\"`, e.g. `{FORM}`", s.trim())));
            }
            Tok::Ident(w) if matches!(w.as_str(), "warning" | "error" | "note") && matches!(self.peek2(), Tok::Sym("[")) => {
                self.bump();
                self.bump();
                let c = self.ident(&format!("a warning's code, e.g. `{FORM}`"))?;
                self.expect_sym("]", "after the code")?;
                c
            }
            _ => self.ident(&format!("a warning's code, e.g. `{FORM}`"))?,
        };
        // `accept W0752 at platform.track`: the place needs no word before it.
        if matches!(self.peek(), Tok::Ident(w) if w == "at" || w == "on") && matches!(self.peek2(), Tok::Ident(_)) {
            self.bump();
        }
        let path = if let Tok::Ident(_) = self.peek() {
            Some(self.dotted("a part or part.feature")?)
        } else {
            None
        };
        let Some(reason) = self.opt_str().filter(|r| !r.trim().is_empty()) else {
            return Err(self.unexpected("the reason the warning is kept, in quotes").fix(format!(
                "say why in quotes, e.g. `accept {}{} \"why this warning is right for the design\"`",
                code.name,
                path.as_ref().map(|p| format!(" {}", p.name)).unwrap_or_default()
            )));
        };
        Ok(Item::Accept { code, path, reason, span: start.to(self.prev_span()) })
    }

    fn precise(&mut self) -> PResult<Item> {
        let kind = self.ident("datum, tolerance or finish")?;
        let start = kind.span;
        let how = match kind.name.as_str() {
            "datum" => "`datum A arm.base.bottom`: a letter, then the face or hole the part is measured from",
            "finish" => "`finish arm.base.top Ra 1.6` (in \u{b5}m), or `finish arm Ra 3.2` for the whole part",
            _ => "`tolerance arm.bore H7` (a fit), `tolerance arm.bore 0.05` (plus or minus), `tolerance arm.bore limits [0, 0.02]`, `tolerance width(arm) 0.1`, `tolerance arm.base.top flatness 0.05`, `tolerance arm.bore position 0.1 to A, B`",
        };
        let word = if kind.name == "datum" { Some(self.ident("a letter for the datum").map_err(|d| d.fix(how))?) } else { None };
        if self.at_line_end() {
            return Err(self.unexpected("what it is of").fix(how));
        }
        let of = self.additive()?;
        if kind.name == "datum" {
            return Ok(Item::Precise { kind, of, word, value: None, to: Vec::new(), span: start.to(self.prev_span()) });
        }
        if self.at_line_end() {
            return Err(self.unexpected("how exact it is").fix(how));
        }
        let word = if matches!(self.peek(), Tok::Ident(_)) { Some(self.ident("how exact it is")?) } else { None };
        let value = if self.at_line_end() || self.is_word("to") { None } else { Some(self.additive()?) };
        let mut to = Vec::new();
        if self.is_word("to") {
            self.bump();
            to.push(self.ident("a datum's letter").map_err(|d| d.fix(how))?);
            while self.eat_sym(",") {
                to.push(self.ident("a datum's letter").map_err(|d| d.fix(how))?);
            }
        }
        if !self.at_line_end() {
            return Err(self.unexpected("the end of the line").fix(how));
        }
        Ok(Item::Precise { kind, of, word, value, to, span: start.to(self.prev_span()) })
    }

    fn weld(&mut self) -> PResult<Item> {
        const HOW: &str = "`weld arm to base fillet 4 mm` (a bead in the corner, its leg 4 mm, all round; `on arm.rib.side(+y)` for some sides only), or `weld a to b butt` (right through, end to end)";
        let start = self.bump().span;
        if self.at_line_end() {
            return Err(self.unexpected("the two parts to weld").fix(HOW));
        }
        let a = self.additive()?;
        if !self.is_word("to") {
            return Err(self.unexpected("`to`").fix(HOW));
        }
        self.bump();
        let b = self.additive()?;
        if !self.is_word("fillet") && !self.is_word("butt") {
            return Err(self.unexpected("`fillet` or `butt`").fix(HOW));
        }
        let kind = self.ident("fillet or butt")?;
        let size = if kind.name == "fillet" && !self.at_line_end() && !self.is_word("on") { Some(self.additive()?) } else { None };
        let checked = self.is_word("checked");
        if checked {
            self.bump();
        }
        let on = if self.is_word("on") {
            self.bump();
            let mut items = vec![self.additive()?];
            while self.eat_sym(",") {
                items.push(self.additive()?);
            }
            let span = items[0].span.to(items[items.len() - 1].span);
            Some(if items.len() == 1 { items.remove(0) } else { Expr { kind: ExprKind::List(items), span } })
        } else {
            None
        };
        Ok(Item::Weld { a, b, kind, size, checked, on, span: start.to(self.prev_span()) })
    }

    fn glue(&mut self) -> PResult<Item> {
        const HOW: &str = "`glue shelf to wall with superglue`, or `… with \"Titebond III\" 15 MPa` (what it takes, off its data sheet)";
        let start = self.bump().span;
        if self.at_line_end() {
            return Err(self.unexpected("the two parts to glue").fix(HOW));
        }
        let a = self.additive()?;
        if !self.is_word("to") {
            return Err(self.unexpected("`to`").fix(HOW));
        }
        self.bump();
        let b = self.additive()?;
        let with = if self.is_word("with") { Some(self.adhesive()?) } else { None };
        let takes = if self.at_line_end() { None } else { Some(self.additive()?) };
        if !self.at_line_end() {
            return Err(self.unexpected("the end of the line").fix(HOW));
        }
        Ok(Item::Glue { a, b, with, takes, span: start.to(self.prev_span()) })
    }

    /// `with superglue`, `with thermal tape`, `with "Titebond III" @"https://…"`.
    fn adhesive(&mut self) -> PResult<Adhesive> {
        self.bump();
        let start = self.span();
        let quoted = self.opt_str();
        let is_quoted = quoted.is_some();
        let mut words: Vec<String> = quoted.into_iter().collect();
        // (`double-sided tape` has a hyphen; the strength after it starts with a figure.)
        while !is_quoted && matches!(self.peek(), Tok::Ident(_)) && let Some(w) = self.spec_word() {
            words.push(w.replace('_', " "));
        }
        if words.is_empty() {
            return Err(self.unexpected("what holds them").fix("`with superglue`, `with epoxy`, `with wood glue`, `with thermal tape`, or a product by its name in quotes"));
        }
        let span = start.to(self.prev_span());
        let source = self.opt_source()?;
        Ok(Adhesive { name: words.join(" ").trim().to_string(), quoted: is_quoted, source, span })
    }

    fn hardware(&mut self) -> PResult<Item> {
        let start = self.bump().span;
        let mut words = Vec::new();
        let mut count = None;
        // `hardware "Draw latch, 40 mm" x2`: a thing the catalogue does not have, by any name.
        let custom = self.opt_str();
        let is_custom = custom.is_some();
        words.extend(custom);
        let mut sum = None;
        while !self.is_word("at") {
            // `x{n}`: worked out.
            if self.is_word("x") && matches!(self.peek2(), Tok::Sym("{" | "(")) {
                let kw = self.ident("the count")?;
                let close = if self.is_sym("{") { "}" } else { ")" };
                self.bump();
                let value = self.expr()?;
                self.expect_sym(close, "after the count")?;
                sum = Some(Clause { kw: Ident { name: "count".into(), span: kw.span }, value: Some(value) });
                count = Some(0);
                break;
            }
            let Some(w) = self.spec_word() else { break };
            if let Some(n) = w.strip_prefix('x').and_then(|n| n.parse::<u32>().ok()) {
                count = Some(n);
                break;
            }
            words.push(w);
        }
        let Some(count) = count else {
            let here = describe(self.peek());
            // `M4x{grip}`: a size is one that is sold.
            if self.is_sym("{") && words.last().is_some_and(|w| w.ends_with(['x', 'X'])) {
                return Err(Diag::error("E0107", format!("a size like `{}…` is written in figures: hardware comes in the sizes it is sold in, not worked out from a param", words.last().map_or("", |w| w.as_str())), start.to(self.prev_span()))
                    .fix("write the length, `hardware M4x20 socket head screw x4 at lid.screws`: the build says when it is too short or too long, and names the length that fits. A count can come from a param: `x{n}`"));
            }
            return Err(Diag::error("E0107", format!("hardware needs a count like `x4` after its words, before {here}"), start.to(self.prev_span()))
                .fix("the size, the kind in plain words, then the count: `hardware M3x14 countersunk x4 at lid.screws`, `hardware M3 heat-set insert x4 at box.inserts`; a count from a param is `x{n}`"));
        };
        self.in_hardware = true;
        let clauses = self.clauses();
        self.in_hardware = false;
        let mut clauses = clauses?;
        clauses.extend(sum);
        // (The note and the source are last, but what comes after them can only be one thing.)
        let (mut note, mut source, mut specs) = (None, None, Vec::new());
        while !self.at_line_end() {
            if self.eat_word("specs") {
                specs.extend(self.specs()?);
                continue;
            }
            if note.is_none() && matches!(self.peek(), Tok::Str(_)) {
                note = self.opt_str();
            } else if source.is_none() && self.is_sym("@") {
                source = self.opt_source()?;
            } else {
                self.in_hardware = true;
                let more = self.clauses();
                self.in_hardware = false;
                let more = more?;
                if more.is_empty() {
                    break;
                }
                clauses.extend(more);
            }
        }
        Ok(Item::Hardware { words, custom: is_custom, count, clauses, note, source, specs, span: start.to(self.prev_span()) })
    }

    // ---- expressions ----

    pub fn expr(&mut self) -> PResult<Expr> {
        let lo = self.comparison()?;
        if self.eat_sym("..") {
            let hi = self.comparison()?;
            let span = lo.span.to(hi.span);
            return Ok(Expr { kind: ExprKind::Range { lo: Box::new(lo), hi: Box::new(hi) }, span });
        }
        Ok(lo)
    }

    /// What an `if` asks: `a > 2`, or several with `and` and `or` (`and` first). Each is made of
    /// `if`s: `a or b` is `if a then a else b`, so the second is worked out only when it counts.
    fn condition(&mut self) -> PResult<Expr> {
        let mut lhs = self.condition_all()?;
        while self.eat_word("or") {
            let rhs = self.condition_all()?;
            lhs = either(lhs.clone(), lhs, rhs);
        }
        Ok(lhs)
    }

    fn condition_all(&mut self) -> PResult<Expr> {
        let mut lhs = self.condition_one()?;
        while self.eat_word("and") {
            let rhs = self.condition_one()?;
            lhs = either(lhs.clone(), rhs, lhs);
        }
        Ok(lhs)
    }

    /// One comparison, or several in brackets.
    fn condition_one(&mut self) -> PResult<Expr> {
        if self.is_sym("(") {
            let from = self.pos;
            self.bump();
            self.depth += 1;
            let inner = self.condition();
            self.depth -= 1;
            // (Else the bracket is part of a sum: `(a + 1) * 2 > b`.)
            if let Ok(e) = inner
                && matches!(&e.kind, ExprKind::Call { .. } | ExprKind::Binary { op: BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne, .. })
                && self.eat_sym(")")
                && (matches!(self.peek(), Tok::Ident(w) if matches!(w.as_str(), "then" | "or" | "and")) || self.is_sym(":") || self.is_sym(")"))
            {
                return Ok(e);
            }
            self.pos = from;
        }
        self.expr()
    }

    fn comparison(&mut self) -> PResult<Expr> {
        let lhs = self.additive()?;
        let op = match self.peek() {
            Tok::Sym("<") => BinOp::Lt,
            Tok::Sym("<=") => BinOp::Le,
            Tok::Sym(">") => BinOp::Gt,
            Tok::Sym(">=") => BinOp::Ge,
            Tok::Sym("==") => BinOp::Eq,
            Tok::Sym("!=") => BinOp::Ne,
            _ => return Ok(lhs),
        };
        self.bump();
        let rhs = self.additive()?;
        let span = lhs.span.to(rhs.span);
        Ok(Expr { kind: ExprKind::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) }, span })
    }

    fn additive(&mut self) -> PResult<Expr> {
        let mut lhs = self.multiplicative()?;
        loop {
            let op = match self.peek() {
                Tok::Sym("+") => BinOp::Add,
                Tok::Sym("-") => BinOp::Sub,
                _ => return Ok(lhs),
            };
            let plus = self.span();
            self.bump();
            // `200 +- 0.1` would read as 199.9. (Written so: a `let`'s value that begins with a
            // minus, put in after a `+`, stands elsewhere in the text.)
            if op == BinOp::Add && self.is_sym("-") && self.span().start == plus.end {
                return Err(Diag::error("E0101", "`+-` is not a sign here: it would read as plus minus 0.1, one number and not two", plus.to(self.span())).fix("a tolerance is a range: `check height(cap) in 199.9..200.1`"));
            }
            let rhs = self.multiplicative()?;
            let span = lhs.span.to(rhs.span);
            lhs = Expr { kind: ExprKind::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) }, span };
        }
    }

    fn multiplicative(&mut self) -> PResult<Expr> {
        let mut lhs = self.unary()?;
        loop {
            let op = match self.peek() {
                Tok::Sym("*") => BinOp::Mul,
                Tok::Sym("/") => BinOp::Div,
                Tok::Sym("%") => BinOp::Rem,
                _ => return Ok(lhs),
            };
            self.bump();
            let mut rhs = self.unary()?;
            // `3/8 inch` is a fraction of an inch, as it is said, not 3 for every 8 inches.
            if op == BinOp::Div
                && let ExprKind::Num { value, unit } = &mut rhs.kind
                && value.fract() == 0.0
                && unit.as_deref().is_some_and(|u| matches!(u, "inch" | "ft"))
            {
                let over = match &mut lhs.kind {
                    ExprKind::Binary { op: BinOp::Mul, rhs, .. } => &mut rhs.kind,
                    k => k,
                };
                if let ExprKind::Num { value: v, unit: none @ None } = over
                    && v.fract() == 0.0
                {
                    *none = unit.take();
                }
            }
            let span = lhs.span.to(rhs.span);
            lhs = Expr { kind: ExprKind::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) }, span };
        }
    }

    fn unary(&mut self) -> PResult<Expr> {
        if self.is_sym("-") || self.is_sym("+") {
            let neg = self.is_sym("-");
            let start = self.bump().span;
            let e = self.unary()?;
            let span = start.to(e.span);
            return Ok(if neg { Expr { kind: ExprKind::Neg(Box::new(e)), span } } else { e });
        }
        self.postfix()
    }

    fn postfix(&mut self) -> PResult<Expr> {
        let mut e = self.primary()?;
        loop {
            if self.is_sym(".") {
                self.bump();
                let field = self.ident("a name after `.`")?;
                let span = e.span.to(field.span);
                e = Expr { kind: ExprKind::Field { base: Box::new(e), field }, span };
            } else if self.is_sym("(") && self.touches() {
                // A call only when `(` touches the callee: `f(x)` not `f (x)`.
                let mut args = self.args()?;
                let span = e.span.to(self.prev_span());
                let own = |a: &Arg| a.name.is_none();
                if args.iter().any(|a| own(a) && matches!(a.value.kind, ExprKind::For { .. })) {
                    let (items, rest): (Vec<_>, Vec<_>) = args.into_iter().partition(own);
                    let list = Expr { kind: ExprKind::List(items.into_iter().map(|a| a.value).collect()), span };
                    args = vec![Arg { name: None, value: list }];
                    args.extend(rest);
                }
                // `revolve([0, 0], [10, 0], [10, 20], …)`: the outline's points, without `polygon`.
                if matches!(&e.kind, ExprKind::Name(n) if n == "revolve") && args.iter().find(|a| own(a)).is_some_and(|a| matches!(a.value.kind, ExprKind::List(_))) {
                    let (points, rest): (Vec<_>, Vec<_>) = args.into_iter().partition(own);
                    let polygon = Expr { kind: ExprKind::Name("polygon".into()), span: e.span };
                    args = vec![Arg { name: None, value: Expr { kind: ExprKind::Call { callee: Box::new(polygon), args: points }, span } }];
                    args.extend(rest);
                }
                // What other languages call these two.
                if let ExprKind::Name(n) = &mut e.kind {
                    match n.as_str() {
                        "ceil" => *n = "round_up".into(),
                        "floor" => *n = "round_down".into(),
                        _ => {}
                    }
                }
                e = Expr { kind: ExprKind::Call { callee: Box::new(e), args }, span };
            } else if self.is_sym("[") && self.touches() {
                self.bump();
                self.depth += 1;
                let index = self.expr()?;
                self.depth -= 1;
                self.expect_sym("]", "to close the index")?;
                let span = e.span.to(self.prev_span());
                e = Expr { kind: ExprKind::Index { base: Box::new(e), index: Box::new(index) }, span };
            } else {
                return Ok(e);
            }
        }
    }

    fn args(&mut self) -> PResult<Vec<Arg>> {
        self.expect_sym("(", "")?;
        self.depth += 1;
        let mut args = Vec::new();
        while !self.is_sym(")") {
            let name = if matches!(self.peek(), Tok::Ident(_)) && matches!(self.peek2(), Tok::Sym(":")) {
                let n = self.ident("an argument name")?;
                self.bump();
                Some(n)
            } else {
                None
            };
            // `polygon([0, 0], for i in 1..5: [i, 2], h: 4)`: an item of the points it is among.
            let each = name.is_none() && matches!(self.peek(), Tok::Ident(w) if w == "for") && matches!(self.peek2(), Tok::Ident(_));
            let mut value = if each { self.for_item()? } else { self.arg_value()? };
            // `[34, 20] r 14`: the corner's radius after its point.
            if let ExprKind::List(xy) = &mut value.kind
                && xy.len() == 2
                && matches!(self.peek(), Tok::Ident(w) if CORNER.contains(&w.as_str()))
                && !matches!(self.peek2(), Tok::Sym(":"))
            {
                self.bump();
                xy.push(self.postfix()?);
                value.span = value.span.to(self.prev_span());
            }
            args.push(Arg { name, value });
            // `load: 5 kg at hook.tip toward -z`: where a load acts and which way, read as its own
            // `at:` and `toward:` arguments.
            while matches!(self.peek(), Tok::Ident(w) if w == "at" || w == "toward") && !matches!(self.peek2(), Tok::Sym(":")) {
                let kw = self.ident("`at` or `toward`")?;
                let value = self.expr()?;
                args.push(Arg { name: Some(kw), value });
            }
            if !self.eat_sym(",") {
                break;
            }
        }
        self.depth -= 1;
        if !self.is_sym(")") {
            let d = self.unexpected("`,` or `)` in the argument list");
            return Err(d.fix("separate arguments with commas"));
        }
        self.bump();
        Ok(args)
    }

    /// An argument: an expression, or a phrase of words like `M3 countersunk clearance`.
    fn arg_value(&mut self) -> PResult<Expr> {
        // `load at hook.tip` is a value and where it acts, not a phrase. A size written with
        // other signs is a word of a phrase too: `608 bearing`, `6x3 magnet`, `M3x5.7 insert`.
        self.peek();
        let from = self.pos;
        let start = self.span();
        // (`4 mm wood screw`: a size with its unit, then what it is the size of.)
        let mm = matches!(&self.t[from].tok, Tok::Num(_, Some(u)) if u == "mm")
            && matches!(self.t.get(from + 1).map(|t| &t.tok), Some(Tok::Ident(w)) if !matches!(w.as_str(), "at" | "toward" | "if" | "then" | "else" | "for" | "to"))
            && !matches!(self.t.get(from + 2).map(|t| &t.tok), Some(Tok::Sym(":" | "(" | "." | "[")));
        if matches!(&self.t[from].tok, Tok::Ident(w) if w != "if") || matches!(self.t[from].tok, Tok::Num(_, None)) || mm {
            let first = self.spec_word();
            // `40x10` alone: a number is not followed at once by a name in a value.
            let size = matches!((&self.t[from].tok, &self.t[from + 1].tok), (Tok::Num(..), Tok::Ident(_))) && self.pos > from + 1;
            let more = matches!(self.peek(), Tok::Ident(w) if w != "at") && !matches!(self.peek2(), Tok::Sym(":"));
            if let Some(first) = first.filter(|_| size || more) {
                let mut words = vec![first];
                while !self.is_word("at") {
                    let Some(w) = self.spec_word() else { break };
                    words.push(w);
                }
                // `twist(turn deg)`: one name and a unit is that value in it, as `(turn) deg` is.
                if let ([_, unit], Tok::Ident(name)) = (&words[..], &self.t[from].tok)
                    && matches!(unit.as_str(), "deg" | "mm" | "cm")
                    && words[0] == *name
                    && self.pos == from + 2
                {
                    let (name, span) = (name.clone(), self.t[from].span);
                    self.pos = from + 1;
                    return Ok(self.in_unit(Expr { kind: ExprKind::Name(name), span }, unit.clone()));
                }
                return Ok(Expr { kind: ExprKind::Words(words), span: start.to(self.prev_span()) });
            }
            self.pos = from;
        }
        self.expr()
    }

    fn list_item(&mut self) -> PResult<Expr> {
        let each = matches!(self.peek(), Tok::Ident(w) if w == "for") && matches!(self.peek2(), Tok::Ident(_));
        if each { self.for_item() } else { self.expr() }
    }

    /// `for i in 0..8: [i * 5, 0]`, an item of a list.
    fn for_item(&mut self) -> PResult<Expr> {
        const FORM: &str = "write it like `[for i in 0..8: [i * 5, 0]]` (i is 0, 1, … 8, both ends included), or `[for p in pts: [p[1], 5]]` for each item of a list; `[for i in 0..8 if i != 4: …]` leaves some out";
        let start = self.bump().span;
        self.for_names(start, FORM)
    }

    /// `i in 0..8: …` or, one inside the other, `i in 0..8, j in 0..3: …`.
    fn for_names(&mut self, start: Span, form: &str) -> PResult<Expr> {
        let var = self.ident("a name for the number, like i")?;
        if !self.is_word("in") {
            return Err(self.unexpected("`in` after the name").fix(form));
        }
        self.bump();
        let range = self.expr()?;
        let (lo, hi) = match range.kind {
            ExprKind::Range { lo, hi } => (lo, Some(hi)),
            _ => (Box::new(range), None),
        };
        // `if i % 5 != 0: …`: only those of them.
        let when = if self.is_word("if") {
            let at = self.bump().span;
            Some((self.condition()?, at))
        } else {
            None
        };
        if self.is_word("step") {
            let e = self.unexpected("`:` after the range");
            return Err(e.fix(format!("a `for` counts by ones (`step` is for a `param`'s range): multiply in the body, `[for i in -11..11: 6*i]` for -66 to 66 by 6; {form}")));
        }
        let body = if when.is_none() && self.is_sym(",") && matches!(self.peek2(), Tok::Ident(_)) {
            self.bump();
            self.for_names(start, form)?
        } else if self.eat_sym(":") {
            self.list_item()?
        } else {
            return Err(self.unexpected("`:` after the range").fix(form));
        };
        // (An `if` with no `else`: read as an item of a list.)
        let body = match when {
            Some((when, at)) => Expr {
                span: at.to(body.span),
                kind: ExprKind::Call { callee: Box::new(Expr { kind: ExprKind::Name("if".into()), span: at }), args: [when, body].into_iter().map(|value| Arg { name: None, value }).collect() },
            },
            None => body,
        };
        Ok(Expr { span: start.to(body.span), kind: ExprKind::For { var, lo, hi, body: Box::new(body) } })
    }

    fn primary(&mut self) -> PResult<Expr> {
        let span = self.span();
        match self.peek().clone() {
            Tok::Num(value, unit) => {
                self.bump();
                Ok(Expr { kind: ExprKind::Num { value, unit }, span })
            }
            Tok::Str(s) => {
                self.bump();
                Ok(Expr { kind: ExprKind::Str(s), span })
            }
            // `if i == 1 then 4 else 2`: one value or the other.
            Tok::Ident(w) if w == "if" && !matches!(self.peek2(), Tok::Sym(":" | "," | ")" | "=")) => {
                self.bump();
                let when = self.condition()?;
                let word = |p: &mut Self, w: &str| -> PResult<()> {
                    if !matches!(p.peek(), Tok::Ident(x) if x == w) {
                        return Err(p.unexpected(&format!("`{w}`")).fix("one value or the other is `if a > b then 4 else 2`, both always written; for more than two, another `if` after `else`"));
                    }
                    p.bump();
                    Ok(())
                };
                word(self, "then")?;
                let yes = self.additive()?;
                word(self, "else")?;
                let no = self.additive()?;
                let whole = span.to(no.span);
                let args = [when, yes, no].into_iter().map(|value| Arg { name: None, value }).collect();
                Ok(Expr { kind: ExprKind::Call { callee: Box::new(Expr { kind: ExprKind::Name("if".into()), span }), args }, span: whole })
            }
            Tok::Ident(w) => {
                self.bump();
                let kind = match w.as_str() {
                    "true" => ExprKind::Bool(true),
                    "false" => ExprKind::Bool(false),
                    _ => ExprKind::Name(w),
                };
                Ok(Expr { kind, span })
            }
            Tok::Sym("(") => {
                self.bump();
                self.depth += 1;
                let e = self.expr()?;
                self.depth -= 1;
                if self.is_sym(",") {
                    return Err(Diag::error("E0101", "a pair in parentheses is not a value here", span.to(e.span)).fix("a place is `at {x: 12, y: 5}` (with `z:` too, or on a face without it), several are `at [{…}, {…}]`; a point of an outline is `[12, 5]`"));
                }
                self.expect_sym(")", "to close the parenthesis")?;
                // `(h + 4) mm`: a sum in the unit behind it (`in` is a word before it is an inch, as `at` is).
                match self.peek().clone() {
                    Tok::Ident(w) if !LOAD_WORDS.contains(&w.as_str()) && crate::units::is_unit(&w) && !matches!(self.peek2(), Tok::Sym(":" | "=" | "." | "(" | "[")) => Ok(self.in_unit(e, w)),
                    _ => Ok(e),
                }
            }
            Tok::Sym("[") => {
                self.bump();
                self.depth += 1;
                let mut items = Vec::new();
                while !self.is_sym("]") {
                    // `[34, 20, r: 14]`: the corner's radius by its name.
                    if items.len() == 2 && matches!(self.peek(), Tok::Ident(w) if CORNER.contains(&w.as_str())) && matches!(self.peek2(), Tok::Sym(":")) {
                        self.bump();
                        self.bump();
                    }
                    items.push(self.list_item()?);
                    if !self.eat_sym(",") {
                        break;
                    }
                }
                self.depth -= 1;
                if self.is_sym(":") && matches!(items.last(), Some(Expr { kind: ExprKind::Name(_), .. })) {
                    return Err(self.unexpected("`]` to close the list").fix("a point with a name goes straight in the shape's brackets, not in a list: `polygon([0, 0], right: [19, 0], [19, 4], h: 5)`"));
                }
                self.expect_sym("]", "to close the list")?;
                Ok(Expr { kind: ExprKind::List(items), span: span.to(self.prev_span()) })
            }
            Tok::Sym("{") => {
                self.bump();
                self.depth += 1;
                let mut fields = Vec::new();
                while !self.is_sym("}") {
                    let k = self.ident("a coordinate name like x, y, z")?;
                    if self.is_sym("}") && fields.is_empty() {
                        return Err(self.unexpected("`:` after the coordinate name").fix(format!("a value is written by its name, without braces: `{0}`, or `{0} W` to give a plain number its unit", k.name)));
                    }
                    self.expect_sym(":", "after the coordinate name")?;
                    fields.push((k, self.expr()?));
                    if !self.eat_sym(",") {
                        break;
                    }
                }
                self.depth -= 1;
                self.expect_sym("}", "to close the coordinates")?;
                Ok(Expr { kind: ExprKind::Record(fields), span: span.to(self.prev_span()) })
            }
            Tok::Sym(",") => Err(self.unexpected("a value").fix("several values go in a list: `[a.top.edges, b.top.edges]`")),
            _ => Err(self.unexpected("a value")),
        }
    }
}

/// A token as written, for names put back together from tokens (`side(-z)`).
fn describe_bare(t: &Tok) -> String {
    match t {
        Tok::Ident(w) => w.clone(),
        Tok::Num(v, Some(u)) => format!("{v}{u}"),
        Tok::Num(v, None) => format!("{v}"),
        Tok::Sym(s) => s.to_string(),
        _ => String::new(),
    }
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::Ident(w) => format!("`{w}`"),
        Tok::Num(v, Some(u)) => format!("`{v} {u}`"),
        Tok::Num(v, None) => format!("`{v}`"),
        Tok::Str(s) => format!("\"{s}\""),
        Tok::Newline { .. } => "end of line".into(),
        Tok::Sym(s) => format!("`{s}`"),
        Tok::Eof => "end of file".into(),
    }
}

/// A number with no unit written (`60`, `-5`).
fn plain(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Num { unit, .. } => unit.is_none(),
        ExprKind::Neg(x) => plain(x),
        _ => false,
    }
}

fn in_unit(e: &mut Expr, u: &str) {
    match &mut e.kind {
        ExprKind::Num { unit, .. } => *unit = Some(u.to_string()),
        ExprKind::Neg(x) => in_unit(x, u),
        _ => {}
    }
}

/// `"#e8823a"` or `"#e83"` (the `#` optional) as `#e8823a`.
fn parse_hex(s: &str) -> Option<String> {
    let h = s.trim().trim_start_matches('#');
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match h.len() {
        6 => Some(format!("#{}", h.to_ascii_lowercase())),
        3 => Some(format!("#{}", h.chars().flat_map(|c| [c, c]).collect::<String>().to_ascii_lowercase())),
        _ => None,
    }
}
