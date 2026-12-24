//! Fits that work as printed: `hole(d: 8, fit: slide)` is a hole an 8 mm shaft slides in, cut
//! larger by what the printer and material take away.
//!
//! The cut diameter is the shaft's, plus the fit class's clearance (a side, scaled with the
//! nozzle), plus what a printed hole loses: a round hole standing upright on the bed comes out
//! smaller by the squashed inner line and the flats of its outline, and one lying level loses
//! more where its top arc sags and the layers step; plus the material's shrink as it cools.
//! `clearance(slide)` gives the same clearance a side for gaps between parts.

use crate::value::Shape;
use ploceus_geom::Vec3;
use ploceus_geom::math::Math;
use ploceus_lang::units::trim;

/// The fit classes, with their clearance a side at a 0.4 mm nozzle (negative: interference).
pub const CLASSES: &[(&str, f64, &str)] = &[
    ("press", -0.05, "pressed in, held by friction"),
    ("snug", 0.05, "goes in by hand without play"),
    ("slide", 0.15, "slides and turns freely without rattling"),
    ("loose", 0.3, "drops in with clear play"),
];

/// How much a part of this material shrinks as it cools, as a fraction (typical values for
/// printed parts).
pub fn shrink(material: &str) -> f64 {
    match crate::material::lookup(material).map(|m| m.name) {
        Some("PLA") => 0.003,
        Some("PETG") => 0.004,
        Some("ABS") => 0.007,
        Some("ASA") => 0.006,
        Some("HIPS") => 0.006,
        Some("TPU") => 0.008,
        Some("Nylon PA12") | Some("Nylon PA6") => 0.012,
        Some("Polycarbonate") => 0.007,
        Some("Polypropylene") => 0.018,
        Some("Photopolymer resin") => 0.0,
        _ => 0.005,
    }
}

pub fn class(name: &str) -> Option<f64> {
    CLASSES.iter().find(|c| c.0 == name).map(|c| c.1)
}

/// How a fit hole is cut: the diameter and the parts of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub d: f64,
    pub clearance: f64,
    pub hole_loss: f64,
    pub shrink: f64,
    pub upright: bool,
}

/// The cut diameter for a shaft of `d` in fit `class` (its clearance a side), for a printer's
/// nozzle and layer, a material, and whether the hole stands upright on the bed.
pub fn cut(d: f64, class: f64, nozzle: f64, layer: f64, material: &str, upright: bool) -> Cut {
    let scale = nozzle / 0.4;
    let clearance = 2.0 * class * scale;
    // Upright: the inner line squashes inward and the outline's flats cut the round.
    // Lying level: that, plus the top arc's sag and half a layer of stepping.
    let hole_loss = if upright { 0.1 * scale } else { 0.1 * scale + 0.5 * layer };
    let shrink = shrink(material) * d;
    let total = d + clearance + hole_loss + shrink;
    Cut { d: (total * 100.0).round() / 100.0, clearance, hole_loss, shrink, upright }
}

/// The clearance a side for a fit class with the current printer (for gaps between parts):
/// the class's, plus half of what an upright printed edge loses.
pub fn clearance(name: &str) -> Option<f64> {
    let p = crate::printer::current();
    let c = class(name)?;
    let scale = p.nozzle / 0.4;
    Some((((c + 0.05) * scale) * 100.0).round() / 100.0)
}

/// The words `hole(…, fit: …)` writes into the shape's description, read back here: the
/// shaft's diameter and the class.
fn parse(desc: &str) -> Option<(f64, &str)> {
    let rest = desc.strip_prefix("hole d")?;
    let (d, rest) = rest.split_once(' ')?;
    let class = rest.strip_prefix("fit ")?.split_whitespace().next()?;
    Some((d.parse().ok()?, class))
}

