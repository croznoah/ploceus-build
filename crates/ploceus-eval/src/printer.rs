//! The printer a design is made on: `printer { nozzle: 0.4 mm, layer: 0.2 mm, bed: size(256,
//! 256, 256), material: PETG }`. Every check that depends on the machine reads it: the thinnest
//! wall that prints (W0530, two lines of the nozzle), the thinnest stroke of lettering (W0600),
//! lettering lower than one layer (W0602), what fits on the bed (`fits_bed`, W0620) and the
//! material of parts that name none. Without the block the defaults below are used, and the
//! digest says they were assumed.

use ploceus_geom::math::Math;
use crate::value::Value;
use crate::{Ev, Fail, PartModel};
use ploceus_lang::ast::{Expr, File, Ident, Item};
use ploceus_lang::diag::{Diag, Span, suggest};
use ploceus_lang::units::{Dim, trim};
use std::cell::RefCell;

#[derive(Clone, Debug, PartialEq)]
pub struct Printer {
    /// Nozzle diameter, mm.
    pub nozzle: f64,
    /// Layer height, mm.
    pub layer: f64,
    /// Build volume x, y, z, mm.
    pub bed: [f64; 3],
    /// The material of parts that name none, as written (`PETG`).
    pub material: Option<String>,
    /// Whether the design has a `printer` block (otherwise every value is a default).
    pub written: bool,
    /// The values the block gave (the rest are defaults).
    pub given: Vec<&'static str>,
    /// Where the block is.
    pub span: Option<Span>,
    /// The side each part of this file lies on, on the bed (`part car print: -y`); parts not
    /// listed lie as modelled (`-z`).
    pub sides: Vec<(String, String)>,
    /// The gap parts printed together need so they do not fuse (print in place, coils of a
    /// spring, a pin in its bore), mm.
    pub clearance: f64,
    /// What a part is inside, for its strength, its weight and how heat goes through it: infill as
    /// a fraction (`ASSUMED_INFILL` until the design says otherwise) and walls (lines round the sides). And
    /// the filament's diameter, mm, for how much of it a part takes.
    pub infill: f64,
    pub walls: f64,
    pub filament: f64,
    /// The materials the design gives itself (`material walnut { … }`). Here, as whatever is
    /// worked out for a design reads its printer: another thread has them, and nothing kept from
    /// before is used once one has changed.
    pub own: Vec<&'static crate::material::Material>,
    /// What the made parts of the file being read (an included file: its own; else all of the
    /// design's) say they are of, and how made, each once (`None`: one that
    /// does not say): what a plain `material` means where the printer has none.
    pub said: Vec<Option<(String, Option<crate::material::Made>)>>,
}

/// What is printed inside a part whose design gives no infill: what slicers print unless told
/// otherwise. (Taken as solid, a part is told stronger and heavier than the one that is printed.)
pub const ASSUMED_INFILL: f64 = 0.15;

impl Default for Printer {
    fn default() -> Printer {
        Printer { nozzle: 0.4, layer: 0.2, bed: [220.0, 220.0, 250.0], material: None, written: false, given: Vec::new(), span: None, sides: Vec::new(), clearance: 0.3, infill: ASSUMED_INFILL, walls: 2.0, filament: 1.75, own: Vec::new(), said: Vec::new() }
    }
}

/// Infill as a fraction, from how it is written: in percent, and under 1 as a fraction already.
pub(crate) fn filled(x: f64) -> f64 {
    if x > 1.0 { x / 100.0 } else { x }
}

impl Printer {
    /// The printer as it prints this part: with the infill and walls of its own.
    pub(crate) fn for_part(&self, pm: &PartModel) -> Printer {
        let mut p = self.clone();
        if let Some(x) = pm.infill {
            p.infill = x;
            p.given.push("infill");
        }
        if let Some(x) = pm.walls {
            p.walls = x;
            p.given.push("walls");
        }
        p
    }

