//! The sheet a flat pattern is drawn on: what is cut, where it is bent and how, for the shop that
//! folds it. (The cutter reads the DXF.)

use crate::layout::{Mark, round_call};
use crate::*;
use ploceus_eval::making::pattern::{Cut, Flat};
use ploceus_kernel::par::map;

/// Rows of the table of bends, and its columns' widths.
const ROW: f64 = 5.2;
const COLS: [(&str, f64); 4] = [("BEND", 13.0), ("ANGLE", 17.0), ("DIRECTION", 19.0), ("INSIDE R", 17.0)];

/// A bend's name on the sheet: A, B, … Z, A1, B1, …
fn letter(i: usize) -> String {
    let c = (b'A' + (i % 26) as u8) as char;
    if i < 26 { c.to_string() } else { format!("{c}{}", i / 26) }
}

pub fn flat_drawing(model: &Model, part: &PartModel, f: &Flat, opts: &Options) -> Doc {
    let _inches = ploceus_eval::precision::in_inches(model.inches);
    let paper = Paper::of(opts.sheet);
    let (region, tb, frame) = (paper.region, paper.title, paper.frame);
    let table = if f.folds.is_empty() { 0.0 } else { COLS.iter().map(|c| c.1).sum::<f64>() + 8.0 };
    let (wide, high) = (region.x1 - region.x0, region.y1 - region.y0);
    // Under the table of bends across the whole sheet, or beside it: how far down it starts, and
    // the room it has there.
    let head = if table > 0.0 { (f.folds.len() + 1) as f64 * ROW + 6.0 } else { 0.0 };
    let places = [(head, (wide, high - head)), (0.0, (wide - table, high))];
    // The largest scale it fits at with its sizes, in the first of those that has the room.
    let mut last = None;
    'all: for (s, scale) in SCALES.iter() {
        if s * f.size.x > wide || s * f.size.y > high {
            continue;
        }
        let p = pattern(f, *s);
        let e = p.extent();
        for (down, room) in places {
            if e.x1 - e.x0 <= room.0 && e.y1 - e.y0 <= room.1 {
                last = Some((p, e, *scale, down, room));
                break 'all;
            }
        }
    }
    let (p, e, scale, down, room) = last.unwrap_or_else(|| {
        let (s, scale) = SCALES[SCALES.len() - 1];
        let p = pattern(f, s);
        let e = p.extent();
        (p, e, scale, 0.0, places[1].1)
    });
    let mut b = Builder::local(region);
    b.line(paper.border(), Pen::Frame);
    title_block(&mut b, tb, model, part, opts, scale);
    let (dx, dy) = ((region.x0 + (room.0 - (e.x1 - e.x0)) / 2.0).max(region.x0) - e.x0, region.y0 + down + ((room.1 - (e.y1 - e.y0)) / 2.0).max(0.0) - e.y0);
    b.items.extend(p.moved(dx, dy));

    // The bends, down the right.
    if table > 0.0 {
        let tx = region.x1 - table + 8.0;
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
            let angle = format!("{}°", plain((fold.angle * 10.0).round() / 10.0));
            row(&mut b, y, [&letter(i), &angle, if fold.up { "UP" } else { "DOWN" }, &num(fold.r)], false);
        }
    }

    // What the pattern does not show, left of the title block.
    let mut notes = vec![format!("SHEET {} {} THICK", num(f.t), if model.inches { "INCH" } else { "mm" })];
    notes.extend(f.after.iter().take(4).map(|a| format!("AFTER CUTTING: {}", a.replace('`', ""))));
    for (i, n) in notes.iter().enumerate() {
        let size = 2.5f64.min((tb.x0 - frame.x0 - 5.0) / (1.06 * text_w(n, 1.0)).max(1e-6));
        b.label(frame.x0 + 3.0, tb.y0 + 4.0 + i as f64 * 5.0, n, size, Anchor::Start, i == 0);
    }
    Doc { w: paper.w, h: paper.h, items: b.items, scale: scale.to_string() }
}

