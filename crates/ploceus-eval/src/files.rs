//! Designs in several files.
//!
//! `use "params.weave"` brings in another file's params, lets, sketches and components.
//! `include "parts/gear.weave" (teeth: 24) as gear_a at {x: 30}` builds another design
//! file's parts here: its params set from this file, its parts named with `as` (the part, or
//! a prefix when the file has several) and placed with `on`, `at`, `spin` and `tilt`.
//! Parts are global: a part from one file is named from any other, like parts in one file.
//! Each included file keeps its own params; an include of a file whose parts are in the design
//! already (the same file, the same `as`) uses those parts, so a lid's file may include the
//! box it fits, and the assembly that includes both builds the box once.
//!
//! Every file is parsed with its spans offset by a base of its own, so a span says which file
//! it is in ([`Sources`]), and problems are shown at their own file and line.

use crate::value::Value;
use crate::{Ev, Fail, Model, ParamReport, PartModel};
use ploceus_geom::Frame;
use ploceus_lang::ast::*;
use ploceus_lang::diag::{Diag, Severity, Span, suggest};
use ploceus_lang::resolve::Outside;
use std::collections::{HashMap, HashSet};
use std::path::{Component as PathPart, Path, PathBuf};

/// A file of the design other than its own: one it uses or includes.
#[derive(Clone, Debug)]
pub struct SourceFile {
    /// As shown in messages: relative to the design's folder (`parts/gear.weave`).
    pub path: String,
    /// Where it was read from.
    pub full: PathBuf,
    pub text: String,
    /// Its spans start here (the design's own file starts at 0).
    pub base: u32,
    /// The line that first brought it in (a span in another file), and whether it was an
    /// `include` (or a `use`).
    pub site: Span,
    pub included: bool,
}

/// The files a design reads besides its own, by where their spans start.
#[derive(Clone, Debug, Default)]
pub struct Sources {
    pub files: Vec<SourceFile>,
}

impl Sources {
    /// The file a span is in (`None`: the design's own file).
    pub fn file_of(&self, span: Span) -> Option<&SourceFile> {
        self.files.iter().rev().find(|f| span.start >= f.base)
    }

    /// `parts/gear.weave:12` for a span (the design's own file is called `name`).
    pub fn line_of(&self, span: Span, src: &str, name: &str) -> String {
        match self.file_of(span) {
            Some(f) => format!("{}:{}", f.path, line(&f.text, (span.start - f.base) as usize)),
            None => format!("{name}:{}", line(src, span.start as usize)),
        }
    }

    /// Where a span is, said from the file of `from`: `line 12`, or `parts/gear.weave:12`.
    pub fn line_from(&self, span: Span, from: Span, src: &str) -> String {
        let same = self.file_of(span).map(|f| f.base) == self.file_of(from).map(|f| f.base);
        match self.file_of(span) {
            _ if same => format!("line {}", self.line_of(span, src, "").rsplit(':').next().unwrap_or("?")),
            Some(_) => self.line_of(span, src, ""),
            None => format!("the design's file, line {}", line(src, span.start as usize)),
        }
    }

    /// Where a span comes in reading the design with every included or used file written out
    /// at the line that brings it in: problems are listed in this order.
    pub fn order(&self, span: Span) -> Vec<u32> {
        match self.file_of(span) {
            None => vec![span.start],
            Some(f) if f.site.start >= f.base => vec![u32::MAX, span.start],
            Some(f) => {
                let mut k = self.order(f.site);
                k.push(span.start - f.base);
                k
            }
        }
    }

    /// A problem shown at its own file and line, with the line that brought that file in.
    pub fn render(&self, d: &Diag, src: &str, name: &str) -> String {
        let Some(f) = self.file_of(d.span) else { return d.render(src, name) };
        let mut local = d.clone();
        local.span = Span { start: d.span.start - f.base, end: d.span.end.saturating_sub(f.base).max(d.span.start - f.base) };
        let mut out = local.render(&f.text, &f.path);
        out += &format!("   = {} at {}\n", if f.included { "included" } else { "used" }, self.line_of(f.site, src, name));
        out
    }
}

/// 1-based line of a byte offset.
fn line(text: &str, at: usize) -> usize {
    text.as_bytes()[..at.min(text.len())].iter().filter(|&&b| b == b'\n').count() + 1
}

/// What an `include` line builds.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Child {
    /// Its own parts, built by this unit.
    Unit(usize),
    /// The parts of this unit, in the design already: nothing more is built.
    Same(usize),
}

