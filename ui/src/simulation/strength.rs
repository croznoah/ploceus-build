//! The Strength page: the load case picked from a list that opens in place, how it holds, where
//! it is stressed, and under those what it assumes (edited here, written to the design) and how
//! it was solved.
use super::answers::{self, Case, Group, Status};
use super::panel::*;
use super::*;
use crate::theme::alpha;
use egui::StrokeKind;

pub(super) fn show(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, log: &[crate::real::BuildLog], actions: &mut Actions) {
    let b = frame.build;
    let a = frame.summary.get(Group::Strength);
    if sim.historical() {
        ui.add_space(16.);
        let title = sim.study.current.as_ref().map(|r| r.title()).unwrap_or_default();
        ui.add(egui::Label::new(RichText::new(&title).font(sans(15., 650)).color(t.text)).wrap()).on_hover_text("An earlier version of this design, with the shape and results saved then.");
        ui.add_space(12.);
        locations(ui, t, sim);
        ui.add_space(4.);
        solver(ui, t, sim, frame, None, log, actions);
        return;
    }
    let (Some(&(index, part)), Some(case)) = (frame.choices.get(sim.choice), frame.cases.get(sim.choice)) else {
        ui.add_space(16.);
        ui.add(egui::Label::new(RichText::new(a.map_or("Strength is not tested", |a| &a.title)).font(sans(15., 650)).color(t.text)).wrap()).on_hover_text(Group::Strength.about());
        ui.add_space(14.);
        if sim.loading.open {
            forms::loading(ui, t, sim, frame, actions);
        } else {
            forms::add_load(ui, sim, frame);
        }
        ui.add_space(16.);
        if let Some(a) = a {
            design_checks(ui, t, sim, frame, a, actions);
            warnings(ui, t, sim, b, a);
        }
        return;
    };
    picker(ui, t, sim, frame);
    reveal(ui, "new-load", sim.loading.open, |ui| {
        ui.add_space(8.);
        forms::loading(ui, t, sim, frame, actions);
    });
    ui.add_space(17.);

    // How it holds.
    let of = |v: Option<f64>| v.map_or(f32::NAN, |v| v as f32);
    let short = case.safety.is_some_and(|f| f < case.need.unwrap_or(1.));
    let least = match (case.need, case.safety) {
        (None, None) => "Needs a check".into(),
        (Some(n), _) => format!("Min. {}", answers::times(n)),
        (None, _) => "No minimum set".into(),
    };
    let most = case.most.map_or("No limit set".into(), |m| format!("Max. {} mm", answers::figures(m)));
    // (With no quick model and no check, the 3D solve still knows how far it bends.)
    let moved = case.moved.or_else(|| sim.study.result.as_ref().map(|f| f.range[1].1 as f64));
    stats(
        ui,
        t,
        &[
            Stat { label: "Safety factor".into(), value: of(case.safety), unit: "×".into(), sub: least, bad: short },
            Stat { label: "Max. displacement".into(), value: of(moved), unit: "mm".into(), sub: most, bad: moved.zip(case.most).is_some_and(|(m, most)| m > most) },
        ],
    );
    if case.safety.is_none() && frame.valid && !frame.building {
        ui.add_space(8.);
        if b.checks.iter().any(answers::out_of_time) {
            if link(ui, t, "Not solved in time. Solve it again") {
                actions.again = true;
            }
        } else if case.need.is_none() && link(ui, t, "Add a check for the safety factor") {
            actions.write = Some(format!("check safety_factor({part}) >= 2"));
        }
    }
    ui.add_space(17.);

    if let Some(e) = &sim.study.error {
        amber(ui, t, e);
        ui.add_space(12.);
    }
    rule(ui, t);
    ui.add_space(9.);
    if sim.spots.is_empty() && sim.study.result.is_none() && sim.study.error.is_none() {
        let r = caption(ui, t, "Critical locations", None);
        ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, "Stress", sans(12.5, 500), t.text2);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38. * 3.), Sense::hover());
        widgets::spinner(ui, r.left_top() + vec2(7., 19.), 13., t.muted);
        ui.painter().text(r.left_top() + vec2(21., 19.), Align2::LEFT_CENTER, "Working out where it is stressed…", sans(13., 500), t.text2);
    } else {
        locations(ui, t, sim);
    }
    ui.add_space(9.);

    let found = b.strength.iter().find(|s| s.part == part && s.case == case.case);
    let inside = found.and_then(|s| s.inside).map(|i| if i.infill > 0.999 { "Solid part".into() } else { format!("{}% infill", trim((i.infill * 1000.).round() / 10.)) });
    if section(ui, t, icons::INFO, "Assumptions", inside.as_deref(), sim.assume_open) {
        sim.assume_open = !sim.assume_open;
    }
    reveal(ui, "assumptions", sim.assume_open, |ui| {
        assumptions(ui, t, sim, frame, index, part, found, actions);
        ui.add_space(14.);
    });
    solver(ui, t, sim, frame, Some((index, part)), log, actions);
    if let Some(a) = a {
        design_checks(ui, t, sim, frame, a, actions);
        warnings(ui, t, sim, b, a);
    }
}

