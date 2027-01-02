//! `import("pi4.step")`: solids from a CAD file (every kind of [`ploceus_kernel::read`]: STEP,
//! IGES, BREP, FreeCAD's own, meshes, and with a thickness a DXF outline). The file's
//! coordinates are kept: as a part's first feature it sits where the file puts it; `at`,
//! `spin` and `on` move it like any other shape.
//!
//! A file of several solids (an assembly) is one shape that way. `include "robot.step"` brings
//! it in as parts instead, one named part for each solid: the file stands for the Ploceus
//! design [`as_design`] writes, a `part` with an `import("robot.step", solid: 3)` for each,
//! made or bought and of its material as far as the file tells ([`crate::incoming`]).

use crate::Fail;
use crate::expr::{Args, R};
use crate::freeform::Spec;
use crate::value::{Shape, ShapeKind, Value};
use ploceus_geom::Frame;
use ploceus_kernel::Body;
use ploceus_kernel::read::{Asked, Format};
use ploceus_kernel::step_read::Imported;
use ploceus_lang::Diag;
use ploceus_lang::ast::{Arg, ExprKind, FeatureOp, Part};
use ploceus_lang::diag::Span;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Functions this module evaluates.
pub const NAMES: &[&str] = &["import"];

#[derive(Debug)]
pub struct ImportSpec {
    pub file: String,
    pub body: Arc<Body>,
    /// What the reader mended in the file, one line per kind of repair.
    pub healed: Vec<String>,
}

/// Is this the name of a CAD file Ploceus reads?
pub fn is_cad(file: &str) -> bool {
    Format::of(file).is_some()
}

/// The files only the program they are from reads: their ending, the program, and how it gives
/// out one that Ploceus reads.
const CLOSED: &[(&[&str], &str, &str)] = &[
    (&["sldprt", "sldasm", "slddrw"], "SolidWorks", "File > Save As, type STEP AP214"),
    (&["ipt", "iam"], "Inventor", "File > Export > CAD Format, type STEP"),
    (&["f3d", "f3z"], "Fusion", "File > Export, type STEP"),
    (&["catpart", "catproduct"], "CATIA", "File > Save As, type stp"),
    (&["prt", "asm"], "Creo or NX", "File > Save a Copy (Creo) or File > Export > STEP (NX)"),
    (&["par", "psm"], "Solid Edge", "File > Save As, type STEP"),
    (&["3dm"], "Rhino", "File > Export Selected, type STEP"),
    (&["skp"], "SketchUp", "File > Export > 3D Model, type STL"),
    (&["x_t", "x_b", "xmt_txt"], "Parasolid", "open it in the program it is from and export it as STEP"),
    (&["sat", "sab"], "ACIS", "open it in the program it is from and export it as STEP"),
    (&["jt"], "JT", "open it in the program it is from and export it as STEP"),
    (&["dwg"], "AutoCAD", "File > Save As, type DXF for an outline, or File > Export for a solid"),
    (&["blend"], "Blender", "File > Export > STL"),
    (&["scad"], "OpenSCAD", "File > Export > Export as STL"),
    (&["glb", "gltf", "fbx", "dae", "vrml", "wrl"], "a drawing program", "export it as STL or 3MF"),
];

/// How to get a file Ploceus reads out of the program that made this one.
pub fn closed(file: &str) -> Option<(&'static str, &'static str)> {
    let end = file.rsplit_once('.')?.1.to_ascii_lowercase();
    CLOSED.iter().find(|c| c.0.contains(&end.as_str())).map(|c| (c.1, c.2))
}

/// Why a CAD file was not read: an error's code, words and fix.
#[derive(Clone, Debug)]
pub struct Unread {
    pub code: &'static str,
    pub message: String,
    pub fix: Option<String>,
    fault: Option<ploceus_kernel::KernelError>,
}

impl Unread {
    /// The error, about the file as `file`, at `span`.
    pub(crate) fn diag(&self, file: &str, span: Span) -> Diag {
        let mut d = Diag::error(self.code, if self.fault.is_some() { format!("\"{file}\": {}", self.message) } else { format!("cannot read \"{file}\": {}", self.message) }, span);
        if let Some(e) = &self.fault {
            d = crate::part::with_fault(d, e);
        }
        match &self.fix {
            Some(h) => d.fix(h.clone()),
            None => d,
        }
    }
}

