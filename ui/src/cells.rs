//! What there is to say of a thing, two to a row and set apart by hairlines: an icon at the left, the
//! figure or word itself in large type, and under that what it is or what else belongs to it.
//! Without an icon what it is comes first, over the value.

use std::sync::Arc;

use egui::{Align2, Color32, Galley, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::icons;
use crate::theme::{Theme, sans};
use crate::widgets::{galley, galley_elide, galley_lh, hline, put};

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    None,
    Icon(&'static str),
}

pub struct Cell {
    mark: Mark,
    label: String,
    value: String,
    unit: String,
    sub: String,
    ink: Option<Color32>,
    tip: String,
}

impl Cell {
    pub fn new(value: impl Into<String>) -> Self {
        Cell { mark: Mark::None, label: String::new(), value: value.into(), unit: String::new(), sub: String::new(), ink: None, tip: String::new() }
    }
    pub fn icon(mut self, icon: &'static str) -> Self {
        self.mark = Mark::Icon(icon);
        self
    }
    /// What it is, over the value.
    #[cfg(test)]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = unit.into();
        self
    }
    /// What else belongs to it, under the value.
    pub fn sub(mut self, sub: impl Into<String>) -> Self {
        self.sub = sub.into();
        self
    }
    pub fn ink(mut self, ink: Color32) -> Self {
        self.ink = Some(ink);
        self
    }
    #[cfg(test)]
    pub fn value(&self) -> &str {
        &self.value
    }
    #[cfg(test)]
    pub fn under(&self) -> &str {
        &self.sub
    }
    /// What it is, when pointed at.
    pub fn tip(mut self, tip: impl Into<String>) -> Self {
        self.tip = tip.into();
        self
    }
}

/// Over and under what a cell says.
const PAD: f32 = 12.0;
/// From the middle of the rows to the words at either side.
const GUTTER: f32 = 14.0;
/// The icon and the room after it.
const MARK: f32 = 30.0;
const LABEL: f32 = 18.0;
const VALUE: f32 = 24.0;
const SUB: f32 = 17.0;
/// Large type, and what it goes down to for all of the values to fit (they are all of one size).
const SIZES: [f32; 3] = [19.0, 17.0, 15.0];

fn unit_font(size: f32) -> egui::FontId {
    sans(size * 0.72, 500)
}

/// How far a value and its unit go.
fn wide(ui: &Ui, c: &Cell, size: f32) -> f32 {
    let of = |s: &str, f| if s.is_empty() { 0.0 } else { galley(ui, s, f, Color32::WHITE).size().x };
    of(&c.value, sans(size, 600)) + if c.unit.is_empty() { 0.0 } else { space(&c.unit) + of(&c.unit, unit_font(size)) }
}

fn space(unit: &str) -> f32 {
    if unit == "°" { 0.0 } else { 4.0 }
}

/// How tall the lines over and under a cell's value are.
fn words(c: &Cell) -> f32 {
    (if c.label.is_empty() { 0.0 } else { LABEL }) + if c.sub.is_empty() { 0.0 } else { SUB }
}

/// Rows of cells laid out in a width.
pub struct Laid {
    size: f32,
    /// Room for icons at the left.
    mark: f32,
    /// Each row's cells, its height, and the value over several lines where it needs the whole row.
    rows: Vec<(Vec<usize>, f32, Option<Arc<Galley>>)>,
    pub height: f32,
}

pub fn lay(ui: &Ui, w: f32, cells: &[Cell]) -> Laid {
    let mark = if cells.iter().any(|c| c.mark != Mark::None) { MARK } else { 0.0 };
    let half = w / 2.0 - GUTTER - mark;
    let least = SIZES[SIZES.len() - 1];
    // A value too long for half a row has one of its own.
    let long: Vec<bool> = cells.iter().map(|c| wide(ui, c, least) > half).collect();
    let fits = |s: f32| cells.iter().zip(&long).all(|(c, l)| *l || wide(ui, c, s) <= half);
    let size = SIZES.into_iter().find(|s| fits(*s)).unwrap_or(least);
    let mut rows: Vec<(Vec<usize>, f32, Option<Arc<Galley>>)> = vec![];
    for (i, c) in cells.iter().enumerate() {
        let words = words(c);
        if long[i] {
            let g = galley_lh(ui, &format!("{}{}{}", c.value, if c.unit.is_empty() { "" } else { " " }, c.unit), sans(least, 600), Color32::PLACEHOLDER, w - mark, 20.0, usize::MAX);
            let h = 2.0 * PAD + words + g.size().y.max(VALUE);
            rows.push((vec![i], h, Some(g)));
            continue;
        }
        let h = 2.0 * PAD + words + VALUE;
        match rows.last_mut() {
            Some((row, tall, None)) if row.len() == 1 => {
                row.push(i);
                *tall = tall.max(h);
            }
            _ => rows.push((vec![i], h, None)),
        }
    }
    Laid { size, mark, height: rows.iter().map(|r| r.1).sum(), rows }
}

