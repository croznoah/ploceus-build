//! Of the `.weave` file that is open, under the tree: how its build went, what to put right, and what
//! it holds. Each line of it goes to its place in the text, and what the cursor is in is lit. In the
//! tour it is beside the editor, under the model as the text has it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use egui::{Align2, Color32, CursorIcon, Rect, Sense, Ui, pos2, vec2};

use super::outline::{self, Item, Kind};
use crate::data::ModelKind;
use crate::icons;
use crate::model_view::{ModelState, fit::{self, Fit}};
use crate::real::Build;
use crate::theme::{Theme, mono, sans};
use crate::viewer::{Camera, RenderOpts, Renderer, View};
use crate::widgets::{self, cr, galley, galley_elide, galley_lh, put};

#[derive(Default)]
pub struct SideState {
    view: View,
    fits: Vec<Fit>,
    /// The design the view was last fitted to.
    framed: Option<ModelKind>,
    /// The lists that are the other way than they start: folded, or open.
    turned: HashSet<Kind>,
    /// The part the pointer is on in the list, and the item the cursor was in (its byte).
    pointed: Option<&'static str>,
    at: Option<usize>,
    /// Which problem the counts go to next, and to go there now (screenshot scenes).
    next: usize,
    pub step: bool,
}

/// What it is drawn from.
pub struct Of<'a> {
    pub t: Theme,
    pub build: Option<&'a Build>,
    pub wrong: &'a [Problem],
    pub building: bool,
    pub kind: ModelKind,
    pub theme: Color32,
    pub edges: bool,
    /// The file in the editor, and the design's own.
    pub path: &'a Path,
    pub main: (&'a Path, &'a str),
    pub text: &'a str,
    /// The line the cursor is on, while the editor has the keys.
    pub line: Option<usize>,
}

/// To a byte of a file, and whether to say there what is wrong.
pub struct Go(pub PathBuf, pub usize, pub bool);

/// Something to put right.
pub struct Problem {
    pub error: bool,
    pub says: String,
    /// How, in a few words, and all that the build says of it.
    fix: Option<String>,
    all: String,
    pub at: Option<At>,
}

/// Where that is written: the bytes of the file as it is now, and the line it starts on.
#[derive(Clone)]
pub struct At {
    pub file: PathBuf,
    pub from: usize,
    pub to: usize,
    pub line: usize,
}

/// A place in a text as it was, in it as it is now: what was typed since is before it, after it, or
/// around it.
fn moved(was: &str, now: &str) -> impl Fn(usize) -> usize {
    let same = |a: &mut dyn Iterator<Item = (u8, u8)>| a.take_while(|(a, b)| a == b).count();
    let head = if was.len() == now.len() && was == now { was.len() } else { same(&mut was.bytes().zip(now.bytes())) };
    let tail = same(&mut was.bytes().rev().zip(now.bytes().rev())).min(was.len().min(now.len()) - head);
    let (was, now) = (was.len(), now.len());
    move |x| if x <= head { x } else if x >= was - tail { (x + now).saturating_sub(was).min(now) } else { head }
}

/// What to underline of a problem that is at `from..to`: of one that goes on over more lines the
/// first, and never nothing.
pub fn underlined(text: &str, from: usize, to: usize) -> std::ops::Range<usize> {
    let bound = |x: usize| (0..=x.min(text.len())).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
    let (from, to) = (bound(from), bound(to));
    let line = text[..from].rfind('\n').map_or(0, |i| i + 1);
    let end = text[from..].find('\n').map_or(text.len(), |i| from + i);
    let on = &text[from..to.clamp(from, end)];
    let start = from + (on.len() - on.trim_start().len());
    let on = on.trim();
    if !on.is_empty() {
        return start..start + on.len();
    }
    // A bare place is the word there, or the one before it at the end of a line.
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let rest = text[from..end].trim_start();
    if let Some(first) = rest.chars().next() {
        let at = end - rest.len();
        return at..at + rest.find(|c| !word(c)).filter(|n| *n > 0).unwrap_or(if word(first) { rest.len() } else { first.len_utf8() });
    }
    let before = text[line..from].trim_end();
    let last = before.chars().next_back().map_or(0, char::len_utf8);
    let at = before.rfind(|c| !word(c)).map_or(0, |i| i + before[i..].chars().next().map_or(0, char::len_utf8));
    line + at.min(before.len() - last)..line + before.len()
}

