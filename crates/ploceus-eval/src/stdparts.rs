//! The standard parts library: `board = std.raspberry_pi_4b(pcb_t: 1.4)` as a part's first
//! line builds a reference part (a board, a motor, a fan, a screw) from the library in
//! `std/*.weave`, with its named features (`pi.holes`, `pi.usb_c`) usable like any other.
//!
//! Each library part is a `component` written in Ploceus, its numbers cited to the drawing or
//! standard they come from. It is built in its own frame (described next to it), then moved to
//! where the part's first line puts it: `on`, `at` one point, `spin` and `tilt` work as for
//! any first feature.

use crate::{Ev, Fail, PartModel};
use ploceus_geom::{Frame, Vec3, v2, v3};
use ploceus_kernel::FacePlace;
use ploceus_lang::Diag;
use ploceus_lang::ast::{Arg, Clause, Expr, ExprKind, Feature, FeatureOp, File, Item, Mode, Part};
use ploceus_lang::diag::Severity;
use std::sync::OnceLock;

/// The library's parts that are not in the catalogue (`catalog::SOURCES`).
pub const SOURCES: &[(&str, &str)] = &[
    ("std/parts.weave", include_str!("../std/parts.weave")),
];

/// Shapes that go with a way of making (`folded_tray`), used by their names alone.
const SHAPES: &str = include_str!("../std/making.weave");

fn shapes() -> &'static [ploceus_lang::ast::Component] {
    static ALL: OnceLock<Vec<ploceus_lang::ast::Component>> = OnceLock::new();
    ALL.get_or_init(|| ploceus_lang::check(SHAPES).0.items.into_iter().filter_map(|i| if let Item::Component(c) = i { Some(c) } else { None }).collect())
}

/// The component behind one of those names.
pub(crate) fn shape(name: &str) -> Option<&'static ploceus_lang::ast::Component> {
    shapes().iter().find(|c| c.name.name == name)
}

pub(crate) fn shape_names() -> impl Iterator<Item = &'static str> {
    shapes().iter().map(|c| c.name.name.as_str())
}

struct Library {
    files: Vec<File>,
    /// Problems reading the library itself (a test keeps this empty).
    diags: Vec<String>,
}

fn library() -> &'static Library {
    static LIB: OnceLock<Library> = OnceLock::new();
    LIB.get_or_init(|| {
        let mut files = Vec::new();
        let mut diags = Vec::new();
        for (name, src) in SOURCES {
            let (file, ds) = ploceus_lang::check(src);
            diags.extend(ds.iter().map(|d| d.render(src, name)));
            files.push(file);
        }
        diags.extend(ploceus_lang::check(SHAPES).1.iter().map(|d| d.render(SHAPES, "std/making.weave")));
        Library { files, diags }
    })
}

/// Problems in the library's own text, rendered (empty when it reads cleanly).
pub fn library_diags() -> Vec<String> {
    library().diags.clone()
}

/// Every part in the library, by the name `std.<name>` takes.
pub fn part_names() -> Vec<String> {
    let parts = library().files.iter().flat_map(|f| f.items.iter()).filter_map(|i| if let Item::Component(c) = i { Some(c.name.name.clone()) } else { None });
    parts.chain(crate::catalog::entries().iter().map(|e| e.name.clone())).collect()
}

fn component(name: &str) -> Option<&'static ploceus_lang::ast::Component> {
    library().files.iter().flat_map(|f| f.items.iter()).find_map(|i| match i {
        Item::Component(c) if c.name.name == name => Some(c),
        _ => None,
    })
}

/// Rename every use of the name `from` to `to` (the library's first feature takes the name the
/// user gave the line).
fn rename(e: &mut Expr, from: &str, to: &str) {
    match &mut e.kind {
        ExprKind::Name(n) if n == from => *n = to.to_string(),
        ExprKind::Field { base, .. } => rename(base, from, to),
        ExprKind::Call { callee, args } => {
            rename(callee, from, to);
            for a in args {
                rename(&mut a.value, from, to);
            }
        }
        ExprKind::Index { base, index } => {
            rename(base, from, to);
            rename(index, from, to);
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            rename(lhs, from, to);
            rename(rhs, from, to);
        }
        ExprKind::Neg(x) => rename(x, from, to),
        ExprKind::Range { lo, hi } => {
            rename(lo, from, to);
            rename(hi, from, to);
        }
        ExprKind::Record(fs) => fs.iter_mut().for_each(|(_, x)| rename(x, from, to)),
        ExprKind::List(xs) => xs.iter_mut().for_each(|x| rename(x, from, to)),
        ExprKind::For { lo, hi, body, .. } => [lo, body].into_iter().chain(hi).for_each(|x| rename(x, from, to)),
        _ => {}
    }
}