/// One file's items as built in the design: the design's own file, or one `include` of a file.
#[derive(Clone, Debug)]
pub(crate) struct Unit {
    /// Index in [`Sources::files`]; `None` for the design's own file.
    pub file: Option<usize>,
    /// Its items, parts renamed as the `include` line names them.
    pub ast: File,
    pub dir: Option<PathBuf>,
    /// The `include` line (in the including file) and its unit.
    pub site: Span,
    pub args: Vec<Arg>,
    pub clauses: Vec<Clause>,
    /// Each `include` line in it (by its span's start): what it builds. Missing: it could not
    /// be read or would include a file inside itself.
    pub children: HashMap<u32, Child>,
    /// Its own parts, as named in the design.
    pub parts: Vec<String>,
    /// Its parts by their names in its own file.
    pub renamed: Vec<(String, String)>,
    /// The file has syntax errors or a clash of names: its parts are not built.
    pub broken: bool,
}

/// Every file a design reads, loaded and checked before anything is built.
#[derive(Default)]
pub(crate) struct Plan {
    pub sources: Sources,
    pub units: Vec<Unit>,
    /// Files brought in by `use`, parsed: by index in `sources`.
    pub used: HashMap<usize, File>,
    /// For each `use` line (span start): the file it brings in (absent: not read).
    pub use_of: HashMap<u32, usize>,
    pub diags: Vec<Diag>,
}

impl Plan {
    /// The design's own file only (it did not parse: nothing else is read).
    pub fn alone(file: &File, dir: Option<&Path>) -> Plan {
        let mut p = Plan::default();
        p.units.push(Unit { file: None, ast: file.clone(), dir: dir.map(Path::to_path_buf), site: Span::default(), args: Vec::new(), clauses: Vec::new(), children: HashMap::new(), parts: Vec::new(), renamed: Vec::new(), broken: false });
        p
    }

    /// The folders of the files it includes, other than its own folder, each once.
    pub fn dirs(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for u in &self.units[1..] {
            if let Some(d) = &u.dir
                && Some(d) != self.units[0].dir.as_ref()
                && !out.contains(d)
            {
                out.push(d.clone());
            }
        }
        out
    }

    /// Whether the design reads only its own file and the files it uses (no includes).
    pub fn single(&self) -> bool {
        self.units.len() == 1
    }

    /// Parts in the order they are built: a unit's parts and the parts of the files it
    /// includes, where they are written. With the unit that builds each.
    pub fn part_order(&self) -> Vec<(String, usize)> {
        let mut out = Vec::new();
        self.order_into(0, &mut out);
        out
    }

    fn order_into(&self, u: usize, out: &mut Vec<(String, usize)>) {
        if self.units[u].broken {
            return;
        }
        for it in &self.units[u].ast.items {
            match it {
                Item::Part(p) => out.push((p.name.name.clone(), u)),
                Item::Include { span, .. } => {
                    if let Some(Child::Unit(c)) = self.units[u].children.get(&span.start) {
                        self.order_into(*c, out);
                    }
                }
                _ => {}
            }
        }
    }

    /// The items the checks after the build read (parts, assembly and hardware lines) from
    /// every unit, in build order, with the unit each is from.
    pub fn merged(&self) -> (File, Vec<usize>) {
        let mut items = Vec::new();
        let mut from = Vec::new();
        self.merge_into(0, &mut items, &mut from);
        (File { items }, from)
    }

    fn merge_into(&self, u: usize, items: &mut Vec<Item>, from: &mut Vec<usize>) {
        if self.units[u].broken {
            return;
        }
        for it in &self.units[u].ast.items {
            match it {
                Item::Include { span, .. } => {
                    if let Some(Child::Unit(c)) = self.units[u].children.get(&span.start) {
                        self.merge_into(*c, items, from);
                    }
                }
                Item::Part(_) | Item::Assembly { .. } | Item::Hardware { .. } => {
                    items.push(it.clone());
                    from.push(u);
                }
                _ => {}
            }
        }
    }
}

