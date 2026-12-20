//! `import("pi4.step")`: solids from a STEP file (AP203, AP214, AP242), mostly as reference
//! parts (a board, a phone, a motor) to fit around and check clearances against. The file's
//! coordinates are kept: as a part's first feature it sits where the file puts it; `at`,
//! `spin` and `on` move it like any other shape.

use crate::Fail;
use crate::expr::{Args, R};
use crate::freeform::Spec;
use crate::value::{Shape, ShapeKind, Value};
use panda_geom::Frame;
use panda_kernel::Body;
use panda_lang::Diag;
use panda_lang::diag::Span;
use std::sync::Arc;

/// Functions this module evaluates.
pub const NAMES: &[&str] = &["import"];

#[derive(Debug)]
pub struct ImportSpec {
    pub file: String,
    pub body: Arc<Body>,
    /// What the reader mended in the file, one line per kind of repair.
    pub healed: Vec<String>,
}

/// `import("file.step")`, the path relative to the design's folder.
pub(crate) fn call(base_dir: Option<&std::path::Path>, a: &mut Args, s: Span) -> R<Value> {
    let (file, fs) = match a.take(Some("file"), Some(0)) {
        Some((Value::Str(f), fs)) => (f, fs),
        Some((v, vs)) => return Err(Fail::D(Diag::error("E0610", format!("`import` takes a file name in quotes, got {}", v.describe()), vs).fix("e.g. import(\"pi4.step\"), next to the design"))),
        None => return Err(Fail::D(Diag::error("E0610", "`import` needs a file", s).fix("e.g. import(\"pi4.step\"), next to the design"))),
    };
    a.finish(&["file"])?;
    let lower = file.to_ascii_lowercase();
    if !(lower.ends_with(".step") || lower.ends_with(".stp")) {
        return Err(Fail::D(Diag::error("E0610", format!("Panda imports STEP files (.step, .stp), not \"{file}\""), fs).fix("export the part from its CAD program as STEP (AP214 or AP242)")));
    }
    let path = match base_dir {
        Some(d) => d.join(&file),
        None => std::path::PathBuf::from(&file),
    };
    let bytes = std::fs::read(&path).map_err(|e| {
        let why = if e.kind() == std::io::ErrorKind::NotFound { "no such file".to_string() } else { e.to_string() };
        Fail::D(Diag::error("E0610", format!("cannot read \"{file}\": {why}"), fs).fix("the path is relative to the design's folder"))
    })?;
    let text = String::from_utf8_lossy(&bytes);
    let imp = panda_kernel::step_read::read_step(&text).map_err(|e| {
        let code = if e.message.starts_with("cannot read") || e.message.starts_with("this is not") {
            "E0610"
        } else if e.message.contains("cannot read yet") || e.message.contains("Panda reads") || e.message.contains("no spline of degree") {
            "E0611"
        } else if e.message.contains("no solids") || e.message.contains("only surfaces") {
            "E0612"
        } else {
            "E0613"
        };
        let d = Diag::error(code, format!("\"{file}\": {}", e.message), fs);
        Fail::D(match e.hint {
            Some(h) => d.fix(h),
            None => d,
        })
    })?;
    // The products' names, leaving out the ones exporters fill in by themselves.
    let mut names: Vec<&str> = imp.names.iter().map(|n| n.trim()).filter(|n| !n.is_empty() && !n.to_ascii_lowercase().contains("translator")).collect();
    names.dedup();
    let more = names.len().saturating_sub(3);
    names.truncate(3);
    let names = if names.is_empty() { String::new() } else { format!(": {}{}", names.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() }) };
    // The file's colour, when every solid has the same one.
    let colour = match imp.colours.first() {
        Some(Some(c)) if imp.colours.iter().all(|x| x == &Some(*c)) => {
            let h = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
            format!(", colour #{:02x}{:02x}{:02x}", h(c[0]), h(c[1]), h(c[2]))
        }
        _ => String::new(),
    };
    let desc = format!(
        "import \"{file}\" ({} solid{}, {} faces{names}{colour})",
        imp.solids,
        if imp.solids == 1 { "" } else { "s" },
        imp.body.faces.len()
    );
    let spec = ImportSpec { file, body: Arc::new(imp.body), healed: imp.healed };
    Ok(Value::Shape(Box::new(Shape { kind: ShapeKind::Freeform(Arc::new(Spec::Import(Arc::new(spec)))), h: None, desc })))
}

/// The solids in the file's coordinates, faces named `face(1)`, `face(2)`, … of the
/// feature. A cut's frame is turned over about its x axis: turned back here, so an import
/// cuts where it would stand.
pub(crate) fn build(t: &ImportSpec, feature: &str, cutting: bool) -> R<Body> {
    let mut b = if cutting { t.body.placed(&Frame::WORLD.flipped()) } else { (*t.body).clone() };
    for f in &mut b.faces {
        f.tag.feature = feature.to_string();
    }
    Ok(b)
}

/// W0614, given when the feature is built: what the reader mended in the file (joined gaps,
/// faces turned over, splines refitted, faces split), so nothing is changed silently.
pub(crate) fn notes(sh: &crate::value::Shape, path: &str, span: Span) -> Vec<Diag> {
    let ShapeKind::Freeform(spec) = &sh.kind else { return Vec::new() };
    let Spec::Import(t) = spec.as_ref() else { return Vec::new() };
    if t.healed.is_empty() {
        return Vec::new();
    }
    vec![
        Diag::warning("W0614", format!("\"{}\" needed mending on the way in: {}", t.file, t.healed.join("; ")), span)
            .path(path.to_string())
            .fix("nothing to change if the part measures right (`panda inspect`); for an exact copy, export it again from its CAD program as a solid (STEP AP214 or AP242)"),
    ]
}