/// The cells from `at` down. Returns where each is.
pub fn paint(ui: &mut Ui, at: Pos2, w: f32, cells: &[Cell], laid: &Laid, t: &Theme) -> Vec<Rect> {
    let mut out = vec![];
    let mut y = at.y;
    for (k, (row, h, long)) in laid.rows.iter().enumerate() {
        if k > 0 {
            hline(ui.painter(), at.x, at.x + w, y, t.line);
        }
        for (side, &i) in row.iter().enumerate() {
            let c = &cells[i];
            let left = at.x + if side == 0 { 0.0 } else { w / 2.0 + GUTTER };
            let right = if row.len() == 1 && long.is_some() { at.x + w } else if side == 0 { at.x + w / 2.0 - GUTTER } else { at.x + w };
            if side > 0 {
                ui.painter().vline(at.x + w / 2.0, y + PAD..=y + h - PAD, Stroke::new(1.0, t.line));
            }
            let area = Rect::from_min_max(pos2(left, y), pos2(right, y + h));
            let p = ui.painter();
            let (x, room) = (left + laid.mark, right - left - laid.mark);
            // What it says is in the middle of the row, and its icon in the middle of that.
            let says = words(c) + long.as_ref().map_or(VALUE, |g| g.size().y.max(VALUE));
            let mut top = y + (h - says) / 2.0;
            let mid = y + h / 2.0;
            if !c.label.is_empty() {
                put(p, pos2(x, top - 1.0), Align2::LEFT_TOP, galley_elide(ui, &c.label, sans(12.5, 500), t.text2, room));
                top += LABEL;
            }
            let (line, ink) = (top + VALUE / 2.0, c.ink.unwrap_or(t.text));
            match c.mark {
                Mark::Icon(icon) => icons::paint(p, icon, pos2(left + 9.0, mid), 18.0, c.ink.unwrap_or(t.text2)),
                Mark::None => {}
            }
            if let Some(g) = long {
                let tall = g.size().y;
                p.galley(pos2(x, top + (VALUE - tall).max(0.0) / 2.0), g.clone(), ink);
                top += tall.max(VALUE);
            } else {
                let end = put(p, pos2(x, line), Align2::LEFT_CENTER, galley(ui, c.value.as_str(), sans(laid.size, 600), ink)).right();
                if !c.unit.is_empty() {
                    put(p, pos2(end + space(&c.unit), line + laid.size * 0.09), Align2::LEFT_CENTER, galley(ui, c.unit.as_str(), unit_font(laid.size), t.text2));
                }
                top += VALUE;
            }
            if !c.sub.is_empty() {
                put(p, pos2(x, top + 2.0), Align2::LEFT_TOP, galley_elide(ui, &c.sub, sans(12.0, 500), t.text2, room));
            }
            if !c.tip.is_empty() {
                ui.interact(area, ui.scope_id().with(("cell", i, &c.tip)), Sense::hover()).on_hover_text(&c.tip);
            }
            out.push(area);
        }
        y += h;
    }
    out
}

/// The cells where the next thing in `ui` goes, over its width.
pub fn add(ui: &mut Ui, cells: &[Cell], t: &Theme) -> Vec<Rect> {
    let w = ui.available_width();
    let laid = lay(ui, w, cells);
    let (r, _) = ui.allocate_exact_size(vec2(w, laid.height), Sense::hover());
    paint(ui, r.min, w, cells, &laid, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_to_a_row_and_a_long_one_on_its_own() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut seen = vec![];
        for _ in 0..2 {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                let cells = [
                    Cell::new("PLA").icon(icons::LAYERS).sub("162 g"),
                    Cell::new("3D printed").icon(icons::PRINTER),
                    Cell::new("2 pieces").icon(icons::BOXES),
                    Cell::new("Body › Eye front, Body › Eye back, Body › Tail").label("Goes in"),
                    Cell::new("6").unit("mm").label("Diameter"),
                ];
                let l = lay(ui, 280.0, &cells);
                seen = l.rows.iter().map(|r| (r.0.clone(), r.2.is_some())).collect();
                assert!((l.height - l.rows.iter().map(|r| r.1).sum::<f32>()).abs() < 0.01);
                assert_eq!(paint(ui, Pos2::ZERO, 280.0, &cells, &l, &crate::widgets::theme(ui.ctx())).len(), cells.len());
            });
            out.textures_delta.clear();
        }
        assert_eq!(seen, [(vec![0, 1], false), (vec![2], false), (vec![3], true), (vec![4], false)]);
    }
}
