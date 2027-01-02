//! The numbers of a feature as its line has them, each with a word for it, to be changed one by one:
//! of anything there is, whoever wrote it.

use ploceus_lang::Span;
use ploceus_lang::ast::{Clause, Expr, ExprKind, FeatureOp, Item, Mode};

use super::write::{self, num};

/// What a number counts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A length: shown in the unit that is set, and stepped as that is.
    Length,
    /// So many of something, or of its turns.
    Count,
    Angle,
}

/// One number of a line.
#[derive(Clone, PartialEq, Debug)]
pub struct Fig {
    /// What it is in the line, the same wherever that is written: `h`, `row.0`.
    pub key: String,
    pub label: &'static str,
    pub kind: Kind,
    pub value: f64,
    span: Span,
    /// The unit that was written after it.
    unit: Option<String>,
}

impl Fig {
    pub(super) fn span(&self) -> Span {
        self.span
    }
    pub(super) fn unit(&self) -> Option<&str> {
        self.unit.as_deref()
    }
}

/// The word for an argument by its name.
fn named(key: &str, cuts: bool) -> Option<(&'static str, Kind)> {
    use Kind::*;
    Some(match key {
        "h" if cuts => ("Deep", Length),
        "h" => ("Height", Length),
        "depth" => ("Deep", Length),
        "d" => ("Across", Length),
        "od" => ("Outside", Length),
        "id" => ("Inside", Length),
        "d1" => ("Foot", Length),
        "d2" => ("Top", Length),
        "r" => ("Round", Length),
        "l" => ("Length", Length),
        "w" => ("Width", Length),
        "t" | "wall" => ("Thick", Length),
        "af" => ("Across", Length),
        "teeth" => ("Teeth", Count),
        "mate" => ("Teeth of the other", Count),
        "module" => ("Tooth size", Length),
        "helix" => ("Slant", Angle),
        "face" => ("Wide", Length),
        "wire" => ("Wire", Length),
        "turns" => ("Turns", Count),
        "legs" => ("Waves", Count),
        "leg" => ("Legs", Length),
        "pitch" | "spacing" => ("Apart", Length),
        "cell" => ("Cells", Length),
        "strut" => ("Bars", Length),
        "skin" => ("Skin", Length),
        "size" => ("Size", Length),
        "root" => ("Foot round", Length),
        "overlap" => ("Catch", Length),
        "release" => ("Lets go at", Angle),
        "travel" => ("Gives", Length),
        "inset" => ("Wall", Length),
        "angle" => ("Angle", Angle),
        "n" => ("How many", Count),
        "start" => ("From", Angle),
        "lead" => ("A turn", Length),
        _ => return None,
    })
}

/// The word for one that goes without a name, by what it is given to.
fn placed(of: &str, i: usize) -> Option<(&'static str, Kind)> {
    use Kind::*;
    Some(match (of, i) {
        ("box" | "rounded_box" | "plate" | "rounded_plate" | "rect" | "port" | "ellipsoid" | "ellipse", 0) => ("Width", Length),
        ("box" | "rounded_box" | "plate" | "rounded_plate" | "rect" | "port" | "ellipsoid" | "ellipse", 1) => ("Length", Length),
        ("box" | "ellipsoid", 2) => ("Height", Length),
        ("slot", 0) => ("Length", Length),
        ("slot", 1) => ("Width", Length),
        ("cylinder" | "sphere" | "hole", 0) => ("Across", Length),
        ("bend" | "twist", 0) => ("Angle", Angle),
        ("bulge" | "pinch", 0) => ("By", Length),
        ("row" | "around" | "circle" | "repeat", 0) => ("How many", Count),
        ("row", 1) => ("Apart", Length),
        ("grid", 0) => ("Across", Count),
        ("grid", 1) => ("Up", Count),
        ("grid", 2) => ("Apart", Length),
        ("grid", 3) => ("Apart, up", Length),
        ("corners", 0) => ("Width", Length),
        ("corners", 1) => ("Length", Length),
        _ => return None,
    })
}

struct Reads {
    cuts: bool,
    out: Vec<Fig>,
}

