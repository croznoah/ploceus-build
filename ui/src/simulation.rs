//! Simulation stage tab: what the build simulated for the open design, read from
//! its last build (`real::Build`): every `check` with pass, fail or not measured
//! and why, the load tests (`check moves(part, load: …, at: …)`) with where the
//! load pushes and how far the part goes, the physics problems the build found
//! (parts that come loose or fall, with their fixes) and the build's own list of
//! what it checked and what it did not. The 3D view marks where each result is.
//!
//! The kernel has no stress solver yet (no FEA, plate or beam models, no thermal
//! or airflow), so there is no result field and nothing here pretends there is.
//! "Add a load test" writes a `check moves(…)` line to the `.weave` source, the
//! same text the Code tab and the agent edit, and the design rebuilds.

use std::collections::HashMap;

use egui::{Align2, Color32, CursorIcon, Id, Mesh, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, pos2, vec2};
use glam::Vec3;

use crate::app::App;
use crate::data::ModelKind;
use crate::icons;
use crate::real::{Build, Check, Diag};
use crate::theme::{Theme, hex, mix, mono, sans};
use crate::viewer::{Camera, RenderOpts, View};
use crate::widgets::{self, lerp_color};

const PANEL_W: f32 = 380.0;

#[derive(Default)]
struct Sim {
    view: View,
    /// The check whose marker is picked out in the view.
    selected: Option<usize>,
    form: Form,
    /// The first framing was moved left of the panel.
    shifted: bool,
}

struct Form {
    open: bool,
    part: String,
    load: String,
    /// `part.feature` the load pushes at (picked in the view, or typed).
    at: String,
    toward: usize,
    limit: String,
    picking: bool,
}

impl Default for Form {
    fn default() -> Self {
        Self { open: false, part: String::new(), load: "2 kg".into(), at: String::new(), toward: 0, limit: "1".into(), picking: false }
    }
}

const TOWARD: [&str; 7] = ["-z (weight)", "+z", "+x", "-x", "+y", "-y", ""];

#[derive(Default)]
pub struct SimulationState {
    sims: HashMap<u32, Sim>,
    cube_drag: Option<(Pos2, bool)>,
    tween: Option<(f64, Camera, Camera)>,
}

// ---------------------------------------------------------------- reading the build

/// What a check says, picked out of its text and detail (the digest's wording).
struct Read {
    /// The part it measures (`moves(hook, …)` → `hook`), when that part is in the build.
    part: Option<&'static str>,
    /// The measured value, "0.91 mm".
    value: Option<String>,
    /// Where the load pushes, the force and the way it pushes.
    load: Option<(Vec3, String, Vec3)>,
    /// Where the result is ("near (…)").
    at: Option<Vec3>,
}

fn triple(s: &str) -> Option<Vec3> {
    let s = s.strip_prefix('(')?;
    let end = s.find(')')?;
    let v: Vec<f32> = s[..end].split(',').filter_map(|x| x.trim().parse().ok()).collect();
    (v.len() == 3).then(|| Vec3::new(v[0], v[1], v[2]))
}

fn dir(word: &str) -> Option<Vec3> {
    Some(match word.trim().trim_end_matches([')', ',']) {
        "+x" | "x" => Vec3::X,
        "-x" => -Vec3::X,
        "+y" | "y" => Vec3::Y,
        "-y" => -Vec3::Y,
        "+z" | "z" | "up" => Vec3::Z,
        "-z" | "down" => -Vec3::Z,
        _ => return None,
    })
}

fn read(c: &Check, b: &Build) -> Read {
    let part = c.text.split_once('(').and_then(|(_, r)| r.split([',', ')']).next()).map(str::trim).and_then(|n| b.part(n)).map(|p| p.name);
    let value = c.detail.split_once(" is ").map(|(_, r)| {
        let end = r.find([':', ',', '(']).unwrap_or(r.len()).min(r.find(" under ").unwrap_or(r.len())).min(r.find(" at ").unwrap_or(r.len())).min(r.find(" after ").unwrap_or(r.len()));
        r[..end].trim().to_string()
    });
    let load = c.detail.split_once("under ").and_then(|(_, r)| {
        let (force, rest) = r.split_once(" at ")?;
        let p = triple(rest)?;
        let toward = c.text.split_once("toward:").and_then(|(_, r)| r.split_whitespace().next()).and_then(dir).unwrap_or(-Vec3::Z);
        Some((p, force.to_string(), toward))
    });
    let at = c.detail.split_once("near ").and_then(|(_, r)| triple(r));
    Read { part, value: value.filter(|v| !v.is_empty() && v.len() < 24), load, at }
}

/// Problems the physics found: parts that come loose, fall or land on nothing.
fn physics(d: &Diag) -> bool {
    d.code.starts_with("W054") || d.code.starts_with("E054")
}

/// Notes on how the design stands and holds up, as modelled.
fn physics_note(n: &str) -> bool {
    !n.starts_with("checked: ") && (n.starts_with("stands on the table") || n.contains("tips over") || n.contains("water") || n.contains("let go"))
}

// ---------------------------------------------------------------- the tab

