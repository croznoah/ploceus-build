//! The hardware catalogue: bought things that come in sizes, each a `catalog` written in
//! Ploceus (`std/*.weave`, or the design's own files), with its size table, its source, how it
//! is mounted and the lines that draw it.
//!
//! One entry answers for everything about the thing: `std.ball_bearing(608)` builds it,
//! `cut hole(608 bearing)` makes its seat, `hardware 608 bearing x2 at arm.seats` is checked
//! against it, and the app draws it. The library is large, so it is kept as text: the first
//! use reads only each entry's name, words and sizes, and an entry is parsed when a design
//! names it. A design with no hardware reads none of it.

use std::borrow::Cow;
use ploceus_lang::Diag;
use ploceus_lang::ast::{BinOp, Catalog, Component, Expr, ExprKind, Item as AstItem};
use ploceus_lang::units::trim;
use std::sync::{Arc, OnceLock};

/// The library's files of `catalog` entries, in the order words are looked up.
pub const SOURCES: &[(&str, &str)] = &[
    ("std/threads.weave", include_str!("../std/threads.weave")),
    ("std/fasteners.weave", include_str!("../std/fasteners.weave")),
    ("std/motors.weave", include_str!("../std/motors.weave")),
    ("std/electronics.weave", include_str!("../std/electronics.weave")),
    ("std/fixings.weave", include_str!("../std/fixings.weave")),
    ("std/bearings.weave", include_str!("../std/bearings.weave")),
    ("std/motion.weave", include_str!("../std/motion.weave")),
    ("std/structure.weave", include_str!("../std/structure.weave")),
    ("std/boards.weave", include_str!("../std/boards.weave")),
    ("std/connectors.weave", include_str!("../std/connectors.weave")),
    ("std/devices.weave", include_str!("../std/devices.weave")),
];

/// One entry: what lookups need, read from its text; the rest parsed on first use.
pub struct Entry {
    pub name: String,
    pub title: String,
    pub kind: String,
    /// What a hardware line may call it, each as its lower-case words.
    calls: Vec<Vec<String>>,
    /// Its sizes as written.
    pub sizes: Sizes,
    /// Its text.
    pub text: Cow<'static, str>,
    comp: OnceLock<Arc<Component>>,
}

/// An entry's sizes, read from its text when first asked for: a lookup by name passes over most
/// tables, and some have hundreds of rows.
pub struct Sizes {
    rows: OnceLock<Vec<String>>,
    text: &'static str,
}

impl std::ops::Deref for Sizes {
    type Target = Vec<String>;
    fn deref(&self) -> &Vec<String> {
        self.rows.get_or_init(|| self.text.lines().filter_map(|l| l.trim_start().strip_prefix('"')?.split('"').next().map(str::to_string)).collect())
    }
}

impl Entry {
    fn component(&self) -> &Arc<Component> {
        self.comp.get_or_init(|| {
            let (file, _) = ploceus_lang::parser::parse(&self.text);
            let c = file.items.into_iter().find_map(|i| if let AstItem::Component(c) = i { Some(c) } else { None });
            Arc::new(c.expect("a catalogue entry parses (tests/catalog.rs reads them all)"))
        })
    }
    pub fn catalog(&self) -> &Catalog {
        self.component().catalog.as_deref().expect("built from a `catalog`")
    }
    pub(crate) fn comp(&self) -> Arc<Component> {
        self.component().clone()
    }
    fn field(&self, name: &str) -> Option<&Expr> {
        self.catalog().fields.iter().find(|(k, _)| k.name == name).map(|(_, v)| v)
    }
    fn word(&self, name: &str) -> Option<&str> {
        match &self.field(name)?.kind {
            ExprKind::Name(w) | ExprKind::Str(w) => Some(w),
            _ => None,
        }
    }
    /// The heading it is listed under.
    pub fn group(&self) -> &str {
        self.word("group").unwrap_or("Other")
    }
    /// What each feature is made of, for drawing: (feature, material word).
    pub fn look(&self) -> Vec<(String, String)> {
        match self.field("look").map(|e| &e.kind) {
            Some(ExprKind::Name(w)) => vec![(String::new(), w.clone())],
            Some(ExprKind::Record(fs)) => fs.iter().filter_map(|(k, v)| if let ExprKind::Name(w) = &v.kind { Some((k.name.clone(), w.clone())) } else { None }).collect(),
            _ => Vec::new(),
        }
    }
    /// An entry written in a design (or a file it uses).
    pub(crate) fn of(c: &Component, text: &str) -> Entry {
        let cat = c.catalog.as_deref().expect("called for catalogs");
        let words = cat.fields.iter().find(|(k, _)| k.name == "words").map(|(_, v)| word_list(v)).unwrap_or_default();
        let kind = cat.fields.iter().find(|(k, _)| k.name == "kind").and_then(|(_, v)| if let ExprKind::Name(w) = &v.kind { Some(w.clone()) } else { None }).unwrap_or_default();
        Entry { name: c.name.name.clone(), title: cat.title.clone(), kind, calls: calls(&c.name.name, &cat.title, words), sizes: Sizes { rows: OnceLock::from(cat.rows.iter().map(|r| r.size.clone()).collect::<Vec<_>>()), text: "" }, text: Cow::Owned(text.to_string()), comp: OnceLock::from(Arc::new(c.clone())) }
    }
}