    /// The thinnest wall that prints as a wall: two lines of the nozzle.
    pub fn min_wall(&self) -> f64 {
        2.0 * self.nozzle
    }
    /// The nozzle's line count for a sturdy thin wall (the fix lines suggest it).
    pub fn sturdy_wall(&self) -> f64 {
        3.0 * self.nozzle
    }
    /// The bed as the digest prints it.
    /// The side `part` lies on, on the bed (`-z` unless its `print:` says otherwise).
    pub fn side_of(&self, part: &str) -> &str {
        self.sides.iter().find(|(p, _)| p == part).map_or("-z", |(_, s)| s.as_str())
    }
    /// The same while the part is being built, when `print: tie.bottom` names a face not there
    /// yet: as modelled.
    pub fn side_while_built(&self, part: &str) -> &str {
        Some(self.side_of(part)).filter(|s| !crate::printing::pose::names_face(s)).unwrap_or("-z")
    }
    pub fn bed_text(&self) -> String {
        format!("{} x {} x {} mm", trim(self.bed[0]), trim(self.bed[1]), trim(self.bed[2]))
    }
    /// One line for the digest: the values, and which were assumed.
    pub fn summary(&self) -> String {
        self.told(self.material.as_deref())
    }

    /// The same where the parts name their materials themselves.
    pub(crate) fn summary_with(&self, materials: &str) -> String {
        self.told(Some(materials).filter(|m| !m.is_empty()).map(|m| format!("{m} (as the parts say)")).as_deref())
    }

    fn told(&self, material: Option<&str>) -> String {
        let of = material.map(|m| format!(", material {m}")).unwrap_or_default();
        let vals = format!("nozzle {} mm, layer {} mm, bed {}{of}", trim(self.nozzle), trim(self.layer), self.bed_text());
        if !self.written {
            return format!("printer: none given, so assumed {vals}; walls under {} mm are flagged. Write `printer {{ nozzle: 0.4 mm, layer: 0.2 mm, bed: size(256, 256, 256), material: PETG }}` for yours", trim(self.min_wall()));
        }
        let assumed: Vec<&str> = ["nozzle", "layer", "bed"].into_iter().filter(|k| !self.given.contains(k)).collect();
        let vals = if self.given.contains(&"clearance") { format!("{vals}, clearance {} mm between parts printed together", trim(self.clearance)) } else { vals };
        if assumed.is_empty() {
            format!("printer: {vals}; walls under {} mm are flagged", trim(self.min_wall()))
        } else {
            format!("printer: {vals} ({} assumed); walls under {} mm are flagged", assumed.join(", "), trim(self.min_wall()))
        }
    }
}

thread_local! {
    static CURRENT: RefCell<Printer> = RefCell::new(Printer::default());
}

/// The printer of the design being built on this thread.
pub(crate) fn current() -> Printer {
    CURRENT.with(|c| c.borrow().clone())
}

/// Whether the design being built has a `printer` block.
pub(crate) fn written() -> bool {
    CURRENT.with(|c| c.borrow().written)
}

/// The printer's material, if the design gives it.
pub(crate) fn material() -> Option<String> {
    CURRENT.with(|c| c.borrow().material.clone())
}

/// A material the design being built gives itself.
pub(crate) fn own_material(name: &str) -> Option<&'static crate::material::Material> {
    CURRENT.with(|c| c.borrow().own.iter().copied().find(|m| ploceus_sim::material::same_name(m.name, name)))
}

pub(crate) fn own_names() -> Vec<&'static str> {
    CURRENT.with(|c| c.borrow().own.iter().map(|m| m.name).collect())
}

/// Make `p` the printer of builds on this thread; returns the one it replaces.
pub(crate) fn set(p: Printer) -> Printer {
    CURRENT.with(|c| std::mem::replace(&mut *c.borrow_mut(), p))
}

