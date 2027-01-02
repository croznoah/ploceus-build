//! Bought hardware (`hardware M3x14 countersunk x4 at lid.screws`) and the bill of materials.
//!
//! A hardware line is checked against the design: its count against the holes it goes in,
//! and a screw's length against the material along its path (how far it bites into the part
//! it holds, whether it bottoms out in a blind pilot hole, whether its tip comes out).

use ploceus_geom::math::Math;
use crate::value::{PartRef, Value};
use crate::{Ev, Fail, Model};
use ploceus_geom::{Frame, Vec3};
use ploceus_kernel::{Body, ray_hits};
use crate::catalog::{self, Entry, Item as Bought, Miss};
use ploceus_lang::Diag;
use ploceus_lang::diag::Span;
use ploceus_lang::ast::{Expr, ExprKind, File, Item};
use ploceus_lang::units::trim;

/// One line of the bill of materials.
#[derive(Clone, Debug)]
pub struct BomLine {
    pub count: u32,
    pub what: String,
    pub kind: BomKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BomKind {
    /// A part this design makes.
    Made,
    /// Bought hardware.
    Bought,
    /// A reference part: it is not part of the design.
    Reference,
}

/// A bought thing of the design, as the catalogue knows it and as the build found it.
#[derive(Clone, Debug)]
pub struct Line {
    /// The `hardware` line (in its file's range of spans), or the reference part's.
    pub span: Span,
    pub count: u32,
    /// As written: `608 bearing`.
    pub words: String,
    pub note: Option<String>,
    /// The catalogue part drawn in the design that it is (`part m bought { m = std.nema17() }`),
    /// when it is not a hardware line.
    pub part: Option<String>,
    /// The parts drawn in the design that are the thing bought (`as [body, shaft]`), or each of
    /// them one (`bought`, not from the catalogue: [`Line::each`]).
    pub drawn: Vec<String>,
    /// Each part drawn is one of what is bought (four wheels), not a piece of it.
    pub each: bool,
    /// Its name in the catalogue with its size; none when the catalogue does not have it.
    pub title: Option<String>,
    /// That title is what the design calls it, not the catalogue's.
    pub named: bool,
    /// The words did not say which kind, so this is the usual one.
    pub assumed: bool,
    pub kind: String,
    /// Its sizes in mm, named.
    pub dims: Vec<(String, f64)>,
    /// Where those come from.
    pub source: Option<String>,
    /// What else the design says of it, as written: ("voltage", "12 V").
    pub specs: Vec<(String, String)>,
    /// A design that builds it, to draw it, and what its features are made of.
    pub design: Option<String>,
    pub look: Vec<(String, String)>,
    /// The holes it goes in: part and feature.
    pub at: Vec<(String, String)>,
    /// Where each one sits: the part it is in, and the frame (the design's) that its own design
    /// is built in.
    pub placed: Vec<(String, Frame)>,
    /// The nuts its screws go into, where no line of their own buys them: a design that builds
    /// one, and where each sits.
    pub nuts: Option<(String, Vec<(String, Frame)>)>,
    /// What the build found along it.
    pub found: Option<String>,
}

/// What a hardware line's words are: its catalogue entry, and the thread it has.
pub(crate) struct Thing<'a> {
    pub item: Result<Bought<'a>, Miss>,
    /// A screw's diameter and length.
    pub screw: Option<(f64, f64)>,
    pub nut: Option<f64>,
    /// An insert's thread (none in its size when the words do not say).
    pub insert: Option<Option<f64>>,
}

/// What the words of a screw's line and its `specs` say it is made of.
pub(crate) fn grade<'a>(said: impl Iterator<Item = &'a str>, d: f64) -> Option<ploceus_sim::fasteners::Grade> {
    use ploceus_sim::fasteners::Grade;
    let words: Vec<&str> = said.flat_map(|w| w.split_whitespace()).map(|w| w.trim_matches(',')).collect();
    words.iter().find_map(|w| Grade::named(w, d)).or_else(|| {
        // (Zinc is what steel ones are coated with.)
        let coats = |w: &str| ["steel", "zinc", "galvanised", "galvanized"].contains(&w.to_ascii_lowercase().as_str());
        words.iter().find(|w| w.len() > 1 && !coats(w) && ploceus_sim::softening::material(w).is_some()).map(|w| Grade { unknown: Some(w.to_string()), ..Grade::usual() })
    })
}

/// Why nothing passes on a screw of such stuff.
pub(crate) fn unknown_stuff(w: &str) -> String {
    format!("not proven: how strong a screw of {w} is, is not known here: say one that is, like `stainless`, `brass`, `titanium`, `nylon` or `10.9`")
}

/// Read a hardware line's words. A metric screw, nut or insert the catalogue does not have is
/// still checked by the size it says.
pub(crate) fn thing<'a>(words: &[String], custom: bool, own: &'a [Entry]) -> Thing<'a> {
    if custom {
        return Thing { item: Err(Miss::Kind(Vec::new())), screw: None, nut: None, insert: None };
    }
    let item = catalog::find(words, own);
    let (mut screw, mut nut, mut insert) = (None, None, None);
    if let Ok(it) = &item {
        let d = it.value("d");
        match it.entry.kind.as_str() {
            "screw" => screw = d.zip(it.value("l")),
            "nut" => nut = d,
            "insert" => insert = Some(d),
            _ => {}
        }
    } else if is_insert(words) {
        insert = Some(thread_size(words));
    } else if let Some(d) = nut_size(words) {
        nut = Some(d);
    } else {
        screw = screw_size(words);
    }
    Thing { item, screw, nut, insert }
}

/// The parts list as CSV: what is bought, each thing once with its total, then what is made.
pub fn csv(model: &Model) -> String {
    let cell = |s: &str| if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
    let mut rows: Vec<(u32, String, String, String, String)> = Vec::new();
    for l in &model.hardware {
        let name = l.title.clone().unwrap_or_else(|| l.words.clone());
        let used = l.note.clone().or_else(|| l.part.clone()).unwrap_or_else(|| l.drawn.join(" + "));
        match rows.iter_mut().find(|r| r.1 == name) {
            Some(r) => {
                r.0 += l.count;
                if !used.is_empty() && !r.4.split("; ").any(|u| u == used) {
                    r.4 = if r.4.is_empty() { used } else { format!("{}; {used}", r.4) };
                }
            }
            None => {
                let told = l.specs.iter().map(|(k, v)| format!("{k} {v}"));
                let dims = Some(crate::catalog::spec(&l.dims, ", ")).filter(|d| !d.is_empty()).into_iter().chain(told).collect::<Vec<_>>().join(", ");
                rows.push((l.count, name, dims, l.source.clone().unwrap_or_default(), used));
            }
        }
    }
    // Nuts the build found a screw to need, which no line buys.
    for b in model.bom.iter().filter(|b| b.kind == BomKind::Bought && b.what.contains("(captive in `")) {
        let what = b.what.split(" (").next().unwrap_or(&b.what).to_string();
        rows.push((b.count, what, String::new(), String::new(), "captive nut".into()));
    }
    let mut out = "type,count,item,size,source,use\n".to_string();
    for (n, name, dims, source, used) in rows {
        out += &format!("buy,{n},{},{},{},{}\n", cell(&name), cell(&dims), cell(&source), cell(&used));
    }
    for b in model.bom.iter().filter(|b| b.kind == BomKind::Made) {
        out += &format!("make,{},{},,,\n", b.count, cell(&b.what));
    }
    out
}

/// Just inside the screw's outside, off its axis: where its thread meets material.
fn side_of(fr: &Frame, d: f64) -> Vec3 {
    fr.x * (0.45 * d)
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// The length written in a size that no catalogue has: `M6x7.92`, `M6x7.92-29` -> 7.92.
pub(crate) fn length_said(words: &[String]) -> Option<f64> {
    words.iter().find_map(|w| {
        let (_, l) = w.strip_prefix(['M', 'm'])?.split_once(['x', 'X'])?;
        l.split(|c: char| !c.is_ascii_digit() && c != '.').next()?.parse().ok().filter(|l| *l > 0.0)
    })
}

/// `M3x14` -> (3, 14).
fn screw_size(words: &[String]) -> Option<(f64, f64)> {
    words.iter().find_map(|w| {
        let w = w.strip_prefix('M').or_else(|| w.strip_prefix('m'))?;
        let (d, l) = w.split_once(['x', 'X'])?;
        Some((d.parse().ok()?, l.parse().ok()?))
    })
}

/// Whether a line is for threaded inserts (`M3 heat-set insert`, `M3x5 insert`).
fn is_insert(words: &[String]) -> bool {
    words.iter().any(|w| matches!(w.to_ascii_lowercase().rsplit(['-', '_']).next(), Some("insert" | "inserts")))
}

/// The size of a line's screws, nuts or inserts, with or without a length: `M3`, `M3x12`.
fn thread_size(words: &[String]) -> Option<f64> {
    words.iter().find_map(|w| w.strip_prefix('M').or_else(|| w.strip_prefix('m'))?.split(['x', 'X']).next()?.parse().ok())
}

/// Threaded inserts pressed into holes: the thread's size, the part, the hole and where each is.
pub(crate) struct Inserts {
    pub d: f64,
    pub part: usize,
    pub path: String,
    pub frames: Vec<Frame>,
}

impl Inserts {
    /// How far along `dir` from `from` a screw of size `d` going that way reaches the insert
    /// on its axis, if there is one.
    pub fn on_axis(&self, d: f64, from: Vec3, dir: Vec3) -> Option<f64> {
        if (self.d - d).abs() > 0.01 {
            return None;
        }
        let reach = |f: &Frame| {
            let off = f.origin - from;
            let along = off.dot(dir);
            (along > -1.0 && (off - dir * along).length() < 0.3).then_some(along.max(0.0))
        };
        self.frames.iter().filter(|f| f.z.dot(dir).abs() > 0.999).filter_map(reach).min_by(f64::total_cmp)
    }
}

/// The features a hardware line's `at` names.
fn placed_at(ev: &mut Ev, clauses: &[ploceus_lang::ast::Clause]) -> Vec<(usize, String)> {
    let Some(at) = clauses.iter().find(|c| c.kw.name == "at").and_then(|c| c.value.as_ref()) else { return Vec::new() };
    let one = |v| match v {
        Value::Feature(PartRef::Other(i), f) | Value::Faces(PartRef::Other(i), f, _) => Some((i, f)),
        _ => None,
    };
    match ev.eval(at, None, false) {
        Ok(Value::List(items)) => items.into_iter().filter_map(one).collect(),
        Ok(v) => one(v).into_iter().collect(),
        Err(_) => Vec::new(),
    }
}

/// Every insert the file's `hardware` lines put in holes.
pub(crate) fn inserts(ev: &mut Ev, file: &File) -> Vec<Inserts> {
    let mut out = Vec::new();
    let own = ev.components.own_entries();
    for item in &file.items {
        let Item::Hardware { words, custom, clauses, .. } = item else { continue };
        let Some(Some(d)) = thing(words, *custom, &own).insert else { continue };
        for (part, f) in placed_at(ev, clauses) {
            let frames = target_frames(&ev.parts[part], &f);
            out.push(Inserts { d, part, path: format!("{}.{f}", ev.parts[part].name), frames });
        }
    }
    out
}

/// A screw at the bottom of a long bore cut round its hole later on (room for the screwdriver):
/// its hole was made when the part was still whole there, so it went in at the top. Once the part
/// is done its head is where material is left round the hole.
pub(crate) fn down_the_bore(pm: &mut crate::PartModel) {
    let Some(b) = pm.body.as_ref() else { return };
    for (_, _, d, frames) in &mut pm.screws {
        for fr in frames {
            let mut at: Vec<f64> = (0..8)
                .map(|k| {
                    let a = std::f64::consts::FRAC_PI_4 * k as f64 + 0.3;
                    let o = fr.origin + fr.z * 0.01 + (fr.x * a.dcos() + fr.y * a.dsin()) * (0.5 * *d + 0.6);
                    spans(b, o, -fr.z).first().map_or(f64::INFINITY, |s| s.0 - 0.01)
                })
                .collect();
            at.sort_by(f64::total_cmp);
            // (Less deep, `head_seat` finds it.)
            if at[0] >= 15.0 && at[7].is_finite() && at[7] - at[0] < 0.05 {
                fr.origin = fr.origin - fr.z * at[0];
            }
        }
    }
}

/// Whether the design says that the screws of a hole go into something it leaves out: the hole
/// is `fixed`, or their note names a wall.
fn into_the_world(file: &File, ev: &Ev, pi: usize, feat: &str, note: &Option<String>) -> bool {
    use ploceus_lang::ast::{Expr, ExprKind};
    const WALLS: [&str; 14] = ["wall", "walls", "stud", "studs", "plug", "plugs", "joist", "joists", "ceiling", "brick", "masonry", "concrete", "plaster", "drywall"];
    if note.as_ref().is_some_and(|n| n.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| WALLS.contains(&w))) {
        return true;
    }
    fn names(e: &Expr, part: &str, feat: &str) -> bool {
        match &e.kind {
            ExprKind::List(xs) => xs.iter().any(|x| names(x, part, feat)),
            ExprKind::Field { base, field } => names(base, part, feat) || (field.name == feat && crate::expr::render(base) == part),
            _ => false,
        }
    }
    let (part, feat) = (&ev.parts[pi].name, crate::value::split_copy(feat).0);
    file.items.iter().any(|it| matches!(it, Item::Loads { lines, .. } if lines.iter().any(|l| l.kind.name == "fixed" && l.clauses.iter().filter_map(|c| c.value.as_ref()).any(|e| names(e, part, feat)))))
}

/// The holes of a part that wood screws go in through, by the lines that put them there
/// (`hardware 4x30 wood screw x3 at cleat.holes`): a plain `hole(d: 4.5, csk: 9)` does not say it
/// is one. Told whether there are any.
pub(crate) fn wood_holes(own: &[Entry], items: &[Item], pm: &mut crate::PartModel) -> bool {
    use ploceus_lang::ast::{Expr, ExprKind};
    fn named(e: &Expr, part: &str, out: &mut Vec<String>) {
        match &e.kind {
            ExprKind::List(xs) => xs.iter().for_each(|x| named(x, part, out)),
            ExprKind::Field { base, field } if matches!(&base.kind, ExprKind::Name(n) if n == part) => out.push(field.name.clone()),
            _ => {}
        }
    }
    let had = pm.screws.len();
    for item in items {
        let Item::Hardware { words, custom, clauses, .. } = item else { continue };
        let Some(at) = clauses.iter().find(|c| c.kw.name == "at").and_then(|c| c.value.as_ref()) else { continue };
        let mut feats = Vec::new();
        named(at, &pm.name, &mut feats);
        if feats.is_empty() {
            continue;
        }
        let Ok(it) = thing(words, *custom, own).item else { continue };
        let ("wood_screw", Some(d), Some(l)) = (it.entry.kind.as_str(), it.value("d"), it.value("l")) else { continue };
        for f in feats {
            let frames = target_frames(pm, &f);
            let through = frames.first().and_then(|fr| bore_radius(pm, &f, fr)).is_some_and(|r| 2.0 * r > d - 0.05 && 2.0 * r < d + 2.0);
            if through && !pm.screws.iter().any(|s| s.0 == f) {
                // It may be drawn from off the part.
                let head = it.value("head_d").unwrap_or(2.0 * d);
                let frames = frames
                    .into_iter()
                    .map(|fr| opening_of(pm, crate::value::split_copy(&f).0, fr))
                    .map(|fr| Frame { origin: fr.origin - fr.z * coned(pm, &fr, d, head).unwrap_or(0.0), ..fr })
                    .collect();
                pm.screws.push((f, format!("{}x{} wood", trim(d), trim(l)), d, frames));
            }
        }
    }
    pm.screws.len() > had
}

