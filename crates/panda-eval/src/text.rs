//! `text("PANDA", size: 8, h: 1)`: a line of lettering, added (embossed) or cut (engraved)
//! on a flat face. The glyphs are exact: straight pieces stay lines and the font's curves
//! become exact splines (see `panda_kernel::text`).

use crate::Fail;
use crate::expr::{Args, R};
use crate::freeform::Spec;
use crate::value::{Shape, ShapeKind, Value};
use panda_geom::Frame;
use panda_kernel::text::{Align, TextOutline, TextStyle};
use panda_kernel::{Body, ExtrudeNames};
use panda_lang::Diag;
use panda_lang::diag::Span;
use panda_lang::units::trim;
use std::sync::Arc;

/// Functions this module evaluates.
pub const NAMES: &[&str] = &["text"];

/// The narrowest stroke or gap a 0.4 mm nozzle prints: two lines.
/// (The default: the check reads the printer, `printer::current().min_wall()`.)
#[allow(dead_code)]
pub const MIN_STROKE: f64 = 0.8;

/// How far an engraving's cutter starts above the face, so nothing is left standing on it.
const LIFT: f64 = 0.5;

#[derive(Debug)]
pub struct TextSpec {
    pub text: String,
    pub outline: TextOutline,
    pub size: f64,
    pub bold: bool,
}

fn err(code: &'static str, msg: impl Into<String>, span: Span) -> Fail {
    Fail::D(Diag::error(code, msg, span))
}

/// `text("LABEL", size: 8, h: 1, align: left, spacing: 0.5, bold: true, font: "my.ttf")`.
pub(crate) fn call(base_dir: Option<&std::path::Path>, a: &mut Args, s: Span) -> R<Value> {
    let words = match a.take(Some("text"), Some(0)) {
        Some((Value::Str(t), _)) => t,
        Some((v, vs)) => return Err(Fail::D(Diag::error("E0600", format!("`text` takes the words in quotes, got {}", v.describe()), vs).fix("e.g. text(\"PANDA\", size: 8, h: 1)"))),
        None => return Err(Fail::D(Diag::error("E0600", "`text` needs the words to write", s).fix("e.g. text(\"PANDA\", size: 8, h: 1)"))),
    };
    let size = a.len("size", Some(1))?.ok_or_else(|| Fail::D(Diag::error("E0600", "`text` needs `size`: the height of its capitals", s).fix("e.g. text(\"PANDA\", size: 8, h: 1)")))?;
    let h = a.len("h", None)?;
    let spacing = a.len("spacing", None)?.unwrap_or(0.0);
    let align = match a.take(Some("align"), None) {
        None => Align::Center,
        Some((v, vs)) => {
            let w = match &v {
                Value::Words(w) if w.len() == 1 => w[0].clone(),
                Value::Str(w) => w.clone(),
                _ => String::new(),
            };
            match w.as_str() {
                "left" => Align::Left,
                "center" | "centre" | "middle" => Align::Center,
                "right" => Align::Right,
                _ => return Err(Fail::D(Diag::error("E0600", format!("`align` is left, center or right, got {}", v.describe()), vs).fix("e.g. align: left: the text starts at its point"))),
            }
        }
    };
    let bold = match a.take(Some("bold"), None) {
        None => false,
        Some((Value::Bool(b), _)) => b,
        Some((v, vs)) => return Err(err("E0600", format!("`bold` is true or false, got {}", v.describe()), vs)),
    };
    let font = match a.take(Some("font"), None) {
        None => None,
        Some((Value::Str(f), fs)) => Some((f, fs)),
        Some((Value::Words(w), fs)) if w.len() == 1 => Some((w[0].clone(), fs)),
        Some((v, vs)) => return Err(Fail::D(Diag::error("E0600", format!("`font` is a font file in quotes, got {}", v.describe()), vs).fix("e.g. font: \"fonts/Inter-Bold.ttf\", next to the design; Figtree is built in"))),
    };
    a.finish(&["text", "size", "h", "depth", "spacing", "align", "bold", "font"])?;
    if !(size > 0.0) {
        return Err(err("E0600", "the text `size` must be positive", s));
    }
    if words.trim().is_empty() {
        return Err(err("E0600", "the text is empty", s));
    }
    if words.contains('\n') {
        return Err(Fail::D(Diag::error("E0600", "`text` writes one line", s).fix("write each line as its own feature, one below the other")));
    }
    let data: std::borrow::Cow<[u8]> = match &font {
        None => panda_kernel::text::bundled(bold).into(),
        Some((f, _)) if f.eq_ignore_ascii_case("figtree") => panda_kernel::text::bundled(bold).into(),
        Some((f, fs)) => {
            let p = match base_dir {
                Some(d) => d.join(f),
                None => std::path::PathBuf::from(f),
            };
            std::fs::read(&p).map_err(|e| Fail::D(Diag::error("E0600", format!("cannot read the font \"{f}\": {e}"), *fs).fix("give a TrueType (.ttf) file next to the design, or leave out `font` for the built-in Figtree")))?.into()
        }
    };
    let style = TextStyle { size, spacing, align };
    let outline = panda_kernel::text::outline(&data, &words, &style)
        .map_err(|m| Fail::D(Diag::error("E0600", m, font.as_ref().map_or(s, |f| f.1)).fix("use a TrueType (.ttf) font with outlines (not a bitmap or CFF .otf font)")))?;
    if outline.profiles.is_empty() {
        return Err(Fail::D(Diag::error("E0600", "none of the characters are in the font", s).fix("write letters, digits and common punctuation")));
    }
    let desc = format!(
        "text \"{}\" size {}{}{}",
        words,
        trim(size),
        if bold { " bold" } else { "" },
        h.map(|h| format!(" h{}", trim(h))).unwrap_or_default()
    );
    let spec = TextSpec { text: words, outline, size, bold };
    Ok(Value::Shape(Box::new(Shape { kind: ShapeKind::Freeform(Arc::new(Spec::Text(Arc::new(spec)))), h, desc })))
}