/// What a plain `material` means from here on (an included file's lines mean its own parts'; one
/// with no parts of its own, what it meant before). Returns what it was.
pub(crate) fn speaking_of(said: Vec<Option<(String, Option<crate::material::Made>)>>) -> Vec<Option<(String, Option<crate::material::Made>)>> {
    CURRENT.with(|c| {
        let mut c = c.borrow_mut();
        let was = c.said.clone();
        if !said.is_empty() {
            c.said = said;
        }
        was
    })
}

const KEYS: &[&str] = &["nozzle", "layer", "bed", "material", "clearance", "infill", "walls", "filament"];

/// The side each part of `file` prints on, where its line says (`print: +z`).
pub(crate) fn sides(file: &File) -> Vec<(String, String)> {
    file.items
        .iter()
        .filter_map(|i| match i {
            Item::Part(q) => q.modifiers.iter().find(|(k, _)| k.name == "print").and_then(|(_, v)| v.as_ref()).map(|v| (q.name.name.clone(), v.name.clone())),
            _ => None,
        })
        .collect()
}

/// What the made parts of those lines say they are of, and how made, each once.
pub(crate) fn said(file: &File) -> Vec<Option<(String, Option<crate::material::Made>)>> {
    let mut out = Vec::new();
    for i in &file.items {
        let Item::Part(q) = i else { continue };
        if q.modifiers.iter().any(|(k, _)| matches!(k.name.as_str(), "reference" | "bought" | "fixed")) {
            continue;
        }
        let of = q.modifiers.iter().find(|(k, _)| k.name == "material").and_then(|(_, v)| v.as_ref()).map(|v| (v.name.clone(), crate::material::said(q).0));
        if !out.contains(&of) {
            out.push(of);
        }
    }
    out
}

