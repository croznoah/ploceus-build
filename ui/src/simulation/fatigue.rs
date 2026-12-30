//! What a part's page has only for a load that comes and goes: how often it is to, as cards to pick
//! from, and for the one picked how long the part lasts, where it cracks first, how much it could
//! take instead, and what that assumes.
use super::answers::{self, Answer, figures};
use super::panel::*;
use super::strength;
use super::tested::{self, Bar, How, Pick, Row, Tested};
use super::vibration::{self, List, Shown};
use super::*;
use crate::cells::Cell;
use field::{Lasting, Metric};
use std::sync::Arc;

pub(super) const LASTS: &str = "How long it lasts";
pub(super) const TAKES: &str = "Load it can take";
/// What is known of it ends here.
const MOST_TIMES: f64 = 1e8;

/// What the page listed last: it stays up until another card's is there.
#[derive(Clone, Default)]
pub(super) struct Tired {
    part: &'static str,
    of: Option<Lasting>,
    lists: Vec<Shown>,
}

fn cards(p: &Tested) -> Vec<Row> {
    p.blocks.iter().filter(|x| x.title == tested::REPEATS).flat_map(|x| x.rows.clone()).map(|r| Row { name: tested::whole_figures(&r.name), ..r }).collect()
}

/// The check the page is about: the card picked, or the first (the worst one).
fn picked(sim: &Sim, cards: &[Row]) -> Option<usize> {
    let all = || cards.iter().filter_map(|r| if let Pick::Check(i) = r.pick { Some(i) } else { None });
    sim.subject.filter(|i| all().any(|j| j == *i)).or_else(|| all().next())
}

/// What the colours are to come from.
pub(super) fn source(sim: &Sim, b: &Build, reads: &[Read], p: &Tested) -> Option<Source> {
    let i = picked(sim, &cards(p))?;
    answers::lasts(b, i, &reads[i]).map(Source::Wear)
}

/// "50,000 times", "2 million times".
pub(super) fn times(n: f64) -> String {
    match n {
        n if n >= 1e6 => format!("{} million times", figures(n / 1e6)),
        n if n.round() == 1. => "1 time".into(),
        // (To the time only where it is a round number, or few.)
        n if n.round() % 100. == 0. || n < 100. => format!("{} times", figures(n.round())),
        n => format!("{} times", figures(n)),
    }
}

