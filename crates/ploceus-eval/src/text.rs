//! `text("PLOCEUS", size: 8, h: 1)`: a line of lettering, added (embossed) or cut (engraved)
//! on a flat face. The glyphs are exact: straight pieces stay lines and the font's curves
//! become exact splines (see `ploceus_kernel::text`).

use crate::Fail;
use crate::expr::{Args, R};
use crate::freeform::Spec;
use crate::value::{Shape, ShapeKind, Value};
use ploceus_geom::Frame;
use ploceus_kernel::text::{Align, TextOutline, TextStyle};
use ploceus_kernel::{Body, ExtrudeNames};
use ploceus_lang::Diag;
use ploceus_lang::diag::Span;
use ploceus_lang::units::trim;
use std::sync::Arc;

/// Functions this module evaluates.
pub const NAMES: &[&str] = &["text"];

/// How far an engraving's cutter starts above the face, so nothing is left standing on it.
const LIFT: f64 = 0.5;

#[derive(Debug)]
pub struct TextSpec {
    pub text: String,
    pub outline: TextOutline,
    pub size: f64,
    pub bold: bool,
    /// All ten digits at that size, where the words are a number: its neighbours on a scale, a dial
    /// or a row of days have other digits.
    pub digits: Option<TextOutline>,
    /// Its letters set again at another size or spacing, for the fix of a warning.
    again: Again,
}

/// What it takes to set the same words again.
struct Again {
    font: std::borrow::Cow<'static, [u8]>,
    spacing: f64,
    align: Align,
}

impl std::fmt::Debug for Again {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "font of {} bytes, spacing {}", self.font.len(), self.spacing)
    }
}

impl TextSpec {
    fn set(&self, size: f64, more: f64, bold: bool) -> Option<TextOutline> {
        let font: &[u8] = if bold && !self.bold { ploceus_kernel::text::bundled(true) } else { &self.again.font };
        ploceus_kernel::text::outline(font, &self.text, &TextStyle { size, spacing: self.again.spacing + more, align: self.again.align }).ok()
    }
}

fn err(code: &'static str, msg: impl Into<String>, span: Span) -> Fail {
    Fail::D(Diag::error(code, msg, span))
}

