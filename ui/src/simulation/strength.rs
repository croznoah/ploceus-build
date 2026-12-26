//! What a part's page has only for its strength: its loads to pick from and where each stresses it
//! most, and under those what that assumes and how it was solved.
use super::answers::{self, Status};
use super::panel::*;
use super::tested::{self, Bar, Block, How, Pick, Row, Tested};
use super::*;
use crate::cells::{self, Cell};
use crate::model_view::menu;
use crate::theme::alpha;

/// The loads on a part, one of them picked, and where that one stresses it. `first`: nothing is above.
#[allow(clippy::too_many_arguments)]
pub(super) fn loads(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, p: &Tested, block: &Block, first: bool, actions: &mut Actions) {
    // (The cards say what they are: only what is above them, if anything, needs room.)
    ui.add_space(if first { 0. } else { 12. });
    if let Some(Pick::Load(i)) = parts::load_cards(ui, t, &block.rows, Some(Pick::Load(sim.choice)))
        && sim.choice != i
    {
        sim.pick_case(i, frame.choices, widgets::now(ui));
        ui.ctx().request_repaint();
    }
    let Some(case) = frame.cases.get(sim.choice).filter(|c| c.part == p.part) else { return };
    if case.safety.is_none() && case.need.is_none() && frame.valid && !frame.building && link(ui, t, "Add a check for the safety factor") {
        actions.write = Some(format!("check safety_factor({}) >= 2", p.part));
    }
    if let Some(e) = &sim.study.error {
        ui.add_space(6.);
        amber(ui, t, e);
    }
    let waits = sim.study.result.is_none() && sim.study.error.is_none();
    if !(waits && sim.past.is_some()) {
        sim.listed = Listed { stress: stressed(sim, frame, case), bend: deflection(sim, frame, case) };
    }
    let Listed { stress, bend } = sim.listed.clone();
    let moves = sim.metric == field::Metric::Displacement;
    if let Some((rows, most)) = stress {
        headed(ui, t, "Most stressed", most);
        let lit = (sim.on_spot() && !moves).then_some(sim.spot);
        if let Some((i, go)) = parts::spot_list(ui, t, &rows, "stressed", lit) {
            parts::show_spot(sim, i, go);
        }
    } else if waits {
        headed(ui, t, "Most stressed", None);
        let r = parts::boxed(ui, t, parts::PLACE);
        ui.add_space(8.);
        widgets::spinner(ui, r.left_center() + vec2(19., 0.), 13., t.muted);
        ui.painter().text(r.left_center() + vec2(33., 0.), Align2::LEFT_CENTER, "Working out where…", sans(13., 500), t.text2);
    }
    if let Some((row, most)) = bend {
        headed(ui, t, "Deflection", most);
        let lit = (sim.on_spot() && moves).then_some(0);
        if let Some((_, go)) = parts::spot_list(ui, t, &[row], "bends", lit) {
            sim.fault = None;
            (sim.metric, sim.selected, sim.sample, sim.look) = (field::Metric::Displacement, None, None, Some(go));
        }
    }
}

/// What is listed under the loads: where the one picked stresses the part most and how far it bends
/// it, each with the most it may.
#[derive(Clone, Default)]
pub(super) struct Listed {
    stress: Option<(Vec<Row>, Option<String>)>,
    bend: Option<(Row, Option<String>)>,
}

/// A heading, and across from it the most what is under it may be.
pub(super) fn headed(ui: &mut Ui, t: &Theme, title: &str, most: Option<String>) {
    let r = caption(ui, t, title, None);
    let (most, k) = widgets::swapped(ui.ctx(), ui.scope_id().with(("most", title)), &most.unwrap_or_default());
    ui.painter().text(r.right_center(), Align2::RIGHT_CENTER, most, sans(12.5, 500), alpha(t.text2, k));
}