/// The parts a wood screw through part `pi` runs into: how much of it is in each, and how far its
/// point stands out past the last one (0: it ends inside; less: it runs into a hole there).
fn in_wood(ev: &Ev, pi: usize, fr: &Frame, d: f64, l: f64) -> Vec<(usize, f64, f64)> {
    let dir = -fr.z;
    let o = fr.origin + (fr.x * 0.95 + fr.y * 0.31) * (0.5 * d + 0.03) - dir * 0.01;
    let mut out: Vec<(f64, usize, f64, f64)> = Vec::new();
    for k in (0..ev.parts.len()).filter(|&k| k != pi) {
        let Some(b) = &ev.parts[k].body else { continue };
        let all: Vec<(f64, f64)> = spans(b, o, dir).into_iter().map(|(a, z)| (a - 0.01, z - 0.01)).filter(|(_, z)| *z > 0.0).collect();
        let runs: Vec<(f64, f64)> = all.iter().copied().filter(|r| r.0 < l).collect();
        let bite: f64 = runs.iter().map(|(a, z)| z.min(l) - a.max(0.0)).sum();
        if let (Some(first), Some(last)) = (runs.first(), runs.last())
            && bite > 0.05
        {
            // (Ending in a hole across its way, with wood again behind it: not out of the part.)
            // (A wider gap is a room behind a wall, and the point does stand out in that.)
            let crosses = all.windows(2).any(|w| w[0].1 < l - 0.05 && w[1].0 - w[0].1 < 3.0 * d);
            let past = if crosses { -1.0 } else { (l - last.1).max(0.0) };
            out.push((first.0, k, bite, past));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    // (Out of one part and into the next is not out in the air.)
    let n = out.len();
    out.into_iter().enumerate().map(|(i, (_, k, bite, past))| (k, bite, if i + 1 == n { past } else { 0.0 })).collect()
}

/// The parts set screws hold on the shafts they press on, in pairs.
pub(crate) fn grips(ev: &mut Ev, file: &File) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let own = ev.components.own_entries();
    for item in &file.items {
        let Item::Hardware { words, custom, clauses, .. } = item else { continue };
        let Ok(it) = thing(words, *custom, &own).item else { continue };
        let ("set_screw", Some(d), Some(l)) = (it.entry.kind.as_str(), it.value("d"), it.value("l")) else { continue };
        let depth = clauses.iter().find(|c| c.kw.name == "depth").and_then(|c| c.value.as_ref()).and_then(|e| if let Ok(Value::Num(v, _)) = ev.eval(e, None, false) { Some(v) } else { None });
        for (part, f) in placed_at(ev, clauses) {
            for fr in target_frames(&ev.parts[part], &f) {
                if let Some((_, _, Some(on))) = crate::seals::set_screw(ev, part, &fr, (d, l), depth) {
                    let pair = (ev.parts[part].name.clone(), ev.parts[on].name.clone());
                    if !out.contains(&pair) {
                        out.push(pair);
                    }
                }
            }
        }
    }
    out
}

/// `M8 nut` -> 8. Also a kind of nut in one word: `M4 hex_nut`, `M3 nylock_nut`.
fn nut_size(words: &[String]) -> Option<f64> {
    let nut = |w: &String| {
        let w = w.to_ascii_lowercase();
        w == "nut" || w == "nuts" || w.ends_with("_nut") || w.ends_with("_nuts")
    };
    if !words.iter().any(nut) {
        return None;
    }
    words.iter().find_map(|w| {
        let w = w.strip_prefix('M').or_else(|| w.strip_prefix('m'))?;
        (!w.contains(['x', 'X'])).then(|| w.parse().ok()).flatten()
    })
}

fn axis_word(d: Vec3) -> String {
    for (n, a) in [("x", Vec3::X), ("y", Vec3::Y), ("z", Vec3::Z)] {
        if d.dot(a) > 0.99 {
            return format!("+{n}");
        }
        if d.dot(a) < -0.99 {
            return format!("-{n}");
        }
    }
    format!("({}, {}, {})", trim(r1(d.x)), trim(r1(d.y)), trim(r1(d.z)))
}

/// Material spans along a ray, from each body's entries and exits.
pub(crate) fn spans(b: &Body, o: Vec3, dir: Vec3) -> Vec<(f64, f64)> {
    let mut ts: Vec<f64> = ray_hits(b, o, dir).into_iter().map(|(t, _)| t).filter(|t| *t > 0.0).collect();
    ts.sort_by(|a, b| a.total_cmp(b));
    ts.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    ts.chunks(2).filter(|c| c.len() == 2).map(|c| (c[0], c[1])).collect()
}

/// The same from a point that may be in the material itself: both ways along the line, nearest first.
fn standing(b: &Body, o: Vec3, dir: Vec3) -> Vec<(f64, f64)> {
    const FAR: f64 = 5000.0;
    let mut all: Vec<(f64, f64)> = spans(b, o + dir * FAR, -dir).into_iter().map(|s| (FAR - s.1, FAR - s.0)).collect();
    all.reverse();
    all
}

/// Where each screw of a hole feature (or one copy, `holes[2]`) goes in: its entry frame,
/// the screw running along −z.
pub(crate) fn target_frames(pm: &crate::PartModel, feat: &str) -> Vec<Frame> {
    let (base, copy) = crate::value::split_copy(feat);
    match pm.screws.iter().find(|s| s.0 == base) {
        Some(s) => match copy {
            Some(k) => s.3.get(k as usize - 1).copied().into_iter().collect(),
            None => s.3.clone(),
        },
        None => pm.feats.iter().find(|f| f.name == base).map(|f| f.copies(copy).map(|i| i.frame).collect()).unwrap_or_default(),
    }
}

/// A hardware line written out again with a screw size (`M4x25`) in place of its own, and a
/// `nut:` added when given: a fix that can be tried as it is.
fn line_with(words: &[String], count: u32, clauses: &[ploceus_lang::ast::Clause], note: &Option<String>, size: &str, nut: Option<&str>) -> String {
    let words: Vec<String> = words.iter().map(|w| if screw_size(std::slice::from_ref(w)).is_some() || (size.contains('x') && w.contains('x') && w.split('x').all(|p| p.parse::<f64>().is_ok())) { size.to_string() } else { w.clone() }).collect();
    let count = clauses.iter().find(|c| c.kw.name == "count").and_then(|c| c.value.as_ref()).map_or(count.to_string(), |v| format!("{{{}}}", crate::expr::render(v)));
    let mut out = format!("hardware {} x{count}", words.join(" "));
    for c in clauses.iter().filter(|c| c.kw.name != "count" && !(nut.is_some() && c.kw.name == "nut")) {
        let Some(v) = &c.value else { continue };
        let sep = if c.kw.name == "at" { " " } else { ": " };
        out += &format!(" {}{sep}{}", c.kw.name, crate::expr::render(v));
    }
    if let Some(n) = nut {
        out += &format!(" nut: {n}");
    }
    if let Some(n) = note {
        out += &format!(" \"{n}\"");
    }
    out
}

/// The bore of a plain hole on the screw's axis: its smallest radius there.
fn bore_radius(pm: &crate::PartModel, base: &str, fr: &Frame) -> Option<f64> {
    let b = pm.body.as_ref()?;
    (0..b.faces.len())
        .filter(|&i| b.faces[i].tag.feature == base)
        .filter_map(|i| match b.surface_of(ploceus_kernel::FaceId(i as u32)) {
            ploceus_geom::Surface::Cylinder { frame, radius } if frame.z.dot(fr.z).abs() > 0.999 => {
                let off = frame.origin - fr.origin;
                ((off - fr.z * off.dot(fr.z)).length() < 0.3).then_some(*radius)
            }
            _ => None,
        })
        .min_by(f64::total_cmp)
}

/// The screws of every `hardware` line placed in holes: each one's entry point, the way it
/// points (into the part) and what it is (`M4x20 socket`). Nothing is reported here.
pub(crate) fn bolt_axes(ev: &mut Ev, file: &File) -> Vec<(Vec3, Vec3, String)> {
    let mut out = Vec::new();
    let own = ev.components.own_entries();
    for item in &file.items {
        let Item::Hardware { words, custom, clauses, .. } = item else { continue };
        if thing(words, *custom, &own).screw.is_none() {
            continue;
        }
        let Some(at) = clauses.iter().find(|c| c.kw.name == "at").and_then(|c| c.value.as_ref()) else { continue };
        let targets: Vec<(usize, String)> = match ev.eval(at, None, false) {
            Ok(Value::Feature(PartRef::Other(i), f)) | Ok(Value::Faces(PartRef::Other(i), f, _)) => vec![(i, f)],
            Ok(Value::List(items)) => items
                .into_iter()
                .filter_map(|v| match v {
                    Value::Feature(PartRef::Other(i), f) | Value::Faces(PartRef::Other(i), f, _) => Some((i, f)),
                    _ => None,
                })
                .collect(),
            _ => continue,
        };
        for (i, f) in targets {
            for fr in target_frames(&ev.parts[i], &f) {
                out.push((fr.origin, -fr.z, words.join(" ")));
            }
        }
    }
    out
}

/// Where a screw goes into a plain bore (`cut cylinder(d: 4.4, …)` may be placed from either
/// end, or start off the part): the frame as it is when it enters the part's material there;
/// else at the end of that material facing away from the other parts (the head's side, the
/// rest of the stack lies the other way), going in.
fn entry_of(ev: &Ev, pi: usize, fr: Frame, d: f64) -> Frame {
    let Some(b) = ev.parts[pi].body.as_ref() else { return fr };
    let side = fr.x * (0.5 * d + 0.8);
    let ahead = spans(b, fr.origin + fr.z * 0.01 + side, -fr.z).first().map(|s| s.0);
    if ahead.is_some_and(|s| s < 0.5) {
        return fr;
    }
    // The part's material along the axis, from far out on the +z side.
    const FAR: f64 = 5000.0;
    let from = fr.origin + fr.z * FAR;
    let own = spans(b, from + side, -fr.z);
    let (Some(first), Some(last)) = (own.first(), own.last()) else { return fr };
    let (top, bottom) = (from - fr.z * first.0, from - fr.z * last.1);
    // How far beyond an end the next part is: the stack goes on past the nearer one, so the head
    // is not there. Across the slit of a clamp in halves too, where the bore is drawn from its far
    // end; one drawn into the part (its head sunk in, say) goes in there, whatever stands in front.
    let beyond = |at: Vec3, out: Vec3| ev.parts.iter().enumerate().filter(|(k, _)| *k != pi).filter_map(|(_, q)| spans(q.body.as_ref()?, at + out * 0.01 + side, out).first().map(|s| s.0)).fold(f64::INFINITY, f64::min);
    let (over, under) = (beyond(top, fr.z), beyond(bottom, -fr.z));
    if over < if ahead.is_none() { GAP } else { 1.0 } && over < under && under >= 1.0 {
        // In from the bottom end, going +z: the frame turned over (x kept, y and z reversed).
        return Frame { origin: bottom, x: fr.x, y: -fr.y, z: -fr.z };
    }
    Frame { origin: top, ..fr }
}

/// Where a thing goes into a plain bore: at the end of the bore's wall that is open, whichever way
/// the cut was drawn and however far off the part it starts (a bearing's seat cut upward from its
/// shoulder, a pin's hole drawn `through` from beside the part).
fn opening_of(pm: &crate::PartModel, base: &str, fr: Frame) -> Frame {
    let (Some(b), Some(r)) = (pm.body.as_ref(), bore_radius(pm, base, &fr)) else { return fr };
    // The stretches of wall along the axis, from far on the frame's +z.
    let mut walls: Vec<(f64, f64)> = (0..b.faces.len())
        .filter(|&i| b.faces[i].tag.feature == base)
        .filter(|&i| {
            matches!(b.surface_of(ploceus_kernel::FaceId(i as u32)), ploceus_geom::Surface::Cylinder { frame, radius } if (radius - r).abs() < 1e-6 && frame.z.dot(fr.z).abs() > 0.999 && {
                let off = frame.origin - fr.origin;
                (off - fr.z * off.dot(fr.z)).length() < 0.3
            })
        })
        .filter_map(|i| {
            let at = b.edges_of_face(ploceus_kernel::FaceId(i as u32)).into_iter().map(|e| &b.edges[e.ix()]).flat_map(|e| (0..=8).map(|k| (e.curve.eval(e.t0 + (e.t1 - e.t0) * k as f64 / 8.0) - fr.origin).dot(fr.z)));
            at.fold(None, |s: Option<(f64, f64)>, z| Some(s.map_or((z, z), |s| (s.0.min(z), s.1.max(z)))))
        })
        .collect();
    walls.sort_by(|a, b| b.1.total_cmp(&a.1));
    let Some(&(mut lo, hi)) = walls.iter().find(|w| w.0 < 0.5).or(walls.first()) else { return fr };
    for w in &walls {
        if w.1 >= lo - 0.01 && w.0 < lo && w.1 <= hi + 0.01 {
            lo = w.0;
        }
    }
    // Shut where the part stands in the way just past the wall's end.
    let shut = |at: f64, out: Vec3| (0..4).any(|k| {
        let a = std::f64::consts::FRAC_PI_2 * k as f64 + 0.3;
        let from = fr.origin + fr.z * at + (fr.x * a.dcos() + fr.y * a.dsin()) * (0.9 * r) - out * 0.1;
        spans(b, from, out).first().is_some_and(|s| s.0 < 0.2)
    });
    let (above, below) = (shut(hi, fr.z), shut(lo, -fr.z));
    if above && !below {
        return Frame { origin: fr.origin + fr.z * lo, x: fr.x, y: -fr.y, z: -fr.z };
    }
    if above || hi.abs() < 0.5 {
        return fr;
    }
    // A mouth rounded or chamfered where the hole was placed on its face: it still goes in there.
    if hi < 0.0 && -hi < 2.0 * r {
        let around = (0..4).filter(|k| {
            let a = std::f64::consts::FRAC_PI_2 * *k as f64 + 0.3;
            standing(b, fr.origin + (fr.x * a.dcos() + fr.y * a.dsin()) * (r - 1.05 * hi + 0.3), -fr.z).iter().any(|s| s.0.abs() < 0.05)
        });
        if around.count() >= 2 {
            return fr;
        }
    }
    Frame { origin: fr.origin + fr.z * hi, ..fr }
}

/// How far down from the frame a countersunk head comes to rest in a cone cut round its hole, by
/// `csk:` or as a feature of its own (less than 0: that far above it). None: no cone there.
fn coned(pm: &crate::PartModel, fr: &Frame, d: f64, head: f64) -> Option<f64> {
    let b = pm.body.as_ref()?;
    let on = |o: Vec3| (o - fr.z * o.dot(fr.z)).length() < 0.05;
    let cone = (0..b.faces.len()).any(|i| match b.surface_of(ploceus_kernel::FaceId(i as u32)) {
        ploceus_geom::Surface::Cone { frame, .. } => {
            let (_, c) = ploceus_kernel::face_area_centroid(b, ploceus_kernel::FaceId(i as u32));
            frame.z.dot(fr.z).abs() > 0.999 && on(frame.origin - fr.origin) && (c - fr.origin).dot(fr.z).abs() < head
        }
        _ => false,
    });
    if !cone {
        return None;
    }
    // From above, clear of the part: the head's own slope is 45 degrees.
    let up = ray_hits(b, fr.origin, fr.z).into_iter().map(|h| h.0).filter(|t| *t > 1e-6).fold(20.0, f64::min) - 0.01;
    let (from, to) = (0.5 * d + 0.05, 0.5 * head - 0.02);
    let rest = (0..=12).flat_map(|k| (0..4).map(move |j| (from + (to - from) * k as f64 / 12.0, std::f64::consts::FRAC_PI_2 * j as f64 + 0.3)));
    let down = rest.filter_map(|(r, a)| spans(b, fr.origin + fr.z * up + (fr.x * a.dcos() + fr.y * a.dsin()) * r, -fr.z).first().map(|s| s.0 - up - (0.5 * head - r)));
    Some(down.fold(f64::INFINITY, f64::min)).filter(|x| x.is_finite())
}

/// Whether a screw going in at `start` along `dir` can reach a nut whose near face is `near`
/// along it: no floor across its path before then (a blind hole's end; a nut trap's printed
/// roof, under 1 mm, is pierced), and no gap of air wider than `GAP` in the material around it.
pub(crate) fn reaches(ev: &Ev, start: Vec3, side: Vec3, dir: Vec3, near: f64) -> bool {
    let mut around: Vec<(f64, f64)> = Vec::new();
    for b in ev.parts.iter().filter_map(|q| q.body.as_ref()) {
        if spans(b, start, dir).iter().any(|&(a, z)| a < near - 0.05 && z.min(near) - a > 1.0) {
            return false;
        }
        around.extend(spans(b, start + side, dir).into_iter().filter(|s| s.0 < near));
    }
    around.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut end = 0.0f64;
    for (a, z) in around {
        if a > end + GAP {
            return false;
        }
        end = end.max(z);
    }
    near <= end + GAP
}

/// The stack a screw passes along its axis: the far end of the material around its path
/// (gaps of air up to `GAP` mm between, like a fork's slot) before anything closes the path
/// on its axis, and the parts it is in. Measured just inside the screw's outside.
const GAP: f64 = 25.0;
fn stack(ev: &Ev, start: Vec3, side: Vec3, dir: Vec3) -> Option<(f64, Vec<String>)> {
    let floor = ev.parts.iter().filter_map(|q| q.body.as_ref()).filter_map(|b| spans(b, start, dir).first().map(|s| s.0)).fold(f64::INFINITY, f64::min);
    let mut all: Vec<(f64, f64, &str)> = Vec::new();
    for q in &ev.parts {
        let Some(b) = &q.body else { continue };
        all.extend(spans(b, start + side, dir).into_iter().filter(|s| s.0 < floor).map(|(a, z)| (a, z.min(floor), q.name.as_str())));
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut end, mut names): (f64, Vec<String>) = (0.0, Vec::new());
    for (a, z, n) in all {
        if a > end + GAP {
            break;
        }
        end = end.max(z);
        if !names.iter().any(|x| x == n) {
            names.push(n.to_string());
        }
    }
    (end > 0.0).then_some((end, names))
}

pub(crate) fn check(ev: &mut Ev, file: &File, model: &mut Model) -> Vec<BomLine> {
    let bom = check_lines(ev, file, model);
    let mut lines = part_lines(ev);
    lines.extend(bom);
    lines
}

/// The `hardware` lines of a file, checked against the holes they go in.
pub(crate) fn check_lines(ev: &mut Ev, file: &File, model: &mut Model) -> Vec<BomLine> {
    let mut bom: Vec<BomLine> = Vec::new();
    let own = ev.components.own_entries();
    let mark = model.hardware.len();
    // The line being read, and how many notes there were before it.
    let mut open: Option<usize> = None;
    // The traps a nut line of its own puts nuts in (`hardware M4 hex_nut x1 at arm.trap`).
    let mut nut_lines: Vec<(usize, String)> = Vec::new();
    // The parts such lines put their nuts at, with the size.
    let mut nuts_at: Vec<(String, f64)> = Vec::new();
    for item in &file.items {
        if let Item::Hardware { words, custom, clauses, .. } = item
            // (`"M3 nyloc nut"`, in the maker's words, is a nut as well.)
            && let Some(size) = if *custom { nut_size(&words.iter().flat_map(|w| w.split_whitespace().map(String::from)).collect::<Vec<_>>()) } else { thing(words, false, &own).nut }
            && let Some(at) = clauses.iter().find(|c| c.kw.name == "at").and_then(|c| c.value.as_ref())
        {
            let before = nut_lines.len();
            match ev.eval(at, None, false) {
                Ok(Value::Feature(PartRef::Other(i), f)) | Ok(Value::Faces(PartRef::Other(i), f, _)) => nut_lines.push((i, f)),
                Ok(Value::List(items)) => nut_lines.extend(items.into_iter().filter_map(|v| match v {
                    Value::Feature(PartRef::Other(i), f) | Value::Faces(PartRef::Other(i), f, _) => Some((i, f)),
                    _ => None,
                })),
                _ => {}
            }
            nuts_at.extend(nut_lines[before..].iter().filter_map(|n| Some((ev.parts.get(n.0)?.name.clone(), size))));
        }
    }
    let inserts = inserts(ev, file);
    // Nuts and washers put on bolts (`nut: lock`): lines of their own, after all that are written.
    let mut put_on: Vec<Line> = Vec::new();
    for item in &file.items {
        let Item::Hardware { words, custom, count, clauses, note, source, specs, span } = item else { continue };
        let what = words.join(" ");
        // `x{n}`: worked out.
        let sum = match clauses.iter().find(|c| c.kw.name == "count").and_then(|c| c.value.as_ref()) {
            None => None,
            Some(e) => match ev.eval(e, None, false) {
                Ok(Value::Num(v, None)) if v.fract().abs() < 1e-9 && (1.0..=10_000.0).contains(&v) => Some(v as u32),
                Ok(v) => {
                    ev.diags.push(Diag::error("E0328", format!("a hardware count is a whole number of at least 1, got {}", v.show()), e.span).fix("e.g. `x{n}` with `param n = 6 in 4..12`"));
                    continue;
                }
                Err(Fail::D(d)) => {
                    ev.diags.push(d);
                    continue;
                }
                Err(_) => continue,
            },
        };
        let count = &sum.unwrap_or(*count);
        close(model, open.replace(model.notes.len()));
        let th = thing(words, *custom, &own);
        let mut l = line(&th, *span, *count, &what, note);
        l.source = source.clone().or(l.source);
        l.specs = said_specs(ev, specs);
        l.drawn = stands_for(ev, clauses);
        let is_drawn = !l.drawn.is_empty();
        model.hardware.push(l);
        if let (Err(m), false) = (&th.item, *custom) {
            ev.diags.push(catalog::unknown(&what, m, *span));
        }
        bom.push(BomLine { count: *count, what: format!("{what}{}", note.as_ref().map(|n| format!(" ({n})")).unwrap_or_default()), kind: BomKind::Bought });
        let Some(at) = clauses.iter().find(|c| c.kw.name == "at").and_then(|c| c.value.as_ref()) else {
            // (Drawn where it goes, it is checked against the rest as a part.)
            if is_drawn {
                continue;
            }
            model.notes.push(crate::Note::new("N0201", format!("hardware: {count}x {what} (not placed: add `at part.holes` to check it against the holes it goes in)")));
            continue;
        };
        let targets: Vec<(usize, String)> = match ev.eval(at, None, false) {
            Ok(Value::Feature(PartRef::Other(i), f)) | Ok(Value::Faces(PartRef::Other(i), f, _)) => vec![(i, f)],
            Ok(Value::List(items)) if !items.is_empty() => {
                let mut out = Vec::new();
                let mut ok = true;
                for it in items {
                    match it {
                        Value::Feature(PartRef::Other(i), f) | Value::Faces(PartRef::Other(i), f, _) => out.push((i, f)),
                        other => {
                            ev.diags.push(Diag::error("E0580", format!("`at` list elements must be features like `lid.screws`; got {}", other.describe()), at.span));
                            ok = false;
                            break;
                        }
                    }
                }
                if !ok {
                    continue;
                }
                out
            }
            Ok(v) => {
                ev.diags.push(Diag::error("E0580", format!("`at` names the holes the hardware goes in, like `lid.screws` or `[yoke.tilt_r, yoke.tilt_l]`; got {}", v.describe()), at.span));
                continue;
            }
            Err(Fail::D(d)) => {
                ev.diags.push(d);
                continue;
            }
            Err(_) => continue,
        };
        let mut all_frames: Vec<(usize, String, Vec<Frame>)> = Vec::new();
        let mut total_places = 0usize;
        for (pi, feat) in targets {
            let pm = &ev.parts[pi];
            let path = format!("{}.{feat}", pm.name);
            let mut frames = target_frames(pm, &feat);
            // A screw in a plain bore: where it goes in, whichever end the bore was placed from.
            let grub = th.item.as_ref().ok().filter(|it| it.entry.kind == "set_screw").and_then(|it| it.value("d"));
            if !pm.screws.iter().any(|s| s.0 == crate::value::split_copy(&feat).0) {
                frames = match th.screw.map(|s| s.0).or(grub) {
                    Some(d) => frames.into_iter().map(|fr| entry_of(ev, pi, fr, d)).collect(),
                    None => frames.into_iter().map(|fr| opening_of(pm, crate::value::split_copy(&feat).0, fr)).collect(),
                };
            }
            if frames.is_empty() {
                ev.diags.push(Diag::warning("W0580", format!("`{path}` did not build, so the {what} were not checked"), *span));
                continue;
            }
            total_places += frames.len();
            all_frames.push((pi, feat, frames));
        }
        if all_frames.is_empty() {
            continue;
        }
        let path_list = all_frames.iter().map(|(pi, f, _)| format!("{}.{f}", ev.parts[*pi].name)).collect::<Vec<_>>().join("`, `");
        if total_places as u32 != *count {
            ev.diags.push(
                Diag::warning("W0580", format!("{count}x {what}, but `{path_list}` has {total_places} place{}", if total_places == 1 { "" } else { "s" }), *span)
                    .path(format!("{}.{}", ev.parts[all_frames[0].0].name, all_frames[0].1))
                    .fix("make the count match the holes (or the holes match the count)"),
            );
        }
        if let Some(l) = model.hardware.last_mut() {
            l.at = all_frames.iter().map(|(pi, f, _)| (ev.parts[*pi].name.clone(), crate::value::split_copy(f).0.to_string())).collect();
            if let Ok(it) = &th.item {
                l.placed = all_frames.iter().flat_map(|(pi, f, frames)| frames.iter().map(|fr| (ev.parts[*pi].name.clone(), sits(ev, *pi, f, fr, it))).collect::<Vec<_>>()).collect();
                let placed = l.placed.clone();
                buried_head(ev, it, &what, &all_frames, &placed, *span);
            }
        }
        // Nuts: check target pocket shape and opening direction.
        if let Some(d) = th.nut {
            for (pi, feat, frames) in &all_frames {
                let pm = &ev.parts[*pi];
                let path = format!("{}.{feat}", pm.name);
                let (base, _) = crate::value::split_copy(feat);
                let summary = pm.features.iter().find(|f| f.name == base).map(|f| f.summary.as_str()).unwrap_or("");
                let is_trap = summary.contains("hex") || summary.contains("nut");
                // On the face round a plain hole through: a loose nut, turned with a spanner.
                let loose = summary.starts_with("hole") && summary.contains("through") && bore_radius(pm, base, &frames[0]).is_some_and(|r| 2.0 * r >= d - 0.05 && 2.0 * r <= 1.4 * d);
                if loose {
                    model.notes.push(crate::Note::new("N0201", format!("hardware: {count}x {what} at `{path}`: loose on the face there (no pocket holds it, so it needs a spanner; `cut hex(M{} nut) on <face>` makes one)", trim(d))));
                    continue;
                }
                let fr = frames[0];
                let open_dir = axis_word(fr.z);
                if !is_trap {
                    ev.diags.push(
                        Diag::warning("W0584", format!("the {what} is placed at `{path}` ({summary}), which does not look like a hex nut trap"), *span)
                            .path(path.clone())
                            .fix(format!("cut a nut trap with `cut hex(M{} nut) on <face>`", trim(d))),
                    );
                    model.notes.push(crate::Note::new("N0201", format!("hardware: {count}x {what} at `{path}` (not a hex nut trap)")));
                } else {
                    // Check if any screw/bolt shares this axis and pushes toward the open side.
                    let mut load_note = format!("pocket opens {open_dir}");
                    let mut pulled_in = false;
                    let mut pulled_out = false;
                    for (si, q) in ev.parts.iter().enumerate() {
                        for (sf, _, _, sframes) in &q.screws {
                            for sfr in sframes {
                                let delta = sfr.origin - fr.origin;
                                let perp = (delta - fr.z * delta.dot(fr.z)).length();
                                if perp > 1.0 || sfr.z.dot(fr.z).abs() < 0.95 {
                                    continue;
                                }
                                // A screw head entering from the same side as the nut trap pulls the nut OUT
                                // when tightened (only valid if something else opposes it).
                                if si == *pi && sf == base {
                                    continue;
                                }
                                if sfr.z.dot(fr.z) > 0.95 {
                                    pulled_out = true;
                                    load_note += &format!("; screw `{}.{sf}` enters from the same ({open_dir}) side", q.name);
                                } else {
                                    pulled_in = true;
                                    load_note += &format!("; screw `{}.{sf}` enters from the opposite side (pulls nut into seat)", q.name);
                                }
                            }
                        }
                    }
                    if pulled_out && !pulled_in {
                        ev.diags.push(
                            Diag::warning("W0584", format!("the {what} pocket `{path}` opens {open_dir}, the same side a screw enters from: tightening a pulling screw can pull the nut toward its open side"), *span)
                                .path(path.clone())
                                .fix("open the nut pocket on the far face from the screw head, or trap the nut from the side (for a pushing clamp screw, open toward the pad/workpiece instead)"),
                        );
                    }
                    model.notes.push(crate::Note::new("N0201", format!("hardware: {count}x {what} at `{path}`: {load_note}")));
                }
            }
            continue;
        }
        // Inserts: a screw of their size should come in on their axis.
        if let Some(thread) = th.insert {
            let mut text = format!("hardware: {count}x {what} at `{path_list}`");
            if let Ok(it) = &th.item {
                seats(ev, it, &what, &all_frames, *span);
            }
            if let Some(d) = thread {
                let screws: Vec<(String, Frame)> = ev.parts.iter().flat_map(|q| q.screws.iter().filter(|s| (s.2 - d).abs() < 0.01).flat_map(move |s| s.3.iter().map(move |f| (format!("{}.{}", q.name, s.0), *f)))).collect();
                // From each insert's axis to the nearest screw's that runs the same way.
                let off = |f: &Frame| {
                    screws
                        .iter()
                        // (Within a long screw's reach of it.)
                        .filter(|(p, s)| s.z.dot(f.z).abs() > 0.999 && (s.origin - f.origin).dot(f.z).abs() < 12.0 * d && !all_frames.iter().any(|(pi, g, _)| *p == format!("{}.{g}", ev.parts[*pi].name)))
                        .map(|(p, s)| {
                            let q = s.origin - f.origin;
                            ((q - f.z * q.dot(f.z)).length(), p.clone())
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                };
                let near: Vec<(f64, String)> = all_frames.iter().flat_map(|(_, _, fr)| fr.iter()).filter_map(off).collect();
                match near.iter().max_by(|a, b| a.0.total_cmp(&b.0)) {
                    Some((o, p)) if *o > 0.3 && *o < 20.0 => {
                        ev.diags.push(
                            Diag::warning("W0584", format!("the {what} in `{path_list}` and the screw holes `{p}` are not on one axis: {} mm apart", trim(r1(*o))), *span)
                                .path(path_list.clone())
                                .fix("give both the same points: `at {x: …, y: …}` is in the design's coordinates, but a point set (`corners(…)`, `row(…)`) on a face counts from that face's middle, so faces with different middles put it in different places"),
                        );
                    }
                    Some((o, p)) if *o <= 0.3 && near.len() == total_places => text += &format!(": the screws through `{p}` thread into them"),
                    _ => {}
                }
            }
            model.notes.push(crate::Note::new("N0201", text));
            continue;
        }
        // How far down a set screw goes (`depth: 5`), or until it presses on something.
        let down = clauses.iter().find(|c| c.kw.name == "depth").and_then(|c| c.value.as_ref());
        let is_set = th.item.as_ref().is_ok_and(|it| it.entry.kind == "set_screw");
        if let Some(e) = down.filter(|_| !is_set) {
            ev.diags.push(Diag::error("E0580", format!("`depth:` on a `hardware` line says how far down its tapped hole a set screw goes; a {what} sits where its hole says"), e.span).fix("leave `depth:` out, or put it on the hole"));
        }
        let down = match down.filter(|_| is_set).map(|e| (ev.eval(e, None, false), e.span)) {
            Some((Ok(Value::Num(v, _)), _)) => Some(v),
            Some((Err(Fail::D(d)), _)) => {
                ev.diags.push(d);
                None
            }
            Some((Ok(v), at)) => {
                ev.diags.push(Diag::error("E0580", format!("`depth:` is how far below the face the set screw's end sits, in mm; got {}", v.describe()), at).fix("e.g. `depth: 5`"));
                None
            }
            _ => None,
        };
        if let (Ok(it), true) = (&th.item, is_set)
            && let (Some(d), Some(l)) = (it.value("d"), it.value("l"))
            && all_frames.iter().all(|(pi, f, fr)| bore_radius(&ev.parts[*pi], crate::value::split_copy(f).0, &fr[0]).is_some_and(|r| 2.0 * r < d + 0.02))
        {
            let sat: Vec<(usize, Frame, Option<(f64, String, Option<usize>)>)> = all_frames.iter().flat_map(|(pi, _, fr)| fr.iter().map(|f| (*pi, *f))).map(|(pi, f)| (pi, f, crate::seals::set_screw(ev, pi, &f, (d, l), down))).collect();
            if let Some((_, _, Some((_, said, _)))) = sat.first() {
                let short = sat.iter().find_map(|(pi, f, s)| Some((*pi, crate::seals::short_of(ev, *pi, f, l, s.as_ref()?.0)?)));
                if let Some((pi, (gap, of, deep))) = short {
                    ev.diags.push(
                        Diag::warning("W0730", format!("the {what} at `{path_list}` stops on `{}`'s own material, {} mm short of `{of}`: it does not press on it, so it holds nothing", ev.parts[pi].name, trim(r1(gap))), *span)
                            .path(path_list.clone())
                            .fix(format!("cut its hole on into the bore `{of}` runs in: `depth: {}` or more, or `through`", trim((deep * 10.0).ceil() / 10.0))),
                    );
                }
                model.notes.push(crate::Note::new("N0201", format!("hardware: {count}x {what} at `{path_list}`{said}")));
                if let Some(m) = model.hardware.last_mut() {
                    m.placed = sat.iter().map(|(pi, f, s)| (ev.parts[*pi].name.clone(), Frame { origin: f.origin - f.z * s.as_ref().map_or(0.0, |s| s.0), ..*f })).collect();
                }
                continue;
            }
        }
        // An O-ring lies along its groove.
        if let Ok(it) = &th.item
            && crate::seals::is_ring(it)
        {
            let lie: Vec<(usize, Vec<crate::seals::Seal>)> = all_frames.iter().map(|(pi, f, _)| (*pi, crate::seals::rings(ev, it, &what, *pi, f, *span))).collect();
            let unread = lie.iter().any(|x| x.1.is_empty());
            let all: Vec<(usize, crate::seals::Seal)> = lie.into_iter().flat_map(|(pi, v)| v.into_iter().map(move |s| (pi, s))).collect();
            let mut said: Vec<String> = Vec::new();
            for (_, s) in &all {
                if !said.contains(&s.said) {
                    said.push(s.said.clone());
                    ev.diags.extend(s.diags.iter().cloned());
                }
            }
            if unread {
                said.push("squeeze not checked (no groove with a floor of one width all the way round)".into());
            }
            model.notes.push(crate::Note::new("N0201", format!("hardware: {count}x {what} at `{path_list}`: {}", said.join("; "))));
            if let (Some(m), Some((_, first))) = (model.hardware.last_mut(), all.first())
                && all.iter().all(|(_, s)| s.design == first.design)
            {
                m.look = vec![("body".into(), "rubber".into())];
                m.placed = all.iter().map(|(pi, s)| (ev.parts[*pi].name.clone(), s.at)).collect();
                m.design = Some(first.design.clone());
            }
            continue;
        }
        // (Only a screw or a bolt puts them on its end.)
        if th.screw.is_none()
            && let Some(c) = clauses.iter().find(|c| matches!(c.kw.name.as_str(), "nut" | "washer" | "washers"))
        {
            ev.diags.push(
                Diag::warning("W0584", format!("`{}:` is not read on a {what}: only a screw or a bolt takes one, so none is bought or drawn", c.kw.name), c.kw.span)
                    .path(path_list.clone())
                    .fix(format!("give it a line of its own at the same place: `hardware M12 {} x1 at {path_list}`", if c.kw.name == "nut" { "lock nut" } else { "washer" })),
            );
        }
        // A wood screw: what it bites into, how far, and whether its point comes out.
        if let Ok(it) = &th.item
            && it.entry.kind == "wood_screw"
            && let (Some(d), Some(l)) = (it.value("d"), it.value("l"))
            && let Some((pi, feat, frames)) = all_frames.first().filter(|x| ev.parts[x.0].screws.iter().any(|s| s.0 == crate::value::split_copy(&x.1).0)).cloned()
        {
            let path = format!("{}.{feat}", ev.parts[pi].name);
            let mut text = format!("hardware: {count}x {what} at `{path_list}`");
            let bites: Vec<Vec<(usize, f64, f64)>> = frames.iter().map(|fr| in_wood(ev, pi, fr, d, l)).collect();
            let worst = bites.iter().min_by(|a, b| a.iter().map(|x| x.1).sum::<f64>().total_cmp(&b.iter().map(|x| x.1).sum())).cloned().unwrap_or_default();
            let pm = &ev.parts[pi];
            let line = |l: f64| line_with(words, *count, clauses, note, &format!("{}x{}", trim(d), trim(l)), None);
            if bites.iter().all(|b| b.len() == 1) {
                let mut into: Vec<usize> = bites.iter().map(|b| b[0].0).collect();
                into.sort_unstable();
                into.dedup();
                text += &format!(": {} mm into {}", trim(r1(worst[0].1)), into.iter().map(|&k| format!("`{}`", ev.parts[k].name)).collect::<Vec<_>>().join(", "));
            } else if !worst.is_empty() {
                text += &format!(": {} into {}", worst.iter().map(|x| format!("{} mm", trim(r1(x.1)))).collect::<Vec<_>>().join(" and "), worst.iter().map(|x| format!("`{}`", ev.parts[x.0].name)).collect::<Vec<_>>().join(" and "));
            }
            let bite: f64 = worst.iter().map(|x| x.1).sum();
            let wood = worst.first().is_none_or(|x| ev.parts[x.0].of.as_ref().is_some_and(|o| o.row.class == crate::material::Class::Wood));
            if wood && bite >= 2.0 * d && bite < 4.0 * d - 0.05 {
                text += &format!(" (short: {} mm, 4 times its diameter, is the least for one that carries a load)", trim(4.0 * d));
            }
            // Its head against the part it was to hold: it was drawn from the wrong side.
            let over = frames.iter().chain(all_frames.iter().flat_map(|x| x.2.iter())).find_map(|fr| {
                let rays = [0.0, 0.7 * d].map(|o| fr.origin + fr.x * o);
                ev.parts.iter().enumerate().filter(|(k, _)| *k != pi).find(|(_, q)| q.body.as_ref().is_some_and(|b| rays.iter().all(|o| standing(b, *o, fr.z).iter().any(|s| s.0 > -1.0 && s.0 < 1.0 && s.1 > 1.0)))).map(|(_, q)| (q.name.clone(), fr.z))
            });
            if worst.is_empty()
                && let Some((other, z)) = &over
                && !all_frames.iter().any(|(i, f, _)| into_the_world(file, ev, *i, f, note))
            {
                ev.diags.push(
                    Diag::warning("W0730", format!("the {what} at `{path}` points away from `{other}`: it goes in on the side that lies against `{other}` ({} side) and runs toward {}, so it holds nothing", crate::plan::dir_word(*z), crate::plan::dir_word(-*z)), *span)
                        .path(path.clone())
                        .fix(format!("cut the hole from the other side of `{}`, where the head goes: `on` the face that looks away from `{other}`, or `along {}`", pm.name, crate::plan::dir_word(*z))),
                );
            }
            // (One that goes into a wall that is not drawn reaches no part, whatever else is screwed to this one.)
            let outside = worst.is_empty() && all_frames.iter().any(|(i, f, _)| into_the_world(file, ev, *i, f, note));
            let meets = !outside && over.is_none() && ev.screwed.iter().any(|(a, b)| a != b && *a == pm.name) || !worst.is_empty();
            // (In a printed part it holds in less, and in a thin plate it goes right through.)
            let through = worst.last().is_some_and(|x| x.2 > 0.0);
            if meets && bite < if wood { 2.0 * d } else { 1.5 * d } && !(through && !wood) {
                ev.diags.push(
                    Diag::warning("W0730", match worst.first() {
                        Some(x) => format!("the {what} at `{path}` goes only {} mm into `{}`: too little to hold", trim(r1(bite)), ev.parts[x.0].name),
                        None => format!("the {what} at `{path}` is too short: it does not reach the part behind `{}`, so it holds nothing", pm.name),
                    }, *span)
                        .path(path.clone())
                        .fix(format!("it wants {} ({} mm): a longer one, `{}`, or a deeper countersink", if wood { "4 to 6 times its diameter in the wood" } else { "2 to 3 times its diameter of thread there" }, trim(if wood { 4.0 } else { 2.0 } * d), line(((l + if wood { 4.0 } else { 2.0 } * d - bite - 1.0) / 5.0).ceil() * 5.0))),
                );
            }
            if let Some((k, ..)) = bites.iter().flatten().find(|x| x.2 < 0.0) {
                ev.diags.push(
                    Diag::warning("W0730", format!("the {what} at `{path}` runs into a hole that crosses its way in `{}`: a screw in that hole is in its way", ev.parts[*k].name), *span)
                        .path(path.clone())
                        .fix("set one of the two rows further along, so that the screws pass each other with a few mm of wood between"),
                );
            }
            if let Some((k, _, out)) = bites.iter().filter_map(|b| b.last()).filter(|x| x.2 > 0.1).max_by(|a, b| a.2.total_cmp(&b.2)) {
                ev.diags.push(
                    Diag::warning("W0730", format!("the {what} at `{path}` is too long: its point comes {} mm out of the far side of `{}`", trim(r1(*out)), ev.parts[*k].name), *span)
                        .path(path.clone())
                        .fix({
                            let shorter = ((l - out - 2.0) / 5.0).floor() * 5.0;
                            if bite - (l - out - shorter) < 2.0 * d {
                                if ev.parts[*k].given && !ev.parts[*k].bought {
                                    format!("draw `{}` as thick as the real one is, {} mm or more for this screw: a shorter screw would have less than {} mm to hold in", ev.parts[*k].name, trim((bite + out + 2.0).ceil()), trim(2.0 * d))
                                } else {
                                    format!("thicker wood there: a shorter screw would have less than {} mm to hold in", trim(2.0 * d))
                                }
                            } else {
                                format!("`{}`, or thicker wood there", line(shorter))
                            }
                        }),
                );
            }
            model.notes.push(crate::Note::new("N0201", text));
            continue;
        }
        if let (Ok(it), None) = (&th.item, th.screw) {
            let found = seats(ev, it, &what, &all_frames, *span);
            model.notes.push(crate::Note::new("N0201", format!("hardware: {count}x {what} at `{path_list}`{found}")));
            continue;
        }
        // Nuts and washers on the bolts themselves.
        let asked = if th.screw.is_some() { crate::boltstack::asked(ev, clauses) } else { None };
        let on_bolt = asked.as_ref().zip(th.screw).and_then(|(a, s)| crate::boltstack::put(ev, a, words, s, &all_frames, *count, *span, &|size| line_with(words, *count, clauses, note, size, None)));
        let mut under_head = 0.0;
        if let Some(p) = &on_bolt {
            under_head = p.out;
            if let Some(l) = model.hardware.last_mut().filter(|_| p.out > 0.0) {
                l.placed.iter_mut().for_each(|x| x.1.origin = x.1.origin + x.1.z * p.out);
            }
            bom.extend(p.lines.iter().map(|l| BomLine { count: l.count, what: format!("{} ({})", l.words, l.note.as_deref().unwrap_or_default()), kind: BomKind::Bought }));
            put_on.extend(p.lines.iter().cloned());
        }
        let nutted = asked.as_ref().is_some_and(|a| a.nut());
        let mut captive: Option<(String, bool)> = None;
        let whats = if ["screw", "bolt", "screws", "bolts"].iter().any(|w| what.ends_with(w)) { format!("{}s", what.trim_end_matches('s')) } else { format!("{what} screws") };
        if let Some((d, len)) = th.screw.filter(|_| !nutted) {
            let named = clauses.iter().any(|c| c.kw.name == "nut");
            // No `nut:`: a nut trap on the screws' axis is their nut all the same.
            let found = if named { Vec::new() } else { crate::captive::traps_on_axis(ev, d, &all_frames, &|o, x, dir, near| reaches(ev, o, x * (0.5 * d + 0.8), dir, near)) };
            let relined = |size: &str, nut: Option<&str>| line_with(words, *count, clauses, note, size, nut);
            let r = if named {
                crate::captive::check(ev, model, &what, d, len, clauses, &all_frames, *span, &relined)
            } else if !found.is_empty() {
                crate::captive::check_traps(ev, model, &what, d, len, &found, &all_frames, *span, true, &relined)
            } else {
                None
            };
            if let Some(crate::captive::Found { matched: n, traps, short, nuts }) = r {
                // The nuts are bought too (unless a line of their own buys them).
                let own_line = |path: &str| nut_lines.iter().any(|(j, g)| path == format!("{}.{}", ev.parts[*j].name, crate::value::split_copy(g).0));
                let bought = if named { traps.split("`, `").all(|t| own_line(crate::value::split_copy(t).0)) } else { found.iter().all(|(i, f)| nut_lines.iter().any(|(j, g)| j == i && crate::value::split_copy(g).0 == f)) };
                if !bought {
                    bom.push(BomLine { count: n as u32, what: format!("M{} nut (captive in `{traps}`)", trim(d)), kind: BomKind::Bought });
                    let words = [format!("M{}", trim(d)), "nut".to_string()];
                    if let (Ok(it), Some(l)) = (catalog::find(&words, &own), model.hardware.last_mut()) {
                        l.nuts = Some((it.design(), nuts));
                    }
                }
                captive = Some((traps, short));
            }
        }
        let (pi, feat, frames) = all_frames.remove(0);
        let pm = &ev.parts[pi];
        let path = format!("{}.{feat}", pm.name);
        let (base, _) = crate::value::split_copy(&feat);
        let mut text = format!("hardware: {count}x {what} at `{path_list}`");
        // Screws: what is along the path of the first one. A plain round hole the screw fits
        // through (`hole(d: 4.4)` for an M4) is its path too; any other place is said to be
        // unchecked, so a bare note is not read as approval.
        let registered = pm.screws.iter().any(|s| s.0 == base);
        let bore = (!registered).then(|| bore_radius(pm, base, &frames[0])).flatten();
        let fits = |d: f64| bore.is_some_and(|r| 2.0 * r >= d - 0.05 && 2.0 * r <= d + 1.5);
        if let Some((d, _)) = th.screw
            && !registered
            && !fits(d)
        {
            let dd = trim(d);
            // Its own tapped hole (a printed one is cut 0.1 wider): right as it is, and what it holds down is not known here.
            let tapped = bore.is_some_and(|r| 2.0 * r < d && crate::catalog::thread(&format!("M{}", trim(d))).is_some_and(|t| [0.0, 0.1].iter().any(|more| (2.0 * r - t.tap - more).abs() < 0.02)));
            let why = match bore {
                Some(r) => format!("`{path}` is a plain d{} hole, {} an M{dd}", trim((2000.0 * r).round() / 1000.0), if 2.0 * r < d { "narrower than" } else { "much wider than" }),
                None => format!("`{path}` is not a round hole"),
            };
            // Narrower: a pilot the screw threads into, or a clearance hole cut too small.
            let cut = if bore.is_some_and(|r| 2.0 * r < d) { format!("`hole(M{dd} tap)` if the screw threads into it, `hole(M{dd} clearance)` if it passes through") } else { format!("`hole(M{dd} clearance)`") };
            if captive.is_some() {
                text += &format!(": its length checked against the nut (the note above); what is under its head is not ({why})");
            } else if inserts.iter().any(|x| x.part == pi && x.d == d && x.path.split('`').any(|p| crate::value::split_copy(p).0 == crate::value::split_copy(&path).0)) {
                text += ": it turns in the insert there (its length not checked: nothing it goes through is named)";
            } else if tapped {
                text += &format!(": length not checked (`{path}` is the hole it threads into; put `at` on the clearance hole it goes in through, if one is modelled)");
            } else {
                text += &format!(": length not checked ({why}; cut it {cut}, or put `at` on the clearance hole the screw goes in through)");
            }
        }
        if let Some((d, len)) = th.screw
            && (registered || fits(d))
        {
            let fr = frames[0];
            let dir = -fr.z;
            let countersunk = match &th.item {
                Ok(it) => it.word("sits") == Some("flush"),
                Err(_) => words.iter().any(|w| w.starts_with("countersunk") || w == "flat"),
            };
            let has_csk = pm.features.iter().any(|f| f.name == base && f.summary.contains("countersunk"))
                || pm.body.as_ref().is_some_and(|b| b.faces.iter().any(|f| f.tag.feature == base && f.tag.role.rsplit('.').next() == Some("countersink")))
                || coned(pm, &fr, d, th.item.as_ref().ok().and_then(|it| it.value("head_d")).unwrap_or(2.0 * d)).is_some_and(|x| x > -0.1 * d);
            if countersunk && !has_csk {
                ev.diags.push(
                    Diag::warning("W0583", format!("the {whats} are countersunk, but `{path}` is not a countersunk hole: the screw head will sit above the face"), *span)
                        .path(path.clone())
                        .fix("make the hole countersunk (`cut hole(M3 countersunk) …`), or use a socket-head or pan-head screw; where the countersink is in something bought and not modelled (a hinge's leaf), `accept W0583` with that reason"),
                );
            }
            // Under the head: a counterbore's floor, or the face itself.
            let seat = head_seat(pm, &feat, &fr, d);
            let start = fr.origin - dir * 0.01;
            let tip = seat + len - under_head + 0.01;
            let names: Vec<String> = ev.parts.iter().map(|p| p.name.clone()).collect();
            // Thread: material just inside the screw's outside; the hole's floor: on its axis.
            let mut bites: Vec<(String, f64)> = Vec::new();
            let mut floor: Option<(f64, String)> = None;
            let mut last_end: f64 = 0.0;
            for (k, q) in ev.parts.iter().enumerate() {
                let Some(b) = &q.body else { continue };
                let side = side_of(&fr, d);
                let mut n = 0.0;
                for (a, z) in spans(b, start + side, dir) {
                    let (a, z) = (a.max(0.0), z.min(tip));
                    if z > a {
                        n += z - a;
                        last_end = last_end.max(z);
                    }
                }
                // Reference parts (like std.nema17()) often model threaded holes at the nominal
                // screw diameter `d`, so `0.45 * d` stays inside the air bore. Check just outside
                // `d` (`0.5 * d + 0.03`, matching `screws:`) when all 4 sides meet material.
                if n <= 1e-6 && q.given && k != pi {
                    let mut all_hit = true;
                    let mut min_bite = f64::INFINITY;
                    let mut max_end = 0.0f64;
                    for s_i in 0..4 {
                        let a_rad = std::f64::consts::FRAC_PI_2 * s_i as f64 + 0.3;
                        let off = (fr.x * a_rad.dcos() + fr.y * a_rad.dsin()) * (0.5 * d + 0.03);
                        let mut sn = 0.0;
                        for (a, z) in spans(b, start + off, dir) {
                            let (a, z) = (a.max(0.0), z.min(tip));
                            if z > a {
                                sn += z - a;
                                max_end = max_end.max(z);
                            }
                        }
                        if sn <= 1e-6 {
                            all_hit = false;
                            break;
                        }
                        min_bite = min_bite.min(sn);
                    }
                    if all_hit && min_bite.is_finite() {
                        n = min_bite;
                        last_end = last_end.max(max_end);
                    }
                }
                // Its own part again further on, tapped there (the far jaw of a clamp): material
                // beside the axis with the hole still open on it.
                let axis = if k == pi { spans(b, start, dir).first().map_or(f64::INFINITY, |s| s.0) } else { 0.0 };
                let again = if k == pi && registered { spans(b, start + side, dir).first().map(|s| s.0).filter(|s| *s > seat + 0.5 && *s < tip) } else { None };
                let jaw = again.is_some_and(|s| axis > s + 0.5);
                if n > 1e-6 && (k != pi || jaw) {
                    bites.push((names[k].clone(), n));
                }
                if (k != pi || again.is_some())
                    && let Some(&(a, _)) = spans(b, start, dir).first()
                    && a < tip + 20.0
                    && floor.as_ref().is_none_or(|(f, _)| a < *f)
                {
                    floor = Some((a, names[k].clone()));
                }
            }
            // An insert on its axis takes the thread: how much of the screw reaches past its mouth.
            // (The first it comes to: the same post may hold another at its far end.)
            let insert = inserts.iter().filter(|x| x.part != pi).filter_map(|x| x.on_axis(d, start, dir).map(|a| (x, a))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(x, a)| (x, tip - a));
            let held = bites.iter().map(|(n, l)| format!("{} mm into `{n}`", trim(r1(*l)))).collect::<Vec<_>>().join(", ");
            text += &format!(
                ": {} mm long, driven toward {}, from {}; {}",
                trim(len),
                crate::plan::dir_word(dir),
                if countersunk && has_csk {
                    "the face (head sunk in)".to_string()
                } else if countersunk {
                    "the face (no countersink; head sits above)".to_string()
                } else if seat > 0.0 {
                    format!("its seat, {} mm down", trim(r1(seat)))
                } else {
                    "under the head".to_string()
                },
                match (&captive, held.is_empty()) {
                    (Some((t, true)), true) => format!("too short to pass through the captive nuts in `{t}` (W0685)"),
                    (Some((t, true)), false) => format!("thread {held}, then too short to pass through the captive nuts in `{t}` (W0685)"),
                    (Some((t, false)), true) => format!("held by the captive nuts in `{t}`"),
                    (Some((t, false)), false) => format!("thread {held}, then the captive nuts in `{t}`"),
                    (None, _) if on_bolt.as_ref().is_some_and(|p| nutted && !p.said.is_empty()) => on_bolt.as_ref().map_or(String::new(), |p| p.said.clone()),
                    (None, true) if insert.is_some() => "held by an insert".to_string(),
                    (None, true) => "bites into nothing in the design".to_string(),
                    (None, false) => format!("thread {held}"),
                }
            );
            if let Some((f, n)) = &floor
                && *f < tip - 0.01
            {
                ev.diags.push(
                    Diag::warning("W0581", format!("the {whats} are {} mm too long: the hole in `{n}` ends {} mm below the head", trim(r1(tip - f)), trim(r1(f - seat))), *span)
                        .path(path.clone())
                        .fix(if f - seat < 4.0 {
                            // No screw is that short: the hole more likely runs the other way.
                            format!("the head is at ({}, {}, {}), where the hole starts, and the screw points {}: if that is the wrong side, start the hole at its other end; else make the hole in `{n}` deeper", trim(r1(fr.origin.x)), trim(r1(fr.origin.y)), trim(r1(fr.origin.z)), crate::checks::heading(dir))
                        } else {
                            // (No hole to deepen: solid from where the screw comes to it.)
                            let solid = ev.parts.iter().find(|q| q.name == *n).and_then(|q| q.body.as_ref()).is_some_and(|b| spans(b, start + side_of(&fr, d), dir).first().is_some_and(|s| (s.0 - f).abs() < 0.05));
                            if solid && *n != pm.name {
                                format!("`{n}` is solid there: if the screw goes on through it, cut its hole in `{n}` too; if it ends there, use a {} mm screw", (f - seat).floor().max(1.0))
                            } else {
                                format!("use a {} mm screw, or make the hole in `{n}` deeper", (f - seat).floor().max(1.0))
                            }
                        }),
                );
            }
            // Some of the holes go on in what is behind them and others end on its solid face (a
            // motor with two threads behind four holes).
            let every = std::iter::once((pi, &feat, &frames)).chain(all_frames.iter().map(|(i, f, fr)| (*i, f, fr)));
            let ends: Vec<(Vec3, Option<String>)> = every.flat_map(|(i, f, fr)| fr.iter().map(move |g| (i, f, *g))).map(|(i, f, g)| {
                let (o, way, reach) = (g.origin + g.z * 0.01, -g.z, head_seat(&ev.parts[i], f, &g, d) + len - under_head);
                let hit = ev.parts.iter().enumerate().filter(|(k, _)| *k != i).filter_map(|(_, q)| {
                    let b = q.body.as_ref()?;
                    let (on, beside) = (spans(b, o, way).first()?.0, spans(b, o + side_of(&g, d), way).first()?.0);
                    ((on - beside).abs() < 0.05).then(|| (on, q.name.clone()))
                });
                (g.origin, hit.min_by(|a, b| a.0.total_cmp(&b.0)).filter(|h| h.0 < reach - 0.3).map(|h| h.1))
            }).collect();
            let blind: Vec<&(Vec3, Option<String>)> = ends.iter().filter(|e| e.1.is_some()).collect();
            if captive.is_none() && !nutted && !blind.is_empty() && blind.len() < ends.len() {
                let mut into: Vec<&str> = blind.iter().filter_map(|b| b.1.as_deref()).collect();
                into.sort_unstable();
                into.dedup();
                ev.diags.push(
                    Diag::warning("W0581", format!("{} of the {} holes for the {whats} at `{path_list}` meet no hole in `{}`: it is solid there, first at {}", blind.len(), ends.len(), into.join("`, `"), crate::checks::pt(blind[0].0)), *span)
                        .path(path.clone())
                        .fix(format!("cut holes only where `{}` has them (its own points: `at {}.<its holes>`, with its size and places in `ploceus hardware`), turn it so that they line up, or cut the missing ones in it", into[0], into[0])),
                );
            }
            // Into metal (a nut, an insert) a screw holds with its standard nut's height of
            // thread, about 0.8 of its diameter; the rule of twice the diameter is for plastic.
            let metal = |n: &str| {
                ev.parts.iter().find(|p| p.name == n).filter(|p| p.material.is_some()).and_then(crate::material::of).is_some_and(|o| o.row.class.is_metal())
            };
            // (A bought part's own holes are tapped by its maker, as deep as they are.)
            let bought = |n: &str| ev.parts.iter().any(|p| p.name == n && p.given && p.material.is_none());
            let in_metal = bites.iter().any(|(n, l)| (metal(n) || bought(n)) && *l >= 0.6 * d);
            if let Some((x, l)) = &insert {
                text += &format!(", {} mm of it past the mouth of the insert in `{}`", trim(r1(l.max(0.0))), x.path);
                if *l < 0.8 * d - 1e-6 {
                    ev.diags.push(
                        Diag::warning("W0582", format!("the {whats} reach only {} mm into the inserts in `{}`: a thread in brass wants about {} mm", trim(r1(l.max(0.0))), x.path, trim(r1(0.8 * d))), *span)
                            .path(path.clone())
                            .fix(format!("use a screw {} mm longer or more", (0.8 * d - l).ceil().max(1.0))),
                    );
                }
            }
            // A captive nut holds it: what it passes through on the way need not hold a thread.
            if !in_metal
                && captive.is_none()
                && !nutted
                && insert.is_none()
                && let Some((n, l)) = bites.iter().filter(|(n, _)| !metal(n)).max_by(|a, b| a.1.total_cmp(&b.1))
                && *l < 2.0 * d - 1e-6
            {
                ev.diags.push(
                    Diag::warning("W0582", format!("the {whats} bite only {} mm into `{n}`: in plastic a screw wants about twice its diameter ({} mm) of thread", trim(r1(*l)), trim(2.0 * d)), *span)
                        .path(path.clone())
                        .fix("use a longer screw, a deeper boss under the hole, a heat-set insert, or take it through and put a nut on the far side (a nut trap holds it: `cut hex(M3 nut) on …`)"),
                );
            }
            // A few turns in a tapped metal hole strip before the screw takes its load.
            if !in_metal
                && captive.is_none()
                && !nutted
                && insert.is_none()
                && bites.iter().all(|(n, _)| metal(n))
                && let Some((n, l)) = bites.iter().max_by(|a, b| a.1.total_cmp(&b.1))
                && *l < 0.5 * d - 1e-6
            {
                ev.diags.push(
                    Diag::warning("W0582", format!("the {whats} have only {} mm of thread in `{n}`: in metal a screw wants about its diameter ({} mm), or the thread strips before the screw is tight", trim(r1(*l)), trim(d)), *span)
                        .path(path.clone())
                        .fix(format!("use a screw {} mm longer, or thicker metal there; through thin sheet, a nut on the far side (`nut: lock`) or a rivet nut", (d - l - 1e-6).ceil())),
                );
            }
            // Nothing it threads into: the stack it clamps is all there is to it.
            let stacked = if bites.is_empty() && captive.is_none() && !nutted { stack(ev, start, fr.x * (0.5 * d + 0.8), dir) } else { None };
            match stacked {
                Some((end, names)) if floor.is_none() && end > tip + 0.5 => {
                    let dd = trim(d);
                    let nut = crate::catalog::nut_for(d).map_or(0.8 * d, |x| x.1);
                    let need = [4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 70.0, 80.0].into_iter().find(|l| *l >= end - seat + nut + 0.25 * d).unwrap_or((end - seat + nut + d).ceil());
                    let parts = names.join("`, `");
                    text += &format!(", and ends {} mm inside the {} mm stack it passes through (`{parts}`)", trim(r1(end - tip)), trim(r1(end - seat)));
                    ev.diags.push(
                        Diag::warning("W0730", format!("the {what} at `{path}` ends {} mm inside the {} mm of `{parts}` along its axis, with no thread, nut or part to bite into: it holds nothing", trim(r1(end - tip)), trim(r1(end - seat))), *span)
                            .path(path.clone())
                            .fix(format!(
                                "take it through and put a nut on the far side: replace the line with `{}` (a trap holds the nut: `cut hex(M{dd} nut)` on the far face, named in `nut:`); or end it in material it threads into",
                                line_with(words, *count, clauses, note, &format!("M{dd}x{}", trim(need)), Some("lock"))
                            )),
                    );
                }
                Some((end, names)) if floor.is_none() && tip > end + 0.5 => {
                    text += &format!(", its tip {} mm out past the far side of the {} mm stack it passes through: `nut: lock` on this line puts a nut there", trim(r1(tip - end)), trim(r1(end - seat)));
                    // Through two parts or more, it is there to hold them: with no nut it does not.
                    // (Through one, what it goes into may be outside the design: a wall, a desk.)
                    let elsewhere = nuts_at.iter().any(|(p, size)| (size - d).abs() < 0.01 && names.iter().any(|n| n == p));
                    if names.len() > 1 && insert.is_none() && on_bolt.is_none() && !elsewhere && !ev.diags.iter().any(|x| x.code == "E0580" && clauses.iter().any(|c| c.value.as_ref().is_some_and(|v| v.span == x.span))) {
                        ev.diags.push(
                            Diag::warning("W0730", format!("the {what} at `{path}` goes right through `{}` and out the far side with no nut there: the design has nothing for it to hold with, so no check counts it", names.join("`, `")), *span)
                                .path(path.clone())
                                .fix(format!("give it its nut on this line: `{}` (`nut: hex` or `nut: lock` is a loose one on the far side, `washer: both` adds washers; a nut on a `hardware` line of its own without `at` is only counted, not put anywhere)", line_with(words, *count, clauses, note, &format!("M{}x{}", trim(d), trim(len)), Some("lock")))),
                        );
                    }
                }
                _ => {
                    if bites.is_empty() && !nutted && floor.is_none() && last_end > 0.0 && last_end < tip - 0.5 {
                        text += &format!(", its tip {} mm out past the last material", trim(r1(tip - last_end)));
                    }
                }
            }
        }
        model.notes.push(crate::Note::new("N0201", text));
    }
    close(model, open);
    model.hardware.extend(put_on);
    // Parts that are `bought` are bought too, unless a line buys them: one that puts the same thing
    // where the part is drawn, or says only how many.
    let mut told: Vec<(String, Vec<Vec3>, u32)> = Vec::new();
    for l in model.hardware[mark..].iter().filter(|l| l.part.is_none() && l.drawn.is_empty()) {
        let t = l.title.as_ref().unwrap_or(&l.words);
        let at: Vec<Vec3> = l.placed.iter().map(|(_, f)| f.origin).collect();
        let more = l.count.saturating_sub(at.len() as u32);
        told.push((t.clone(), at, more));
    }
    let linked: Vec<String> = model.hardware[mark..].iter().flat_map(|l| l.drawn.iter().cloned()).collect();
    let like = crate::guide::alike(&ev.parts);
    let sets = in_pieces(ev, file);
    // Those not from the catalogue, by the first part like each.
    let mut own_things: Vec<(usize, Line)> = Vec::new();
    for item in &file.items {
        let Item::Part(p) = item else { continue };
        let Some(i) = ev.part_index.get(&p.name.name).copied().filter(|&i| ev.parts.get(i).is_some_and(|p| p.bought)) else { continue };
        let said = |w: &str| p.modifiers.iter().find(|(k, _)| k.name == w).and_then(|(_, v)| v.as_ref()).map(|v| v.name.clone());
        let (mut product, page) = (said("bought"), said("page"));
        let specs = said_specs(ev, &p.specs);
        // (Its page and specs are those of the line that buys it.)
        if linked.contains(&p.name.name) {
            if let Some(l) = model.hardware[mark..].iter_mut().find(|l| l.drawn.contains(&p.name.name)) {
                add_told(l, page, specs);
            }
            continue;
        }
        // (`bought "Extrusion 2040, {rail} mm long"`: its size, as in any text.)
        if let Some(t) = product.as_mut().filter(|t| t.contains('{')) {
            match ev.words(t, p.name.span) {
                Ok(w) => *t = w,
                Err(e) => ev.diags.push(Diag::error("E0316", e, p.name.span)),
            }
        }
        let it = crate::stdparts::bought(ev, p, &own);
        let title = it.as_ref().map(Bought::label);
        let named = product.is_some();
        let words = product.or_else(|| title.clone()).unwrap_or_else(|| crate::guide::stem(&p.name.name));
        let room = ev.parts[i].body.as_ref().and_then(|b| b.bounds());
        let here = |q: &Vec3| room.is_none_or(|(lo, hi)| (0..3).all(|k| q[k] >= lo[k] - 2.0 && q[k] <= hi[k] + 2.0));
        // (Drawn by hand where a line puts it: `part nuts_front bought` at the nuts of `M3 hex_nut`.)
        let stands_in = |l: &Line| {
            let nuts = l.nuts.iter().flat_map(|n| n.1.iter());
            crate::guide::named_for(&p.name.name, &l.kind) && l.placed.iter().any(|(_, f)| here(&f.origin)) || crate::guide::named_for(&p.name.name, "nut") && { nuts }.any(|(_, f)| here(&f.origin))
        };
        if it.is_none() && model.hardware[mark..].iter().any(stands_in) {
            continue;
        }
        let mut same = told.iter_mut().filter(|t| Some(&t.0) == title.as_ref() || t.0.eq_ignore_ascii_case(&words));
        if same.any(|(_, at, more)| {
            if let Some(k) = at.iter().position(here) {
                at.swap_remove(k);
                return true;
            }
            let had = *more > 0;
            *more = more.saturating_sub(1);
            had
        }) {
            continue;
        }
        if let Some(it) = it {
            let th = Thing { item: Ok(it), screw: None, nut: None, insert: None };
            let mut l = line(&th, p.name.span, 1, &words, &None);
            (l.source, l.specs) = (page.or(l.source), specs);
            l.part = Some(p.name.name.clone());
            // (Named by the design: that is what to order, not the catalogue's part it is drawn as.)
            if named {
                l.title = Some(words.clone());
                l.named = true;
            }
            bought_line(&mut bom, l.title.as_deref().unwrap_or(&words));
            model.hardware.push(l);
            continue;
        }
        // (One thing drawn in pieces is bought once, with its first piece.)
        let set = sets.iter().find(|s| s.contains(&p.name.name));
        if let Some(s) = set {
            // (Its page and its specs are on any of them.)
            if s[0] != p.name.name {
                if let Some(l) = model.hardware[mark..].iter_mut().find(|l| l.drawn == *s) {
                    add_told(l, page, specs);
                }
            } else {
                let none = Thing { item: Err(Miss::Kind(Vec::new())), screw: None, nut: None, insert: None };
                let mut l = line(&none, p.name.span, 1, &words, &None);
                (l.source, l.specs, l.drawn) = (page, specs, s.clone());
                let all = s.iter().filter_map(|n| ev.parts.bounds(*ev.part_index.get(n)?));
                l.dims = own_size(all.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))));
                bought_line(&mut bom, &words);
                model.hardware.push(l);
            }
            continue;
        }
        // (Two of one product are that also where they are drawn differently: a left and a right wheel.)
        if let Some((_, l)) = own_things.iter_mut().find(|(j, l)| (named || *j == like[i]) && l.words == words) {
            l.count += pieces(ev, i, &words);
            l.drawn.push(p.name.name.clone());
            add_told(l, page, specs);
            continue;
        }
        let none = Thing { item: Err(Miss::Kind(Vec::new())), screw: None, nut: None, insert: None };
        let mut l = line(&none, p.name.span, pieces(ev, i, &words), &words, &None);
        (l.source, l.specs, l.drawn, l.each) = (page, specs, vec![p.name.name.clone()], true);
        // (Its own size, longest first: an axle is bought by its length.)
        l.dims = own_size(room);
        own_things.push((like[i], l));
    }
    // (Two sizes of one name are told apart by the parts' own names.)
    let names: Vec<String> = own_things.iter().map(|t| t.1.words.clone()).collect();
    for (_, mut l) in own_things {
        if names.iter().filter(|n| **n == l.words).count() > 1 {
            l.words = l.drawn[0].clone();
        }
        bom.push(BomLine { count: l.count, what: l.words.clone(), kind: BomKind::Bought });
        model.hardware.push(l);
    }
    bom
}

