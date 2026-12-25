//! `ploceus drawing`: a part's 2D engineering drawing (crates/ploceus-drawing), as SVG and
//! optionally PNG. With several parts each gets its own file, `out-<part>.svg`;
//! a bent part gets a second, `…-flat.svg`, of its flat pattern.

use crate::font::{FIGTREE_BOLD, FIGTREE_REGULAR};
use ploceus_drawing::*;
use ploceus_eval::PartModel;
use ploceus_geom::math::Math;
use std::process::ExitCode;

/// Rasterise a sheet (`k` pixels per mm) with the preview renderer's font and PNG writer.
pub fn to_png(doc: &Doc, k: f64) -> Vec<u8> {
    let fonts = (crate::font::Font::parse(FIGTREE_REGULAR).expect("Figtree regular"), crate::font::Font::parse(FIGTREE_BOLD).expect("Figtree bold"));
    let (w, h) = ((doc.w * k).round() as usize, (doc.h * k).round() as usize);
    let mut img = crate::view::Image { w, h, rgb: vec![[1.0; 3]; w * h] };
    let ink = [0.0f32; 3];
    let put = |img: &mut crate::view::Image, x: i64, y: i64| {
        if x >= 0 && y >= 0 && (x as usize) < img.w && (y as usize) < img.h {
            img.rgb[y as usize * img.w + x as usize] = ink;
        }
    };
    for it in &doc.items {
        match it {
            Item::Line { pts, pen } => {
                let (lw, dash) = pen_style(*pen);
                let pat: Vec<f64> = dash.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                let period: f64 = pat.iter().sum();
                let r = (lw * k / 2.0).max(0.5);
                let mut along = 0.0;
                for s in pts.windows(2) {
                    let (a, b) = (s[0], s[1]);
                    let len = (b.0 - a.0).dhypot(b.1 - a.1);
                    let n = ((len * k * 2.0).ceil() as usize).max(1);
                    for i in 0..=n {
                        let t = i as f64 / n as f64;
                        let pos = along + len * t;
                        if period > 0.0 {
                            let mut m = pos % period;
                            let mut on = true;
                            for seg in &pat {
                                if m < *seg {
                                    break;
                                }
                                m -= seg;
                                on = !on;
                            }
                            if !on {
                                continue;
                            }
                        }
                        let (x, y) = ((a.0 + (b.0 - a.0) * t) * k, (a.1 + (b.1 - a.1) * t) * k);
                        let ri = r.ceil() as i64;
                        for dy in -ri..=ri {
                            for dx in -ri..=ri {
                                if ((dx * dx + dy * dy) as f64) <= r * r + 0.25 {
                                    put(&mut img, x.round() as i64 + dx, y.round() as i64 + dy);
                                }
                            }
                        }
                    }
                    along += len;
                }
            }
            Item::Arrow { .. } | Item::Fill { .. } => {
                let p = match it {
                    Item::Arrow { tip, dir } => arrow_pts(*tip, *dir),
                    Item::Fill { pts } => *pts,
                    _ => unreachable!(),
                };
                let p = p.map(|(x, y)| (x * k, y * k));
                let (x0, x1) = (p.iter().map(|q| q.0).fold(f64::INFINITY, f64::min), p.iter().map(|q| q.0).fold(f64::NEG_INFINITY, f64::max));
                let (y0, y1) = (p.iter().map(|q| q.1).fold(f64::INFINITY, f64::min), p.iter().map(|q| q.1).fold(f64::NEG_INFINITY, f64::max));
                let side = |a: (f64, f64), b: (f64, f64), q: (f64, f64)| (b.0 - a.0) * (q.1 - a.1) - (b.1 - a.1) * (q.0 - a.0);
                for y in y0.floor() as i64..=y1.ceil() as i64 {
                    for x in x0.floor() as i64..=x1.ceil() as i64 {
                        let q = (x as f64, y as f64);
                        let (s0, s1, s2) = (side(p[0], p[1], q), side(p[1], p[2], q), side(p[2], p[0], q));
                        if (s0 >= 0.0 && s1 >= 0.0 && s2 >= 0.0) || (s0 <= 0.0 && s1 <= 0.0 && s2 <= 0.0) {
                            put(&mut img, x, y);
                        }
                    }
                }
            }
            Item::Text { x, y, s, size, anchor, vertical, bold, .. } => {
                let f = if *bold { &fonts.1 } else { &fonts.0 };
                text_png(&mut img, f, s, *size * k, (x * k, y * k), *anchor, *vertical, 0.35 * k);
            }
        }
    }
    img.to_png()
}

