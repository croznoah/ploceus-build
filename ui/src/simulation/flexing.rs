//! What a part's page has only for bending a long way: what it is held against to pick from (how far
//! it is stretched, how hard it is to push, how far it goes), and for that one how far it could be
//! pushed, where it is stretched most, how that goes with the push, what to do, and what all that
//! assumes.
use super::answers::{self, Answer, figures, lower};
use super::panel::*;
use super::strength;
use super::study::{self, Asked, Told};
use super::tested::{self, Bar, How, Pick, Row, Tested};
use super::vibration::{self, List, Shown};
use super::*;
use crate::cells::Cell;
use field::{Field, Metric};
use ploceus_eval::Model;
use ploceus_eval::studies::{self, Bent};
use std::sync::Arc;

pub(super) const FAR: &str = "How far it can be pushed";
pub(super) const HARD: &str = "How hard it can be pushed";
pub(super) const STRETCHED: &str = "Most stretched";
pub(super) const CURVES: [&str; 7] = ["Stretch by distance", "Stretch by force", "Stretch by load", "Force by distance", "Deflection by force", "Deflection by load", "Deflection by distance"];

/// How a part does with some of its load on (1: all of it): how far it moves, mm, how much it is
/// stretched at the worst place, %, and what pushing it takes, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub on: f64,
    pub far: f64,
    pub stretch: f64,
    pub force: f64,
}

/// What pushes on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Push {
    /// It is pushed this far, mm.
    Way(f64),
    /// One force, N.
    Force(f64),
    /// Several, or something else.
    Loads,
}

/// How a part bends, and would were it pushed further.
#[derive(Clone, Debug)]
pub struct Flex {
    pub now: State,
    /// From nothing on.
    pub all: Vec<State>,
    pub push: Push,
    /// How much it takes again and again, and once, %.
    pub takes: (f64, f64),
    /// It folds with all it has on it.
    pub gave: bool,
    pub soft: bool,
    pub material: String,
    /// What of it bends: "arm".
    pub bends: String,
    pub skipped: Vec<String>,
}

fn stretch(s: &State) -> f64 {
    s.stretch
}
fn force(s: &State) -> f64 {
    s.force
}
fn far(s: &State) -> f64 {
    s.far
}

/// Between those worked out, as if even.
fn at(all: &[State], on: f64) -> Option<State> {
    let i = all.partition_point(|s| s.on < on).clamp(1, all.len().checked_sub(1)?.max(1));
    let (p, q) = (all.get(i - 1)?, all.get(i)?);
    let k = (on - p.on) / (q.on - p.on).max(1e-12);
    let mix = |f: fn(&State) -> f64| f(p) + (f(q) - f(p)) * k;
    Some(State { on, far: mix(far), stretch: mix(stretch), force: mix(force) })
}

/// The steps of a solve, `by` times the load the design has. How much it is stretched is read at the
/// worst place, as at its end that is without what a sharp corner adds.
fn steps(r: &Bent, by: f64) -> Vec<State> {
    let l = &r.result;
    let worst = r.stretched.1;
    let off = |p: &[f64; 3]| (p[0] - worst.x).powi(2) + (p[1] - worst.y).powi(2) + (p[2] - worst.z).powi(2);
    let Some(node) = (0..l.mesh.nodes.len()).min_by(|&a, &b| off(&l.mesh.nodes[a]).total_cmp(&off(&l.mesh.nodes[b]))) else { return vec![] };
    let end = l.steps.last().map_or(0., |s| s.stretched[node]);
    let true_of = if end > 0. { r.stretched.0 / end } else { 1. };
    l.steps.iter().map(|s| State { on: by * s.load, far: s.moved, stretch: 100. * true_of * s.stretched[node], force: s.force.iter().sum() }).collect()
}

/// The most and least the checks of the design ask of what check `i` is of, each of its kind.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct Limits {
    stretch: Option<f64>,
    force: Option<f64>,
    push_back: Option<f64>,
    far: Option<f64>,
    give: Option<f64>,
}

pub(super) fn limits(b: &Build, a: &Asked) -> Limits {
    let mut out = Limits::default();
    for i in (0..b.checks.len()).filter(|&i| study::of_check(b, i).as_ref() == Some(a)) {
        let c = &b.checks[i];
        let (Some((less, right)), Some(kind)) = (answers::limit(&c.text), answers::measure(&c.text)) else { continue };
        let Some((x, unit)) = answers::quantity(right).filter(|q| q.0 > 0.) else { continue };
        let x = if unit == "kN" { 1e3 * x } else if unit == "cm" { 10. * x } else { x };
        let (slot, most) = match (kind, less) {
            ("flex_strain", true) => (&mut out.stretch, true),
            ("flex_force", true) => (&mut out.force, true),
            ("flex_force", false) => (&mut out.push_back, false),
            ("flex", true) => (&mut out.far, true),
            ("flex", false) => (&mut out.give, false),
            _ => continue,
        };
        let x = if kind == "flex_strain" && unit != "%" { 100. * x } else { x };
        *slot = Some(slot.map_or(x, |was| if most { was.min(x) } else { was.max(x) }));
    }
    out
}