/// How far a load bends the part, against the most it may where the design says.
fn deflection(sim: &Sim, frame: &Frame<'_>, case: &answers::Case) -> Option<(Row, Option<String>)> {
    let found = tested::bends(frame.build, frame.reads, case);
    let solved = sim.study.result.as_ref().map(|f| f.range[1].1 as f64);
    let waits = solved.is_none() && sim.study.error.is_none();
    // (The quick answer is rougher than what the view shows: only for want of that.)
    let mm = found.has.or(solved).or(case.moved)?;
    let name = if waits {
        "Working out where…"
    } else if solved.is_none() || sim.farthest.is_empty() {
        "Farthest point"
    } else {
        &sim.farthest
    };
    let value = if waits && found.has.is_none() { String::new() } else { format!("{} mm", answers::figures(mm)) };
    let how = if value.is_empty() { How::Plain } else { found.how(mm) };
    let bar = found.most.filter(|m| *m > 0. && !value.is_empty()).map(|m| Bar::against(mm, m, true, false));
    let row = Row { bar, pick: if solved.is_some() { Pick::Spot(0) } else { Pick::None }, ..Row::plain(name, value, how) };
    Some((row, found.most.map(|m| format!("At most {} mm", answers::figures(m)))))
}

/// Where a load stresses the part most, against the most it may take there.
fn stressed(sim: &Sim, frame: &Frame<'_>, case: &answers::Case) -> Option<(Vec<Row>, Option<String>)> {
    let found: Vec<f64> = sim.study.result.as_ref()?.places_of(field::Metric::Stress).iter().map(|p| p.value as f64).collect();
    // (What the safety factor is of: a printed part may give way between its layers first.)
    let limit = answers::strength_of(frame.build, &case.part, &case.case).map(|a| a.stress * a.safety / case.need.unwrap_or(1.)).filter(|l| *l > 0. && l.is_finite());
    // (One scale for all of its loads: the limit keeps its place, and they compare.)
    let most = frame.build.strength.iter().filter(|s| s.part == case.part).filter_map(|s| s.answer.as_ref()).map(|a| a.stress).filter(|s| s.is_finite());
    let scale = found.iter().copied().chain(most).fold(limit.unwrap_or(0.), f64::max) * 1.18;
    let part = frame.build.part(&case.part);
    let row = |(i, (s, &v)): (usize, (&answers::Spot, &f64))| {
        let how = limit.map_or(How::Plain, |l| tested::against(v, l, v <= l));
        Row { bar: Some(Bar { has: v, need: limit, less: true, scale }), pick: Pick::Spot(i), more: part.and_then(|p| answers::pushed(frame.build, &case.case, p, s.at)).unwrap_or_default(), ..Row::plain(&s.name, s.value.clone(), how) }
    };
    Some((sim.spots.iter().zip(&found).enumerate().map(row).collect(), limit.map(|l| format!("At most {} MPa", answers::figures(l)))))
}

/// What it assumes and how it was solved.
pub(super) fn rest(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, p: &Tested) {
    let b = frame.build;
    if !p.blocks.iter().any(|b| b.title == tested::LOADS) {
        return;
    }
    let Some(&(index, part)) = frame.choices.get(sim.choice).filter(|c| c.1 == p.part) else { return };
    let case = &frame.cases[sim.choice];
    ui.add_space(9.);
    let found = b.strength.iter().find(|s| s.part == part && s.case == case.case);
    if section(ui, t, "Assumptions", sim.assume_open) {
        sim.assume_open = !sim.assume_open;
    }
    reveal(ui, "assumptions", sim.assume_open, |ui| {
        assumptions(ui, t, sim, b, index, part, found, Also::default());
        ui.add_space(14.);
    });
    solver(ui, t, sim, b, part, &[("Method", "Linear static FEA"), ("Stress", "von Mises")]);
}

// ---------------------------------------------------------------- what it assumes