/// Read every file the design uses or includes, check each, and lay out what is built where.
/// `file` is the design's own file, parsed; its own checks (resolve) are made here too, with the
/// names the other files bring in.
pub(crate) fn load(src: &str, file: &File, dir: Option<&Path>) -> Plan {
    let mut l = Loader { plan: Plan::default(), next_base: src.len() as u32 + 1, parsed: HashMap::new(), instances: HashMap::new(), taken: HashMap::new(), resolved: HashSet::new(), stack: Vec::new() };
    l.plan.units.push(Unit { file: None, ast: file.clone(), dir: dir.map(Path::to_path_buf), site: Span::default(), args: Vec::new(), clauses: Vec::new(), children: HashMap::new(), parts: Vec::new(), renamed: Vec::new(), broken: false });
    let own: Vec<String> = file.items.iter().filter_map(|i| if let Item::Part(p) = i { Some(p.name.name.clone()) } else { None }).collect();
    for n in &own {
        l.taken.insert(n.clone(), 0);
    }
    l.plan.units[0].parts = own;
    let outside = l.expand(0, Path::new(""));
    let d = ploceus_lang::resolve::resolve_with(file, &outside);
    l.plan.diags.extend(d);
    l.plan
}

struct Loader {
    plan: Plan,
    next_base: u32,
    /// Files read: by where they are, their index in `sources` and their items (or why not).
    parsed: HashMap<PathBuf, Result<(usize, File, bool), String>>,
    /// Includes built: (file, `as`) to the unit that builds them.
    instances: HashMap<(PathBuf, Option<String>), usize>,
    /// Part names in the design: the unit that builds each.
    taken: HashMap<String, usize>,
    /// Files checked already (each is checked once, however often it is included).
    resolved: HashSet<usize>,
    /// Files being included, outermost first: a file may not include itself.
    stack: Vec<PathBuf>,
}