pub fn show(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = widgets::theme(ui.ctx());
    let Some(project) = app.current().cloned() else { return };
    let now = widgets::now(ui);
    ui.painter().rect_filled(rect, 0.0, t.viewer);
    let ModelKind::File { id, .. } = project.model else {
        empty(ui, rect, &t, "No design file", "The simulation tab reads the checks of a design opened from a .weave file. This one has none.");
        return;
    };
    let Some(doc) = app.docs.get(&id) else { return };
    let building = doc.building().is_some();
    let Some(b) = doc.latest.clone() else {
        empty(ui, rect, &t, "Building…", "The checks show when the first build finishes.");
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        return;
    };
    let shown = crate::real::get(project.model);
    let mut st = std::mem::take(&mut app.editor.simulation);
    let sim = st.sims.entry(project.id).or_default();
    if sim.selected.is_some_and(|i| i >= b.checks.len()) {
        sim.selected = None;
    }
    let reads: Vec<Read> = b.checks.iter().map(|c| read(c, &b)).collect();

    // ---- the 3D view, with the result markers
    let aside = widgets::floating_rect(rect, PANEL_W.min(rect.width() * 0.5));
    let resp = ui.interact(rect, ui.scope_id().with("sim-viewport"), Sense::click_and_drag());
    let mut tints = vec![];
    for (c, r) in b.checks.iter().zip(&reads) {
        if let (Some(false), Some(p)) = (c.pass, r.part) {
            tints.push((p, t.bad, 0.35));
        }
    }
    let mut highlights = vec![];
    if sim.form.open
        && let Some(sb) = &shown
        && let Some((pn, feat)) = sim.form.at.split_once('.')
        && let Some(p) = sb.part(pn)
    {
        for (i, f) in p.faces.iter().enumerate() {
            if f.feature == feat {
                highlights.push((p.name, i as u32, t.accent, 0.55));
            }
        }
    }
    if let (Some(renderer), Some(rs)) = (app.renderer.as_mut(), app.rs.clone()) {
        let o = RenderOpts { background: Some(t.viewer), dark: t.dark, edges: true, tints, highlights, ..Default::default() };
        sim.view.show(ui, renderer, &rs, rect, &resp, project.model, project.theme, o);
    }
    // The view frames the design in the whole stage: move it left of the panel, a little further out.
    if !sim.shifted && sim.view.fitted {
        sim.shifted = true;
        let right = rect.right() - aside.left();
        let cam = &mut sim.view.cam;
        cam.dist *= (rect.width() / (rect.width() - right).max(100.0)).min(1.8);
        let per_px = 2.0 * cam.dist * (cam.fov / 2.0).to_radians().tan() / rect.height();
        let side = (-cam.dir()).cross(Vec3::Z).normalize_or_zero();
        cam.target += side * (right / 2.0) * per_px;
        ui.ctx().request_repaint();
    }
    if let Some(face) = view_cube(ui, &mut sim.view.cam, pos2(rect.left() + 70.0, rect.top() + 66.0), &t, &mut st.cube_drag, &mut st.tween) {
        sim.view.stop_tween();
        sim.view.cam.face(face);
    }
    // Picking where a new load pushes: click a face.
    let was_picking = sim.form.picking;
    if sim.form.picking {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        if resp.clicked()
            && let (Some(p), Some(sb)) = (resp.interact_pointer_pos(), &shown)
        {
            let (o, d) = sim.view.cam.ray(pos2(p.x - rect.left(), p.y - rect.top()), rect.size());
            if let Some((part, face)) = pick(sb, o, d) {
                let f = &sb.parts[part].faces[face as usize];
                if !sb.parts[part].reference && !f.feature.is_empty() {
                    sim.form.part = sb.parts[part].name.to_string();
                    sim.form.at = format!("{}.{}", sb.parts[part].name, f.feature);
                    sim.form.picking = false;
                }
            }
        }
    }
    let painter = ui.painter().clone().with_clip_rect(Rect::from_min_max(rect.min, pos2(aside.left() - 4.0, rect.bottom())));
    let mut clicked_pin = None;
    for (i, (c, r)) in b.checks.iter().zip(&reads).enumerate() {
        let col = match c.pass {
            Some(true) => t.ok,
            Some(false) => t.bad,
            None => t.muted,
        };
        let sel = sim.selected == Some(i);
        let proj = |p: Vec3| sim.view.cam.project(p, rect.size()).map(|s| rect.min + s.to_vec2());
        let mut spot = None;
        if let Some((p, force, toward)) = &r.load
            && let (Some(a), Some(tip)) = (proj(*p - *toward * 18.0), proj(*p))
        {
            arrow(&painter, a, tip, if sel { t.text } else { t.text2 }, if sel { 2.4 } else { 1.6 });
            label(&painter, &t, a + vec2(8.0, -10.0), force, t.text2);
            spot = Some(tip);
        }
        if spot.is_none()
            && let Some(p) = r.at
        {
            spot = proj(p);
        }
        if let Some(s) = spot {
            let rad = if sel { 7.5 } else { 5.5 };
            painter.circle(s, rad, col, Stroke::new(2.0, t.surface));
            let text = r.value.clone().unwrap_or_else(|| format!("{}", i + 1));
            label(&painter, &t, s + vec2(10.0, 4.0), &text, if sel { t.text } else { col });
            if resp.clicked() && !was_picking && resp.interact_pointer_pos().is_some_and(|q| q.distance(s) < 12.0) {
                clicked_pin = Some(i);
            }
        }
    }
    for c in &b.loads {
        for (p, d, size) in &c.arrows {
            let proj = |p: Vec3| sim.view.cam.project(p, rect.size()).map(|s| rect.min + s.to_vec2());
            if let (Some(a), Some(tip)) = (proj(*p - *d * 18.0), proj(*p)) {
                arrow(&painter, a, tip, t.accent, 2.0);
                let name = if b.loads.len() > 1 { format!("{size} ({})", c.name) } else { size.clone() };
                label(&painter, &t, a + vec2(8.0, -10.0), &name, t.accent);
            }
        }
    }
    if let Some(i) = clicked_pin {
        sim.selected = Some(i);
    }
    if resp.dragged() || resp.is_pointer_button_down_on() {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }

    // ---- the details panel
    widgets::floating_panel(ui, aside, &t, "sim-panel");
    let inner = aside.shrink2(vec2(18.0, 16.0));
    let mut pui = widgets::child(ui, inner, ("sim-panel-ui", project.id));
    pui.spacing_mut().item_spacing = vec2(6.0, 6.0);
    let mut write: Option<String> = None;
    let mut fine: Option<(String, String)> = None;
    egui::ScrollArea::vertical().id_salt(("sim-scroll", project.id)).auto_shrink([false, false]).show(&mut pui, |ui| {
        ui.set_width(inner.width() - 10.0);
        let (pass, fail, open) = b.checks.iter().fold((0, 0, 0), |a, c| match c.pass {
            Some(true) => (a.0 + 1, a.1, a.2),
            Some(false) => (a.0, a.1 + 1, a.2),
            None => (a.0, a.1, a.2 + 1),
        });
        ui.label(RichText::new("Simulation").font(sans(17.0, 700)).color(t.text));
        let mut head = vec![];
        if !b.checks.is_empty() {
            head.push(format!("{pass} passed"));
            if fail > 0 {
                head.push(format!("{fail} failed"));
            }
            if open > 0 {
                head.push(format!("{open} not measured"));
            }
        }
        head.push(if building { "building…".to_string() } else { format!("built in {:.0} ms", b.total_ms) });
        ui.label(RichText::new(head.join(" · ")).font(sans(12.5, 500)).color(t.muted));
        if building {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        // A build with errors: say so, with the first error and its fix.
        if b.errors > 0 {
            box_frame(ui, t.bad_bg, |ui| {
                ui.label(RichText::new(format!("The last build has {} error{}; the view shows the last good one.", b.errors, if b.errors == 1 { "" } else { "s" })).font(sans(12.5, 600)).color(t.bad));
                for d in b.diags.iter().filter(|d| d.error).take(2) {
                    ui.label(RichText::new(format!("error[{}] line {}: {}", d.code, d.line, d.message)).font(sans(12.0, 500)).color(t.text));
                    if let Some(f) = &d.fix {
                        ui.label(RichText::new(format!("fix: {f}")).font(sans(12.0, 400)).color(t.text2));
                    }
                }
            });
        }

        // Loads and supports, what the tiered structural solve found, and the checks that read it.
        let structural: Vec<usize> = (0..b.checks.len()).filter(|&i| is_structural(&b.checks[i].text)).collect();
        section(ui, &t, "Loads and strength");
        if b.loads.is_empty() {
            ui.label(RichText::new("No loads. A `load 5 N at part.face toward -z` line with a `fixed part.face` line makes a load case: every build solves it with the reduced models (beam, plate), and `check stress(...)`, `deflection(...)` or `safety_factor(...)` lines run FEA when it is close to the limit.").font(sans(12.0, 400)).color(t.muted));
        }
        for c in &b.loads {
            box_frame(ui, t.bg2, |ui| {
                ui.label(RichText::new(format!("case {}", c.head)).font(sans(12.5, 650)).color(t.text));
                for l in &c.lines {
                    ui.label(RichText::new(l).font(sans(12.0, 400)).color(t.text2));
                }
            });
            let tag = format!(" case {}", c.name);
            for n in b.notes.iter().filter(|n| (n.starts_with("structural: ") || n.starts_with("stress concentration: ")) && (n.contains(&format!("{tag},")) || n.contains(&format!("{tag}:")))) {
                ui.label(RichText::new(n).font(sans(12.0, 400)).color(t.text2));
            }
        }
        for n in b.notes.iter().filter(|n| n.starts_with("structural: ") && !b.loads.iter().any(|c| n.contains(&format!(" case {}", c.name)))) {
            ui.label(RichText::new(n).font(sans(12.0, 400)).color(t.text2));
        }
        for d in b.diags.iter().filter(|d| d.code.starts_with("W064") || d.code.starts_with("E064")) {
            box_frame(ui, if d.error { t.bad_bg } else { t.warn_bg }, |ui| {
                ui.label(RichText::new(format!("{}[{}] line {}", if d.error { "error" } else { "warning" }, d.code, d.line)).font(mono(11.5, 650)).color(if d.error { t.bad } else { t.warn }));
                ui.label(RichText::new(&d.message).font(sans(12.5, 500)).color(t.text));
                if let Some(f) = &d.fix {
                    ui.label(RichText::new(format!("fix: {f}")).font(sans(12.0, 400)).color(t.text2));
                }
            });
        }
        for &i in &structural {
            if check_row(ui, &t, &b.checks[i], &reads[i], i, sim.selected == Some(i)) {
                sim.selected = if sim.selected == Some(i) { None } else { Some(i) };
            }
            let c = &b.checks[i].text;
            let (word, to) = if c.contains("fine: true") { ("Back to the automatic tier", without_fine(c)) } else { ("Run fine FEA (up to 20 s)", with_fine(c)) };
            if let Some(to) = to
                && !building
                && ui.add(egui::Label::new(RichText::new(word).font(sans(12.0, 600)).color(t.accent)).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand).clicked()
            {
                fine = Some((c.clone(), to));
            }
        }

        // Load tests, then the other checks.
        let loads: Vec<usize> = (0..b.checks.len()).filter(|&i| b.checks[i].text.starts_with("moves(")).collect();
        let others: Vec<usize> = (0..b.checks.len()).filter(|i| !loads.contains(i) && !structural.contains(i)).collect();
        section(ui, &t, "Load tests");
        if loads.is_empty() {
            ui.label(RichText::new("None yet. A load test is a `check moves(part, load: …, at: …) <= … mm`: the build settles the part on what holds it, pushes it with the load and reports how far it goes and what stops it.").font(sans(12.0, 400)).color(t.muted));
        }
        for &i in &loads {
            if check_row(ui, &t, &b.checks[i], &reads[i], i, sim.selected == Some(i)) {
                sim.selected = if sim.selected == Some(i) { None } else { Some(i) };
            }
        }
        form(ui, &t, &mut sim.form, &b, &mut write);

        section(ui, &t, "Other checks");
        if others.is_empty() {
            ui.label(RichText::new("No other `check` lines in this design.").font(sans(12.0, 400)).color(t.muted));
        }
        for &i in &others {
            if check_row(ui, &t, &b.checks[i], &reads[i], i, sim.selected == Some(i)) {
                sim.selected = if sim.selected == Some(i) { None } else { Some(i) };
            }
        }

        // What the settling and standing found without being asked.
        let probs: Vec<&Diag> = b.diags.iter().filter(|d| physics(d)).collect();
        let notes: Vec<&String> = b.notes.iter().filter(|n| physics_note(n)).collect();
        section(ui, &t, "Standing and holding");
        if probs.is_empty() && notes.is_empty() {
            ui.label(RichText::new("Nothing to report.").font(sans(12.0, 400)).color(t.muted));
        }
        for d in probs {
            box_frame(ui, if d.error { t.bad_bg } else { t.warn_bg }, |ui| {
                ui.label(RichText::new(format!("{}[{}] line {}", if d.error { "error" } else { "warning" }, d.code, d.line)).font(mono(11.5, 650)).color(if d.error { t.bad } else { t.warn }));
                ui.label(RichText::new(&d.message).font(sans(12.5, 500)).color(t.text));
                if let Some(f) = &d.fix {
                    ui.label(RichText::new(format!("fix: {f}")).font(sans(12.0, 400)).color(t.text2));
                }
            });
        }
        for n in notes {
            ui.label(RichText::new(n).font(sans(12.0, 400)).color(t.text2));
        }

        // The build's own account of what it checked and what it did not.
        if let Some(n) = b.notes.iter().find(|n| n.starts_with("checked: ")) {
            section(ui, &t, "What the build checked");
            let (yes, no) = n["checked: ".len()..].split_once(". Not checked: ").unwrap_or((&n["checked: ".len()..], ""));
            for item in yes.split("; ") {
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 16.0), Sense::hover());
                    icons::paint(ui.painter(), icons::CIRCLE_CHECK, r.center(), 12.0, t.ok);
                    ui.add(egui::Label::new(RichText::new(item).font(sans(12.0, 400)).color(t.text2)).wrap());
                });
            }
            if !no.is_empty() {
                ui.add_space(2.0);
                ui.label(RichText::new(format!("Not checked: {no}")).font(sans(12.0, 400)).color(t.muted));
            }
        }
        ui.add_space(4.0);
        ui.label(RichText::new("Markers show where a check measured, arrows the loads, and a red part failed a check. The structural solve reports numbers and where they peak, not a field, so the view draws no stress colours; there is no thermal or airflow solver.").font(sans(11.5, 400)).color(t.muted));
        ui.add_space(8.0);
    });

    // Fine FEA on a structural check: `fine: true` in its call, written into the source.
    if let Some((text, to)) = fine
        && let Some(doc) = app.docs.get_mut(&id)
    {
        let at = doc.text.match_indices(&format!("check {text}")).map(|(k, _)| k + "check ".len()).next().or_else(|| doc.text.find(&text));
        match at {
            Some(k) => {
                let r = doc.apply_edit(k..k + text.len(), &to, now);
                app.notify(format!("Wrote `check {to}`{}", if r.is_ok() { "; rebuilding" } else { " (not saved: could not write the file)" }));
            }
            None => app.notify(format!("Could not find `check {text}` in the source: edit it in Code")),
        }
    }
    // A new load test goes into the source; the design rebuilds from it.
    if let Some(line) = write
        && let Some(doc) = app.docs.get_mut(&id)
    {
        let clean = !doc.dirty();
        if !doc.text.is_empty() && !doc.text.ends_with('\n') {
            doc.text.push('\n');
        }
        doc.text.push_str(&line);
        doc.text.push('\n');
        doc.edited(now);
        let saved = if clean { doc.save().map(|_| " and saved").unwrap_or(" (not saved: could not write the file)") } else { " (unsaved, with your other edits)" };
        app.notify(format!("Added `{line}`{saved}"));
    }
    app.editor.simulation = st;
}

