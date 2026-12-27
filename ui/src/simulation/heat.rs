//! What a part's page has only for heat: each thing its heat is held against to pick from, how hot
//! that one gets, and under those what that assumes and how it was solved.
use super::answers::{self, Answer, figures};
use super::panel::*;
use super::strength;
use super::tested::{self, How, Pick, Row, Tested};
use super::vibration::{self, List, Shown};
use super::*;
use crate::cells::{self, Cell};
use crate::model_view::menu;
use ploceus_eval::physics::HeatMap;
use ploceus_eval::studies;
use ploceus_sim::softening;
use std::sync::Arc;
use ploceus_sim::thermal::{Boundary, Joint, Region, ThermalSetup};

pub(super) const HOTTEST: &str = "Hottest";
pub(super) const LEAVES: &str = "How the heat gets out";
pub(super) const WARMS: &str = "Time to warm up";
pub(super) const COOLS: &str = "Time to cool down";
pub(super) const OVER_TIME: &str = "Temperature over time";

/// What the page listed last: it stays up until another card's is there.
#[derive(Clone, Default)]
pub(super) struct Heated {
    part: &'static str,
    lists: Vec<Shown>,
}

fn maps(b: &Build) -> &[HeatMap] {
    b.analysis.as_ref().map(|m| m.heat.as_slice()).unwrap_or_default()
}

/// The heat case a check is of, where else it puts that, and whether it is about time.
pub(super) fn of_check(b: &Build, i: usize) -> Option<(usize, Option<&'static str>, Option<Course>)> {
    let c = &b.checks[i];
    // (One that names no case, with heat only in some, says which was the hottest.)
    let worst = || c.detail.split_once("(load case `").and_then(|x| x.1.split('`').next());
    let case = tested::argument(&c.text, "case").or_else(worst).unwrap_or("main");
    let k = maps(b).iter().position(|m| m.case == case)?;
    let place = tested::argument(&c.text, "in").and_then(softening::environment).map(|e| e.key);
    Some((k, place, answers::over_time(&c.text)))
}

fn cards(p: &Tested) -> Vec<Row> {
    p.blocks.iter().filter(|x| x.title == tested::HEATS).flat_map(|x| x.rows.clone()).map(|r| Row { name: tested::whole_figures(&r.name), ..r }).collect()
}

/// The card the page is about: the one picked, or the first (the worst one).
fn picked(sim: &Sim, cards: &[Row]) -> Option<Pick> {
    let asked = sim.warm.map(Pick::Heat).or(sim.subject.map(Pick::Check));
    asked.filter(|a| cards.iter().any(|r| r.pick == *a)).or_else(|| cards.first().map(|r| r.pick))
}

/// What the colours are to come from.
pub(super) fn source(sim: &Sim, b: &Build, p: &Tested) -> Option<Source> {
    let (k, place, course) = match picked(sim, &cards(p))? {
        Pick::Check(i) => of_check(b, i)?,
        Pick::Heat(k) => (k, None, None),
        _ => return None,
    };
    Some(Source::Heat(maps(b).get(k)?.case.clone(), sim.course.unwrap_or(course).map(|c| (c, p.part)), place))
}

/// The same heat somewhere else: in a sunny window, or a parked car.
pub(super) fn moved(map: &HeatMap, place: &str) -> Result<HeatMap, String> {
    let to = softening::environment(place).ok_or("No such place")?.temp_c;
    let by = to - map.ambient;
    let mut setup = (*map.setup).clone();
    setup.ambient_c = to;
    for x in &mut setup.boundaries {
        if let Boundary::Film { air_c, .. } | Boundary::Still { air_c, .. } = x {
            *air_c += by;
        }
    }
    let mut out = HeatMap { ambient: to, setup: Arc::new(setup), ..map.clone() };
    // (What is held at a temperature stays at that wherever it is. All else is as much above the air.)
    if map.setup.boundaries.iter().any(held) {
        out.result = Arc::new(studies::warming(&out, Course::Warms)?.steady.clone());
        return Ok(out);
    }
    let mut r = (*map.result).clone();
    (r.max_c, r.ambient_c) = (r.max_c + by, to);
    for p in &mut r.parts {
        (p.max_c, p.min_c, p.mean_c) = (p.max_c + by, p.min_c + by, p.mean_c + by);
    }
    r.cavities.iter_mut().for_each(|c| c.temp_c += by);
    r.field.iter_mut().for_each(|c| c.2 += by);
    out.result = Arc::new(r);
    Ok(out)
}

