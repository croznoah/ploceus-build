//! Beside the editor: the model as the text has it, how its build went, what to put right, and
//! what the file holds. Each line of it goes to its place in the text, and what the cursor is in
//! is lit in both the list and the model.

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
    folded: HashSet<Kind>,
    /// The part the pointer is on in the list, and the item the cursor was in (its byte).
    pointed: Option<&'static str>,
    at: Option<usize>,
}

/// What it is drawn from.
pub struct Of<'a> {
    pub t: Theme,
    pub build: Option<&'a Build>,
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

/// To a byte of a file.
pub struct Go(pub PathBuf, pub usize);

/// Something to put right.
struct Problem {
    error: bool,
    says: String,
    /// How, and all that the build says of it.
    fix: Option<String>,
    all: String,
    at: Option<(PathBuf, usize, usize)>,
}

const PAD: f32 = 16.0;

/// The problems in a build: what stops it, then checks that fail, then warnings.
fn problems(b: &Build, main: (&Path, &str)) -> Vec<Problem> {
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
            at: Some((d.file.map_or(main.0.to_path_buf(), |k| b.files[k].1.clone()), d.start, d.line)),
        })
        .collect();
    let first = out.iter().filter(|p| p.error).count();
    out.sort_by_key(|p| !p.error);
    let said: Vec<&str> = b.checks.iter().map(|c| c.text.as_str()).collect();
    let written: Vec<_> = files.iter().map(|(p, items)| (p, outline::checks(items, &said))).collect();
    let failed = crate::simulation::failures(b).into_iter().map(|(i, says)| {
        let text = said[i];
        let at = written.iter().find_map(|(p, of)| of[i].map(|c| (p.to_path_buf(), c.start, c.line)));
        Problem { error: true, says, fix: None, all: format!("check {text}"), at }
    });
    out.splice(first..first, failed);
    out
}

pub fn show(st: &mut SideState, ui: &mut Ui, rect: Rect, of: &Of, model: &mut ModelState, gpu: Option<(&mut Renderer, &egui_wgpu::RenderState)>) -> Option<Go> {
    let t = &of.t;
    let mut did = None;
    let items = if of.path.extension().is_some_and(|e| e == "weave") { outline::read(of.text) } else { vec![] };
    let within = of.line.and_then(|l| items.iter().rfind(|i| (i.line..=i.last).contains(&l)));
    let p = ui.painter().clone();

    let marks: Vec<(usize, Option<bool>)> = of.build.map_or(vec![], |b| {
        let said: Vec<&str> = b.checks.iter().map(|c| c.text.as_str()).collect();
        outline::checks(&items, &said).iter().zip(&b.checks).filter_map(|(i, c)| i.map(|i| (i.start, c.pass))).collect()
    });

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

    // ---- how the build went
    let wrong = of.build.map(|b| problems(b, of.main)).unwrap_or_default();
    let head = Rect::from_min_size(look.left_bottom(), vec2(rect.width(), 52.0));
    let cy = head.center().y + 1.0;
    let x = head.left() + PAD;
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    let bad = wrong.iter().filter(|p| p.error).count();
    let (icon, ink, says) = match of.build {
        Some(_) if bad > 0 && bad < wrong.len() => (icons::CIRCLE_X, t.bad, format!("{}, {}", count(bad, "problem"), count(wrong.len() - bad, "warning"))),
        Some(_) if bad > 0 => (icons::CIRCLE_X, t.bad, count(bad, "problem")),
        Some(_) if !wrong.is_empty() => (icons::TRIANGLE_ALERT, t.warn, count(wrong.len(), "warning")),
        _ => (icons::CIRCLE_CHECK, t.ok, "No problems".to_string()),
    };
    if of.building || of.build.is_none() {
        widgets::spinner(ui, pos2(x + 8.0, cy), 15.0, t.text2);
        widgets::text(ui, &p, pos2(x + 26.0, cy), Align2::LEFT_CENTER, "Building…", sans(15.0, 620), t.text);
    } else {
        icons::paint(&p, icon, pos2(x + 8.0, cy), 17.0, ink);
        widgets::text(ui, &p, pos2(x + 26.0, cy), Align2::LEFT_CENTER, &says, sans(15.0, 620), t.text);
        if let Some(b) = of.build {
            widgets::text(ui, &p, pos2(head.right() - PAD, cy), Align2::RIGHT_CENTER, &took(b.total_ms), sans(12.5, 500), t.muted);
        }
    }

    // ---- what to put right, and what the file holds
    let list = Rect::from_min_max(head.left_bottom(), rect.max);
    let mut lui = widgets::child(ui, list, "code-side-list");
    lui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let mut pointed = None;
    egui::ScrollArea::vertical().id_salt(("code-side-scroll", of.main.0)).auto_shrink([false, false]).show(&mut lui, |ui| {
        ui.set_width(list.width());
        for q in &wrong {
            if problem(ui, t, q, of)
                && let Some((file, at, _)) = &q.at
            {
                did = Some(Go(file.clone(), *at));
            }
        }
        if !wrong.is_empty() {
            ui.add_space(10.0);
        }
        for kind in Kind::ALL {
            let of_kind: Vec<&Item> = items.iter().filter(|i| i.kind == kind).collect();
            if of_kind.is_empty() {
                continue;
            }
            let open = !st.folded.contains(&kind);
            if heading(ui, t, kind.title(), of_kind.len(), open) && !st.folded.remove(&kind) {
                st.folded.insert(kind);
            }
            if !open {
                continue;
            }
            for i in of_kind {
                let on = within.is_some_and(|w| w.start == i.start);
                let resp = item(ui, t, i, on, of, marks.iter().find(|m| m.0 == i.start).and_then(|m| m.1));
                // (What is wrong stays in sight.)
                if on && st.at != Some(i.start) && wrong.is_empty() {
                    ui.scroll_to_rect(resp.rect, None);
                }
                if kind == Kind::Part && resp.hovered() {
                    pointed = crate::real::get(of.kind).and_then(|b| b.parts.iter().find(|p| outline::part(std::slice::from_ref(i), p.name).is_some()).map(|p| p.name));
                }
                if resp.clicked() {
                    did = Some(Go(of.path.to_path_buf(), i.start));
                }
            }
            ui.add_space(6.0);
        }
        ui.add_space(12.0);
    });
    st.at = within.map(|w| w.start);
    if st.pointed != pointed {
        st.pointed = pointed;
        ui.ctx().request_repaint();
    }
    did
}