/// A check the tiered structural solve answers (reduced models, then FEA).
fn is_structural(text: &str) -> bool {
    ["deflection(", "stress(", "safety_factor(", "buckling(", "fatigue(", "creep("].iter().any(|m| text.starts_with(m))
}

/// `stress(s) <= 20 MPa` -> `stress(s, fine: true) <= 20 MPa` (as ploceus-eval's own fix line writes it).
fn with_fine(text: &str) -> Option<String> {
    let open = text.find('(')?;
    let mut depth = 0;
    for (k, c) in text[open..].char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    let at = open + k;
                    return Some(format!("{}, fine: true{}", &text[..at], &text[at..]));
                }
            }
            _ => {}
        }
    }
    None
}

fn without_fine(text: &str) -> Option<String> {
    text.contains(", fine: true").then(|| text.replacen(", fine: true", "", 1))
}

/// The face a ray hits first: (part, face).
fn pick(b: &Build, o: Vec3, d: Vec3) -> Option<(usize, u32)> {
    let mut best: Option<(f32, usize, u32)> = None;
    for (pi, p) in b.parts.iter().enumerate() {
        for (ti, [a, bb, c]) in p.tris.iter().enumerate() {
            let (e1, e2) = (*bb - *a, *c - *a);
            let h = d.cross(e2);
            let det = e1.dot(h);
            if det.abs() < 1e-9 {
                continue;
            }
            let s = o - *a;
            let u = s.dot(h) / det;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = s.cross(e1);
            let v = d.dot(q) / det;
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let dist = e2.dot(q) / det;
            if dist > 0.0 && best.is_none_or(|x| dist < x.0) {
                best = Some((dist, pi, p.tri_face.get(ti).copied().unwrap_or(0)));
            }
        }
    }
    best.map(|x| (x.1, x.2))
}