/// What the page tells, from the solve and one of the same part pushed further.
pub(super) fn told(b: &Build, m: &Model, a: &Asked, r: &Bent, f: &Field) -> Flex {
    let own = steps(r, 1.);
    let mut now = own.last().copied().unwrap_or(State { on: 1., far: 0., stretch: 0., force: 0. });
    now.far = r.result.max_displacement.value;
    let takes = (100. * r.takes.0, 100. * r.takes.1);
    let case = m.loads.iter().find(|c| c.name == a.case);
    let mine: Vec<_> = case.iter().flat_map(|c| &c.loads).filter(|l| l.part == a.part).collect();
    let push = match (r.pushed.as_slice(), mine.as_slice()) {
        ([], [l]) if l.kind == ploceus_eval::loads::LoadKind::Force && case.is_some_and(|c| c.gravity.is_none()) => Push::Force(l.magnitude.abs()),
        ([(_, by)], [_]) => Push::Way(*by),
        _ => Push::Loads,
    };
    let gave = r.result.reached < 0.999;
    let most = limits(b, a);
    let mut all = own;
    if !gave && now.stretch > 0. {
        // As far as there is anything to say: it cracks, or is past what it is held to. (No further
        // than bends it over by its own size.)
        let (lo, hi) = f.bounds();
        let over = |has: f64, most: Option<f64>| most.filter(|_| has > 0.).map_or(0., |m| m / has);
        let need = over(now.stretch, Some(takes.1.max(most.stretch.unwrap_or(0.)))).max(over(now.force, most.force)).max(over(now.far, most.far));
        let by = (1.1 * need).min(0.6 * (hi - lo).length() as f64 / now.far.max(1e-9)).min(12.);
        if by > 1.05 {
            let mut more = m.clone();
            for l in more.loads.iter_mut().filter(|c| c.name == a.case).flat_map(|c| &mut c.loads) {
                l.magnitude *= by;
                l.moved = l.moved.map(|x| x * by);
            }
            if let Some(g) = more.loads.iter_mut().find(|c| c.name == a.case).and_then(|c| c.gravity.as_mut()) {
                g.accel = g.accel * by;
            }
            if let Ok(r) = studies::bending(&more, a.part, &a.case) {
                let mut far = steps(&r, by);
                if far.last().is_some_and(|s| s.on > 1.) && let Some(here) = at(&far, 1.) {
                    // (It goes through what the first one found.)
                    let fit = |s: &mut State| {
                        let k = |has: f64, here: f64| if here > 0. { 1. + (has / here - 1.) * (1. - ((s.on - 1.) / (by - 1.)).clamp(0., 1.)) } else { 1. };
                        let (a, b, c) = (k(now.far, here.far), k(now.stretch, here.stretch), k(now.force, here.force));
                        (s.far, s.stretch, s.force) = (s.far * a, s.stretch * b, s.force * c);
                    };
                    far.iter_mut().for_each(fit);
                    far.retain(|s| (s.on - 1.).abs() > 0.02);
                    all.retain(|s| s.on <= 1.);
                    all.extend(far.into_iter().filter(|s| s.on > 1.));
                }
            }
        }
    }
    Flex { now, all, push, takes, gave, soft: r.soft, material: r.material.split(" (").next().unwrap_or(&r.material).to_string(), bends: bends(b, a.part, f), skipped: r.skipped.clone() }
}

/// The feature that is stretched the most in all.
fn bends(b: &Build, part: &str, f: &Field) -> String {
    let Some(p) = b.part(part) else { return String::new() };
    let Some(values) = f.layers.iter().find(|l| l.metric == Metric::Stretch).map(|l| &l.values) else { return String::new() };
    let every = (f.triangles.len() / 400).max(1);
    let mut of: Vec<(String, f32)> = vec![];
    for t in f.triangles.iter().step_by(every) {
        let [x, y, z] = t.map(|i| f.nodes[i as usize].pos);
        let much = (y - x).cross(z - x).length() * t.iter().map(|&i| values[i as usize]).sum::<f32>();
        let Some(name) = answers::feature_at(p, (x + y + z) / 3.) else { continue };
        match of.iter_mut().find(|o| o.0 == name) {
            Some(o) => o.1 += much,
            None => of.push((name, much)),
        }
    }
    of.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|o| lower(&o.0)).unwrap_or_default()
}

/// How much of the load is on where something gets to `most` (None: not as far as was looked).
fn reach(all: &[State], what: fn(&State) -> f64, most: f64) -> Option<f64> {
    let i = all.iter().position(|s| what(s) > most)?;
    let (p, q) = (all.get(i.checked_sub(1)?)?, &all[i]);
    Some(p.on + (q.on - p.on) * (most - what(p)) / (what(q) - what(p)).max(1e-12))
}

// ---------------------------------------------------------------- the page

/// What the page listed last: it stays up until another card's is there.
#[derive(Clone, Default)]
pub(super) struct Bending {
    part: &'static str,
    of: Option<Asked>,
    /// The card its colours were last put up for.
    on: Option<usize>,
    lists: Vec<Shown>,
    told: Option<Arc<Told>>,
}