/// `text("LABEL", size: 8, h: 1, align: left, spacing: 0.5, bold: true, font: "my.ttf")`.
pub(crate) fn call(base_dir: Option<&std::path::Path>, a: &mut Args, s: Span) -> R<Value> {
    let words = match a.take(Some("text"), Some(0)) {
        Some((Value::Str(t), _)) => t,
        Some((v, vs)) => return Err(Fail::D(Diag::error("E0600", format!("`text` takes the words in quotes, got {}", v.describe()), vs).fix("e.g. text(\"PLOCEUS\", size: 8, h: 1)"))),
        None => return Err(Fail::D(Diag::error("E0600", "`text` needs the words to write", s).fix("e.g. text(\"PLOCEUS\", size: 8, h: 1)"))),
    };
    // `\n` in the quotes starts a new line.
    let words = words.replace("\\n", "\n");
    let size = a.len("size", Some(1))?;
    // `fit: 60`: as large as fits in 60 mm across (and no larger than `size:`, when given).
    let fit = a.len("fit", None)?;
    if size.is_none() && fit.is_none() {
        return Err(Fail::D(Diag::error("E0600", "`text` needs `size`, the height of its capitals, or `fit`, the width it may take", s).fix("e.g. text(\"PLOCEUS\", size: 8, h: 1), or text(\"PLOCEUS\", fit: 60, h: 1) for the largest size that is no wider than 60 mm")));
    }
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
    a.finish(&["text", "size", "fit", "h", "depth", "spacing", "align", "bold", "font"])?;
    if size.or(fit).is_some_and(|v| v <= 0.0) || fit.is_some_and(|v| v <= 0.0) {
        return Err(err("E0600", "the text's `size` and `fit` must be positive", s));
    }
    if words.trim().is_empty() {
        return Err(err("E0600", "the text is empty", s));
    }
    let data: std::borrow::Cow<'static, [u8]> = match &font {
        None => ploceus_kernel::text::bundled(bold).into(),
        Some((f, _)) if f.eq_ignore_ascii_case("figtree") => ploceus_kernel::text::bundled(bold).into(),
        Some((f, fs)) => {
            let p = match base_dir {
                Some(d) => d.join(f),
                None => std::path::PathBuf::from(f),
            };
            std::fs::read(&p).map_err(|e| Fail::D(Diag::error("E0600", format!("cannot read the font \"{f}\": {e}"), *fs).fix("give a TrueType (.ttf) file next to the design, or leave out `font` for the built-in Figtree")))?.into()
        }
    };
    let size = match fit {
        None => size.unwrap_or(1.0),
        // (Its width grows in a straight line with its size: two sizes give the line.)
        Some(w) => {
            let wide = |size: f64| ploceus_kernel::text::outline(&data, &words, &TextStyle { size, spacing, align }).map(|o| o.hi.x - o.lo.x);
            let most = match (wide(10.0), wide(20.0)) {
                (Ok(a), Ok(b)) if b > a => 10.0 + (w - a) * 10.0 / (b - a),
                _ => 1.0,
            };
            let most = (most * 10.0 + 1e-6).floor() / 10.0;
            if most < 1.0 {
                return Err(Fail::D(Diag::error("E0600", format!("the text cannot be fitted in {} mm: its letters would be under 1 mm high", trim(w)), s).fix("give it more room, fewer words, or a new line (`\\n` inside the quotes)")));
            }
            size.map_or(most, |s| s.min(most))
        }
    };
    let style = TextStyle { size, spacing, align };
    let outline = ploceus_kernel::text::outline(&data, &words, &style)
        .map_err(|m| Fail::D(Diag::error("E0600", m, font.as_ref().map_or(s, |f| f.1)).fix("use a TrueType (.ttf) font with outlines (not a bitmap or CFF .otf font)")))?;
    if outline.profiles.is_empty() {
        return Err(Fail::D(Diag::error("E0600", "none of the characters are in the font", s).fix("write letters, digits and common punctuation")));
    }
    let desc = format!(
        "text \"{}\" size {}{}{}{}{}",
        words.replace('\n', "\\n"),
        trim(size),
        if bold { " bold" } else { "" },
        font.as_ref().filter(|f| !f.0.eq_ignore_ascii_case("figtree")).map_or(String::new(), |f| format!(" font {}", f.0)),
        if spacing.abs() > 1e-9 { format!(" spacing {}", trim(spacing)) } else { String::new() },
        h.map(|h| format!(" h{}", trim(h))).unwrap_or_default()
    );
    let number = !words.is_empty() && words.chars().all(|c| c.is_ascii_digit());
    let digits = number.then(|| ploceus_kernel::text::outline(&data, "0123456789", &style).ok()).flatten();
    let spec = TextSpec { text: words, outline, size, bold, digits, again: Again { font: data, spacing, align } };
    Ok(Value::Shape(Box::new(Shape { kind: ShapeKind::Freeform(Arc::new(Spec::Text(Arc::new(spec)))), h, desc, was: None })))
}

/// The lettering in its own frame: z = 0 on the face. Added, it stands up to `h`; cut, it
/// reaches `h` into the face from a little above it, turned over to suit the placement
/// (a cutter's frame is turned over about its x axis).
pub(crate) fn build(t: &TextSpec, h: Option<f64>, feature: &str, cutting: bool, span: Span) -> R<Body> {
    let Some(h) = h.filter(|h| *h > 0.0) else {
        return Err(Fail::D(if cutting {
            Diag::error("E0600", "how deep? engraved text needs `depth:`", span).fix("e.g. text(\"PLOCEUS\", size: 8, depth: 0.6)")
        } else {
            Diag::error("E0600", "how tall? embossed text needs `h:`", span).fix("e.g. text(\"PLOCEUS\", size: 8, h: 0.6)")
        }));
    };
    let kernel = |e: ploceus_kernel::KernelError| {
        let d = crate::part::with_fault(Diag::error("E0520", e.message.clone(), span), &e);
        Fail::D(match e.hint {
            Some(h) => d.fix(h),
            None => d,
        })
    };
    if cutting {
        let names = ExtrudeNames { feature, top: "opening", bottom: "floor" };
        let b = ploceus_kernel::text::solid(&t.outline, &Frame::WORLD, -h, h + LIFT, &names).map_err(kernel)?;
        Ok(b.placed(&Frame::WORLD.flipped()))
    } else {
        ploceus_kernel::text::solid(&t.outline, &Frame::WORLD, 0.0, h, &ExtrudeNames::new(feature)).map_err(kernel)
    }
}

