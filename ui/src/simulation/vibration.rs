//! What a part's page has only for vibration: what it is held against to pick from, where that one
//! finds it shakes, and under those what that assumes and how it was solved.
use super::answers::{self, Answer, figures};
use super::panel::*;
use super::strength::{self, headed};
use super::study::{self, Asked, Sweep, Told};
use super::tested::{self, Bar, How, Pick, Row, Tested};
use super::*;
use ploceus_eval::loads::LoadKind;
use ploceus_eval::studies::ShakenBy;

/// A box of places under the cards.
#[derive(Clone)]
pub(super) struct List {
    pub title: &'static str,
    /// The most, or least, they may be.
    pub most: Option<String>,
    pub rows: Vec<Row>,
    /// How many of those are there before the rest are asked for.
    pub first: usize,
}

pub(super) const BEND: &str = "Deflection";
pub(super) const FIX: &str = "The fix";

/// A box, or the chart, as the page has it.
#[derive(Clone)]
pub(super) struct Shown {
    list: List,
    chart: Option<Plot>,
    open: bool,
    /// It was not there before.
    fresh: bool,
}

const SPEEDS: &str = "Shakes hardest at";
pub(super) const STRESSED: &str = "Most stressed";
const ORDER: [&str; 41] = [water::OVER, water::OUT, water::STAYS, stability::WHERE, stability::STOPS, stability::GIVES, motion::STEPS, motion::WHERE, motion::CLOSEST, motion::TURNED, motion::HARDEST, fatigue::LASTS, hot::LASTS_TO, flexing::FAR, flexing::HARD, SPEEDS, STRESSED, flexing::STRETCHED, together::GAPS, together::GLUE, fatigue::TAKES, hot::USED, hot::PRESSED, BEND, hot::BENDS, "Deflection by speed", flexing::CURVES[0], flexing::CURVES[1], flexing::CURVES[2], flexing::CURVES[3], flexing::CURVES[4], flexing::CURVES[5], flexing::CURVES[6], heat::HOTTEST, "Coldest", heat::LEAVES, heat::WARMS, heat::COOLS, heat::OVER_TIME, FIX, tested::SUGGESTION];

/// Put what goes under a card in the place of what is there.
pub(super) fn put(there: &mut Vec<Shown>, lists: Vec<List>, chart: Option<Plot>, part: bool) {
    if !part {
        there.clear();
    }
    let chart = chart.map(|s| (List { title: s.title, most: None, rows: vec![], first: 0 }, Some(s)));
    let mut new: Vec<_> = lists.into_iter().map(|l| (l, None)).chain(chart).collect();
    for s in there.iter_mut() {
        let own = new.iter().position(|n| n.0.title == s.list.title).map(|i| new.swap_remove(i));
        (s.open, s.fresh) = (own.is_some(), false);
        if let Some((list, chart)) = own {
            (s.list, s.chart) = (list, chart);
        }
    }
    there.extend(new.into_iter().map(|(list, chart)| Shown { list, chart, open: true, fresh: part }));
    there.sort_by_key(|s| ORDER.iter().position(|t| *t == s.list.title));
}

/// What the page listed last: it stays up until another card's is there.
#[derive(Clone, Default)]
pub(super) struct Shook {
    part: &'static str,
    of: Option<Asked>,
    /// In the order they go in. Those of other cards stay, shut, to shrink out of the page.
    lists: Vec<Shown>,
    facts: Vec<(String, String)>,
}

/// The speeds a check found the part to ring at, slowest first, as it says them.
fn ways(detail: &str) -> Vec<f64> {
    let Some((_, all)) = detail.split_once("slowest ways to ring: ") else { return vec![] };
    all.split(" Hz").next().unwrap_or_default().split(", ").filter_map(|x| x.trim().parse().ok()).filter(|x| *x > 0.).collect()
}

/// Whether what is given as a speed is in turns a minute.
fn turns(text: &str) -> bool {
    text.contains("rpm")
}