type Read = Result<Arc<Imported>, Unread>;
/// A file read before: where it is, its size and time, and what it was asked as.
type Stamp = (PathBuf, u64, Option<std::time::SystemTime>, Asked);

/// Read a CAD file. The last few are kept: every part of an assembly reads the same file.
pub fn read(path: &Path) -> Read {
    read_as(path, Asked::default())
}

/// [`read`], with what the file itself does not say: a mesh's unit, an outline's thickness.
pub fn read_as(path: &Path, asked: Asked) -> Read {
    // (A design may be put together from a dozen of them.)
    const KEPT: usize = 16;
    static FILES: Mutex<Vec<(Stamp, Arc<OnceLock<Read>>)>> = Mutex::new(Vec::new());
    let unread = |e: std::io::Error| Unread {
        code: "E0610",
        message: if e.kind() == std::io::ErrorKind::NotFound { "no such file".to_string() } else { e.to_string() },
        fix: Some("the path is relative to the design's folder".into()),
        fault: None,
    };
    let m = std::fs::metadata(path).map_err(unread)?;
    let stamp: Stamp = (std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()), m.len(), m.modified().ok(), asked);
    // Read once, however many parts ask at the same time.
    let slot = {
        let mut files = FILES.lock().unwrap_or_else(|e| e.into_inner());
        let slot = match files.iter().position(|(s, _)| *s == stamp) {
            Some(i) => files.remove(i).1,
            None => Arc::new(OnceLock::new()),
        };
        files.push((stamp, slot.clone()));
        if files.len() > KEPT {
            files.remove(0);
        }
        slot
    };
    let got = slot.get_or_init(|| {
        let bytes = std::fs::read(path).map_err(unread)?;
        let kind = Format::of(&path.to_string_lossy()).unwrap_or(Format::Step);
        ploceus_kernel::read::read(kind, &bytes, &asked).map(Arc::new).map_err(|e| {
            use ploceus_kernel::FaultKind as K;
            Unread {
                code: match e.fault.kind {
                    K::Unreadable => "E0610",
                    K::Unsupported => "E0611",
                    K::NoSolids => "E0612",
                    _ => "E0613",
                },
                message: e.message.clone(),
                fix: e.hint.clone().map(Into::into),
                fault: Some(e),
            }
        })
    });
    // Not kept: a file that could not be opened (it may be let be read later, with the same
    // size and time), or one that the build's time ran out on.
    if got.as_ref().is_err_and(|e| e.fault.is_none()) || got.is_err() && ploceus_kernel::budget::spent() {
        FILES.lock().unwrap_or_else(|e| e.into_inner()).retain(|(_, s)| !Arc::ptr_eq(s, &slot));
    }
    got.clone()
}

pub(crate) fn hex(c: [f64; 3]) -> String {
    let h = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", h(c[0]), h(c[1]), h(c[2]))
}

/// A name exporters fill in by themselves, which says nothing about the part.
pub(crate) fn filler(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    n.is_empty() || n == "none" || n == "unknown" || n.contains("translator")
}

/// A name from the file as a part's name: `M4 x 12 Bolt` is `m4_x_12_bolt`.
pub(crate) fn identifier(name: &str) -> String {
    let mut out = String::new();
    for c in crate::incoming::plain(name).chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
        if out.len() >= 40 {
            break;
        }
    }
    let out = out.trim_end_matches('_').to_string();
    if out.starts_with(|c: char| c.is_ascii_digit()) { format!("part_{out}") } else { out }
}

/// Can a part have this name (it is not a word of the language there)?
fn allowed(name: &str) -> bool {
    let (f, d) = ploceus_lang::parser::parse_at(&format!("part {name} {{\n  body = box(1, 1, 1)\n}}\n"), 0);
    d.is_empty() && f.items.len() == 1 && ploceus_lang::resolve::resolve_with(&f, &Default::default()).is_empty()
}

