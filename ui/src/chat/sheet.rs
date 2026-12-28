//! A file of comma-separated values as a spreadsheet: columns by letter and rows by number that stay
//! in view while it scrolls, and a cell that is picked with a click, shown whole and copied.

use super::*;
use std::cell::OnceCell;

/// More of a sheet is read than of a text: only what is seen of it is laid out.
pub(super) const MOST: usize = 8 << 20;
const ROW: f32 = 28.0;
const HEAD: f32 = 28.0;
const PAD: f32 = 10.0;
/// The columns' widths: at least, at most, and where there is nothing in them.
const WIDE: (f32, f32, f32) = (64.0, 320.0, 96.0);
/// How wide a picked cell is that has more in it than it shows.
const WHOLE: f32 = 360.0;

pub(super) struct Sheet {
    rows: Vec<Vec<String>>,
    /// The first row says what the columns are.
    head: bool,
    /// How wide its columns are, once it was drawn.
    wide: OnceCell<Vec<f32>>,
}

/// Rows of cells. `mark` is what parts them.
fn cells(text: &str, mark: char) -> Vec<Vec<String>> {
    // (A file from a country with decimal commas has its cells apart by semicolons.)
    let first = text.lines().next().unwrap_or("");
    let mark = if mark == ',' && first.matches(';').count() > first.matches(',').count() { ';' } else { mark };
    let mut rows: Vec<Vec<String>> = vec![vec![String::new()]];
    let mut quoted = false;
    let mut all = text.trim_end_matches(['\n', '\r', ' ']).chars().peekable();
    while let Some(c) = all.next() {
        let row = rows.last_mut().unwrap();
        let cell = row.last_mut().unwrap();
        match c {
            '"' if quoted && all.peek() == Some(&'"') => cell.extend(all.next()),
            '"' if quoted || cell.trim().is_empty() => {
                quoted = !quoted;
                if quoted {
                    cell.clear();
                }
            }
            '\n' if !quoted => rows.push(vec![String::new()]),
            c if c == mark && !quoted => row.push(String::new()),
            c => cell.push(c),
        }
    }
    rows.iter_mut().flatten().for_each(|c| *c = c.trim().to_string());
    rows
}

/// Whether a cell is a number, which stands at its right: with a sign, a currency or a percent too.
fn number(s: &str) -> bool {
    let s = s.trim_start_matches(['-', '+', '−', '$', '€', '£', '¥', ' ']).trim_end_matches(['%', '€', '$', ' ']);
    s.starts_with(|c: char| c.is_ascii_digit() || c == '.') && s.contains(|c: char| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | 'e' | 'E' | '-' | '+')) && s.matches('-').count() < 2 && s.matches('.').count() < 2
}

/// The name of column `n` (from 0): A to Z, then AA.
fn letters(n: usize) -> String {
    let last = (b'A' + (n % 26) as u8) as char;
    if n < 26 { last.to_string() } else { format!("{}{last}", letters(n / 26 - 1)) }
}

impl Sheet {
    pub(super) fn read(text: &str, mark: char) -> Sheet {
        let rows = cells(text, mark);
        let head = rows.len() > 1 && rows[0].iter().any(|c| !c.is_empty()) && !rows[0].iter().any(|c| number(c));
        Sheet { rows, head, wide: OnceCell::new() }
    }

    fn cell(&self, row: usize, col: usize) -> &str {
        self.rows.get(row).and_then(|r| r.get(col)).map_or("", String::as_str)
    }

    fn font(&self, row: usize) -> FontId {
        sans(13.0, if self.head && row == 0 { 600 } else { 440 })
    }

    /// The columns' widths, for what is longest in each.
    fn wide(&self, ui: &Ui) -> &[f32] {
        self.wide.get_or_init(|| {
            let n = self.rows.iter().map(Vec::len).max().unwrap_or(0);
            let mut longest = vec![(0, 0); n];
            for (y, row) in self.rows.iter().enumerate() {
                for (x, c) in row.iter().enumerate() {
                    longest[x] = longest[x].max((c.chars().count(), y));
                }
            }
            let width = |y: usize, x: usize| galley(ui, self.line(y, x).chars().take(80).collect::<String>(), self.font(y), Color32::WHITE).size().x;
            longest.iter().enumerate().map(|(x, (_, y))| (width(*y, x).max(width(0, x)) + 2.0 * PAD + 4.0).ceil().clamp(WIDE.0, WIDE.1)).collect()
        })
    }