impl Reads {
    fn add(&mut self, key: String, (label, kind): (&'static str, Kind), e: &Expr) {
        let (value, unit) = match &e.kind {
            ExprKind::Num { value, unit } => (*value, unit.clone()),
            ExprKind::Neg(x) => match &x.kind {
                ExprKind::Num { value, unit } => (-value, unit.clone()),
                _ => return,
            },
            _ => return,
        };
        // (One in another unit is as its author wants it.)
        if unit.as_deref().is_none_or(|u| u == "mm" || u == "deg") {
            // (A second of the same is told from the first.)
            let n = self.out.iter().filter(|f| f.key == key || f.key.starts_with(&format!("{key}#"))).count();
            let key = if n == 0 { key } else { format!("{key}#{n}") };
            self.out.push(Fig { key, label, kind, value, span: e.span, unit });
        }
    }

    fn call(&mut self, src: &str, e: &Expr) {
        let ExprKind::Call { callee, args } = &e.kind else { return };
        let of = src.get(callee.span.start as usize..callee.span.end as usize).unwrap_or_default();
        let mut i = 0;
        for a in args {
            match (&a.name, &a.value.kind) {
                (_, ExprKind::Call { .. }) => self.call(src, &a.value),
                (Some(n), _) => {
                    let word = match (of, n.name.as_str()) {
                        ("text", "size") => Some(("Tall", Kind::Length)),
                        ("snap_hook", "w") | ("flexure", "w") => Some(("Width", Kind::Length)),
                        (_, k) => named(k, self.cuts),
                    };
                    if let Some(word) = word {
                        self.add(if n.name == "depth" { "h".into() } else { n.name.clone() }, word, &a.value);
                    }
                }
                (None, _) => {
                    if let Some(word) = placed(of, i) {
                        self.add(format!("{of}.{i}"), word, &a.value);
                    }
                    i += 1;
                }
            }
        }
    }

    fn clause(&mut self, src: &str, c: &Clause) {
        let Some(v) = &c.value else { return };
        match c.kw.name.as_str() {
            "draft" => self.add("draft".into(), ("Taper", Kind::Angle), v),
            "tilt" => self.add("tilt".into(), ("Lean", Kind::Angle), v),
            "spin" => self.add("spin".into(), ("Turn", Kind::Angle), v),
            "at" => self.call(src, v),
            _ => {}
        }
    }
}

/// The numbers of `feature` that can be changed, in the order they are written.
pub fn of_feature(src: &str, part: &str, feature: &str) -> Vec<Fig> {
    let (file, _) = ploceus_lang::parser::parse(src);
    let Some(f) = write::feature_of(&file, part, feature) else { return vec![] };
    let mut r = Reads { cuts: false, out: vec![] };
    match &f.op {
        FeatureOp::Shape { mode, shape, clauses } => {
            r.cuts = *mode == Mode::Cut;
            r.call(src, shape);
            for c in clauses {
                r.clause(src, c);
            }
        }
        FeatureOp::Dress { kind, size, .. } => {
            let word = match kind.name.as_str() {
                "shell" => "Walls",
                "fillet" | "blend" => "Round",
                _ => "Size",
            };
            match &size.kind {
                ExprKind::Range { lo, hi } => {
                    r.add("size".into(), ("From", Kind::Length), lo);
                    r.add("size.to".into(), ("To", Kind::Length), hi);
                }
                _ => r.add("size".into(), (word, Kind::Length), size),
            }
        }
    }
    r.out
}

/// The design with this number at `v`.
pub fn put(src: &str, f: &Fig, v: f64) -> String {
    let unit = f.unit.as_ref().map(|u| format!(" {u}")).unwrap_or_default();
    write::splice(src, f.span, &format!("{}{unit}", num(v)))
}

/// The value of something said of a whole part (`material`, `print`, `color`).
pub fn said(src: &str, part: &str, word: &str) -> Option<String> {
    let (at, value) = head(src, part, word)?;
    let _ = at;
    value.map(|v| src[v.0..v.1].trim().trim_matches('"').to_string())
}

type Bit = Option<(usize, usize)>;

/// Where the first line of `part` has `word` with its value, and where that value is.
fn head(src: &str, part: &str, word: &str) -> Option<(Bit, Bit)> {
    let (file, _) = ploceus_lang::parser::parse(src);
    let p = write::part_of(&file, part)?;
    let from = p.name.span.end as usize;
    let to = from + src.get(from..)?.find('{')?;
    // (By its words: a value may be in quotes.)
    let line = &src[from..to];
    let mut at = 0;
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        if c == '"' {
            quoted = !quoted;
        }
        if quoted || !line[i..].starts_with(word) || line[..i].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let after = &line[i + word.len()..];
        if after.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let skip = after.len() - after.trim_start_matches([' ', ':']).len();
        let v = &after[skip..];
        let len = if let Some(q) = v.strip_prefix('"') { q.find('"').map_or(v.len(), |e| e + 2) } else { v.find(|c: char| c.is_whitespace()).unwrap_or(v.len()) };
        let start = from + i + word.len() + skip;
        at = i;
        return Some((Some((from + at, start + len)), Some((start, start + len))));
    }
    let _ = at;
    Some((None, None))
}