fn word_list(e: &Expr) -> Vec<String> {
    let ExprKind::List(xs) = &e.kind else { return Vec::new() };
    xs.iter().filter_map(|x| if let ExprKind::Str(w) | ExprKind::Name(w) = &x.kind { Some(w.clone()) } else { None }).collect()
}

fn calls(name: &str, title: &str, words: Vec<String>) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    for w in words.into_iter().chain([name.to_string(), title.to_string()]) {
        let t = split_words(&w);
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// A phrase as its lower-case words, singular: `heat-set inserts` -> heat, set, insert. Words
/// with digits stay whole but for `_`, which parts words (`bearing_608`) except between digits,
/// where it is the decimal point an old name could not have (`M2_5x6`).
fn split_words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    for w in s.split_whitespace() {
        let b = w.as_bytes();
        let mut t = String::new();
        for (i, c) in w.char_indices() {
            let digit = |k: Option<usize>| k.and_then(|k| b.get(k)).is_some_and(u8::is_ascii_digit);
            t.push(match c {
                '_' if digit(i.checked_sub(1)) && digit(Some(i + 1)) => '.',
                '_' | ',' | '(' | ')' => ' ',
                '×' => 'x',
                c => c.to_ascii_lowercase(),
            });
        }
        for w in t.split_whitespace() {
            if w.bytes().any(|c| c.is_ascii_digit()) {
                out.push(w.to_string());
            } else {
                for x in w.split(['-', '/']).filter(|x| !x.is_empty()).map(singular) {
                    // Run together: `locknut`, `setscrew`, `eyebolt`.
                    match ["nut", "screw", "bolt", "washer"].iter().find_map(|k| x.strip_suffix(k).filter(|a| matches!(*a, "lock" | "wing" | "cap" | "flange" | "set" | "grub" | "thumb" | "machine" | "wood" | "eye" | "hex" | "spring")).map(|a| (a, *k))) {
                        Some((a, k)) => out.extend([a.to_string(), k.to_string()]),
                        None => out.push(x),
                    }
                }
            }
        }
    }
    out
}

fn singular(w: &str) -> String {
    match w {
        "lens" | "brass" | "press" | "stainless" | "cross" | "chassis" | "wireless" => w.to_string(),
        "batteries" => "battery".into(),
        "switches" => "switch".into(),
        "bushes" => "bush".into(),
        _ if w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") => w[..w.len() - 1].to_string(),
        _ => w.to_string(),
    }
}

/// Reads one library file's entries without parsing them. The files are laid out for this (and
/// a test holds the index to what the parser reads): an entry starts with `catalog ` and ends
/// with `}` at the start of a line; `kind:` and `words:` have lines of their own; a size's line
/// starts with its quoted name, after both.
fn index(src: &'static str) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(at) = if rest.starts_with("catalog ") { Some(0) } else { rest.find("\ncatalog ").map(|i| i + 1) } {
        let text = &rest[at..];
        let end = text.find("\n}").map_or(text.len(), |e| e + 2);
        let text = &text[..end];
        rest = &rest[at + end..];
        let head = text.lines().next().unwrap_or("");
        let name = head["catalog ".len()..].split([' ', '(']).next().unwrap_or("").to_string();
        let title = head.split('"').nth(1).unwrap_or(&name).to_string();
        let (mut kind, mut words) = (String::new(), Vec::new());
        for l in text.lines().skip(1) {
            let l = l.trim_start();
            if l.starts_with('"') {
                break;
            } else if let Some(k) = l.strip_prefix("kind:") {
                kind = k.trim().to_string();
            } else if let Some(w) = l.strip_prefix("words:") {
                words = w.split('"').skip(1).step_by(2).map(str::to_string).collect();
            }
        }
        out.push(Entry { calls: calls(&name, &title, words), name, title, kind, sizes: Sizes { rows: OnceLock::new(), text }, text: Cow::Borrowed(text), comp: OnceLock::new() });
    }
    out
}

fn threads() -> &'static [Entry] {
    static T: OnceLock<Vec<Entry>> = OnceLock::new();
    T.get_or_init(|| index(SOURCES[0].1))
}

/// Every entry of the library but the thread tables.
pub fn entries() -> &'static [Entry] {
    static E: OnceLock<Vec<Entry>> = OnceLock::new();
    E.get_or_init(|| SOURCES[1..].iter().flat_map(|(_, s)| index(s)).collect())
}

/// The entry `std.<name>` means.
pub fn named(name: &str) -> Option<&'static Entry> {
    entries().iter().find(|e| e.name == name)
}

/// An entry in one size: its table's values and its settings, by name.
#[derive(Clone)]
pub struct Item<'a> {
    pub entry: &'a Entry,
    /// Which row (none: a thing whose size is its settings, like a 6x3 magnet).
    pub row: Option<usize>,
    /// Columns and settings with their values, in mm.
    pub values: Vec<(String, f64)>,
    /// The settings given (the rest take their defaults).
    pub given: usize,
    /// The words did not say which kind; this is the usual one.
    pub assumed: bool,
    /// The start of a size the words left open (`m3x`): other rows would do as well.
    stem: String,
}

/// Why words name nothing in the catalogue.
pub enum Miss {
    /// No entry has these words: the nearest ones, to suggest.
    Kind(Vec<String>),
    /// The thing is there, not in this size: its title and the sizes it has.
    Size(String, Vec<String>),
}