/// Read the design's `printer` block (the first; a second is an error). Values that do not
/// make sense are reported and left at their defaults.
pub(crate) fn read(ev: &Ev, file: &File) -> (Printer, Vec<Diag>) {
    let mut p = Printer::default();
    p.sides = sides(file);
    p.said = said(file);
    let mut diags = Vec::new();
    let blocks: Vec<(&Ident, &Vec<(Ident, Expr)>, Span)> = file
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Settings { kind, fields, span, .. } if kind.name == "printer" => Some((kind, fields, *span)),
            _ => None,
        })
        .collect();
    for (kind, _, _) in blocks.iter().skip(1) {
        diags.push(Diag::error("E0621", "a design has one `printer` block", kind.span).fix("merge the two blocks into one"));
    }
    let Some((_, fields, span)) = blocks.first() else { return (p, diags) };
    p.written = true;
    p.span = Some(*span);
    for (key, e) in fields.iter() {
        let Some(&k) = KEYS.iter().find(|k| **k == key.name) else {
            let d = Diag::error("E0620", format!("a printer has no `{}`", key.name), key.span);
            diags.push(match suggest(&key.name, KEYS.iter().copied()) {
                Some(s) => d.fix(format!("did you mean `{s}:`?")),
                None => d.fix("a printer takes nozzle, layer, bed and material (and infill and walls for strength and weight, and filament): `printer { nozzle: 0.4 mm, layer: 0.2 mm, bed: size(256, 256, 256), material: PETG }`"),
            });
            continue;
        };
        let v = match ev.eval(e, None, true) {
            Ok(v) => v,
            Err(Fail::D(d)) => {
                diags.push(d);
                continue;
            }
            Err(Fail::Cascade(_)) => continue,
        };
        let length = |v: &Value| match v {
            Value::Num(x, None) => Some(*x),
            Value::Num(x, Some(d)) if *d == Dim::LENGTH => Some(*x),
            _ => None,
        };
        match k {
            "nozzle" | "layer" => {
                let Some(x) = length(&v) else {
                    diags.push(Diag::error("E0620", format!("`{k}` is a length, got {}", v.describe()), e.span).fix(format!("e.g. `{k}: {}`", if k == "nozzle" { "0.4 mm" } else { "0.2 mm" })));
                    continue;
                };
                let (lo, hi) = if k == "nozzle" { (0.1, 2.0) } else { (0.02, 1.5) };
                if !(lo..=hi).contains(&x) {
                    diags.push(Diag::error("E0620", format!("a {k} of {} mm is not one a printer has", trim(x)), e.span).fix(format!("give it in mm, between {lo} and {hi} (`{k}: {}`)", if k == "nozzle" { "0.4 mm" } else { "0.2 mm" })));
                    continue;
                }
                if k == "nozzle" { p.nozzle = x } else { p.layer = x }
                p.given.push(k);
            }
            "clearance" => {
                match length(&v) {
                    Some(x) if (0.05..=1.0).contains(&x) => {
                        p.clearance = x;
                        p.given.push("clearance");
                    }
                    _ => diags.push(Diag::error("E0620", format!("`clearance` is the gap parts printed together need, 0.05 to 1 mm, got {}", v.describe()), e.span).fix("e.g. `clearance: 0.3 mm`")),
                }
            }
            "infill" | "walls" | "filament" => {
                let x = match (&v, k) {
                    (Value::Num(x, None), _) => Some(*x),
                    (Value::Num(x, Some(d)), "filament") if *d == Dim::LENGTH => Some(*x),
                    (Value::Num(x, Some(d)), "infill" | "walls") if d.is_none() => Some(*x),
                    _ => None,
                };
                let (ok, example) = match k {
                    // Infill in percent (`infill: 15`); a fraction under 1 is read as one.
                    "infill" => (x.is_some_and(|x| (0.0..=100.0).contains(&x)), "`infill: 15` (percent of the inside filled)"),
                    "walls" => (x.is_some_and(|x| (1.0..=20.0).contains(&x) && x.fract() == 0.0), "`walls: 2` (lines round the sides, a whole number)"),
                    _ => (x.is_some_and(|x| x == 1.75 || x == 2.85 || x == 3.0), "`filament: 1.75 mm` (or 2.85 mm)"),
                };
                match x.filter(|_| ok) {
                    Some(x) => {
                        match k {
                            "infill" => p.infill = filled(x),
                            "walls" => p.walls = x,
                            _ => p.filament = x,
                        }
                        p.given.push(k);
                    }
                    None => diags.push(Diag::error("E0620", format!("`{k}` cannot be {}", v.describe()), e.span).fix(format!("e.g. {example}"))),
                }
            }
            "bed" => {
                let dims: Option<Vec<f64>> = match &v {
                    Value::Size(s) if s.len() == 2 || s.len() == 3 => Some(s.clone()),
                    Value::List(xs) if xs.len() == 2 || xs.len() == 3 => xs.iter().map(length).collect(),
                    _ => None,
                };
                match dims {
                    Some(d) if d.iter().all(|x| *x > 0.0) => {
                        p.bed = [d[0], d[1], d.get(2).copied().unwrap_or(f64::INFINITY)];
                        p.given.push("bed");
                    }
                    _ => diags.push(Diag::error("E0620", format!("`bed` is the build volume, got {}", v.describe()), e.span).fix("`bed: size(256, 256, 256)` (x, y and the height, mm)")),
                }
            }
            _ => {
                let name = match &v {
                    Value::Words(w) => w.join(" "),
                    Value::Str(s) => s.clone(),
                    other => {
                        diags.push(Diag::error("E0620", format!("`material` is a material name, got {}", other.describe()), e.span).fix("e.g. `material: PETG`"));
                        continue;
                    }
                };
                if crate::material::lookup(&name).is_none() {
                    diags.push(crate::material::unknown(&name, e.span, "E0620"));
                    continue;
                }
                p.material = Some(name);
                p.given.push("material");
            }
        }
    }
    // A layer as thick as the line is wide does not stick to the one below.
    if p.layer > 0.8 * p.nozzle + 1e-9 {
        let at = fields.iter().find(|(k, _)| k.name == "layer").map_or(*span, |(_, e)| e.span);
        diags.push(
            Diag::warning("W0621", format!("a {} mm layer is more than 80% of the {} mm nozzle: layers that thick do not bond", trim(p.layer), trim(p.nozzle)), at)
                .fix(format!("use a layer of {} mm or less, or a larger nozzle", trim((0.8 * p.nozzle * 100.0).floor() / 100.0))),
        );
    }
    (p, diags)
}