fn rename_feature(f: &mut Feature, from: &str, to: &str) {
    let clauses = match &mut f.op {
        FeatureOp::Shape { shape, clauses, .. } => {
            rename(shape, from, to);
            clauses
        }
        FeatureOp::Dress { edges, size, clauses, .. } => {
            rename(edges, from, to);
            rename(size, from, to);
            clauses
        }
    };
    for c in clauses {
        if let Some(v) = &mut c.value {
            rename(v, from, to);
        }
    }
}

/// `side(+x)` for a direction along a main axis.
fn side_name(n: Vec3) -> Option<String> {
    [(v3(1.0, 0.0, 0.0), "x"), (v3(0.0, 1.0, 0.0), "y"), (v3(0.0, 0.0, 1.0), "z")]
        .iter()
        .find(|(a, _)| n.dot(*a).abs() > 1.0 - 1e-9)
        .map(|(a, name)| format!("side({}{name})", if n.dot(*a) > 0.0 { "+" } else { "-" }))
}

fn is_side(role: &str) -> bool {
    matches!(role.len(), 8) && role.starts_with("side(") && matches!(&role[5..6], "+" | "-") && matches!(&role[6..7], "x" | "y" | "z")
}

fn move_frame(f: &Frame, by: &Frame) -> Frame {
    Frame { origin: by.to_world(f.origin), x: by.dir_to_world(f.x), y: by.dir_to_world(f.y), z: by.dir_to_world(f.z) }
}

fn move_box(lo: Vec3, hi: Vec3, by: &Frame) -> (Vec3, Vec3) {
    let mut a = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut b = -a;
    for i in 0..8 {
        let p = by.to_world(v3(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }));
        a = v3(a.x.min(p.x), a.y.min(p.y), a.z.min(p.z));
        b = v3(b.x.max(p.x), b.y.max(p.y), b.z.max(p.z));
    }
    (a, b)
}