fn held(x: &Boundary) -> bool {
    matches!(x, Boundary::Held { .. } | Boundary::Fixed { .. })
}

/// What a place to use a part in is called.
pub(super) fn place_name(key: &str) -> String {
    match key {
        "car" => "Parked car".into(),
        "heated_bed_abs" => "Heated bed for ABS".into(),
        k => runs::pretty(k),
    }
}

/// How hot a check of whether a part keeps its shape has it, where it softens, and what it may be.
pub(super) fn softens(b: &Build, i: usize) -> Option<(f64, f64, f64)> {
    let c = &b.checks[i];
    // "`case` (PETG, unloaded) at 60 °C on a …: PASS, 20 °C below its glass transition (80 °C)"
    let has: f64 = c.detail.split_once(") at ")?.1.split(' ').next()?.parse().ok()?;
    let verdict = ["PASS, ", "MARGINAL, ", "FAIL, "].iter().find_map(|v| c.detail.split_once(v))?.1;
    let soft: f64 = verdict.split(" °C)").next()?.rsplit('(').next()?.parse().ok()?;
    let spare = tested::argument(&c.text, "margin").and_then(answers::quantity).map_or(10., |q| q.0);
    // (To the tenth, where the build solved it here.)
    let (k, place, _) = of_check(b, i).unwrap_or((usize::MAX, None, None));
    let part = b.checks[i].text.split_once('(').map(|x| x.1.split([',', ')']).next().unwrap_or_default().trim())?;
    let exact = maps(b).get(k).filter(|m| place.is_none() || !m.setup.boundaries.iter().any(held)).and_then(|m| {
        let there = place.and_then(softening::environment).map_or(0., |e| e.temp_c - m.ambient);
        Some(m.result.parts.iter().find(|p| p.name == part)?.max_c + there)
    });
    Some((exact.filter(|t| (t - has).abs() < 1.).unwrap_or(has), soft, soft - spare))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn page(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, p: &Tested, a: &Answer) {
    let b = frame.build;
    let cards = cards(p);
    let mut on = picked(sim, &cards);
    let mut ready = sim.study.result.is_some() && sim.study.of == sim.source && !sim.spots.is_empty();
    // (One with nothing to hold it against says no more than the list under it.)
    let alone = matches!(&cards[..], [one] if one.bar.is_none() && matches!(one.pick, Pick::Heat(_)));
    if !cards.is_empty() && !alone {
        let asked = if ready { sim.wants_card.take().map(Pick::Check) } else { None };
        if let Some(to) = parts::load_cards(ui, t, &cards, on).or(asked)
            && on != Some(to)
        {
            (sim.warm, sim.subject) = match to {
                Pick::Heat(k) => (Some(k), None),
                Pick::Check(i) => (None, Some(i)),
                _ => (None, None),
            };
            sim.course = None;
            if let Some(source) = source(sim, b, p) {
                sim.switch(source, widgets::now(ui));
            }
            on = Some(to);
            ready = false;
            ui.ctx().request_repaint();
        }
    }
    if matches!(sim.source, Some(Source::Heat(..))) {
        ui.add_space(6.);
        when(ui, sim);
    }
    if let Some(e) = &sim.study.error {
        ui.add_space(6.);
        amber(ui, t, e);
        ui.add_space(8.);
    }
    // (Of what nothing warms there is no more to wait for.)
    if ready || sim.source.is_none() || sim.heated.part != p.part && sim.study.error.is_some() {
        let (lists, chart) = lists(sim, frame, p, &cards, on);
        let same = sim.heated.part == p.part;
        vibration::put(&mut sim.heated.lists, lists, chart, same);
        sim.heated.part = p.part;
    }
    let heated = sim.heated.clone();
    if heated.part != p.part {
        let r = parts::boxed(ui, t, parts::PLACE);
        widgets::spinner(ui, r.left_center() + vec2(19., 0.), 13., t.muted);
        ui.painter().text(r.left_center() + vec2(33., 0.), Align2::LEFT_CENTER, "Working out how hot it gets…", sans(13., 500), t.text2);
        ui.add_space(8.);
        return;
    }
    vibration::shown(ui, t, sim, p.part, &heated.lists);
    for (n, x) in p.blocks.iter().filter(|x| x.title != tested::HEATS).enumerate() {
        parts::block(ui, t, sim, frame, a, x, n == 0 && cards.is_empty());
    }
    rest(ui, t, sim, frame, p.part);
}

/// What goes under the cards for the one that is picked, and how its heat goes over time.
fn lists(sim: &Sim, frame: &Frame<'_>, p: &Tested, cards: &[Row], on: Option<Pick>) -> (Vec<List>, Option<Plot>) {
    let b = frame.build;
    let mut out = vec![];
    let card = cards.iter().find(|r| Some(r.pick) == on);
    let check = if let Some(Pick::Check(i)) = on { Some(i) } else { None };
    let kind = check.and_then(|i| answers::measure(&b.checks[i].text)).unwrap_or_default();
    let read = check.and_then(|i| answers::reading(&b.checks[i], &frame.reads[i]));
    let spot = sim.spots.first();
    let field = sim.study.result.as_ref();
    let course = if let Some(Source::Heat(_, Some((c, _)), _)) = &sim.source { Some(*c) } else { None };
    // How hot it gets, against the most it may be.
    let soft = check.filter(|_| kind == "keeps_shape").and_then(|i| softens(b, i));
    // (One that asks how hot it is by then says nothing of how hot it gets in the end.)
    let after = check.filter(|_| kind == "temperature").and_then(|i| answers::quantity(tested::argument(&b.checks[i].text, "after")?)).and_then(|(n, unit)| {
        Some(n * match unit.as_str() {
            "s" => 1.,
            "min" => 60.,
            "h" => 3600.,
            _ => return None,
        })
    });
    let asks = after.is_none();
    let limit = match (&read, soft) {
        (_, Some((.., most))) => Some((most, true)),
        (Some(r), _) if kind == "temperature" => Some((r.limit.0, r.less)),
        _ => None,
    };
    let peak = field.and_then(|f| f.parts.iter().zip(f.places()).find(|(w, _)| w.name == p.part)).map(|(_, p)| p.value as f64);
    let coldest = limit.is_some_and(|l| !l.1);
    let has = match (&read, soft) {
        (_, Some((has, ..))) => Some(has),
        (Some(r), _) if kind == "temperature" && asks => Some(r.value.0),
        _ => peak,
    };
    // (Over time the page is about that.)
    if let Some(has) = has.filter(|_| course.is_none()) {
        let limit = limit.filter(|_| asks);
        let how = limit.map_or(How::Plain, |(l, less)| tested::against(has, l, if less { has <= l } else { has >= l }));
        // (A feature called `b` says less than what it is of.)
        let at = spot.filter(|_| !coldest).and_then(|s| answers::feature_at(b.part(p.part)?, s.at)).filter(|n| n.chars().count() > 2).or(spot.filter(|_| !coldest).map(|_| tested::title(p.part)));
        let row = Row {
            pick: if spot.is_some() && !coldest { Pick::Spot(0) } else { Pick::None },
            ..Row::plain(at.as_deref().unwrap_or("All of it"), degrees(has), how)
        }
        .under(soft.map_or(String::new(), |s| format!("Softens at {}", degrees(s.1))));
        // (What it may be its card has.)
        out.push(List { title: if coldest { "Coldest" } else { HOTTEST }, most: None, rows: vec![row], first: 1 });
    }
    // Where the heat goes, of a check of the air in it.
    if let Some(i) = check.filter(|_| kind == "air_rise" || kind == "airflow") {
        let watts = |after: &str| b.checks[i].detail.split(after).next().filter(|x| x.len() < b.checks[i].detail.len()).and_then(|x| x.trim_end().strip_suffix(" W")?.rsplit(' ').next()?.parse::<f64>().ok());
        let ways = [("Through the walls", watts(" leaves through the walls")), ("With the air", watts(" with the air"))];
        let rows: Vec<Row> = ways.iter().filter_map(|(n, w)| Some(Row::plain(n, format!("{} W", figures((*w)?)), How::Plain))).collect();
        if !rows.is_empty() {
            out.push(List { title: LEAVES, most: None, first: rows.len(), rows });
        }
    }
    let mut chart = None;
    if let (Some(c), Some(told)) = (course, field.and_then(|f| f.told.as_deref())) {
        let mut rows = vec![];
        let timed = card.filter(|_| matches!((kind, c), ("heating_time", Course::Warms) | ("cooling_time", Course::Cools)));
        let to = check.filter(|_| timed.is_some()).and_then(|i| answers::quantity(tested::argument(&b.checks[i].text, "to")?)).map(|q| q.0);
        if let Some(s) = spot {
            let still = s.value == "No change";
            let what = if still {
                "Its temperature"
            } else if c == Course::Cools {
                "Nearly as cool as the air"
            } else {
                "Nearly as hot as it gets"
            };
            rows.push(Row { pick: Pick::Spot(0), ..Row::plain(what, s.value.clone(), How::Plain) });
        }
        out.push(List { title: if c == Course::Cools { COOLS } else { WARMS }, most: None, first: rows.len(), rows });
        chart = over_time(&told.course, limit.filter(|l| l.1).map(|l| l.0), to.zip(timed.map(|r| r.how)), after.filter(|_| c == Course::Warms).zip(card.map(|r| r.how)));
    }
    if let (Some(i), Some(r)) = (check, card.filter(|r| r.how == How::Fails)) {
        let rows = fix(b, p.part, i, kind, limit.zip(has), r);
        out.push(List { title: vibration::FIX, most: None, first: rows.len(), rows });
    }
    (out, chart)
}

fn degrees(c: f64) -> String {
    answers::shown(&(c, "°C".into()))
}

/// A time as closely as a check has it: "4.75 min".
fn moment(s: f64) -> String {
    if (99.5..5970.).contains(&s) { format!("{} min", figures(s / 60.)) } else { study::time(s) }
}

/// A part's temperature from when its heat goes on or off. `to`: the one a check waits for, and how
/// that did; `at`: the moment one is about.
fn over_time(course: &[(f32, f32)], most: Option<f64>, to: Option<(f64, How)>, at: Option<(f64, How)>) -> Option<Plot> {
    let (first, last) = (course.first()?, course.last()?);
    let from = course.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
    let top = course.iter().map(|p| p.1).fold(from, f32::max);
    if course.len() < 3 || top - from < 0.5 {
        return None;
    }
    // When it gets there, between the moments worked out.
    let when = |c: f32| {
        course.windows(2).find(|w| (w[0].1 - c) * (w[1].1 - c) <= 0. && w[0].1 != w[1].1).map(|w| w[0].0 + (w[1].0 - w[0].0) * (c - w[0].1) / (w[1].1 - w[0].1))
    };
    let there = at.map(|(s, how)| (s as f32, how)).filter(|a| a.0 <= last.0).or_else(|| to.and_then(|(c, how)| Some((when(c as f32)?, how))));
    let line = most.or(to.map(|t| t.0)).map(|c| (c as f32, degrees(c)));
    Some(Plot {
        title: OVER_TIME,
        head: None,
        points: course.to_vec(),
        log: false,
        from,
        band: None,
        line,
        judged: most.is_some() && at.is_none(),
        above: false,
        mark: there.map_or(if last.1 >= first.1 { last.0 } else { first.0 }, |t| t.0),
        did: there.map(|t| t.1),
        said: Arc::new(|s, c| format!("{} after {}", degrees(((c * 10.).round() / 10.) as f64), moment(s as f64))),
        ends: ["0 s".into(), study::time(last.0 as f64)],
    })
}

/// What to do about the card that is picked. `held`: what it may be (and whether at most), and what it is.
fn fix(b: &Build, part: &str, i: usize, kind: &str, held_to: Option<((f64, bool), f64)>, card: &Row) -> Vec<Row> {
    let row = |name: &str, words: String| Row::plain(name, String::new(), How::ToFix).under(words);
    let c = &b.checks[i];
    let less = answers::limit(&c.text).is_some_and(|l| l.0);
    let found = of_check(b, i);
    let map = found.and_then(|(k, ..)| maps(b).get(k));
    let watts: f64 = map.map_or(0., |m| m.setup.sources.iter().map(|s| s.watts).sum());
    let air = found.and_then(|f| softening::environment(f.1?)).map(|e| e.temp_c).or(map.map(|m| m.ambient));
    let out = match kind {
        "keeps_shape" => {
            // "Materials with 10 °C margin: ABS (10 °C), Nylon PA12 (45 °C), …"
            let others: Vec<&str> = c.detail.split_once(" margin: ").map_or(vec![], |x| x.1.split(" [").next().unwrap_or_default().split(", ").filter_map(|m| m.rsplit_once(" (").map(|x| x.0)).collect());
            match &others[..] {
                [] => None,
                [one] => Some(row("Use another material", format!("{one} keeps its shape there."))),
                [first @ .., last] => Some(row("Use another material", format!("{} or {last} keeps its shape there.", first.join(", ")))),
            }
        }
        "air_rise" | "airflow" => return vec![row("Let more air through", "Bigger vents low down and high up, or a fan.".into())],
        "heating_time" if !less => return vec![row("Warm it slower", "Give off less heat, or put more metal round what warms it.".into())],
        // ("never: it gets no warmer than 45.1 °C, with …")
        "heating_time" if let Some(most) = c.detail.split_once("no warmer than ").and_then(|x| x.1.split(',').next()) => {
            return vec![row("Give off more heat", format!("It gets no hotter than {most}."))];
        }
        "heating_time" => return vec![row("Warm it faster", "Give off more heat, or make it lighter.".into())],
        "cooling_time" if less => return vec![row("Cool it faster", "Add a fan, vents or a heat sink, or make it lighter.".into())],
        "cooling_time" => return vec![row("Cool it slower", "Close it in, or make it heavier.".into())],
        "temperature" if !less => return vec![row("Keep it warmer", "Give off more heat, or close it in.".into())],
        _ => None,
    };
    let mut all: Vec<Row> = out.into_iter().collect();
    let Some((((most, _), has), air)) = held_to.zip(air) else {
        return if all.is_empty() { vec![row(&card.name, "Keep it cooler.".into())] } else { all };
    };
    if most <= air {
        if all.is_empty() {
            all.push(row("Use it somewhere cooler", format!("The air round it is at {} already.", degrees(air))));
        }
        return all;
    }
    // (How far it is above the air goes by how much heat there is, near enough.)
    let share = 100. * (most - air) / (has - air).max(1e-6);
    let touched = map.is_some_and(|m| m.setup.boundaries.iter().any(held));
    if watts > 0. && share >= 5. && !touched {
        all.push(row("Give off less heat", format!("About {}% of the {} W there is now.", (share / 5.).floor() * 5., figures(watts))));
    }
    if let Some(m) = map {
        if touched {
            all.push(row("Keep the heat out", "A gap or a layer of cork or silicone where it touches what is hot.".into()));
        } else {
            let bare = bare_metal(b, &m.setup).filter(|n| *n == part).or_else(|| bare_metal(b, &m.setup));
            let more = "a bigger heat sink, vents or a fan";
            all.push(row("Get more heat out", bare.map_or(format!("Add {more}."), |n| format!("Anodize or paint the {}: bare metal holds on to its heat. Or add {more}.", n.replace('_', " ")))));
        }
    }
    all
}

/// The part that sheds little heat for being bare metal.
fn bare_metal<'a>(b: &Build, s: &'a ThermalSetup) -> Option<&'a str> {
    s.parts.iter().find(|p| p.emissivity < 0.5 && b.part(&p.name).is_some_and(|p| p.made_here())).map(|p| p.name.as_str())
}