/// The parts' names, one for each solid: what the file calls it, and copies (or parts of the
/// same name) numbered. A solid with no name of its own is named after the file.
pub fn part_names(imp: &Imported, stem: &str) -> Vec<String> {
    let own: Vec<String> = imp
        .parts
        .iter()
        .map(|p| {
            let n = if filler(&p.name) { String::new() } else { identifier(&p.name) };
            let n = if n.is_empty() { identifier(stem) } else { n };
            match n.as_str() {
                "" => "solid".to_string(),
                n if allowed(n) => n.to_string(),
                n => format!("{n}_part"),
            }
        })
        .collect();
    let mut taken: HashSet<String> = own.iter().filter(|n| own.iter().filter(|m| m == n).count() == 1).cloned().collect();
    let mut next: HashMap<&str, usize> = HashMap::new();
    own.iter()
        .map(|n| {
            if own.iter().filter(|m| *m == n).count() == 1 {
                return n.clone();
            }
            loop {
                let k = next.entry(n).or_insert(0);
                *k += 1;
                let name = format!("{n}_{k}");
                if taken.insert(name.clone()) {
                    return name;
                }
            }
        })
        .collect()
}

/// The design a CAD file stands for: one part for each of its solids, where the file puts
/// it, named and coloured as the file has it. `file` is how the parts name the file (next to
/// them); `stem` names solids the file does not.
pub fn as_design(imp: &Arc<Imported>, file: &str, stem: &str) -> String {
    let mut all = crate::incoming::Incoming::default();
    all.take(imp.clone(), file, stem, Asked::default());
    all.text()
}

/// E0613, for a file taken whole of which a solid could not be read: never the rest of it as if
/// it were all.
fn missing(file: &str, imp: &Imported, span: Span) -> Option<Diag> {
    let s = imp.skipped.first()?;
    let more = if imp.skipped.len() > 1 { format!(" (and {} more)", imp.skipped.len() - 1) } else { String::new() };
    let d = Diag::error("E0613", format!("\"{file}\": {} could not be read{more}: {}", called(s), s.why.message), span);
    Some(crate::part::with_fault(d, &s.why).fix(format!("`include \"{file}\"` brings in the solids that could be, or export that one again")))
}

fn called(s: &ploceus_kernel::step_read::Skipped) -> String {
    if filler(&s.name) { format!("solid {}", s.number) } else { format!("solid {} (\"{}\")", s.number, s.name.trim()) }
}

/// W0615, for an included file: each solid that is not among its parts, and why.
pub(crate) fn left_out(file: &str, path: &Path, span: Span) -> Vec<Diag> {
    let Ok(imp) = read(path) else { return vec![] };
    imp.skipped.iter().map(|s| {
        Diag::warning("W0615", format!("\"{file}\": {} is left out: {}", called(s), s.why.message), span)
            .fix(s.why.hint.clone().map_or("export it again from its CAD program, or model it here".to_string(), Into::into))
    }).collect()
}

