//! Recursive-descent parser. Collects every error it can (recovering at line boundaries),
//! because an agent fixes all reported problems in one edit.

use crate::ast::*;
use crate::diag::{Diag, Span, suggest};
use crate::lexer::{SAME_LINE, Tok, Token, lex};

/// Words that start a clause after a feature's shape.
pub const CLAUSE_WORDS: &[&str] = &["on", "in", "at", "through", "up_to", "tilt", "spin", "toward", "along", "repeat", "mirror", "draft", "align", "to", "joint", "nut", "hinge", "slide", "range", "with", "follows", "ratio", "continuity", "wrap", "between"];
const ITEM_WORDS: &[&str] = &["design", "use", "include", "param", "let", "part", "component", "catalog", "sketch", "assembly", "check", "require", "hardware", "accept", "printer", "variant", "load", "pressure", "torque", "fixed", "gravity", "loadcase", "heat", "ambient", "fan"];
/// The fields of a `catalog` besides its table.
pub const CATALOG_FIELDS: &[&str] = &["kind", "words", "group", "hole", "depth", "fit", "hex", "cutout", "corner", "sits", "look", "usual", "example", "note"];
/// Words after a load line's value: where it acts and which way.
const LOAD_WORDS: &[&str] = &["at", "on", "toward", "around", "cycles", "for", "in"];
/// Words the parser reads that do nothing yet: not offered in fix lines.
const UNBUILT: &[&str] = &["joint"];
/// Words that start a clause only in an `assembly` line: the joints beyond hinge and slide
/// (`ball`, `screw … lead 1.5`, `gear pinion`, `belt pulley`, `cam camshaft`, `roller: 4`,
/// `continuous`) and
/// the mates (`mate lid.rim to base.rim`, `align pcb.mount to box.pilots`).
pub const ASSEMBLY_WORDS: &[&str] = &["ball", "screw", "lead", "gear", "belt", "cam", "roller", "mate", "continuous"];

pub fn parse(src: &str) -> (File, Vec<Diag>) {
    parse_at(src, 0)
}