/// A face as a placement target, moved: its frame square to the moved face as a face's own
/// frame is (`Frame::from_normal`), its extent and outline in that frame.
fn move_place(fp: &FacePlace, by: &Frame) -> FacePlace {
    let old = move_frame(&fp.frame, by);
    let frame = Frame::from_normal(old.origin, old.z);
    let to_new = |p: ploceus_geom::Vec2| {
        let q = frame.to_local(old.to_world(v3(p.x, p.y, 0.0)));
        v2(q.x, q.y)
    };
    let outline = fp.outline.as_ref().map(|o| o.iter().map(|p| to_new(*p)).collect::<Vec<_>>());
    let corners: Vec<ploceus_geom::Vec2> = match &outline {
        Some(o) => o.clone(),
        None => [v2(fp.lo.x, fp.lo.y), v2(fp.hi.x, fp.lo.y), v2(fp.hi.x, fp.hi.y), v2(fp.lo.x, fp.hi.y)].into_iter().map(to_new).collect(),
    };
    let lo = corners.iter().fold(v2(f64::INFINITY, f64::INFINITY), |a, p| v2(a.x.min(p.x), a.y.min(p.y)));
    let hi = corners.iter().fold(v2(f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| v2(a.x.max(p.x), a.y.max(p.y)));
    FacePlace { frame, lo, hi, area: fp.area, outline }
}

/// Move a part built in its own frame to `by`.
pub(crate) fn move_part(pm: &mut PartModel, by: &Frame) {
    if let Some(b) = &pm.body {
        let mut b = b.placed(by);
        // Sides are named by the world direction they face.
        for i in 0..b.faces.len() {
            let roles = std::iter::once(b.faces[i].tag.role.clone()).chain(b.faces[i].merged.iter().map(|t| t.role.clone())).collect::<Vec<_>>();
            if !roles.iter().any(|r| is_side(r)) {
                continue;
            }
            let ploceus_geom::Surface::Plane { frame } = *b.surface_of(ploceus_kernel::FaceId(i as u32)) else { continue };
            let n = if b.faces[i].sense { frame.z } else { -frame.z };
            if let Some(name) = side_name(n) {
                if is_side(&b.faces[i].tag.role) {
                    b.faces[i].tag.role = name.clone();
                }
                for t in &mut b.faces[i].merged {
                    if is_side(&t.role) {
                        t.role = name.clone();
                    }
                }
            }
        }
        pm.body = Some(b);
    }
    for fi in &mut pm.feats {
        for inst in &mut fi.instances {
            inst.frame = move_frame(&inst.frame, by);
            inst.centroid = by.to_world(inst.centroid);
            inst.entry = (by.to_world(inst.entry.0), by.dir_to_world(inst.entry.1));
            for (role, place) in &mut inst.faces {
                if let Some(fp) = place {
                    *fp = move_place(fp, by);
                    if is_side(role)
                        && let Some(n) = side_name(fp.frame.z)
                    {
                        *role = n;
                    }
                }
            }
        }
    }
    for f in &mut pm.features {
        if let Some((lo, hi)) = f.extent {
            f.extent = Some(move_box(lo, hi, by));
        }
    }
    for (_, _, _, frames) in &mut pm.screws {
        for f in frames.iter_mut() {
            *f = move_frame(f, by);
        }
    }
    for t in &mut pm.threads {
        t.origin = by.to_world(t.origin);
        t.ridge = by.to_world(t.ridge);
        t.dir = by.dir_to_world(t.dir);
    }
    pm.last_extent = None;
}

/// Whether the part's first line is from the library.
pub(crate) fn is_std(p: &Part) -> bool {
    p.features.first().is_some_and(|f| matches!(&f.op, FeatureOp::Shape { mode: Mode::Base, shape, .. }
        if matches!(&shape.kind, ExprKind::Call { callee, .. }
            if matches!(&callee.kind, ExprKind::Field { base, .. } if matches!(&base.kind, ExprKind::Name(n) if n == "std")))))
}

/// The catalogue thing a part is, when its first line is one: `m = std.nema17()`, or one of
/// the design's own entries.
pub(crate) fn bought<'a>(ev: &Ev, p: &Part, own: &'a [crate::catalog::Entry]) -> Option<crate::catalog::Item<'a>> {
    let FeatureOp::Shape { mode: Mode::Base, shape, .. } = &p.features.first()?.op else { return None };
    let ExprKind::Call { callee, args } = &shape.kind else { return None };
    let (mut entry, mut size) = match &callee.kind {
        ExprKind::Name(n) => (own.iter().find(|e| e.name == *n), None),
        ExprKind::Field { base, field } if matches!(&base.kind, ExprKind::Name(n) if n == "std") => older(&field.name),
        _ => return None,
    };
    let entry = entry.take()?;
    if size.is_none() {
        size = args.first().filter(|a| a.name.is_none()).and_then(|a| crate::catalog::size_arg(&a.value));
    }
    let mut it = match (&size, entry.sizes.is_empty()) {
        (Some(s), false) => crate::catalog::Item::sized(entry, s)?,
        _ => crate::catalog::Item::only(entry)?,
    };
    it.set(args.iter().filter_map(|a| Some((a.name.as_ref()?.name.clone(), length_of(ev, &a.value)?))));
    Some(it)
}

/// A setting's value, from the design's own sizes if it is written with them.
fn length_of(ev: &Ev, e: &Expr) -> Option<f64> {
    crate::catalog::number(e, &[]).or_else(|| if let Ok(crate::value::Value::Num(v, _)) = ev.eval(e, None, false) { Some(v) } else { None })
}

/// The catalogue entry a library name means, and its size when the name has it:
/// `socket_head_screw_m3` is the older way to write `socket_head_screw(M3)`.
fn older(name: &str) -> (Option<&'static crate::catalog::Entry>, Option<String>) {
    if let Some(e) = crate::catalog::named(name) {
        return (Some(e), None);
    }
    match name.rsplit_once("_m") {
        Some((base, m)) if m.starts_with(|c: char| c.is_ascii_digit()) => (crate::catalog::named(base), Some(format!("M{}", m.replace('_', ".")))),
        _ => (None, None),
    }
}

