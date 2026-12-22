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

/// The library's source files, in the order they are read.
pub const SOURCES: &[(&str, &str)] = &[
    ("std/boards.weave", include_str!("../std/boards.weave")),
    ("std/parts.weave", include_str!("../std/parts.weave")),
    ("std/fasteners.weave", include_str!("../std/fasteners.weave")),
    ("std/connectors.weave", include_str!("../std/connectors.weave")),
    ("std/devices.weave", include_str!("../std/devices.weave")),
];

/// Parts made by size: `std.hex_nut(M3)` is the component `hex_nut_m3`.
const SIZED: &[&str] = &["socket_head_screw", "button_head_screw", "hex_nut"];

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
        Library { files, diags }
    })
}

/// Problems in the library's own text, rendered (empty when it reads cleanly).
pub fn library_diags() -> Vec<String> {
    library().diags.clone()
}

/// Every part in the library, by the name `std.<name>` takes.
pub fn part_names() -> Vec<String> {
    library().files.iter().flat_map(|f| f.items.iter()).filter_map(|i| if let Item::Component(c) = i { Some(c.name.name.clone()) } else { None }).collect()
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
        ExprKind::For { lo, hi, body, .. } => [lo, hi, body].into_iter().for_each(|x| rename(x, from, to)),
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
            material: p.modifiers.iter().find(|(k, _)| k.name == "material").and_then(|(_, v)| v.as_ref().map(|v| v.name.clone())), color: p.modifiers.iter().find(|(k, _)| k.name == "color").and_then(|(_, v)| v.as_ref().map(|v| v.name.clone())),
            body: None,
            features: Vec::new(),
            feats: Vec::new(),
            failed: Vec::new(),
            screws: Vec::new(),
            last_extent: None,
            last_volume: None,
            added: Vec::new(),
            threads: Vec::new(),
            water: None, settles: None,
            measured: std::sync::OnceLock::new(),
            mechs: Vec::new(),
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
        let comp_name = if SIZED.contains(&name) {
            let size = args.iter().position(|a| a.name.is_none()).and_then(|i| match &args[i].value.kind {
                ExprKind::Name(w) => Some((i, w.clone())),
                ExprKind::Words(ws) if ws.len() == 1 => Some((i, ws[0].clone())),
                _ => None,
            });
            let Some((i, size)) = size else {
                return Err(err("E0582", format!("`std.{name}` needs a size")).fix(format!("e.g. std.{name}(M3{})", if name.ends_with("screw") { ", l: 12" } else { "" })));
            };
            args.remove(i);
            format!("{name}_{}", size.to_lowercase().replace('.', "_"))
        } else {
            name.to_string()
        };
        let Some(c) = component(&comp_name) else {
            if let Some(base) = SIZED.iter().find(|b| comp_name.starts_with(&format!("{b}_"))) {
                let sizes: Vec<String> = part_names().iter().filter_map(|n| n.strip_prefix(&format!("{base}_")).map(|x| x.to_uppercase().replace('_', "."))).collect();
                return Err(Diag::error("E0582", format!("the library has no `{base}` in that size"), s).fix(format!("its sizes are: {}", sizes.join(", "))));
            }
            let names = part_names();
            let d = Diag::error("E0582", format!("the standard library has no part `{name}`"), name_span);
            let short: Vec<String> = names.iter().filter(|n| !SIZED.iter().any(|b| n.starts_with(&format!("{b}_")))).cloned().chain(SIZED.iter().map(|b| b.to_string())).collect();
            return Err(match ploceus_lang::diag::suggest(name, short.iter().map(String::as_str)) {
                Some(x) => d.fix(format!("did you mean `std.{x}`?")),
                None => d.fix(format!("its parts are: {}", short.join(", "))),
            });
        };
        let names: Vec<&str> = c.params.iter().map(|(p, _)| p.name.as_str()).collect();
        let mut given: Vec<(String, crate::value::Value)> = Vec::new();
        for (i, a) in args.iter().enumerate() {
            let key = match &a.name {
                Some(k) if names.contains(&k.name.as_str()) => k.name.clone(),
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
        let mut ppm = PartModel { name: p.name.name.clone(), reference: true, fixed: false, material: None, color: None, body: None, features: Vec::new(), feats: Vec::new(), failed: Vec::new(), screws: Vec::new(), last_extent: None, last_volume: None, added: Vec::new(), threads: Vec::new(), water: None, settles: None, measured: std::sync::OnceLock::new(), mechs: Vec::new() };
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
        for file in &library().files {
            for item in &file.items {
                if let Item::Let { name, value, .. } = item
                    && let Ok(v) = self.eval(value, None, false)
                {
                    self.vars.insert(name.name.clone(), v);
                }
            }
        }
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
        let mut pm = PartModel { name: p.name.name.clone(), reference: p.modifiers.iter().any(|(k, _)| k.name == "reference"), fixed: p.modifiers.iter().any(|(k, _)| k.name == "fixed"), material: p.modifiers.iter().find(|(k, _)| k.name == "material").and_then(|(_, v)| v.as_ref().map(|v| v.name.clone())), color: p.modifiers.iter().find(|(k, _)| k.name == "color").and_then(|(_, v)| v.as_ref().map(|v| v.name.clone())), body: None, features: Vec::new(), feats: Vec::new(), failed: Vec::new(), screws: Vec::new(), last_extent: None, last_volume: None, added: Vec::new(), threads: Vec::new(), water: None, settles: None, measured: std::sync::OnceLock::new(), mechs: Vec::new() };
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