/// `a/b/../c` as `a/c`, without touching the disk.
fn normal(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            PathPart::CurDir => {}
            PathPart::ParentDir if out.components().next_back().is_some_and(|l| matches!(l, PathPart::Normal(_))) => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

impl Loader {
    /// Read and parse a file once. `shown` is its path from the design's folder.
    fn read(&mut self, full: &Path, shown: &Path, site: Span, included: bool) -> Result<(usize, File, bool), String> {
        let key = std::fs::canonicalize(full).unwrap_or_else(|_| normal(full));
        if let Some(r) = self.parsed.get(&key) {
            return r.clone();
        }
        let r = match std::fs::read_to_string(full) {
            Ok(text) => {
                let base = self.next_base;
                self.next_base = base + text.len() as u32 + 1;
                let (f, diags) = ploceus_lang::parser::parse_at(&text, base);
                let ok = diags.is_empty();
                self.plan.diags.extend(diags);
                let i = self.plan.sources.files.len();
                self.plan.sources.files.push(SourceFile { path: shown.to_string_lossy().replace('\\', "/"), full: full.to_path_buf(), text, base, site, included });
                Ok((i, f, ok))
            }
            Err(e) => Err(e.to_string()),
        };
        self.parsed.insert(key, r.clone());
        r
    }

    /// Load what a unit's `use` and `include` lines bring in, and the names they bring (for
    /// checking its file). `shown` is the unit's folder as shown.
    fn expand(&mut self, u: usize, shown_dir: &Path) -> Outside {
        let items = self.plan.units[u].ast.items.clone();
        let dir = self.plan.units[u].dir.clone();
        let mut outside = Outside::default();
        let mut seen: Vec<usize> = Vec::new();
        for it in &items {
            match it {
                Item::Use { path, span } => {
                    let mut names = Vec::new();
                    self.use_file(dir.as_deref(), shown_dir, path, *span, &mut seen, &mut names, true);
                    outside.uses.insert(span.start, (path.clone(), names));
                }
                Item::Include { path, name, span, args, clauses } => {
                    if let Some((key, names)) = self.include(u, dir.as_deref(), shown_dir, path, name.as_ref(), args, clauses, *span) {
                        outside.includes.insert(span.start, (key, names));
                    }
                }
                _ => {}
            }
        }
        outside
    }

    /// A `use` line: the file, and the files it uses in turn; the names they bring in.
    #[allow(clippy::too_many_arguments)]
    fn use_file(&mut self, dir: Option<&Path>, shown_dir: &Path, path: &str, at: Span, seen: &mut Vec<usize>, names: &mut Vec<String>, direct: bool) {
        let full = dir.map_or_else(|| PathBuf::from(path), |d| d.join(path));
        let shown = normal(&shown_dir.join(path));
        let (i, f, ok) = match self.read(&full, &shown, at, false) {
            Ok(r) => r,
            Err(e) => {
                self.plan.diags.push(Diag::error("E0563", format!("cannot read `{path}`: {e}"), at).fix("the path is relative to this design's file"));
                return;
            }
        };
        if direct {
            self.plan.use_of.insert(at.start, i);
        }
        if seen.contains(&i) {
            return;
        }
        seen.push(i);
        if !ok {
            return;
        }
        self.plan.used.insert(i, f.clone());
        let here = full.parent().map(Path::to_path_buf);
        let shown_here = shown.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut outside = Outside::default();
        let mut useful = false;
        for it in &f.items {
            match it {
                Item::Use { path: p2, span } => {
                    let mut inner = Vec::new();
                    self.use_file(here.as_deref(), &shown_here, p2, *span, seen, &mut inner, true);
                    names.extend(inner.iter().cloned());
                    outside.uses.insert(span.start, (p2.clone(), inner));
                    useful = true;
                }
                Item::Param(p) => {
                    names.push(p.name.name.clone());
                    useful = true;
                }
                Item::Let { name, .. } | Item::Sketch { name, .. } => {
                    names.push(name.name.clone());
                    useful = true;
                }
                Item::Component(_) => useful = true,
                _ => {}
            }
        }
        if !useful {
            self.plan.diags.push(Diag::warning("W0563", format!("`{path}` has nothing to use"), at).fix("`use` brings in a file's params, lets, sketches and components; to build its parts here, write `include` instead"));
        } else if f.items.iter().any(|i| matches!(i, Item::Part(_))) && direct {
            // Parts in a library are its examples: not built by `use`.
        }
        if self.resolved.insert(i) {
            // Parts of a used file are not built here, so only its values are checked.
            let values = File { items: f.items.iter().filter(|i| !matches!(i, Item::Part(_) | Item::Include { .. } | Item::Assembly { .. } | Item::Check { .. } | Item::Require { .. } | Item::Hardware { .. })).cloned().collect() };
            let d = ploceus_lang::resolve::resolve_with(&values, &outside);
            self.plan.diags.extend(d);
        }
    }

    /// An `include` line of unit `u`: the unit it builds (or the one already building those
    /// parts), and the parts it brings into `u`'s file with the file's key.
    #[allow(clippy::too_many_arguments)]
    fn include(&mut self, u: usize, dir: Option<&Path>, shown_dir: &Path, path: &str, name: Option<&Ident>, args: &[Arg], clauses: &[Clause], at: Span) -> Option<(String, Vec<String>)> {
        let full = dir.map_or_else(|| PathBuf::from(path), |d| d.join(path));
        let shown = normal(&shown_dir.join(path));
        let key = std::fs::canonicalize(&full).unwrap_or_else(|_| normal(&full));
        if self.stack.contains(&key) {
            self.plan.diags.push(Diag::error("E0566", format!("`{path}` includes itself (through the files it includes)"), at).fix("a part file includes the files of the parts it needs, never the file that includes it"));
            return None;
        }
        let (i, f, ok) = match self.read(&full, &shown, at, true) {
            Ok(r) => r,
            Err(e) => {
                self.plan.diags.push(Diag::error("E0563", format!("cannot read `{path}`: {e}"), at).fix("the path is relative to this design's file"));
                return None;
            }
        };
        let own: Vec<String> = f.items.iter().filter_map(|i| if let Item::Part(p) = i { Some(p.name.name.clone()) } else { None }).collect();
        let as_name = name.map(|n| n.name.clone());
        let inst = (key.clone(), as_name.clone());
        let key_text = format!("{}|{}", key.display(), as_name.clone().unwrap_or_default());
        if let Some(&c) = self.instances.get(&inst) {
            self.plan.units[u].children.insert(at.start, Child::Same(c));
            return Some((key_text, self.brought(c)));
        }
        // Its parts' names here: `as` names the part, or prefixes the names of several.
        let renamed: Vec<(String, String)> = own
            .iter()
            .map(|n| {
                let to = match &as_name {
                    Some(a) if own.len() == 1 => a.clone(),
                    Some(a) => format!("{a}_{n}"),
                    None => n.clone(),
                };
                (n.clone(), to)
            })
            .collect();
        if own.is_empty() {
            self.plan.diags.push(Diag::warning("W0564", format!("`{path}` has no parts to build"), at).fix("`include` builds a file's parts; for its params, lets and components write `use`"));
        }
        let c = self.plan.units.len();
        let mut broken = !ok;
        for (_, to) in &renamed {
            if let Some(&other) = self.taken.get(to) {
                let from = match self.plan.units[other].file {
                    Some(k) => format!("`{}`", self.plan.sources.files[k].path),
                    None => "this design's own file".to_string(),
                };
                self.plan.diags.push(
                    Diag::error("E0201", format!("part `{to}` is defined twice: `{path}` has one, and so does {from}"), at)
                        .fix(format!("name the included part with `as`: include \"{path}\" as {to}_2")),
                );
                broken = true;
            }
        }
        if !broken {
            for (_, to) in &renamed {
                self.taken.insert(to.clone(), c);
            }
        }
        let map: HashMap<String, String> = renamed.iter().filter(|(a, b)| a != b).cloned().collect();
        let mut ast = f.clone();
        if !map.is_empty() {
            rename_file(&mut ast, &map);
        }
        self.plan.units.push(Unit {
            file: Some(i),
            ast,
            dir: full.parent().map(Path::to_path_buf),
            site: at,
            args: args.to_vec(),
            clauses: clauses.to_vec(),
            children: HashMap::new(),
            parts: renamed.iter().map(|(_, b)| b.clone()).collect(),
            renamed,
            broken,
        });
        self.plan.units[u].children.insert(at.start, Child::Unit(c));
        self.instances.insert(inst, c);
        self.stack.push(key);
        let shown_here = shown.parent().map(Path::to_path_buf).unwrap_or_default();
        let outside = self.expand(c, &shown_here);
        self.stack.pop();
        // Checked once, in its own names (the file's view of itself, whatever it is called here).
        if ok && self.resolved.insert(i) {
            let d = ploceus_lang::resolve::resolve_with(&f, &outside);
            self.plan.diags.extend(d);
        }
        Some((key_text, self.brought(c)))
    }

    /// The parts an include brings in: the file's own, and the parts of the files it includes.
    fn brought(&self, u: usize) -> Vec<String> {
        let mut out = self.plan.units[u].parts.clone();
        for c in self.plan.units[u].children.values() {
            let k = match c {
                Child::Unit(k) | Child::Same(k) => *k,
            };
            if k != u {
                out.extend(self.brought(k));
            }
        }
        out
    }
}

/// Rename parts throughout a file: their own lines and every name that refers to them.
fn rename_file(f: &mut File, map: &HashMap<String, String>) {
    let to = |n: &mut String| {
        if let Some(t) = map.get(n.as_str()) {
            *n = t.clone();
        }
    };
    for it in &mut f.items {
        match it {
            Item::Part(p) => {
                to(&mut p.name.name);
                // A feature with a part's name hides the part inside that part.
                let local: HashSet<String> = p.features.iter().map(|f| f.name.name.clone()).collect();
                let inner: HashMap<String, String> = map.iter().filter(|(k, _)| !local.contains(*k)).map(|(k, v)| (k.clone(), v.clone())).collect();
                for feat in &mut p.features {
                    rename_feature(feat, &inner);
                }
            }
            Item::Component(_) | Item::Design { .. } | Item::Use { .. } => {}
            Item::Param(p) => {
                rename_expr(&mut p.value, map);
                if let Some((a, b)) = &mut p.range {
                    rename_expr(a, map);
                    rename_expr(b, map);
                }
            }
            Item::Let { value, .. } => rename_expr(value, map),
            Item::Check { expr, .. } | Item::Require { expr, .. } => rename_expr(expr, map),
            Item::Assembly { lines, .. } => {
                for l in lines {
                    to(&mut l.subject.name);
                    rename_clauses(&mut l.clauses, map);
                }
            }
            Item::Hardware { clauses, .. } => rename_clauses(clauses, map),
            Item::Accept { path, .. } => {
                if let Some(p) = path {
                    let (head, tail) = p.name.split_once('.').map_or((p.name.as_str(), ""), |(h, t)| (h, t));
                    if let Some(t) = map.get(head) {
                        p.name = if tail.is_empty() { t.clone() } else { format!("{t}.{tail}") };
                    }
                }
            }
            Item::Sketch { lines, .. } => {
                for (_, e) in lines {
                    rename_expr(e, map);
                }
            }
            Item::Include { args, clauses, .. } => {
                for a in args {
                    rename_expr(&mut a.value, map);
                }
                rename_clauses(clauses, map);
            }
            Item::Settings { fields, .. } => {
                for (_, e) in fields {
                    rename_expr(e, map);
                }
            }
            Item::Loads { lines, .. } => {
                for l in lines {
                    rename_clauses(&mut l.clauses, map);
                }
            }
        }
    }
}

fn rename_feature(f: &mut Feature, map: &HashMap<String, String>) {
    match &mut f.op {
        FeatureOp::Shape { shape, clauses, .. } => {
            rename_expr(shape, map);
            rename_clauses(clauses, map);
        }
        FeatureOp::Dress { edges, size, clauses, .. } => {
            rename_expr(edges, map);
            rename_expr(size, map);
            rename_clauses(clauses, map);
        }
    }
}

fn rename_clauses(cs: &mut [Clause], map: &HashMap<String, String>) {
    for c in cs {
        if let Some(v) = &mut c.value {
            rename_expr(v, map);
        }
    }
}

fn rename_expr(e: &mut Expr, map: &HashMap<String, String>) {
    match &mut e.kind {
        ExprKind::Name(n) => {
            if let Some(t) = map.get(n.as_str()) {
                *n = t.clone();
            }
        }
        ExprKind::Field { base, .. } => rename_expr(base, map),
        ExprKind::Call { callee, args } => {
            // A call's name is a shape or a function, never a part (`fit(box)` names it in an argument).
            if !matches!(callee.kind, ExprKind::Name(_)) {
                rename_expr(callee, map);
            }
            for a in args {
                rename_expr(&mut a.value, map);
            }
        }
        ExprKind::Index { base, index } => {
            rename_expr(base, map);
            rename_expr(index, map);
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            rename_expr(lhs, map);
            rename_expr(rhs, map);
        }
        ExprKind::Neg(x) => rename_expr(x, map),
        ExprKind::Range { lo, hi } => {
            rename_expr(lo, map);
            rename_expr(hi, map);
        }
        ExprKind::Record(fs) => fs.iter_mut().for_each(|(_, x)| rename_expr(x, map)),
        ExprKind::List(xs) => xs.iter_mut().for_each(|x| rename_expr(x, map)),
        ExprKind::For { lo, hi, body, .. } => [lo, hi, body].into_iter().for_each(|x| rename_expr(x, map)),
        ExprKind::Words(ws) => {
            for w in ws {
                if let Some(t) = map.get(w.as_str()) {
                    *w = t.clone();
                }
            }
        }
        ExprKind::Num { .. } | ExprKind::Str(_) | ExprKind::Bool(_) => {}
    }
}

/// Every name a part mentions, and every name the components it may call mention (they see
/// the scope they are called in).
pub(crate) fn names_in_part<'a>(p: &Part, comps: impl Iterator<Item = &'a ploceus_lang::ast::Component>) -> HashSet<String> {
    let mut items = vec![Item::Part(p.clone())];
    for c in comps {
        items.push(Item::Part(Part { name: c.name.clone(), modifiers: Vec::new(), features: c.features.clone(), span: c.span }));
        for (_, d) in &c.params {
            if let Some(d) = d {
                items.push(Item::Let { name: c.name.clone(), value: d.clone(), span: c.span });
            }
        }
    }
    names_in(&File { items })
}