/// A line of what is on a part: `head` and `tail` in pieces (the dark ones matter), the tail under
/// the head where they do not fit side by side. The eye at its end hides it in the view.
pub(super) fn acts(ui: &mut Ui, t: &Theme, sim: &mut Sim, (icon, label): (&'static str, &str), head: &[(&str, bool)], tail: &[(&str, bool)], key: String) {
    const EYE: f32 = 26.;
    let name = widgets::galley(ui, label, sans(13., 500), t.text2);
    let room = ui.available_width() - 24. - name.size().x - 14. - EYE;
    let lay = |between: &str| {
        let mut job = egui::text::LayoutJob { halign: egui::Align::RIGHT, ..Default::default() };
        let between = [(between, false)];
        for (text, strong) in head.iter().chain(between.iter().filter(|_| !head.is_empty())).chain(tail) {
            let color = if *strong { t.text } else { t.text2 };
            job.append(text, 0., egui::TextFormat { font_id: sans(13., 560), color, line_height: Some(18.), ..Default::default() });
        }
        job.wrap.max_width = room;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let mut g = lay(" ");
    if g.rows.len() > 1 {
        g = lay("\n");
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 12.), Sense::hover());
    let first = r.with_max_y(r.top() + 30.);
    icons::paint(ui.painter(), icon, pos2(r.left() + 7.5, first.center().y), 14., t.muted);
    widgets::put(ui.painter(), first.left_center() + vec2(24., 0.), Align2::LEFT_CENTER, name);
    ui.painter().galley(pos2(r.right() - EYE, r.top() + 6.), g, t.text);
    if eye(ui, t, first, !sim.hidden.contains(&key), &answers::lower(label)) && !sim.hidden.remove(&key) {
        sim.hidden.insert(key);
    }
}

/// Which way a load goes, as an arrow: left, right, up and down as they are said, and front and
/// back as the model is first seen.
pub(super) fn arrow(l: &ploceus_eval::loads::Load) -> &'static str {
    if l.kind == ploceus_eval::loads::LoadKind::Torque {
        return icons::ROTATE_CW;
    }
    let d = l.resultant();
    // (A pressure all round, as in a tank, pushes every way.)
    if d.length() < 1e-3 * l.magnitude.abs() {
        return icons::ARROWS_OUT;
    }
    let (right, up) = (d.x + 0.7 * d.y, d.z + 0.7 * d.y);
    let round = [icons::ARROW_RIGHT, icons::ARROW_UP_RIGHT, icons::ARROW_UP, icons::ARROW_UP_LEFT, icons::ARROW_LEFT, icons::ARROW_DOWN_LEFT, icons::ARROW_DOWN, icons::ARROW_DOWN_RIGHT];
    round[(up.atan2(right) / std::f64::consts::FRAC_PI_4).round().rem_euclid(8.) as usize]
}