/// A column's name as words.
fn in_words(k: &str) -> String {
    match k {
        "d" => "diameter",
        "l" => "length",
        "w" => "width",
        "h" => "height",
        "t" => "thickness",
        "od" => "outside",
        "id" => "inside",
        "n" => "count",
        "pcb_t" => "board thickness",
        "static_n" => "static load n",
        k => return k.replace('_', " "),
    }
    .to_string()
}

/// A size's unit, by its name in words: most are lengths.
pub fn unit(name: &str) -> &'static str {
    match name {
        "teeth" | "spline teeth" | "spokes" | "starts" | "ways" | "coils" | "cells" | "leds" | "nx" | "ny" | "holes" | "base holes" | "face holes" | "hole rows" | "rows" | "pins" | "pegs" | "terminals"
        | "count" | "tpi" | "torx" => "",
        "rate" => "N/mm",
        "torque" => "N mm",
        "turn" | "angle" => "deg",
        "load kg" => "kg",
        n if n.ends_with(" n") => "N",
        _ => "mm",
    }
}

/// Sizes in one line, the lengths first: `diameter 8, outside 22, width 7 mm, load 3650 N`.
pub fn spec(dims: &[(String, f64)], sep: &str) -> String {
    let (mm, rest): (Vec<_>, Vec<_>) = dims.iter().partition(|(k, _)| unit(k) == "mm");
    let value = |v: f64| trim((v * 1000.0).round() / 1000.0);
    let mut out: Vec<String> = mm.iter().map(|(k, v)| format!("{k} {}", value(*v))).collect();
    if let Some(last) = out.last_mut() {
        last.push_str(" mm");
    }
    out.extend(rest.iter().map(|(k, v)| {
        let u = unit(k);
        let name = k.strip_suffix(" n").or(k.strip_suffix(" kg")).unwrap_or(k);
        format!("{name} {}{}{u}", value(*v), if u.is_empty() { "" } else { " " })
    }));
    out.join(sep)
}

/// How a `look:` word is drawn: colour, roughness and how much of a metal it is.
pub fn material(word: &str) -> Option<(u32, f32, f32)> {
    Some(match word {
        "steel" => (0xbfc6d0, 0.32, 0.92),
        "black_steel" => (0x3a3d42, 0.42, 0.8),
        "zinc" => (0xc3c8c6, 0.42, 0.88),
        "chrome" | "nickel" => (0xd6d5d0, 0.18, 0.95),
        "aluminium" => (0xcfd3d8, 0.48, 0.85),
        "black_aluminium" => (0x2f3135, 0.5, 0.6),
        "brass" => (0xd2ae5a, 0.3, 0.92),
        "bronze" => (0xb58850, 0.4, 0.88),
        "copper" => (0xcf8a62, 0.32, 0.92),
        "gold" => (0xe2be62, 0.24, 0.95),
        "ferrite" => (0x44464b, 0.7, 0.15),
        "nylon" | "white_plastic" => (0xe8e6de, 0.55, 0.0),
        "black_plastic" => (0x2a2c30, 0.5, 0.0),
        "grey_plastic" => (0x8d9299, 0.55, 0.0),
        "blue_plastic" => (0x2f66bd, 0.45, 0.0),
        "red_plastic" => (0xbe3b33, 0.45, 0.0),
        "green_plastic" => (0x3b8f55, 0.45, 0.0),
        "yellow_plastic" => (0xe3b93b, 0.45, 0.0),
        "orange_plastic" => (0xdd7a35, 0.45, 0.0),
        "rubber" => (0x26272a, 0.9, 0.0),
        "pcb" => (0x1f6d49, 0.45, 0.0),
        "blue_pcb" => (0x1f5394, 0.45, 0.0),
        "black_pcb" => (0x24272b, 0.45, 0.0),
        "glass" => (0xa9c9d4, 0.12, 0.1),
        _ => return None,
    })
}

fn norm_size(s: &str) -> String {
    let s = s.to_ascii_lowercase().replace('×', "x");
    s.strip_suffix("mm").unwrap_or(&s).to_string()
}

/// A length in a size: `12`, `5.7`, `1/2in`, `1-1/4in`. `inches`: when no unit is written.
fn length(s: &str, inches: bool) -> Option<f64> {
    let (s, k) = match (s.strip_suffix("in"), s.strip_suffix("mm")) {
        (Some(s), _) => (s, 25.4),
        (_, Some(s)) => (s, 1.0),
        _ if inches || s.contains('/') => (s, 25.4),
        _ => (s, 1.0),
    };
    let one = |s: &str| match s.split_once('/') {
        Some((a, b)) => Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok().filter(|b| *b > 0.0)?),
        None => s.parse::<f64>().ok(),
    };
    let v = match s.split_once('-') {
        Some((a, b)) if b.contains('/') => a.parse::<f64>().ok()? + one(b)?,
        _ => one(s)?,
    };
    (v.is_finite() && v > 0.0).then_some(v * k)
}