/// Every name a file's items mention (for which other files' parts its parts may depend on).
pub(crate) fn names_in(f: &File) -> HashSet<String> {
    fn expr(e: &Expr, out: &mut HashSet<String>) {
        match &e.kind {
            ExprKind::Name(n) => {
                out.insert(n.clone());
            }
            ExprKind::Field { base, .. } => expr(base, out),
            ExprKind::Call { callee, args } => {
                expr(callee, out);
                args.iter().for_each(|a| expr(&a.value, out));
            }
            ExprKind::Index { base, index } => {
                expr(base, out);
                expr(index, out);
            }
            ExprKind::Binary { lhs, rhs, .. } | ExprKind::Range { lo: lhs, hi: rhs } => {
                expr(lhs, out);
                expr(rhs, out);
            }
            ExprKind::Neg(x) => expr(x, out),
            ExprKind::Record(fs) => fs.iter().for_each(|(_, x)| expr(x, out)),
            ExprKind::List(xs) => xs.iter().for_each(|x| expr(x, out)),
            ExprKind::For { lo, hi, body, .. } => [lo, hi, body].into_iter().for_each(|x| expr(x, out)),
            ExprKind::Words(ws) => out.extend(ws.iter().cloned()),
            ExprKind::Num { .. } | ExprKind::Str(_) | ExprKind::Bool(_) => {}
        }
    }
    let clauses = |cs: &[Clause], out: &mut HashSet<String>| cs.iter().filter_map(|c| c.value.as_ref()).for_each(|v| expr(v, out));
    let mut out = HashSet::new();
    for it in &f.items {
        match it {
            Item::Part(p) => {
                for feat in &p.features {
                    match &feat.op {
                        FeatureOp::Shape { shape, clauses: cs, .. } => {
                            expr(shape, &mut out);
                            clauses(cs, &mut out);
                        }
                        FeatureOp::Dress { edges, size, clauses: cs, .. } => {
                            expr(edges, &mut out);
                            expr(size, &mut out);
                            clauses(cs, &mut out);
                        }
                    }
                }
            }
            Item::Param(p) => expr(&p.value, &mut out),
            Item::Let { value, .. } => expr(value, &mut out),
            Item::Sketch { lines, .. } => lines.iter().for_each(|(_, e)| expr(e, &mut out)),
            _ => {}
        }
    }
    out
}