/// "0.7 s".
fn took(ms: f64) -> String {
    if ms < 100.0 { format!("{ms:.0} ms") } else { format!("{:.1} s", ms / 1000.0) }
}

/// Where a part of the model is written: in the design, or in a file it reads.
fn find_part(name: &str, of: &Of) -> Option<Go> {
    if let Some(i) = outline::part(&outline::read(of.main.1), name) {
        return Some(Go(of.main.0.to_path_buf(), i.start));
    }
    of.build?.files.iter().find_map(|(_, path)| {
        let items = outline::read(&std::fs::read_to_string(path).ok()?);
        Some(Go(path.clone(), outline::part(&items, name)?.start))
    })
}

/// One thing to put right: what, where, and how. True when clicked.
fn problem(ui: &mut Ui, t: &Theme, q: &Problem, of: &Of) -> bool {
    let w = ui.available_width();
    let x = PAD + 26.0;
    let room = w - x - PAD;
    let says = galley_lh(ui, &q.says, sans(13.5, 560), t.text, room, 19.0, 4);
    let fix = q.fix.as_ref().map(|f| galley_lh(ui, f, sans(12.5, 460), t.text2, room, 18.0, 3));
    let at = q.at.as_ref().map(|(file, _, line)| if file == of.main.0 { format!("Line {line}") } else { format!("{}, line {line}", file.file_name().unwrap_or_default().to_string_lossy()) });
    let h = 8.0 + says.size().y + fix.as_ref().map_or(0.0, |g| g.size().y + 3.0) + if at.is_some() { 20.0 } else { 0.0 } + 8.0;
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let p = ui.painter();
    p.rect_filled(r.shrink2(vec2(8.0, 0.0)), cr(12.0), crate::theme::alpha(t.bg2, widgets::hover_css(ui, &resp)));
    let (icon, ink) = if q.error { (icons::CIRCLE_X, t.bad) } else { (icons::TRIANGLE_ALERT, t.warn) };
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
