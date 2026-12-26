//! What a part's page has only for a load it carries while hot: each temperature it is held against
//! to pick from, and for that one how hot it could get, where it is weakest, how that goes with the
//! temperature, what to do, and what all that assumes.
use super::answers::{self, Answer, figures};
use super::panel::*;
use super::strength;
use super::study::{self, Asked, Told};
use super::tested::{self, Bar, How, Pick, Row, Tested};
use super::vibration::{self, List, Shown};
use super::*;
use crate::cells::Cell;
use field::Metric;
use ploceus_eval::studies::{self, HeatStress, ROOM, Warm, WarmedBy};
use ploceus_eval::Model;
use ploceus_sim::softening::{self, ThermalMaterial};
use std::sync::Arc;

pub(super) const LASTS_TO: &str = "How hot it can get";
pub(super) const USED: &str = "Strength used by temperature";
pub(super) const PRESSED: &str = "Stress by temperature";
pub(super) const BENDS: &str = "Deflection by temperature";

/// How a part does at one temperature (its hottest place's, °C): how much it uses of the strength
/// it has left there (%), its highest stress (MPa) and how far it moves (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub at: f64,
    pub used: f64,
    pub stress: f64,
    pub bend: f64,
}

/// What heat does to a part, and would do were it more or less hot.
#[derive(Clone, Debug)]
pub struct Warmth {
    pub now: State,
    /// From as cool as it was made. None where it is no warmer than that.
    pub all: Vec<State>,
    /// What its weakest place still takes there, MPa, and how much of its strength that is.
    pub takes: f64,
    pub keeps: f64,
    pub material: String,
    /// Where it is most stressed, in MPa.
    pub spots: Vec<answers::Spot>,
}

impl State {
    pub fn of(h: &HeatStress) -> State {
        let r = &h.result;
        State { at: h.hottest, used: 100. / h.weakest.safety.max(1e-6), stress: r.max_von_mises_away_from_sharp_edges.unwrap_or(r.max_von_mises).value, bend: r.max_displacement.value }
    }
}

/// The hottest worth trying a material at.
fn end(tm: Option<&ThermalMaterial>, now: f64) -> f64 {
    let most = soft(tm).or(tm.map(|m| m.serves_c).filter(|t| t.is_finite())).unwrap_or(now + 60.);
    most.max(now + 0.2 * (now - ROOM).max(20.))
}