/// How many of it one bought part is: four equal discs drawn in one part are four pads to buy,
/// unless its words say that they come together ("a pack of 4", "pair of hinges").
fn pieces(ev: &Ev, i: usize, words: &str) -> u32 {
    let Some(b) = &ev.parts[i].body else { return 1 };
    let together = ["pack", "set", "pair", "kit", "strip", "sheet", "bag", "box", "assembly", "chain"];
    if b.shells.len() < 2 || words.split(|c: char| !c.is_alphabetic()).any(|w| together.contains(&w.to_lowercase().trim_end_matches('s'))) {
        return 1;
    }
    let v = ploceus_kernel::shell_volumes(b);
    if v.iter().all(|x| *x > 0.0 && (x - v[0]).abs() < 1e-6 * v[0]) { v.len() as u32 } else { 1 }
}

/// How long, wide and high what is drawn is, longest first.
fn own_size(room: Option<(Vec3, Vec3)>) -> Vec<(String, f64)> {
    let Some((lo, hi)) = room else { return Vec::new() };
    let mut d = [hi.x - lo.x, hi.y - lo.y, hi.z - lo.z];
    d.sort_by(|a, b| b.total_cmp(a));
    ["length", "width", "height"].iter().zip(d).map(|(k, v)| (k.to_string(), r1(v))).collect()
}

