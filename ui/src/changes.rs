//! What is not saved yet, file by file: each one's text as it was saved last beside its text now,
//! line by line. Save says how much it is, and Code shows it.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Align2, Color32, CursorIcon, FontId, Rect, Sense, Ui, pos2, vec2};

use crate::app::App;
use crate::theme::{Theme, mono, sans};
use crate::widgets::{self, galley, put};

/// Lines of one text that are, or are not, in the other.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Line {
    /// In both: its places in the one before and the one now, from 0.
    Same(usize, usize),
    Gone(usize),
    New(usize),
}

/// A file that is not as it was saved.
pub struct Change {
    pub path: PathBuf,
    /// As it is said: its place in the design's folder.
    pub name: String,
    was: String,
    now: String,
    pub lines: Vec<Line>,
    pub added: usize,
    pub gone: usize,
    /// How many places it changed in.
    pub places: usize,
}

impl Change {
    fn new(path: PathBuf, name: String, was: String, now: String) -> Self {
        let lines = compare(&was, &now);
        let count = |f: fn(&Line) -> bool| lines.iter().filter(|l| f(l)).count();
        let (added, gone) = (count(|l| matches!(l, Line::New(_))), count(|l| matches!(l, Line::Gone(_))));
        // (Only how it ends is another: that is a change too.)
        let places = lines.chunk_by(|a, b| same(a) == same(b)).filter(|c| !same(&c[0])).count().max(1);
        Change { path, name, was, now, lines, added, gone, places }
    }

    /// "+3 −1".
    pub fn says(&self) -> String {
        [('+', self.added), ('−', self.gone)].iter().filter(|n| n.1 > 0).map(|n| format!("{}{}", n.0, n.1)).collect::<Vec<_>>().join(" ")
    }

    /// The lines of its text now that are new or other ones (from, to, and whether they took the
    /// place of any), and those that lines are gone before.
    pub fn marks(&self) -> (Vec<(usize, usize, bool)>, Vec<usize>) {
        let (mut on, mut cut) = (vec![], vec![]);
        let mut next = 0;
        for run in self.lines.chunk_by(|a, b| same(a) == same(b)) {
            let new = run.iter().filter(|l| !matches!(l, Line::Gone(_))).count();
            if !same(&run[0]) {
                if new == 0 { cut.push(next) } else { on.push((next, next + new, new < run.len())) }
            }
            next += new;
        }
        (on, cut)
    }
}

fn same(l: &Line) -> bool {
    matches!(l, Line::Same(..))
}

/// The fewest lines taken out of `a` and put in that make it `b` (Myers). Where it would be very
/// many, all between the first and the last that differ.
fn compare(a: &str, b: &str) -> Vec<Line> {
    const MOST: isize = 1000;
    let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (mid_a, mid_b) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let (n, m) = (mid_a.len() as isize, mid_b.len() as isize);
    let most = (n + m).min(MOST);
    // How far each diagonal came, before each step.
    let mut far = vec![0isize; 2 * most as usize + 3];
    let at = |k: isize| (k + most + 1) as usize;
    let mut steps: Vec<Vec<isize>> = vec![];
    let mut done = false;
    'all: for d in 0..=most {
        steps.push(far[at(-d - 1)..=at(d + 1)].to_vec());
        for k in (-d..=d).step_by(2) {
            let mut x = if k == -d || (k != d && far[at(k - 1)] < far[at(k + 1)]) { far[at(k + 1)] } else { far[at(k - 1)] + 1 };
            while x < n && x - k < m && mid_a[x as usize] == mid_b[(x - k) as usize] {
                x += 1;
            }
            far[at(k)] = x;
            if x >= n && x - k >= m {
                done = true;
                break 'all;
            }
        }
    }
    let mut mid = vec![];
    if done {
        // Back the way it came.
        let (mut x, mut y) = (n, m);
        for (d, was) in steps.iter().enumerate().rev() {
            let d = d as isize;
            let far = |k: isize| was[(k + d + 1) as usize];
            let k = x - y;
            let up = k == -d || (k != d && far(k - 1) < far(k + 1));
            let from = if up { k + 1 } else { k - 1 };
            let (px, py) = if d == 0 { (0, 0) } else { (far(from), far(from) - from) };
            while x > px && y > py {
                (x, y) = (x - 1, y - 1);
                mid.push(Line::Same(head + x as usize, head + y as usize));
            }
            if d > 0 {
                mid.push(if up { Line::New(head + py as usize) } else { Line::Gone(head + px as usize) });
                (x, y) = (px, py);
            }
        }
        mid.reverse();
    } else {
        mid.extend((0..mid_a.len()).map(|i| Line::Gone(head + i)).chain((0..mid_b.len()).map(|i| Line::New(head + i))));
    }
    // (Of lines that took the place of others, those that went come first.)
    for run in mid.chunk_by_mut(|a, b| same(a) == same(b)) {
        run.sort_by_key(|l| matches!(l, Line::New(_)));
    }
    let end = (a.len() - tail, b.len() - tail);
    (0..head).map(|i| Line::Same(i, i)).chain(mid).chain((0..tail).map(|i| Line::Same(end.0 + i, end.1 + i))).collect()
}