/// The same part more and less hot, each place of it as much nearer to how it was made.
pub(super) fn states(m: &Model, a: &Asked, warm: &Warm, h: &HeatStress) -> Vec<State> {
    let now = State::of(h);
    if now.at < ROOM + 1. {
        return vec![];
    }
    let tm = softening::material(&h.material);
    let solve = |t: f64| {
        let k = (t - ROOM) / (now.at - ROOM);
        let warm = match warm {
            _ if k == 0. => Warm::Even(ROOM),
            Warm::Even(_) => Warm::Even(t),
            Warm::Solved(r, i) => {
                let mut r = (**r).clone();
                r.field.iter_mut().for_each(|f| f.2 = ROOM + k * (f.2 - ROOM));
                r.parts.iter_mut().for_each(|p| p.mean_c = ROOM + k * (p.mean_c - ROOM));
                Warm::Solved(Arc::new(r), *i)
            }
        };
        studies::heat_stress(m, a.part, &a.case, &warm, false).ok().map(|h| State { at: t, ..State::of(&h) })
    };
    let last = end(tm, now.at);
    const STEPS: usize = 8;
    let mut some: Vec<State> = (0..=STEPS).map(|i| ROOM + (last - ROOM) * i as f64 / STEPS as f64).filter(|t| (t - now.at).abs() > 0.5).filter_map(solve).collect();
    if some.first().is_none_or(|s| s.at > ROOM) || some.len() < 3 {
        return vec![];
    }
    // (Those are of the quick solve: brought to what the finer one has, where that is asked for.)
    let quick = if a.fine { solve(now.at) } else { Some(now) };
    let Some(quick) = quick else { return vec![] };
    let i = some.partition_point(|s| s.at < now.at);
    some.insert(i, quick);
    let keeps = |t: f64| tm.map_or(1., |m| softening::keeps(m, t));
    // Where another place of it becomes the worst one the way between two is not even: solved
    // halfway too, where that was the furthest off first.
    let off = |a: &State, b: &State| {
        let by = |a: f64, b: f64| (a - b).abs() / b.abs().max(1e-9);
        by(a.used, b.used).max(by(a.bend, b.bend))
    };
    let near = (last - ROOM) / 50.;
    let rough = some.clone();
    let mut open: Vec<(f64, f64)> = some.windows(2).map(|w| (f64::INFINITY, w[0].at)).collect();
    for _ in 0..12 {
        // (Of those not tried yet the hottest: that is where it gives way.)
        let Some(k) = (0..open.len()).max_by(|&x, &y| open[x].0.total_cmp(&open[y].0).then(open[x].1.total_cmp(&open[y].1))) else { break };
        let (_, from) = open.swap_remove(k);
        let Some(i) = some.iter().position(|s| s.at == from).filter(|i| i + 1 < some.len()) else { continue };
        let half = 0.5 * (from + some[i + 1].at);
        let guess = between(&some, i, half, &keeps);
        let Some(s) = solve(half) else { continue };
        let far = off(&guess, &s);
        some.insert(i + 1, s);
        if far > 0.02 && half - from > near {
            open.extend([(far, from), (far, half)]);
        }
    }
    let mut all = vec![];
    for (i, w) in some.windows(2).enumerate() {
        all.push(w[0]);
        let n = ((w[1].at - w[0].at) / (last - ROOM) * 120.).ceil().max(1.) as usize;
        all.extend((1..n).map(|k| between(&some, i, w[0].at + (w[1].at - w[0].at) * k as f64 / n as f64, &keeps)));
    }
    all.extend(some.last());
    for s in &mut all {
        // (Stress may go either way, as what is soft presses less: that is evened by the few far apart.)
        let i = rough.partition_point(|r| r.at <= s.at).clamp(1, rough.len() - 1) - 1;
        let (p, q) = (&rough[i], &rough[i + 1]);
        s.stress = p.stress + (q.stress - p.stress) * (s.at - p.at) / (q.at - p.at);
        s.used *= now.used / quick.used.max(1e-9);
        s.stress *= now.stress / quick.stress.max(1e-9);
        s.bend *= now.bend / quick.bend.max(1e-9);
    }
    // Which point of the mesh is the worst one hops about, and its reading with it: hotter is never
    // said to be better.
    let i = all.partition_point(|s| s.at < now.at);
    for k in (0..i).rev() {
        all[k].used = all[k].used.min(all[k + 1].used);
    }
    for k in i + 1..all.len() {
        let last = all[k - 1];
        all[k].used = all[k].used.max(last.used);
    }
    all
}

/// The state at `at`, past the `i`th of those solved (the first of them as cool as it was made):
/// what its load does, as soft as it is by then, and what its growing does, which goes with how
/// much warmer it is. (Each by itself is nearly even. Their sum is not.)
fn between(some: &[State], i: usize, at: f64, keeps: impl Fn(f64) -> f64) -> State {
    let cold = some[0];
    let grows = |s: &State| {
        let (soft, by) = (keeps(s.at), s.at - ROOM);
        [(s.used - cold.used / soft) / by, (s.stress - cold.stress) / (by * soft), (s.bend - cold.bend / soft) / by]
    };
    let b = grows(&some[i + 1]);
    let a = if i == 0 { b } else { grows(&some[i]) };
    let k = (at - some[i].at) / (some[i + 1].at - some[i].at);
    let g = |j: usize| (a[j] + (b[j] - a[j]) * k) * (at - ROOM);
    let soft = keeps(at);
    State { at, used: cold.used / soft + g(0), stress: cold.stress + g(1) * soft, bend: cold.bend / soft + g(2) }
}

/// How hot something may get before it is over what it may be.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Reach {
    /// It is over it as cool as it was made.
    Never,
    To(f64),
    /// As far as was looked.
    Past(f64),
}

fn reach(all: &[State], what: impl Fn(&State) -> f64, most: f64) -> Option<Reach> {
    let last = all.last()?;
    let Some(i) = all.iter().position(|s| what(s) > most) else { return Some(Reach::Past(last.at)) };
    if i == 0 {
        return Some(Reach::Never);
    }
    let (p, q) = (&all[i - 1], &all[i]);
    Some(Reach::To(p.at + (q.at - p.at) * (most - what(p)) / (what(q) - what(p)).max(1e-12)))
}