/// The size a part of its name means: `775` for `RS-775`, `550` for `RS-550PC`; and a bearing
/// by its number when shields or seals do not change its size (`608ZZ`, `6204-2RS`).
fn by_part(entry: &Entry, want: &str) -> Option<usize> {
    let part = |s: &String, f: &dyn Fn(&str) -> bool| norm_size(s).split(['-', ' ', '/']).any(f);
    if let Some(i) = entry.sizes.iter().position(|s| part(s, &|t| t == want)) {
        return Some(i);
    }
    // `4010`, `5015`: a fan's side and thickness run together.
    if entry.kind == "fan" && want.len() == 4 && want.is_ascii() {
        let run = format!("{}x{}", &want[..2], &want[2..]);
        return entry.sizes.iter().position(|s| norm_size(s) == run);
    }
    if want.len() > 2 && want.bytes().all(|c| c.is_ascii_digit()) {
        return entry.sizes.iter().position(|s| part(s, &|t| t.trim_matches(|c: char| c.is_ascii_alphabetic()) == want));
    }
    if entry.kind == "bearing" {
        let plain = ["2rs1", "2rs", "2rsh", "2z", "zz", "ddu", "dd", "vv", "rs", "z"].iter().find_map(|x| want.strip_suffix(x))?.trim_end_matches('-');
        return entry.sizes.iter().position(|s| norm_size(s) == plain);
    }
    None
}