/// What a line or a part says of what is bought, with the sizes in it worked out
/// (`travel: "{travel} mm"`), as in any text.
fn said_specs(ev: &mut Ev, specs: &[ploceus_lang::ast::Spec]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for s in specs {
        let value = if s.value.contains('{') { ev.words(&s.value, s.span) } else { Ok(s.value.clone()) };
        match value {
            Ok(v) => out.push((s.name.clone(), v)),
            Err(e) => ev.diags.push(Diag::error("E0316", e, s.span)),
        }
    }
    out
}

/// What another part of the same product says of it that is not known yet.
fn add_told(l: &mut Line, page: Option<String>, specs: Vec<(String, String)>) {
    l.source = l.source.take().or(page);
    for s in specs {
        if !l.specs.iter().any(|t| t.0.eq_ignore_ascii_case(&s.0)) {
            l.specs.push(s);
        }
    }
}

/// One more of `what` to buy.
fn bought_line(bom: &mut Vec<BomLine>, what: &str) {
    match bom.iter_mut().find(|b| b.kind == BomKind::Bought && b.what == what) {
        Some(b) => b.count += 1,
        None => bom.push(BomLine { count: 1, what: what.to_string(), kind: BomKind::Bought }),
    }
}

/// The things bought that are drawn in pieces: `bought` parts of one product name, no two alike,
/// that touch (a shock's body, rod and spring). The same name on parts that stand apart, or are
/// alike, is as many of it.
pub(crate) fn in_pieces(ev: &Ev, file: &File) -> Vec<Vec<String>> {
    let mut of: Vec<(&str, usize)> = Vec::new();
    for item in &file.items {
        let Item::Part(p) = item else { continue };
        let Some((_, Some(name))) = p.modifiers.iter().find(|(k, _)| k.name == "bought") else { continue };
        let at = ev.part_index.get(&p.name.name).copied();
        of.extend(at.filter(|&i| ev.parts.get(i).is_some_and(|p| p.bought && p.body.is_some())).map(|i| (name.name.as_str(), i)));
    }
    if of.len() < 2 {
        return Vec::new();
    }
    let like = crate::guide::alike(&ev.parts);
    let room: Vec<Option<(Vec3, Vec3)>> = of.iter().map(|&(_, i)| ev.parts.bounds(i)).collect();
    let near = |a: usize, b: usize| room[a].zip(room[b]).is_some_and(|(a, b)| crate::box_gap(&a, &b) < 0.5);
    let mut left: Vec<usize> = (0..of.len()).collect();
    let mut out = Vec::new();
    while !left.is_empty() {
        let mut set = vec![left.remove(0)];
        let mut k = 0;
        while k < set.len() {
            let (more, rest) = left.iter().partition(|&&j| of[j].0 == of[set[k]].0 && near(set[k], j));
            left = rest;
            set.extend::<Vec<usize>>(more);
            k += 1;
        }
        set.sort_unstable();
        let mut kinds: Vec<usize> = set.iter().map(|&j| like[of[j].1]).collect();
        kinds.sort_unstable();
        kinds.dedup();
        if set.len() > 1 && kinds.len() == set.len() {
            out.push(set.iter().map(|&j| ev.parts[of[j].1].name.clone()).collect());
        }
    }
    out
}