// ---------------------------------------------------------------- what it assumes, how it was solved

fn rest(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, part: &'static str) {
    let Some(Source::Heat(case, course, place)) = sim.source.clone() else { return };
    let Some(map) = maps(frame.build).iter().find(|m| m.case == case) else { return };
    ui.add_space(9.);
    if section(ui, t, "Assumptions", sim.assume_open) {
        sim.assume_open = !sim.assume_open;
    }
    reveal(ui, "assumptions", sim.assume_open, |ui| {
        assumptions(ui, t, frame, map, place, part);
        ui.add_space(14.);
    });
    strength::solver(ui, t, sim, frame.build, part, &[("Method", if course.is_some() { "Heat conduction over time" } else { "Steady heat conduction" })]);
}

/// What is between two parts.
fn joint(j: &Joint) -> String {
    match j {
        Joint::Whole(k) => format!("{} °C per W", figures(*k)),
        Joint::Each(r) if *r < 7e-5 => "Thermal paste".into(),
        Joint::Each(r) if *r < 2e-4 => "Dry".into(),
        Joint::Each(r) if *r < 3.75e-4 => "Thermal pad".into(),
        Joint::Each(_) => "Glue".into(),
    }
}

fn assumptions(ui: &mut Ui, t: &Theme, frame: &Frame<'_>, map: &HeatMap, place: Option<&'static str>, part: &'static str) {
    let b = frame.build;
    let s = &map.setup;
    let named = |k: usize| s.parts.get(k).map_or(String::new(), |p| p.name.replace('_', " "));
    let air = match place.and_then(softening::environment) {
        Some(e) => format!("{}, {}", degrees(e.temp_c), answers::lower(&place_name(e.key))),
        None if frame.text.lines().any(|l| l.trim_start().starts_with("ambient ")) => degrees(map.ambient),
        None => format!("{}, assumed", degrees(map.ambient)),
    };
    fact(ui, t, Some(icons::THERMOMETER), "Air around it", &air);
    let mut from: Vec<(usize, f64)> = vec![];
    for x in &s.sources {
        match from.iter_mut().find(|f| f.0 == x.part) {
            Some(f) => f.1 += x.watts,
            None => from.push((x.part, x.watts)),
        }
    }
    for (k, w) in from {
        fact(ui, t, Some(icons::FLAME), &format!("Heat from the {}", named(k)), &format!("{} W", figures(w)));
    }
    let mut hot: Vec<(String, f64)> = vec![];
    for x in &s.boundaries {
        let of = match x {
            Boundary::Held { part, temp_c, .. } => (part.map_or("Held hot".into(), |k| format!("Held hot, the {}", named(k))), *temp_c),
            Boundary::Fixed { temp_c, .. } => ("Held hot".into(), *temp_c),
            Boundary::Film { air_c, region: Region::Box { .. }, .. } => ("Air inside, with a fan".into(), *air_c),
            Boundary::Still { air_c, region: Region::Box { .. } } => ("Air inside".into(), *air_c),
            _ => continue,
        };
        if !hot.iter().any(|h| h.0 == of.0) {
            hot.push(of);
        }
    }
    let there = place.and_then(softening::environment).map_or(0., |e| e.temp_c - map.ambient);
    for (name, c) in hot {
        let c = if name.starts_with("Air") { c + there } else { c };
        fact(ui, t, Some(icons::THERMOMETER), &name, &degrees(c));
    }
    let me = s.parts.iter().position(|p| p.name == part);
    for (x, y, j) in s.joints.iter().filter(|j| Some(j.0) == me || Some(j.1) == me) {
        let other = if Some(*x) == me { *y } else { *x };
        fact(ui, t, Some(icons::LAYERS), &format!("Between it and the {}", named(other)), &joint(j));
    }
    if s.parts.len() > 1 {
        let some = s.joints.iter().any(|j| Some(j.0) == me || Some(j.1) == me);
        fact(ui, t, Some(icons::LAYERS), if some { "Other parts it touches" } else { "Parts it touches" }, "Dry, no paste");
    }
    let mine = me.map(|k| &s.parts[k]);
    if mine.is_some_and(|p| p.emissivity < 0.5) {
        fact(ui, t, Some(icons::LAYERS), "Its surface", "Bare metal");
    }
    let of = b.part(part);
    // (Taken as a circuit board without its copper.)
    let board = of.is_some_and(|p| !p.made_here() && p.of.is_none());
    let mut made = if board { vec![Cell::new("Bare board").icon(icons::LAYERS).sub("Material, assumed")] } else { of.map(|p| menu::made_of(b, p, t)).unwrap_or_default() };
    if let Some(p) = mine {
        made.push(Cell::new(figures(p.k)).unit("W/m·K").icon(icons::THERMOMETER).sub("Conducts heat"));
    }
    if !made.is_empty() {
        ui.add_space(6.);
        rule(ui, t);
        cells::add(ui, &made, t);
        rule(ui, t);
    }
    ui.add_space(8.);
    let mut not: Vec<String> = vec![];
    if s.parts.len() > 1 {
        not.push("Warm air rising onto it".into());
    }
    if board {
        not.push("Copper in the board".into());
    }
    if place.is_none() {
        not.push("Sunlight".into());
    }
    if b.checks.iter().any(|c| c.detail.contains("screws carry no heat")) {
        not.push("Screws carrying heat".into());
    }
    if !not.is_empty() {
        tags(ui, t, "Not counted", &not);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_in_another_place_is_as_much_above_its_air() {
        let src = "design d \"d\"\npart chip reference material alumina { c = box(12, 12, h: 4) }\npart lid material PETG { p = box(30, 30, h: 3) at {x: 0, y: 0, z: 4} }\nambient 25 degC\nheat 0.3 W in chip\ncheck keeps_shape(lid, in: sunny_window)\ncheck temperature(chip) <= 60 degC\n";
        let b = crate::real::test(src, std::path::Path::new("design.weave"), &[]);
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        assert_eq!(of_check(&b, 0), Some((0, Some("sunny_window"), None)));
        assert_eq!(of_check(&b, 1), Some((0, None, None)));
        let map = &maps(&b)[0];
        let there = moved(map, "sunny_window").unwrap();
        let lid = map.result.parts.iter().position(|p| p.name == "lid").unwrap();
        let hot = there.result.parts[lid].max_c;
        assert!((hot - map.result.parts[lid].max_c - 25.).abs() < 1e-9 && there.ambient == 50.);
        // The card has what was tested, not how warm it is in the room.
        let (has, soft, most) = softens(&b, 0).unwrap();
        assert!((has - hot).abs() < 1e-6 && (soft, most) == (80., 70.), "{has} {soft} {most}");
    }

    #[test]
    fn the_time_it_gets_there_is_marked() {
        let course = [(0., 25.), (60., 45.), (120., 55.), (180., 60.)];
        let p = over_time(&course, None, Some((50., How::Passes)), None).unwrap();
        assert!((p.mark - 90.).abs() < 1e-3 && !p.judged && p.line.as_ref().is_some_and(|l| l.0 == 50.));
        let p = over_time(&course, Some(55.), None, None).unwrap();
        assert!(p.mark == 180. && p.judged && p.pieces().len() == 2);
        assert!(over_time(&[(0., 25.), (1., 25.), (2., 25.1)], None, None, None).is_none());
        // Hotter than that later on, which was not asked.
        let p = over_time(&course, Some(55.), None, Some((60., How::Passes))).unwrap();
        assert!(p.mark == 60. && !p.judged && p.did == Some(How::Passes));
    }
}