/// Whether a check says which bed the part goes on (`check fits_bed(tray, bed: size(256, 256, 256))`):
/// that answers for it, and not a bed assumed beside it.
fn bed_checked(file: &File, part: &str) -> bool {
    use ploceus_lang::ast::ExprKind;
    file.items.iter().any(|i| {
        let Item::Check { expr, .. } = i else { return false };
        let ExprKind::Call { callee, args } = &expr.kind else { return false };
        let mut of = args.iter().filter(|a| a.name.is_none()).peekable();
        matches!(&callee.kind, ExprKind::Name(n) if n == "fits_bed")
            && args.iter().any(|a| a.name.as_ref().is_some_and(|n| n.name == "bed"))
            && (of.peek().is_none() || of.any(|a| matches!(&a.value.kind, ExprKind::Name(n) if n == part)))
    })
}

/// W0620: a made part larger than the bed, in any upright orientation it could be printed in
/// as modelled (turned about z by a quarter turn included). W0630 when the bed is the one
/// Ploceus assumed (no `bed:` given): the same test, saying the bed is a guess and how to give
/// the real one.
pub(crate) fn bed_fit(ev: &Ev, file: &File, p: &Printer) -> Vec<Diag> {
    let assumed = !p.given.contains(&"bed");
    let mut out = Vec::new();
    // (Metal and what is bought have no infill: said there, it would change nothing, and be thought to.)
    for pm in ev.parts.iter().filter(|x| (x.infill.is_some() || x.walls.is_some()) && (x.given || x.of.is_some() && !crate::material::is_printed(x))) {
        let part = file.items.iter().find_map(|i| if let Item::Part(q) = i && q.name.name == pm.name { Some(q) } else { None });
        for (k, _) in part.iter().flat_map(|q| &q.modifiers).filter(|(k, _)| matches!(k.name.as_str(), "infill" | "walls")) {
            let why = if pm.given { "is not made here" } else { "is not printed" };
            out.push(Diag::error("E0108", format!("`{}` is of a printed part, and `{}` {why}", k.name, pm.name), k.span).fix(format!("leave `{}:` out, or say it is printed (`made: printed`, a plastic for its material)", k.name)));
        }
    }
    for (i, pm) in ev.parts.iter().enumerate().filter(|(_, x)| !x.given && !x.fixed && crate::material::is_printed(x)) {
        let Some((lo, hi)) = ev.parts.bounds(i) else { continue };
        let d = hi - lo;
        let part = file.items.iter().find_map(|i| if let Item::Part(q) = i && q.name.name == pm.name { Some(q) } else { None });
        let side = crate::printing::side_for(pm, &[], None).0;
        if let Some(s) = p.sides.iter().find(|(n, _)| *n == pm.name).map(|x| &x.1).filter(|s| crate::printing::pose::names_face(s))
            && pm.body.is_some()
            && crate::printing::pose::on_face(pm, s).is_none()
        {
            let at = part.and_then(|q| q.modifiers.iter().find(|(k, _)| k.name == "print")).and_then(|(_, v)| v.as_ref()).map(|v| v.span).unwrap_or_default();
            out.push(
                Diag::error("E0108", format!("`print: {s}`: `{}` has no flat face `{s}` to lie on", pm.name), at)
                    .fix(match flat_toward(pm, s) {
                        Some((name, way)) => format!("write `print: {name}`, its flat face that way (it faces {way})"),
                        None => "name a flat face as `feature.face` (`print: body.side(+x)`, `print: tie.bottom`), or a side: +x, -x, +y, -y, +z, -z, `flipped`, `auto`".into(),
                    }),
            );
        }
        let pose = pose_of(pm, &side);
        if lies_on(pm, &side, &p.bed) {
            continue;
        }
        let span = part.map(|q| q.name.span).unwrap_or_default();
        let how = if side == "-z" { String::new() } else { format!(" (printed with its {side} side down: {} x {} x {} mm on the bed)", trim(pose[0]), trim(pose[1]), trim(pose[2])) };
        // Laid on another side, it may fit: say which, and only if it does.
        let other = ["-z", "-y", "-x"].into_iter().find(|s| s.trim_start_matches('-') != side.trim_start_matches(['+', '-']) && fits(&print_pose([d.x, d.y, d.z], s), &p.bed));
        let fix = match other {
            Some("-z") => format!("print it as modelled (remove `print: {side}`), where it fits, or make it smaller"),
            Some(s) => {
                let q = print_pose([d.x, d.y, d.z], s);
                format!("print it on its side with `{} print: {s} {{` ({} x {} x {} mm on the bed, which fits), or make it smaller", pm.opening(), trim(q[0]), trim(q[1]), trim(q[2]))
            }
            None => "make it smaller, or split it into parts that join (`ploceus split`, a joint, screws): it does not fit lying on any side".to_string(),
        };
        if assumed && bed_checked(file, &pm.name) {
            continue;
        }
        if assumed {
            // The smallest common bed it fits on as it prints: the agent writes its own.
            let need = |k: usize| [180.0, 220.0, 256.0, 300.0, 350.0, 400.0, 500.0, 1000.0].into_iter().find(|b| *b >= pose[k] - 1e-6).unwrap_or(pose[k].ceil());
            // Never smaller than the bed assumed: only the sizes it does not fit grow.
            let (bx, by) = (need(0).max(need(1)).max(p.bed[0]).max(p.bed[1]), need(2).max(p.bed[2]));
            let bed = format!("printer {{ bed: size({}, {}, {}) }}", trim(bx), trim(bx), trim(by));
            out.push(
                Diag::warning(
                    "W0630",
                    format!("`{}` is {} x {} x {} mm{how} and does not fit the {} bed Ploceus assumed ({}), whichever way it is turned", pm.name, trim(d.x), trim(d.y), trim(d.z), p.bed_text(), if p.written { "the printer gives no `bed:`" } else { "no printer given" }),
                    span,
                )
                .path(pm.name.clone())
                .fix(if p.written {
                    format!("if your printer's bed is larger, give it in the design's one `printer` block, keeping its other fields: `{bed}` (a bed it fits on as it prints); otherwise {fix}")
                } else {
                    format!("if your printer's bed is larger, write it: `{bed}` (a bed it fits on as it prints); otherwise {fix}")
                }),
            );
            continue;
        }
        out.push(
            Diag::warning("W0620", format!("`{}` is {} x {} x {} mm{how} and does not fit the {} bed, whichever way it is turned", pm.name, trim(d.x), trim(d.y), trim(d.z), p.bed_text()), span)
                .path(pm.name.clone())
                .fix(fix),
        );
    }
    out
}