/// The parts that are one thing bought, where there are several: they hold each other, and how
/// they fit and move inside it is its maker's business.
pub(crate) fn one_thing(ev: &Ev, file: &File) -> Vec<Vec<String>> {
    let name = |e: &Expr| if let ExprKind::Name(n) = &e.kind { Some(n.clone()) } else { None };
    file.items
        .iter()
        .filter_map(|i| if let Item::Hardware { clauses, .. } = i { Some(clauses) } else { None })
        .flat_map(|c| c.iter().filter(|c| c.kw.name == "as"))
        .filter_map(|c| if let ExprKind::List(l) = &c.value.as_ref()?.kind { Some(l.iter().filter_map(name).collect::<Vec<_>>()) } else { None })
        .filter(|l| l.len() > 1)
        .chain(in_pieces(ev, file))
        .collect()
}

/// The parts a line says are the thing it buys: `as shock`, `as [body, shaft]`.
fn stands_for(ev: &mut Ev, clauses: &[ploceus_lang::ast::Clause]) -> Vec<String> {
    let mut out = Vec::new();
    for c in clauses.iter().filter(|c| c.kw.name == "as") {
        let mut wrong: Vec<(String, bool, ploceus_lang::Span)> = Vec::new();
        let named = match &c.value {
            Some(Expr { kind: ExprKind::List(l), .. }) => l.iter().collect(),
            Some(e) => vec![e],
            None => {
                ev.diags.push(Diag::error("E0586", "`as` names the `bought` parts that are the thing, like `as shock`; got nothing", c.kw.span));
                continue;
            }
        };
        for e in named {
            let i = match ev.eval(e, None, false) {
                Ok(Value::Part(i)) => i,
                Ok(v) => {
                    ev.diags.push(Diag::error("E0586", format!("`as` names the `bought` parts that are the thing, like `as shock`; got {}", v.describe()), e.span));
                    continue;
                }
                Err(Fail::D(d)) => {
                    ev.diags.push(d);
                    continue;
                }
                Err(_) => continue,
            };
            let p = &ev.parts[i];
            if !p.bought {
                wrong.push((p.name.clone(), p.given, e.span));
            } else if !out.contains(&p.name) {
                out.push(p.name.clone());
            }
        }
        // (Said once for all of a kind: four wheels are one line to change.)
        for given in [true, false] {
            let of: Vec<_> = wrong.iter().filter(|w| w.1 == given).collect();
            let Some((first, _, span)) = of.first() else { continue };
            let list = of.iter().map(|w| format!("`{}`", w.0)).collect::<Vec<_>>().join(", ");
            let is = match (given, of.len()) {
                (true, 1) => "which is only a `reference`: not part of the design",
                (true, _) => "which are each only a `reference`: not part of the design",
                (false, 1) => "which is made here",
                (false, _) => "which are made here",
            };
            let more = if of.len() > 1 { ", and the others the same" } else { "" };
            ev.diags.push(
                Diag::error("E0586", format!("`as` names the `bought` parts that are the thing, like `as shock`; got {list}, {is}"), *span)
                    .fix(format!("write `part {first} bought … {{`{more}: then it is not made, printed or checked for how it is made; it still moves, fits and weighs")),
            );
        }
    }
    out
}