/// The card the page is about: the one picked, or the one its colours are of.
fn picked(sim: &Sim, b: &Build, cards: &[Row]) -> Option<usize> {
    let all = || cards.iter().filter_map(|r| if let Pick::Check(i) = r.pick { Some(i) } else { None });
    let shown = |i: &usize| matches!(&sim.source, Some(Source::Study(a)) if study::of_check(b, *i).as_ref() == Some(a));
    sim.subject.filter(|i| all().any(|j| j == *i)).or_else(|| all().find(shown)).or_else(|| all().next())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn page(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, p: &Tested, a: &Answer, mut told: Option<&Arc<Told>>) {
    let b = frame.build;
    let cards: Vec<Row> = p.blocks.iter().filter(|x| x.title == tested::FLEXES).flat_map(|x| x.rows.clone()).map(|r| broken(b, r)).collect();
    let mut on = picked(sim, b, &cards);
    let asked = if told.is_some() { sim.wants_card.take() } else { None };
    if !cards.is_empty()
        && let Some(i) = parts::load_cards(ui, t, &cards, on.map(Pick::Check)).and_then(|p| if let Pick::Check(i) = p { Some(i) } else { None }).or(asked)
        && on != Some(i)
        && let Some(asks) = study::of_check(b, i)
    {
        sim.pick_check(i, asks, widgets::now(ui));
        on = Some(i);
        // (What is there stays until the other is.)
        told = None;
        ui.ctx().request_repaint();
    }
    let of = match &sim.source {
        Some(Source::Study(x)) if x.part == p.part => Some(x.clone()),
        _ => None,
    };
    if of.is_some() && refused(ui, t, sim) {
        return;
    }
    if let (Some(f), Some(of), Some(w)) = (told, of, told.and_then(|f| f.flex.as_ref())) {
        // (One held to how far it goes is seen by how far each place of it does.)
        if std::mem::take(&mut sim.relisted) || sim.bent.part != p.part || sim.bent.on != on {
            sim.metric = if kind(b, on) == Some("flex") && w.now.stretch <= w.takes.1 { Metric::Displacement } else { Metric::Stretch };
        }
        let farthest = if sim.farthest.is_empty() { "Farthest point".into() } else { sim.farthest.clone() };
        let (lists, chart) = lists(&Seen { b, on, how: p.how, card: on.and_then(|i| cards.iter().find(|r| r.pick == Pick::Check(i))), most: limits(b, &of), spots: &f.spots, farthest: &farthest }, w);
        let same = sim.bent.part == p.part;
        vibration::put(&mut sim.bent.lists, lists, chart, same);
        (sim.bent.part, sim.bent.of, sim.bent.on, sim.bent.told) = (p.part, Some(of), on, Some(f.clone()));
    }
    let bent = sim.bent.clone();
    if bent.part != p.part {
        let r = parts::boxed(ui, t, parts::PLACE);
        widgets::spinner(ui, r.left_center() + vec2(19., 0.), 13., t.muted);
        ui.painter().text(r.left_center() + vec2(33., 0.), Align2::LEFT_CENTER, "Working out how it bends…", sans(13., 500), t.text2);
        ui.add_space(8.);
        return;
    }
    vibration::shown(ui, t, sim, p.part, &bent.lists);
    // (Its warnings are listed with those.)
    for (n, x) in p.blocks.iter().filter(|x| !matches!(x.title.as_str(), tested::FLEXES | tested::TO_FIX)).enumerate() {
        parts::block(ui, t, sim, frame, a, x, n == 0 && cards.is_empty());
    }
    if let (Some(of), Some(w)) = (&bent.of, bent.told.as_ref().and_then(|f| f.flex.as_ref())) {
        rest(ui, t, sim, b, of, w);
    }
}

/// A card whose check holds only of a part that is no longer whole: it is not all right.
fn broken(b: &Build, r: Row) -> Row {
    let cracks = matches!(r.pick, Pick::Check(i) if b.checks[i].detail.contains("% once: it cracks"));
    if cracks && matches!(r.how, How::Passes | How::Close) { Row { how: How::ToFix, says: "Cracks".into(), ..r } } else { r }
}

fn kind(b: &Build, on: Option<usize>) -> Option<&str> {
    answers::measure(&b.checks[on?].text)
}

/// What the lists are made from, besides how it bends.
struct Seen<'a> {
    b: &'a Build,
    on: Option<usize>,
    /// How the part did in all, and the picked card.
    how: How,
    card: Option<&'a Row>,
    most: Limits,
    spots: &'a [answers::Spot],
    farthest: &'a str,
}

/// How much of a push that is, as it is given: "3.4 mm", "24 N", "1.8× its load".
fn pushed(w: &Flex, on: f64) -> String {
    let (x, unit) = amount(w, on);
    format!("{}{unit}", figures(x))
}
fn amount(w: &Flex, on: f64) -> (f64, &'static str) {
    match w.push {
        Push::Way(mm) => (on * mm, " mm"),
        Push::Force(n) => (on * n, " N"),
        Push::Loads => (on, "× its load"),
    }
}
/// The same, never said as more than it is.
fn pushed_down(w: &Flex, on: f64) -> String {
    let (x, unit) = amount(w, on);
    let k = 10f64.powi(2 - x.max(1e-9).log10().floor() as i32);
    format!("{}{unit}", figures((x * k * (1. + 1e-9)).floor() / k))
}