fn arrow(p: &egui::Painter, from: Pos2, to: Pos2, col: Color32, w: f32) {
    p.line_segment([from, to], Stroke::new(w, col));
    let d = (to - from).normalized();
    let n = vec2(-d.y, d.x);
    p.add(Shape::convex_polygon(vec![to, to - d * 9.0 + n * 4.5, to - d * 9.0 - n * 4.5], col, Stroke::NONE));
}

fn label(p: &egui::Painter, t: &Theme, at: Pos2, text: &str, col: Color32) {
    let g = p.layout_no_wrap(text.to_string(), mono(11.5, 650), col);
    let r = Rect::from_min_size(at, g.size() + vec2(10.0, 6.0));
    p.rect_filled(r, widgets::cr(6.0), t.surface.gamma_multiply(0.92));
    p.galley(r.min + vec2(5.0, 3.0), g, col);
}

fn empty(ui: &mut Ui, rect: Rect, t: &Theme, title: &str, body: &str) {
    let p = ui.painter();
    let c = rect.center();
    icons::paint(p, icons::ACTIVITY, c - vec2(0.0, 44.0), 26.0, t.muted);
    p.text(c - vec2(0.0, 12.0), Align2::CENTER_CENTER, title, sans(16.0, 650), t.text);
    let g = p.layout(body.to_string(), sans(13.0, 400), t.muted, 380.0);
    let w = g.size().x;
    p.galley(pos2(c.x - w / 2.0, c.y + 8.0), g, t.muted);
}