/// Whether a part lying on `side` fits the bed turned any way on it (a long can lies corner to
/// corner on a bed shorter than it).
pub(crate) fn lies_on(pm: &crate::PartModel, side: &str, bed: &[f64; 3]) -> bool {
    let Some(b) = pm.body.as_ref() else { return false };
    let pose = pose_of(pm, side);
    if fits(&pose, bed) {
        return true;
    }
    let (long, across) = (pose[0].max(pose[1]), bed[0].dhypot(bed[1]));
    if pose[2] > bed[2] + 1e-6 || long > across {
        return false;
    }
    let m = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.2, max_angle: 0.5 });
    let at: Vec<(f64, f64)> = m
        .positions
        .iter()
        .map(|p| if side.ends_with(']') {
            let q = crate::printing::pose::Rot::for_side(side).apply(*p);
            (q.x, q.y)
        } else { match side.trim_start_matches(['+', '-']) {
            "x" => (p.y, p.z),
            "y" => (p.x, p.z),
            _ => (p.x, p.y),
        } })
        .collect();
    (1..90).any(|k| {
        let (s, c) = (k as f64).to_radians().dsin_cos();
        let span = |f: &dyn Fn(&(f64, f64)) -> f64| at.iter().map(f).fold((f64::INFINITY, f64::NEG_INFINITY), |a, x| (a.0.min(x), a.1.max(x)));
        let (u, v) = (span(&|p| p.0 * c + p.1 * s), span(&|p| p.1 * c - p.0 * s));
        fits(&[u.1 - u.0, v.1 - v.0, pose[2]], bed)
    })
}