/// What a page of another check assumes besides.
#[derive(Default)]
pub(super) struct Also {
    /// Under its loads.
    pub facts: Vec<(&'static str, &'static str, String)>,
    /// In place of its strength.
    pub cell: Option<Cell>,
    pub counts: Vec<String>,
    pub not: Vec<String>,
    /// What is not counted elsewhere, but is here.
    pub said: Vec<&'static str>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn assumptions(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, index: usize, part: &'static str, found: Option<&ploceus_eval::sim::Strength>, also: Also) {
    let case = &b.analysis.as_ref().unwrap().loads[index];
    if let Some(i) = sim.wants_hidden.take() {
        let all = case.loads.iter().filter(|l| l.part == part && !l.of_height).map(|l| &l.text).chain(case.supports.iter().filter(|s| s.part == part).map(|s| &s.what));
        sim.hidden.extend(all.skip(i).take(1).map(|what| viewport::key(part, what)));
    }
    let loads: Vec<_> = case.loads.iter().filter(|l| l.part == part && !l.of_height).collect();
    for (n, l) in loads.iter().enumerate() {
        let label = if loads.len() > 1 { format!("Load {}", n + 1) } else { "Load".into() };
        let amount = answers::amount(l);
        let push = if l.kind == ploceus_eval::loads::LoadKind::Force { format!(" {}", way(l.direction)) } else { String::new() };
        let place = answers::lower(&answers::place(&l.what, part));
        acts(ui, t, sim, (arrow(l), &label), &[(&amount, true), (&push, false)], &[("on ", false), (&place, true)], viewport::key(part, &l.text));
    }
    // (Two of one name are told apart: a value runs over to the next one its line has.)
    for (n, (icon, what, said)) in also.facts.iter().enumerate() {
        ui.push_id((what, n), |ui| fact_with(ui, t, Some(icon), what, said, 26.));
    }
    if let Some(g) = &case.gravity {
        let g = g.accel.length() / ploceus_lang::units::G_MM;
        fact_with(ui, t, Some(icons::WEIGHT), "Its own weight", if (g - 1.).abs() < 1e-3 { "Counted" } else { "Counted, scaled" }, 26.);
    }
    let held: Vec<_> = case.supports.iter().filter(|s| s.part == part).collect();
    for (n, s) in held.iter().enumerate() {
        let label = match (held.len(), s.pushes) {
            (1, false) => "Held by".into(),
            (1, true) => "Rests on".into(),
            _ => format!("Support {}", n + 1),
        };
        acts(ui, t, sim, (icons::LOCK, &label), &[], &[(&answers::place(&s.what, part), true)], viewport::key(part, &s.what));
    }
    let mut of = b.part(part).map(|p| menu::made_of(b, p, t)).unwrap_or_default();
    let stiff = b.analysis.as_ref().and_then(|m| ploceus_eval::sim::fea::stiffness(m, part));
    if let Some(cell) = also.cell {
        of.push(cell);
    } else if let Some(a) = found.and_then(|s| s.answer.as_ref()) {
        of.push(Cell::new(answers::figures(a.yields)).unit("MPa").icon(icons::STRENGTH).sub("Strength limit"));
    }
    if !of.is_empty() {
        ui.add_space(6.);
        panel::rule(ui, t);
        cells::add(ui, &of, t);
        panel::rule(ui, t);
    }
    ui.add_space(8.);
    let (mut counts, mut not) = counted(b, part, found, stiff.is_some_and(|s| s.layered));
    counts.extend(also.counts);
    not.retain(|n| !also.said.contains(&n.as_str()));
    not.splice(0..0, also.not);
    if !counts.is_empty() {
        panel::tags(ui, t, "Counted", &counts);
        ui.add_space(10.);
    }
    panel::tags(ui, t, "Not counted", &not);
}

/// What a part is made of, between two lines. (The same on every page.)
pub(super) fn made(ui: &mut Ui, t: &Theme, b: &Build, part: &str) {
    let Some(of) = b.part(part).map(|p| menu::made_of(b, p, t)).filter(|of| !of.is_empty()) else { return };
    ui.add_space(6.);
    panel::rule(ui, t);
    cells::add(ui, &of, t);
    panel::rule(ui, t);
}