/// A fit hole placed with its axis along `axis` in part `part`: the shape cut at the size that
/// fits as printed, and the words for the digest's feature line. `None` for other shapes.
pub(crate) fn orient(sh: &Shape, axis: Option<Vec3>, pm: &crate::PartModel) -> (Option<Shape>, String) {
    let (part, own) = (pm.name.as_str(), pm.material.as_deref());
    let Some((d, name)) = parse(&sh.desc) else { return (None, String::new()) };
    let Some(c) = class(name) else { return (None, String::new()) };
    if !crate::material::is_printed(pm) {
        let (gap, iso) = machined(d, name);
        let mut out = sh.clone();
        out.kind = crate::value::ShapeKind::Prism(ploceus_kernel::Profile::circle((d + gap) / 2.0, "bore"));
        let r3 = |x: f64| trim((x * 1000.0).round() / 1000.0);
        return (Some(out), format!(", cut d{} for a {name} fit on a d{} shaft (ISO {iso}, {} mm {} at the middle of both tolerances)", r3(d + gap), trim(d), r3(gap.abs()), if gap < 0.0 { "tight" } else { "clear" }));
    }
    let p = crate::printer::current();
    let declared = p.side_while_built(part).to_string();
    let side = if declared == "auto" { "-z".to_string() } else { declared.clone() };
    let up = -super::pose::side_dir(&side);
    let upright = axis.is_none_or(|a| a.normalized().dot(up).abs() >= 0.9);
    let material = own.map(str::to_string).or(p.material.clone()).unwrap_or_default();
    let k = cut(d, c, p.nozzle, p.layer, &material, upright);
    let mut out = sh.clone();
    out.kind = crate::value::ShapeKind::Prism(ploceus_kernel::Profile::circle(k.d / 2.0, "bore"));
    let lying = if upright { "upright on the bed" } else { "lying level on the bed (its top sags)" };
    let auto = if declared == "auto" { "; sized lying as modelled, since `print: auto` is picked once the part is built: write the side it picks to size it for that" } else { "" };
    let note = format!(
        ", cut d{} for a {name} fit on a d{} shaft ({} clearance, +{} for a hole printed {lying} with a {} mm nozzle, +{} {} shrink{auto})",
        trim(k.d),
        trim(d),
        signed(k.clearance),
        trim(r2(k.hole_loss)),
        trim(p.nozzle),
        trim(r2(k.shrink)),
        crate::material::lookup(&material).map_or(material.as_str(), |m| m.name),
    );
    (Some(out), note)
}

/// The same fits for a hole that is bored or reamed, on a shaft ground or drawn to size: the gap
/// (mm, across) at the middle of both tolerances, and the ISO 286 fit. From that standard's own
/// formulas: a tolerance unit `0.45·∛D + 0.001·D` µm (10, 16 and 25 of it at IT6, IT7 and IT8), and
/// how far the shaft's lies under size (f: 5.5·D^0.41, g: 2.5·D^0.34) or over it (p: IT7 and a few).
fn machined(d: f64, class: &str) -> (f64, &'static str) {
    let i = 0.45 * d.dcbrt() + 0.001 * d;
    let (it6, it7, it8) = (10.0 * i, 16.0 * i, 25.0 * i);
    let (um, iso) = match class {
        "press" => (it7 / 2.0 - (it7 + 2.0 + it6 / 2.0), "H7/p6"),
        "snug" => ((it7 + it6) / 2.0, "H7/h6"),
        "slide" => (2.5 * d.dpowf(0.34) + (it7 + it6) / 2.0, "H7/g6"),
        _ => (5.5 * d.dpowf(0.41) + (it8 + it7) / 2.0, "H8/f7"),
    };
    (um * 1e-3, iso)
}

fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn signed(x: f64) -> String {
    if x >= 0.0 { format!("+{}", trim(r2(x))) } else { format!("−{}", trim(r2(-x))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machined_fits_are_the_standards() {
        // ISO 286-2 at 20 mm: H7 0..+21, g6 -7..-20, h6 0..-13, p6 +22..+35, H8 0..+33, f7 -20..-41.
        for (class, want) in [("slide", 24.0), ("snug", 17.0), ("press", -18.0), ("loose", 47.0)] {
            let (gap, iso) = machined(20.0, class);
            assert!((gap * 1000.0 - want).abs() < 4.0, "{class} {iso}: {gap}");
        }
    }

    #[test]
    fn a_slide_fit_upright_and_level() {
        // 8 mm shaft, slide, 0.4 nozzle, 0.2 layer, PLA.
        let up = cut(8.0, 0.15, 0.4, 0.2, "PLA", true);
        assert!((up.d - (8.0 + 0.3 + 0.1 + 0.024)).abs() < 0.006, "{up:?}");
        let level = cut(8.0, 0.15, 0.4, 0.2, "PLA", false);
        assert!((level.d - up.d - 0.1).abs() < 0.011, "{level:?}");
        // A bigger nozzle needs more; nylon shrinks more than PLA.
        assert!(cut(8.0, 0.15, 0.6, 0.2, "PLA", true).d > up.d);
        assert!(cut(8.0, 0.15, 0.4, 0.2, "PA12", true).d > up.d);
        // Press fits are tighter than the shaft plus what the hole loses.
        let press = cut(8.0, -0.05, 0.4, 0.2, "PLA", true);
        assert!(press.d < up.d && press.d < 8.0 + 0.1 + 0.03);
    }

    #[test]
    fn the_description_reads_back() {
        assert_eq!(parse("hole d8 fit slide"), Some((8.0, "slide")));
        assert_eq!(parse("hole d3.4"), None);
    }
}