fn locations(ui: &mut Ui, t: &Theme, sim: &mut Sim) {
    let spots = std::mem::take(&mut sim.spots);
    if !spots.is_empty() {
        places(ui, t, sim, "Critical locations", "Stress", &spots);
    }
    sim.spots = spots;
}

/// The design's own strength checks. One that fails on something the figures above do not say
/// (its creep, a stress limit) opens them.
fn design_checks(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, a: &answers::Answer, actions: &mut Actions) {
    if a.checks.is_empty() {
        return;
    }
    let checks = &frame.build.checks;
    let said = |text: &str| text.starts_with("safety_factor(") || text.starts_with("deflection(");
    let open = sim.checks_open.unwrap_or_else(|| a.checks.iter().any(|&i| checks[i].pass == Some(false) && !said(&checks[i].text)));
    if section(ui, t, icons::LIST_CHECKS, "Checks in the design", None, open) {
        sim.checks_open = Some(!open);
    }
    reveal(ui, "design-checks", open, |ui| {
        panel::checks(ui, t, frame, sim, a, actions);
        ui.add_space(10.);
    });
}

// ---------------------------------------------------------------- the load case

/// "1 failed", "All 4 passed".
fn tally(cases: &[Case]) -> (Status, String) {
    let n = |s: Status| cases.iter().filter(|c| c.status == s).count();
    let all = cases.len();
    match (n(Status::Fail), n(Status::Warning), n(Status::NotTested)) {
        (0, 0, 0) if all == 1 => (Status::Pass, "Passed".into()),
        (0, 0, 0) => (Status::Pass, format!("All {all} passed")),
        (0, 0, k) => (Status::NotTested, if k == all { "Not tested".into() } else { format!("{k} not tested") }),
        (0, w, _) => (Status::Warning, if all == 1 { "Close to its limit".into() } else { format!("{w} close to the limit") }),
        (f, _, _) => (Status::Fail, if all == 1 { "Failed".into() } else { format!("{f} failed") }),
    }
}