/// What the numbers count and what they do not, less what a check of the design covers.
fn counted(b: &Build, part: &str, found: Option<&ploceus_eval::sim::Strength>, layered: bool) -> (Vec<String>, Vec<String>) {
    let has = |name: &str| b.checks.iter().any(|c| c.text.starts_with(&format!("{name}({part}")));
    let (mut counts, mut not) = (Vec::new(), Vec::new());
    if found.and_then(|s| s.solid.as_deref()).is_some_and(|s| s.contains("lattice")) {
        not.push("Lattice inside".into());
    }
    if let Some(i) = found.filter(|s| s.solid.is_none()).and_then(|s| s.inside) {
        if i.infill <= 0.999 {
            counts.push(format!("{} walls", trim(i.walls)));
            counts.push(format!("{} top and bottom layers", trim(i.skins)));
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

pub(super) fn way(d: ploceus_geom::Vec3) -> &'static str {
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

/// `how`: what is said of it first.
pub(super) fn solver(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, part: &str, how: &[(&str, &str)]) {
    if section(ui, t, "Simulation details", sim.solver_open) {
        sim.solver_open = !sim.solver_open;
    }
    reveal(ui, "solver", sim.solver_open, |ui| {
        for (what, said) in how {
            fact(ui, t, None, what, said);
        }
        let warms = matches!(sim.source, Some(Source::Heat(..)));
        // (How stiff it is has no part in how warm it gets.)
        if let Some(s) = b.analysis.as_ref().filter(|_| !warms).and_then(|m| ploceus_eval::sim::fea::stiffness(m, part)) {
            let both = (s.along - s.across).abs() > 0.02 * s.along;
            let value = if both { format!("{} GPa, {} across layers", answers::figures(s.along), answers::figures(s.across)) } else { format!("{} GPa", answers::figures(s.along)) };
            fact(ui, t, None, "Elastic modulus", &value);
        }
        let how = sim.study.result.as_ref().map(|f| (f.solver(), f.fine));
        let (mesh, _) = fact_line(ui, t, None, "Mesh");
        let count = how.map_or("Not run".into(), |(s, _)| format!("{} {}", answers::figures(s.tets as f64), if warms { "cells" } else { "tetrahedra" }));
        let g = widgets::galley(ui, count, sans(13., 560), t.text);
        widgets::put(ui.painter(), mesh.right_center() - vec2(26., 0.), Align2::RIGHT_CENTER, g);
        if eye(ui, t, mesh, if warms { sim.wire } else { sim.meshed() }, "the mesh") {
            if warms { sim.wire = !sim.wire } else { sim.mesh = Some(!sim.meshed()) }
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
        notes(ui, t, sim);
        ui.add_space(8.);
    });
}

/// What the solver itself had to say, behind a line of its own.
fn notes(ui: &mut Ui, t: &Theme, sim: &mut Sim) {
    let Some(f) = &sim.study.result else { return };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
    let lit = widgets::hover_css(ui, &resp);
    widgets::put(ui.painter(), r.left_center(), Align2::LEFT_CENTER, widgets::galley(ui, "Notes from the solve", sans(13., 450), lerp_color(t.text2, t.text, lit)));
    chevron(ui, t, r.right_center() - vec2(7., 0.), sim.notes_open, lit, "notes");
    reveal(ui, "solve-notes", sim.notes_open, |ui| {
        ui.spacing_mut().item_spacing.y = 5.;
        note(ui, t, &f.stats);
        for n in f.notes.iter().filter(|n| !n.starts_with("Assumes ")) {
            note(ui, t, n);
        }
        ui.add_space(4.);
    });
    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        sim.notes_open = !sim.notes_open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block held at its foot, with `lines` on it.
    fn block(lines: &str) -> Build {
        let src = format!("part block material PLA {{\n  b = box(20, 20, h: 40)\n}}\nfixed block.b.bottom\n{lines}\n");
        let b = crate::real::build(&src, std::path::Path::new("design.weave"));
        assert_eq!(b.errors, 0, "{src}{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        b
    }

    #[test]
    fn a_load_has_the_arrow_of_the_way_it_goes() {
        let of = |line: &str| {
            let b = block(line);
            let l = &b.analysis.as_ref().unwrap().loads[0].loads[0];
            (arrow(l), answers::amount(l))
        };
        for (way, icon) in [("-z", icons::ARROW_DOWN), ("+z", icons::ARROW_UP), ("-x", icons::ARROW_LEFT), ("+x", icons::ARROW_RIGHT), ("+y", icons::ARROW_UP_RIGHT), ("-y", icons::ARROW_DOWN_LEFT)] {
            assert_eq!(of(&format!("load 5 N on block.b.top toward {way}")).0, icon, "{way}");
        }
        assert_eq!(of("pressure 0.1 MPa on block.b.top").0, icons::ARROW_DOWN);
        assert_eq!(of("torque 0.5 N*m on block.b.top around +z"), (icons::ROTATE_CW, "0.5 N·m".into()));
    }
}