pub(crate) fn fits(d: &[f64; 3], bed: &[f64; 3]) -> bool {
    let tol = 1e-6;
    d[2] <= bed[2] + tol && ((d[0] <= bed[0] + tol && d[1] <= bed[1] + tol) || (d[1] <= bed[0] + tol && d[0] <= bed[1] + tol))
}

/// A part's size as it lies on the bed with its `side` down (`-z` as modelled, `-y`, `+x` …):
/// the axis it stands on becomes the height.
/// The size `pm` takes on the bed lying on `side`: across, across, and up.
pub(crate) fn pose_of(pm: &crate::PartModel, side: &str) -> [f64; 3] {
    let Some((lo, hi)) = pm.body.as_ref().and_then(|b| b.bounds()) else { return [0.0; 3] };
    let d = hi - lo;
    if !side.ends_with(']') {
        return print_pose([d.x, d.y, d.z], side);
    }
    let r = crate::printing::pose::Rot::for_side(side);
    let m = ploceus_kernel::tessellate(pm.body.as_ref().expect("has bounds"), &ploceus_kernel::MeshParams { chord_tol: 0.2, max_angle: 0.5 });
    let far = |f: fn(ploceus_geom::Vec3) -> f64| {
        let (a, b) = m.positions.iter().map(|p| f(r.apply(*p))).fold((f64::INFINITY, f64::NEG_INFINITY), |a, x| (a.0.min(x), a.1.max(x)));
        b - a
    };
    [far(|p| p.x), far(|p| p.y), far(|p| p.z)]
}

pub(crate) fn print_pose(d: [f64; 3], side: &str) -> [f64; 3] {
    match side.trim_start_matches(['+', '-']) {
        "x" => [d[1], d[2], d[0]],
        "y" => [d[0], d[2], d[1]],
        _ => d,
    }
}

/// For `panel.side(-y)` of a panel that leans: the largest flat face of that feature within 45
/// degrees of that way, as it is named, and which way it faces.
fn flat_toward(pm: &crate::PartModel, s: &str) -> Option<(String, String)> {
    let s = s.strip_prefix(&format!("{}.", pm.name)).unwrap_or(s);
    let (feature, role) = s.split_once('.')?;
    let want = match role {
        "top" => "+z",
        "bottom" => "-z",
        r => r.strip_prefix("side(")?.strip_suffix(')')?,
    };
    let d = ["+x", "-x", "+y", "-y", "+z", "-z"].contains(&want).then(|| crate::printing::pose::side_dir(want))?;
    let b = pm.body.as_ref()?;
    let best = (0..b.faces.len() as u32)
        .map(ploceus_kernel::FaceId)
        .filter(|f| b.faces[f.ix()].tag.feature == feature && matches!(b.surface_of(*f), ploceus_geom::Surface::Plane { .. }) && b.face_normal(*f, 0.0, 0.0).dot(d) > 0.7)
        .max_by(|x, y| ploceus_kernel::mass::face_area(b, *x).total_cmp(&ploceus_kernel::mass::face_area(b, *y)))?;
    Some((b.faces[best.ix()].tag.to_string(), crate::part::lean_name(b.face_normal(best, 0.0, 0.0))))
}