/// What goes under the cards for the one that is picked.
fn lists(s: &Seen<'_>, w: &Flex) -> (Vec<List>, Option<Plot>) {
    let kind = kind(s.b, s.on);
    let limit = s.on.and_then(|i| answers::limit(&s.b.checks[i].text)).map(|l| l.0);
    let failed = s.card.is_some_and(|r| r.how == How::Fails);
    let cracks = w.now.stretch > w.takes.1 && !w.gave;
    // (What it is asked for holds, but not of a part that is whole: nothing of it is green.)
    let bad = if failed { How::Fails } else { How::ToFix };
    let mut out = vec![];
    let title = if matches!(w.push, Push::Way(_)) { FAR } else { HARD };
    let ends = w.all.last().map_or(1., |s| s.on);
    // (Up to where that is, or as far as was looked. What is asked for and is not had is red.)
    let up_to = |name: String, what: fn(&State) -> f64, most: f64, asked: bool| {
        let r = reach(&w.all, what, most);
        let value = r.map_or_else(|| format!("Over {}", pushed(w, ends)), |on| pushed_down(w, on));
        Row::plain(&name, value, if asked && r.is_some_and(|on| on < 1.) { How::Fails } else { How::Plain })
    };
    let mut goes = vec![];
    if w.gave {
        goes.push(Row::plain("Folds over at", if w.push == Push::Loads { format!("{}% of its load", figures((100. * w.now.on).round())) } else { pushed_down(w, w.now.on) }, How::Fails));
    } else {
        match kind {
            Some("flex_force") => goes.extend(s.most.force.map(|n| up_to(format!("With {} N", figures(n)), force, n, true))),
            // (How far one goes that is pushed a set way is that.)
            Some("flex") => goes.extend(s.most.far.filter(|_| !matches!(w.push, Push::Way(_))).map(|mm| up_to(format!("Within {} mm", figures(mm)), far, mm, true))),
            _ => {
                let same = |x: f64| s.most.stretch.is_some_and(|m| (m / x - 1.).abs() < 0.03);
                let of = s.most.stretch.filter(|_| !same(w.takes.0) && !same(w.takes.1));
                goes.extend(of.map(|m| up_to(format!("Within {}%", figures(m)), stretch, m, true)));
                goes.push(up_to("Again and again".into(), stretch, w.takes.0, same(w.takes.0)));
                goes.push(up_to("Once".into(), stretch, w.takes.1, same(w.takes.1)));
            }
        }
    }
    if cracks && matches!(kind, Some("flex_force" | "flex")) {
        goes.push(Row { how: bad, ..up_to("Before it cracks".into(), stretch, w.takes.1, true) });
    }
    if !goes.is_empty() {
        out.push(List { title, most: None, first: goes.len(), rows: goes });
    }
    if cracks || !w.gave && !matches!(kind, Some("flex_force" | "flex")) {
        let most = if cracks { Some(s.most.stretch.map_or(w.takes.1, |m| m.min(w.takes.1))) } else { s.most.stretch };
        let found: Vec<f64> = s.spots.iter().map(|s| answers::quantity(&s.value).map_or(0., |q| q.0)).collect();
        let scale = found.iter().copied().fold(most.unwrap_or(0.), f64::max) * 1.18;
        // (Under what it is held to, the reading of the check itself says whether it is.)
        let row = |(k, (p, &v)): (usize, (&answers::Spot, &f64))| {
            let v = if k == 0 { w.now.stretch } else { v };
            Row { bar: most.map(|l| Bar { has: v, need: Some(l), less: true, scale, ratio: false }), pick: Pick::Spot(k), ..Row::plain(&p.name, p.value.clone(), most.map_or(How::Plain, |l| if cracks && v > l { bad } else { tested::against(v, l, v <= l) })).under(if cracks && k == 0 { format!("{} cracks past {}%.", w.material, figures(w.takes.1)) } else { String::new() }) }
        };
        let rows: Vec<Row> = s.spots.iter().zip(&found).enumerate().map(row).collect();
        out.push(List { title: STRETCHED, most: most.map(|l| format!("At most {}%", figures(l))), first: rows.len(), rows });
    }
    if !w.gave && kind == Some("flex") {
        let need = if limit == Some(false) { s.most.give } else { s.most.far };
        let less = limit != Some(false);
        let mm = w.now.far;
        let how = need.filter(|_| failed || !cracks).map_or(How::Plain, |m| tested::against(mm, m, if less { mm <= m } else { mm >= m }));
        let row = Row { bar: need.map(|m| Bar::against(mm, m, less, false)), pick: Pick::Spot(0), ..Row::plain(s.farthest, format!("{} mm", figures(mm)), how) };
        out.push(List { title: vibration::BEND, most: need.map(|m| format!("At {} {} mm", if less { "most" } else { "least" }, figures(m))), rows: vec![row], first: 1 });
    }
    // (One answer for the part, on each card that is not all right.)
    let at = |r: Row| Row { pick: Pick::Spot(0), ..r };
    if failed || cracks {
        let most = Limits { stretch: s.most.stretch.or(cracks.then_some(w.takes.1)).map(|m| if cracks { m.min(w.takes.1) } else { m }), ..s.most };
        let rows: Vec<Row> = fix(w, most).into_iter().map(at).collect();
        out.push(List { title: vibration::FIX, most: None, first: rows.len(), rows });
    } else if s.how != How::Fails && w.now.stretch > w.takes.0 && kind != Some("flex_force") {
        // (It is as far as was asked, once.)
        let rows: Vec<Row> = fix(w, Limits { stretch: Some(w.takes.0), ..s.most }).into_iter().take(1).map(|r| at(Row { how: How::Plain, ..r })).map(|r| Row { words: format!("It cracks if it bends this far many times. {}", r.words), ..r }).collect();
        out.push(List { title: tested::SUGGESTION, most: None, first: rows.len(), rows });
    }
    (out, chart(s, w, kind, limit, cracks && !failed))
}

/// How what the card is about goes with the push.
fn chart(s: &Seen<'_>, w: &Flex, kind: Option<&str>, less: Option<bool>, broken: bool) -> Option<Plot> {
    if w.gave || w.all.len() < 2 {
        return None;
    }
    let way = |of: [&'static str; 3]| match w.push {
        Push::Way(_) => of[0],
        Push::Force(_) => of[1],
        Push::Loads => of[2],
    };
    let above = less == Some(false);
    let (title, what, limit, unit): (_, fn(&State) -> f64, _, _) = match kind {
        Some("flex_force") => (CURVES[3], force, if above { s.most.push_back } else { s.most.force }, " N"),
        // (That would be a straight line.)
        Some("flex") if matches!(w.push, Push::Way(_)) => return None,
        Some("flex") => (way([CURVES[6], CURVES[4], CURVES[5]]), far, if above { s.most.give } else { s.most.far }, " mm"),
        _ => (way([CURVES[0], CURVES[1], CURVES[2]]), stretch, s.most.stretch, "%"),
    };
    let has = what(&w.now);
    let top = 1.4 * limit.unwrap_or(0.).max(has);
    // (Past where it cracks there is nothing more to see.)
    let last = w.all.iter().position(|s| s.on > 1.0001 && (what(s) > top || s.stretch > 1.15 * w.takes.1)).map_or(w.all.len(), |i| i + 1);
    let full = match w.push {
        Push::Way(mm) => mm,
        Push::Force(n) => n,
        Push::Loads => 1.,
    };
    let points: Vec<(f32, f32)> = w.all[..last].iter().map(|s| ((s.on * full) as f32, what(s) as f32)).collect();
    let line = match limit {
        Some(m) => Some((m as f32, format!("{}{unit}", figures(m)))),
        None => (unit == "%").then(|| (w.takes.1 as f32, "Cracks".into())),
    };
    let to = *points.last()?;
    let by = w.clone();
    Some(Plot {
        title,
        head: None,
        points,
        log: false,
        from: 0.,
        band: None,
        line,
        judged: limit.is_some() && !broken,
        above,
        mark: full as f32,
        did: if broken { Some(How::ToFix) } else { limit.map(|m| tested::against(has, m, if above { has >= m } else { has <= m })) },
        said: Arc::new(move |x, v| format!("{}{unit} at {}", figures(v as f64), pushed(&by, x as f64 / full))),
        ends: ["0".into(), pushed(w, to.0 as f64 / full)],
    })
}