// ---------------------------------------------------------------------------------------
// Building the units

/// Values given on an `include` line: by param name, with where each was written.
pub(crate) type Overrides = Vec<(String, Value, Span, bool)>;

impl Ev {
    /// The components of a used file (and of the files it uses), for the unit being built.
    pub(crate) fn use_components(&mut self, plan: &Plan, i: usize, at: Span, seen: &mut Vec<usize>) {
        if seen.contains(&i) {
            return;
        }
        seen.push(i);
        let Some(f) = plan.used.get(&i) else { return };
        let path = plan.sources.files[i].path.clone();
        let text = plan.sources.files[i].text.clone();
        for it in &f.items {
            match it {
                Item::Use { span, .. } => {
                    if let Some(&k) = plan.use_of.get(&span.start) {
                        self.use_components(plan, k, at, seen);
                    }
                }
                Item::Component(c) => {
                    self.components.insert(c.name.name.clone(), c.clone());
                    self.comp_origin.insert(c.name.name.clone(), (path.clone(), text.clone(), at));
                }
                _ => {}
            }
        }
    }

    /// The params, lets and sketches of a used file (and of the files it uses), into the scope
    /// being built. `report`: list its params in the model (the design's own file).
    pub(crate) fn use_values(&mut self, plan: &Plan, i: usize, over: &mut Overrides, seen: &mut Vec<usize>, model: &mut Model, report: bool) {
        if seen.contains(&i) {
            return;
        }
        seen.push(i);
        let Some(f) = plan.used.get(&i) else { return };
        for it in &f.items {
            match it {
                Item::Use { span, .. } => {
                    if let Some(&k) = plan.use_of.get(&span.start) {
                        self.use_values(plan, k, over, seen, model, report);
                    }
                }
                Item::Param(p) => {
                    if let Some(r) = self.param_over(p, over)
                        && report
                    {
                        model.params.push(r);
                    }
                }
                Item::Let { name, value, .. } => match self.eval(value, None, false) {
                    Ok(v) => {
                        self.vars.insert(name.name.clone(), v);
                    }
                    Err(e) => self.report(e, None),
                },
                Item::Sketch { name, lines, .. } => crate::sketch::solve(self, name, lines, model),
                _ => {}
            }
        }
    }