/// Parse a file whose text starts at `base` in a design's spans (a file it uses or includes):
/// every span is offset by `base`, so spans from different files never collide.
pub fn parse_at(src: &str, base: u32) -> (File, Vec<Diag>) {
    let tokens = match lex(src) {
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
    let mut p = Parser { src: src.to_string(), base, t: tokens, pos: 0, depth: 0, stmt_indent: 0, diags: vec![], in_assembly: false, part_name: String::new(), accepts: vec![] };
    let mut items = p.file();
    items.append(&mut p.accepts);
    (File { items }, p.diags)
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
    /// Inside an `assembly` block: its own clause words count too (`ASSEMBLY_WORDS`).
    in_assembly: bool,
    /// The part whose features are being read (for fix lines that name it).
    part_name: String,
    /// `accept` lines written inside parts: lines of the design, naming the part.
    accepts: Vec<Item>,
}

type PResult<T> = Result<T, Diag>;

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
                Ok(item) => items.push(item),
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
                let d = self.unexpected("an item (design, param, let, part, assembly, check, require, hardware)");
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
            "part" => Item::Part(self.part()?),
            // `reference phone { … }` is `part phone reference { … }`.
            "reference" if matches!(self.peek2(), Tok::Ident(_)) => {
                let kw = Ident { name: "reference".into(), span: self.span() };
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
            "assembly" => self.assembly()?,
            "check" | "require" => {
                self.bump();
                let expr = self.expr()?;
                let source = self.opt_source()?;
                let span = start.to(self.prev_span());
                if kw == "check" { Item::Check { expr, source, span } } else { Item::Require { expr, source, span } }
            }
            "hardware" => self.hardware()?,
            "accept" => self.accept()?,
            "printer" | "variant" => self.settings()?,
            // `heat`, `ambient` and `fan` are the thermal and airflow lines (ploceus-eval `sim`).
            "load" | "pressure" | "torque" | "fixed" | "gravity" | "heat" | "ambient" | "fan" => {
                let line = self.load_line()?;
                Item::Loads { case: None, span: line.span, lines: vec![line] }
            }
            "loadcase" => self.load_case()?,
            other => {
                let mut d = Diag::error("E0103", format!("`{other}` does not start an item"), start);
                if let Tok::Sym("=") = self.peek2() {
                    d = d.fix("features go inside a part { … } block; top-level values use `let` or `param`");
                } else if let Some(s) = suggest(other, ITEM_WORDS.iter().copied()) {
                    d = d.fix(format!("did you mean `{s}`?"));
                } else {
                    d = d.fix(format!("items start with one of: {} (a bought object: `part phone reference {{ … }}`)", ITEM_WORDS.iter().filter(|w| !UNBUILT.contains(w)).copied().collect::<Vec<_>>().join(", ")));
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
                _ => return Err(Diag::error("E0104", "a parameter range is written lo..hi", r.span).fix("e.g. `in 2..6`")),
            }
        } else {
            None
        };
        let source = self.opt_source()?;
        let doc = self.opt_str();
        Ok(Param { name, value, range, source, doc, span: start.to(self.prev_span()) })
    }

    fn part(&mut self) -> PResult<Part> {
        let start = self.bump().span;
        let name = self.ident("a part name")?;
        let mut modifiers = Vec::new();
        while !self.is_sym("{") {
            if self.is_sym("=") {
                let eq = self.bump().span;
                return Err(Diag::error("E0101", "a part's features go inside `{ … }`, not after `=`", eq)
                    .fix(format!("write `part {} reference {{ body = std.nema17() at … }}`", name.name)));
            }
            let key = self.ident("`{` to start the part's features")?;
            if !matches!(key.name.as_str(), "reference" | "fixed" | "material" | "print" | "dropped" | "color" | "colour" | "endless") {
                return Err(Diag::error("E0108", format!("`{}` is not something a part can be", key.name), key.span)
                    .fix("after the part's name come only `reference` (a bought object), `fixed` (immovable world geometry like a desk or wall), `material PETG`, `print: -y` (the side on the bed, when not its bottom) and `dropped` (moved to where it comes to rest) and `color \"#e8823a\"` (how it is drawn) and `endless: y` (a reference that goes on past the model along y, like a cable bundle or a rail): `part phone reference dropped {`, `part box material PETG color \"#e8823a\" {`"));
            }
            let value = if matches!(key.name.as_str(), "color" | "colour") {
                // `color "#e8823a"`: how the part is drawn (and exported). Parts without one
                // are drawn in the default blue.
                self.eat_sym(":");
                let at = self.span();
                let Some(s) = self.opt_str() else {
                    return Err(Diag::error("E0108", "`color` takes a filament colour or a hex colour in quotes", key.span).fix("`part lid color \"galaxy black\" {` or `part lid color \"#e8823a\" {`"));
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
            } else if key.name == "print" {
                // `print: -y`: the side of the part that lies on the bed.
                if !self.eat_sym(":") {
                    return Err(Diag::error("E0108", "`print` says which side lies on the bed", key.span).fix("`part car print: -y {`: its -y side on the bed (one of +x, -x, +y, -y, +z, -z; -z, as modelled, is the default; `flipped` is +z, upside down)"));
                }
                let at = self.span();
                let sign = if self.eat_sym("-") { "-" } else if self.eat_sym("+") { "+" } else { "" };
                let axis = self.ident("a side: +x, -x, +y, -y, +z or -z")?;
                // `print: flipped`: upside down, its top on the bed.
                if sign.is_empty() && axis.name == "flipped" {
                    modifiers.push((key, Some(Ident { name: "+z".into(), span: axis.span })));
                    continue;
                }
                // `print: auto`: the side is picked for support, strength and bed contact.
                if sign.is_empty() && axis.name == "auto" {
                    modifiers.push((key, Some(Ident { name: "auto".into(), span: axis.span })));
                    continue;
                }
                if sign.is_empty() || !matches!(axis.name.as_str(), "x" | "y" | "z") {
                    return Err(Diag::error("E0108", format!("`print: {sign}{}` is not a side", axis.name), at.to(axis.span)).fix("`print: -y` (the -y side on the bed): one of +x, -x, +y, -y, +z, -z, `flipped` (upside down), or `auto` (picked for support, strength and bed contact)"));
                }
                Some(Ident { name: format!("{sign}{}", axis.name), span: at.to(axis.span) })
            } else if self.eat_sym(":") || key.name == "material" {
                Some(self.ident("a value")?)
            } else {
                None
            };
            modifiers.push((key, value));
        }
        self.part_name = name.name.clone();
        let features = self.feature_block();
        self.part_name.clear();
        Ok(Part { name, modifiers, features: features?, span: start.to(self.prev_span()) })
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
            match self.feature() {
                Ok(f) => features.push(f),
                Err(d) => {
                    self.diags.push(d);
                    self.recover();
                }
            }
        }
        self.stmt_indent = outer;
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
        if !self.is_sym("=") {
            let d = self.unexpected("`=` after the feature name");
            return Err(d.fix(format!("every feature line is `{} = <shape or operation> …`", name.name)));
        }
        self.bump();
        let op = match self.peek().clone() {
            Tok::Ident(w) if w == "fillet" || w == "chamfer" => {
                let kind = self.ident("fillet or chamfer")?;
                let edges = self.postfix()?;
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
            if !self.is_clause_word(&w) {
                let span = self.span();
                let mut d = Diag::error("E0106", format!("`{w}` is not a clause"), span);
                // Sizes go inside the shape's parentheses, not after it.
                const SIZES: &[&str] = &["depth", "h", "height", "d", "r", "w", "t", "thickness", "width", "length"];
                d = if w == "around" {
                    d.fix("copies turned about an axis are written `repeat 6 around z` (6 in all, about the part's z axis); on a round face, `on hub.side at around(6)`")
                } else if SIZES.contains(&w.as_str()) {
                    d.fix(format!("sizes go inside the shape's parentheses: `cut box(20, 10, {w}: 5) on …`, `hole(d: 3, depth: 6)`"))
                } else { match suggest(&w, CLAUSE_WORDS.iter().copied()) {
                    Some(s) => d.fix(format!("did you mean `{s}`?")),
                    None => d.fix(format!("clauses are: {}", CLAUSE_WORDS.iter().filter(|w| !UNBUILT.contains(w)).copied().collect::<Vec<_>>().join(", "))),
                } };
                return Err(d);
            }
            let kw = self.ident("a clause")?;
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
                } else if kw.name == "at" && self.is_sym(",") {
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
        CLAUSE_WORDS.contains(&w) || (self.in_assembly && ASSEMBLY_WORDS.contains(&w))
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
        // These name a part, so a part of the file by that name is what is meant.
        self.in_assembly
            && matches!(kw, "with" | "follows" | "on" | "gear" | "belt" | "cam")
            && self.t.windows(2).any(|p| matches!((&p[0].tok, &p[1].tok), (Tok::Ident(a), Tok::Ident(b)) if a == "part" && *b == w))
    }

    fn assembly(&mut self) -> PResult<Item> {
        let start = self.bump().span;
        self.expect_sym("{", "to start the assembly")?;
        let outer = self.stmt_indent;
        let mut lines = Vec::new();
        loop {
            self.skip_newlines();
            match &self.t[self.pos].tok {
                Tok::Sym("}") => {
                    self.pos += 1;
                    break;
                }
                Tok::Eof => return Err(Diag::error("E0105", "assembly is not closed", self.t[self.pos].span).fix("add `}`")),
                _ => {}
            }
            self.in_assembly = true;
            let r = (|| {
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
                self.end_statement("this assembly line")?;
                Ok(Statement { subject, clauses, label, span })
            })();
            self.in_assembly = false;
            match r {
                Ok(s) => lines.push(s),
                Err(d) => {
                    self.diags.push(d);
                    self.recover();
                }
            }
        }
        self.stmt_indent = outer;
        Ok(Item::Assembly { lines, span: start.to(self.prev_span()) })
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
        let clauses = self.clauses()?;
        Ok(Item::Include { path, args, name, clauses, span: start.to(self.prev_span()) })
    }

    /// `printer { nozzle: 0.4 mm, layer: 0.2 mm }` or `variant small { width: 40 }`: `key: value`
    /// pairs, separated by commas or line breaks.
    fn settings(&mut self) -> PResult<Item> {
        let kw = self.ident("printer or variant")?;
        let start = kw.span;
        let name = if kw.name == "variant" {
            Some(self.ident("a variant name, like `variant small { width: 40 }`")?)
        } else {
            None
        };
        if !self.is_sym("{") {
            let ex = if kw.name == "variant" { "`variant small { width: 40, wall: 2 }`" } else { "`printer { nozzle: 0.4 mm, layer: 0.2 mm, bed: size(256, 256, 256), material: PETG }`" };
            return Err(self.unexpected("`{`").fix(format!("write {ex}")));
        }
        self.bump();
        let outer = self.stmt_indent;
        let mut fields: Vec<(Ident, Expr)> = Vec::new();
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
            "fixed" => {
                let at = self.span();
                if self.at_line_end() {
                    return Err(Diag::error("E0110", "`fixed` needs the faces that are held", at).fix("e.g. `fixed wall.back` or `fixed base.bottom, base.side(-x)`"));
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
                        "fan" => "fan 40 mm on box.grille",
                        _ => "load 20 N at hook.tip toward -z",
                    };
                    return Err(self.unexpected("how much").fix(format!("e.g. `{ex}`")));
                }
                Some(self.additive()?)
            }
        };
        while let Tok::Ident(w) = self.peek().clone() {
            if !LOAD_WORDS.contains(&w.as_str()) {
                let span = self.span();
                let d = Diag::error("E0110", format!("`{w}` does not go in a load line"), span);
                return Err(match suggest(&w, LOAD_WORDS.iter().copied()) {
                    Some(x) => d.fix(format!("did you mean `{x}`?")),
                    None => d.fix("a load line is `load 20 N at hook.tip toward -z`: `at` a point or face, `on` faces it spreads over, `toward` a direction, `around` an axis (torque), `cycles: 10000` times it comes and goes, `for: 1 year` it stays on"),
                });
            }
            let kw = self.ident("at, on, toward or around")?;
            self.eat_sym(":");
            if self.at_line_end() {
                return Err(self.unexpected(&format!("a value after `{}`", kw.name)));
            }
            let value = self.additive()?;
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
                if !matches!(self.peek(), Tok::Ident(w) if matches!(w.as_str(), "load" | "pressure" | "torque" | "fixed" | "gravity" | "heat" | "ambient" | "fan")) {
                    let found = describe(self.peek());
                    let span = self.span();
                    return Err(Diag::error("E0110", format!("a load case holds load lines, found {found}"), span).fix("each line is one of: load, pressure, torque, fixed, gravity, heat, ambient, fan"));
                }
                let l = self.load_line()?;
                self.end_statement("this load line")?;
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
            let first = self.ident("a part or part.feature")?;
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
            Some(Ident { name, span })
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

    fn hardware(&mut self) -> PResult<Item> {
        let start = self.bump().span;
        let mut words = Vec::new();
        let mut count = None;
        // `hardware "Draw latch, 40 mm" x2`: a thing the catalogue does not have, by any name.
        let custom = self.opt_str();
        let is_custom = custom.is_some();
        words.extend(custom);
        while !self.is_word("at") {
            let Some(w) = self.spec_word() else { break };
            if let Some(n) = w.strip_prefix('x').and_then(|n| n.parse::<u32>().ok()) {
                count = Some(n);
                break;
            }
            words.push(w);
        }
        let Some(count) = count else {
            let here = describe(self.peek());
            return Err(Diag::error("E0107", format!("hardware needs a count like `x4` after its words, before {here}"), start.to(self.prev_span()))
                .fix("the size, the kind in plain words, then the count: `hardware M3x14 countersunk x4 at lid.screws`, `hardware M3 heat-set insert x4 at box.inserts`"));
        };
        let clauses = self.clauses()?;
        let note = self.opt_str();
        Ok(Item::Hardware { words, custom: is_custom, count, clauses, note, span: start.to(self.prev_span()) })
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
            self.bump();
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
                _ => return Ok(lhs),
            };
            self.bump();
            let rhs = self.unary()?;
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
            } else if self.is_sym("(") && self.t[self.pos].span.start == self.prev_span().end {
                // A call only when `(` touches the callee: `f(x)` not `f (x)`.
                let args = self.args()?;
                let span = e.span.to(self.prev_span());
                e = Expr { kind: ExprKind::Call { callee: Box::new(e), args }, span };
            } else if self.is_sym("[") && self.t[self.pos].span.start == self.prev_span().end {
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
            let value = self.arg_value()?;
            args.push(Arg { name, value });
            // `load: 5 kg at hook.tip`: where a load acts, read as its own `at:` argument.
            if matches!(self.peek(), Tok::Ident(w) if w == "at") && !matches!(self.peek2(), Tok::Sym(":")) {
                let kw = self.ident("`at`")?;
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
        if matches!(self.t[from].tok, Tok::Ident(_) | Tok::Num(_, None)) {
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
        const FORM: &str = "write it like `[for i in 0..8: [i * 5, 0]]`: i is 0, 1, … 8, both ends included";
        let start = self.bump().span;
        let var = self.ident("a name for the number, like i")?;
        if !self.is_word("in") {
            return Err(self.unexpected("`in` after the name").fix(FORM));
        }
        self.bump();
        let range = self.expr()?;
        let ExprKind::Range { lo, hi } = range.kind else {
            return Err(Diag::error("E0104", "`for` needs a range written lo..hi", range.span).fix(FORM));
        };
        if !self.eat_sym(":") {
            return Err(self.unexpected("`:` after the range").fix(FORM));
        }
        let body = self.list_item()?;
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
                self.expect_sym(")", "to close the parenthesis")?;
                Ok(e)
            }
            Tok::Sym("[") => {
                self.bump();
                self.depth += 1;
                let mut items = Vec::new();
                while !self.is_sym("]") {
                    items.push(self.list_item()?);
                    if !self.eat_sym(",") {
                        break;
                    }
                }
                self.depth -= 1;
                self.expect_sym("]", "to close the list")?;
                Ok(Expr { kind: ExprKind::List(items), span: span.to(self.prev_span()) })
            }
            Tok::Sym("{") => {
                self.bump();
                self.depth += 1;
                let mut fields = Vec::new();
                while !self.is_sym("}") {
                    let k = self.ident("a coordinate name like x, y, z")?;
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