impl<'a> Item<'a> {
    /// The entry in a size as written: `M3x12`, `608`, `6x3`.
    pub fn sized(entry: &'a Entry, size: &str) -> Option<Item<'a>> {
        let want = norm_size(size);
        // The longest row name the size starts with; what follows are settings.
        let mut row = None;
        let mut end = want.len();
        while !entry.sizes.is_empty() {
            if let Some(i) = entry.sizes.iter().position(|s| norm_size(s) == want[..end]) {
                row = Some(i);
                break;
            }
            match want[..end].rfind('x') {
                Some(e) if e > 0 => end = e,
                _ => break,
            }
        }
        let c = entry.component();
        let cat = entry.catalog();
        let mut stem = String::new();
        let mut values: Vec<(String, f64)> = Vec::new();
        let mut settings = if row.is_some() { want[end..].strip_prefix('x').unwrap_or("") } else { &want[..] };
        if row.is_none()
            && let Some(i) = by_part(entry, &want)
        {
            row = Some(i);
            settings = "";
        } else if row.is_none() && !entry.sizes.is_empty() {
            // `M3 insert` with sizes M3x5.7, M3x4, …: the first is the usual one.
            stem = format!("{want}x");
            row = Some(entry.sizes.iter().position(|s| norm_size(s).starts_with(&stem))?);
            settings = "";
        }
        if let Some(i) = row {
            for (k, v) in cat.columns.iter().zip(&cat.rows[i].values) {
                if let Some(v) = number(v, &[]) {
                    values.push((k.name.clone(), v));
                }
            }
        }
        let inches = values.iter().any(|(k, _)| k == "tpi");
        let mut given = 0;
        if !settings.is_empty() {
            for (i, t) in settings.split('x').enumerate() {
                values.push((c.params.get(i)?.0.name.clone(), length(t, inches)?));
                given += 1;
            }
        } else if row.is_none() {
            return None;
        }
        let mut it = Item { entry, row, values, given, assumed: false, stem };
        it.defaults();
        Some(it)
    }

    /// The entry with no size said: the only one it has, or its settings' defaults.
    pub fn only(entry: &'a Entry) -> Option<Item<'a>> {
        match entry.sizes.as_slice() {
            [] => {
                let mut it = Item { entry, row: None, values: Vec::new(), given: 0, assumed: false, stem: String::new() };
                it.defaults();
                Some(it)
            }
            [one] => Item::sized(entry, one),
            _ => None,
        }
    }

    /// One of the entry's sizes, or its usual one (`usual: "608"`, M3 of a screw), to show it with.
    pub fn shown(entry: &'a Entry, row: Option<usize>) -> Option<Item<'a>> {
        let at = |s: &str| entry.sizes.iter().position(|x| x == s);
        let row = row.or_else(|| at(entry.word("usual").unwrap_or("M3")));
        match entry.sizes.get(row.unwrap_or(0)) {
            Some(s) => Item::sized(entry, s),
            None => Item::only(entry),
        }
    }

    /// The words a `hardware` line or a hole names it by: `608 ball bearing`.
    pub fn words(&self) -> String {
        let call = self.entry.calls[0].join(" ");
        // Every setting in the size, so a length is seen to be part of it.
        let c = self.entry.component();
        let mut full = self.clone();
        full.given = c.params.iter().take_while(|(p, def)| def.is_some() && self.value(&p.name).is_some()).count().max(self.given);
        match full.size() {
            s if s.is_empty() => call,
            s if self.entry.calls[0].iter().any(|w| *w == norm_size(&s)) => call,
            s if s.contains(' ') => format!("{call} {s}"),
            s => format!("{s} {call}"),
        }
    }

    fn defaults(&mut self) {
        for (p, def) in &self.entry.component().params {
            if !self.values.iter().any(|(k, _)| *k == p.name)
                && let Some(v) = def.as_ref().and_then(|d| number(d, &self.values))
            {
                self.values.push((p.name.clone(), v));
            }
        }
        // One it cannot do without, and nobody has given yet: a value to draw it with.
        if let Some(ExprKind::Record(fs)) = self.entry.field("example").map(|e| &e.kind) {
            for (k, v) in fs {
                if self.value(&k.name).is_none()
                    && let Some(v) = number(v, &[])
                {
                    self.values.push((k.name.clone(), v));
                }
            }
        }
    }
    /// Whether a value is only the entry's `example`, not something known of the thing.
    fn made_up(&self, name: &str) -> bool {
        self.entry.component().params.iter().skip(self.given).any(|(p, def)| p.name == name && def.is_none())
    }

    /// Settings given by name, as a call gives them.
    pub(crate) fn set(&mut self, given: impl Iterator<Item = (String, f64)>) {
        for (k, v) in given {
            let Some(at) = self.entry.component().params.iter().position(|(p, _)| p.name == k) else { continue };
            self.values.retain(|(n, _)| *n != k);
            self.values.push((k, v));
            self.given = self.given.max(at + 1);
        }
    }

    pub fn value(&self, name: &str) -> Option<f64> {
        self.values.iter().find(|(k, _)| k == name).map(|(_, v)| *v)
    }
    /// A field worked out for this size (`hole: od + 0.2`).
    pub fn number(&self, field: &str) -> Option<f64> {
        number(self.entry.field(field)?, &self.values)
    }
    pub fn word(&self, field: &str) -> Option<&'a str> {
        self.entry.word(field)
    }
    /// The round opening a panel needs for it (`cutout: 16`).
    pub fn cutout_d(&self) -> Option<f64> {
        self.number("cutout")
    }
    /// The opening a panel needs for it: width, height and corner radius.
    pub fn cutout(&self) -> Option<(f64, f64, f64)> {
        let ExprKind::List(xs) = &self.entry.field("cutout")?.kind else { return None };
        let [w, h] = xs.as_slice() else { return None };
        Some((number(w, &self.values)?, number(h, &self.values)?, self.number("corner").unwrap_or(0.0)))
    }
    /// Where its numbers come from.
    pub fn source(&self) -> Option<&'a str> {
        let cat = self.entry.catalog();
        self.row.and_then(|i| cat.rows[i].source.as_deref()).or(cat.source.as_deref())
    }
    /// The holes it goes in, smallest and largest: they differ when the words left the make
    /// open (`M3 insert`).
    pub fn holes(&self) -> Option<(f64, f64)> {
        let one = self.number("hole")?;
        if self.stem.is_empty() {
            return Some((one, one));
        }
        let all = self.entry.sizes.iter().filter(|s| norm_size(s).starts_with(&self.stem)).filter_map(|s| Item::sized(self.entry, s)?.number("hole"));
        Some(all.fold((one, one), |(a, b), h| (a.min(h), b.max(h))))
    }
    /// Its sizes with their names in words, in the table's order.
    pub fn dims(&self) -> Vec<(String, f64)> {
        self.values.iter().filter(|(k, _)| !self.made_up(k)).map(|(k, v)| (in_words(k), *v)).collect()
    }
    /// What can be set besides the size: name, name in words, value.
    pub fn settings(&self) -> Vec<(String, String, f64)> {
        self.entry.component().params.iter().filter_map(|(p, _)| Some((p.name.clone(), in_words(&p.name), self.value(&p.name)?))).collect()
    }
    /// The same thing with one of its settings changed.
    pub fn with(mut self, name: &str, value: f64) -> Item<'a> {
        self.set(std::iter::once((name.to_string(), value)));
        self
    }
    /// Its size as the table names it, with the settings given: `M3x12`, `608`.
    pub fn size(&self) -> String {
        let mut parts: Vec<String> = self.row.map(|i| self.entry.sizes[i].clone()).into_iter().collect();
        let c = self.entry.component();
        let inches = self.value("tpi").is_some();
        for (p, _) in c.params.iter().take(self.given) {
            let v = self.value(&p.name).unwrap_or(0.0);
            parts.push(if inches { format!("{}in", trim(v / 25.4)) } else { trim(v) });
        }
        parts.join("x")
    }
    /// Its name with its size, as listed and bought.
    pub fn label(&self) -> String {
        match self.size() {
            s if s.is_empty() => self.entry.title.clone(),
            s => format!("{} {s}", self.entry.title),
        }
    }
    /// The call that builds it: `socket_head_screw("M3", l: 12)`.
    pub fn call(&self) -> String {
        let mut a: Vec<String> = self.row.map(|i| format!("\"{}\"", self.entry.sizes[i])).into_iter().collect();
        for (_, (p, _)) in self.entry.component().params.iter().enumerate().filter(|(i, (_, def))| *i < self.given || def.is_none()) {
            a.push(format!("{}: {}", p.name, self.value(&p.name).unwrap_or(0.0)));
        }
        format!("{}({})", self.entry.name, a.join(", "))
    }
    /// A design of its own that builds it, for drawing it: one part, its features named as the
    /// entry names them.
    pub fn design(&self) -> String {
        match named(&self.entry.name) {
            Some(e) if std::ptr::eq(e, self.entry) => {
                let first = self.entry.component().features.first().map_or("item", |f| f.name.name.as_str());
                format!("part item bought {{\n  {first} = std.{}\n}}\n", self.call())
            }
            _ => self.written_out(),
        }
    }
    /// The same with the entry's own text in it, so what its lines get told is told.
    pub fn written_out(&self) -> String {
        // Of the table, the size at hand: some have hundreds.
        let mine = self.row.map(|i| format!("\"{}\":", self.entry.sizes[i]));
        let text: Vec<&str> = self.entry.text.lines().filter(|l| !l.starts_with("  \"") || mine.as_ref().is_none_or(|m| l[2..].starts_with(m.as_str()))).collect();
        format!("{}\npart item bought {{\n  item = {}\n}}\n", text.join("\n"), self.call())
    }
}