const PAD: f32 = 16.0;

/// The problems in a build: what stops it, then checks that fail, then warnings. `other`: a file it
/// reads that is open, as it was saved and as it is now.
pub fn problems(b: &Build, main: (&Path, &str), other: Option<(&Path, &str, &str)>) -> Vec<Problem> {
    if b.diags.is_empty() && b.checks.iter().all(|c| c.pass != Some(false)) {
        return vec![];
    }
    let since = moved(&b.text, main.1);
    let place = |d: &crate::real::Diag| {
        let file = d.file.map_or(main.0, |k| b.files[k].1.as_path());
        let (from, to, text) = match other.filter(|o| o.0 == file) {
            _ if file == main.0 && !b.text.is_empty() => (since(d.start), since(d.end), main.1),
            Some((_, was, now)) => {
                let since = moved(was, now);
                (since(d.start), since(d.end), now)
            }
            None => return At { file: file.into(), from: d.start, to: d.end, line: d.line },
        };
        At { file: file.into(), from, to, line: text.as_bytes()[..from.min(text.len())].iter().filter(|c| **c == b'\n').count() + 1 }
    };
    let files: Vec<(PathBuf, Vec<Item>)> = std::iter::once((main.0.to_path_buf(), outline::read(main.1)))
        .chain(b.files.iter().map(|f| (f.1.clone(), std::fs::read_to_string(&f.1).map(|t| outline::read(&t)).unwrap_or_default())))
        .collect();
    let mut out: Vec<Problem> = b
        .diags
        .iter()
        .map(|d| Problem {
            error: d.error,
            says: if d.error { d.message.lines().next().unwrap_or_default().replace('`', "") } else { crate::simulation::warning(d) },
            fix: d.fix.as_ref().map(|f| crate::simulation::todo(f)).filter(|f| !f.is_empty()),
            all: d.fix.iter().fold(format!("{}: {}", d.code, d.message), |all, f| format!("{all}\n\nTo fix: {f}")),
            at: Some(place(d)),
        })
        .collect();
    let first = out.iter().filter(|p| p.error).count();
    out.sort_by_key(|p| !p.error);
    let said: Vec<&str> = b.checks.iter().map(|c| c.text.as_str()).collect();
    let written: Vec<_> = files.iter().map(|(p, items)| (p, outline::checks(items, &said))).collect();
    let failed = crate::simulation::failures(b).into_iter().map(|(i, says)| {
        let text = said[i];
        let at = written.iter().find_map(|(p, of)| of[i].map(|c| At { file: p.to_path_buf(), from: c.start, to: usize::MAX, line: c.line }));
        Problem { error: true, says, fix: None, all: format!("check {text}"), at }
    });
    out.splice(first..first, failed);
    out
}