fn speed(hz: f64, rpm: bool) -> String {
    if rpm { format!("{} rpm", figures((60. * hz).round())) } else { format!("{} Hz", figures(hz)) }
}

/// The card the page is about: the one picked, or the one its colours are of.
fn picked(sim: &Sim, b: &Build, cards: &[Row]) -> Option<usize> {
    let all = || cards.iter().filter_map(|r| if let Pick::Check(i) = r.pick { Some(i) } else { None });
    let shown = |i: &usize| matches!(&sim.source, Some(Source::Study(a)) if study::of_check(b, *i).as_ref() == Some(a));
    sim.subject.filter(|i| all().any(|j| j == *i)).or_else(|| all().find(shown)).or_else(|| all().next())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn page(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, p: &Tested, a: &Answer, mut told: Option<&Told>) {
    let b = frame.build;
    let cards: Vec<Row> = p.blocks.iter().filter(|x| x.title == tested::SHAKES).flat_map(|x| x.rows.clone()).map(|r| Row { name: tested::whole_figures(&r.name), ..r }).collect();
    let on = picked(sim, b, &cards);
    let rings = on.map(|i| parts::Rings {
        at: ways(&b.checks[i].detail),
        need: answers::reading(&b.checks[i], &frame.reads[i]).filter(|r| r.name == "natural_frequency" && r.limit.0 > 0.).map(|r| (if r.limit.1 == "rpm" { r.limit.0 / 60. } else { r.limit.0 }, r.less)),
    });
    if !cards.is_empty()
        && let Some(i) = parts::ring_cards(ui, t, &cards, on.map(Pick::Check), rings.as_ref().filter(|r| r.at.len() > 1)).and_then(|p| if let Pick::Check(i) = p { Some(i) } else { None }).or_else(|| if told.is_some() { sim.wants_card.take() } else { None })
        && on != Some(i)
        && let Some(asks) = study::of_check(b, i)
    {
        sim.pick_check(i, asks, widgets::now(ui));
        // (What is there stays until the other is.)
        told = None;
        ui.ctx().request_repaint();
    }
    let asked = match &sim.source {
        Some(Source::Study(x)) if x.part == p.part => Some(x.clone()),
        _ => None,
    };
    if asked.is_some() && refused(ui, t, sim) {
        return;
    }
    if let (Some(f), Some(asked)) = (told, asked) {
        // (As its card has them, in the view too.)
        let rpm = on.is_some_and(|i| turns(&b.checks[i].text));
        for (s, hz) in sim.spots.iter_mut().zip(&f.speeds) {
            s.value = speed(*hz, rpm);
        }
        let new = lists(sim, frame, p, on, &asked, f);
        let same = sim.shook.part == p.part;
        let most = bend_check(frame, on).map(|r| r.limit.0 as f32);
        put(&mut sim.shook.lists, new, f.sweep.clone().map(|s| sweep(&Sweep { most, ..s })), same);
        (sim.shook.part, sim.shook.of, sim.shook.facts) = (p.part, Some(asked), f.facts.clone());
    }
    let shook = sim.shook.clone();
    if shook.part != p.part {
        let r = parts::boxed(ui, t, parts::PLACE);
        widgets::spinner(ui, r.left_center() + vec2(19., 0.), 13., t.muted);
        ui.painter().text(r.left_center() + vec2(33., 0.), Align2::LEFT_CENTER, "Working out how it shakes…", sans(13., 500), t.text2);
        ui.add_space(8.);
        return;
    }
    shown(ui, t, sim, p.part, &shook.lists);
    for (n, x) in p.blocks.iter().filter(|x| !matches!(x.title.as_str(), tested::SHAKES | tested::SHAKEN_BEND)).enumerate() {
        parts::block(ui, t, sim, frame, a, x, n == 0 && cards.is_empty());
    }
    if let Some(of) = &shook.of {
        rest(ui, t, sim, b, of, &shook.facts);
    }
}

/// The boxes under the cards, each growing in or shrinking out as the card picked has it.
pub(super) fn shown(ui: &mut Ui, t: &Theme, sim: &mut Sim, part: &str, all: &[Shown]) {
    for l in all {
        grow(ui, (part, l.list.title), l.open, l.fresh, |ui| match &l.chart {
            Some(s) => {
                plot(ui, t, s);
                ui.add_space(8.);
            }
            None => list(ui, t, sim, &l.list, all, l.open),
        });
    }
}

fn list(ui: &mut Ui, t: &Theme, sim: &mut Sim, l: &List, all: &[Shown], open: bool) {
    headed(ui, t, l.title, l.most.clone());
    let some = if sim.all_shown { &l.rows[..] } else { &l.rows[..l.first.min(l.rows.len())] };
    let moves = sim.metric == field::Metric::Displacement;
    // (The place to fix may be one that is listed already: that is the one marked.)
    let twice = l.title == FIX && all.iter().filter(|o| o.open).map(|o| &o.list).any(|o| o.title != FIX && o.title != BEND && o.rows.iter().any(|r| r.pick == Pick::Spot(sim.spot)));
    let lit = some.iter().position(|r| r.pick == Pick::Spot(sim.spot)).filter(|_| sim.on_spot() && open && moves == (l.title == BEND) && !twice);
    if let Some((n, go)) = parts::spot_list(ui, t, some, l.title, lit)
        && let Pick::Spot(i) = some[n].pick
        && open
    {
        if l.title == BEND {
            (sim.fault, sim.selected, sim.sample) = (None, None, None);
            (sim.metric, sim.look) = (field::Metric::Displacement, Some(go));
        } else {
            parts::show_spot(sim, i, go);
        }
    }
    let more = l.rows.len() - some.len();
    let hid = l.rows.len().saturating_sub(l.first);
    grow(ui, (l.title, "more"), more > 0, false, |ui| {
        if link(ui, t, &format!("Show {hid} more")) && open {
            sim.all_shown = true;
        }
        ui.add_space(6.);
    });
}

/// What goes under the cards for the one that is picked.
fn lists(sim: &Sim, frame: &Frame<'_>, p: &Tested, on: Option<usize>, asked: &Asked, f: &Told) -> Vec<List> {
    let b = frame.build;
    let mut out = match &asked.ask {
        Ask::Rings(by) => vec![speeds(sim, frame, on, *by, f)],
        _ => shaken(sim, frame, on, f),
    };
    let row = on.and_then(|i| p.rows().find(|r| r.pick == Pick::Check(i)));
    if row.is_some_and(Row::fails) {
        out.extend(fix(b, p, on, asked, f).map(|r| List { title: FIX, most: None, rows: vec![r], first: 1 }));
    } else if p.how != How::Fails
        && !p.rows().any(|r| matches!(r.pick, Pick::Check(i) if answers::measure(&b.checks[i].text) == Some("resonance_gap")))
        && let Some((_, at)) = f.facts.iter().find(|x| x.0 == "Keep motors out of")
        // (No motor or fan turns faster than this.)
        && f.speeds.first().is_some_and(|hz| 60. * hz * 0.75 < 30_000.)
    {
        out.push(List { title: tested::SUGGESTION, most: None, rows: vec![Row::plain("Avoid motors at", at.clone(), How::Plain)], first: 1 });
    }
    out
}

/// The speeds a part shakes hardest at, against what the picked card asks of them.
fn speeds(sim: &Sim, frame: &Frame<'_>, on: Option<usize>, by: Option<f64>, f: &Told) -> List {
    let read = on.and_then(|i| answers::reading(&frame.build.checks[i], &frame.reads[i]));
    let rpm = on.is_some_and(|i| turns(&frame.build.checks[i].text));
    let (mut most, mut how): (Option<String>, Box<dyn Fn(usize, f64) -> How>) = (None, Box::new(|_, _| How::Plain));
    match (read, by) {
        (Some(r), Some(at)) if r.name == "resonance_gap" && !r.less => {
            let need = r.limit.0 / 100.;
            let ends = [1. - need, 1. + need].map(|k| (at * k).max(0.));
            most = Some(format!("Outside {}–{}", speed(ends[0], rpm).trim_end_matches(" rpm").trim_end_matches(" Hz"), speed(ends[1], rpm)));
            how = Box::new(move |_, hz| {
                let gap = (hz / at - 1.).abs();
                tested::against(gap, need, gap >= need)
            });
        }
        (Some(r), _) if r.name == "natural_frequency" => {
            let need = if r.limit.1 == "rpm" { r.limit.0 / 60. } else { r.limit.0 };
            let less = r.less;
            most = Some(format!("{} {}", if less { "At most" } else { "At least" }, answers::shown(&r.limit)));
            // (Only the slowest is to be under a limit.)
            how = Box::new(move |i, hz| if less && i > 0 { How::Plain } else { tested::against(hz, need, if less { hz <= need } else { hz >= need }) });
        }
        _ => {}
    }
    let rows: Vec<Row> = f.speeds.iter().zip(&sim.spots).enumerate().map(|(i, (hz, s))| Row { pick: Pick::Spot(i), ..Row::plain(&s.name, speed(*hz, rpm), how(i, *hz)) }).collect();
    let bad = rows.iter().rposition(|r| r.how == How::Fails).map_or(0, |i| i + 1);
    List { title: SPEEDS, most, first: bad.max(3), rows }
}

/// Where shaking stresses the part most, and how far it moves it.
/// The check of how far the part goes, shaken as the picked card has it.
fn bend_check<'a>(frame: &'a Frame<'_>, on: Option<usize>) -> Option<answers::Reading<'a>> {
    let i = tested::shaken_bend(frame.build, on?)?;
    answers::reading(&frame.build.checks[i], &frame.reads[i]).filter(|r| r.less && r.limit.1 == "mm")
}

fn shaken(sim: &Sim, frame: &Frame<'_>, on: Option<usize>, f: &Told) -> Vec<List> {
    let b = frame.build;
    let read = |i: usize| answers::reading(&b.checks[i], &frame.reads[i]);
    let Some(field) = &sim.study.result else { return vec![] };
    let limit = on.and_then(read).filter(|r| r.name == "shake_safety" && !r.less && r.limit.0 > 0.).map(|r| 100. / r.limit.0);
    let found: Vec<f64> = field.places_of(field::Metric::Used).iter().map(|p| p.value as f64).collect();
    let scale = found.iter().copied().fold(limit.unwrap_or(0.), f64::max) * 1.18;
    let row = |(i, (s, &v)): (usize, (&answers::Spot, &f64))| {
        let bar = limit.map(|l| Bar { has: v, need: Some(l), less: true, scale, ratio: false });
        Row { bar, pick: Pick::Spot(i), ..Row::plain(&s.name, s.value.clone(), limit.map_or(How::Plain, |l| tested::against(v, l, v <= l))) }
    };
    let rows: Vec<Row> = sim.spots.iter().zip(&found).enumerate().map(row).collect();
    let most = limit.map_or("Of its strength".into(), |l| format!("At most {}% of its strength", figures(l)));
    let mut out = vec![List { title: STRESSED, most: Some(most), first: rows.len(), rows }];
    let bend = bend_check(frame, on);
    let mm = bend.as_ref().map(|r| r.value.0).or_else(|| f.stats.first().map(|s| s.value as f64));
    if let Some(mm) = mm {
        let most = bend.map(|r| r.limit.0);
        let name = if sim.farthest.is_empty() { "Farthest point" } else { &sim.farthest };
        let how = most.map_or(How::Plain, |m| tested::against(mm, m, mm <= m));
        let bar = most.filter(|m| *m > 0.).map(|m| Bar::against(mm, m, true, false));
        let row = Row { bar, pick: Pick::Spot(sim.spot), ..Row::plain(name, format!("{} mm", figures(mm)), how) };
        out.push(List { title: BEND, most: most.map(|m| format!("At most {} mm", figures(m))), rows: vec![row], first: 1 });
    }
    out
}

/// How many times as thick the build says a part is to be where it bends, as it says it.
fn thicker(detail: &str) -> Option<&str> {
    let (before, _) = detail.split_once("× as thick")?;
    before.rsplit(' ').next().filter(|n| n.parse::<f64>().is_ok_and(|n| n > 1.))
}

/// What to do about the card that is picked.
fn fix(b: &Build, p: &Tested, on: Option<usize>, asked: &Asked, f: &Told) -> Option<Row> {
    let less = |i: usize| answers::limit(&b.checks[i].text).is_some_and(|l| l.0);
    if let Ask::Rings(_) = asked.ask {
        // (Slower, or nearer to what shakes it, is not a matter of making it stiffer.)
        if on.is_some_and(less) {
            return None;
        }
        // Enough for each of its speeds that fail.
        let all = p.rows().filter(|r| r.how == How::Fails).filter_map(|r| if let Pick::Check(i) = r.pick { thicker(&b.checks[i].detail) } else { None });
        let much = all.max_by(|x, y| x.parse::<f64>().unwrap_or(0.).total_cmp(&y.parse().unwrap_or(0.)));
        let words = format!("{} where it bends, or less weight at its far end.", much.map_or("Thicker".into(), |n| format!("About {n}× as thick")));
        let at = f.speeds.len();
        let pick = if f.spots.len() > at { Pick::Spot(at) } else { Pick::None };
        return Some(Row { pick, ..Row::plain("Make it stiffer", String::new(), How::ToFix) }.under(words));
    }
    let pick = if f.spots.is_empty() { Pick::None } else { Pick::Spot(0) };
    Some(Row { pick, ..Row::plain("Make it stiffer, or shake it less", String::new(), How::ToFix) }.under("Thicker where it is most stressed, or rubber feet between it and what shakes it.".into()))
}

// ---------------------------------------------------------------- what it assumes, how it was solved

fn rest(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, of: &Asked, facts: &[(String, String)]) {
    ui.add_space(9.);
    if section(ui, t, "Assumptions", sim.assume_open) {
        sim.assume_open = !sim.assume_open;
    }
    reveal(ui, "assumptions", sim.assume_open, |ui| {
        assumptions(ui, t, sim, b, of, facts);
        ui.add_space(14.);
    });
    let mut how = vec![("Method", if matches!(of.ask, Ask::Rings(_)) { "Modal FEA" } else { "Modal FEA, then shaken" })];
    how.extend(facts.iter().find(|f| f.0 == "Damping").map(|f| ("Damping", f.1.as_str())));
    strength::solver(ui, t, sim, b, of.part, &how);
}

/// A line that only some of the cards have.
fn comes(ui: &mut Ui, t: &Theme, name: &str, value: Option<&str>) {
    let id = ui.scope_id().with(("comes", name));
    if let Some(v) = value {
        ui.data_mut(|d| d.insert_temp(id, v.to_string()));
    }
    let last = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    grow(ui, name, value.is_some(), false, |ui| {
        fact_with(ui, t, Some(icons::VIBRATION), name, &last, 26.);
    });
}

fn assumptions(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, of: &Asked, facts: &[(String, String)]) {
    let rings = matches!(of.ask, Ask::Rings(_));
    let part = of.part;
    let fact_of = |name: &str| facts.iter().find(|f| f.0 == name).map(|f| f.1.as_str());
    for name in ["Shaken by", "Shaken with", "Along", "Worst direction"] {
        comes(ui, t, name, fact_of(name));
    }
    // (One speed is tried a little to each side: what it shakes hardest at is never exact.)
    let tried = match &of.ask {
        Ask::Shakes(s) => match &s.by {
            ShakenBy::Distance(hz, _) | ShakenBy::Acceleration(hz, _) | ShakenBy::Loads(hz) => Some(*hz),
            ShakenBy::Ride(_) => None,
        },
        _ => None,
    };
    let rpm = |hz: f64| figures((60. * hz).round());
    comes(ui, t, "Speeds tried", tried.map(|(from, to)| format!("{}–{} rpm", rpm(from), rpm(to))).as_deref());
    let Some(case) = b.analysis.as_ref().and_then(|m| m.loads.iter().find(|c| c.name == of.case)) else { return };
    let mine: Vec<_> = case.loads.iter().filter(|l| l.part == part && !l.of_height).collect();
    let rides = |l: &ploceus_eval::loads::Load| l.weight && l.kind == LoadKind::Force;
    for (n, l) in mine.iter().enumerate() {
        let place = answers::lower(&answers::place(&l.what, part));
        let label = if rides(l) { "Carries" } else { "Load" };
        // (What only pushes does not change how it shakes by itself.)
        grow(ui, ("load", n), !rings || rides(l), false, |ui| strength::acts(ui, t, sim, (strength::arrow(l), label), &[(&answers::amount(l), true)], &[("on ", false), (&place, true)], viewport::key(part, &l.text)));
    }
    if let Some(v) = fact_of("Its own weight") {
        fact_with(ui, t, Some(icons::WEIGHT), "Its own weight", v, 26.);
    }
    let held: Vec<_> = case.supports.iter().filter(|s| s.part == part).collect();
    for (n, s) in held.iter().enumerate() {
        let label = if held.len() == 1 { "Held by".into() } else { format!("Support {}", n + 1) };
        strength::acts(ui, t, sim, (icons::LOCK, &label), &[], &[(&answers::place(&s.what, part), true)], viewport::key(part, &s.what));
    }
    strength::made(ui, t, b, part);
    ui.add_space(8.);
    let mut not = vec!["What it is fixed to".to_string()];
    if rings && mine.iter().any(|l| !rides(l)) {
        not.push("Loads that only push".into());
    }
    // (Those are taken as stuck to what they rest on.)
    if held.iter().any(|s| s.pushes) {
        not.push("Hopping and rattling".into());
    }
    tags(ui, t, "Not counted", &not);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speed_is_said_as_the_check_has_it() {
        assert_eq!((speed(29.584, false), speed(29.584, true)), ("29.6 Hz".into(), "1,775 rpm".into()));
        assert_eq!(thicker("; fix: make it about 1.82× as stiff (it rings as the square root of that: some 1.22× as thick where it bends"), Some("1.22"));
        assert_eq!(thicker("some 1× as thick"), None);
        assert_eq!(thicker("nothing of that"), None);
    }

    #[test]
    fn the_speeds_it_rings_at_are_read_off_the_check() {
        assert_eq!(ways("rings at 69.2 Hz [its slowest ways to ring: 69.2, 161, 2306.5 Hz; 1200 quadratic tets]"), [69.2, 161., 2306.5]);
        assert_eq!(ways("nothing of that"), [0f64; 0]);
    }

    #[test]
    fn the_curve_turns_red_where_it_crosses_the_limit() {
        let s = |most| sweep(&Sweep { points: vec![(10., 0.), (20., 2.), (30., 0.)], tried: (10., 30.), worst: 20., most });
        let cut = s(Some(1.)).pieces();
        assert_eq!(cut, [(false, vec![(10., 0.), (15., 1.)]), (true, vec![(15., 1.), (20., 2.), (25., 1.)]), (false, vec![(25., 1.), (30., 0.)])]);
        assert_eq!(s(None).pieces().len(), 1);
    }

    #[test]
    fn what_another_card_had_shrinks_out_and_comes_back_in_its_place() {
        let l = |title| List { title, most: None, rows: vec![], first: 0 };
        let mut there = vec![];
        put(&mut there, vec![l(SPEEDS), l(FIX)], None, false);
        put(&mut there, vec![l(STRESSED), l(BEND)], None, true);
        let are = |x: &[Shown]| x.iter().map(|s| (s.list.title, s.open)).collect::<Vec<_>>();
        assert_eq!(are(&there), [(SPEEDS, false), (STRESSED, true), (BEND, true), (FIX, false)]);
        put(&mut there, vec![l(SPEEDS)], None, true);
        assert_eq!(are(&there), [(SPEEDS, true), (STRESSED, false), (BEND, false), (FIX, false)]);
    }
}