/// `import("file.step")`, the path relative to the design's folder; with `solid: 3`, one of
/// its solids; `scale: 25.4` for a mesh drawn in inches, `h: 3` for a flat outline.
pub(crate) fn call(base_dir: Option<&Path>, a: &mut Args, s: Span) -> R<Value> {
    let (file, fs) = match a.take(Some("file"), Some(0)) {
        Some((Value::Str(f), fs)) => (f, fs),
        Some((v, vs)) => return Err(Fail::D(Diag::error("E0610", format!("`import` takes a file name in quotes, got {}", v.describe()), vs).fix("e.g. import(\"pi4.step\"), next to the design"))),
        None => return Err(Fail::D(Diag::error("E0610", "`import` needs a file", s).fix("e.g. import(\"pi4.step\"), next to the design"))),
    };
    let solid = a.take(Some("solid"), None);
    let mut above = |name: &str| match a.take(Some(name), None) {
        None => Ok(None),
        Some((Value::Num(x, _), vs)) if x > 0.0 && x.is_finite() => Ok(Some((x, vs))),
        Some((v, vs)) => Err(Fail::D(Diag::error("E0610", format!("`{name}:` is a number above 0, got {}", v.describe()), vs))),
    };
    let (scale, h) = (above("scale")?, above("h")?);
    a.finish(&["file", "solid", "scale", "h"])?;
    let Some(kind) = Format::of(&file) else {
        let d = match closed(&file) {
            Some((program, how)) => Diag::error("E0610", format!("\"{file}\" is {program}'s own kind of file, which only it reads"), fs).fix(format!("export it as STEP there ({how})")),
            None => Diag::error("E0610", format!("\"{file}\" is not a kind of file Ploceus imports"), fs).fix("STEP is best (.step, .stp); also .igs, .brep, .FCStd, .stl, .3mf, .obj, .ply, .amf, and .dxf with a thickness"),
        };
        return Err(Fail::D(d));
    };
    if let Some((_, vs)) = scale.filter(|_| !kind.unitless()) {
        return Err(Fail::D(Diag::error("E0610", format!("a {} file says its own unit: `scale:` is for meshes that do not (.stl, .obj, .ply)", kind.name()), vs).fix("leave `scale:` out")));
    }
    if let Some((_, vs)) = h.filter(|_| !kind.is_flat()) {
        return Err(Fail::D(Diag::error("E0610", format!("a {} file has its own depth: `h:` is for a flat outline (.dxf)", kind.name()), vs).fix("leave `h:` out")));
    }
    let asked = Asked { unit: scale.map(|x| x.0), thick: h.map(|x| x.0) };
    let path = base_dir.map_or_else(|| PathBuf::from(&file), |d| d.join(&file));
    let imp = read_as(&path, asked).map_err(|e| Fail::D(e.diag(&file, fs)))?;
    if let Some((v, vs)) = solid {
        let n = imp.parts.len() + imp.skipped.len();
        let asked = if let Value::Num(x, None) = &v { x.to_string() } else { v.describe() };
        let number = if let Value::Num(x, None) = v && x.fract() == 0.0 && x >= 1.0 { x as usize } else { 0 };
        if let Some(s) = imp.skipped.iter().find(|s| s.number == number) {
            let d = Diag::error("E0613", format!("\"{file}\": {} could not be read: {}", called(s), s.why.message), vs);
            let d = crate::part::with_fault(d, &s.why);
            return Err(Fail::D(match &s.why.hint { Some(h) => d.fix(h.clone()), None => d }));
        }
        let Some(p) = imp.parts.iter().enumerate().find(|(i, p)| if p.number > 0 { p.number == number } else { i + 1 == number }).map(|x| x.1) else {
            let which = if n == 1 { "it has one, `solid: 1`".to_string() } else { format!("they are numbered 1 to {n}") };
            return Err(Fail::D(Diag::error("E0614", format!("\"{file}\" has no solid {asked}: {which}"), vs).fix(format!("`include \"{file}\"` brings in every solid as a part of its own"))));
        };
        let name = if filler(&p.name) { String::new() } else { format!(": {}", p.name.trim()) };
        let colour = p.colour.map(|c| format!(", colour {}", hex(c))).unwrap_or_default();
        let desc = format!("import \"{file}\" (solid {number} of {n}, {} faces{name}{colour})", p.body.faces.len());
        let spec = ImportSpec { file, body: Arc::new(p.body.clone()), healed: p.healed.clone() };
        return Ok(Value::Shape(Box::new(Shape { kind: ShapeKind::Freeform(Arc::new(Spec::Import(Arc::new(spec)))), h: None, desc, was: None })));
    }
    if let Some(d) = missing(&file, &imp, fs) {
        return Err(Fail::D(d));
    }
    // The products' names, leaving out the ones exporters fill in by themselves.
    let mut names: Vec<&str> = imp.names.iter().map(|n| n.trim()).filter(|n| !filler(n)).collect();
    names.dedup();
    let more = names.len().saturating_sub(3);
    names.truncate(3);
    let names = if names.is_empty() { String::new() } else { format!(": {}{}", names.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() }) };
    // The file's colour, when every solid has the same one.
    let colour = match imp.colours.first() {
        Some(Some(c)) if imp.colours.iter().all(|x| x == &Some(*c)) => format!(", colour {}", hex(*c)),
        _ => String::new(),
    };
    let desc = format!(
        "import \"{file}\" ({} solid{}, {} faces{names}{colour})",
        imp.solids,
        if imp.solids == 1 { "" } else { "s" },
        imp.body.faces.len()
    );
    let spec = ImportSpec { file, body: Arc::new(imp.body.clone()), healed: imp.healed.clone() };
    Ok(Value::Shape(Box::new(Shape { kind: ShapeKind::Freeform(Arc::new(Spec::Import(Arc::new(spec)))), h: None, desc, was: None })))
}