/// Give the last line what was said about it since `notes` notes ago.
fn close(model: &mut Model, notes: Option<usize>) {
    let (Some(k), Some(l)) = (notes, model.hardware.last_mut()) else { return };
    let head = format!("hardware: {}x {}", l.count, l.words);
    let said: Vec<String> = model.notes[k..]
        .iter()
        .filter_map(|n| n.text.strip_prefix(&head))
        .map(|r| {
            let r = r.trim_start();
            // The place is the line's own `at`: what was found comes after it.
            let r = if r.starts_with("at `") { r.split_once(": ").map_or("", |x| x.1) } else { r };
            r.trim().to_string()
        })
        .filter(|r| !r.is_empty())
        .collect();
    l.found = (!said.is_empty()).then(|| said.join("; "));
}

pub(crate) fn line(th: &Thing, span: Span, count: u32, what: &str, note: &Option<String>) -> Line {
    let it = th.item.as_ref().ok();
    Line {
        span,
        count,
        words: what.to_string(),
        note: note.clone(),
        part: None,
        drawn: Vec::new(),
        each: false,
        title: it.map(Bought::label),
        named: false,
        assumed: it.is_some_and(|i| i.assumed),
        kind: it.map(|i| i.entry.kind.clone()).unwrap_or_default(),
        dims: it.map(Bought::dims).unwrap_or_default(),
        source: it.and_then(|i| i.source().map(str::to_string)),
        specs: Vec::new(),
        design: it.map(Bought::design),
        look: it.map(|i| i.entry.look()).unwrap_or_default(),
        at: Vec::new(),
        placed: Vec::new(),
        nuts: None,
        found: None,
    }
}