    /// A param, or the value an `include` line gives it.
    pub(crate) fn param_over(&mut self, p: &Param, over: &mut Overrides) -> Option<ParamReport> {
        let Some(o) = over.iter_mut().find(|o| o.0 == p.name.name) else { return self.param(p) };
        o.3 = true;
        let (v, at) = (o.1.clone(), o.2);
        // A value of another kind than the param's own (`w: 30 N` for `param w = 40 mm`): said
        // where it is given, and the param keeps its own value.
        if let Value::Num(_, Some(od)) = &v
            && !od.is_none()
            && let Ok(Value::Num(_, Some(pd))) = self.eval(&p.value, None, false)
            && !pd.is_none()
            && !pd.same_kind(*od)
        {
            self.diags.push(
                Diag::error("E0402", format!("`{}` is {pd}, got {od}", p.name.name), at).fix(format!("give `{}` as {pd}, like its own value `{}`", p.name.name, crate::expr::render(&p.value))),
            );
            return self.param(p);
        }
        if let (Some((lo, hi)), Value::Num(x, _)) = (&p.range, &v)
            && let (Ok(Value::Num(a, _)), Ok(Value::Num(b, _))) = (self.eval(lo, None, false), self.eval(hi, None, false))
            && (*x < a || *x > b)
        {
            let t = ploceus_lang::units::trim;
            self.diags.push(
                Diag::error("E0401", format!("`{}` = {} is outside its range {}..{}", p.name.name, t(*x), t(a), t(b)), at)
                    .fix(format!("use a value in {}..{}, or widen the range if this is intended", t(a), t(b))),
            );
        }
        let r = ParamReport { name: p.name.name.clone(), value: v.show(), source: p.source.clone() };
        self.vars.insert(p.name.name.clone(), v);
        Some(r)
    }

