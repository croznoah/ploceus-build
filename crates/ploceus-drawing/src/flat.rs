//! The sheet a flat pattern is drawn on: what is cut, where it is bent and how, for the shop that
//! folds it. (The cutter reads the DXF.)

use crate::*;
use ploceus_eval::making::pattern::{Cut, Flat};

/// Rows of the table of bends, and its columns' widths.
const ROW: f64 = 5.2;
const COLS: [(&str, f64); 4] = [("BEND", 13.0), ("ANGLE", 17.0), ("DIRECTION", 19.0), ("INSIDE R", 17.0)];

/// A bend's name on the sheet: A, B, … Z, A1, B1, …
fn letter(i: usize) -> String {
    let c = (b'A' + (i % 26) as u8) as char;
    if i < 26 { c.to_string() } else { format!("{c}{}", i / 26) }
}

pub fn flat_drawing(model: &Model, part: &PartModel, f: &Flat, opts: &Options) -> Doc {
    let (sw, sh) = opts.sheet.size();
    let frame = Rect { x0: 10.0, y0: 10.0, x1: sw - 10.0, y1: sh - 10.0 };
    let tb = Rect { x0: frame.x1 - 170.0, y0: frame.y1 - 28.0, x1: frame.x1, y1: frame.y1 };
    let region = Rect { x0: frame.x0 + 3.0, y0: frame.y0 + 3.0, x1: frame.x1 - 3.0, y1: tb.y0 - 3.0 };
    let table = if f.folds.is_empty() { 0.0 } else { COLS.iter().map(|c| c.1).sum::<f64>() + 6.0 };

    // Where the bends and the round holes are, from the lower left corner.
    let mut hs = vec![0.0];
    let mut vs = vec![0.0];
    for b in &f.folds {
        if (b.from.x - b.to.x).abs() < 1e-3 {
            hs.push(b.from.x);
        } else if (b.from.y - b.to.y).abs() < 1e-3 {
            vs.push(b.from.y);
        }
    }
    for c in &f.cuts {
        if let Cut::Circle { at, .. } = c {
            hs.push(at.x);
            vs.push(at.y);
        }
    }
    for x in [&mut hs, &mut vs] {
        x.sort_by(f64::total_cmp);
        x.dedup_by(|a, b| (*a - *b).abs() < 0.005);
        if x.len() < 2 {
            x.clear();
        }
    }
    let widest = |x: &[f64]| x.iter().map(|v| text_w(&num(*v), DIM)).fold(0.0, f64::max);
    let (left, bottom) = (13.0, 18.0);
    let (right, top) = (if vs.is_empty() { 6.0 } else { 10.0 + widest(&vs) }, if hs.is_empty() { 6.0 } else { 10.0 + widest(&hs) });
    let (aw, ah) = (region.x1 - region.x0 - table - left - right, region.y1 - region.y0 - top - bottom);
    let (s, scale) = pick_scale((aw / f.size.x).min(ah / f.size.y).max(1e-4));
    let x0 = region.x0 + left + ((aw - s * f.size.x) / 2.0).max(0.0);
    let y1 = region.y0 + top + s * f.size.y + ((ah - s * f.size.y) / 2.0).max(0.0);
    let on = |p: Vec2| (x0 + s * p.x, y1 - s * p.y);
    let r = Rect { x0, y0: y1 - s * f.size.y, x1: x0 + s * f.size.x, y1 };
    let mut b = Builder { items: Vec::new(), taken: Vec::new(), views: vec![r], region };

    b.line(vec![(frame.x0, frame.y0), (frame.x1, frame.y0), (frame.x1, frame.y1), (frame.x0, frame.y1), (frame.x0, frame.y0)], Pen::Frame);
    title_block(&mut b, tb, model, part, opts, scale);
    b.taken.push(tb);
    for c in &f.cuts {
        let mut pts: Vec<(f64, f64)> = c.points(0.02 / s).into_iter().map(on).collect();
        pts.extend(pts.first().copied());
        b.line(pts, Pen::Visible);
    }
    for c in &f.cuts {
        let Cut::Circle { at, r } = c else { continue };
        let ((x, y), m) = (on(*at), s * r + 1.5);
        b.line(vec![(x - m, y), (x + m, y)], Pen::Centre);
        b.line(vec![(x, y - m), (x, y + m)], Pen::Centre);
    }
    for (i, fold) in f.folds.iter().enumerate() {
        let (p, q) = (on(fold.from), on(fold.to));
        b.line(vec![p, q], Pen::Hidden);
        // Its letter a quarter of the way along, off the crossings in the middle.
        let at = (p.0 + 0.25 * (q.0 - p.0), p.1 + 0.25 * (q.1 - p.1) + DIM * 0.4);
        b.text(at.0, at.1, &letter(i), DIM * 1.2, Anchor::Middle, false, TextKind::Label);
    }

    b.hdim(r.x0, r.x1, r.y1, r.y1 + 8.0, &num(f.size.x));
    b.vdim(r.y0, r.y1, r.x0, r.x0 - 8.0, &num(f.size.y));
    b.label((r.x0 + r.x1) / 2.0, r.y1 + 15.5, "FLAT PATTERN", 2.5, Anchor::Middle, false);
    if !hs.is_empty() {
        let want: Vec<f64> = hs.iter().map(|x| r.x0 + x * s).collect();
        for ((x, xt), v) in want.iter().zip(spread(&want, DIM + 1.2)).zip(&hs) {
            b.line(vec![(*x, r.y0 - 1.0), (*x, r.y0 - 3.0), (xt, r.y0 - 5.0)], Pen::Thin);
            b.text(xt + DIM * 0.35, r.y0 - 6.0, &num(*v), DIM, Anchor::Start, true, TextKind::Dim);
        }
        b.views.push(Rect { x0: r.x0 - 2.0, y0: r.y0 - 7.0 - widest(&hs), x1: r.x1 + 2.0, y1: r.y0 });
    }
    if !vs.is_empty() {
        let want: Vec<f64> = vs.iter().rev().map(|y| r.y1 - y * s).collect();
        for ((y, yt), v) in want.iter().zip(spread(&want, DIM + 1.2)).zip(vs.iter().rev()) {
            b.line(vec![(r.x1 + 1.0, *y), (r.x1 + 3.0, *y), (r.x1 + 5.0, yt)], Pen::Thin);
            b.text(r.x1 + 6.0, yt + DIM * 0.35, &num(*v), DIM, Anchor::Start, false, TextKind::Dim);
        }
        b.views.push(Rect { x0: r.x1, y0: r.y0 - 2.0, x1: r.x1 + 7.0 + widest(&vs), y1: r.y1 + 2.0 });
    }

    // The bends, down the right.
    if table > 0.0 {
        let tx = region.x1 - table + 6.0;
        let most = (((region.y1 - region.y0) / ROW) as usize).saturating_sub(1).max(1);
        let rows = f.folds.len().min(most);
        let mut y = region.y0;
        let row = |b: &mut Builder, y: f64, cells: [&str; 4], head: bool| {
            let mut x = tx;
            for (c, (_, w)) in cells.iter().zip(COLS) {
                b.label(x + 1.2, y + ROW - 1.6, c, if head { 2.0 } else { DIM * 0.95 }, Anchor::Start, !head);
                x += w;
            }
            b.line(vec![(tx, y + ROW), (x, y + ROW)], Pen::Thin);
        };
        row(&mut b, y, COLS.map(|c| c.0), true);
        for (i, fold) in f.folds.iter().take(rows).enumerate() {
            y += ROW;
            let angle = format!("{}°", num((fold.angle * 10.0).round() / 10.0));
            row(&mut b, y, [&letter(i), &angle, if fold.up { "UP" } else { "DOWN" }, &num(fold.r)], false);
        }
        b.taken.push(Rect { x0: tx, y0: region.y0, x1: region.x1, y1: y + ROW });
    }

    // Round holes by size, on the first of each.
    let mut sizes: Vec<(f64, Vec2, usize)> = Vec::new();
    for c in &f.cuts[1..] {
        if let Cut::Circle { at, r } = c {
            match sizes.iter_mut().find(|x| (x.0 - r).abs() < 0.005) {
                Some(x) => x.2 += 1,
                None => sizes.push((*r, *at, 1)),
            }
        }
    }
    let mid = ((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0);
    for (rad, at, n) in sizes {
        let c = on(at);
        let d = (c.0 - mid.0, c.1 - mid.1);
        let l = d.0.dhypot(d.1).max(1e-6);
        let says = if n > 1 { format!("{n}x Ø{}", num(2.0 * rad)) } else { format!("Ø{}", num(2.0 * rad)) };
        b.callout(c, s * rad, &[says], (d.0 / l, d.1 / l));
    }

    // What the pattern does not show, left of the title block.
    let mut notes = vec![format!("SHEET {} mm THICK", num(f.t))];
    notes.extend(f.after.iter().take(4).map(|a| format!("AFTER CUTTING: {}", a.replace('`', ""))));
    for (i, n) in notes.iter().enumerate() {
        let size = 2.5f64.min((tb.x0 - frame.x0 - 5.0) / (n.chars().count() as f64 * CHAR_W));
        b.label(frame.x0 + 3.0, tb.y0 + 4.0 + i as f64 * 5.0, n, size, Anchor::Start, i == 0);
    }
    Doc { w: sw, h: sh, items: b.items, scale: scale.to_string() }
}

/// The sheets of these parts: each part, and after it its flat pattern when it is bent. (One cut
/// flat is already drawn flat.)
pub fn sheets<'m>(model: &'m Model, parts: &[&'m PartModel], sheet: Sheet, date: &str) -> Vec<(&'m PartModel, bool, Doc)> {
    let bent = |p: &PartModel| model.makings.iter().find(|m| m.part == p.name).and_then(|m| m.flat.as_ref()?.as_ref().ok()).filter(|f| !f.folds.is_empty());
    let count = parts.iter().map(|p| 1 + bent(p).is_some() as usize).sum();
    let mut out: Vec<(&PartModel, bool, Doc)> = Vec::new();
    for &p in parts {
        let page = |i: usize| Options { sheet, date: date.into(), page: (i + 1, count) };
        if let Some(d) = drawing(model, p, &page(out.len())) {
            out.push((p, false, d));
        }
        if let Some(f) = bent(p) {
            let d = flat_drawing(model, p, f, &page(out.len()));
            out.push((p, true, d));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bent_part_has_a_second_sheet_with_its_bends() {
        let m = ploceus_eval::evaluate("part s material al5052 made: sheet {\n  b = box(80, 20, h: 2)\n  h = cut hole(d: 5) on b.top at {x: -20, y: 0} through\n  c = bend(90 deg, toward: +z, r: 3, at: 10)\n}\npart p material plywood made: cut {\n  b = box(80, 20, h: 6) at {x: 0, y: 60, z: 0}\n}\n");
        assert_eq!(m.errors(), 0);
        let all = sheets(&m, &drawn(&m), Sheet::A4, "2026-01-01");
        assert_eq!(all.iter().map(|x| (x.0.name.as_str(), x.1)).collect::<Vec<_>>(), [("s", false), ("s", true), ("p", false)]);
        let says: Vec<&str> = all[1].2.items.iter().filter_map(|i| if let Item::Text { s, .. } = i { Some(s.as_str()) } else { None }).collect();
        // Its size and the bend, from the corner; how it is bent; the hole; which sheet this is.
        for want in ["79.75", "20", "53.02", "A", "90°", "UP", "3", "Ø5", "A4 2/3", "FLAT PATTERN", "SHEET 2 mm THICK"] {
            assert!(says.contains(&want), "{want}: {says:?}");
        }
        let dxf = to_dxf(m.makings[0].flat.as_ref().unwrap().as_ref().unwrap());
        // Pairs of lines all through, one closed outline, one hole, one bend; no layer with nothing on it.
        assert_eq!(dxf.lines().count() % 2, 0);
        let count = |w: &str| dxf.lines().filter(|l| *l == w).count();
        assert_eq!((count("POLYLINE"), count("CIRCLE"), count("LINE"), count("VERTEX")), (1, 1, 1, 4));
        assert_eq!((count("BEND_UP"), count("BEND_DOWN")), (2, 0));
        assert!(dxf.ends_with("  0\nEOF\n"));
    }
}