/// How deep a counterbore's floor is under the face a screw goes in at (0: no counterbore).
fn counterbore(pm: &crate::PartModel, feat: &str, fr: &Frame) -> f64 {
    let base = crate::value::split_copy(feat).0;
    let depth = |b: &Body| {
        b.faces.iter().enumerate().find(|(_, f)| f.tag.feature == base && f.tag.role == "seat").map(|(i, _)| {
            let (_, c) = ploceus_kernel::face_area_centroid(b, ploceus_kernel::FaceId(i as u32));
            (fr.origin - c).dot(fr.z).max(0.0)
        })
    };
    pm.body.as_ref().and_then(depth).unwrap_or(0.0)
}

/// How far under the face a screw goes in at its head comes to rest: on a counterbore's floor,
/// or in a pocket cut round the hole for it (a hex pocket that keeps a bolt from turning).
pub(crate) fn head_seat(pm: &crate::PartModel, feat: &str, fr: &Frame, d: f64) -> f64 {
    let bored = counterbore(pm, feat, fr);
    let Some(b) = pm.body.as_ref().filter(|_| bored == 0.0) else { return bored };
    // (A countersunk head's length counts from the face.)
    let base = crate::value::split_copy(feat).0;
    if b.faces.iter().any(|f| f.tag.feature == base && f.tag.role.contains("countersink")) || coned(pm, fr, d, 2.0 * d).is_some() {
        return 0.0;
    }
    // Where material starts under the head, round the hole: half of it is enough to rest on.
    let mut at: Vec<f64> = (0..8)
        .map(|k| {
            let a = std::f64::consts::FRAC_PI_4 * k as f64 + 0.3;
            let o = fr.origin + fr.z * 0.01 + (fr.x * a.dcos() + fr.y * a.dsin()) * (0.5 * d + 0.6);
            spans(b, o, -fr.z).first().map_or(f64::INFINITY, |s| s.0 - 0.01)
        })
        .collect();
    at.sort_by(|a, b| a.total_cmp(b));
    if at[4] > 0.2 && at[4] < 15.0 && at[4] - at[2] < 0.05 { at[4] } else { 0.0 }
}

/// How far down the hole at `fr` a thing `r` in radius goes before it meets the hole's floor or
/// a shoulder (none: right through, or no hole there).
fn floor_under(pm: &crate::PartModel, fr: &Frame, r: f64) -> Option<f64> {
    let b = pm.body.as_ref()?;
    let hit = |a: f64| {
        let o = fr.origin - fr.z * 0.01 + (fr.x * a.dcos() + fr.y * a.dsin()) * r;
        ray_hits(b, o, -fr.z).into_iter().map(|(t, _)| t).filter(|t| *t > 1e-6).fold(f64::INFINITY, f64::min) + 0.01
    };
    // Off the four main directions, where a slot or a flat might be.
    let t = (0..4).map(|k| hit(std::f64::consts::FRAC_PI_2 * k as f64 + 0.3)).fold(f64::INFINITY, f64::min);
    t.is_finite().then_some(t)
}

/// A screw whose `hardware` line says what it holds in (its thread, its nut) is not also told
/// where it first meets material, in any of the holes it goes through: only what is in the
/// driver's way is left of that.
pub(crate) fn said_once(ev: &Ev, model: &mut Model) {
    let sure = |l: &Line| l.found.as_ref().is_some_and(|f| f.contains("held by") || f.contains("thread "));
    let axes: Vec<Frame> = model.hardware.iter().filter(|l| sure(l)).flat_map(|l| l.placed.iter().map(|p| p.1)).collect();
    let told: Vec<String> = ev
        .parts
        .iter()
        .flat_map(|p| p.screws.iter().map(move |s| (p, s)))
        .filter(|(_, s)| !s.3.is_empty() && s.3.iter().all(|f| axes.iter().any(|a| a.z.dot(f.z).abs() > 0.999 && (a.origin - f.origin).cross(f.z).length() < 0.3)))
        .map(|(p, s)| format!("`{}.{}`", p.name, s.0))
        .collect();
    model.notes.retain_mut(|n| {
        let Some(t) = n.text.strip_prefix("screws: ").filter(|_| n.code == "N0200") else { return true };
        let Some((head, _)) = t.split_once(" through ").filter(|(_, r)| told.iter().any(|k| r.starts_with(k.as_str()))) else { return true };
        let hole = &t[head.len()..];
        let hole = &hole[..hole[10..].find('`').map_or(hole.len(), |k| k + 11)];
        let Some(at) = ["; DRIVER BLOCKED", "` sits over "].iter().filter_map(|w| t.find(w)).min() else { return false };
        let from = t[..at + 1].rfind("; ").unwrap_or(at);
        n.text = format!("screws: {head}{hole}: {}", &t[from + 2..]);
        true
    });
}

/// The bought things as solids where they go, each with the part it is in, to draw them: those
/// the catalogue can build.
pub fn drawn(model: &Model) -> Vec<(String, Body)> {
    let sets = model.hardware.iter().flat_map(|l| l.design.as_ref().map(|d| (d, &l.placed)).into_iter().chain(l.nuts.as_ref().map(|n| (&n.0, &n.1)))).filter(|s| !s.1.is_empty());
    sets.flat_map(|(design, places)| {
        let own = crate::evaluate(design);
        let bodies: Vec<Body> = own.parts.into_iter().filter_map(|p| p.body).collect();
        places.iter().flat_map(|(part, f)| bodies.iter().map(|b| (part.clone(), b.placed(f))).collect::<Vec<_>>()).collect::<Vec<_>>()
    })
    .collect()
}

/// Whether a check of the design asks how something balances or what it takes to move it.
pub(crate) fn nuts(ev: &Ev, model: &Model) -> Vec<(usize, Frame, f64)> {
    let size = |l: &Line| l.dims.iter().find(|d| d.0 == "diameter").map(|d| d.1);
    let own = model.hardware.iter().filter(|l| l.kind.ends_with("nut") && !matches!(l.kind.as_str(), "lead_nut" | "t_nut")).flat_map(|l| l.placed.iter().map(move |p| (p, size(l))));
    let with = model.hardware.iter().filter_map(|l| Some((l.nuts.as_ref()?, size(l)))).flat_map(|(n, d)| n.1.iter().map(move |p| (p, d)));
    own.chain(with).filter_map(|((part, f), d)| Some((ev.parts.iter().position(|p| p.name == *part)?, *f, d?))).collect()
}

pub(crate) fn weight_asked(file: &File) -> bool {
    const BY_WEIGHT: [&str; 7] = ["tip_angle(", "stays_upright(", "stays_put(", "survives_drop(", "drive_torque(", "holds_at(", "drive_time("];
    file.items.iter().any(|i| matches!(i, Item::Check { expr, .. } | Item::Require { expr, .. } if { let t = crate::expr::check_text(expr); BY_WEIGHT.iter().any(|w| t.contains(w)) }))
}

/// About what a bought thing of a kind weighs for its size as drawn, g/cm³: motors, bearings and
/// batteries by their makers' weights over their outside sizes.
pub fn density(kind: &str) -> f64 {
    match kind {
        "screw" | "shoulder_screw" | "set_screw" | "wood_screw" | "nut" | "square_nut" | "t_nut" | "washer" | "pin" | "rivet" | "rod" | "rail" | "spring" | "collar" | "shaft" => 7.85,
        "insert" | "lead_nut" | "standoff" | "nozzle" => 8.4,
        "magnet" => 7.5,
        "bearing" | "bearing_block" | "rail_block" | "linear_bearing" | "hinge" | "drawer_slide" => 5.5,
        "motor" | "solenoid" => 4.2,
        "battery" => 2.6,
        "servo" => 1.8,
        "profile" | "tube" | "pulley" | "coupling" | "plate" | "bracket" | "shaft_support" => 2.7,
        _ => 1.5,
    }
}

/// What the bought things weigh, and where, by the part each is in: from the solids that draw
/// them. One that is drawn as a part weighs as that.
pub(crate) fn weighed(model: &Model) -> Vec<(String, crate::material::Weight)> {
    let mut out = Vec::new();
    for l in model.hardware.iter().filter(|l| l.part.is_none()) {
        let sets = l.design.as_ref().map(|d| (d, &l.placed, density(&l.kind))).into_iter().chain(l.nuts.as_ref().map(|n| (&n.0, &n.1, 7.85)));
        for (design, places, rho) in sets.filter(|s| !s.1.is_empty()) {
            let own: Vec<(f64, Vec3)> = crate::evaluate(design).parts.iter().filter_map(|p| p.mass_props()).map(|m| (m.volume, m.centroid)).collect();
            for (part, f) in places {
                out.extend(own.iter().map(|(v, c)| (part.clone(), crate::material::Weight { grams: v / 1000.0 * rho, at: f.to_world(*c), material: "bought" })));
            }
        }
    }
    out
}

/// What stands out of the hole (a screw's head, a ball catch's collar and ball) with another part
/// where it goes.
fn buried_head(ev: &mut Ev, it: &Bought, what: &str, places: &[(usize, String, Vec<Frame>)], placed: &[(String, Frame)], span: Span) {
    let v = |n: &str| it.value(n);
    // Each piece: its name, its radius, and from and to where it is above the face.
    let mut out: Vec<(&str, f64, f64, f64)> = Vec::new();
    match it.entry.kind.as_str() {
        "screw" | "shoulder_screw" | "rivet" | "pin" if it.word("sits") != Some("flush") => {
            if let (Some(d), Some(h)) = (v("flange_d").or(v("flats")).or(v("head_d")), v("head_h")) {
                out.push(("head", 0.5 * d, 0.0, h));
            }
        }
        "catch" => {
            if let (Some(d), Some(h), Some(ball), Some(far)) = (v("collar_d"), v("collar_h"), v("ball_d"), v("ball_out")) {
                out.push(("collar", 0.5 * d, 0.0, h));
                out.push(("ball", 0.25 * ball, h, h + 0.8 * far));
            }
        }
        _ => {}
    }
    let mut at = placed.iter();
    for (pi, feat, frames) in places {
        let own = ev.parts[*pi].name.clone();
        // (Named in the hole it threads into, a screw's head is out past the parts it holds.)
        let first = ev.parts[*pi].screws.iter().any(|s| s.0 == crate::value::split_copy(feat).0);
        let here: Vec<Frame> = at.by_ref().take(frames.len()).map(|p| p.1).collect();
        let hit = here.iter().find_map(|fr| {
            out.iter().find_map(|&(name, r, from, to)| {
                ev.parts.iter().enumerate().filter(|(k, _)| k != pi).find_map(|(_, q)| {
                    let b = q.body.as_ref()?;
                    let deep = |o: Vec3| standing(b, fr.origin + o, fr.z).iter().map(|s| (s.1.min(to) - s.0.max(from)).max(0.0)).sum::<f64>();
                    let round: Vec<f64> = (0..8).map(|k| std::f64::consts::FRAC_PI_4 * k as f64 + 0.3).map(|a| deep((fr.x * a.dcos() + fr.y * a.dsin()) * (0.92 * r))).collect();
                    let most = round.iter().copied().fold(0.0, f64::max);
                    let solid = deep(fr.x * 0.01) > 0.05;
                    (most > 0.15 && round.iter().filter(|x| **x > 0.1).count() >= 2 && (first || solid)).then(|| (name, q.name.clone(), 2.0 * r, from, to, fr.origin))
                })
            })
        });
        if let Some((name, other, d, from, to, o)) = hit {
            let path = format!("{own}.{feat}");
            ev.diags.push(
                Diag::warning("W0584", format!("no room for the {name} of the {what} at `{path}`: it stands {} to {} mm out of the face at ({}, {}, {}), {} mm across, and `{other}` is there", trim(r1(from)), trim(r1(to)), r1(o.x), r1(o.y), r1(o.z), trim(r1(d))), span)
                    .path(path)
                    .fix(if name == "head" { {
                        // Most often the hole was cut from the wrong end: the head goes where it starts.
                        let base = crate::value::split_copy(feat).0;
                        format!("if the head goes at the hole's other end, cut `{base}` from there: the head sits where the hole starts, and a hole placed with `at` alone starts at its point and goes up (`along -z` from the top goes down). Else sink the head (`cut hole(… counterbore)`, a countersunk screw in a countersunk hole), or cut room for it in `{other}`")
                    } } else { format!("sink it deeper (a wider seat for the collar), or cut room for it in `{other}`: a ball needs its dent there") }),
            );
        }
    }
}