/// All of that beside the editor, with the model over it.
pub fn show(st: &mut SideState, ui: &mut Ui, rect: Rect, of: &Of, model: &mut ModelState, gpu: Option<(&mut Renderer, &egui_wgpu::RenderState)>) -> Option<Go> {
    let t = &of.t;
    let mut did = None;
    let items = outline::read(of.text);
    let within = of.line.and_then(|l| items.iter().rfind(|i| (i.line..=i.last).contains(&l)));
    let p = ui.painter().clone();

    // ---- the model
    let look = rect.with_max_y(rect.top() + (rect.height() * 0.32).clamp(120.0, 210.0).round());
    p.rect_filled(look, 0.0, t.viewer);
    let parts = of.build.is_some_and(|b| !b.parts.is_empty()) && crate::real::get(of.kind).is_some_and(|b| !b.parts.is_empty());
    if let (Some((renderer, rs)), true) = (gpu, parts) {
        let resp = ui.interact(look, ui.scope_id().with("code-look"), Sense::click_and_drag());
        let (size, room) = (look.size(), Rect::from_min_size(pos2(0.0, 0.0), look.size()).shrink(18.0));
        let frame = |side: &Camera| Fit::new(fit::outermost(&[of.kind], side.dir()), side, size, room, 0.0, 40.0);
        let mut again = resp.double_clicked().then_some(Camera::iso());
        if st.framed != Some(of.kind) {
            match st.framed {
                None => again = Some(Camera::iso()),
                Some(_) if fit::fitted(&st.fits, &st.view.cam) => again = Some(st.view.cam),
                _ => {}
            }
            st.framed = Some(of.kind);
        }
        let turned = again.is_none() && !fit::fitted(&st.fits, &st.view.cam);
        if turned && widgets::IconBtn::new(icons::FIT).size(28.0).icon_size(14.0).bg(t.raised).show(ui, pos2(look.right() - 24.0, look.top() + 24.0), "code-fit").on_hover_text("Fit in view").clicked() {
            again = Some(Camera::iso());
        }
        if let Some(side) = again {
            st.view.stop_tween();
            st.view.cam = fit::add(&mut st.fits, frame(&side));
            st.view.fitted = true;
        }
        fit::keep(&mut st.fits, &mut st.view.cam, size, room);
        st.view.cam.shift = Camera::shift_to(size, room);
        // The part the pointer or the cursor is on, with the rest faint.
        let b = crate::real::get(of.kind);
        let on = st.pointed.or_else(|| {
            let i = within.filter(|i| i.kind == Kind::Part)?;
            b.as_ref()?.parts.iter().find(|p| outline::part(std::slice::from_ref(i), p.name).is_some()).map(|p| p.name)
        });
        let opacity = b.iter().flat_map(|b| &b.parts).filter(|_| b.as_ref().is_some_and(|b| b.parts.len() > 1)).map(|q| {
            let lit = on.is_none_or(|on| on == q.name || within.is_some_and(|i| st.pointed.is_none() && outline::part(std::slice::from_ref(i), q.name).is_some()));
            (q.name, widgets::tween(ui.ctx(), ui.scope_id().with(("code-lit", q.name)), if lit { 1.0 } else { 0.14 }, 0.22, widgets::ease))
        });
        let o = RenderOpts { background: Some(t.viewer), dark: t.dark, edges: of.edges, opacity: opacity.filter(|o| o.1 < 1.0).collect(), ..Default::default() };
        st.view.show(ui, renderer, rs, look, &resp, of.kind, of.theme, o);
        if resp.dragged() || resp.is_pointer_button_down_on() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        // A part of it goes to where it is written.
        let over = resp.hover_pos().filter(|_| !resp.dragged()).and_then(|at| model.part_at(of.kind, &st.view.cam, (at - look.min).to_pos2(), size));
        if let Some(name) = over {
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text_at_pointer(name);
            if resp.clicked() {
                did = find_part(name, of);
            }
        }
    } else if !of.building {
        widgets::text(ui, &p, look.center(), Align2::CENTER_CENTER, "No parts yet", sans(13.0, 500), t.muted);
    }
    widgets::hline(&p, look.left(), look.right(), look.bottom() - 0.5, t.line);

    // ---- and what there is to say of it
    let list = Rect::from_min_max(look.left_bottom(), rect.max);
    let mut lui = widgets::child(ui, list, "code-side-list");
    lui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let went = egui::ScrollArea::vertical().id_salt(("code-side-scroll", of.main.0)).auto_shrink([false, false]).show(&mut lui, |ui| {
        ui.set_width(rect.width());
        self::list(st, ui, of, true)
    });
    did.or(went.inner)
}