fn picker(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>) {
    let cases = frame.cases;
    ui.add_space(8.);
    let head = caption(ui, t, "Load case", None);
    let (status, said) = tally(cases);
    let ink = tone(t, status).0;
    let g = widgets::galley(ui, said, sans(12.5, 560), ink);
    let x = widgets::put(ui.painter(), head.right_center(), Align2::RIGHT_CENTER, g).left();
    ui.painter().circle_filled(pos2(x - 9., head.center().y), 2.75, ink);

    let now = &cases[sim.choice];
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
    let lit = widgets::hover_css(ui, &resp);
    let k = widgets::anim(ui, resp.id.with("open"), sim.cases_open, 0.26);
    ui.painter().rect(r, 20., lerp_color(t.bg2, t.bg3, 0.5 * lit), Stroke::new(1., lerp_color(t.line2, t.muted, k.max(0.5 * lit))), StrokeKind::Inside);
    line(ui, t, r.shrink2(vec2(15., 0.)), now, 21.);
    chevron(ui, t, r.right_center() - vec2(20., 0.), sim.cases_open, lit, "cases");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &now.name));
    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        sim.cases_open = !sim.cases_open;
    }

    reveal(ui, "cases", sim.cases_open, |ui| {
        const H: f32 = 39.;
        ui.add_space(7.);
        let more = frame.valid && !frame.build.prints.is_empty();
        let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12. + H * (cases.len() + more as usize) as f32), Sense::hover());
        tile(ui.painter(), t, all, 18., 0.);
        let id = ui.scope_id().with("cases");
        let y = widgets::tween(ui.ctx(), id.with("at"), sim.choice as f32, 0.26, widgets::ease);
        let at = |i: f32| Rect::from_min_size(all.min + vec2(6., 6. + H * i), vec2(all.width() - 12., H));
        ui.painter().rect_filled(at(y), 12., t.bg3);
        for (i, c) in cases.iter().enumerate() {
            let r = at(i as f32);
            let resp = ui.interact(r, id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let on = i == sim.choice;
            let lit = widgets::hover_css(ui, &resp);
            if !on {
                ui.painter().rect_filled(r, 12., alpha(t.bg3, 0.45 * lit));
            }
            line(ui, t, r.shrink2(vec2(9., 0.)), c, 27.);
            let k = widgets::anim(ui, resp.id.with("on"), on, 0.2);
            icons::paint(ui.painter(), icons::CHECK, r.right_center() - vec2(17., 0.), 14. * (0.7 + 0.3 * k), alpha(t.text, k));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &c.name));
            if resp.clicked() && !on {
                sim.pick_case(i, frame.choices, widgets::now(ui));
                ui.ctx().request_repaint();
            }
        }
        if more {
            let r = at(cases.len() as f32);
            let resp = ui.interact(r, id.with("add"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let lit = widgets::hover_css(ui, &resp);
            widgets::hline(ui.painter(), r.left() + 9., r.right() - 9., r.top(), t.line);
            ui.painter().rect_filled(r, 12., alpha(t.bg3, 0.45 * lit));
            let ink = lerp_color(t.text2, t.text, lit);
            icons::paint(ui.painter(), icons::PLUS, r.left_center() + vec2(17., 0.), 14., ink);
            ui.painter().text(r.left_center() + vec2(34., 0.), Align2::LEFT_CENTER, "Add another load", sans(13., 500), ink);
            if resp.clicked() {
                forms::start_load(sim, frame.build);
                sim.cases_open = false;
            }
        }
    });
}

/// A load case in a line: its mark, its name and how much.
fn line(ui: &Ui, t: &Theme, r: Rect, c: &Case, room: f32) {
    let ink = if c.status == Status::NotTested { t.muted } else { tone(t, c.status).0 };
    icons::paint(ui.painter(), mark(c.status), r.left_center() + vec2(8., 0.), 15., ink);
    let g = widgets::galley_elide(ui, &c.amount, sans(13., 500), t.text2, r.width() * 0.45);
    let at = widgets::put(ui.painter(), r.right_center() - vec2(room, 0.), Align2::RIGHT_CENTER, g);
    let name = widgets::galley_elide(ui, &c.name, sans(13., 560), t.text, at.left() - r.left() - 35.);
    widgets::put(ui.painter(), r.left_center() + vec2(25., 0.), Align2::LEFT_CENTER, name);
}

// ---------------------------------------------------------------- what it assumes

/// Part of a value: plain words, or something the design's source says, to change by clicking.
struct Piece<'a> {
    text: String,
    edit: Option<(Slot, &'a str, bool)>,
}