    /// What is in a cell, on one line.
    fn line(&self, row: usize, col: usize) -> String {
        self.cell(row, col).split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// How wide the row numbers are.
    fn side(&self) -> f32 {
        (self.rows.len().to_string().len() as f32 * 8.0 + 20.0).max(44.0)
    }

    /// How large it is, whole.
    pub(super) fn size(&self, ui: &Ui) -> egui::Vec2 {
        vec2(self.side() + self.wide(ui).iter().sum::<f32>(), HEAD + self.rows.len() as f32 * ROW) + vec2(2.0, 2.0)
    }

    /// Draw it in `r`, and let it be scrolled there. `picked`: the cell that is, by its row and column.
    /// `round`: its corners (none, and it has no edge of its own). `keys`: they are for it.
    pub(super) fn show(&self, ui: &mut Ui, t: &Theme, r: Rect, picked: &mut Option<(usize, usize)>, round: f32, keys: bool) {
        let wide = self.wide(ui).to_vec();
        ui.painter().rect_filled(r, cr(round), t.bg);
        let inner = r.shrink(round.min(1.0));
        let grid = Rect::from_min_max(inner.min + vec2(self.side(), HEAD), inner.max);
        // Where each column begins, on past the last to the edge of the sheet, as in any spreadsheet.
        let mut at = vec![0.0];
        for w in &wide {
            at.push(at[at.len() - 1] + w);
        }
        while at[at.len() - 1] < grid.width() {
            at.push(at[at.len() - 1] + WIDE.2);
        }
        let own = at[wide.len()].max(grid.width());
        let rows = self.rows.len().max((grid.height() / ROW).ceil() as usize);
        let total = vec2(own, (self.rows.len() as f32 * ROW).max(grid.height()));
        let by = if keys { papers::keys(ui.ctx(), ROW, grid.height() - ROW) } else { 0.0 };
        let (line, soft) = (Stroke::new(1.0, t.line2), Stroke::new(1.0, t.line));
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(grid).id_salt("sheet"));
        inside.set_clip_rect(grid.intersect(ui.clip_rect()));
        let out = egui::ScrollArea::both().id_salt("cells").auto_shrink([false, false]).show_viewport(&mut inside, |ui, seen| {
            if by != 0.0 {
                ui.scroll_with_delta(vec2(0.0, by));
            }
            let (all, _) = ui.allocate_exact_size(total, Sense::hover());
            let o = all.min;
            let resp = ui.interact(all.intersect(grid), ui.scope_id().with("cell"), Sense::click());
            let p = ui.painter();
            let (y0, y1) = ((seen.top() / ROW).max(0.0) as usize, ((seen.bottom() / ROW).ceil() as usize).min(rows));
            let cols: Vec<usize> = (0..at.len() - 1).filter(|x| at[x + 1] > seen.left() && at[*x] < seen.right()).collect();
            let spot = |y: usize, x: usize| Rect::from_min_max(o + vec2(at[x], y as f32 * ROW), o + vec2(at[x + 1], (y + 1) as f32 * ROW));
            if self.head && y0 == 0 {
                p.rect_filled(Rect::from_min_size(o, vec2(total.x, ROW)), 0.0, t.bg1);
            }
            for y in y0..y1 {
                for x in cols.iter().copied().filter(|x| *x < wide.len()) {
                    let text = self.line(y, x);
                    if text.is_empty() {
                        continue;
                    }
                    let q = spot(y, x).shrink2(vec2(PAD, 0.0));
                    // (What a column of numbers is called stands over them.)
                    let right = number(&text) || self.head && y == 0 && number(self.cell(1, x));
                    let g = widgets::galley_elide(ui, &text.chars().take(200).collect::<String>(), self.font(y), t.text, q.width());
                    let (pos, align) = if right { (q.right_center(), Align2::RIGHT_CENTER) } else { (q.left_center(), Align2::LEFT_CENTER) };
                    put(p, pos, align, g);
                }
                p.hline(grid.x_range(), o.y + (y + 1) as f32 * ROW, soft);
            }
            for x in &cols {
                p.vline(o.x + at[x + 1], grid.y_range(), soft);
            }
            if resp.clicked()
                && let Some(c) = resp.interact_pointer_pos()
            {
                let (y, x) = (((c.y - o.y) / ROW) as usize, at.partition_point(|a| *a <= c.x - o.x).saturating_sub(1));
                *picked = (y < self.rows.len() && x < wide.len()).then_some((y, x)).filter(|c| Some(*c) != *picked);
                if let Some((y, x)) = *picked {
                    ui.scroll_to_rect(spot(y, x), None);
                }
            }
            if let Some((y, x)) = *picked {
                // All that is in it, over its neighbours where it does not fit.
                let q = spot(y, x);
                let text = self.cell(y, x);
                let room = q.width() - 2.0 * PAD;
                let fits = !text.contains('\n') && galley(ui, text, self.font(y), t.text).size().x <= room;
                let mut q = q;
                if !fits {
                    let g = lh(ui, text, self.font(y), t.text, room.max(WHOLE), 19.0);
                    q = Rect::from_min_size(q.min, vec2(g.size().x + 2.0 * PAD, g.size().y + 10.0).max(q.size()));
                    // (On the side where there is room for it, clear of the scroll bars.)
                    let view = ui.clip_rect();
                    q = q.translate(vec2((view.right() - 3.0 - q.right()).min(0.0), (view.bottom() - 3.0 - q.bottom()).min(0.0)));
                    widgets::shadows(p, q, cr(3.0), &t.shadow());
                    p.rect_filled(q, cr(3.0), t.surface);
                    p.galley(q.min + vec2(PAD, 5.0), g, t.text);
                }
                p.rect_stroke(q.expand(0.5), cr(3.0), Stroke::new(2.0, hex(0x5377d1)), StrokeKind::Middle);
                if keys && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
                    ui.ctx().copy_text(text.to_string());
                }
            }
        });
        let off = out.state.clamped_offset();
        // The letters and the numbers stay where they are.
        let corner = (round - 1.0).max(0.0) as u8;
        let p = ui.painter();
        let top = Rect::from_min_max(inner.min, pos2(inner.right(), grid.top()));
        let side = Rect::from_min_max(pos2(inner.left(), grid.top()), pos2(grid.left(), inner.bottom()));
        p.rect_filled(top, egui::CornerRadius { nw: corner, ne: corner, sw: 0, se: 0 }, t.bg2);
        p.rect_filled(side, egui::CornerRadius { nw: 0, ne: 0, sw: corner, se: 0 }, t.bg2);
        let name = |on: bool| (sans(12.0, if on { 640 } else { 500 }), if on { t.text } else { t.text2 });
        let tp = p.with_clip_rect(Rect::from_min_max(pos2(grid.left(), top.top()), top.max).intersect(p.clip_rect()));
        for x in 0..at.len() - 1 {
            let (a, b) = (grid.left() + at[x] - off.x, grid.left() + at[x + 1] - off.x);
            if b < grid.left() || a > grid.right() {
                continue;
            }
            let (font, color) = name(picked.is_some_and(|c| c.1 == x));
            put(&tp, pos2((a + b) / 2.0, top.center().y), Align2::CENTER_CENTER, galley(ui, letters(x), font, color));
            tp.vline(b, top.y_range(), line);
        }
        let sp = p.with_clip_rect(side.intersect(p.clip_rect()));
        for y in (off.y / ROW) as usize..rows {
            let a = grid.top() + y as f32 * ROW - off.y;
            if a > grid.bottom() {
                break;
            }
            let (font, color) = name(picked.is_some_and(|c| c.0 == y));
            put(&sp, pos2(side.center().x, a + ROW / 2.0), Align2::CENTER_CENTER, galley(ui, (y + 1).to_string(), font, color));
            sp.hline(side.x_range(), a + ROW, line);
        }
        p.hline(inner.x_range(), grid.top(), line);
        p.vline(grid.left(), inner.y_range(), line);
        if round > 0.0 {
            p.rect_stroke(r, cr(round), line, StrokeKind::Inside);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_are_told_apart() {
        assert_eq!(cells("Part,Qty\n\"Screw, M3\",12\n\"a \"\"b\"\"\", 3\n\"two\nlines\",\n", ','), [["Part", "Qty"], ["Screw, M3", "12"], ["a \"b\"", "3"], ["two\nlines", ""]]);
        assert_eq!(cells("a;b\n1,5;2\n", ','), [["a", "b"], ["1,5", "2"]]);
        assert_eq!(cells("a\tb, c\n", '\t'), [["a", "b, c"]]);
        // (An inch mark inside a cell is one.)
        assert_eq!(cells("1/4\" bolt,2", ','), [["1/4\" bolt", "2"]]);
    }

    #[test]
    fn numbers_and_a_head_are_told() {
        for n in ["12", "-3.5", "1,200.00", "$4.99", "12 %", "1.5e-3", ".5", "1,5 €"] {
            assert!(number(n), "{n}");
        }
        for w in ["", "M3", "3 mm", "2026-12-28", "1.2.3", "inf", "nan", "-", "12a", "e5"] {
            assert!(!number(w), "{w}");
        }
        assert!(Sheet::read("Part,Qty\na,1", ',').head);
        assert!(!Sheet::read("1,2\n3,4", ',').head && !Sheet::read("Part,Qty", ',').head);
        assert_eq!([0, 25, 26, 51, 52, 701, 702].map(letters), ["A", "Z", "AA", "AZ", "BA", "ZZ", "AAA"]);
    }
}