/// How the build went, what to put right, and what the file holds, a line each down `ui`. `all`:
/// every list starts open, and not only the first.
pub fn list(st: &mut SideState, ui: &mut Ui, of: &Of, all: bool) -> Option<Go> {
    let t = &of.t;
    let mut did = None;
    let items = outline::read(of.text);
    let within = of.line.and_then(|l| items.iter().rfind(|i| (i.line..=i.last).contains(&l)));
    let marks: Vec<(usize, Option<bool>)> = of.build.map_or(vec![], |b| {
        let said: Vec<&str> = b.checks.iter().map(|c| c.text.as_str()).collect();
        outline::checks(&items, &said).iter().zip(&b.checks).filter_map(|(i, c)| i.map(|i| (i.start, c.pass))).collect()
    });

    // ---- how the build went: how long it took and when, and how much is wrong
    let wrong = of.wrong;
    if of.building || of.build.is_some() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), if all { 48.0 } else { 34.0 }), Sense::hover());
        let cy = r.center().y;
        let end = if of.building {
            // (The last one's time stays said while the next is made.)
            widgets::spinner(ui, pos2(r.right() - PAD - 7.0, cy), 13.0, t.text2);
            r.right() - PAD - 14.0
        } else {
            let (resp, left) = counts(ui, t, pos2(r.right() - PAD, cy), wrong);
            let step = std::mem::take(&mut st.step);
            if resp.clicked() || step {
                let places: Vec<&At> = wrong.iter().filter_map(|q| q.at.as_ref()).collect();
                if let Some(at) = places.get(st.next % places.len().max(1)) {
                    did = Some(Go(at.file.clone(), at.from, true));
                    st.next = (st.next + 1) % places.len();
                }
            }
            if !wrong.is_empty() {
                resp.on_hover_ui(|ui| listed(ui, t, wrong, of));
            }
            left
        };
        let room = end - r.left() - PAD - 10.0;
        if let Some(b) = of.build.filter(|b| b.at > 0) {
            let when = crate::history::said(b.at);
            // (Of today, when in it is enough. Where that is too long, how long it took is what matters.)
            let short = when.strip_prefix("today at ").unwrap_or(&when);
            let full = galley(ui, format!("{} · {short}", took(b.total_ms)), sans(13.0, 520), t.text);
            let g = if full.size().x <= room { full } else { galley(ui, took(b.total_ms), sans(13.0, 520), t.text) };
            let r = put(ui.painter(), pos2(r.left() + PAD, cy), Align2::LEFT_CENTER, g);
            ui.interact(r.expand(4.0), ui.scope_id().with("built"), Sense::hover()).on_hover_text(format!("Built {when}, in {}", took(b.total_ms)));
        } else if of.building {
            put(ui.painter(), pos2(r.left() + PAD, cy), Align2::LEFT_CENTER, galley(ui, "Building…", sans(13.0, 520), t.text));
        }
    }

    // ---- what the file holds (beside the text in the tour, what to put right is said out)
    let mut pointed = None;
    if all && !wrong.is_empty() {
        for q in wrong {
            if problem(ui, t, q, of)
                && let Some(at) = &q.at
            {
                did = Some(Go(at.file.clone(), at.from, true));
            }
        }
        ui.add_space(6.0);
    }
    let mut first = true;
    for kind in Kind::ALL {
        let of_kind: Vec<&Item> = items.iter().filter(|i| i.kind == kind).collect();
        if of_kind.is_empty() {
            continue;
        }
        let open = (all || std::mem::take(&mut first)) != st.turned.contains(&kind);
        if heading(ui, t, kind.title(), of_kind.len(), open) && !st.turned.remove(&kind) {
            st.turned.insert(kind);
        }
        if !open {
            continue;
        }
        for i in of_kind {
            let on = within.is_some_and(|w| w.start == i.start);
            let resp = item(ui, t, i, on, of, marks.iter().find(|m| m.0 == i.start).and_then(|m| m.1));
            // (What is wrong stays in sight.)
            if on && st.at != Some(i.start) && (!all || wrong.is_empty()) {
                ui.scroll_to_rect(resp.rect, None);
            }
            if kind == Kind::Part && resp.hovered() {
                pointed = crate::real::get(of.kind).and_then(|b| b.parts.iter().find(|p| outline::part(std::slice::from_ref(i), p.name).is_some()).map(|p| p.name));
            }
            if resp.clicked() {
                did = Some(Go(of.path.to_path_buf(), i.start, false));
            }
        }
        ui.add_space(6.0);
    }
    ui.add_space(6.0);
    st.at = within.map(|w| w.start);
    if st.pointed != pointed {
        st.pointed = pointed;
        ui.ctx().request_repaint();
    }
    did
}