impl Ev {
    /// A part whose first line is `name = std.<part>(…) [on …] [at …] [spin …]`: build it from
    /// the library, then the part's other lines. None for any other part.
    pub(crate) fn std_part(&mut self, p: &Part) -> Option<PartModel> {
        let first = p.features.first()?;
        let FeatureOp::Shape { mode: Mode::Base, shape, clauses } = &first.op else { return None };
        let ExprKind::Call { callee, args } = &shape.kind else { return None };
        let ExprKind::Field { base, field } = &callee.kind else { return None };
        if !matches!(&base.kind, ExprKind::Name(n) if n == "std") {
            return None;
        }
        let mut pm = PartModel {
            name: p.name.name.clone(),
            reference: p.modifiers.iter().any(|(k, _)| k.name == "reference"),
            fixed: p.modifiers.iter().any(|(k, _)| k.name == "fixed"),
            material: p.modifiers.iter().find(|(k, _)| k.name == "material").and_then(|(_, v)| v.as_ref().map(|v| v.name.clone())), made: crate::material::said(p).0, grain: crate::material::said(p).1, of: p.modifiers.iter().find(|(k, _)| k.name == "material").and_then(|(_, v)| crate::material::settle(&v.as_ref()?.name, crate::material::said(p).0, false)), color: p.modifiers.iter().find(|(k, _)| k.name == "color").and_then(|(_, v)| v.as_ref().map(|v| v.name.clone())), weighs: p.modifiers.iter().find(|(k, _)| k.name == "weighs").and_then(|(_, v)| v.as_ref()?.name.parse().ok()),
            body: None,
            features: Vec::new(),
            feats: Vec::new(),
            failed: Vec::new(),
            screws: Vec::new(),
            last_extent: None,
            last_volume: None,
            added: Vec::new(), trims: Vec::new(), cuts: Vec::new(),
            threads: Vec::new(),
            water: None, settles: None,
            measured: std::sync::OnceLock::new(),
            mechs: Vec::new(),
            marks: Vec::new(),
            moved: Vec::new(),
        };
        let path = format!("{}.{}", p.name.name, first.name.name);
        match self.std_build(p, first, &field.name, field.span, args, clauses, shape.span) {
            Ok(built) => pm = built,
            Err(d) => {
                pm.failed.push(first.name.name.clone());
                let mut d = d;
                d.path = Some(path);
                self.diags.push(d);
                pm.features.push(crate::FeatureReport { name: first.name.name.clone(), summary: format!("std.{}", field.name), status: crate::Status::Failed, volume: None, ms: 0.0, extent: None });
            }
        }
        for f in &p.features[1..] {
            self.run_feature(&mut pm, &p.name.name, f);
        }
        Some(pm)
    }