fn section(ui: &mut Ui, t: &Theme, title: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(title).font(sans(13.5, 680)).color(t.text));
}

fn box_frame(ui: &mut Ui, fill: Color32, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE.fill(fill).inner_margin(egui::Margin::symmetric(10, 8)).corner_radius(widgets::cr(10.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

/// One check: its status, the line as written, the value and the build's words. Returns
/// whether it was clicked.
fn check_row(ui: &mut Ui, t: &Theme, c: &Check, r: &Read, i: usize, sel: bool) -> bool {
    let (ic, col, word) = match c.pass {
        Some(true) => (icons::CIRCLE_CHECK, t.ok, "pass"),
        Some(false) => (icons::CIRCLE_X, t.bad, "FAIL"),
        None => (icons::CIRCLE_HELP, t.muted, "not measured"),
    };
    let id = Id::NULL.with(("sim-check", i));
    let hovered = ui.ctx().data(|m| m.get_temp::<bool>(id)).unwrap_or(false);
    let fill = if sel { t.accent_bg } else if hovered { mix(t.surface, 0.5, t.bg2) } else { Color32::TRANSPARENT };
    let out = egui::Frame::NONE.fill(fill).inner_margin(egui::Margin::symmetric(8, 6)).corner_radius(widgets::cr(10.0)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let (rr, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
            icons::paint(ui.painter(), ic, rr.center(), 14.0, col);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(word).font(sans(11.5, 700)).color(col));
                    if let Some(v) = &r.value {
                        ui.label(RichText::new(v).font(mono(12.5, 700)).color(t.text));
                    }
                    if let Some((_, f, _)) = &r.load {
                        ui.label(RichText::new(format!("under {f}")).font(sans(11.5, 500)).color(t.muted));
                    }
                });
                ui.label(RichText::new(&c.text).font(mono(11.5, 600)).color(t.text));
                if !c.detail.is_empty() {
                    ui.label(RichText::new(&c.detail).font(sans(12.0, 400)).color(t.text2));
                }
            });
        });
    });
    let resp = ui.interact(out.response.rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    ui.ctx().data_mut(|m| m.insert_temp(id, resp.hovered()));
    resp.clicked()
}

/// "Add a load test": part, load, where and which way it pushes, and the limit, written
/// as a `check moves(…)` line.
fn form(ui: &mut Ui, t: &Theme, f: &mut Form, b: &Build, write: &mut Option<String>) {
    let parts: Vec<&str> = b.parts.iter().filter(|p| !p.reference).map(|p| p.name).collect();
    if parts.is_empty() {
        return;
    }
    if !f.open {
        if ui.add(egui::Button::new(RichText::new("+ Add a load test").font(sans(12.5, 600)).color(t.text))).clicked() {
            f.open = true;
            if !parts.contains(&f.part.as_str()) {
                f.part = parts[0].to_string();
            }
        }
        return;
    }
    box_frame(ui, mix(t.surface, 0.5, t.bg2), |ui| {
        ui.label(RichText::new("New load test").font(sans(12.5, 650)).color(t.text));
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("part").font(sans(12.0, 500)).color(t.muted));
            for p in &parts {
                if ui.selectable_label(f.part == *p, RichText::new(*p).font(mono(11.5, 600))).clicked() && f.part != *p {
                    f.part = p.to_string();
                    f.at.clear();
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("load").font(sans(12.0, 500)).color(t.muted));
            ui.add(egui::TextEdit::singleline(&mut f.load).desired_width(80.0).font(mono(12.0, 500)).hint_text("2 kg or 20 N"));
            ui.label(RichText::new("moves at most").font(sans(12.0, 500)).color(t.muted));
            ui.add(egui::TextEdit::singleline(&mut f.limit).desired_width(40.0).font(mono(12.0, 500)));
            ui.label(RichText::new("mm").font(sans(12.0, 500)).color(t.muted));
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("at").font(sans(12.0, 500)).color(t.muted));
            ui.add(egui::TextEdit::singleline(&mut f.at).desired_width(150.0).font(mono(12.0, 500)).hint_text("part.feature"));
            let pick = if f.picking { "click a face…" } else { "pick in view" };
            if ui.selectable_label(f.picking, RichText::new(pick).font(sans(12.0, 500))).clicked() {
                f.picking = !f.picking;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("toward").font(sans(12.0, 500)).color(t.muted));
            for (k, w) in TOWARD.iter().enumerate().take(6) {
                if ui.selectable_label(f.toward == k, RichText::new(*w).font(mono(11.5, 500))).clicked() {
                    f.toward = k;
                }
            }
        });
        let line = load_line(f);
        match &line {
            Ok(l) => ui.label(RichText::new(l).font(mono(11.5, 500)).color(t.text2)),
            Err(e) => ui.label(RichText::new(e).font(sans(12.0, 500)).color(t.warn)),
        };
        ui.horizontal(|ui| {
            if ui.add_enabled(line.is_ok(), egui::Button::new(RichText::new("Add to the design").font(sans(12.5, 650)))).clicked() {
                *write = line.ok();
                f.open = false;
                f.picking = false;
            }
            if ui.button(RichText::new("Cancel").font(sans(12.5, 500))).clicked() {
                f.open = false;
                f.picking = false;
            }
        });
    });
}