/// The CAD file a part is all of (`body = import("robot.step", solid: 3)`), as written: none
/// when the design puts it elsewhere, or cuts it or adds to it.
pub(crate) fn file_of(p: &Part) -> Option<&str> {
    let [f] = p.features.as_slice() else { return None };
    if matches!(&f.op, FeatureOp::Shape { clauses, .. } if !clauses.is_empty()) {
        return None;
    }
    taken(&f.op)
}

/// The CAD file a feature line takes its shape from, wherever it puts it.
fn taken(op: &FeatureOp) -> Option<&str> {
    let FeatureOp::Shape { shape, .. } = op else { return None };
    let ExprKind::Call { callee, args } = &shape.kind else { return None };
    if !matches!(&callee.kind, ExprKind::Name(n) if n == "import") {
        return None;
    }
    args.iter().find_map(|a| if let ExprKind::Str(f) = &a.value.kind { Some(f.as_str()) } else { None })
}

/// What was mended in the CAD files of a design that leaves their shapes as they are.
pub(crate) fn mended(file: &ploceus_lang::ast::File, dir: Option<&Path>) -> Option<crate::Note> {
    let names: std::collections::BTreeSet<&str> = file.items.iter().filter_map(|i| if let ploceus_lang::ast::Item::Part(p) = i { Some(p) } else { None }).flat_map(|p| p.features.iter().filter_map(|f| taken(&f.op))).filter(|f| Format::of(f).is_some_and(|k| !k.is_mesh() && !k.is_flat())).collect();
    let said: Vec<String> = names.into_iter().filter_map(|f| {
        let imp = read(&dir.map_or_else(|| PathBuf::from(f), |d| d.join(f))).ok()?;
        let l: Vec<&str> = imp.healed.iter().map(String::as_str).filter(|h| ploceus_kernel::step_heal::same_shape(h)).collect();
        (!l.is_empty()).then(|| format!("\"{f}\": {}", l.join("; ")))
    }).collect();
    (!said.is_empty()).then(|| crate::Note::new("N0314", format!("imported, its shapes as they are in the file: {}", said.join(". "))))
}

/// The CAD file of several solids a feature line takes whole (`import("robot.step")`), if it
/// is one, as written.
pub(crate) fn whole_file<'a>(op: &'a FeatureOp, dir: Option<&Path>) -> Option<&'a str> {
    let FeatureOp::Shape { shape, .. } = op else { return None };
    let ExprKind::Call { callee, args } = &shape.kind else { return None };
    let ([Arg { value, .. }], true) = (args.as_slice(), matches!(&callee.kind, ExprKind::Name(n) if n == "import")) else { return None };
    let ExprKind::Str(file) = &value.kind else { return None };
    let path = dir.map_or_else(|| PathBuf::from(file), |d| d.join(file));
    (read(&path).ok()?.parts.len() > 1).then_some(file)
}

/// The solids in the file's coordinates, faces named `face(1)`, `face(2)`, … of the
/// feature. A cut's frame is turned over about its x axis: turned back here, so an import
/// cuts where it would stand.
pub(crate) fn build(t: &ImportSpec, feature: &str, cutting: bool) -> R<Body> {
    let mut b = if cutting { t.body.placed(&Frame::WORLD.flipped()) } else { (*t.body).clone() };
    b.rename(|t| t.feature = feature.to_string());
    Ok(b)
}

/// W0614, given when the feature is built: what the reader mended in the file (joined gaps,
/// faces turned over, splines refitted, faces split), so nothing is changed silently.
pub(crate) fn notes(sh: &crate::value::Shape, path: &str, span: Span) -> Vec<Diag> {
    let ShapeKind::Freeform(spec) = &sh.kind else { return Vec::new() };
    let Spec::Import(t) = spec.as_ref() else { return Vec::new() };
    // (What changes nothing of the shape is said in a note, N0314.)
    let may: Vec<&str> = t.healed.iter().map(String::as_str).filter(|h| !ploceus_kernel::step_heal::same_shape(h)).collect();
    if may.is_empty() {
        return Vec::new();
    }
    vec![
        Diag::warning("W0614", format!("\"{}\" needed mending on the way in: {}", t.file, may.join("; ")), span)
            .path(path.to_string())
            .fix("nothing to change if the part measures right (`ploceus build`); for an exact copy, export it again from its CAD program as a solid (STEP AP214 or AP242)"),
    ]
}