/// Draws a line of Figtree text: `px` is the em size in pixels, `at` the anchor point on the
/// baseline; vertical text reads upwards (as SVG `rotate(-90)`). A white halo of `halo` pixels
/// goes round the letters first, as the SVG's white stroke does.
#[allow(clippy::too_many_arguments)]
fn text_png(img: &mut crate::view::Image, f: &crate::font::Font, s: &str, px: f64, at: (f64, f64), anchor: Anchor, vertical: bool, halo: f64) {
    use crate::font::{Raster, fill_contour, layout};
    let sc = px / f.units_per_em();
    let (glyphs, width) = layout(f, s);
    let off = match anchor {
        Anchor::Start => 0.0,
        Anchor::Middle => width / 2.0,
        Anchor::End => width,
    };
    let place = |u: f64, v: f64| if vertical { (at.0 + v, at.1 - u) } else { (at.0 + u, at.1 + v) };
    // Pixel box: the line's extent (ascender to descender) plus the halo.
    let m = halo.ceil() + 2.0;
    let corners = [place(-off * sc, -1.1 * px), place((width - off) * sc, -1.1 * px), place(-off * sc, 0.35 * px), place((width - off) * sc, 0.35 * px)];
    let x0 = (corners.iter().map(|c| c.0).fold(f64::INFINITY, f64::min) - m).floor();
    let y0 = (corners.iter().map(|c| c.1).fold(f64::INFINITY, f64::min) - m).floor();
    let x1 = (corners.iter().map(|c| c.0).fold(f64::NEG_INFINITY, f64::max) + m).ceil();
    let y1 = (corners.iter().map(|c| c.1).fold(f64::NEG_INFINITY, f64::max) + m).ceil();
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    if w == 0 || h == 0 || w * h > 50_000_000 {
        return;
    }
    let mut r = Raster::new(w, h);
    for (g, pen) in glyphs {
        for c in f.contours(g) {
            fill_contour(&mut r, &c, &|gx, gy| {
                let (qx, qy) = place((pen + gx - off) * sc, -gy * sc);
                (qx - x0, qy - y0)
            });
        }
    }
    let cov = r.coverage();
    // Halo: the coverage spread over a disc of radius `halo`.
    let ri = halo.ceil() as i64;
    let disc: Vec<(i64, i64)> = (-ri..=ri).flat_map(|dy| (-ri..=ri).map(move |dx| (dx, dy))).filter(|(dx, dy)| ((dx * dx + dy * dy) as f64) <= halo * halo).collect();
    for py in 0..h {
        for pxl in 0..w {
            let (ix, iy) = (x0 as i64 + pxl as i64, y0 as i64 + py as i64);
            if ix < 0 || iy < 0 || ix as usize >= img.w || iy as usize >= img.h {
                continue;
            }
            let mut white = 0.0f32;
            for (dx, dy) in &disc {
                let (qx, qy) = (pxl as i64 + dx, py as i64 + dy);
                if qx >= 0 && qy >= 0 && (qx as usize) < w && (qy as usize) < h {
                    white = white.max(cov[qy as usize * w + qx as usize]);
                    if white >= 1.0 {
                        break;
                    }
                }
            }
            let ink = cov[py * w + pxl];
            let c = &mut img.rgb[iy as usize * img.w + ix as usize];
            for ch in c.iter_mut() {
                *ch = (*ch * (1.0 - white) + white) * (1.0 - ink);
            }
        }
    }
}

/// `ploceus drawing <file.weave> <out.svg> [--part name] [--sheet A4|A3] [--png]`. What it says goes in `o` and `ew`: it may
/// run in the helper, whose own output nobody sees.
pub fn run(args: &[String], src: &str, path: &str, name: &str, o: &mut String, ew: &mut String) -> ExitCode {
    use std::fmt::Write;
    let usage = "usage: ploceus drawing <file.weave> <out.svg> [--part name] [--sheet A4|A3] [--png]";
    let Some(out) = args.get(2).filter(|a| !a.starts_with("--")) else {
        let _ = writeln!(ew, "{usage}");
        return ExitCode::from(2);
    };
    let opt = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let sheet = match opt("--sheet").as_deref().map(|s| s.to_ascii_uppercase()) {
        None => Sheet::A4,
        Some(s) if s == "A4" => Sheet::A4,
        Some(s) if s == "A3" => Sheet::A3,
        Some(_) => {
            let _ = writeln!(ew, "--sheet is A4 or A3");
            return ExitCode::from(2);
        }
    };
    // `d.png` asks for the picture (its .svg is written beside it).
    let png = args.iter().any(|a| a == "--png") || out.ends_with(".png");
    let model = ploceus_eval::evaluate_in(src, std::path::Path::new(path).parent());
    if model.errors() > 0 {
        let _ = write!(o, "{}", ploceus_eval::digest(&model, src, name));
    }
    let only = opt("--part").map(|p| crate::part_name(&p));
    // Reference parts stand for bought things: drawn only when asked for by name.
    let parts: Vec<&PartModel> = match &only {
        Some(o) => model.parts.iter().filter(|p| p.body.is_some() && *o == p.name).collect(),
        None => drawn(&model),
    };
    if parts.is_empty() {
        let _ = writeln!(ew, "{}", only.as_ref().map_or("nothing to draw".to_string(), |p| crate::no_such_part(&model, p)));
        return ExitCode::FAILURE;
    }
    let stem = out.strip_suffix(".svg").or_else(|| out.strip_suffix(".png")).unwrap_or(out);
    let date = today();
    for Page { part: p, kind, doc } in sheets(&model, &parts, sheet, &date) {
        let of = if parts.len() == 1 { String::new() } else { format!("-{}", p.name) };
        let file = format!("{stem}{of}{}.svg", kind.suffix());
        if let Err(e) = std::fs::write(&file, to_svg(&doc)) {
            let _ = writeln!(ew, "cannot write {file}: {e}");
            return ExitCode::from(2);
        }
        let mass = ploceus_eval::material::mass_of(p).map_or("mass unknown (material not in the table)".to_string(), |(g, m)| format!("{} {m}", mass_text(g)));
        let _ = writeln!(o, "wrote {file} ({} {}, {} {}, {mass})", if kind == Kind::Flat { "flat pattern of" } else { "part" }, p.name, sheet.name(), doc.scale);
        if png {
            let pf = format!("{}.png", file.strip_suffix(".svg").unwrap_or(&file));
            if let Err(e) = std::fs::write(&pf, to_png(&doc, 7.0)) {
                let _ = writeln!(ew, "cannot write {pf}: {e}");
                return ExitCode::from(2);
            }
            let _ = writeln!(o, "wrote {pf}");
        }
    }
    ExitCode::SUCCESS
}