/// Warnings about the lettering itself, given when the feature is built: strokes or gaps
/// too thin to print (W0600), characters the font does not have (W0601).
pub(crate) fn notes(sh: &Shape, path: &str, span: Span, printed: bool) -> Vec<Diag> {
    let ShapeKind::Freeform(spec) = &sh.kind else { return Vec::new() };
    let Spec::Text(t) = spec.as_ref() else { return Vec::new() };
    let mut out = Vec::new();
    // Two lines of the printer's nozzle (`printer { nozzle: … }`).
    let min_stroke = crate::printer::current().min_wall();
    let (ink, gap) = ploceus_kernel::text::thin_spots(&t.outline, min_stroke);
    // (A size for a number is one for every number.)
    let sized = t.digits.as_ref().unwrap_or(&t.outline);
    // Where, as a distance along the line from the left end of the ink.
    let at = |p: ploceus_geom::Vec2| format!("{} mm from its left end", trim(((p.x - t.outline.lo.x) * 10.0).round() / 10.0));
    if printed && (ink.is_some() || gap.is_some()) {
        let mut parts = Vec::new();
        if let Some((w, p)) = ink {
            parts.push(format!("strokes down to {} mm ({})", trim((w * 100.0).round() / 100.0), at(p)));
        }
        if let Some((w, p)) = gap {
            parts.push(format!("gaps down to {} mm ({})", trim((w * 100.0).round() / 100.0), at(p)));
        }
        // Size at which the thinnest stroke reaches the limit.
        let of = ploceus_kernel::text::thin_spots(sized, min_stroke);
        let thinnest = [ink, gap, of.0, of.1].iter().flatten().fold(f64::INFINITY, |m, x| m.min(x.0));
        let need = (t.size * min_stroke / thinnest.max(1e-6) * 2.0).ceil() / 2.0;
        // (Or sooner: a narrow spot in a crotch of a letter closes up and is none once it is small.)
        let clear = |size: f64| matches!(ploceus_kernel::text::thin_spots_grown(sized, min_stroke, size / t.size), (None, None));
        let half = |k: i64| k as f64 / 2.0;
        let need = ((t.size * 2.0).floor() as i64 + 1..(need * 2.0) as i64).map(half).find(|&z| clear(z)).unwrap_or(need);
        let wide = (t.outline.hi.x - t.outline.lo.x) * need / t.size;
        // The smallest size that does with thicker strokes or more room between the letters, where that
        // is smaller. (A row of digits is set by its size: any of them may come.)
        let own = !matches!(t.again.font, std::borrow::Cow::Owned(_));
        let spaced = t.digits.is_none()
            .then(|| {
                let does = |z: f64, more: f64, bold: bool| t.set(z, more, bold).filter(|o| matches!(ploceus_kernel::text::thin_spots(o, min_stroke), (None, None)));
                let sizes = std::iter::once(t.size).chain(((t.size * 2.0).floor() as i64 + 1..(need * 2.0) as i64).map(half)).take(16);
                let bolds: &[bool] = if t.bold || !own { &[t.bold] } else { &[false, true] };
                sizes.flat_map(|z| bolds.iter().map(move |b| (z, *b))).find(|&(z, b)| does(z, 0.8, b).is_some()).and_then(|(z, b)| {
                    [0.0, 0.2, 0.4, 0.6, 0.8].into_iter().find_map(|more| does(z, more, b).map(|o| (z, b, more, o.hi.x - o.lo.x)))
                })
            })
            .flatten()
            .map_or(String::new(), |(z, b, more, wide)| {
                let with: Vec<String> = [
                    (z > t.size).then(|| format!("size: {}", trim(z))),
                    (b && !t.bold).then(|| "bold: true".to_string()),
                    (more > 0.0).then(|| format!("spacing: {}", trim(((t.again.spacing + more) * 100.0).round() / 100.0))),
                ].into_iter().flatten().collect();
                format!("`{}` clears (tried: {} mm wide then); or ", with.join(", "), trim(wide.round()))
            });
        out.push(
            Diag::warning("W0600", format!("text \"{}\" at size {} has {}: under {} mm will not print cleanly", t.text.replace('\n', "\\n"), trim(t.size), parts.join("; "), trim(min_stroke)), span)
                .path(path.to_string())
                .fix(format!("{spaced}make it size: {} or more{} ({} mm wide then, {} now: see that it clears what stands beside it; `\\n` in the words starts a new line){}{}", trim(need), if t.digits.is_some() { ", which does for every digit" } else { "" }, trim(wide.round()), trim((t.outline.hi.x - t.outline.lo.x).round()), if t.bold || !spaced.is_empty() { "" } else { ", or `bold: true` (thicker strokes)" }, if gap.is_some() && spaced.is_empty() { "; `spacing: 0.4` opens the gaps between letters" } else { "" })),
        );
    }
    // Raised or sunk less than one layer, the lettering does not show in the print.
    let printer = crate::printer::current();
    if let Some(h) = sh.h.filter(|h| printed && *h > 0.0 && *h < printer.layer - 1e-9) {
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

/// Lettering that hangs over the edge of the flat face it stands on (W0603): letters cut off, or
/// standing on air. `solid` says whether the part has material at a point.
pub(crate) fn off_the_face(sh: &Shape, fr: &Frame, face: &str, solid: &dyn Fn(ploceus_geom::Vec3) -> bool) -> Option<Diag> {
    let ShapeKind::Freeform(spec) = &sh.kind else { return None };
    let Spec::Text(t) = spec.as_ref() else { return None };
    // The outermost points of each letter, eight ways.
    let mut tips: Vec<ploceus_geom::Vec2> = Vec::new();
    for p in &t.outline.profiles {
        let pts: Vec<ploceus_geom::Vec2> = p.outer.segs.iter().flat_map(|s| s.sample(4)).collect();
        for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
            tips.extend(pts.iter().max_by(|a, b| (a.x * x + a.y * y).total_cmp(&(b.x * x + b.y * y))));
        }
    }
    let on = |k: f64, turned: bool| {
        tips.iter().filter(|q| {
            let (x, y) = if turned { (-q.y * k, q.x * k) } else { (q.x * k, q.y * k) };
            solid(fr.origin + fr.x * x + fr.y * y - fr.z * 0.05)
        }).count()
    };
    if tips.is_empty() || on(1.0, false) == tips.len() {
        return None;
    }
    let dir = |v: ploceus_geom::Vec3| crate::part::lean_name(v);
    let (w, h) = (t.outline.hi.x - t.outline.lo.x, t.outline.hi.y - t.outline.lo.y);
    let r = |v: f64| trim((v * 10.0).round() / 10.0);
    // The largest size that stays on, in half millimetres.
    let mut size = (t.size * 2.0).ceil() / 2.0 - 0.5;
    while size >= 2.0 && on(size * 1.03 / t.size, false) < tips.len() {
        size -= 0.5;
    }
    let mut ways: Vec<String> = Vec::new();
    if size < 0.7 * t.size {
        ways.push(format!("see that {face} is the face you mean: it faces {} and is far smaller than these words (a name in an outline is the side that starts at its point)", dir(fr.z)));
    }
    if on(1.0, true) == tips.len() {
        ways.push("turn it with `spin 90` (it fits that way)".into());
    }
    if size >= 2.0 {
        ways.push(format!("make it `size: {}`, the largest that stays on here", trim(size)));
    }
    ways.push("move it with `at`".into());
    if !t.text.contains('\n') && t.text.trim().contains(' ') {
        ways.push("break it into lines (`\\n` in the words)".into());
    }
    Some(
        Diag::warning("W0603", format!("text \"{}\" runs off {face}, or over an opening in it: it is {} mm long along {} and {} mm high, and part of its letters has nothing under it", t.text.replace('\n', "\\n"), r(w), dir(fr.x), r(h)), Span::default())
            .fix(ways.join(", or ")),
    )
}

/// Is this shape lettering? (On a curved face it is wrapped: `crate::wrap`.)
pub(crate) fn is_text(sh: &Shape) -> bool {
    matches!(&sh.kind, ShapeKind::Freeform(spec) if matches!(spec.as_ref(), Spec::Text(_)))
}

/// Lettering joined to the flat face it stands on (or is cut into) directly, when it lies
/// wholly inside that face with nothing else in the way; None to use the general boolean.
pub(crate) fn imprint(body: &Body, sh: &Shape, fr: &Frame, feature: &str, op: ploceus_kernel::BoolOp) -> Option<Body> {
    let ShapeKind::Freeform(spec) = &sh.kind else { return None };
    let Spec::Text(t) = spec.as_ref() else { return None };
    let h = sh.h?;
    match op {
        ploceus_kernel::BoolOp::Union => ploceus_kernel::text::imprint(body, &t.outline, fr, h, false, &ExtrudeNames::new(feature)),
        ploceus_kernel::BoolOp::Subtract => ploceus_kernel::text::imprint(body, &t.outline, fr, h, true, &ExtrudeNames { feature, top: "opening", bottom: "floor" }),
        _ => None,
    }
}