/// Entries (and the size of each that was named, if one was) for words typed in a search: every
/// word must start a word of the entry, its sizes or its group. Best first; all of them for no
/// words.
pub fn search(query: &str) -> Vec<(&'static Entry, Option<usize>)> {
    let words = split_words(query);
    let mut hits: Vec<(usize, &'static Entry, Option<usize>)> = Vec::new();
    for e in entries() {
        let (mut score, mut row, mut all) = (0, None, true);
        for w in &words {
            let digits = w.bytes().any(|c| c.is_ascii_digit());
            if e.calls.iter().flatten().any(|c| c == w) {
                score += 4;
            } else if let Some(i) = e.sizes.iter().position(|s| norm_size(s) == *w) {
                score += 4;
                row = Some(i);
            } else if let Some(i) = e.sizes.iter().position(|s| norm_size(s).split(|c: char| !c.is_ascii_digit()).find(|n| !n.is_empty()) == Some(w.as_str())) {
                // (`linear bearing 12`: the LM12UU.)
                score += 3;
                row = Some(i);
            } else if let Some(i) = e.sizes.iter().position(|s| norm_size(s).starts_with(w.as_str())).filter(|_| digits) {
                score += 2;
                row = Some(i);
            } else if digits && let Some(it) = Item::sized(e, w) {
                score += 2;
                row = it.row;
            } else if e.calls.iter().flatten().any(|c| c.starts_with(w.as_str())) || e.kind.starts_with(w.as_str()) || w.len() > 1 && e.sizes.iter().any(|s| norm_size(s).starts_with(w.as_str())) {
                // (`SJ`: how a maker's numbers begin.)
                score += 1;
            } else {
                all = false;
                break;
            }
        }
        if all {
            // A phrase that is the entry's own name goes before one that merely has the word.
            score += 2 * usize::from(!words.is_empty() && e.calls.iter().any(|c| *c == words));
            hits.push((score, e, row));
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0));
    hits.into_iter().map(|(_, e, r)| (e, r)).collect()
}

/// The value of plain arithmetic on named numbers; `None` for anything else (`none` too).
pub(crate) fn number(e: &Expr, env: &[(String, f64)]) -> Option<f64> {
    use ploceus_geom::math::Math;
    match &e.kind {
        ExprKind::Num { value, unit: None } => Some(*value),
        ExprKind::Num { value, unit: Some(u) } => Some(match u.as_str() {
            "mm" => *value,
            "cm" => value * 10.0,
            "inch" => value * 25.4,
            _ => return None,
        }),
        ExprKind::Name(n) => env.iter().find(|(k, _)| k == n).map(|(_, v)| *v),
        ExprKind::Neg(x) => Some(-number(x, env)?),
        ExprKind::Binary { op, lhs, rhs } => {
            let (a, b) = (number(lhs, env)?, number(rhs, env)?);
            match op {
                BinOp::Add => Some(a + b),
                BinOp::Sub => Some(a - b),
                BinOp::Mul => Some(a * b),
                BinOp::Div if b != 0.0 => Some(a / b),
                BinOp::Rem if b != 0.0 => Some(a.rem_euclid(b)),
                _ => None,
            }
        }
        ExprKind::Call { callee, args } => {
            let ExprKind::Name(f) = &callee.kind else { return None };
            let v: Vec<f64> = args.iter().map(|a| number(&a.value, env)).collect::<Option<_>>()?;
            match (f.as_str(), v.as_slice()) {
                ("min", [a, b]) => Some(a.min(*b)),
                ("max", [a, b]) => Some(a.max(*b)),
                ("round_down", [a]) => Some((a + 1e-9).floor()),
                ("round", [a]) => Some((a + 0.5 + 1e-9).floor()),
                ("round_up", [a]) => Some((a - 1e-9).ceil()),
                ("sqrt", [a]) if *a >= 0.0 => Some(a.sqrt()),
                ("tan", [a]) => Some(a.to_radians().dtan()),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Words that say what a thing is made of or how it is finished, not which thing it is.
const FINISH: &[&str] = &["steel", "stainless", "zinc", "plated", "black", "a2", "a4", "brass", "nickel", "galvanised", "galvanized", "aluminium", "aluminum", "metric", "iso", "din"];

/// What the words of a hardware line or a hole name. The design's own entries come first.
pub fn find<'a>(words: &[String], own: &'a [Entry]) -> Result<Item<'a>, Miss> {
    let all: Vec<String> = words.iter().flat_map(|w| split_words(w)).filter(|w| w != "mm").collect();
    // (words matched, the item, or the title it was found under when the size is not there)
    let mut best: Option<(usize, Result<Item<'a>, &'a Entry>)> = None;
    for e in own.iter().chain(entries()) {
        for call in &e.calls {
            if !call.iter().all(|c| all.contains(c)) {
                continue;
            }
            // What the call does not use must be a size, a finish, or another of its words.
            let rest: Vec<&String> = all.iter().filter(|w| !call.contains(w)).collect();
            // A size may have no digit: `AA battery`.
            let sized = |w: &str| w.bytes().any(|c| c.is_ascii_digit()) || e.sizes.iter().any(|s| s.eq_ignore_ascii_case(w));
            let (sizes, extra): (Vec<&String>, Vec<&String>) = rest.into_iter().partition(|w| !FINISH.contains(&w.as_str()) && sized(w));
            if extra.iter().any(|w| !FINISH.contains(&w.as_str()) && !e.calls.iter().any(|c| c.contains(w))) {
                continue;
            }
            let score = call.len() + extra.iter().filter(|w| !FINISH.contains(&w.as_str())).count();
            let item = match sizes.as_slice() {
                [] => Item::only(e),
                [one] => Item::sized(e, one),
                _ => None,
            };
            let better = match &best {
                None => true,
                Some((s, r)) => (item.is_some(), score) > (r.is_ok(), *s),
            };
            if better {
                best = Some((score, item.ok_or(e)));
            }
        }
    }
    if let Some((_, Ok(it))) = best {
        return Ok(it);
    }
    if best.is_none() {
        let (sizes, kinds): (Vec<&String>, Vec<&String>) = all.iter().partition(|w| w.bytes().any(|c| c.is_ascii_digit()));
        // `M3x12`, `M3x12 screw`: a screw of no said kind is most often a socket head.
        if let [one] = sizes.as_slice()
            && kinds.iter().all(|k| matches!(k.as_str(), "screw" | "bolt" | "machine") || FINISH.contains(&k.as_str()))
        {
            for n in ["socket_head_screw", "unc_socket_head_screw"] {
                if let Some(it) = named(n).and_then(|e| Item::sized(e, one)).filter(|it| it.given > 0 || !kinds.is_empty()) {
                    return Ok(Item { assumed: true, ..it });
                }
            }
        }
        // `SG90`, `MGN12H`: a size only one entry has names it alone.
        if let [one] = sizes.as_slice()
            && kinds.iter().all(|k| FINISH.contains(&k.as_str()))
        {
            let mut hits = own.iter().chain(entries()).filter(|e| e.sizes.iter().any(|s| norm_size(s) == **one));
            if let (Some(e), None) = (hits.next(), hits.next())
                && let Some(it) = Item::sized(e, one)
            {
                return Ok(it);
            }
        }
    }
    Err(match best {
        Some((_, Err(e))) => Miss::Size(e.title.clone(), closest(&all, &e.sizes)),
        _ => Miss::Kind(near(&all, own)),
    })
}

/// The sizes of an entry, nearest first to the one asked for (`2.5x25` of the springs: those of
/// 2.5 wire, then by how wide); as they are when there are few, or nothing to go by.
fn closest(all: &[String], sizes: &[String]) -> Vec<String> {
    use ploceus_geom::math::Math;
    let numbers = |s: &str| -> Vec<f64> { s.split(|c: char| !c.is_ascii_digit() && c != '.').filter_map(|n| n.parse().ok()).filter(|n| *n > 0.0).collect() };
    let want = all.iter().filter(|w| w.contains('x') || sizes.iter().any(|s| s.starts_with(w.as_str()))).map(|w| numbers(w)).max_by_key(Vec::len).unwrap_or_default();
    if sizes.len() <= 24 || want.is_empty() {
        return sizes.to_vec();
    }
    // (The first number says what it is, and counts most.)
    let far = |s: &str| -> f64 {
        let has = numbers(s);
        want.iter().enumerate().map(|(k, w)| has.get(k).map_or(3.0, |h| (h / w).dln().abs()) / (k + 1) as f64 * if k == 0 { 4.0 } else { 1.0 }).sum()
    };
    let mut near: Vec<(f64, &String)> = sizes.iter().map(|s| (far(s), s)).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.into_iter().map(|n| n.1.clone()).collect()
}

/// Entries whose words are close to these, to suggest: at most three, as they are written.
fn near(all: &[String], own: &[Entry]) -> Vec<String> {
    let kinds: Vec<&str> = all.iter().filter(|w| !w.bytes().any(|c| c.is_ascii_digit())).map(String::as_str).collect();
    let mut hits: Vec<(usize, String)> = Vec::new();
    for e in own.iter().chain(entries()) {
        let vocab = || e.calls.iter().flatten().map(String::as_str);
        let n = kinds.iter().filter(|k| vocab().any(|v| v == **k) || ploceus_lang::diag::suggest(k, vocab()).is_some()).count();
        if n > 0 {
            hits.push((n, e.calls[0].join(" ")));
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0));
    hits.truncate(3);
    hits.into_iter().map(|h| h.1).collect()
}

/// A warning for words the catalogue does not have.
pub(crate) fn unknown(what: &str, miss: &Miss, span: ploceus_lang::diag::Span) -> Diag {
    match miss {
        Miss::Kind(near) => {
            let d = Diag::warning("W0587", format!("the catalogue has no `{what}`, so it is listed but nothing about it was checked"), span);
            if near.is_empty() {
                d.fix(format!("say what it is in plain words (`608 bearing`, `6x3 magnet`: `ploceus hardware` lists them), or put a thing of your own in quotes: `hardware \"{what}\" x1`"))
            } else {
                d.fix(format!("the nearest it has: {}. A thing the catalogue does not have goes in quotes: `hardware \"{what}\" x1`", near.join(", ")))
            }
        }
        Miss::Size(title, sizes) => {
            let shown = sizes.iter().take(24).cloned().collect::<Vec<_>>().join(", ");
            Diag::warning("W0587", format!("`{what}` is not a size the catalogue has of {}, so nothing about it was checked", title.to_lowercase()), span)
                .fix(if sizes.is_empty() { "give its size, like `6x3 magnet`".to_string() } else { format!("{}: {shown}{}", if sizes.len() > 24 { "its nearest sizes are" } else { "its sizes are" }, if sizes.len() > 24 { ", …" } else { "" }) })
        }
    }
}

// ---------------------------------------------------------------------------------------
// Threads

/// A screw thread's sizes: ISO metric (`M3`) or UN (`4-40`, `1/4-20`).
pub struct Thread {
    pub d: f64,
    pub pitch: f64,
    pub clearance: f64,
    pub tap: f64,
    /// Countersink diameter, and counterbore diameter and depth, where given.
    pub csk: Option<f64>,
    pub cbore: Option<(f64, f64)>,
}

/// The thread of a size, from the thread tables alone.
pub fn thread(size: &str) -> Option<Thread> {
    let Some(it) = threads().iter().find_map(|e| e.sizes.iter().any(|s| s.eq_ignore_ascii_case(size)).then(|| Item::sized(e, size)).flatten()) else {
        return fine_thread(size);
    };
    let v = |n: &str| it.value(n);
    Some(Thread { d: v("d")?, pitch: v("pitch")?, clearance: v("clear")?, tap: v("tap")?, csk: v("csk"), cbore: v("cbore").zip(v("cbore_depth")) })
}

/// An ISO metric thread with its pitch written out, `M12x1.5`: a cable gland's, a sensor's. Its
/// tap drill is the diameter less the pitch, as ISO 2306 rounds it; its head sizes and clearance
/// are the plain thread's.
fn fine_thread(size: &str) -> Option<Thread> {
    let (d, p) = size.strip_prefix(['M', 'm'])?.split_once(['x', 'X'])?;
    let (d, pitch): (f64, f64) = (d.parse().ok()?, p.parse().ok()?);
    let coarse = thread(&format!("M{}", trim(d)));
    // (`M3x12` is a screw's size: no thread that fine has so coarse a pitch.)
    let real = [0.2, 0.25, 0.35, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0].contains(&pitch) && (1.0..=100.0).contains(&d);
    if !real || pitch > coarse.as_ref().map_or(d / 6.0, |c| c.pitch) {
        return None;
    }
    let tap = d - pitch;
    Some(match coarse {
        Some(c) => Thread { pitch, tap, ..c },
        None => Thread { d, pitch, clearance: d + if d > 24.0 { 3.0 } else { 2.0 }, tap, csk: None, cbore: None },
    })
}

/// A hex nut for a thread size as written: across flats and height (their largest).
pub fn nut(size: &str) -> Option<(f64, f64)> {
    let it = ["hex_nut", "unc_hex_nut"].iter().find_map(|n| named(n).filter(|e| e.sizes.iter().any(|s| s.eq_ignore_ascii_case(size))).and_then(|e| Item::sized(e, size)))?;
    Some((it.value("flats")?, it.value("height")?))
}

/// A hex nut for a screw of nominal diameter `d`.
pub fn nut_for(d: f64) -> Option<(f64, f64)> {
    nut(&format!("M{}", trim(d)))
}

/// Every file of the library read in full: its problems, and where the quick index disagrees
/// with the parser (empty when all is well).
pub fn library_problems() -> Vec<String> {
    let mut out = Vec::new();
    for (name, src) in SOURCES {
        let (file, ds) = ploceus_lang::check(src);
        out.extend(ds.iter().map(|d| d.render(src, name)));
        let quick = index(src);
        let full: Vec<&Component> = file.items.iter().filter_map(|i| if let AstItem::Component(c) = i { Some(c) } else { None }).filter(|c| c.catalog.is_some()).collect();
        if quick.len() != full.len() {
            out.push(format!("{name}: the index finds {} entries, the parser {}", quick.len(), full.len()));
        }
        for (q, c) in quick.iter().zip(full) {
            let e = Entry::of(c, "");
            if (&q.name, &q.title, &q.kind, &q.calls, &*q.sizes) != (&e.name, &e.title, &e.kind, &e.calls, &*e.sizes) {
                out.push(format!("{name}: `{}` is indexed otherwise than it reads: write `kind:`, `words:` and each size on a line of its own", q.name));
            }
        }
    }
    out
}

/// The name the chosen size goes by among a component's arguments (no param can have it).
pub(crate) const SIZE: &str = "(size)";

/// Whether a component is a catalogue's entry with sizes to choose from.
pub(crate) fn sizes_of(c: &Component) -> Option<&Catalog> {
    c.catalog.as_deref().filter(|k| !k.rows.is_empty())
}

/// The size an argument names: `M3`, `608`, `"40x10"`, `M2.5`.
pub(crate) fn size_arg(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Name(w) | ExprKind::Str(w) => Some(w.clone()),
        ExprKind::Words(ws) if ws.len() == 1 => Some(ws[0].clone()),
        ExprKind::Num { value, unit: None } => Some(trim(*value)),
        _ => None,
    }
}

/// The row a size names (`M3`), or the first that starts with it (`M3` of `M3x5.7`).
pub(crate) fn row_of(cat: &Catalog, size: &str) -> Option<usize> {
    let want = norm_size(size);
    cat.rows.iter().position(|r| norm_size(&r.size) == want).or_else(|| cat.rows.iter().position(|r| norm_size(&r.size).starts_with(&format!("{want}x"))))
}