// ---------------------------------------------------------------- what to do

/// "20% thicker", "2.3× as thick", "15% thinner".
fn by(k: f64, more: &str, as_: &str, less: &str) -> String {
    if k >= 2. {
        format!("{}× as {as_}", figures((10. * k).ceil() / 10.))
    } else if k > 1. {
        format!("{}% {more}", ((k - 1.) * 100.).ceil())
    } else {
        format!("{}% {less}", ((1. - k) * 100.).ceil())
    }
}

/// The share of each limit that what is made as the fix says is to come to.
const IN: f64 = 0.9;

/// How much thicker and how much longer what bends is to be, for all it is held to. (As a strip held
/// at one end goes: pushed a set way it is stretched as t / L² and pushes back as t³ / L³. By a force it
/// is stretched as L / t² and goes L³ / t³.)
fn sizes(w: &Flex, most: Limits) -> (f64, f64) {
    // (Inside of each by more than a solve may be off by, or it would not be proven to hold.)
    let over = |has: f64, most: Option<f64>| most.map(|m| has / (IN * m)).filter(|k| *k > 1. / IN);
    let under = |has: f64, least: Option<f64>| least.map(|m| m / (IN * has.max(1e-9))).filter(|k| *k > 1. / IN);
    // (What is short and thick gives at its root as well: how thick it is counts for less there.)
    let stiff = |k: f64| k.powf(1. / 2.7);
    let (mut thick, mut long) = (1f64, 1f64);
    let mut put = |t: f64, l: f64| {
        thick = if t < 1. { thick.min(t) } else if thick < 1. { thick } else { thick.max(t) };
        long = if l > 1. { long.max(l) } else if long > 1. { long } else { long.min(l) };
    };
    if matches!(w.push, Push::Way(_)) {
        if let Some(k) = under(w.now.force, most.push_back) {
            put(stiff(k), 1. / k.cbrt());
        }
        if let Some(k) = over(w.now.stretch, most.stretch) {
            put(k.powf(-1. / 0.85), k.sqrt());
        }
        if let Some(k) = over(w.now.force, most.force) {
            put(1. / stiff(k), k.cbrt());
        }
    } else {
        // (Bent far it goes less far for each newton: made stiffer it is not any more.)
        let even = w.all.iter().find(|s| s.on > 0.).map_or(w.now, |s| State { on: 1., far: s.far / s.on, stretch: s.stretch / s.on, force: 0. });
        if let Some(k) = under(w.now.far, most.give) {
            put(1. / stiff(k), k.cbrt());
        }
        if let Some(k) = over(w.now.stretch, most.stretch).map(|k| k.max(even.stretch / (IN * most.stretch.unwrap_or(1.)))) {
            put(k.powf(1. / 1.85), 1. / k);
        }
        if let Some(k) = over(w.now.far, most.far).map(|k| k.max(even.far / (IN * most.far.unwrap_or(1.)))) {
            put(stiff(k), 1. / k.cbrt());
        }
    }
    (thick, long)
}

/// Whether what it is held to holds with it made so.
fn holds(w: &Flex, most: Limits, t: f64, l: f64) -> bool {
    let (stretch, force, far) = if matches!(w.push, Push::Way(_)) { (w.now.stretch * t / (l * l), w.now.force * (t / l).powi(3), w.now.far) } else { (w.now.stretch * l / (t * t), w.now.force, w.now.far * (l / t).powi(3)) };
    // (By as much as a solve needs to tell.)
    let most_of = |has: f64, m: Option<f64>| m.is_none_or(|m| has <= m * 0.96);
    let least_of = |has: f64, m: Option<f64>| m.is_none_or(|m| has >= m / 0.96);
    // (It is not to crack for the sake of the others either.)
    let cracks = stretch > w.takes.1 && most.stretch.is_none();
    let way = matches!(w.push, Push::Way(_));
    !cracks && most_of(stretch, most.stretch) && (!way || most_of(force, most.force) && least_of(force, most.push_back)) && (way || most_of(far, most.far) && least_of(far, most.give))
}

/// How much thicker and longer at once, for one pushed a set way to be stretched less and still push
/// back as it is to: that goes with how thick it is for its length, and less stretch with its size.
fn both(w: &Flex, most: Limits) -> Option<(f64, f64)> {
    let (Push::Way(_), Some(least), Some(m)) = (w.push, most.push_back, most.stretch) else { return None };
    let slim = (least / (IN * w.now.force.max(1e-9))).cbrt();
    let l = slim * w.now.stretch / (IN * m);
    let t = slim * l;
    let force = w.now.force * slim.powi(3);
    (l > 1. && l < 3. && t > 1. && most.force.is_none_or(|m| force <= m)).then_some((t, l))
}