/// The `check` line the form writes, or what is missing.
fn load_line(f: &Form) -> Result<String, String> {
    let load = f.load.trim();
    let ok_load = load.split_once(' ').is_some_and(|(n, u)| n.parse::<f64>().is_ok() && matches!(u.trim(), "N" | "kg" | "g"));
    if !ok_load {
        return Err("load: a force or a weight, like 20 N or 2 kg".into());
    }
    let limit: f64 = f.limit.trim().parse().map_err(|_| "moves at most: a number of mm".to_string())?;
    let at = f.at.trim();
    if at.is_empty() {
        return Err("at: pick the face the load pushes on, or type part.feature".into());
    }
    if !at.starts_with(&format!("{}.", f.part)) {
        return Err(format!("at: a feature of `{}` (`{}.<feature>`)", f.part, f.part));
    }
    let toward = if f.toward == 0 { String::new() } else { format!(", toward: {}", TOWARD[f.toward]) };
    Ok(format!("check moves({}, load: {load}, at: {at}{toward}) <= {} mm", f.part, trim(limit)))
}

fn trim(x: f64) -> String {
    let s = format!("{x:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

// ---------------------------------------------------------------- easing and transitions (view cube)


/// `cubic-bezier(x1, y1, x2, y2)`, solved for x the way browsers do (Newton, then bisection).
#[derive(Clone, Copy)]
struct Bezier(f64, f64, f64, f64);

/// `--ease` (app.css).
#[cfg(test)]
const EASE: Bezier = Bezier(0.22, 1.0, 0.36, 1.0);
/// The `ease` keyword: what a `transition` without a timing function uses.
const CSS_EASE: Bezier = Bezier(0.25, 0.1, 0.25, 1.0);
#[cfg(test)]
const EASE_IN_OUT: Bezier = Bezier(0.42, 0.0, 0.58, 1.0);

impl Bezier {
    fn at(self, x: f32) -> f32 {
        let x = x as f64;
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let Bezier(x1, y1, x2, y2) = self;
        let (cx, cy) = (3.0 * x1, 3.0 * y1);
        let (bx, by) = (3.0 * (x2 - x1) - cx, 3.0 * (y2 - y1) - cy);
        let (ax, ay) = (1.0 - cx - bx, 1.0 - cy - by);
        let sx = |t: f64| ((ax * t + bx) * t + cx) * t;
        let mut t = x;
        let mut solved = false;
        for _ in 0..8 {
            let e = sx(t) - x;
            if e.abs() < 1e-7 {
                solved = true;
                break;
            }
            let d = (3.0 * ax * t + 2.0 * bx) * t + cx;
            if d.abs() < 1e-6 {
                break;
            }
            t -= e / d;
        }
        if !solved || !(0.0..=1.0).contains(&t) {
            let (mut lo, mut hi) = (0.0, 1.0);
            t = x;
            for _ in 0..60 {
                let v = sx(t);
                if (v - x).abs() < 1e-7 {
                    break;
                }
                if x > v {
                    lo = t;
                } else {
                    hi = t;
                }
                t = (lo + hi) / 2.0;
            }
        }
        (((ay * t + by) * t + cy) * t) as f32
    }
}
/// `PLOCEUS_SIM_T=0.1` holds every animation that many seconds after it began (screenshots).
fn frozen() -> Option<f64> {
    static T: std::sync::OnceLock<Option<f64>> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var("PLOCEUS_SIM_T").ok().and_then(|s| s.parse().ok()))
}

fn clock(ui: &Ui) -> f64 {
    ui.input(|i| i.time)
}

#[derive(Clone)]
struct Tr {
    from: [f32; 4],
    to: [f32; 4],
    at: f64,
    dur: f32,
    /// Reversing-adjusted start value and shortening factor (CSS Transitions §3).
    back: [f32; 4],
    factor: f32,
}

/// A CSS `transition` toward `target`. A change restarts from the current value;
/// reversing a running transition is shortened like the browser does. The first
/// value is taken as is (no transition from the initial style).
fn tr4(ui: &Ui, id: Id, target: [f32; 4], dur: f32, curve: Bezier) -> [f32; 4] {
    let t = clock(ui);
    let progress = move |s: &Tr| {
        let e = (t - s.at).max(0.0);
        let e = frozen().map_or(e, |f| e.min(f));
        (e as f32 / (s.dur * s.factor).max(1e-6)).min(1.0)
    };
    let value = move |s: &Tr, p: f32| {
        let k = curve.at(p);
        std::array::from_fn(|i| s.from[i] + (s.to[i] - s.from[i]) * k)
    };
    let (v, moving) = ui.data_mut(|d| {
        let s = d.get_temp_mut_or_insert_with(id, || Tr { from: target, to: target, at: t, dur, back: target, factor: 1.0 });
        if s.to != target {
            let p = progress(s);
            let cur = value(s, p);
            *s = if p < 1.0 && target == s.back {
                let factor = (curve.at(p) * s.factor + 1.0 - s.factor).clamp(0.0, 1.0);
                Tr { from: cur, to: target, at: t, dur, back: s.to, factor }
            } else {
                Tr { from: cur, to: target, at: t, dur, back: cur, factor: 1.0 }
            };
        }
        let p = progress(s);
        (value(s, p), p < 1.0)
    });
    if moving {
        ui.ctx().request_repaint();
    }
    v
}

/// A colour transition, interpolated premultiplied like CSS.
fn trc(ui: &Ui, id: Id, target: Color32, dur: f32, curve: Bezier) -> Color32 {
    let v = tr4(ui, id, target.to_array().map(|c| c as f32), dur, curve);
    let b = |x: f32| x.round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(b(v[0]), b(v[1]), b(v[2]), b(v[3]))
}

// ---------------------------------------------------------------- view cube

/// `ViewCube.svelte`: a 60px CSS cube turned with the camera; drag to orbit. Returns
/// the face clicked (lowercase), which the caller turns to with `viewOrbit`'s tween.
pub(crate) fn view_cube(ui: &mut Ui, cam: &mut Camera, c: Pos2, t: &Theme, drag: &mut Option<(Pos2, bool)>, tween: &mut Option<(f64, Camera, Camera)>) -> Option<&'static str> {
    let dir = cam.dir();
    let fwd = -dir;
    let right = fwd.cross(Vec3::Z).normalize_or(Vec3::X);
    let up = right.cross(fwd).normalize_or(Vec3::Z);
    let proj = |p: Vec3| c + vec2(p.dot(right), -p.dot(up));
    // label, normal, text right, text up, fill (0 odd, 1 even, 2 plain)
    let faces: [(&str, Vec3, Vec3, Vec3, u8); 6] = [
        ("Front", -Vec3::Y, Vec3::X, Vec3::Z, 0),
        ("Right", Vec3::X, Vec3::Y, Vec3::Z, 1),
        ("Back", Vec3::Y, -Vec3::X, Vec3::Z, 0),
        ("Left", -Vec3::X, -Vec3::Y, Vec3::Z, 1),
        // rotateX(90deg): the label's top edge points to the back (+Y), readable from the front.
        ("Top", Vec3::Z, Vec3::X, Vec3::Y, 2),
        ("Bottom", -Vec3::Z, Vec3::X, -Vec3::Y, 1),
    ];
    // Face-local CSS px (x right, y down, 0..60) to screen.
    let corner = |i: usize, a: f32, b: f32| proj(faces[i].1 * 30.0 + faces[i].2 * (a - 30.0) + faces[i].3 * (30.0 - b));
    let widget = Rect::from_center_size(c, vec2(118.0, 108.0));
    let resp = ui.interact(widget, ui.scope_id().with("view-cube"), Sense::click_and_drag());
    let visible: Vec<usize> = (0..6).filter(|&i| faces[i].1.dot(dir) > 0.02).collect();
    let inside = |i: usize, q: Pos2| {
        let o = corner(i, 0.0, 0.0);
        let ex = corner(i, 60.0, 0.0) - o;
        let ey = corner(i, 0.0, 60.0) - o;
        let det = ex.x * ey.y - ex.y * ey.x;
        if det.abs() < 1e-3 {
            return false;
        }
        let v = q - o;
        let a = (v.x * ey.y - v.y * ey.x) / det;
        let b = (ex.x * v.y - ex.y * v.x) / det;
        (0.0..=1.0).contains(&a) && (0.0..=1.0).contains(&b)
    };
    let hovered = resp.hover_pos().and_then(|q| visible.iter().copied().find(|&i| inside(i, q)));
    // `.face { cursor: grab }`; around the faces the canvas (grab) shows through.
    if resp.hovered() || resp.dragged() {
        let held = resp.dragged() || resp.is_pointer_button_down_on();
        ui.ctx().set_cursor_icon(if held { CursorIcon::Grabbing } else { CursorIcon::Grab });
    }
    // Drag orbits (after 4px), click turns to the face.
    if resp.drag_started() {
        *drag = resp.interact_pointer_pos().map(|p| (p, false));
    }
    if resp.dragged()
        && let (Some((start, moved)), Some(pp)) = (drag.as_mut(), resp.interact_pointer_pos())
    {
        if !*moved && (pp - *start).length() >= 4.0 {
            *moved = true;
        }
        if *moved {
            let dd = resp.drag_delta();
            *tween = None;
            cam.yaw -= dd.x * 0.018;
            cam.pitch = (cam.pitch + dd.y * 0.018).clamp(-1.55, 1.55);
        }
    }
    if resp.drag_stopped() {
        *drag = None;
    }
    let clicked = if resp.clicked() { hovered.map(|i| ["front", "right", "back", "left", "top", "bottom"][i]) } else { None };
    let p = ui.painter().clone();
    // drop-shadow(0 4px 5px rgb(0 0 0 / .10)), approximated with offset silhouettes.
    for (k, off) in [vec2(0.0, 4.0), vec2(-2.0, 4.0), vec2(2.0, 4.0), vec2(0.0, 6.5), vec2(0.0, 2.0)].iter().enumerate() {
        for &i in &visible {
            let pts: Vec<Pos2> = [(0.0, 0.0), (60.0, 0.0), (60.0, 60.0), (0.0, 60.0)].iter().map(|(a, b)| corner(i, *a, *b) + *off).collect();
            p.add(Shape::convex_polygon(pts, Color32::from_black_alpha(if k == 0 { 9 } else { 5 }), Stroke::NONE));
        }
    }
    let border = mix(t.surface, 0.79, t.text);
    let hover_bg = mix(t.surface, 0.8, hex(0x609aff));
    let id = ui.scope_id().with("view-cube");
    let font_px = ui.ctx().fonts(|f| f.font_image_resolution());
    for &i in &visible {
        let f = &faces[i];
        let (c0, c1) = match f.4 {
            0 => (t.surface, t.bg2),
            1 => (t.bg2, t.bg3),
            _ => (t.surface, t.surface),
        };
        // `transition: background 120ms` (ease). The gradient (`background-image`) cannot
        // transition and switches at once; `background-color` goes from transparent (or
        // the Top face's surface) to the hover colour. So a gradient face clears and fills
        // in on hover, and snaps back on leave; Top fades both ways. Text colour snaps.
        let on = hovered == Some(i);
        let fill = trc(ui, id.with(("bg", i)), if on { hover_bg } else if f.4 == 2 { t.surface } else { Color32::TRANSPARENT }, 0.12, CSS_EASE);
        // linear-gradient(145deg) in face-local px.
        let grad = |x: f32, y: f32| {
            if on || f.4 == 2 {
                return fill;
            }
            let k = 0.5 + ((x - 30.0) * 0.5736 + (y - 30.0) * 0.8192) / 83.57;
            lerp_color(c0, c1, k)
        };
        let mut mesh = Mesh::default();
        for (x, y) in [(0.0, 0.0), (60.0, 0.0), (60.0, 60.0), (0.0, 60.0)] {
            mesh.colored_vertex(corner(i, x, y), grad(x, y));
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(Shape::mesh(mesh));
        let outline = vec![corner(i, 0.0, 0.0), corner(i, 60.0, 0.0), corner(i, 60.0, 60.0), corner(i, 0.0, 60.0)];
        p.add(Shape::closed_line(outline, Stroke::new(1.0, border)));
        // Label: lay the galley out flat, then map its glyph quads onto the face.
        let g = widgets::galley_ls(ui, f.0, sans(12.0, 650), if on { t.text } else { t.text2 }, -0.01);
        let origin = vec2(30.0 - g.size().x / 2.0, 30.0 - g.size().y / 2.0);
        let mut tm = Mesh::with_texture(egui::TextureId::default());
        for row in &g.rows {
            let base = tm.vertices.len() as u32;
            for v in &row.row.visuals.mesh.vertices {
                let lp = origin + row.pos.to_vec2() + v.pos.to_vec2();
                tm.vertices.push(egui::epaint::Vertex { pos: corner(i, lp.x, lp.y), uv: pos2(v.uv.x / font_px[0] as f32, v.uv.y / font_px[1] as f32), color: v.color });
            }
            tm.indices.extend(row.row.visuals.mesh.indices.iter().map(|ix| ix + base));
        }
        p.add(Shape::mesh(tm));
    }
    clicked
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bezier_matches_reference() {
        // Reference values from an 80-step bisection of the same curves.
        let cases = [(0.1, 0.4011, 0.0948, 0.01972), (0.25, 0.76486, 0.40851, 0.12916), (0.5, 0.96138, 0.8024, 0.5), (0.75, 0.99689, 0.96046, 0.87084)];
        for (x, e, c, io) in cases {
            assert!((EASE.at(x) - e).abs() < 1e-4, "ease {x}");
            assert!((CSS_EASE.at(x) - c).abs() < 1e-4, "css ease {x}");
            assert!((EASE_IN_OUT.at(x) - io).abs() < 1e-4, "ease-in-out {x}");
        }
        assert_eq!(EASE.at(0.0), 0.0);
        assert_eq!(EASE.at(1.0), 1.0);
    }

    #[test]
    fn fine_fea_is_written_into_the_check() {
        assert!(is_structural("stress(hook) <= 20 MPa") && !is_structural("moves(hook, load: 5 N, at: hook.tip) <= 1 mm"));
        assert_eq!(with_fine("stress(hook) <= hook.material.yield / 2").as_deref(), Some("stress(hook, fine: true) <= hook.material.yield / 2"));
        assert_eq!(with_fine("deflection(hook, at: hook.arm.top) <= 8 mm").as_deref(), Some("deflection(hook, at: hook.arm.top, fine: true) <= 8 mm"));
        assert_eq!(without_fine("stress(hook, fine: true) <= 20 MPa").as_deref(), Some("stress(hook) <= 20 MPa"));
        let b = Build::crashed(String::new());
        let c = Check { text: "stress(hook) <= 20 MPa".into(), pass: Some(true), detail: "stress(hook) is 14.9 MPa at (2.5, 5, 13) in case main [reduced: …]".into() };
        assert_eq!(read(&c, &b).value.as_deref(), Some("14.9 MPa"));
    }

    #[test]
    fn reads_a_load_test() {
        let b = Build::crashed(String::new());
        let c = Check { text: "moves(hook, load: bag, at: hook.tip) <= 1 mm".into(), pass: Some(true), detail: "moves(hook, load: bag, at: hook.tip) is 0.91 mm under 19.6 N at (-25.4, -58.5, 31.4): it settles".into() };
        let r = read(&c, &b);
        assert_eq!(r.value.as_deref(), Some("0.91 mm"));
        let (p, f, d) = r.load.unwrap();
        assert_eq!((p, f.as_str(), d), (Vec3::new(-25.4, -58.5, 31.4), "19.6 N", -Vec3::Z));
        let c = Check { text: "min_wall(hook) >= 1.6".into(), pass: Some(true), detail: "min_wall(hook) is 4 mm, between `a` and `b` near (-21.8, -2, 21.3)".into() };
        let r = read(&c, &b);
        assert_eq!(r.value.as_deref(), Some("4 mm"));
        assert_eq!(r.at, Some(Vec3::new(-21.8, -2.0, 21.3)));
    }

    #[test]
    fn writes_a_load_test() {
        let mut f = Form { part: "hook".into(), at: "hook.tip".into(), ..Default::default() };
        assert_eq!(load_line(&f).unwrap(), "check moves(hook, load: 2 kg, at: hook.tip) <= 1 mm");
        f.toward = 4;
        f.load = "20 N".into();
        f.limit = "0.5".into();
        assert_eq!(load_line(&f).unwrap(), "check moves(hook, load: 20 N, at: hook.tip, toward: +y) <= 0.5 mm");
        f.at = "other.tip".into();
        assert!(load_line(&f).is_err());
    }
}