/// How many errors and warnings there are, up to `at`: a button that goes to the next of them. Its
/// left end too.
fn counts(ui: &mut Ui, t: &Theme, at: egui::Pos2, wrong: &[Problem]) -> (egui::Response, f32) {
    let bad = wrong.iter().filter(|q| q.error).count();
    let some = [(bad, icons::CIRCLE_X, t.bad), (wrong.len() - bad, icons::TRIANGLE_ALERT, t.warn)];
    let mut said: Vec<_> = some.into_iter().filter(|s| s.0 > 0).map(|(n, icon, ink)| (icon, ink, galley(ui, n.to_string(), sans(13.0, 600), t.text))).collect();
    if said.is_empty() {
        said.push((icons::CIRCLE_CHECK, t.ok, galley(ui, "No problems", sans(13.0, 520), t.text2)));
    }
    let w: f32 = said.iter().map(|s| 19.0 + s.2.size().x).sum::<f32>() + 10.0 * (said.len() - 1) as f32;
    let r = Align2::RIGHT_CENTER.anchor_size(at, vec2(w, 26.0));
    let resp = ui.interact(r.expand2(vec2(8.0, 0.0)), ui.scope_id().with("counts"), if wrong.is_empty() { Sense::hover() } else { Sense::click() });
    if !wrong.is_empty() {
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Next problem"));
        ui.painter().rect_filled(resp.rect, cr(13.0), crate::theme::alpha(t.bg3, widgets::hover_css(ui, &resp)));
    }
    let mut x = r.left();
    for (icon, ink, g) in said {
        icons::paint(ui.painter(), icon, pos2(x + 7.0, at.y), 14.0, ink);
        x = put(ui.painter(), pos2(x + 19.0, at.y), Align2::LEFT_CENTER, g).right() + 10.0;
    }
    (if wrong.is_empty() { resp } else { resp.on_hover_cursor(CursorIcon::PointingHand) }, r.left())
}

/// Each of them in a line, over the counts.
fn listed(ui: &mut Ui, t: &Theme, wrong: &[Problem], of: &Of) {
    const MOST: usize = 8;
    ui.spacing_mut().item_spacing.y = 5.0;
    for q in wrong.iter().take(MOST) {
        let says = galley_elide(ui, &q.says, sans(12.5, 520), t.text, 280.0);
        let at = q.at.as_ref().map(|at| galley(ui, place(at, of), sans(12.0, 480), t.muted));
        let (r, _) = ui.allocate_exact_size(vec2(20.0 + says.size().x + at.as_ref().map_or(0.0, |g| g.size().x + 14.0), 18.0), Sense::hover());
        let (icon, ink) = q.icon(t);
        icons::paint(ui.painter(), icon, pos2(r.left() + 7.0, r.center().y), 13.0, ink);
        let end = put(ui.painter(), pos2(r.left() + 20.0, r.center().y), Align2::LEFT_CENTER, says).right();
        if let Some(g) = at {
            put(ui.painter(), pos2(end + 14.0, r.center().y), Align2::LEFT_CENTER, g);
        }
    }
    if wrong.len() > MOST {
        ui.label(egui::RichText::new(format!("and {} more", wrong.len() - MOST)).font(sans(12.0, 480)).color(t.muted));
    }
}