/// How often it takes its load before it breaks: "it lasts about 14.3 thousand cycles". `None`: more
/// often than is known.
fn life(detail: &str) -> Option<Option<f64>> {
    if detail.contains("it breaks the first time") || detail.contains("breaks on the first cycle") {
        return Some(Some(0.));
    }
    let said = detail.split_once("it lasts ")?.1;
    if said.starts_with("over ") {
        return Some(None);
    }
    answers::cycles(said.strip_prefix("about ")?).map(|n| Some(n.0))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn page(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, p: &Tested, a: &Answer) {
    let b = frame.build;
    let cards = cards(p);
    let mut on = picked(sim, &cards);
    let mut ready = sim.study.result.as_ref().is_some_and(|f| f.worn()) && matches!(&sim.source, Some(Source::Wear(l)) if l.part == p.part) && !sim.spots.is_empty();
    let asked = if ready { sim.wants_card.take() } else { None };
    if let Some(i) = parts::load_cards(ui, t, &cards, on.map(Pick::Check)).and_then(|p| if let Pick::Check(i) = p { Some(i) } else { None }).or(asked)
        && on != Some(i)
    {
        (sim.subject, on) = (Some(i), Some(i));
        if let Some(l) = answers::lasts(b, i, &frame.reads[i]) {
            let to = Source::Wear(l);
            // (Of the same load it is the same solve, read another way.)
            if !sim.source.as_ref().is_some_and(|s| s.alike(&to)) {
                sim.switch(to, widgets::now(ui));
            }
        }
        (sim.selected, sim.fault, sim.sample) = (None, None, None);
        ready = false;
        ui.ctx().request_repaint();
    }
    if let Some(e) = &sim.study.error {
        ui.add_space(6.);
        amber(ui, t, e);
        ui.add_space(8.);
    }
    let l = on.and_then(|i| answers::lasts(b, i, &frame.reads[i]));
    // (One that has no answer says so on its card.)
    let nothing = l.is_none() || sim.study.error.is_some();
    if (ready && l.as_ref().is_some_and(|l| matches!(&sim.source, Some(Source::Wear(x)) if x == l))) || nothing {
        let (lists, chart) = match (on, &l) {
            (Some(i), Some(l)) => lists(sim, frame, &cards, i, l),
            _ => (vec![], None),
        };
        let same = sim.tired.part == p.part;
        vibration::put(&mut sim.tired.lists, lists, chart, same);
        (sim.tired.part, sim.tired.of) = (p.part, l);
    }
    let tired = sim.tired.clone();
    if tired.part != p.part {
        let r = parts::boxed(ui, t, parts::PLACE);
        widgets::spinner(ui, r.left_center() + vec2(19., 0.), 13., t.muted);
        ui.painter().text(r.left_center() + vec2(33., 0.), Align2::LEFT_CENTER, "Working out how long it lasts…", sans(13., 500), t.text2);
        ui.add_space(8.);
        return;
    }
    vibration::shown(ui, t, sim, p.part, &tired.lists);
    for (n, x) in p.blocks.iter().filter(|x| x.title != tested::REPEATS).enumerate() {
        parts::block(ui, t, sim, frame, a, x, n == 0 && cards.is_empty());
    }
    if let (Some(l), Some(i)) = (&tired.of, on) {
        rest(ui, t, sim, frame, l, i);
    }
}

/// What goes under the cards for the one that is picked.
fn lists(sim: &Sim, frame: &Frame<'_>, cards: &[Row], i: usize, l: &Lasting) -> (Vec<List>, Option<Plot>) {
    let b = frame.build;
    let detail = &b.checks[i].detail;
    let mut out = vec![];
    let need = need(frame, i);
    let card = cards.iter().find(|r| r.pick == Pick::Check(i));
    let fails = card.is_some_and(|c| c.how == How::Fails);
    if let Some(n) = life(detail) {
        let (name, value, how) = match n {
            None => ("Lasts", format!("Over {}", times(MOST_TIMES)), How::Plain),
            Some(n) if n < 1. => ("Breaks", "The first time".into(), How::Fails),
            Some(n) => ("Breaks after", format!("About {}", times(n)), if n < l.cycles { How::Fails } else { How::Plain }),
        };
        let row = Row::plain(name, value, how);
        out.push(List { title: LASTS, most: None, rows: vec![row], first: 1 });
    }
    if let Some(f) = &sim.study.result {
        // (How much of what it takes that often each place gets.)
        let most = 100. / need;
        let found: Vec<f64> = f.places_of(Metric::Wear).iter().map(|p| p.value as f64).collect();
        let scale = found.iter().copied().fold(most, f64::max) * 1.18;
        let row = |(k, (s, &v)): (usize, (&answers::Spot, &f64))| Row { bar: Some(Bar { has: v, need: Some(most), less: true, scale, ratio: false }), pick: Pick::Spot(k), ..Row::plain(&s.name, s.value.clone(), tested::against(v, most, v <= most)) };
        let rows: Vec<Row> = sim.spots.iter().zip(&found).enumerate().map(row).collect();
        out.push(List { title: vibration::STRESSED, most: Some(format!("At most {}% of its limit", figures(most))), first: rows.len(), rows });
    }
    let takes = Takes::of(b, i, l, need, sim.study.result.as_ref());
    if fails {
        let rows = fix(b, l, detail, takes.as_ref());
        out.push(List { title: vibration::FIX, most: None, first: rows.len(), rows });
    }
    (out, takes.map(|x| x.plot(l, card.map_or(How::Plain, |c| c.how))))
}

/// How many times over a check asks it to hold.
fn need(frame: &Frame<'_>, i: usize) -> f64 {
    answers::reading(&frame.build.checks[i], &frame.reads[i]).filter(|r| !r.less && r.limit.0 > 0.).map_or(1., |r| r.limit.0)
}

fn fix(b: &Build, l: &Lasting, detail: &str, takes: Option<&Takes>) -> Vec<Row> {
    let row = |name: &str, words: String| Row::plain(name, String::new(), How::ToFix).under(words);
    let mut all = vec![];
    // "fix: make `arm` about 1.38× deeper in the direction it bends near …"
    let deeper = detail.split_once("fix: make ").and_then(|x| x.1.split_once(" about ")).and_then(|x| x.1.split_once('×')).and_then(|x| x.0.parse::<f64>().ok());
    // (One that breaks at once has no such figure: the stress goes as one over the depth squared.)
    let deeper = deeper.filter(|k| *k > 1. && *k < 20.).or_else(|| takes.map(|x| (x.stress / x.stress(l.cycles, x.need)).sqrt()).filter(|k| *k > 1.));
    if let Some(k) = deeper {
        all.push(row("Make it thicker", format!("About {}× as thick the way it bends. A shorter reach or a rib helps too.", figures((k * 20.).ceil() / 20.))));
    }
    if detail.contains("the step's corner near") {
        let at = l.at.and_then(|at| answers::feature_at(b.part(l.part)?, at)).map_or("Cracks start there first.".into(), |n| format!("Cracks start there first, by the {}.", answers::lower(&n)));
        all.push(Row { pick: Pick::Spot(0), ..row("Round the inside corner", at) });
    }
    if let Some(x) = takes.map(|x| x.load(l.cycles)).filter(|x| *x > 0.) {
        let x = takes.map_or(String::new(), |t| if t.now.1 == "%" { format!("{} of its load", t.say(down(x))) } else { t.say(down(x)) });
        all.push(row("Load it less", format!("It can take {x}, {}.", times(l.cycles))));
    }
    if all.is_empty() {
        all.push(row("Make it stronger", "Thicker, shorter, or of a tougher material.".into()));
    }
    all
}

/// To two figures, and no more than it is.
fn down(x: f64) -> f64 {
    let k = 10f64.powf(x.log10().floor() - 1.);
    (x / k + 1e-9).floor() * k
}

/// How much of its load a part takes for how many times: what the check worked out for one number of
/// them, on along what the material takes.
struct Takes {
    model: Arc<ploceus_eval::Model>,
    part: &'static str,
    case: String,
    reversed: bool,
    need: f64,
    /// How strong it is the way it is stressed there, of its strength along the layers.
    holds: f64,
    /// The highest stress of its load now, MPa.
    stress: f64,
    /// That load, and its unit (without one: a share of all there is on it, %).
    now: (f64, &'static str),
}

impl Takes {
    fn of(b: &Build, i: usize, l: &Lasting, need: f64, solved: Option<&field::Field>) -> Option<Takes> {
        let model = b.analysis.clone()?;
        let detail = &b.checks[i].detail;
        let e = ploceus_eval::sim::fea::endurance(&model, l.part, &l.case, l.cycles, l.reversed)?;
        // "… allows over the 45 MPa it gets …": as it would be were it fully reversed, or the highest
        // of each load, where the material counts by that.
        let (stress, holds) = match detail.split_once(" it gets;")?.0.rsplit_once(" allows over the ")?.1.strip_suffix(" MPa") {
            Some(gets) => {
                let gets: f64 = gets.parse().ok()?;
                let holds = 100. / l.says * gets / e.swing;
                (if l.reversed || e.peak { gets } else { 2. * gets / (1. + e.swing / e.breaks) }, holds)
            }
            // (It breaks the first time: "the step's corner … takes 140 MPa at its peak".)
            None => {
                let peak = detail.split_once("the step's corner near ").and_then(|x| x.1.split_once(" takes ")?.1.split(' ').next()?.parse().ok());
                (peak.or_else(|| Some(answers::strength_of(b, l.part, &l.case)?.stress))?, solved?.holds_at_worst()?)
            }
        };
        if !(stress > 0. && stress.is_finite() && holds.is_finite() && holds > 0.) {
            return None;
        }
        // (One load can be said as what it is. Of several, or with its own weight, all of them go up.)
        let case = model.loads.iter().find(|c| c.name == l.case)?;
        let on: Vec<_> = case.loads.iter().filter(|x| x.part == l.part && !x.of_height).collect();
        let now = match &on[..] {
            [one] if case.gravity.is_none() => answers::quantity(&answers::amount(one)).and_then(|(n, unit)| Some((n, *["N", "kN", "kg", "g", "MPa", "kPa", "bar", "N·m", "N·mm"].iter().find(|u| **u == unit)?))),
            _ => None,
        };
        Some(Takes { part: l.part, case: l.case.clone(), reversed: l.reversed, need, holds, stress, now: now.filter(|n| n.0 > 0.).unwrap_or((100., "%")), model })
    }
    /// The highest stress it takes that many times, MPa.
    fn stress(&self, times: f64, need: f64) -> f64 {
        let Some(e) = ploceus_eval::sim::fea::endurance(&self.model, self.part, &self.case, times, self.reversed) else { return 0. };
        let (swing, breaks) = (e.swing * self.holds, e.breaks * self.holds);
        (if self.reversed || e.peak { swing } else { 2. * swing / (1. + swing / breaks) }).min(breaks) / need
    }
    fn load(&self, times: f64) -> f64 {
        self.now.0 * self.stress(times, self.need) / self.stress
    }
    fn say(&self, x: f64) -> String {
        say(x, self.now.1)
    }
    fn plot(&self, l: &Lasting, how: How) -> Plot {
        let last = MOST_TIMES.max(l.cycles * 10.);
        let steps = 64;
        let points: Vec<(f32, f32)> = (0..=steps).map(|k| last.powf(k as f64 / steps as f64)).map(|n| (n as f32, self.load(n) as f32)).collect();
        let unit = self.now.1;
        let now = if unit == "%" { "Load now".into() } else { format!("Load now, {}", self.say(self.now.0)) };
        Plot {
            title: TAKES,
            head: (self.need != 1.).then(|| format!("{TAKES} at {}×", figures(self.need))),
            points,
            log: true,
            from: 0.,
            band: None,
            line: Some((self.now.0 as f32, now)),
            judged: true,
            above: true,
            mark: l.cycles as f32,
            did: Some(how),
            said: Arc::new(move |n, x| format!("{}, {}", say(x as f64, unit), times(near(n as f64)))),
            ends: [times(1.), times(last)],
        }
    }
}

fn say(x: f64, unit: &str) -> String {
    if unit == "%" { format!("{}%", figures(x)) } else { format!("{} {unit}", figures(x)) }
}

/// To three figures: a place on a curve is no closer than that.
fn near(n: f64) -> f64 {
    let k = 10f64.powf((n.max(1.).log10()).floor() - 2.);
    (n / k).round() * k
}

fn rest(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, l: &Lasting, i: usize) {
    let b = frame.build;
    let Some(index) = b.analysis.as_ref().and_then(|m| m.loads.iter().position(|c| c.name == l.case)) else { return };
    let found = b.strength.iter().find(|s| s.part == l.part && s.case == l.case);
    ui.add_space(9.);
    if section(ui, t, "Assumptions", sim.assume_open) {
        sim.assume_open = !sim.assume_open;
    }
    reveal(ui, "assumptions", sim.assume_open, |ui| {
        let mut also = strength::Also {
            facts: vec![(icons::FATIGUE, "Comes and goes", times(l.cycles)), (icons::MOVE_HORIZONTAL, "Each time", if l.reversed { "One way, then the other" } else { "On, then off" }.into())],
            ..Default::default()
        };
        if let Some(x) = Takes::of(b, i, l, 1., sim.study.result.as_ref()) {
            also.cell = Some(Cell::new(figures(x.stress(l.cycles, 1.))).unit("MPa").icon(icons::FATIGUE).sub("Fatigue limit"));
        }
        if b.checks[i].detail.contains("the step's corner near") {
            also.counts.push("Sharp inside corners".into());
        }
        also.not.push("Scratches and dents".into());
        // (Plastic warms as it flexes: what is printed is that.)
        if !b.makings.iter().any(|m| m.part == l.part) {
            also.not.push("Heating up as it flexes".into());
        }
        strength::assumptions(ui, t, sim, b, index, l.part, found, also);
        ui.add_space(14.);
    });
    strength::solver(ui, t, sim, b, l.part, &[("Method", "Linear static FEA"), ("Life", "Stress-life curve, Goodman")]);
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEVER: &str = "design d \"d\"\nprinter { material: PETG, infill: 100 }\npart lever material PETG {\n  plate = box(32, 6, h: 60)\n  arm = add box(14, 7, h: 90) on plate.side(+y) at {x: 0, z: 40}\n}\nfixed lever.plate.side(-y)\nload 45 N on lever.arm.top toward -z\n";

    fn built(checks: &str) -> (Build, Vec<Read>) {
        let b = crate::real::test(&format!("{LEVER}{checks}"), std::path::Path::new("design.weave"), &[]);
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let reads = b.checks.iter().map(|c| read(c, &b)).collect();
        (b, reads)
    }

    #[test]
    fn the_load_it_takes_agrees_with_the_check() {
        // As much as it is said to take that many times is just what that check then passes at.
        let (b, reads) = built("check fatigue(lever, cycles: 50000) >= 1\ncheck fatigue(lever, cycles: 50000, reversed: true) >= 1\n");
        for i in 0..2 {
            let l = answers::lasts(&b, i, &reads[i]).expect(&b.checks[i].detail);
            let x = Takes::of(&b, i, &l, 1., None).unwrap();
            let load = x.load(50000.);
            assert!(load > 5. && load < 45. && x.now == (45., "N"), "{load} {:?}", x.now);
            let ask = if i == 1 { ", reversed: true" } else { "" };
            // (Asked for less, as right at its limit a solve cannot tell.)
            let src = format!("{}check fatigue(lever, cycles: 50000{ask}) >= 0.5\n", LEVER.replace("45 N", &format!("{load:.2} N")));
            let again = crate::real::test(&src, std::path::Path::new("design.weave"), &[]);
            let f: f64 = read(&again.checks[0], &again).value.unwrap().parse().unwrap();
            assert!((f - 1.).abs() < 0.03, "{f} at {load} N: {}", again.checks[0].detail);
        }
    }

    #[test]
    fn a_life_is_read_as_the_check_says_it() {
        assert_eq!(life("…; it lasts about 11 cycles, data: x"), Some(Some(11.)));
        assert_eq!(life("…; it lasts about 14.3 thousand cycles, data: x"), Some(Some(14300.)));
        assert_eq!(life("…; it lasts over 10⁸ cycles (beyond the S-N data), data: x"), Some(None));
        assert_eq!(life("…; it breaks the first time, data: x"), Some(Some(0.)));
        assert_eq!((times(50000.), times(2.5e6), times(1.)), ("50,000 times".into(), "2.5 million times".into(), "1 time".into()));
        assert!((down(24.79) - 24.).abs() < 1e-9 && (near(49_870.) - 49_900.).abs() < 1e-6);
    }
}