/// Where heat has made a plastic soft: it has next to none of its strength left.
fn soft(tm: Option<&ThermalMaterial>) -> Option<f64> {
    let m = tm.filter(|m| m.hdt_045_c.is_some())?;
    (24..400).map(f64::from).find(|t| softening::keeps(m, *t) < 0.03)
}

fn degrees(c: f64) -> String {
    format!("{} °C", figures(c)).replace('-', "−")
}

/// To the degree, and no more than it is.
fn down(c: f64) -> String {
    degrees((c + 1e-6).floor())
}

/// What the page listed last: it stays up until another card's is there.
#[derive(Clone, Default)]
pub(super) struct Hot {
    part: &'static str,
    of: Option<Asked>,
    /// The card its places were last put up for.
    on: Option<usize>,
    lists: Vec<Shown>,
    warmth: Option<Arc<Told>>,
}

fn cards(p: &Tested) -> Vec<Row> {
    p.blocks.iter().filter(|x| x.title == tested::HOTS).flat_map(|x| x.rows.clone()).map(|r| Row { name: tested::whole_figures(&r.name), ..r }).collect()
}

/// The card the page is about: the one picked, or the one its colours are of.
fn picked(sim: &Sim, b: &Build, cards: &[Row]) -> Option<usize> {
    let all = || cards.iter().filter_map(|r| if let Pick::Check(i) = r.pick { Some(i) } else { None });
    let shown = |i: &usize| matches!(&sim.source, Some(Source::Study(a)) if study::of_check(b, *i).as_ref() == Some(a));
    sim.subject.filter(|i| all().any(|j| j == *i)).or_else(|| all().find(shown)).or_else(|| all().next())
}