fn fix(w: &Flex, most: Limits) -> Vec<Row> {
    let row = |name: String, words: String| Row::plain(&name, String::new(), How::ToFix).under(words);
    let it = if w.bends.is_empty() { "it".to_string() } else { format!("the {}", w.bends) };
    if w.gave {
        // (What it takes before it folds goes as t³ / L².)
        let k = 1. / w.now.on.max(1e-3) / IN;
        let more = if k.cbrt() < 6. { format!("About {}, or {}.", by(k.cbrt(), "thicker", "thick", "thinner"), by(1. / k.sqrt(), "longer", "long", "shorter")) } else { "Or hold it nearer to where it is pushed.".into() };
        return vec![row(format!("Make {it} thicker or shorter"), more)];
    }
    // (Pushed a set way it goes that far, whatever it is made like.)
    if let (Push::Way(mm), Some(m)) = (w.push, most.far.filter(|m| w.now.far > *m)) {
        return vec![row("Push it less far".into(), format!("The load pushes it {} mm, and it may only go {} mm.", figures(mm), figures(m)))];
    }
    if let (Push::Way(mm), Some(m)) = (w.push, most.give.filter(|m| w.now.far < *m)) {
        return vec![row("Push it further".into(), format!("The load pushes it only {} mm, and it is to go {} mm.", figures(mm), figures(m)))];
    }
    let (t, l) = sizes(w, most);
    let (t_ok, l_ok) = (t != 1. && t > 0.35 && t < 6. && holds(w, most, t, 1.), l != 1. && l > 0.35 && l < 3. && holds(w, most, 1., l));
    let (thicker, longer) = (if t < 1. { "thinner" } else { "thicker" }, if l > 1. { "longer" } else { "shorter" });
    let (thick, long) = (by(t, "thicker", "thick", "thinner"), by(l, "longer", "long", "shorter"));
    match (l_ok, t_ok) {
        (true, true) => vec![row(format!("Make {it} {longer} or {thicker}"), format!("About {long}, or {thick}."))],
        (true, false) => vec![row(format!("Make {it} {longer}"), format!("About {long}."))],
        (false, true) => vec![row(format!("Make {it} {thicker}"), format!("About {thick}."))],
        (false, false) => {
            let mut out = vec![];
            // (Wider it pushes back more and is stretched no more. By a force it is stretched less.)
            let wide = w.now.force;
            if let Some(k) = most.push_back.filter(|m| wide > 0. && *m > wide).map(|m| m / (IN * wide)).filter(|k| matches!(w.push, Push::Way(_)) && *k < 6. && most.stretch.unwrap_or(w.takes.1) >= w.now.stretch) {
                out.push(row(format!("Make {it} wider"), format!("About {}. Thicker would stretch it too far.", by(k, "wider", "wide", "narrower"))));
            }
            if out.is_empty() && let Some((t, l)) = both(w, most) {
                out.push(row(format!("Make {it} longer and thicker"), format!("About {} and {}.", by(l, "longer", "long", "shorter"), by(t, "thicker", "thick", "thinner"))));
            }
            if out.is_empty() {
                out.push(if matches!(w.push, Push::Way(_)) { row("Use a stretchier material".into(), "Pushing it less far helps too.".into()) } else { row("Use a stronger material".into(), "Pushing it less hard helps too.".into()) });
            }
            out
        }
    }
}

// ---------------------------------------------------------------- what the build warns of

/// A check that holds of a part bent past what it takes: the part, and in words how far past.
pub(super) fn says(b: &Build, d: &crate::real::Diag) -> Option<(&'static str, String)> {
    if d.code != "W0649" {
        return None;
    }
    let text = d.message.split('`').nth(1)?;
    let c = b.checks.iter().find(|c| c.text == text)?;
    let part = text.split_once('(')?.1.split([',', ')']).next().and_then(|p| b.part(p.trim()))?.name;
    let has = c.detail.split_once("stretched ").and_then(|x| x.1.split_once('%')).map(|x| x.0);
    let takes = c.detail.split_once(" takes ").and_then(|(m, x)| Some((m.rsplit([' ', ',']).next()?, x.split_once("% once")?.0)));
    let words = has.zip(takes).map_or(String::new(), |(has, (m, takes))| format!("Stretched {has}%, {m} takes {takes}%"));
    Some((part, words))
}