/// "Line 33", with its file if it is another one.
fn place(at: &At, of: &Of) -> String {
    if at.file == of.main.0 { format!("Line {}", at.line) } else { format!("{}, line {}", at.file.file_name().unwrap_or_default().to_string_lossy(), at.line) }
}

impl Problem {
    fn icon(&self, t: &Theme) -> (&'static str, Color32) {
        if self.error { (icons::CIRCLE_X, t.bad) } else { (icons::TRIANGLE_ALERT, t.warn) }
    }

    /// What more the build says of it than its first line, and how to put it right.
    fn more(&self) -> Vec<String> {
        let plain = |s: &str| s.replace('`', "");
        let says = plain(&self.says);
        // (Its code is for looking it up, and is on what is said beside the text in the tour.)
        let (first, rest) = self.all.split_once("\n\n").map_or((self.all.as_str(), None), |x| (x.0, Some(x.1)));
        let first = plain(first.split_once(": ").filter(|x| x.0.len() == 5 && x.0[1..].bytes().all(|b| b.is_ascii_digit())).map_or(first, |x| x.1));
        let first = (first != says).then(|| crate::exports::capital(&first));
        first.into_iter().chain(rest.into_iter().flat_map(|r| r.split("\n\n")).map(plain)).collect()
    }
}

/// What is wrong at a place in the text, over it (`on`), or under it where there is no room, within
/// `seen`. Where that is.
pub fn card(ui: &Ui, t: &Theme, of: &[&Problem], on: Rect, seen: Rect) -> Rect {
    const W: f32 = 400.0;
    let w = W.min(seen.width() - 16.0);
    let room = w - 28.0;
    let said: Vec<_> = of
        .iter()
        .map(|q| {
            let more: Vec<_> = q.more().iter().map(|s| galley_lh(ui, s, sans(12.5, 440), t.text2, room, 18.0, 8)).collect();
            (q.icon(t), galley_lh(ui, &q.says, sans(13.5, 580), t.text, room - 23.0, 19.0, 4), more)
        })
        .collect();
    // (No wider than what it says.)
    let wide = said.iter().flat_map(|s| s.2.iter().map(|g| g.size().x).chain([s.1.size().x + 23.0])).fold(0.0, f32::max);
    let w = w.min((wide + 28.0).ceil());
    let of_one = |s: &(_, std::sync::Arc<egui::Galley>, Vec<std::sync::Arc<egui::Galley>>)| s.1.size().y + s.2.iter().map(|g| g.size().y + 8.0).sum::<f32>();
    let h = 24.0 + said.iter().map(of_one).sum::<f32>() + 21.0 * (said.len() - 1) as f32;
    let x = (on.left() - 14.0).min(seen.right() - w - 8.0).max(seen.left() + 8.0);
    let over = on.top() - 5.0 - h;
    let r = Rect::from_min_size(pos2(x, if over >= seen.top() + 4.0 { over } else { on.bottom() + 5.0 }), vec2(w, h));
    egui::Area::new(ui.scope_id().with("wrong")).order(egui::Order::Foreground).fixed_pos(r.min).constrain(false).show(ui.ctx(), |ui| {
        ui.allocate_exact_size(r.size(), Sense::click_and_drag());
        let p = ui.painter();
        p.add(t.shadow()[0].as_shape(r, cr(12.0)));
        p.rect(r, cr(12.0), t.surface, egui::Stroke::new(1.0, t.line2), egui::StrokeKind::Inside);
        let mut y = r.top() + 12.0;
        for (k, ((icon, ink), says, more)) in said.into_iter().enumerate() {
            if k > 0 {
                widgets::hline(p, r.left() + 14.0, r.right() - 14.0, y + 10.5, t.line);
                y += 21.0;
            }
            icons::paint(p, icon, pos2(r.left() + 21.0, y + 9.5), 14.0, ink);
            y = put(p, pos2(r.left() + 37.0, y), Align2::LEFT_TOP, says).bottom();
            for g in more {
                y = put(p, pos2(r.left() + 14.0, y + 8.0), Align2::LEFT_TOP, g).bottom();
            }
        }
    });
    r
}