/// The pattern with its sizes, its outline's top left corner at (0, 0).
fn pattern(f: &Flat, s: f64) -> Builder {
    let r = Rect { x0: 0.0, y0: 0.0, x1: s * f.size.x, y1: s * f.size.y };
    let on = |p: Vec2| (s * p.x, r.y1 - s * p.y);
    let mut b = Builder::local(r);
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
        // Its letter a quarter of the way along, off the crossings in the middle, beside the line.
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        let long = dx.dhypot(dy).max(1e-9);
        // To the right of an upright line, over a level one.
        let n = (dy / long, -dx / long);
        let turn = if (n.0.abs() > n.1.abs() && n.0 < 0.0) || (n.0.abs() <= n.1.abs() && n.1 > 0.0) { -DIM } else { DIM };
        let at = (p.0 + 0.25 * dx + n.0 * turn, p.1 + 0.25 * dy + n.1 * turn + DIM * 0.4);
        b.text(at.0, at.1, &letter(i), DIM * 1.2, Anchor::Middle, false, TextKind::Label);
    }

    // Where the bends and the round holes are, from the lower left corner.
    let (mut hs, mut vs) = (vec![0.0], vec![0.0]);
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
    let mark = |at: f64, v: f64| Mark { at, says: num(v), exact: false, from: None };
    b.places_along(&hs.iter().map(|x| mark(s * x, *x)).collect::<Vec<_>>(), false, 0.0);
    b.places_beside(&vs.iter().rev().map(|y| mark(r.y1 - s * y, *y)).collect::<Vec<_>>(), false);
    // Its size on the sides those leave free.
    let (y, at) = if hs.is_empty() { (r.y1, r.y1 + 8.0) } else { (r.y0, r.y0 - 8.0) };
    b.hdim(r.x0, r.x1, y, at, &num(f.size.x));
    let (x, at) = if vs.is_empty() { (r.x0, r.x0 - 8.0) } else { (r.x1, r.x1 + 11.0) };
    b.vdim(r.y0, r.y1, x, at, &num(f.size.y));

    // Round holes by size.
    let mut sizes: Vec<(f64, Vec<Vec2>)> = Vec::new();
    for c in &f.cuts[1..] {
        if let Cut::Circle { at, r } = c {
            match sizes.iter_mut().find(|x| (x.0 - r).abs() < 0.005) {
                Some(x) => x.1.push(*at),
                None => sizes.push((*r, vec![*at])),
            }
        }
    }
    let calls = sizes.into_iter().map(|(rad, at)| {
        let says = format!("Ø{}", num(2.0 * rad));
        round_call(if at.len() > 1 { format!("{}x {says}", at.len()) } else { says }, at.into_iter().map(|p| (on(p), s * rad)).collect(), &r)
    });
    b.callouts(calls.collect());
    let y = b.extent().y1 + 6.0;
    b.name_view("FLAT PATTERN", y);
    b
}

/// Which of a part's sheets one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The part, or the next of the sheets it takes.
    Part(usize),
    /// Its flat pattern.
    Flat,
}

impl Kind {
    /// What it adds to a file's name.
    pub fn suffix(self) -> String {
        match self {
            Kind::Part(0) => String::new(),
            Kind::Part(i) => format!("-{}", i + 1),
            Kind::Flat => "-flat".into(),
        }
    }
}

pub struct Page<'m> {
    pub part: &'m PartModel,
    pub kind: Kind,
    pub doc: Doc,
}