/// The lettering in its own frame: z = 0 on the face. Added, it stands up to `h`; cut, it
/// reaches `h` into the face from a little above it, turned over to suit the placement
/// (a cutter's frame is turned over about its x axis).
pub(crate) fn build(t: &TextSpec, h: Option<f64>, feature: &str, cutting: bool, span: Span) -> R<Body> {
    let Some(h) = h.filter(|h| *h > 0.0) else {
        return Err(Fail::D(if cutting {
            Diag::error("E0600", "how deep? engraved text needs `depth:`", span).fix("e.g. text(\"PANDA\", size: 8, depth: 0.6)")
        } else {
            Diag::error("E0600", "how tall? embossed text needs `h:`", span).fix("e.g. text(\"PANDA\", size: 8, h: 0.6)")
        }));
    };
    let kernel = |e: panda_kernel::KernelError| {
        let d = Diag::error("E0520", e.message, span);
        Fail::D(match e.hint {
            Some(h) => d.fix(h),
            None => d,
        })
    };
    if cutting {
        let names = ExtrudeNames { feature, top: "opening", bottom: "floor" };
        let b = panda_kernel::text::solid(&t.outline, &Frame::WORLD, -h, h + LIFT, &names).map_err(kernel)?;
        Ok(b.placed(&Frame::WORLD.flipped()))
    } else {
        panda_kernel::text::solid(&t.outline, &Frame::WORLD, 0.0, h, &ExtrudeNames::new(feature)).map_err(kernel)
    }
}