fn rest(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, of: &Asked, w: &Flex) {
    let Some(m) = b.analysis.as_ref() else { return };
    let Some(index) = m.loads.iter().position(|c| c.name == of.case) else { return };
    let found = b.strength.iter().find(|s| s.part == of.part && s.case == of.case);
    ui.add_space(9.);
    if section(ui, t, "Assumptions", sim.assume_open) {
        sim.assume_open = !sim.assume_open;
    }
    reveal(ui, "assumptions", sim.assume_open, |ui| {
        let mut also = strength::Also::default();
        if matches!(w.push, Push::Way(_)) && !w.gave {
            also.facts.push((icons::FLEX, "Force it takes", format!("{} N", figures(w.now.force))));
        }
        also.cell = Some(Cell::new(figures(w.takes.0)).unit("%").icon(icons::FLEX).sub("Stretch limit"));
        also.counts.push("Turning as it bends".into());
        if w.soft {
            also.counts.push("Stretching like rubber".into());
        }
        also.not.push("Sharp inside corners".into());
        also.not.extend(w.skipped.iter().map(|s| runs::pretty(&s.replace('`', ""))));
        strength::assumptions(ui, t, sim, b, index, of.part, found, also);
        ui.add_space(14.);
    });
    strength::solver(ui, t, sim, b, of.part, &[("Method", "Nonlinear FEA"), ("Bent", "Step by step")]);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An arm that thick and long, with this on it and asked of it.
    fn arm(material: &str, thick: f64, long: f64, more: &str) -> String {
        format!("design d \"d\"\nprinter {{ nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }}\npart clip material {material} print: -x {{\n  foot = box(16, 14, h: 8)\n  arm = add box({thick}, 10, h: {long}) at {{x: 0, y: 0, z: 8}}\n}}\nfixed clip.foot.bottom\n{more}")
    }
    fn build(src: &str) -> Build {
        let b = crate::real::test(src, std::path::Path::new("design.weave"), &[]);
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        b
    }
    fn told(src: &str) -> (Build, Flex, Vec<answers::Spot>, Limits) {
        let b = build(src);
        let a = study::of_check(&b, 0).expect(&b.checks[0].detail);
        let t = study::field(&b, src, None, &a).unwrap().told.unwrap();
        let most = limits(&b, &a);
        (b, t.flex.clone().unwrap(), t.spots.clone(), most)
    }
    fn page(b: &Build, on: usize, w: &Flex, spots: &[answers::Spot], most: Limits) -> Vec<List> {
        let how = |i: usize| if b.checks[i].pass == Some(false) { How::Fails } else { How::Passes };
        let card = broken(b, Row { pick: Pick::Check(on), ..Row::plain("", String::new(), how(on)) });
        lists(&Seen { b, on: Some(on), how: (0..b.checks.len()).map(how).min().unwrap(), card: Some(&card), most, spots, farthest: "Arm" }, w).0
    }
    fn passes(src: &str) -> Vec<Option<bool>> {
        build(src).checks.iter().map(|c| c.pass).collect()
    }

    #[test]
    fn as_far_as_it_is_said_to_go_is_just_what_the_checks_pass_at() {
        let asks = "check flex_strain(clip) <= 0.02\ncheck flex_force(clip) <= 15 N\n";
        let (b, w, s, most) = told(&arm("PETG", 3., 26., &format!("load 2.5 mm on clip.arm.top toward +x\n{asks}")));
        assert_eq!((w.push, w.takes, w.bends.as_str()), (Push::Way(2.5), (2., 3.), "arm"));
        let said = |on: usize| page(&b, on, &w, &s, most)[0].rows.iter().map(|r| (r.name.clone(), r.value.trim_end_matches(" mm").parse::<f64>().unwrap(), r.how)).collect::<Vec<_>>();
        let (stretch, force) = (said(0), said(1));
        assert_eq!((stretch[0].0.as_str(), stretch[0].2, stretch[1].0.as_str(), force[0].0.as_str(), force[0].2), ("Again and again", How::Plain, "Once", "With 15 N", How::Fails));
        for (i, far) in [(0, stretch[0].1), (1, force[0].1)] {
            let at = |mm: f64| passes(&arm("PETG", 3., 26., &format!("load {mm} mm on clip.arm.top toward +x\n{asks}")))[i];
            // (Just inside of it a solve cannot tell: it is not said to hold there.)
            assert_eq!((at(0.94 * far), at(0.99 * far), at(1.06 * far)), (Some(true), None, Some(false)), "{far}");
        }
    }

    #[test]
    fn made_as_the_fix_says_it_holds() {
        // (Pushed a set way, or by a force. One that is to push back harder, and a stubby one.)
        let all = [
            ("PETG", 3., 26., "load 2.5 mm on clip.arm.top toward +x\ncheck flex_force(clip) <= 15 N\n", "longer or thinner"),
            ("PETG", 3., 22., "load 3.5 mm on clip.arm.top toward +x\ncheck flex_strain(clip) <= 0.02\ncheck flex_force(clip) <= 25 N\n", "longer or thinner"),
            ("PETG", 3., 26., "load 4 mm on clip.arm.top toward +x\ncheck flex_force(clip) >= 40 N\ncheck flex_strain(clip) <= 0.03\n", "thicker"),
            ("TPU", 4., 30., "load 6 N on clip.arm.top toward +x\ncheck flex(clip) <= 6 mm\ncheck flex_strain(clip) <= 0.3\n", "shorter or thicker"),
        ];
        for (made, thick, long, more, way) in all {
            let (b, w, _, most) = told(&arm(made, thick, long, more));
            assert!(b.checks.iter().any(|c| c.pass == Some(false)), "{more}");
            let (t, l) = sizes(&w, most);
            let rows = fix(&w, most);
            assert!(rows.len() == 1 && rows[0].name == format!("Make the arm {way}"), "{more}: {:?}", rows[0]);
            // (Each of the sizes it gives. Shorter would crack the one that is to push back harder.)
            for (t, l) in [(1., l), (t, 1.)].into_iter().skip(!way.contains(" or ") as usize) {
                assert!(passes(&arm(made, (thick * t * 1e3).round() / 1e3, (long * l * 1e3).round() / 1e3, more)).iter().all(|p| *p == Some(true)), "{more}: {t} {l}");
            }
        }
    }

    #[test]
    fn it_has_one_answer_a_fix_or_a_suggestion() {
        let titles = |l: &[List]| l.iter().map(|l| l.title).collect::<Vec<_>>();
        // Within what was asked of it, but more than it takes many times.
        let (b, w, s, most) = told(&arm("PETG", 3., 26., "load 4 mm on clip.arm.top toward +x\ncheck flex_strain(clip) <= 0.03\n"));
        let l = page(&b, 0, &w, &s, most);
        assert_eq!(titles(&l), [FAR, STRETCHED, tested::SUGGESTION]);
        assert!(l[2].rows[0].words.starts_with("It cracks if it bends this far many times. About "), "{:?}", l[2].rows);
        // While another card fails, that comes first.
        let (b, w, s, most) = told(&arm("PETG", 3., 26., "load 4 mm on clip.arm.top toward +x\ncheck flex_strain(clip) <= 0.03\ncheck flex_force(clip) <= 15 N\n"));
        assert_eq!((titles(&page(&b, 0, &w, &s, most)), titles(&page(&b, 1, &w, &s, most))), (vec![FAR, STRETCHED], vec![FAR, vibration::FIX]));
        // All that was asked holds, of an arm that breaks: the page of the part says so.
        let (b, w, s, most) = told(&arm("PLA", 3., 26., "load 5 mm on clip.arm.top toward +x\ncheck flex(clip) <= 8 mm\n"));
        assert_eq!((b.checks[0].pass, says(&b, b.diags.iter().find(|d| d.code == "W0649").unwrap()).unwrap().0), (Some(true), "clip"));
        let l = page(&b, 0, &w, &s, most);
        assert_eq!(titles(&l), [FAR, STRETCHED, vibration::BEND, vibration::FIX]);
        assert_eq!((l[0].rows[0].name.as_str(), l[1].most.as_deref(), l[1].rows[0].words.as_str()), ("Before it cracks", Some("At most 2%"), "PLA cracks past 2%."));
        // On neither its card nor under it is anything green.
        let card = broken(&b, Row { pick: Pick::Check(0), ..Row::plain("", String::new(), How::Passes) });
        assert_eq!((card.how, card.says.as_str()), (How::ToFix, "Cracks"));
        assert!(l.iter().flat_map(|l| &l.rows).all(|r| !matches!(r.how, How::Passes | How::Close)), "{:?}", l.iter().map(|l| &l.rows).collect::<Vec<_>>());
        // And that is as far as it goes whole.
        let far: f64 = l[0].rows[0].value.trim_end_matches(" mm").parse().unwrap();
        let whole = |mm: f64| !build(&arm("PLA", 3., 26., &format!("load {mm} mm on clip.arm.top toward +x\ncheck flex(clip) <= 8 mm\n"))).diags.iter().any(|d| d.code == "W0649");
        assert_eq!((whole(far - 0.02), whole(far + 0.05)), (true, false), "{far}");
    }

    #[test]
    fn where_one_size_alone_does_not_do_two_together_hold() {
        let more = |stretch: f64| format!("load 4 mm on clip.arm.top toward +x\ncheck flex_strain(clip) <= {stretch}\ncheck flex_force(clip) >= 25 N\n");
        let (b, w, s, most) = told(&arm("PETG", 3., 26., &more(0.03)));
        let l = page(&b, 0, &w, &s, most);
        assert_eq!(l[2].title, tested::SUGGESTION);
        assert!(l[2].rows[0].name == "Make the arm longer and thicker" && l[2].rows[0].words.starts_with("It cracks if it bends this far many times. About "), "{:?}", l[2].rows);
        let (t, long) = both(&w, Limits { stretch: Some(2.), ..most }).unwrap();
        assert!(passes(&arm("PETG", (3e3 * t).round() / 1e3, (26e3 * long).round() / 1e3, &more(0.02))).iter().all(|p| *p == Some(true)), "{t} {long}");
    }

    #[test]
    fn what_folds_says_where_and_is_made_to_hold() {
        // (What folds takes long to follow: another one's solve stands in for it.)
        let (b, mut w, s, most) = told(&arm("PETG", 2., 40., "load 6 N on clip.arm.top toward +x\nload 1 N on clip.arm.top toward -z\ncheck flex(clip) <= 5 mm\n"));
        assert_eq!(w.push, Push::Loads);
        (w.gave, w.now.on) = (true, 0.4);
        let l = page(&b, 0, &w, &s, most);
        assert!(l[0].title == HARD && l[0].rows[0].name == "Folds over at" && l[0].rows[0].value == "40% of its load", "{:?}", l[0].rows);
        assert_eq!((l[1].rows[0].name.as_str(), l[1].rows[0].words.as_str()), ("Make the arm thicker or shorter", "About 41% thicker, or 40% shorter."));
    }

    #[test]
    fn its_cards_say_how_far_it_is_pushed_and_what_breaks_is_on_the_list() {
        let part = |src: &str| {
            let b = build(src);
            let reads: Vec<Read> = b.checks.iter().map(|c| read(c, &b)).collect();
            let all = answers::summary(&b, &reads);
            let found = tested::all(&b, &reads, &all, &answers::cases(&b));
            found.into_iter().find(|f| f.group == answers::Group::Flexing).unwrap().parts.remove(0)
        };
        let p = part(&arm("PETG", 3., 26., "load 2.5 mm on clip.arm.top toward +x\ncheck flex_strain(clip) <= 0.02\ncheck flex_force(clip) <= 15 N\n"));
        let rows: Vec<_> = p.rows().map(|r| (r.name.as_str(), r.more.as_str(), r.words.as_str())).collect();
        assert_eq!(rows, [("Push force", "2.5 mm", "At most 15 N"), ("Stretch", "2.5 mm", "At most 2%")]);
        // (To more figures than the check has: 0.015 is 1.46%.)
        assert!(p.rows().nth(1).unwrap().value.len() == 5, "{}", p.rows().nth(1).unwrap().value);
        let p = part(&arm("PLA", 3., 26., "load 5 mm on clip.arm.top toward +x\ncheck flex(clip) <= 8 mm\n"));
        assert!((p.how, p.value.as_str()) == (How::ToFix, "Cracks") && p.words.starts_with("Stretched ") && p.words.ends_with("PLA takes 2%"), "{} {}", p.value, p.words);
    }
}