    /// Where an included file's parts go: the frame a unit box placed by the same clauses
    /// stands in (`None`: where the file puts them).
    pub(crate) fn placement(&mut self, clauses: &[Clause], at: Span) -> Result<Option<Frame>, Diag> {
        if clauses.is_empty() {
            return Ok(None);
        }
        if let Some(c) = clauses.iter().find(|c| !matches!(c.kw.name.as_str(), "on" | "at" | "spin" | "tilt")) {
            return Err(Diag::error("E0568", format!("`{}` does not place an included file", c.kw.name), c.kw.span).fix("place its parts with `on`, `at`, `spin` and `tilt`, as a part's first line is placed"));
        }
        let num = |v: f64| Expr { kind: ExprKind::Num { value: v, unit: None }, span: at };
        let shape = Expr {
            kind: ExprKind::Call { callee: Box::new(Expr { kind: ExprKind::Name("box".into()), span: at }), args: vec![Arg { name: None, value: num(1.0) }, Arg { name: None, value: num(1.0) }, Arg { name: Some(Ident { name: "h".into(), span: at }), value: num(1.0) }] },
            span: at,
        };
        let probe = Feature { name: Ident { name: "placed".into(), span: at }, op: FeatureOp::Shape { mode: Mode::Base, shape, clauses: clauses.to_vec() }, span: at };
        let mut pm = PartModel { name: "include".into(), reference: true, fixed: false, material: None, color: None, body: None, features: Vec::new(), feats: Vec::new(), failed: Vec::new(), screws: Vec::new(), last_extent: None, last_volume: None, added: Vec::new(), threads: Vec::new(), water: None, settles: None, measured: std::sync::OnceLock::new(), mechs: Vec::new() };
        let mark = self.diags.len();
        self.run_feature(&mut pm, "include", &probe);
        let diags = self.diags.split_off(mark);
        if let Some(mut d) = diags.into_iter().find(|d| d.severity == Severity::Error) {
            d.path = None;
            return Err(d);
        }
        match pm.feats.first().map(|f| f.instances.as_slice()) {
            Some([one]) => Ok(Some(one.frame)),
            Some(_) => Err(Diag::error("E0568", "an included file is placed at one point", at).fix("include it once for each copy, each with its own `as` name")),
            None => Err(Diag::error("E0568", "could not place the included file here", at)),
        }
    }

    /// The values an `include` line gives, worked out here.
    pub(crate) fn overrides(&mut self, args: &[Arg]) -> Overrides {
        let mut out = Vec::new();
        for a in args {
            let Some(n) = &a.name else { continue };
            match self.eval(&a.value, None, false) {
                Ok(v) => out.push((n.name.clone(), v, a.value.span, false)),
                Err(Fail::D(d)) => self.diags.push(d),
                Err(Fail::Cascade(_)) => {}
            }
        }
        out
    }
}

/// Overrides an included file has no param for.
pub(crate) fn unused_overrides(over: &Overrides, args: &[Arg], unit: &Unit, plan: &Plan, path: &str) -> Vec<Diag> {
    let mut params: Vec<String> = Vec::new();
    let mut lets: Vec<String> = Vec::new();
    let mut collect = |f: &File| {
        for it in &f.items {
            match it {
                Item::Param(p) => params.push(p.name.name.clone()),
                Item::Let { name, .. } => lets.push(name.name.clone()),
                _ => {}
            }
        }
    };
    collect(&unit.ast);
    for f in plan.used.values() {
        collect(f);
    }
    let mut out = Vec::new();
    for (n, _, _, used) in over {
        if *used {
            continue;
        }
        let span = args.iter().find_map(|a| a.name.as_ref().filter(|k| k.name == *n).map(|k| k.span)).unwrap_or_default();
        let d = if lets.contains(n) {
            Diag::error("E0567", format!("`{n}` in `{path}` is worked out (`let`), not a param"), span).fix("pass the params it is worked out from")
        } else {
            let d = Diag::error("E0567", format!("`{path}` has no param `{n}`"), span);
            match suggest(n, params.iter().map(String::as_str)) {
                Some(s) => d.fix(format!("did you mean `{s}`?")),
                None if params.is_empty() => d.fix(format!("`{path}` has no params to set")),
                None => d.fix(format!("its params are: {}", params.join(", "))),
            }
        };
        out.push(d);
    }
    out
}