fn measures(b: &Build, i: Option<usize>) -> Option<&str> {
    answers::measure(&b.checks[i?].text)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn page(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, p: &Tested, a: &Answer, mut told: Option<&Arc<Told>>, actions: &mut Actions) {
    let b = frame.build;
    let cards = cards(p);
    let mut on = picked(sim, b, &cards);
    let asked = if told.is_some() { sim.wants_card.take() } else { None };
    if let Some(i) = parts::load_cards(ui, t, &cards, on.map(Pick::Check)).and_then(|p| if let Pick::Check(i) = p { Some(i) } else { None }).or(asked)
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
    if of.is_some() && refused(ui, t, sim, frame, a, actions) {
        return;
    }
    if let (Some(f), Some(of), Some(w)) = (told, of, told.and_then(|f| f.warmth.as_ref())) {
        // (One held to a stress has its places, and the view, in that.)
        let stress = measures(b, on) == Some("heat_stress");
        if std::mem::take(&mut sim.relisted) || sim.hot.part != p.part || sim.hot.on != on {
            match sim.metric {
                Metric::Used if stress => sim.metric = Metric::Stress,
                Metric::Stress if !stress => sim.metric = Metric::Used,
                _ => {}
            }
        }
        let spots = if stress { &w.spots } else { &f.spots };
        if !sim.spots.is_empty() && sim.spots.iter().map(|s| &s.value).ne(spots.iter().map(|s| &s.value)) {
            sim.spots = spots.clone();
            sim.spot = 0;
        }
        let (lists, chart) = lists(sim, frame, p, on, w);
        let same = sim.hot.part == p.part;
        vibration::put(&mut sim.hot.lists, lists, chart, same);
        (sim.hot.part, sim.hot.of, sim.hot.on, sim.hot.warmth) = (p.part, Some(of), on, Some(f.clone()));
    }
    let hot = sim.hot.clone();
    if hot.part != p.part {
        let r = parts::boxed(ui, t, parts::PLACE);
        widgets::spinner(ui, r.left_center() + vec2(19., 0.), 13., t.muted);
        ui.painter().text(r.left_center() + vec2(33., 0.), Align2::LEFT_CENTER, "Working out what the heat does…", sans(13., 500), t.text2);
        ui.add_space(8.);
        return;
    }
    vibration::shown(ui, t, sim, p.part, &hot.lists);
    for (n, x) in p.blocks.iter().filter(|x| !matches!(x.title.as_str(), tested::HOTS | tested::HOT_BEND)).enumerate() {
        parts::block(ui, t, sim, frame, a, x, n == 0 && cards.is_empty());
    }
    if let (Some(of), Some(w)) = (&hot.of, hot.warmth.as_ref().and_then(|f| f.warmth.as_ref())) {
        rest(ui, t, sim, frame, of, w);
    }
}

/// What the picked card, and the one of how far it bends that goes with it, hold the part to.
#[derive(Clone, Copy, Default, Debug)]
struct Limits {
    used: Option<f64>,
    stress: Option<f64>,
    bend: Option<f64>,
}

fn limits(frame: &Frame<'_>, on: Option<usize>) -> Limits {
    let b = frame.build;
    let read = |i: usize| answers::reading(&b.checks[i], &frame.reads[i]).filter(|r| r.limit.0 > 0.);
    let own = on.and_then(read);
    let bend = on.and_then(|i| tested::hot_bend(b, i)).and_then(read).filter(|r| r.less && r.limit.1 == "mm").map(|r| r.limit.0);
    Limits {
        used: own.as_ref().filter(|r| r.name == "heat_safety" && !r.less).map(|r| 100. / r.limit.0),
        stress: own.as_ref().filter(|r| r.name == "heat_stress" && r.less && r.limit.1 == "MPa").map(|r| r.limit.0),
        bend,
    }
}

fn used(s: &State) -> f64 {
    s.used
}
fn stress(s: &State) -> f64 {
    s.stress
}
fn bend(s: &State) -> f64 {
    s.bend
}

/// What goes under the cards for the one that is picked.
fn lists(sim: &Sim, frame: &Frame<'_>, p: &Tested, on: Option<usize>, w: &Warmth) -> (Vec<List>, Option<Plot>) {
    let b = frame.build;
    let most = limits(frame, on);
    let kind = measures(b, on);
    let mut out = vec![];
    // How hot it can get and still be all it is to be.
    let goes = |name: &str, r: Option<Reach>| {
        let (value, how) = match r? {
            Reach::Never => (format!("Not even at {}", degrees(ROOM)), How::Fails),
            Reach::To(c) => (down(c), if c < w.now.at { How::Fails } else { How::Plain }),
            Reach::Past(c) if soft(softening::material(&w.material)).is_some_and(|s| c < s + 1.) => (format!("{}, where it softens", down(c)), How::Plain),
            Reach::Past(c) => (format!("Over {}", down(c)), How::Plain),
        };
        Some(Row::plain(name, value, how))
    };
    let mut hottest: Vec<Row> = vec![];
    match (most.used, most.stress) {
        (Some(m), _) => hottest.extend(goes("Strong enough up to", reach(&w.all, used, m))),
        (_, Some(m)) => hottest.extend(goes("Within its limit up to", reach(&w.all, stress, m))),
        // (Nothing asks for more than that it does not break.)
        _ if kind != Some("heat_deflection") => hottest.extend(goes("Breaks above", reach(&w.all, used, 100.).filter(|r| matches!(r, Reach::To(_))))),
        _ => {}
    }
    hottest.extend(most.bend.and_then(|m| goes("Stiff enough up to", reach(&w.all, bend, m))));
    if !hottest.is_empty() {
        out.push(List { title: LASTS_TO, most: None, first: hottest.len(), rows: hottest });
    }
    if let Some(f) = &sim.study.result {
        let (m, limit, said) = match most.stress {
            Some(l) => (Metric::Stress, Some(l), format!("At most {} MPa", figures(l))),
            None if kind == Some("heat_stress") => (Metric::Stress, None, "MPa".into()),
            None => (Metric::Used, most.used, most.used.map_or("Of its strength".into(), |l| format!("At most {}% of its strength", figures(l)))),
        };
        let found: Vec<f64> = f.places_of(m).iter().map(|p| p.value as f64).collect();
        let scale = found.iter().copied().fold(limit.unwrap_or(0.), f64::max) * 1.18;
        let row = |(k, (s, &v)): (usize, (&answers::Spot, &f64))| {
            let bar = limit.map(|l| Bar { has: v, need: Some(l), less: true, scale });
            Row { bar, pick: Pick::Spot(k), ..Row::plain(&s.name, s.value.clone(), limit.map_or(How::Plain, |l| tested::against(v, l, v <= l))) }
        };
        let rows: Vec<Row> = sim.spots.iter().zip(&found).enumerate().map(row).collect();
        out.push(List { title: vibration::STRESSED, most: Some(said), first: rows.len(), rows });
    }
    let mm = w.now.bend;
    let name = if sim.farthest.is_empty() { "Farthest point" } else { &sim.farthest };
    let how = most.bend.map_or(How::Plain, |m| tested::against(mm, m, mm <= m));
    let bar = most.bend.map(|m| Bar::against(mm, m, true, false));
    let row = Row { bar, pick: Pick::Spot(sim.spot), ..Row::plain(name, format!("{} mm", figures(mm)), how) };
    out.push(List { title: vibration::BEND, most: most.bend.map(|m| format!("At most {} mm", figures(m))), rows: vec![row], first: 1 });
    let failed = on.and_then(|i| p.rows().find(|r| r.pick == Pick::Check(i))).is_some_and(Row::fails);
    if failed {
        let rows = fix(w, most);
        out.push(List { title: vibration::FIX, most: None, first: rows.len(), rows });
    }
    (out, chart(w, most, kind))
}

/// How what the card is about goes with the temperature. (What fails, where another of it does not.)
fn chart(w: &Warmth, most: Limits, kind: Option<&str>) -> Option<Plot> {
    if w.all.len() < 2 {
        return None;
    }
    let bent = most.bend.is_some_and(|m| w.now.bend > m) && !most.used.is_some_and(|m| w.now.used > m) && !most.stress.is_some_and(|m| w.now.stress > m);
    let (title, what, limit, unit): (_, fn(&State) -> f64, _, _) = match kind {
        _ if bent => (BENDS, bend, most.bend, " mm"),
        Some("heat_deflection") => (BENDS, bend, most.bend, " mm"),
        Some("heat_stress") => (PRESSED, stress, most.stress, " MPa"),
        _ => (USED, used, most.used, "%"),
    };
    let has = what(&w.now);
    // (Past where it has given way there is nothing more to see.)
    let top = 1.5 * limit.unwrap_or(if title == USED { 100. } else { has }).max(has);
    let ends = w.all.iter().position(|s| what(s) > top && s.at > w.now.at).unwrap_or(w.all.len());
    let points: Vec<(f32, f32)> = w.all[..ends].iter().map(|s| (s.at as f32, what(s) as f32)).collect();
    if points.len() < 2 {
        return None;
    }
    let line = match limit {
        Some(m) => Some((m as f32, format!("{}{unit}", figures(m)))),
        None => (title == USED).then(|| (100., "Breaks".into())),
    };
    let did = limit.map(|m| tested::against(has, m, has <= m));
    let last = points[points.len() - 1].0 as f64;
    Some(Plot {
        title,
        head: None,
        points,
        log: false,
        from: 0.,
        band: None,
        line,
        judged: limit.is_some(),
        above: false,
        mark: w.now.at as f32,
        did,
        said: Arc::new(move |c, v| format!("{}{unit} at {}", figures(v as f64), degrees((c as f64 * 10.).round() / 10.))),
        ends: [degrees(ROOM), degrees(last.round())],
    })
}

/// What takes the most heat of what is easy to print, where that keeps far more than this does.
fn tougher(material: &str, at: f64) -> Option<(&'static str, f64)> {
    let own = softening::material(material).filter(|m| m.prints)?;
    let has = softening::keeps(own, at);
    let all = ["PETG", "ASA", "PC"].into_iter().filter_map(|n| Some((n, softening::keeps(softening::material(n)?, at))));
    let all: Vec<_> = all.filter(|x| x.1 > (1.3 * has).max(0.3)).collect();
    all.iter().find(|x| x.1 >= 0.7).copied().or_else(|| all.into_iter().max_by(|x, y| x.1.total_cmp(&y.1)))
}

/// What would help, from what of it is the load, what is the part growing and what is it softening.
fn fix(w: &Warmth, most: Limits) -> Vec<Row> {
    let row = |name: &str, words: String| Row::plain(name, String::new(), How::ToFix).under(words);
    let share = |x: f64| (100. * x).round();
    let mut out = vec![];
    // What its loads alone would come to, softened as it is; and by how much the thickness is to grow.
    let cool = w.all.first();
    let over = |has: f64, most: Option<f64>| most.filter(|m| has > *m).map(|m| has / m);
    let load = |has: f64, cold: Option<f64>, soft: f64| cold.map_or(1., |c| (c / soft / has.max(1e-12)).min(1.));
    let sides = [
        (over(w.now.used, most.used), load(w.now.used, cool.map(used), w.keeps), 2f64),
        (over(w.now.stress, most.stress), load(w.now.stress, cool.map(stress), 1.), 2.),
        (over(w.now.bend, most.bend), load(w.now.bend, cool.map(bend), w.keeps), 3.),
    ];
    let failed: Vec<_> = sides.into_iter().filter_map(|(over, load, power)| Some((over?, load, power))).collect();
    let thick = failed.iter().filter(|x| x.1 > 0.7).map(|x| x.0.powf(1. / x.2)).fold(1., f64::max);
    if failed.iter().any(|x| x.1 < 0.7) {
        out.push(row("Let it move", "It grows as it warms, and pushes on what holds it. Fix one end, and use slotted screw holes at the other.".into()));
    }
    if thick > 1. && thick < 5. {
        out.push(row("Make it thicker", format!("About {}× as thick the way it bends. A shorter reach or a rib helps too.", figures((thick * 20.).ceil() / 20.))));
    }
    let reaches = [most.used.and_then(|m| reach(&w.all, used, m)), most.stress.and_then(|m| reach(&w.all, stress, m)), most.bend.and_then(|m| reach(&w.all, bend, m))];
    let to = reaches.into_iter().flatten().map(|r| match r {
        Reach::Never => ROOM,
        Reach::To(c) | Reach::Past(c) => c,
    });
    let to = to.fold(f64::INFINITY, f64::min);
    // (As cool as a room is no advice.)
    if to.is_finite() && to > ROOM + 5. && to < w.now.at {
        out.push(row("Keep it cooler", format!("It is fine up to {}. Move it from the heat, or shield it.", down(to))));
    }
    if most.stress.is_none()
        && let Some((name, keeps)) = tougher(&w.material, w.now.at)
    {
        out.push(row(&format!("Print it in {name}"), format!("{name} keeps {}% of its strength at {}, {} {}.", share(keeps), degrees(w.now.at), w.material, if w.keeps < 0.02 { "almost none".into() } else { format!("{}%", share(w.keeps)) })));
    }
    if out.is_empty() {
        out.push(row("Make it stronger", "Thicker, shorter, or of a material that takes more heat.".into()));
    }
    out
}

fn rest(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, of: &Asked, w: &Warmth) {
    let b = frame.build;
    let Some(m) = b.analysis.as_ref() else { return };
    let Some(index) = m.loads.iter().position(|c| c.name == of.case) else { return };
    let found = b.strength.iter().find(|s| s.part == of.part && s.case == of.case);
    let Ask::Hot(by) = &of.ask else { return };
    ui.add_space(9.);
    if section(ui, t, "Assumptions", sim.assume_open) {
        sim.assume_open = !sim.assume_open;
    }
    reveal(ui, "assumptions", sim.assume_open, |ui| {
        let to = match by {
            WarmedBy::Even(_) => ("Temperature", format!("{}, all of it", degrees(w.now.at))),
            WarmedBy::Case(_) => ("Temperature", format!("Up to {}", degrees(w.now.at))),
        };
        let mut facts = vec![(icons::THERMOMETER, to.0, to.1)];
        if let WarmedBy::Case(c) = by
            && let Some(s) = m.heat.iter().find(|h| h.case == *c).map(|h| &h.setup)
        {
            let watts: f64 = s.sources.iter().map(|x| x.watts).sum();
            if watts > 0. {
                facts.push((icons::FLAME, "Warmed by", format!("{} W", figures(watts))));
            }
        }
        facts.push((icons::THERMOMETER, "Made and fitted at", degrees(ROOM)));
        let mut also = strength::Also { facts, ..Default::default() };
        also.cell = Some(Cell::new(figures(w.takes)).unit("MPa").icon(icons::FLAME).sub(if w.now.at < ROOM { "Strength when cold" } else { "Strength when hot" }));
        also.counts.push(if w.now.at < ROOM { "Shrinking as it cools" } else { "Growing as it warms" }.into());
        if w.keeps < 0.995 {
            also.counts.push("Softening".into());
        }
        strength::assumptions(ui, t, sim, b, index, of.part, found, also);
        ui.add_space(14.);
    });
    strength::solver(ui, t, sim, b, of.part, &[("Method", "Thermal stress FEA")]);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARM: &str = "design d \"d\"\nprinter { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }\npart arm {\n  plate = box(32, 6, h: 60)\n  arm = add box(14, 8, h: 80) on plate.side(+y) at {x: 0, z: 40}\n}\nfixed arm.plate.side(-y)\nload 10 N on arm.arm.top toward -z\n";

    fn told(src: &str) -> (Build, Arc<Told>) {
        let b = crate::real::build(src, std::path::Path::new("design.weave"));
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let a = study::of_check(&b, 0).expect(&b.checks[0].detail);
        let f = study::field(&b, src, None, &a).unwrap();
        (b, f.told.clone().unwrap())
    }

    #[test]
    fn as_hot_as_it_is_said_to_take_is_just_what_the_check_passes_at() {
        let (_, t) = told(&format!("{ARM}check heat_safety(arm, at: 55 degC) >= 2\n"));
        let w = t.warmth.as_ref().unwrap();
        let (Some(Reach::To(strong)), Some(Reach::To(stiff))) = (reach(&w.all, used, 50.), reach(&w.all, bend, 3.)) else { panic!("{:?}", w.now) };
        assert!(strong > 55. && stiff > 23., "{strong} {stiff}");
        // To the degree: a little cooler it passes, and a little hotter it does not.
        for (kind, at) in [("heat_safety(arm, at: {} degC) >= 2", strong), ("heat_deflection(arm, at: {} degC) <= 3 mm", stiff)] {
            let passes = |t: f64| {
                let b = crate::real::build(&format!("{ARM}check {}\n", kind.replace("{}", &format!("{t:.2}"))), std::path::Path::new("design.weave"));
                b.checks[0].pass
            };
            assert_eq!((passes(at - 1.), passes(at + 1.)), (Some(true), Some(false)), "{kind} {at}");
        }
    }

    #[test]
    fn what_to_do_follows_from_what_is_wrong() {
        let names = |w: &Warmth, m: Limits| fix(w, m).into_iter().map(|r| r.name).collect::<Vec<_>>();
        // Its load bends it too far at any temperature: only more of it helps.
        let (_, t) = told(&format!("{ARM}check heat_deflection(arm, at: 40 degC) <= 0.5 mm\n"));
        let w = t.warmth.as_ref().unwrap();
        assert_eq!(names(w, Limits { bend: Some(0.5), ..Default::default() }), ["Make it thicker"]);
        // Held at both ends with nothing on it, all there is in it comes from it growing.
        let strap = "design d \"d\"\nprinter { nozzle: 0.4 mm, layer: 0.2 mm }\npart strap material aluminium { bar = box(120, 20, h: 5) }\nfixed strap.bar.side(-x), strap.bar.side(+x)\ncheck heat_safety(strap, at: 120 degC) >= 2\n";
        let (_, t) = told(strap);
        let w = t.warmth.as_ref().unwrap();
        let all = names(w, Limits { used: Some(0.5 * w.now.used), ..Default::default() });
        assert_eq!(all, ["Let it move", "Keep it cooler"]);
        assert!(w.all[0].used < 1e-3 && w.keeps == 1.);
    }

    #[test]
    fn the_temperature_it_takes_is_never_said_as_more_than_it_is() {
        let s = |at: f64, used: f64| State { at, used, stress: 0., bend: 0. };
        let all = [s(23., 10.), s(43., 30.), s(63., 70.)];
        assert_eq!(reach(&all, used, 50.), Some(Reach::To(53.)));
        assert_eq!((reach(&all, used, 5.), reach(&all, used, 90.), reach(&[], used, 1.)), (Some(Reach::Never), Some(Reach::Past(63.)), None));
        assert_eq!((down(53.99), degrees(-20.)), ("53 °C".into(), "−20 °C".into()));
    }
}