/// A value at the end of a line, made of pieces. One that is clicked becomes a field; what is
/// typed there comes back with its place in `pieces`.
fn pieces(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, line: Rect, from: f32, all: &[Piece<'_>]) -> Option<(usize, String)> {
    for (i, p) in all.iter().enumerate() {
        if let Some((slot, raw, face)) = p.edit
            && sim.edit.as_ref().is_some_and(|e| e.0 == slot)
        {
            let w = (line.right() - from - 12.).min(210.);
            let r = Rect::from_center_size(pos2(line.right() - w / 2., line.center().y), vec2(w, 30.));
            return forms::input(ui, t, sim, r, &p.text, raw, slot, face.then_some(frame.build)).map(|v| (i, v));
        }
    }
    let ink = |p: &Piece<'_>| if p.edit.is_some() || all.len() == 1 { t.text } else { t.text2 };
    // The last piece gives way when there is no room.
    let mut room = line.right() - from - 14.;
    let shown: Vec<_> = all
        .iter()
        .map(|p| {
            let g = widgets::galley_elide(ui, &p.text, sans(13., 560), ink(p), room.max(24.));
            room -= g.size().x;
            g
        })
        .collect();
    let mut x = line.right() - shown.iter().map(|g| g.size().x).sum::<f32>();
    for (i, (p, g)) in all.iter().zip(shown).enumerate() {
        let r = Rect::from_min_size(pos2(x, line.center().y - g.size().y / 2.), g.size());
        x = r.right();
        if let Some((slot, raw, face)) = p.edit {
            let resp = ui.interact(r.expand2(vec2(3., 5.)), ui.scope_id().with(("piece", slot, i)), Sense::click()).on_hover_cursor(CursorIcon::Text);
            let lit = widgets::hover_css(ui, &resp);
            ui.painter().rect_filled(r.expand2(vec2(5., 4.)), 7., alpha(t.bg2, lit));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &p.text));
            if resp.on_hover_text(if face { "Click to change it, or to pick a face on the model" } else { "Click to change it" }).clicked() {
                forms::open(ui, sim, slot, raw, face);
            }
        }
        widgets::put(ui.painter(), r.min, Align2::LEFT_TOP, g);
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn assumptions(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, index: usize, part: &'static str, found: Option<&ploceus_eval::sim::Strength>, actions: &mut Actions) {
    let b = frame.build;
    let case = &b.analysis.as_ref().unwrap().loads[index];
    const EYE: f32 = 26.;
    let loads: Vec<_> = case.loads.iter().filter(|l| l.part == part).collect();
    for (n, l) in loads.iter().enumerate() {
        let label = if loads.len() > 1 { format!("Load {}", n + 1) } else { "Load".into() };
        let (r, from) = fact_line(ui, t, Some(icons::ARROW_DOWN), &label);
        let start = l.span.start as usize;
        // (None: written in another file, or from a value the tab cannot find in the text.)
        let ranges = source::load_ranges(&l.text).filter(|_| source::still_there(frame.text, start, &l.text));
        let push = if l.kind == ploceus_eval::loads::LoadKind::Force { format!(" {} on ", way(l.direction)) } else { " on ".into() };
        let edit = |r: Option<&std::ops::Range<usize>>, slot, face| r.map(|r| (slot, &l.text[r.clone()], face));
        let all = [
            Piece { text: answers::amount(l), edit: edit(ranges.as_ref().map(|r| &r.0), Slot::Amount(l.span.start), false) },
            Piece { text: push, edit: None },
            Piece { text: answers::lower(&answers::place(&l.what, part)), edit: edit(ranges.as_ref().map(|r| &r.1), Slot::Place(l.span.start), true) },
        ];
        if let Some((i, new)) = pieces(ui, t, sim, frame, r.with_max_x(r.right() - EYE), from, &all)
            && let Some((v, on)) = &ranges
        {
            let at = if i == 0 { v } else { on };
            actions.replace(frame.text, start + at.start..start + at.end, new, &mut sim.slip);
        }
        if n == 0 && eye(ui, t, r, !sim.hide_load, "the load") {
            sim.hide_load = !sim.hide_load;
        }
    }
    if let Some(g) = &case.gravity {
        let g = g.accel.length() / ploceus_lang::units::G_MM;
        fact_with(ui, t, Some(icons::WEIGHT), "Its own weight", if (g - 1.).abs() < 1e-3 { "Counted" } else { "Counted, scaled" }, EYE);
    }
    let held: Vec<_> = case.supports.iter().filter(|s| s.part == part).collect();
    for (n, s) in held.iter().enumerate() {
        let label = match (held.len(), s.pushes) {
            (1, false) => "Held by".into(),
            (1, true) => "Rests on".into(),
            _ => format!("Support {}", n + 1),
        };
        let (r, from) = fact_line(ui, t, Some(icons::LOCK), &label);
        let line = frame.text.get(s.span.start as usize..s.span.end as usize).unwrap_or_default();
        let at = line.find(&s.what).map(|k| s.span.start as usize + k);
        let piece = Piece { text: answers::place(&s.what, part), edit: at.map(|_| (Slot::Held(s.span.start, n), s.what.as_str(), true)) };
        if let Some((_, new)) = pieces(ui, t, sim, frame, r.with_max_x(r.right() - EYE), from, &[piece])
            && let Some(at) = at
        {
            actions.replace(frame.text, at..at + s.what.len(), new, &mut sim.slip);
        }
        if n == 0 && eye(ui, t, r, !sim.hide_held, "what holds it") {
            sim.hide_held = !sim.hide_held;
        }
    }
    if let Some(p) = b.part(part) {
        let print = b.prints.iter().find(|p| p.part == part);
        let (said, ink) = match (p.of, print) {
            (Some(_), Some(p)) => (format!("{}, {}", p.material, answers::lies(p)), t.text),
            (Some(of), None) => (format!("{}, {}", of.row.name, answers::lower(crate::model_view::menu::made_title(of.made))), t.text),
            _ => ("Not set".into(), t.warn),
        };
        let (r, from) = fact_line(ui, t, Some(icons::BOX), "Material");
        let g = widgets::galley_elide(ui, &said, sans(13., 560), ink, r.right() - from - 14.);
        let at = Align2::RIGHT_CENTER.anchor_size(r.right_center(), g.size());
        // (How it prints is set with the printer.)
        if print.is_some() {
            let resp = ui.interact(at.expand2(vec2(4., 5.)), ui.scope_id().with("printed-in"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let lit = widgets::hover_css(ui, &resp);
            ui.painter().rect_filled(at.expand2(vec2(5., 4.)), 7., alpha(t.bg2, lit));
            if resp.on_hover_text("Change how it prints").clicked() {
                actions.printer = Some(part.into());
            }
        }
        widgets::put(ui.painter(), r.right_center(), Align2::RIGHT_CENTER, g);
    }
    let stiff = b.analysis.as_ref().and_then(|m| ploceus_eval::sim::fea::stiffness(m, part));
    if let Some(a) = found.and_then(|s| s.answer.as_ref()) {
        fact(ui, t, Some(icons::STRENGTH), "Strength limit", &format!("{} MPa", answers::figures(a.yields)));
    }
    if let Some(slip) = &sim.slip {
        ui.add_space(6.);
        amber(ui, t, slip);
    }
    if sim.pick.is_some() {
        ui.add_space(6.);
        note(ui, t, "Click a face on the model, or type its name and press Enter.");
    }
    ui.add_space(8.);
    let (counts, not) = counted(b, part, found, stiff.is_some_and(|s| s.layered));
    if !counts.is_empty() {
        panel::tags(ui, t, "Counted", &counts);
        ui.add_space(10.);
    }
    panel::tags(ui, t, "Not counted", &not);
}

/// What the numbers count and what they do not, less what a check of the design covers.
fn counted(b: &Build, part: &str, found: Option<&ploceus_eval::sim::Strength>, layered: bool) -> (Vec<String>, Vec<String>) {
    let has = |name: &str| b.checks.iter().any(|c| c.text.starts_with(&format!("{name}({part}")));
    let (mut counts, mut not) = (Vec::new(), Vec::new());
    if found.and_then(|s| s.solid.as_deref()).is_some_and(|s| s.contains("lattice")) {
        not.push("Lattice inside".into());
    }
    if let Some(i) = found.filter(|s| s.solid.is_none()).and_then(|s| s.inside) {
        if i.infill > 0.999 {
            counts.push(if i.assumed { "Solid, assumed" } else { "Solid" }.into());
        } else {
            counts.push(format!("{} walls", trim(i.walls)));
            counts.push(format!("{} top and bottom layers", trim(i.skins)));
            counts.push(format!("{}% infill", trim((i.infill * 1000.).round() / 10.)));
            not.push("Infill crushing".into());
            not.push("Thin skin denting".into());
        }
    }
    if layered {
        counts.push("Weaker between layers".into());
    }
    for (check, what) in [("creep", "Slow sagging"), ("fatigue", "Repeated loads"), ("survives_drop", "Impacts")] {
        if !has(check) {
            not.push(what.into());
        }
    }
    not.push("What it is fixed to".into());
    (counts, not)
}

fn way(d: ploceus_geom::Vec3) -> &'static str {
    let (x, y, z) = (d.x.abs(), d.y.abs(), d.z.abs());
    if x.max(y).max(z) < 0.99 {
        "at an angle"
    } else if z > x.max(y) {
        if d.z < 0. { "down" } else { "up" }
    } else if x > y {
        if d.x < 0. { "to the left" } else { "to the right" }
    } else if d.y < 0. {
        "to the front"
    } else {
        "to the back"
    }
}

// ---------------------------------------------------------------- how it was solved

/// The highest stress of the 3D solve and the one the safety factor uses, where they differ: that
/// leaves out sharp inside edges, where a solve climbs as its mesh gets finer, and may be from a
/// formula for the shape.
fn differ(sim: &Sim, s: Option<&ploceus_eval::sim::Strength>) -> Option<(String, String)> {
    let f = sim.study.result.as_ref()?;
    let a = s?.answer.as_ref()?;
    let peak = f.range[0].1 as f64;
    let sharp = f.notes.iter().any(|n| n.contains("sharp edge"));
    let say = |x: f64| format!("{} MPa", answers::figures(x));
    (sharp || (peak - a.stress).abs() > 0.05 * a.stress).then(|| (if sharp { format!("{}, sharp edge", say(peak)) } else { say(peak) }, say(a.stress)))
}

fn solver(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, choice: Option<(usize, &'static str)>, log: &[crate::real::BuildLog], actions: &mut Actions) {
    let b = frame.build;
    if section(ui, t, icons::BOOK_OPEN, "Simulation details", None, sim.solver_open) {
        sim.solver_open = !sim.solver_open;
    }
    reveal(ui, "solver", sim.solver_open, |ui| {
        fact(ui, t, None, "Method", "Linear static FEA");
        fact(ui, t, None, "Stress", "von Mises");
        let part = choice.map(|c| c.1.to_string()).or_else(|| sim.study.current.as_ref().map(|r| r.part.clone())).unwrap_or_default();
        if let Some(s) = b.analysis.as_ref().and_then(|m| ploceus_eval::sim::fea::stiffness(m, &part)) {
            let both = (s.along - s.across).abs() > 0.02 * s.along;
            let value = if both { format!("{} GPa, {} across layers", answers::figures(s.along), answers::figures(s.across)) } else { format!("{} GPa", answers::figures(s.along)) };
            fact(ui, t, None, "Elastic modulus", &value);
        }
        let how = sim.study.result.as_ref().map(|f| (f.solver(), f.fine));
        let (mesh, _) = fact_line(ui, t, None, "Mesh");
        let count = how.map_or("Not run".into(), |(s, _)| format!("{} tetrahedra", answers::figures(s.tets as f64)));
        let g = widgets::galley(ui, count, sans(13., 560), t.text);
        widgets::put(ui.painter(), mesh.right_center() - vec2(26., 0.), Align2::RIGHT_CENTER, g);
        if eye(ui, t, mesh, !sim.hide_mesh, "the mesh") {
            sim.hide_mesh = !sim.hide_mesh;
        }
        let (r, _) = fact_line(ui, t, None, "Solver");
        let (said, status) = match how {
            _ if sim.study.busy() => ("Solving…".to_string(), None),
            Some((s, _)) => {
                let took = if s.seconds > 0. { format!(" · {} s", trim((s.seconds * 10.).round() / 10.)) } else { String::new() };
                if s.converged { (format!("Converged{took}"), Some(Status::Pass)) } else { (format!("Estimate{took}"), Some(Status::Warning)) }
            }
            None => ("Not run".into(), None),
        };
        let g = widgets::galley(ui, said, sans(13., 560), t.text);
        let x = widgets::put(ui.painter(), r.right_center(), Align2::RIGHT_CENTER, g).left() - 13.;
        match status {
            Some(s) => icons::paint(ui.painter(), mark(s), pos2(x, r.center().y), 14., tone(t, s).0),
            None if sim.study.busy() => widgets::spinner(ui, pos2(x, r.center().y), 13., t.text2),
            None => {}
        }
        let found = choice.and_then(|(i, part)| b.strength.iter().find(|s| s.part == part && s.case == b.analysis.as_ref().unwrap().loads[i].name));
        if let Some(why) = differ(sim, found).filter(|_| choice.is_some()) {
            ui.add_space(6.);
            panel::cards(ui, t, &[("3D peak".into(), why.0), ("Used for the safety factor".into(), why.1)]);
        }
        ui.add_space(10.);

        // Solve again, or look at another run.
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
        let mut left = row;
        if let Some((case, part)) = choice
            && let Some(model) = &b.analysis
        {
            let fine = !how.is_some_and(|(_, fine)| fine);
            let idle = !sim.study.busy() && !frame.building;
            let word = if fine { "Run finer solve" } else { "Run quick solve" };
            left = row.with_max_x(row.center().x - 4.);
            if widgets::Pill::new(word).icon(icons::PLAY).enabled(idle).show_in(ui, left).on_hover_text(if fine { "Up to 20 seconds" } else { "Up to 2 seconds" }).clicked() {
                sim.study.start(model.clone(), part.into(), model.loads[case].name.clone(), fine, &sim.archive, ui.ctx().clone());
            }
            left = row.with_min_x(row.center().x + 4.);
        }
        forms::picker(ui, left, t, sim, frame);
        ui.add_space(8.);

        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::click());
        let lit = widgets::hover_css(ui, &resp);
        tile(ui.painter(), t, r, 12., lit);
        icons::paint(ui.painter(), icons::CODE, r.left_center() + vec2(18., 0.), 14., t.text2);
        let name = widgets::galley_elide(ui, frame.file, sans(12.5, 500), t.text, r.width() - 70.);
        widgets::put(ui.painter(), r.left_center() + vec2(34., 0.), Align2::LEFT_CENTER, name);
        icons::paint(ui.painter(), icons::ARROW_UP_RIGHT, r.right_center() - vec2(17. - 1.5 * lit, 1.5 * lit), 14., lerp_color(t.text2, t.text, lit));
        if resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Open it in Code").clicked() {
            actions.code = true;
        }
        ui.add_space(6.);

        more(ui, t, sim, frame, choice.is_some(), log, actions);
        ui.add_space(8.);
    });
}

/// The rest of what a solve says, each behind a line of its own.
fn more(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, now: bool, log: &[crate::real::BuildLog], actions: &mut Actions) {
    let sub = |ui: &mut Ui, sim: &mut Sim, title: &'static str| {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
        let lit = widgets::hover_css(ui, &resp);
        let open = sim.subs.contains(title);
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, title, sans(12.5, 500), lerp_color(t.text2, t.text, lit));
        chevron(ui, t, r.right_center() - vec2(7., 0.), open, lit, title);
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !sim.subs.remove(title) {
            sim.subs.insert(title);
        }
        open
    };
    if sim.study.result.is_some() {
        let open = sub(ui, sim, "Forces and reactions (N)");
        let f = sim.study.result.as_ref().unwrap();
        reveal(ui, "forces", open, |ui| {
            for (name, v) in &f.forces {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
                let name = answers::lower(name).replace('_', " ");
                widgets::put(ui.painter(), r.left_center(), Align2::LEFT_CENTER, widgets::galley_elide(ui, &runs::pretty(&name), sans(12., 400), t.text2, r.width() - 178.));
                for (i, (axis, v)) in ["X", "Y", "Z"].iter().zip(v).enumerate() {
                    let v = if v.abs() < 0.005 { "0".into() } else { answers::figures(*v) };
                    ui.painter().text(pos2(r.right() - 58. * (2 - i) as f32, r.center().y), Align2::RIGHT_CENTER, format!("{axis} {v}"), mono(11., 500), t.text);
                }
            }
            ui.add_space(6.);
        });
        let open = sub(ui, sim, "Notes from the solve");
        let f = sim.study.result.as_ref().unwrap();
        reveal(ui, "solve-notes", open, |ui| {
            ui.spacing_mut().item_spacing.y = 5.;
            note(ui, t, &f.stats);
            for n in f.notes.iter().filter(|n| !n.starts_with("Assumes ")) {
                note(ui, t, n);
            }
            ui.add_space(4.);
        });
    }
    let other = sim.study.current.clone().and_then(|c| sim.archive.entries.iter().find(|r| r.id != c.id && r.part == c.part && r.case == c.case).cloned().map(|o| (c, o)));
    if let Some((current, other)) = other {
        let open = sub(ui, sim, "Compared with the last run");
        reveal(ui, "compared", open, |ui| {
            ui.spacing_mut().item_spacing.y = 5.;
            note(ui, t, &format!("{} → {}", other.title(), current.title()));
            if other.revision == current.revision && other.engine != current.engine {
                note(ui, t, "The earlier run took the part as solid plastic, whatever its infill.");
            } else if other.revision != current.revision {
                note(ui, t, "These runs use different versions of the design.");
            }
            for (j, (name, unit)) in field::METRICS.iter().enumerate() {
                note(ui, t, &format!("{name}   {} → {} {unit}", number(other.peaks[j]), number(current.peaks[j])));
            }
            if link(ui, t, "Show that run") {
                actions.run = Some(other.clone());
            }
            ui.add_space(4.);
        });
    }
    if now {
        let open = sub(ui, sim, "Build details");
        reveal(ui, "build", open, |ui| build_notes(ui, t, frame, log));
    }
}