/// Every sheet of these parts, in order: each part, then its flat pattern where it is bent.
pub fn sheets<'m>(model: &'m Model, parts: &[&'m PartModel], sheet: Sheet, date: &str) -> Vec<Page<'m>> {
    sheets_of(model, &parts.iter().map(|p| (*p, None)).collect::<Vec<_>>(), sheet, date)
}

/// [`sheets`], each part's saying how many to make of it.
pub fn sheets_of<'m>(model: &'m Model, parts: &[(&'m PartModel, Option<Copies>)], sheet: Sheet, date: &str) -> Vec<Page<'m>> {
    let bent = |p: &PartModel| model.makings.iter().find(|m| m.part == p.name).and_then(|m| m.flat.as_ref()?.as_ref().ok()).filter(|f| !f.folds.is_empty());
    // (How many there are is known once they are drawn.)
    let each = map(parts, |(part, copies)| {
        let part = *part;
        let opts = Options { sheet, date: date.into(), page: (0, 0), copies: copies.clone() };
        let mut out: Vec<Page> = drawing(model, part, &opts).into_iter().enumerate().map(|(i, doc)| Page { part, kind: Kind::Part(i), doc }).collect();
        if let Some(f) = bent(part) {
            out.push(Page { part, kind: Kind::Flat, doc: flat_drawing(model, part, f, &opts) });
        }
        out
    });
    let mut out: Vec<Page> = each.into_iter().flatten().collect();
    let count = out.len();
    let blank = format!("{} 0/0", sheet.name());
    for (i, p) in out.iter_mut().enumerate() {
        for it in &mut p.doc.items {
            if let Item::Text { s, .. } = it
                && *s == blank
            {
                *s = format!("{} {}/{count}", sheet.name(), i + 1);
            }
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
        assert_eq!(all.iter().map(|x| (x.part.name.as_str(), x.kind)).collect::<Vec<_>>(), [("s", Kind::Part(0)), ("s", Kind::Flat), ("p", Kind::Part(0))]);
        let says: Vec<&str> = all[1].doc.items.iter().filter_map(|i| if let Item::Text { s, .. } = i { Some(s.as_str()) } else { None }).collect();
        // Its size and the bend, from the corner; how it is bent; the hole; which sheet this is.
        for want in ["79.75", "20", "53.02", "A", "90°", "UP", "3", "Ø5", "A4 2/3", "FLAT PATTERN", "SHEET 2 mm THICK"] {
            assert!(says.contains(&want), "{want}: {says:?}");
        }
        // As large as fits, and the letter clear of its line.
        assert_eq!(all[1].doc.scale, "2:1");
        let letter = all[1].doc.items.iter().find_map(|i| match i { Item::Text { x, y, s, size, anchor, vertical, .. } if s == "A" && *size > DIM => Some(Builder::text_rect(*x, *y, s, *size, *anchor, *vertical)), _ => None }).unwrap();
        let on = |p: &(f64, f64)| p.0 > letter.x0 && p.0 < letter.x1;
        assert!(!all[1].doc.items.iter().any(|i| matches!(i, Item::Line { pts, pen: Pen::Hidden } if pts.iter().any(on))));
        let dxf = to_dxf(m.makings[0].flat.as_ref().unwrap().as_ref().unwrap(), false);
        // Pairs of lines all through, one closed outline, one hole, one bend; no layer with nothing on it.
        assert_eq!(dxf.lines().count() % 2, 0);
        let count = |w: &str| dxf.lines().filter(|l| *l == w).count();
        assert_eq!((count("POLYLINE"), count("CIRCLE"), count("LINE"), count("VERTEX")), (1, 1, 1, 4));
        assert_eq!((count("BEND_UP"), count("BEND_DOWN")), (2, 0));
        assert!(dxf.ends_with("  0\nEOF\n"));
        // In inches: said so in the header, and sized so.
        let inch = to_dxf(m.makings[0].flat.as_ref().unwrap().as_ref().unwrap(), true);
        assert!(dxf.contains("$INSUNITS\n 70\n4\n") && inch.contains("$INSUNITS\n 70\n1\n"), "{}", &inch[..200]);
        assert!(inch.contains("3.139") && !inch.contains("79.75"), "{inch}");
    }
}