/// How far down a pin's far end is in a hole right through: as much of it out at one end as at
/// the other, of all the parts lying together that it passes.
fn middle_of(ev: &Ev, pi: usize, fr: &Frame, r: f64, l: f64) -> Option<f64> {
    const FAR: f64 = 5000.0;
    let from = fr.origin + fr.z * FAR + (fr.x * 0.3f64.dcos() + fr.y * 0.3f64.dsin()) * (r / 0.9 + 0.6);
    let through = |b: &Body| spans(b, from, -fr.z).into_iter().map(|s| (s.0 - FAR, s.1 - FAR)).collect::<Vec<_>>();
    let own = through(ev.parts[pi].body.as_ref()?);
    let (mut a, mut z) = (own.first()?.0, own.last()?.1);
    let others: Vec<(f64, f64)> = ev.parts.iter().enumerate().filter(|(k, _)| *k != pi).filter_map(|(_, q)| q.body.as_ref()).flat_map(through).collect();
    // The next part along is on the pin where it lies against this one, or nearly.
    while let Some(s) = others.iter().find(|s| s.0 <= z + 2.0 && s.1 >= a - 2.0 && (s.0 < a - 1e-6 || s.1 > z + 1e-6)) {
        (a, z) = (a.min(s.0), z.max(s.1));
    }
    Some(0.5 * (a + z + l))
}

/// The frame a thing sits in at a hole: a screw under its head; a countersunk one flush; what
/// goes in a seat on its floor, or level with the face when the hole goes through.
fn sits(ev: &Ev, pi: usize, feat: &str, fr: &Frame, it: &Bought) -> Frame {
    let pm = &ev.parts[pi];
    let down = match it.word("sits") {
        // A headless screw in a hole shallower than it is long stands out of it.
        _ if it.entry.kind == "set_screw" => match (it.value("l"), it.value("d")) {
            (Some(l), Some(d)) => floor_under(pm, fr, 0.4 * d).map_or(0.0, |f| (f - l).min(0.0)),
            _ => 0.0,
        },
        // (A wood screw's frame is where its head is already.)
        Some("flush") if it.entry.kind == "screw" && !pm.body.as_ref().is_some_and(|b| b.faces.iter().any(|f| f.tag.feature == crate::value::split_copy(feat).0 && f.tag.role.contains("countersink"))) => it.value("d").and_then(|d| coned(pm, fr, d, it.value("head_d").unwrap_or(2.0 * d))).unwrap_or(0.0),
        Some("flush" | "face") => 0.0,
        _ if matches!(it.entry.kind.as_str(), "screw" | "wood_screw") => counterbore(pm, feat, fr),
        _ => {
            let r = it.number("hole").or(it.number("hex")).map_or(0.1, |d| 0.45 * d);
            floor_under(pm, fr, r).or(it.number("depth")).or_else(|| middle_of(ev, pi, fr, r, it.value("l")?)).unwrap_or(0.0)
        }
    };
    Frame { origin: fr.origin - fr.z * down, ..*fr }
}

/// Check the holes a bought thing sits in against the size it needs, and say how it sits.
fn seats(ev: &mut Ev, it: &Bought, what: &str, places: &[(usize, String, Vec<Frame>)], span: Span) -> String {
    if matches!(it.entry.kind.as_str(), "set_screw" | "rod")
        && let (Some(d), Some(l), Some((pi, feat, frames))) = (it.value("d"), it.value("l"), places.first())
    {
        let pm = &ev.parts[*pi];
        // Its tapped hole: how much of it goes in.
        if bore_radius(pm, crate::value::split_copy(feat).0, &frames[0]).is_some_and(|r| 2.0 * r < d + 0.02) {
            return match floor_under(pm, &frames[0], 0.4 * d) {
                Some(f) if f < l - 0.05 => format!(": {} mm long in a hole {} mm deep, so {} mm of it stands out of the face", trim(l), trim(r1(f)), trim(r1(l - f))),
                Some(f) => format!(": {} mm long, all of it in a hole {} mm deep", trim(l), trim(r1(f))),
                None => format!(": {} mm long, threaded into a hole right through", trim(l)),
            };
        }
    }
    let Some((lo, hi)) = it.holes() else { return String::new() };
    // A rivet: what it draws together, against what its length takes.
    if let (Some(d), Some(least), Some(most), Some((pi, feat, frames))) = (it.value("d"), it.value("grip_min"), it.value("grip_max"), places.first())
        && let Some(fr) = frames.first()
    {
        let side = fr.x * (0.5 * hi + 0.6);
        // From well out on the head's side: the hole may be named in the far sheet.
        const OUT: f64 = 30.0;
        let mut all: Vec<(f64, f64, &str)> = ev.parts.iter().filter_map(|q| Some((q, q.body.as_ref()?))).flat_map(|(q, b)| spans(b, fr.origin + fr.z * OUT + side, -fr.z).into_iter().map(|s| (s.0 - OUT, s.1 - OUT, q.name.as_str()))).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        // The sheets lying together at the hole (a little apart, they are drawn together).
        let (mut from, mut end, mut through): (f64, f64, Vec<&str>) = (f64::INFINITY, f64::NEG_INFINITY, Vec::new());
        for (a, z, n) in all {
            if a > end + 0.6 {
                if end > -0.1 {
                    break;
                }
                (from, through) = (a, Vec::new());
            }
            end = end.max(z);
            if !through.contains(&n) {
                through.push(n);
            }
        }
        let end = end - from;
        if !through.is_empty() {
            let names = through.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(" and ");
            let grip = trim((end * 100.0).round() / 100.0);
            let path = format!("{}.{feat}", ev.parts[*pi].name);
            if end < least - 0.05 || end > most + 0.05 {
                let right = it.entry.sizes.iter().filter_map(|n| Some((n, catalog::Item::sized(it.entry, n)?))).find(|(_, s)| s.value("d").is_some_and(|x| (x - d).abs() < 1e-6) && s.value("grip_min").is_some_and(|x| x <= end + 0.05) && s.value("grip_max").is_some_and(|x| x >= end - 0.05)).map(|(n, _)| n.clone());
                ev.diags.push(
                    Diag::warning("W0588", format!("the {what} at `{path}` goes through {grip} mm ({names}), and one this long holds {} to {} mm", trim(least), trim(most)), span)
                        .path(path)
                        .fix(right.map_or("choose a rivet whose grip range takes in what it goes through".to_string(), |r| format!("`{r} blind rivet` holds {grip} mm"))),
                );
            } else {
                return format!(": holds {names} together, {grip} mm (it takes {} to {} mm)", trim(least), trim(most));
            }
        }
    }
    // An insert holds by its knurl, so its hole is the maker's within the printer's error; the
    // rest may have room round them.
    let insert = it.entry.kind == "insert";
    let (under, over) = if insert { (0.15, 0.3) } else { (0.2f64.min(0.05 * lo).max(0.05), 0.6f64.max(0.04 * hi)) };
    let mut said = String::new();
    let mut warns = Vec::new();
    for (pi, feat, frames) in places {
        let pm = &ev.parts[*pi];
        let path = format!("{}.{feat}", pm.name);
        let base = crate::value::split_copy(feat).0;
        let Some(d) = bore_radius(pm, base, &frames[0]).map(|r| (2000.0 * r).round() / 1000.0) else {
            if said.is_empty() {
                said = ": size not checked (it is not in a round hole)".into();
            }
            continue;
        };
        let words = what.to_string();
        let need = if hi - lo > 0.05 { format!("d{} to d{} by make", trim(lo), trim(hi)) } else { format!("d{}", trim(lo)) };
        // A shoulder screw's shoulder passes the part that turns; its thread goes in a tapped hole.
        let thread = it.value("shoulder_d").and(it.value("d"));
        if thread.is_some_and(|t| crate::catalog::thread(&format!("M{}", trim(t))).is_some_and(|x| d >= x.tap - 0.15 && d <= t + 0.1)) {
            said = format!(": its M{} thread goes in here", trim(thread.unwrap_or(0.0)));
            continue;
        }
        // One with a thread of its own (a cable gland, a plug) can screw into the part instead.
        if let (Some(own), Some(pitch), None) = (it.value("d"), it.value("pitch"), it.value("tap_d"))
            && matches!(it.entry.kind.as_str(), "gland" | "sensor" | "fitting")
            && (d - (own - pitch)).abs() < 0.16
        {
            said = format!(": screws into a hole tapped M{}x{}", trim(own), trim(pitch));
            continue;
        }
        if d < lo - under || d > hi + over {
            let how = if d < lo { "too small" } else { "too large" };
            warns.push(
                Diag::warning("W0588", format!("the hole `{path}` is d{}, {how} for the {what}: it goes in a {need} hole", trim(d)), span)
                    .path(path.clone())
                    .fix(format!("cut it for the part: `{feat} = cut hole({words}) on …`, which takes the size, depth and fit from the catalogue")),
            );
        }
        let deep = floor_under(pm, &frames[0], 0.45 * d.min(lo));
        if let (Some(f), Some(l)) = (deep, it.number("depth")) {
            if insert && f < it.value("l").unwrap_or(l) - 0.05 {
                let l = it.value("l").unwrap_or(l);
                warns.push(
                    Diag::warning("W0589", format!("the hole `{path}` is {} mm deep, but the {what} is {} mm long: it stands out {} mm", trim(r1(f)), trim(l), trim(r1(l - f))), span)
                        .path(path.clone())
                        .fix(format!("make the hole at least {} mm deep (melted plastic needs room under the insert)", trim(l + 1.0))),
                );
            }
            if said.is_empty() {
                let level = f - it.value("l").filter(|_| insert).unwrap_or(l);
                said = format!(": in a d{} hole, {}", trim(d), if level.abs() < 0.05 { "level with the face".to_string() } else if level > 0.0 { format!("{} mm below the face", trim(r1(level))) } else { format!("standing {} mm out of the face", trim(r1(-level))) });
            }
        } else if said.is_empty() {
            said = match (deep, it.value("l")) {
                (None, _) => format!(": in a d{} hole right through", trim(d)),
                (Some(f), Some(l)) if l > f + 0.05 => format!(": in a d{} hole {} mm deep, so {} mm of its {} mm stands out of the face", trim(d), trim(r1(f)), trim(r1(l - f)), trim(l)),
                (Some(f), Some(l)) => format!(": in a d{} hole {} mm deep, all {} mm of it", trim(d), trim(r1(f)), trim(l)),
                (Some(_), None) => format!(": in a d{} hole", trim(d)),
            };
        }
    }
    ev.diags.extend(warns);
    said
}

/// The parts, as lines of the bill of materials.
pub(crate) fn part_lines(ev: &Ev) -> Vec<BomLine> {
    let mut lines: Vec<BomLine> = Vec::new();
    for p in &ev.parts {
        // (What is bought has lines of its own.)
        if p.body.is_none() || p.bought {
            continue;
        }
        // (A `fixed` part that nothing says the material of is there already: a tank, a bench.)
        if p.given || p.fixed && p.material.is_none() {
            lines.push(BomLine { count: 1, what: p.name.clone(), kind: BomKind::Reference });
        } else {
            let v = p.mass_props().map_or(0.0, |m| m.volume) / 1000.0;
            // A lattice or gyroid core prints lighter than the solid it is modelled as.
            let kept = crate::infill::core_of(p).map_or(1.0, |c| 1.0 - c.void_volume / 1000.0 / v.max(1e-9));
            let (v, cored) = (v * kept, if kept < 1.0 { " printed with its core" } else { "" });
            let what = match crate::material::mass_of(p) {
                Some((g, mat)) => format!("{} ({} g {mat}, {} cm³{cored})", p.name, trim(r1(g * kept)), trim(r1(v))),
                None => format!("{} ({} cm³, material not known)", p.name, trim(r1(v))),
            };
            lines.push(BomLine { count: 1, what, kind: BomKind::Made });
        }
    }
    lines
}

/// The bill of materials as one digest note.
pub(crate) fn note(lines: &[BomLine]) -> Option<crate::Note> {
    // What is bought in several places for the same is one line; so are parts that weigh the same.
    let group = |k: BomKind| {
        let mut all: Vec<(u32, Vec<&str>, &str)> = Vec::new();
        for l in lines.iter().filter(|l| l.kind == k) {
            let (name, rest) = if k == BomKind::Made { l.what.split_once(" (").unwrap_or((&l.what, "")) } else { ("", l.what.as_str()) };
            match all.iter_mut().find(|a| a.2 == rest && !rest.is_empty()) {
                Some(a) => {
                    a.0 += l.count;
                    a.1.push(name);
                }
                None => all.push((l.count, vec![name], rest)),
            }
        }
        all.into_iter()
            .map(|(n, names, rest)| match k {
                BomKind::Made if rest.is_empty() => names.join(", "),
                BomKind::Made => format!("{} ({}{rest}", names.join(", "), if names.len() > 1 { "each " } else { "" }),
                _ if n > 1 => format!("{n}x {rest}"),
                _ => rest.to_string(),
            })
            .collect::<Vec<_>>()
    };
    let (made, bought, refs) = (group(BomKind::Made), group(BomKind::Bought), group(BomKind::Reference));
    if made.len() + bought.len() < 2 && refs.is_empty() {
        return None;
    }
    let mut s = format!("bill of materials: make {}", if made.is_empty() { "nothing".into() } else { made.join(", ") });
    if !bought.is_empty() {
        s += &format!("; buy {}", bought.join(", "));
    }
    if !refs.is_empty() {
        s += &format!("; not part of it: {}", refs.join(", "));
    }
    Some(crate::Note::new("N0202", s))
}