/// What was found, and what of.
#[derive(Default)]
pub struct Found(u64, Arc<Vec<Change>>);

impl App {
    /// The files of design `id` that are not as they were saved, its own first.
    pub fn changes(&mut self, id: u32) -> Arc<Vec<Change>> {
        let Some(doc) = self.docs.get(&id) else { return Default::default() };
        let root = doc.path.parent().unwrap_or(Path::new("")).to_path_buf();
        let mut texts = doc.changed_texts();
        for (path, disk, text) in self.editor.explorer.edits(&root) {
            // (An agent wrote it since it was saved, too.)
            match texts.iter_mut().find(|t| t.0 == path) {
                Some(t) => t.2 = text,
                None => texts.push((path, disk, text)),
            }
        }
        texts.retain(|t| t.1 != t.2);
        let mut h = DefaultHasher::new();
        (id, &texts).hash(&mut h);
        let key = h.finish();
        if self.changed.0 != key {
            let of = |(path, was, now): (PathBuf, &str, &str)| {
                let name = path.strip_prefix(&root).unwrap_or(&path).display().to_string();
                Change::new(path, name, was.into(), now.into())
            };
            self.changed = Found(key, Arc::new(texts.into_iter().map(of).collect()));
        }
        self.changed.1.clone()
    }
}

/// In how many places they changed, all together.
pub fn count(all: &[Change]) -> usize {
    all.iter().map(|c| c.places).sum()
}

/// "+3 −1", right-aligned at `at`. Returns where it starts.
pub fn tally(ui: &Ui, t: &Theme, at: egui::Pos2, c: &Change) -> f32 {
    let mut x = at.x;
    for (n, sign, ink) in [(c.gone, '−', t.bad), (c.added, '+', t.ok)] {
        if n > 0 {
            x = put(ui.painter(), pos2(x, at.y), Align2::RIGHT_CENTER, galley(ui, format!("{sign}{n}"), mono(11.0, 500), ink)).left() - 6.0;
        }
    }
    x
}

// ---------------------------------------------------------------- shown

/// A row of the comparison: a line, or how many alike are left out.
enum Row {
    Line(Line),
    Rest(usize),
}

/// Lines alike that are shown around a change.
const AROUND: usize = 3;
const ROW: f32 = 20.0;

fn rows(lines: &[Line]) -> Vec<Row> {
    let mut out = vec![];
    let mut from = 0;
    for run in lines.chunk_by(|a, b| same(a) == same(b)) {
        let (first, last) = (from == 0, from + run.len() == lines.len());
        from += run.len();
        let (head, tail) = (if first { 0 } else { AROUND }, if last { 0 } else { AROUND });
        if !same(&run[0]) || run.len() <= head + tail + 1 {
            out.extend(run.iter().map(|l| Row::Line(*l)));
            continue;
        }
        out.extend(run[..head].iter().map(|l| Row::Line(*l)));
        out.push(Row::Rest(run.len() - head - tail));
        out.extend(run[run.len() - tail..].iter().map(|l| Row::Line(*l)));
    }
    out
}