/// "0.7 s".
fn took(ms: f64) -> String {
    if ms < 100.0 { format!("{ms:.0} ms") } else { format!("{:.1} s", ms / 1000.0) }
}

/// Where a part of the model is written: in the design, or in a file it reads.
fn find_part(name: &str, of: &Of) -> Option<Go> {
    if let Some(i) = outline::part(&outline::read(of.main.1), name) {
        return Some(Go(of.main.0.to_path_buf(), i.start, false));
    }
    of.build?.files.iter().find_map(|(_, path)| {
        let items = outline::read(&std::fs::read_to_string(path).ok()?);
        Some(Go(path.clone(), outline::part(&items, name)?.start, false))
    })
}

/// One thing to put right: what, where, and how. True when clicked.
fn problem(ui: &mut Ui, t: &Theme, q: &Problem, of: &Of) -> bool {
    let w = ui.available_width();
    let x = PAD + 26.0;
    let room = w - x - PAD;
    let says = galley_lh(ui, &q.says, sans(13.5, 560), t.text, room, 19.0, 4);
    let fix = q.fix.as_ref().map(|f| galley_lh(ui, f, sans(12.5, 460), t.text2, room, 18.0, 3));
    let at = q.at.as_ref().map(|at| place(at, of));
    let h = 8.0 + says.size().y + fix.as_ref().map_or(0.0, |g| g.size().y + 3.0) + if at.is_some() { 20.0 } else { 0.0 } + 8.0;
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let p = ui.painter();
    p.rect_filled(r.shrink2(vec2(8.0, 0.0)), cr(12.0), crate::theme::alpha(t.bg2, widgets::hover_css(ui, &resp)));
    let (icon, ink) = q.icon(t);
    icons::paint(p, icon, r.min + vec2(PAD + 8.0, 8.0 + 9.5), 15.0, ink);
    let mut y = put(p, r.min + vec2(x, 8.0), Align2::LEFT_TOP, says).bottom();
    if let Some(g) = fix {
        y = put(p, pos2(r.left() + x, y + 3.0), Align2::LEFT_TOP, g).bottom();
    }
    if let Some(s) = at {
        put(p, pos2(r.left() + x, y + 11.0), Align2::LEFT_CENTER, galley(ui, s, sans(12.0, 500), t.muted));
    }
    resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(&q.all).clicked()
}