    #[allow(clippy::too_many_arguments)]
    fn std_build(&mut self, p: &Part, first: &Feature, name: &str, name_span: ploceus_lang::diag::Span, args: &[Arg], clauses: &[Clause], s: ploceus_lang::diag::Span) -> Result<PartModel, Diag> {
        let err = |code: &'static str, msg: String| Diag::error(code, msg, s);
        // The component, and its arguments by name.
        let mut args: Vec<Arg> = args.to_vec();
        // A catalogue entry, in one of its sizes.
        let (entry, mut size) = older(name);
        let c = match entry {
            Some(e) => e.comp(),
            None => match component(name) {
                Some(c) => std::sync::Arc::new(c.clone()),
                None => {
                    let names = part_names();
                    let d = Diag::error("E0582", format!("the standard library has no part `{name}`"), name_span);
                    return Err(match ploceus_lang::diag::suggest(name, names.iter().map(String::as_str)) {
                        Some(x) => d.fix(format!("did you mean `std.{x}`?")),
                        None => {
                            // By a word of its name: `bearing` is `ball_bearing`, `flanged_bearing`, …
                            let word = name.trim_end_matches('s');
                            let mut has: Vec<String> = names.iter().filter(|n| word.len() > 2 && n.split('_').any(|w| w == word)).map(|n| format!("`std.{n}`")).collect();
                            has.sort();
                            let more = if has.len() > 6 { ", …" } else { "" };
                            has.truncate(6);
                            if has.is_empty() {
                                d.fix(format!("`ploceus hardware` lists its parts, `ploceus hardware {name}` those with that word"))
                            } else {
                                d.fix(format!("those with that word: {}{more} (`ploceus hardware {name}` says what each takes)", has.join(", ")))
                            }
                        }
                    });
                }
            },
        };
        if let Some(cat) = crate::catalog::sizes_of(&c) {
            if size.is_none() {
                if let Some(i) = args.iter().position(|a| a.name.is_none()) {
                    size = crate::catalog::size_arg(&args[i].value);
                    if size.is_some() {
                        args.remove(i);
                    }
                } else if let [one] = cat.rows.as_slice() {
                    size = Some(one.size.clone());
                }
            }
            let sizes = || {
                let shown: Vec<&str> = cat.rows.iter().take(40).map(|r| r.size.as_str()).collect();
                format!("its sizes are: {}{}", shown.join(", "), if cat.rows.len() > 40 { ", …" } else { "" })
            };
            let Some(sz) = &size else { return Err(err("E0582", format!("`std.{name}` needs a size")).fix(sizes())) };
            if crate::catalog::row_of(cat, sz).is_none() {
                return Err(Diag::error("E0582", format!("the library has no `{name}` in the size `{sz}`"), s).fix(sizes()));
            }
        }
        let names: Vec<&str> = c.params.iter().map(|(p, _)| p.name.as_str()).collect();
        let mut given: Vec<(String, crate::value::Value)> = Vec::new();
        for (i, a) in args.iter().enumerate() {
            let key = match &a.name {
                Some(k) if names.contains(&k.name.as_str()) => k.name.clone(),
                // (`length: 140` and `height: 20`, as in words.)
                Some(k) if matches!(k.name.as_str(), "length" | "height" | "width") && names.contains(&&k.name[..1]) => k.name[..1].to_string(),
                Some(k) => {
                    let d = Diag::error("E0582", format!("`std.{name}` has no setting `{}`", k.name), k.span);
                    return Err(if names.is_empty() { d.fix(format!("`std.{name}` takes no settings")) } else { d.fix(format!("its settings are: {}", names.join(", "))) });
                }
                None => match names.get(i) {
                    Some(k) => k.to_string(),
                    None => return Err(Diag::error("E0582", format!("`std.{name}` takes {} values", names.len()), a.value.span)),
                },
            };
            let v = match self.eval(&a.value, None, false) {
                Ok(v) => v,
                Err(Fail::D(d)) => return Err(d),
                Err(Fail::Cascade(dep)) => return Err(err("E0583", format!("`{dep}` failed, so this part is not built"))),
            };
            given.push((key, v));
        }
        for (k, def) in &c.params {
            if def.is_none() && !given.iter().any(|(g, _)| *g == k.name) {
                let why = if k.name == "pcb_t" { " (the board's thickness: its drawing does not give it, so measure your board)" } else { "" };
                return Err(err("E0582", format!("`std.{name}` needs `{}`{why}", k.name)).fix(format!("e.g. std.{name}({}: …)", k.name)));
            }
        }

        // Where the first line puts the part: the frame a unit box placed by the same clauses
        // stands in.
        let probe_shape = Expr { kind: ExprKind::Call { callee: Box::new(Expr { kind: ExprKind::Name("box".into()), span: s }), args: ["", "", "h"].iter().map(|k| Arg { name: (!k.is_empty()).then(|| ploceus_lang::ast::Ident { name: k.to_string(), span: s }), value: Expr { kind: ExprKind::Num { value: 1.0, unit: None }, span: s } }).collect() }, span: s };
        let probe = Feature { name: first.name.clone(), op: FeatureOp::Shape { mode: Mode::Base, shape: probe_shape, clauses: clauses.to_vec() }, span: first.span };
        let mut ppm = PartModel { name: p.name.name.clone(), reference: true, fixed: false, material: None, made: None, grain: None, of: None, color: None, weighs: None, body: None, features: Vec::new(), feats: Vec::new(), failed: Vec::new(), screws: Vec::new(), last_extent: None, last_volume: None, added: Vec::new(), trims: Vec::new(), cuts: Vec::new(), threads: Vec::new(), water: None, settles: None, measured: std::sync::OnceLock::new(), mechs: Vec::new(), marks: Vec::new(), moved: Vec::new() };
        let mark = self.diags.len();
        self.run_feature(&mut ppm, &p.name.name, &probe);
        let probe_diags = self.diags.split_off(mark);
        if let Some(d) = probe_diags.into_iter().find(|d| d.severity == Severity::Error) {
            return Err(d);
        }
        let place = match ppm.feats.first().map(|f| f.instances.as_slice()) {
            Some([one]) => one.frame,
            Some(_) => return Err(err("E0582", format!("`std.{name}` is one part: place it at one point")).fix("make a part for each copy")),
            None => return Err(err("E0583", format!("`std.{name}` could not be placed"))),
        };

        // Build the component's lines as a part in the library's frame, its first feature named
        // as the user's line.
        let lib_first = c.features.first().map(|f| f.name.name.clone()).unwrap_or_default();
        let user_first = first.name.name.clone();
        if user_first != lib_first && c.features.iter().any(|f| f.name.name == user_first) {
            let others: Vec<&str> = c.features.iter().skip(1).map(|f| f.name.name.as_str()).collect();
            return Err(Diag::error("E0582", format!("`std.{name}` already has a feature `{user_first}`"), first.name.span).fix(format!("name this line something else, e.g. `{lib_first}`; its features are: {}", others.join(", "))));
        }
        let mut feats: Vec<Feature> = c.features.clone();
        if user_first != lib_first {
            feats[0].name.name = user_first.clone();
            for f in &mut feats {
                rename_feature(f, &lib_first, &user_first);
            }
        }
        let saved = self.vars.clone();
        self.vars.enter();
        for (k, def) in &c.params {
            let v = match given.iter().find(|(g, _)| *g == k.name) {
                Some((_, v)) => v.clone(),
                None => match def.as_ref().map(|d| self.eval(d, None, false)) {
                    Some(Ok(v)) => v,
                    _ => continue,
                },
            };
            self.vars.insert(k.name.clone(), v);
        }
        self.size_values(&c, size.as_deref());
        let mut pm = PartModel { name: p.name.name.clone(), reference: p.modifiers.iter().any(|(k, _)| k.name == "reference"), fixed: p.modifiers.iter().any(|(k, _)| k.name == "fixed"), material: p.modifiers.iter().find(|(k, _)| k.name == "material").and_then(|(_, v)| v.as_ref().map(|v| v.name.clone())), made: crate::material::said(p).0, grain: crate::material::said(p).1, of: p.modifiers.iter().find(|(k, _)| k.name == "material").and_then(|(_, v)| crate::material::settle(&v.as_ref()?.name, crate::material::said(p).0, false)), color: p.modifiers.iter().find(|(k, _)| k.name == "color").and_then(|(_, v)| v.as_ref().map(|v| v.name.clone())), weighs: p.modifiers.iter().find(|(k, _)| k.name == "weighs").and_then(|(_, v)| v.as_ref()?.name.parse().ok()), body: None, features: Vec::new(), feats: Vec::new(), failed: Vec::new(), screws: Vec::new(), last_extent: None, last_volume: None, added: Vec::new(), trims: Vec::new(), cuts: Vec::new(), threads: Vec::new(), water: None, settles: None, measured: std::sync::OnceLock::new(), mechs: Vec::new(), marks: Vec::new(), moved: Vec::new() };
        let mark = self.diags.len();
        for f in &feats {
            self.run_feature(&mut pm, &p.name.name, f);
        }
        self.vars = saved;
        // The library's own notes are about the library, not this design.
        let lib_diags = self.diags.split_off(mark);
        if let Some(d) = lib_diags.iter().find(|d| d.severity == Severity::Error) {
            let at = d.path.clone().unwrap_or_default();
            return Err(err("E0583", format!("`std.{name}` did not build with these settings ({at}: {})", d.message)));
        }
        move_part(&mut pm, &place);
        Ok(pm)
    }
}