/// The file's changes in `area`: what went in red, what came in green, and a little around them.
/// A click on a line goes to it in the text: its place there comes back, in bytes.
pub fn show(ui: &mut Ui, t: &Theme, area: Rect, c: &Change) -> Option<usize> {
    let rows = rows(&c.lines);
    let (was, now): (Vec<&str>, Vec<&str>) = (c.was.lines().collect(), c.now.lines().collect());
    let font: FontId = mono(12.5, 400);
    let small = mono(11.0, 400);
    let digit = widgets::text_width(ui, "0", small.clone());
    let num = digit * was.len().max(now.len()).to_string().len().max(3) as f32;
    let ploceus = c.path.extension().is_some_and(|e| e == "weave");
    let mut go = None;
    let mut cui = widgets::child(ui, area, ("changes", &c.path));
    cui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::both().id_salt(("changes-scroll", &c.path)).auto_shrink([false, false]).show_rows(&mut cui, ROW, rows.len() + 1, |ui, seen| {
        for i in seen {
            let Some(row) = rows.get(i) else {
                ui.allocate_exact_size(vec2(1.0, ROW), Sense::hover());
                continue;
            };
            let (text, a, b, sign, ground, ink) = match *row {
                Row::Line(Line::Same(a, b)) => (now[b], Some(a), Some(b), "", Color32::TRANSPARENT, t.muted),
                Row::Line(Line::Gone(a)) => (was[a], Some(a), None, "−", t.bad_bg, t.bad),
                Row::Line(Line::New(b)) => (now[b], None, Some(b), "+", t.ok_bg, t.ok),
                Row::Rest(n) => {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                    let r = r.with_min_x(ui.clip_rect().left());
                    ui.painter().rect_filled(r, 0.0, t.bg1);
                    let says = format!("{n} line{} the same", if n == 1 { "" } else { "s" });
                    put(ui.painter(), pos2(r.left() + 12.0 + 2.0 * num + 36.0, r.center().y), Align2::LEFT_CENTER, galley(ui, says, sans(11.5, 450), t.muted));
                    continue;
                }
            };
            let job = if ploceus { crate::files::ploceus_job(text, &font, t) } else { egui::text::LayoutJob::simple_singleline(text.into(), font.clone(), t.text) };
            let g = ui.fonts_mut(|f| f.layout_job(job));
            let x = 12.0 + 2.0 * num + 36.0;
            let (r, resp) = ui.allocate_exact_size(vec2((x + g.size().x + 16.0).max(ui.available_width()), ROW), if b.is_some() { Sense::click() } else { Sense::hover() });
            let p = ui.painter();
            p.rect_filled(r, 0.0, ground);
            if b.is_some() && resp.hovered() {
                p.rect_filled(r, 0.0, crate::theme::alpha(t.text, 0.035));
                ui.set_cursor_icon(CursorIcon::PointingHand);
            }
            let cy = r.center().y;
            for (n, right) in [(a, num), (b, 2.0 * num + 10.0)] {
                if let Some(n) = n {
                    put(p, pos2(r.left() + 12.0 + right, cy), Align2::RIGHT_CENTER, galley(ui, (n + 1).to_string(), small.clone(), t.muted));
                }
            }
            put(p, pos2(r.left() + x - 14.0, cy), Align2::CENTER_CENTER, galley(ui, sign, font.clone(), ink));
            put(p, pos2(r.left() + x, cy), Align2::LEFT_CENTER, g);
            if let Some(b) = b.filter(|_| resp.clicked()) {
                go = Some(c.now.split_inclusive('\n').take(b).map(str::len).sum());
            }
        }
    });
    go
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both texts again, from what is said of them.
    fn both(a: &str, b: &str) -> Vec<Line> {
        let lines = compare(a, b);
        let (was, now): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
        let of = |f: fn(&Line) -> Option<usize>| lines.iter().filter_map(f).collect::<Vec<_>>();
        assert_eq!(of(|l| match l { Line::Same(a, _) | Line::Gone(a) => Some(*a), _ => None }), (0..was.len()).collect::<Vec<_>>());
        assert_eq!(of(|l| match l { Line::Same(_, b) | Line::New(b) => Some(*b), _ => None }), (0..now.len()).collect::<Vec<_>>());
        assert!(lines.iter().all(|l| !matches!(l, Line::Same(a, b) if was[*a] != now[*b])));
        lines
    }

    #[test]
    fn two_texts_are_compared_line_by_line() {
        let changed = |a: &str, b: &str| both(a, b).iter().filter(|l| !same(l)).count();
        assert_eq!(changed("", ""), 0);
        assert_eq!(changed("", "a\nb\n"), 2);
        assert_eq!(changed("a\nb\n", ""), 2);
        assert_eq!(changed("a\nb\nc\n", "a\nx\nc\n"), 2);
        assert_eq!(changed("a\nb\nc\na\nb\nb\na\n", "c\nb\na\nb\na\nc\n"), 5);
        // Many texts, of a few lines that come again and again.
        let mut n = 7u32;
        let mut text = |len: usize| (0..len).map(|_| { n = n.wrapping_mul(1_103_515_245).wrapping_add(12345); ["a\n", "b\n", "c\n", "d\n"][(n >> 16) as usize % 4] }).collect::<String>();
        for i in 0..200 {
            both(&text(i % 13), &text(i % 17));
        }
        // More than is worth finding: it is told all the same.
        let long = |s: &str| (0..900).map(|i| format!("{s}{i}\n")).collect::<String>();
        assert_eq!(changed(&long("a"), &long("b")), 1800);
    }

    #[test]
    fn changes_are_counted_and_marked_by_place() {
        let c = Change::new("a.weave".into(), "a.weave".into(), "a\nb\nc\nd\ne\nf\n".into(), "a\nB\nc\ne\nf\ng\nh\n".into());
        assert_eq!((c.places, c.added, c.gone), (3, 3, 2));
        assert_eq!(c.marks(), (vec![(1, 2, true), (5, 7, false)], vec![3]));
        assert_eq!(count(&[c]), 3);
        // What is far from any change is left out.
        let a: String = (0..40).map(|i| format!("{i}\n")).collect();
        let c = Change::new("a".into(), "a".into(), a.clone(), a.replace("20\n", "x\n"));
        let rows = rows(&c.lines);
        assert_eq!(rows.len(), 1 + 3 + 2 + 3 + 1);
        assert!(matches!((&rows[0], &rows[9]), (Row::Rest(17), Row::Rest(16))));
    }
}