/// The design with `word` of `part` as `to` (none: not said).
pub fn say(src: &str, part: &str, word: &str, to: Option<&str>) -> Option<String> {
    let (at, value) = head(src, part, word)?;
    Some(match (at, value, to) {
        (_, Some((a, b)), Some(to)) => format!("{}{to}{}", &src[..a], &src[b..]),
        (Some((a, b)), _, None) => format!("{}{}", src[..a].trim_end(), &src[b..]),
        (None, _, None) => src.into(),
        (_, None, Some(to)) => {
            let (file, _) = ploceus_lang::parser::parse(src);
            let end = write::part_of(&file, part)?.name.span.end as usize;
            format!("{} {word}{} {to}{}", &src[..end], if word == "print" || word == "made" { ":" } else { "" }, &src[end..])
        }
    })
}

/// The design with `key` of its printer as `to`: with one of its own, where it said nothing of that.
pub fn printer(src: &str, key: &str, to: &str) -> String {
    let (file, _) = ploceus_lang::parser::parse(src);
    let has = file.items.iter().find_map(|i| match i {
        Item::Settings { kind, fields, span, .. } if kind.name == "printer" => Some((fields, *span)),
        _ => None,
    });
    let Some((fields, span)) = has else {
        // (After the name of the design.)
        let at = file.items.iter().find_map(|i| if let Item::Design { span, .. } = i { Some(span.end as usize) } else { None });
        let line = format!("printer {{ {key}: {to} }}");
        return match at {
            Some(at) => format!("{}\n\n{line}{}", &src[..at], &src[at..]),
            None => format!("{line}\n\n{src}"),
        };
    };
    if let Some((_, v)) = fields.iter().find(|f| f.0.name == key) {
        return write::splice(src, v.span, to);
    }
    let end = fields.last().map(|f| f.1.span.end as usize);
    match (end, src[span.start as usize..].find('{')) {
        (Some(end), _) => format!("{}, {key}: {to}{}", &src[..end], &src[end..]),
        (None, Some(open)) => {
            let at = span.start as usize + open + 1;
            format!("{} {key}: {to} {}", &src[..at], &src[at..])
        }
        _ => src.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "part a material PLA {\n  body = box(40, 30, h: 20)\n  g = add gear(teeth: 20, module: 1, h: 6, helix: 20 deg) on body.top at {x: 5} tilt 10 toward +x\n  p = cut hole(d: 3, depth: 4) on body.top at row(3, 12) // three\n  s = shell body.bottom 2\n}\n";

    #[test]
    fn every_number_of_a_line_has_a_word() {
        let all = |f: &str| of_feature(SRC, "a", f).into_iter().map(|f| (f.label, f.value)).collect::<Vec<_>>();
        assert_eq!(all("body"), [("Width", 40.0), ("Length", 30.0), ("Height", 20.0)]);
        assert_eq!(all("g"), [("Teeth", 20.0), ("Tooth size", 1.0), ("Height", 6.0), ("Slant", 20.0), ("Lean", 10.0)]);
        assert_eq!(all("p"), [("Across", 3.0), ("Deep", 4.0), ("How many", 3.0), ("Apart", 12.0)]);
        assert_eq!(all("s"), [("Walls", 2.0)]);
        // What is worked out from something else is not one to change.
        assert_eq!(of_feature("part a { b = box(w, 3 + 1, h: 2) }", "a", "b").len(), 1);
    }

    #[test]
    fn a_number_is_changed_where_it_is_written() {
        let f = of_feature(SRC, "a", "g");
        assert!(put(SRC, &f[3], 15.0).contains("helix: 15 deg)"));
        assert!(put(SRC, &f[4], -5.0).contains("tilt -5 toward +x"));
    }

    #[test]
    fn what_is_said_of_a_part_is_said_once() {
        let src = "part a color \"space grey\" material PLA { b = box(1, 1, h: 1) }";
        assert_eq!(said(src, "a", "material").as_deref(), Some("PLA"));
        assert_eq!(said(src, "a", "color").as_deref(), Some("space grey"));
        assert_eq!(said(src, "a", "print"), None);
        assert_eq!(say(src, "a", "material", Some("PETG")).unwrap(), src.replace("PLA", "PETG"));
        assert_eq!(say(src, "a", "print", Some("flipped")).unwrap(), src.replace("part a", "part a print: flipped"));
        assert_eq!(say(src, "a", "color", None).unwrap(), src.replace(" color \"space grey\"", ""));
    }

    #[test]
    fn a_design_has_one_printer() {
        let src = "design t \"T\"\n\npart a { b = box(1, 1, h: 1) }\n";
        let one = printer(src, "infill", "20");
        assert!(one.starts_with("design t \"T\"\n\nprinter { infill: 20 }\n\npart a"), "{one}");
        let two = printer(&one, "layer", "0.2 mm");
        assert!(two.contains("printer { infill: 20, layer: 0.2 mm }"), "{two}");
        assert!(printer(&two, "infill", "40").contains("printer { infill: 40, layer: 0.2 mm }"));
    }
}
