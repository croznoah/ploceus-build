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
//! `include "robot.step"` brings in a CAD file the same way, a part for each of its solids
//! (see [`crate::import::as_design`]).
//!
//! Every file is parsed with its spans offset by a base of its own, so a span says which file
//! it is in ([`Sources`]), and problems are shown at their own file and line.

use crate::value::Value;
use crate::{Ev, Fail, Model, ParamReport, PartModel};
use ploceus_geom::Frame;
use ploceus_lang::parser::Elsewhere;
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

    /// For a name (or function) unknown in a file and defined in one it includes: that `include`
    /// brings parts, and which line brings the rest.
    pub fn name_the_file(&self, diags: &mut [Diag]) {
        let base = |s: Span| self.sources.file_of(s).map(|f| f.base);
        for d in diags.iter_mut().filter(|d| matches!(d.code, "E0206" | "E0316" | "E0323")) {
            // (`r: r` with no such name is read as a word: "expected a length, got the words `r`".)
            let named = if d.code == "E0323" { d.message.rsplit_once("got the words `").map(|x| x.1.trim_end_matches('`')) } else { d.message.split('`').nth(1) };
            let Some(n) = named.map(str::to_string) else { continue };
            // (A function is written out where it is used, so the parsed file has none.)
            let makes = |u: &Unit| u.file.and_then(|k| self.sources.files.get(k)).is_some_and(|f| f.text.lines().any(|l| l.trim_start().strip_prefix("let ").is_some_and(|l| l.trim_start().starts_with(&format!("{n}(")))));
            let has = |f: &File| f.items.iter().any(|i| match i {
                Item::Param(p) => p.name.name == n,
                Item::Let { name, .. } => name.name == n,
                _ => false,
            });
            let from = self.units.iter().find_map(|u| {
                u.ast.items.iter().find_map(|i| match i {
                    Item::Include { path, span, .. } if base(*span) == base(d.span) => match u.children.get(&span.start) {
                        Some(&(Child::Unit(c) | Child::Same(c))) if has(&self.units[c].ast) || makes(&self.units[c]) => Some(path.clone()),
                        _ => None,
                    },
                    _ => None,
                })
            });
            if let Some(path) = from {
                d.fix = Some(format!("`{n}` is defined in `{path}`, and `include` brings only its parts: add `use \"{path}\"` for its params, lets and functions"));
            }
        }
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

    /// The files the design uses and includes, as parsed.
    pub fn others(&self) -> impl Iterator<Item = &File> {
        let mut used: Vec<_> = self.used.iter().collect();
        used.sort_by_key(|u| u.0);
        used.into_iter().map(|u| u.1).chain(self.units.iter().skip(1).map(|u| &u.ast))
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

    pub(crate) fn order_into(&self, u: usize, out: &mut Vec<(String, usize)>) {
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

    /// The items the checks after the build read, in build order, with the unit each is from:
    /// parts, assembly, hardware and check lines from every unit, and the design's own loads (an
    /// included file's are for when it is built by itself).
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
                Item::Part(_) | Item::Motion { .. } | Item::Hardware { .. } | Item::Weld { .. } | Item::Glue { .. } | Item::Precise { .. } | Item::Check { .. } | Item::Require { .. } => {
                    items.push(it.clone());
                    from.push(u);
                }
                Item::Loads { .. } if u == 0 => {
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
    let mut said = std::mem::take(&mut l.plan.diags);
    l.plan.name_the_file(&mut said);
    l.plan.diags = said;
    l.plan
}

struct Loader {
    plan: Plan,
    next_base: u32,
    /// Files read: by where they are, their index in `sources` and their items (or why not).
    parsed: HashMap<PathBuf, Result<(usize, File, bool), Unread>>,
    /// Includes built: (file, `as`) to the unit that builds them.
    instances: HashMap<(PathBuf, Option<String>), usize>,
    /// Part names in the design: the unit that builds each.
    taken: HashMap<String, usize>,
    /// Files checked already (each is checked once, however often it is included).
    resolved: HashSet<usize>,
    /// Files being included, outermost first: a file may not include itself.
    stack: Vec<PathBuf>,
}

/// Why a file was not read: a CAD file's reasons are its reader's.
#[derive(Clone)]
enum Unread {
    Io(String),
    Cad(crate::import::Unread),
}

impl Unread {
    fn diag(&self, path: &str, at: Span) -> Diag {
        match self {
            Unread::Io(e) => Diag::error("E0563", format!("cannot read `{path}`: {e}"), at).fix("the path is relative to this design's file"),
            Unread::Cad(e) => e.diag(path, at),
        }
    }
}

/// A file's text; a CAD file's is the design it stands for.
fn text_of(full: &Path) -> Result<String, Unread> {
    let name = full.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if !crate::import::is_cad(&name) || !full.is_file() {
        return std::fs::read_to_string(full).map_err(|e| Unread::Io(e.to_string()));
    }
    let imp = crate::import::read(full).map_err(Unread::Cad)?;
    let stem = full.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(crate::import::as_design(&imp, &name, &stem))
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

/// The file a line `word "path"` names, and what is after it.
fn named_by<'a>(line: &'a str, word: &str) -> Option<(&'a str, &'a str)> {
    let mut quoted = line.trim_start().strip_prefix(word)?.splitn(3, '"');
    let before = quoted.next()?;
    let path = quoted.next()?;
    before.trim().is_empty().then_some((path, quoted.next().unwrap_or_default()))
}

/// Whether a name was written with its number: `wheel[i]`.
fn in_for(n: &Ident, text: &str) -> bool {
    text.get(n.span.start as usize..n.span.end as usize).is_some_and(|t| t.ends_with(']'))
}

/// What `src` needs to know of the files it includes and uses, before it is parsed.
pub(crate) fn elsewhere(src: &str, dir: Option<&Path>) -> Elsewhere {
    fn go(src: &str, dir: Option<&Path>, deep: usize) -> Elsewhere {
        let mut out = Elsewhere::default();
        if deep > 4 || !src.contains('"') {
            return out;
        }
        let open = |path: &str| {
            let full = dir.map_or_else(|| PathBuf::from(path), |d| d.join(path));
            (!crate::import::is_cad(path)).then(|| std::fs::read_to_string(&full).ok()).flatten().map(|t| (t, full))
        };
        for line in src.lines() {
            if let Some((path, _)) = named_by(line, "use")
                && let Some((text, full)) = open(path)
            {
                let there = go(&text, full.parent(), deep + 1);
                if text.contains("for ") {
                    let file = ploceus_lang::parser::parse_knowing(&text, 0, &there).0;
                    out.made.extend(file.items.iter().filter_map(|i| match i {
                        Item::Let { name, .. } => Some(name),
                        Item::Param(p) => Some(&p.name),
                        _ => None,
                    }).filter(|n| in_for(n, &text)).map(|n| n.name.clone()));
                }
                out.made.extend(there.made);
                out.used.extend(there.used);
                out.used.push(text);
            }
            let Some((path, rest)) = named_by(line, "include").filter(|_| src.contains('[')) else { continue };
            let Some((text, full)) = open(path) else { continue };
            let there = go(&text, full.parent(), deep + 1);
            // `include "wheels.weave" as rear`: its parts are `rear_wheel1`, … (`rear` for the only one).
            let under = rest.split_whitespace().skip_while(|w| *w != "as").nth(1);
            let called = |n: &String| under.map_or_else(|| n.clone(), |a| format!("{a}_{n}"));
            out.made.extend(there.made.iter().map(called));
            if text.contains("for ") {
                let file = ploceus_lang::parser::parse_knowing(&text, 0, &there).0;
                for p in file.items.iter().filter_map(|i| if let Item::Part(p) = i { Some(p) } else { None }) {
                    if in_for(&p.name, &text) {
                        out.made.insert(called(&p.name.name));
                    }
                    out.made.extend(p.features.iter().filter(|f| in_for(&f.name, &text)).map(|f| f.name.name.clone()));
                }
            }
        }
        out
    }
    if src.contains("include") || src.contains("use") { go(src, dir, 0) } else { Elsewhere::default() }
}

impl Loader {
    /// Read and parse a file once. `shown` is its path from the design's folder.
    fn read(&mut self, full: &Path, shown: &Path, site: Span, included: bool) -> Result<(usize, File, bool), Unread> {
        let key = std::fs::canonicalize(full).unwrap_or_else(|_| normal(full));
        if let Some(r) = self.parsed.get(&key) {
            return r.clone();
        }
        let r = match text_of(full) {
            Ok(text) => {
                let base = self.next_base;
                self.next_base = base + text.len() as u32 + 1;
                let (f, diags) = ploceus_lang::parser::parse_knowing(&text, base, &elsewhere(&text, full.parent()));
                let ok = diags.is_empty();
                self.plan.diags.extend(diags);
                let i = self.plan.sources.files.len();
                self.plan.sources.files.push(SourceFile { path: shown.to_string_lossy().replace('\\', "/"), full: full.to_path_buf(), text, base, site, included });
                Ok((i, f, ok))
            }
            Err(e) => Err(e),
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
                Item::Include { path, name, span, args, modifiers, clauses } => {
                    if let Some((key, names)) = self.include(u, dir.as_deref(), shown_dir, path, name.as_ref(), args, (modifiers, clauses), *span) {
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
                self.plan.diags.push(e.diag(path, at));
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
                Item::Settings { kind, .. } if kind.name == "material" => useful = true,
                _ => {}
            }
        }
        if !useful && !ploceus_lang::function::any(&self.plan.sources.files[i].text) {
            self.plan.diags.push(Diag::warning("W0563", format!("`{path}` has nothing to use"), at).fix("`use` brings in a file's params, lets, sketches and components; to build its parts here, write `include` instead"));
        } else if f.items.iter().any(|i| matches!(i, Item::Part(_))) && direct {
            // Parts in a library are its examples: not built by `use`.
        }
        if self.resolved.insert(i) {
            // Parts of a used file are not built here, so only its values are checked.
            let values = File { items: f.items.iter().filter(|i| !matches!(i, Item::Part(_) | Item::Include { .. } | Item::Motion { .. } | Item::Check { .. } | Item::Require { .. } | Item::Accept { .. } | Item::Group { .. } | Item::Assembly { .. } | Item::Loads { .. } | Item::Hardware { .. } | Item::Weld { .. } | Item::Glue { .. } | Item::Precise { .. })).cloned().collect() };
            let d = ploceus_lang::resolve::resolve_with(&values, &outside);
            self.plan.diags.extend(d);
        }
    }

    /// An `include` line of unit `u`: the unit it builds (or the one already building those
    /// parts), and the parts it brings into `u`'s file with the file's key.
    #[allow(clippy::too_many_arguments)]
    fn include(&mut self, u: usize, dir: Option<&Path>, shown_dir: &Path, path: &str, name: Option<&Ident>, args: &[Arg], (modifiers, clauses): (&[(Ident, Option<Ident>)], &[Clause]), at: Span) -> Option<(String, Vec<String>)> {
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
                self.plan.diags.push(e.diag(path, at));
                return None;
            }
        };
        let cad = crate::import::is_cad(path);
        if cad {
            self.plan.diags.extend(crate::import::left_out(path, &full, at));
        }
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
        if own.is_empty() && !f.items.iter().any(|i| matches!(i, Item::Include { .. })) {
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
        for it in &mut ast.items {
            let Item::Part(p) = it else { continue };
            // (A line that says the material knows better than the file from the other program.)
            if cad && modifiers.iter().any(|(k, _)| k.name == "material") {
                p.modifiers.retain(|(k, _)| k.name != "material");
            }
            let says = |w: &str| p.modifiers.iter().any(|(k, _)| k.name == w);
            let new: Vec<_> = modifiers.iter().filter(|(k, _)| !says(&k.name)).cloned().collect();
            p.modifiers.extend(new);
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
                p.choices.iter_mut().for_each(|c| rename_expr(c, map));
            }
            Item::Let { value, .. } => rename_expr(value, map),
            Item::Check { expr, .. } | Item::Require { expr, .. } => rename_expr(expr, map),
            Item::Motion { lines, .. } => {
                for l in lines {
                    to(&mut l.subject.name);
                    rename_clauses(&mut l.clauses, map);
                }
            }
            Item::Hardware { clauses, .. } => rename_clauses(clauses, map),
            Item::Weld { a, b, size, on, .. } => {
                for e in [Some(a), Some(b), size.as_mut(), on.as_mut()].into_iter().flatten() {
                    rename_expr(e, map);
                }
            }
            Item::Glue { a, b, takes, .. } => {
                for e in [Some(a), Some(b), takes.as_mut()].into_iter().flatten() {
                    rename_expr(e, map);
                }
            }
            Item::Precise { of, value, .. } => {
                rename_expr(of, map);
                if let Some(v) = value {
                    rename_expr(v, map);
                }
            }
            Item::Accept { path, .. } => {
                if let Some(p) = path {
                    let (head, tail) = p.name.split_once('.').map_or((p.name.as_str(), ""), |(h, t)| (h, t));
                    if let Some(t) = map.get(head) {
                        p.name = if tail.is_empty() { t.clone() } else { format!("{t}.{tail}") };
                    }
                }
            }
            Item::Group(g) => g.names_mut(&mut |n| to(n)),
            Item::Assembly { lines, .. } => lines.iter_mut().for_each(|l| l.names_mut(&mut |n| to(n))),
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
        ExprKind::For { lo, hi, body, .. } => [lo, body].into_iter().chain(hi).for_each(|x| rename_expr(x, map)),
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
                    let base = plan.sources.files[i].base;
                    let written = text.get(c.span.start.saturating_sub(base) as usize..c.span.end.saturating_sub(base) as usize).unwrap_or(&text);
                    self.components.insert(c.name.name.clone(), c.clone(), written, &path);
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
        self.one_of(p, &v, at);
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
        if let Some(c) = clauses.iter().find(|c| !matches!(c.kw.name.as_str(), "on" | "at" | "spin" | "tilt" | "toward" | "along")) {
            return Err(Diag::error("E0568", format!("`{}` does not place an included file", c.kw.name), c.kw.span).fix("place its parts with `on`, `at`, `spin`, `along` (which way its +z goes: `along -z` turns it upside down) and `tilt … toward …`"));
        }
        let num = |v: f64| Expr { kind: ExprKind::Num { value: v, unit: None }, span: at };
        let shape = Expr {
            kind: ExprKind::Call { callee: Box::new(Expr { kind: ExprKind::Name("box".into()), span: at }), args: vec![Arg { name: None, value: num(1.0) }, Arg { name: None, value: num(1.0) }, Arg { name: Some(Ident { name: "h".into(), span: at }), value: num(1.0) }] },
            span: at,
        };
        let probe = Feature { name: Ident { name: "placed".into(), span: at }, op: FeatureOp::Shape { mode: Mode::Base, shape, clauses: clauses.to_vec() }, span: at };
        let mut pm = PartModel { name: "include".into(), given: true, soft: false, bought: false, fixed: false, material: None, made: None, grain: None, of: None, color: None, weighs: None, infill: None, walls: None, body: None, features: Vec::new(), feats: Vec::new(), failed: Vec::new(), screws: Vec::new(), last_extent: None, last_volume: None, added: Vec::new(), trims: Vec::new(), cuts: Vec::new(), threads: Vec::new(), water: None, settles: None, measured: std::sync::OnceLock::new(), mechs: Vec::new(), marks: Vec::new(), moved: Vec::new(), unblended: None };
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