/// Warnings about the lettering itself, given when the feature is built: strokes or gaps
/// too thin to print (W0600), characters the font does not have (W0601).
pub(crate) fn notes(sh: &Shape, path: &str, span: Span) -> Vec<Diag> {
    let ShapeKind::Freeform(spec) = &sh.kind else { return Vec::new() };
    let Spec::Text(t) = spec.as_ref() else { return Vec::new() };
    let mut out = Vec::new();
    // Two lines of the printer's nozzle (`printer { nozzle: … }`).
    let min_stroke = crate::printer::current().min_wall();
    let (ink, gap) = panda_kernel::text::thin_spots(&t.outline, min_stroke);
    // Where, as a distance along the line from the left end of the ink.
    let at = |p: panda_geom::Vec2| format!("{} mm from its left end", trim(((p.x - t.outline.lo.x) * 10.0).round() / 10.0));
    if ink.is_some() || gap.is_some() {
        let mut parts = Vec::new();
        if let Some((w, p)) = ink {
            parts.push(format!("strokes down to {} mm ({})", trim((w * 100.0).round() / 100.0), at(p)));
        }
        if let Some((w, p)) = gap {
            parts.push(format!("gaps down to {} mm ({})", trim((w * 100.0).round() / 100.0), at(p)));
        }
        // Size at which the thinnest stroke reaches the limit.
        let thinnest = ink.map_or(f64::INFINITY, |x| x.0).min(gap.map_or(f64::INFINITY, |x| x.0));
        let need = (t.size * min_stroke / thinnest.max(1e-6) * 2.0).ceil() / 2.0;
        out.push(
            Diag::warning("W0600", format!("text \"{}\" at size {} has {}: under {} mm will not print cleanly", t.text, trim(t.size), parts.join("; "), trim(min_stroke)), span)
                .path(path.to_string())
                .fix(format!("make it size: {} or more{}{}", trim(need), if t.bold { "" } else { ", or `bold: true` (thicker strokes)" }, if gap.is_some() { "; `spacing: 0.4` opens the gaps between letters" } else { "" })),
        );
    }
    // Raised or sunk less than one layer, the lettering does not show in the print.
    let printer = crate::printer::current();
    if let Some(h) = sh.h.filter(|h| *h > 0.0 && *h < printer.layer - 1e-9) {
        out.push(
            Diag::warning("W0602", format!("text \"{}\" is {} mm high or deep, less than one {} mm layer{}: it will not show in the print", t.text, trim(h), trim(printer.layer), if printer.given.contains(&"layer") { "" } else { " (assumed: no `printer { layer: … }`)" }), span)
                .path(path.to_string())
                .fix(format!("make it {} mm or more (two layers)", trim(2.0 * printer.layer))),
        );
    }
    if !t.outline.missing.is_empty() {
        let mut m: Vec<char> = t.outline.missing.clone();
        m.dedup();
        let list: Vec<String> = m.iter().map(|c| format!("'{c}'")).collect();
        out.push(
            Diag::warning("W0601", format!("the font has no {} : left out of \"{}\"", list.join(", "), t.text), span)
                .path(path.to_string())
                .fix("use other characters, or a font that has them (`font: \"file.ttf\"`)"),
        );
    }
    out
}

/// Is this shape lettering? (On a curved face it is wrapped: `crate::wrap`.)
pub(crate) fn is_text(sh: &Shape) -> bool {
    matches!(&sh.kind, ShapeKind::Freeform(spec) if matches!(spec.as_ref(), Spec::Text(_)))
}

/// Refusal for lettering on a free-form (spline) face: flat, round and ball faces take it.
pub(crate) fn free_face(span: Span) -> Fail {
    Fail::D(Diag::warning("E0921", "text on a free-form face (a spline side, a fillet's face) is not built yet: flat, round and ball faces take it", span).fix("put the text on a flat, round or ball face, or cut a shallow flat pocket on this face first and put it there"))
}

/// Lettering joined to the flat face it stands on (or is cut into) directly, when it lies
/// wholly inside that face with nothing else in the way; None to use the general boolean.
pub(crate) fn imprint(body: &Body, sh: &Shape, fr: &Frame, feature: &str, op: panda_kernel::BoolOp) -> Option<Body> {
    let ShapeKind::Freeform(spec) = &sh.kind else { return None };
    let Spec::Text(t) = spec.as_ref() else { return None };
    let h = sh.h?;
    match op {
        panda_kernel::BoolOp::Union => panda_kernel::text::imprint(body, &t.outline, fr, h, false, &ExtrudeNames::new(feature)),
        panda_kernel::BoolOp::Subtract => panda_kernel::text::imprint(body, &t.outline, fr, h, true, &ExtrudeNames { feature, top: "opening", bottom: "floor" }),
        _ => None,
    }
}