/// A list's name and how long it is, over it. It folds. True when clicked.
fn heading(ui: &mut Ui, t: &Theme, title: &str, n: usize, open: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let p = ui.painter();
    let lit = widgets::hover_css(ui, &resp);
    widgets::hline(p, r.left() + PAD, r.right() - PAD, r.top() + 0.5, t.line);
    let ink = widgets::lerp_color(t.text2, t.text, lit);
    let g = put(p, pos2(r.left() + PAD, r.center().y), Align2::LEFT_CENTER, galley(ui, title, sans(13.0, 560), ink));
    put(p, pos2(g.right() + 7.0, r.center().y), Align2::LEFT_CENTER, galley(ui, n.to_string(), sans(13.0, 500), t.muted));
    let k = widgets::anim(ui, resp.id.with("open"), open, 0.2);
    icons::paint_rotated(p, icons::CHEVRON_RIGHT, pos2(r.right() - PAD - 7.0, r.center().y), 14.0, widgets::lerp_color(t.muted, t.text, lit), k * std::f32::consts::FRAC_PI_2);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// One line of a list: `on` when the cursor is in it, `pass` whether the check it is does.
fn item(ui: &mut Ui, t: &Theme, i: &Item, on: bool, of: &Of, pass: Option<bool>) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    if !ui.is_rect_visible(r) {
        return resp;
    }
    let p = ui.painter();
    let bg = if on { t.bg3 } else if resp.hovered() { t.bg2 } else { crate::theme::alpha(t.bg2, 0.0) };
    p.rect_filled(r.shrink2(vec2(8.0, 0.0)), cr(10.0), widgets::tween_color(ui.ctx(), resp.id.with("bg"), bg, 0.14, widgets::css_ease));
    let cy = r.center().y;
    let (mut x, mut end) = (r.left() + PAD, r.right() - PAD);
    match i.kind {
        Kind::Part => {
            let part = of.build.and_then(|b| b.parts.iter().find(|p| outline::part(std::slice::from_ref(i), p.name).is_some()));
            let c = part.map_or(t.line2, |p| p.color.unwrap_or(of.theme));
            p.circle_filled(pos2(x + 5.0, cy), 4.5, c);
            x += 18.0;
        }
        Kind::Check => {
            let (icon, ink) = match pass {
                Some(true) => (icons::CHECK, t.ok),
                Some(false) => (icons::X, t.bad),
                None => (icons::MINUS, t.muted),
            };
            icons::paint(p, icon, pos2(x + 6.0, cy), 13.0, ink);
            x += 20.0;
        }
        _ => {}
    }
    if !i.value.is_empty() {
        let g = galley_elide(ui, &i.value, mono(12.0, 450), t.muted, (end - x) * 0.5);
        end = put(p, pos2(end, cy), Align2::RIGHT_CENTER, g).left() - 10.0;
    }
    let g = galley_elide(ui, &i.name, mono(12.0, 500), t.text, (end - x).max(20.0));
    let cut = g.elided;
    put(p, pos2(x, cy), Align2::LEFT_CENTER, g);
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if cut { resp.on_hover_text(&i.name) } else { resp }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_is_said_where_there_is_more() {
        let of = |says: &str, all: &str| Problem { error: true, says: says.into(), fix: None, all: all.into(), at: None }.more();
        assert_eq!(of("base has no face topp", "E0514: `base` has no face `topp`\n\nTo fix: `base.top`"), ["To fix: base.top"]);
        assert_eq!(of("Body may bind", "W0755: the edges of `body` flare"), ["The edges of body flare"]);
        assert_eq!(of("Too weak", "check strong(arm)"), ["Check strong(arm)"]);
    }

    #[test]
    fn what_is_wrong_is_underlined_where_it_is_by_now() {
        let was = "param a = 1\npart lid {\n  shape = box(1)\n}\n";
        let on = |text: &str, from, to| text[underlined(text, from, to)].to_string();
        let lid = was.find("lid").unwrap();
        assert_eq!(on(was, lid, lid + 3), "lid");
        // Of one that goes on, its first line. (A check's is all of its line.)
        assert_eq!(on(was, 12, was.len()), "part lid {");
        assert_eq!(on(was, 12, usize::MAX), "part lid {");
        // A bare place is the word there, or the last one of the line that ends.
        assert_eq!((on(was, lid, lid), on(was, 11, 11), on(was, was.len(), was.len()).len()), ("lid".into(), "1".into(), 0));
        assert_eq!((on("é", 1, 1), on("  )", 0, 0), on("", 3, 9)), ("é".into(), ")".into(), String::new()));
        // Typed before it, it moves along; after it, it stays; in it, it starts there.
        let since = |now: &str| (moved(was, now)(lid), moved(was, now)(lid + 3));
        assert_eq!(since(&format!("// new\n{was}")), (lid + 7, lid + 10));
        assert_eq!(since(&format!("{was}// new")), (lid, lid + 3));
        assert_eq!(since(&was.replace("lid", "lxid")), (lid, lid + 4));
        assert_eq!(since(was), (lid, lid + 3));
        assert_eq!(moved("aa", "a")(2), 1);
    }
}
