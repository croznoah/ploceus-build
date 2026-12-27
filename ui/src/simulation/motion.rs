//! What a part's page has only for how it moves: what it runs into and what else was asked of it to
//! pick from, with the model moved to where that is; where it hits, what to do about it, and what
//! all that assumes.
use super::answers::{self, figures, lower};
use super::panel::*;
use super::tested::{self, Bar, How, Pick, Row, Tested};
use super::vibration::{self, List, Shown};
use super::*;
use crate::moving::{self, Traces};
use ploceus_eval::motion::JointKind;
use std::sync::Arc;

pub(super) const STEPS: &str = "Its steps";
pub(super) const WHERE: &str = "Where it hits";
pub(super) const CLOSEST: &str = "Comes closest";
pub(super) const TURNED: &str = "When let go";
pub(super) const HARDEST: &str = "Hardest to move";

/// The movement the page shows.
#[derive(Default)]
pub(super) struct Moving {
    /// The part and the build it is of. (None: the page is not up.)
    pub of: Option<(&'static str, String)>,
    /// What is moved by hand for that, and where it is.
    pub joint: &'static str,
    pub at: f32,
    /// On its way from one place to another, since then.
    glide: Option<(f32, f32, f64)>,
    /// The way it goes while it plays.
    back: bool,
    pub playing: bool,
    card: Option<Pick>,
    lists: Vec<Shown>,
    pub traces: Option<Arc<Traces>>,
    /// Several things moved one after the other, in place of the one: each step's joints and where to.
    pub order: Vec<Vec<(String, f32)>>,
    /// The place marked is shut in by what is round it.
    pub inside: bool,
}

impl Moving {
    /// Where it is, or is going.
    pub fn goal(&self) -> f32 {
        self.glide.map_or(self.at, |g| g.1)
    }
    fn go(&mut self, to: f32, now: f64) {
        self.playing = false;
        self.glide = Some((self.at, to, now));
    }
    /// Only what is moved and how.
    pub fn way(&self) -> Moving {
        Moving { joint: self.joint, order: self.order.clone(), ..Default::default() }
    }
    /// Put there by hand.
    pub fn set(&mut self, at: f32) {
        (self.at, self.glide, self.playing) = (at, None, false);
    }
    pub fn play(&mut self, on: bool) {
        (self.glide, self.playing) = (None, on);
    }
    /// Where every joint is at a place in it, `k` of the way there from where the parts are built.
    pub fn values<'a>(&'a self, b: &'a Build, at: f32, k: f32) -> HashMap<&'a str, f64> {
        if self.order.is_empty() {
            // (Of what went round and round, the way round that is nearer.)
            return moving::moved(b, self.joint, if k >= 1. { at } else { ((at + 180.).rem_euclid(360.) - 180.) * k });
        }
        let mut given: HashMap<&str, f64> = b.inputs.iter().map(|i| (i.part.as_str(), 0.)).collect();
        for (n, step) in self.order.iter().enumerate() {
            let on = widgets::cubic_in_out((at - n as f32).clamp(0., 1.)) as f64;
            for (joint, to) in step {
                let v = given.entry(joint.as_str()).or_insert(0.);
                *v += (*to as f64 - *v) * on;
            }
        }
        given.values_mut().for_each(|v| *v *= k as f64);
        moving::spread(b, given)
    }
    pub fn range(&self, i: &ploceus_eval::drive::Input) -> (f32, f32) {
        if self.order.is_empty() { moving::range(i) } else { (0., self.order.len() as f32) }
    }
    /// Where it is going, a hair short of what it touches there, for what is in sight then.
    pub fn clear_of(&self, b: &Build) -> f32 {
        let goal = self.goal();
        let Some(i) = b.inputs.iter().find(|i| i.part == self.joint).filter(|_| self.order.is_empty()) else { return goal };
        let ((lo, hi), rest) = (moving::range(i), moving::rest(i));
        let short = 0.01 * (hi - lo);
        if (goal - rest).abs() > short { goal - short * (goal - rest).signum() } else { goal }
    }
    /// Where its joint runs into something: from, to and where that starts.
    pub fn hits(&self) -> impl Iterator<Item = &moving::Hit> {
        self.traces.iter().filter(|_| self.order.is_empty()).flat_map(|t| t.hits.iter().flatten()).filter(|h| h.joint == self.joint)
    }
}

/// What a card shows in the view: its places, and where the part is then. (None: it is played.)
fn shows(b: &Build, i: &ploceus_eval::drive::Input, traces: &Traces, pick: Pick) -> (Vec<answers::Spot>, Option<f32>) {
    let slides = b.joints.iter().any(|j| j.part == i.part && j.kind == JointKind::Slide);
    match pick {
        Pick::Moves(Some(k)) => {
            let Some(c) = b.collisions.get(k) else { return Default::default() };
            let rest = moving::rest(i);
            let mut own: Vec<&moving::Hit> = b.collisions.iter().zip(&traces.hits).filter(|(x, _)| x.joint == c.joint && x.other == c.other).filter_map(|(_, h)| h.as_ref()).collect();
            // (The one it comes to first.)
            own.sort_by(|x, y| (x.start - rest).abs().total_cmp(&(y.start - rest).abs()));
            let first = own.first().map(|h| h.start);
            let spot = |h: &&moving::Hit| {
                let p = h.place.as_ref()?;
                let (q, t) = moving::pose(b, h.other, &moving::moved(b, h.joint, h.start));
                let on = b.part(h.other).and_then(|o| answers::feature_at(o, q.inverse() * (p.at - t)));
                let value = tested::turned(h.start as f64, slides);
                // (A feature named by a letter or two says nothing.)
                let name = on.filter(|n| n.chars().count() > 2 && !n.eq_ignore_ascii_case(&tested::title(h.other))).map_or_else(|| tested::title(h.other), |n| format!("{n} of {}", the(h.other)));
                Some(answers::Spot { name, value, share: 0., at: p.at, normal: p.normal, node: None, hides: vec![] })
            };
            (own.iter().filter_map(spot).collect(), first)
        }
        Pick::Moves(None) => {
            let near = closest(b, &i.part);
            let spot = near.as_ref().map(|c| answers::Spot { name: format!("At {}", tested::turned(c.at, slides)), value: format!("{} mm", figures(c.gap)), share: 0., at: c.place, normal: Vec3::ZERO, node: None, hides: vec![] });
            (spot.into_iter().collect(), near.map(|c| c.at as f32))
        }
        Pick::Check(k) => {
            let d = &b.checks[k].detail;
            let lead = |s: &str| s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).next().and_then(|n| n.parse::<f32>().ok());
            let at = match answers::measure(&b.checks[k].text) {
                Some("drive_torque") => d.split_once("` = ").and_then(|x| lead(x.1)),
                _ if b.checks[k].text.starts_with("holds_at(") => d.strip_prefix("at ").and_then(lead),
                _ => None,
            };
            (vec![], at)
        }
        _ => Default::default(),
    }
}

/// How near something it does not hit comes, where a check of its movement says.
struct Near {
    gap: f64,
    at: f64,
    place: Vec3,
}

fn closest(b: &Build, part: &str) -> Option<Near> {
    let c = b.checks.iter().find(|c| c.pass == Some(true) && c.text.starts_with("cycle(") && tested::arguments(&c.text).first() == Some(&part))?;
    let said = c.detail.split_once("closest approach: ")?.1;
    let number = |s: &str| s.trim_start_matches([' ', '`']).split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).next()?.parse::<f64>().ok();
    let (_, gap) = said.split_once("` at ")?;
    let (_, at) = gap.split_once("` = ")?;
    let place = at.split_once("near (")?.1.split_once(')')?.0;
    let mut p = place.split(',').map(|x| x.trim().parse::<f32>());
    let mut next = || p.next()?.ok();
    Some(Near { gap: number(gap)?, at: number(at)?, place: Vec3::new(next()?, next()?, next()?) })
}

fn cards(p: &Tested) -> Vec<Row> {
    p.blocks.iter().filter(|x| x.title == tested::MOVES).flat_map(|x| x.rows.clone()).collect()
}

/// The card of what a joint runs into, over whichever stretch of its way.
fn card_of(b: &Build, all: &[Row], joint: &str, other: &str) -> Option<Pick> {
    let of = |p: Pick| if let Pick::Moves(Some(k)) = p { b.collisions.get(k) } else { None };
    all.iter().map(|r| r.pick).find(|p| of(*p).is_some_and(|c| c.joint == joint && c.other == other))
}

/// Keep what is moved to what the page is about, and on its way.
pub(super) fn step(sim: &mut Sim, b: &Arc<Build>, found: &[tested::Found], ctx: &egui::Context, now: f64) {
    let part = if let Page::Part(answers::Group::Motion, part) = sim.page { Some(part) } else { None };
    let page = part.and_then(|n| Some((n, found.iter().find(|f| f.group == answers::Group::Motion)?.part(n)?, moving::input_of(b, n)?)));
    let Some((part, p, i)) = page else {
        // (It goes back to where it is built as the page goes.)
        if sim.moving.of.take().is_some() {
            sim.spots.clear();
            sim.moving.play(false);
        }
        return;
    };
    // (Each build clears what the view marks, also one of the same text.)
    let of = Some((part, format!("{} {:?}", b.revision, sim.build)));
    if sim.moving.of != of {
        let same = sim.moving.of.as_ref().is_some_and(|o| o.0 == part);
        let kept = Some(std::mem::take(&mut sim.moving)).filter(|_| same);
        sim.moving = Moving { of, joint: crate::real::intern(&i.part), at: moving::rest(i), ..Default::default() };
        // (Built again, it stays at what it shows.)
        if let Some(k) = kept {
            (sim.moving.at, sim.moving.lists) = (k.at, k.lists);
        }
        sim.spots.clear();
    }
    if sim.moving.traces.is_none() {
        sim.moving.traces = moving::traced(b, ctx);
    }
    let Some(traces) = sim.moving.traces.clone() else { return };
    let all = cards(p);
    let hit = sim.wants_hit.take().and_then(|other| card_of(b, &all, &i.part, &other));
    let asked = hit.or_else(|| sim.wants_card.take().and_then(|n| all.get(n)).map(|r| r.pick));
    if sim.moving.card.is_none() || asked.is_some() {
        let pick = asked.or(all.first().map(|r| r.pick)).unwrap_or(Pick::None);
        show(sim, b, i, &traces, pick, now);
    }
    let (lo, hi) = sim.moving.range(i);
    let m = &mut sim.moving;
    if let Some((from, to, since)) = m.glide {
        // (Further takes longer, and what is picked is seen to move there.)
        let k = widgets::play(ctx, since, 0.15, 0.35 + 0.65 * ((to - from).abs() / (hi - lo).max(1e-3)).min(1.), widgets::cubic_in_out);
        m.at = from + (to - from) * k;
        if k >= 1. {
            m.glide = None;
        }
    } else if m.playing {
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        if !m.order.is_empty() {
            // (Then from the start again, after a moment at its end.)
            m.at += dt * if m.at >= hi { 0.02 } else { 0.7 };
            if m.at > hi + 0.02 {
                m.at = 0.;
            }
        } else if i.endless {
            m.at = (m.at + 60. * dt) % 36000.;
        } else {
            // (Slower toward its ends, where it turns back.)
            let k = ((m.at - lo) / (hi - lo).max(1e-6)).clamp(0., 1.);
            let speed = (hi - lo) / 2.2 * (0.25 + 1.6 * (k * (1. - k)).sqrt());
            m.at = (m.at + if m.back { -speed } else { speed } * dt).clamp(lo, hi);
            if m.at <= lo || m.at >= hi {
                m.back = m.at >= hi;
            }
        }
        ctx.request_repaint();
    }
    if let Some(h) = sim.hold {
        sim.moving.set(lo + (hi - lo) * h);
    }
}

/// The steps of a `sequence` check, as it is written: `"arm=0", "arm=24, lock=max"`.
fn order(b: &Build, text: &str) -> Vec<Vec<(String, f32)>> {
    if !text.starts_with("sequence(") {
        return vec![];
    }
    let to = |joint: &str, v: &str| {
        let j = b.joints.iter().find(|j| j.part == joint)?;
        match v.trim() {
            "min" => Some(j.range.0 as f32),
            "max" => Some(j.range.1 as f32),
            v => v.parse().ok(),
        }
    };
    let step = |s: &str| s.split(',').map(|x| x.split_once('=').and_then(|(j, v)| Some((j.trim().to_string(), to(j.trim(), v)?)))).collect::<Option<Vec<_>>>();
    // (One that is written another way is not played.)
    text.split('"').skip(1).step_by(2).map(step).collect::<Option<Vec<_>>>().unwrap_or_default()
}

/// Another card: its places, with the part where they are.
fn show(sim: &mut Sim, b: &Build, i: &ploceus_eval::drive::Input, traces: &Traces, pick: Pick, now: f64) {
    let (spots, at) = shows(b, i, traces, pick);
    let order = if let Pick::Check(k) = pick { order(b, &b.checks[k].text) } else { vec![] };
    if !(order.is_empty() && sim.moving.order.is_empty()) {
        sim.moving.set(if order.is_empty() { moving::rest(i) } else { 0. });
    }
    (sim.moving.order, sim.moving.inside) = (order, false);
    sim.moving.card = Some(pick);
    sim.spots = spots;
    sim.first_spot(None);
    (sim.selected, sim.fault, sim.callout) = (None, None, None);
    sim.refit |= std::mem::take(&mut sim.near);
    match at {
        Some(at) => sim.moving.go(at, now),
        None => sim.moving.play(sim.hold.is_none()),
    }
    if !sim.spots.is_empty() {
        sim.look = sim.look.or(Some(false));
    }
}

/// The outermost points of what a movement is about, seen along `dir`, over all of its way.
pub(super) fn reach(b: &Build, m: &Moving, within: &impl Fn(&str) -> bool, dir: Vec3) -> Vec<Vec3> {
    const STEPS: usize = 8;
    let Some(i) = b.inputs.iter().find(|i| i.part == m.joint) else { return vec![] };
    let (lo, hi) = m.range(i);
    let mut out = vec![];
    for k in 0..=STEPS {
        let vals = m.values(b, lo + (hi - lo) * k as f32 / STEPS as f32, 1.);
        for p in b.parts.iter().filter(|p| within(p.name)) {
            let (q, at) = moving::pose(b, p.name, &vals);
            // (What stands still is there once.)
            if k == 0 || q != glam::Quat::IDENTITY || at != Vec3::ZERO {
                out.extend(crate::assemble::plan::extremes(p, q.inverse() * dir).into_iter().map(|v| q * v + at));
            }
        }
    }
    out
}

/// The ways of what the page moves, and the place it runs into something.
pub(super) fn draw(p: &egui::Painter, project: &dyn Fn(Vec3) -> Option<Pos2>, b: &Build, sim: &Sim, clip: Option<(Vec3, f32)>, clear: &[&str], k: f32) {
    let Some(traces) = &sim.moving.traces else { return };
    if !sim.moving.order.is_empty() {
        return;
    }
    let given = Default::default();
    let vals = moving::moved(b, sim.moving.joint, sim.moving.at);
    let front = traces.front(b, &vals, sim.view.cam.eye(), clip, |p| !clear.contains(&p.name));
    for of in traces.points.iter().filter(|x| x.joint == sim.moving.joint) {
        let clashes: Vec<_> = sim.moving.hits().filter(|h| h.mover == of.part).map(|h| (h.from, h.to)).collect();
        let (q, at) = moving::pose(b, of.part, &vals);
        moving::draw_way(p, project, &moving::way(b, of, &given), &clashes, Some(q * of.at + at), &front, k);
    }
    // (Of the card picked: another's would say nothing of this one.)
    let own = if let Some(Pick::Moves(Some(c))) = sim.moving.card { b.collisions.get(c) } else { None };
    for (_, h) in b.collisions.iter().zip(&traces.hits).filter(|(c, _)| own.is_some_and(|o| o.joint == c.joint && o.other == c.other)) {
        if let Some(place) = h.as_ref().and_then(|h| h.place.as_ref()) {
            moving::draw_line(p, project, place, k);
        }
    }
}

pub(super) fn page(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, p: &Tested, a: &answers::Answer) {
    let b = frame.build;
    let cards = cards(p);
    let input = moving::input_of(b, p.part);
    if let (Some(i), Some(traces)) = (input, sim.moving.traces.clone())
        && let Some(pick) = parts::load_cards(ui, t, &cards, sim.moving.card)
    {
        show(sim, b, i, &traces, pick, widgets::now(ui));
        ui.ctx().request_repaint();
    } else if input.is_none() || sim.moving.traces.is_none() {
        parts::load_cards(ui, t, &cards, sim.moving.card);
    }
    let on = sim.moving.card.and_then(|c| cards.iter().find(|r| r.pick == c));
    if let (Some(i), Some(row)) = (input, on) {
        let lists = lists(b, i, row, &sim.spots);
        let same = !sim.moving.lists.is_empty();
        vibration::put(&mut sim.moving.lists, lists, None, same);
    }
    let seen = sim.moving.lists.clone();
    vibration::shown(ui, t, sim, p.part, &seen);
    for x in p.blocks.iter().filter(|x| x.title != tested::MOVES) {
        parts::block(ui, t, sim, frame, a, x, false);
    }
    rest(ui, t, sim, b, input, on, p.part);
}

fn the(part: &str) -> String {
    format!("the {}", lower(&tested::title(part)))
}

/// A figure with its unit, as the build says it: "4.9 N·mm".
fn amount(s: &str) -> Option<(f64, String)> {
    let mut words = s.trim_start().splitn(3, ' ');
    let (n, unit) = (words.next()?.parse::<f64>().ok()?, words.next()?.trim_end_matches([',', ':', ';', ')']));
    Some((n, unit.to_string()))
}

/// What goes under a card.
fn lists(b: &Build, i: &ploceus_eval::drive::Input, row: &Row, spots: &[answers::Spot]) -> Vec<List> {
    let slides = b.joints.iter().any(|j| j.part == i.part && j.kind == JointKind::Slide);
    let mut out = vec![];
    let mut add = |title: &'static str, most: Option<String>, rows: Vec<Row>| {
        if !rows.is_empty() {
            out.push(List { title, most, first: rows.len(), rows });
        }
    };
    let placed = |how: How| spots.iter().enumerate().map(|(k, s)| Row { pick: Pick::Spot(k), ..Row::plain(&s.name, s.value.clone(), how) }).collect::<Vec<_>>();
    let fix = |name: String, words: String| Row::plain(&name, String::new(), How::ToFix).under(words);
    match row.pick {
        Pick::Moves(Some(k)) => {
            add(WHERE, None, placed(row.how));
            if row.how.trouble() {
                add(vibration::FIX, None, clear(b, i, k, slides).into_iter().map(|(n, w)| fix(n, w)).collect());
            }
        }
        Pick::Moves(None) if row.how == How::Fails => {
            let at = row.value.strip_prefix("Jams at ").unwrap_or_default();
            if !at.is_empty() {
                add(vibration::FIX, None, vec![fix(format!("Stop it at {at}"), "Its links cannot follow it any further. Or make one of them longer.".into())]);
            }
        }
        Pick::Moves(None) => add(CLOSEST, None, placed(How::Plain)),
        Pick::Check(k) => {
            let c = &b.checks[k];
            let limit = || answers::limit(&c.text).and_then(|l| Some((l.0, answers::quantity(l.1)?.0)));
            if c.text.starts_with("holds_at(") {
                let Some((_, d)) = c.detail.split_once(") with ") else { return out };
                let sprung = d.contains(" and the spring");
                let pull = if sprung { d.split_once("(net ").and_then(|x| amount(x.1)) } else { amount(d) };
                let grip = d.split_once("against ").and_then(|x| amount(x.1));
                if let (Some((has, unit)), Some((most, _))) = (pull, grip) {
                    let what = if sprung { "Its weight and spring" } else { "Its own weight" };
                    let does = if slides { "pushes" } else { "turns" };
                    let how = tested::against(has, most, has <= most);
                    // (With a stop to rest on, it does not take friction.)
                    let (bar, words) = if row.how == How::Passes && has > most { (None, "It rests against its stop there.".into()) } else { (Some(Bar::against(has, most, true, false)), format!("Friction holds up to {} {unit}", figures(most))) };
                    add(TURNED, None, vec![Row { bar, ..Row::plain(&format!("{what} {does} it with"), format!("{} {unit}", figures(has)), if bar.is_some() { how } else { How::Plain }).under(words) }]);
                    if row.how.trouble() {
                        // (A little over: with just as much, a nudge moves it.)
                        let up = |v: f64| if v >= 10. { v.ceil() } else { (v * 10.).ceil() / 10. };
                        add(vibration::FIX, None, vec![fix(format!("Give it {} {unit} of friction", figures(up(1.05 * has))), format!("A tighter {}, or a washer that presses on it. Or make it lighter.", if slides { "fit" } else { "hinge" }))]);
                    }
                }
            } else if answers::measure(&c.text) == Some("drive_torque") {
                let at = c.detail.split_once("` = ").and_then(|x| x.1.split_once(" against ")).map(|x| x.0.replace('-', "−"));
                if let Some(at) = at {
                    add(HARDEST, None, vec![Row::plain(&format!("At {at}"), row.value.clone(), How::Plain)]);
                }
                if row.how.trouble() && limit().is_some_and(|l| l.0) {
                    add(vibration::FIX, None, vec![fix("Make it lighter".into(), if slides { "Or drive it with more force.".into() } else { "Or bring its weight closer to its hinge.".into() })]);
                }
            } else if answers::measure(&c.text) == Some("drive_time") && row.how.trouble() && limit().is_some_and(|l| l.0) {
                add(vibration::FIX, None, vec![fix("Use a stronger or faster motor".into(), "Or make what it moves lighter.".into())]);
            } else if c.text.starts_with("sequence(") {
                let at = |j: &str, v: f32| tested::turned(v as f64, b.joints.iter().any(|x| x.part == j && x.kind == JointKind::Slide));
                let steps = order(b, &c.text);
                let rows = steps.iter().enumerate().map(|(n, s)| {
                    let names = s.iter().map(|(j, v)| format!("{} to {}", lower(&tested::title(j)), at(j, *v))).collect::<Vec<_>>().join(", ");
                    Row::plain(&format!("{}. {}", n + 1, crate::model_view::menu::pretty(&names)), String::new(), How::Plain)
                });
                add(STEPS, None, rows.collect());
                if !row.how.trouble() {
                    return out;
                }
                let step = row.name.split(' ').nth(1).unwrap_or_default();
                add(vibration::FIX, None, vec![fix("Move something else first".into(), format!("Add a step before step {step} that clears its way. Or make room there."))]);
            }
        }
        _ => {}
    }
    out
}

/// What to do about something in the way: what it is, and why.
fn clear(b: &Build, i: &ploceus_eval::drive::Input, k: usize, slides: bool) -> Vec<(String, String)> {
    let c = &b.collisions[k];
    let (other, moving) = crate::assembly::who_hits(&c.other);
    let mover = moving.unwrap_or(&c.joint);
    let (lo, hi) = (moving::range(i).0 as f64, moving::range(i).1 as f64);
    let rest = moving::rest(i) as f64;
    let all: Vec<_> = b.collisions.iter().filter(|x| x.joint == c.joint).map(|x| (x.from.min(x.to), x.from.max(x.to))).collect();
    let built = all.iter().any(|&(a, z)| a <= rest + 1e-3 && rest <= z + 1e-3);
    if built {
        return vec![(format!("Move {} away from {}", the(mover), the(other)), "They already touch where they are built.".into())];
    }
    let room = (format!("Make room at {}", the(other)), format!("Cut it back where they touch, or move {} away from it.", if slides || moving.is_some() { the(mover) } else { "the hinge".into() }));
    if i.endless {
        return vec![room];
    }
    // As far as it goes before it runs into anything at all.
    let low = all.iter().filter(|x| x.1 < rest).map(|x| x.1).fold(lo, f64::max);
    let high = all.iter().filter(|x| x.0 > rest).map(|x| x.0).fold(hi, f64::min);
    // (A whole degree, and clear of it.)
    let stop = if c.from.max(c.to) < rest { (low + 0.25).floor() + 1. } else { (high - 0.25).ceil() - 1. };
    if (stop - rest).abs() < 1. {
        return vec![room];
    }
    let free = if c.from.max(c.to) < rest { high - stop } else { stop - low };
    let whole = hi - lo;
    let at = tested::turned(stop, slides);
    let keeps = if slides { format!("{} of its {} mm", figures(free.floor()), figures(whole)) } else { format!("{}° of its {}°", figures(free.floor()), figures(whole)) };
    let stopped = |or: &str| (format!("{or}top it at {at}"), format!("It keeps {keeps}."));
    // (Where that leaves little of its way, room is what it needs.)
    if free >= 0.5 * whole { vec![stopped("S"), (format!("Or make room at {}", the(other)), room.1)] } else { vec![room, stopped("Or s")] }
}

fn rest(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, i: Option<&ploceus_eval::drive::Input>, on: Option<&Row>, part: &str) {
    let check = on.and_then(|r| if let Pick::Check(k) = r.pick { Some(&b.checks[k]) } else { None });
    let what = check.map(|c| c.text.split('(').next().unwrap_or_default()).unwrap_or("cycle");
    let (counts, not): (&[&str], &[&str]) = match what {
        "cycle" => (&["Everything that moves with it"], &["Parts that bend out of the way", "Play in the joints", "Other joints moving"]),
        "sequence" => (&["Every step of the order", "Everything that moves with it"], &["Parts that bend out of the way", "Play in the joints"]),
        "holds_at" => (&["Its own weight", "The friction given"], &["Bumps and shaking"]),
        "drive_torque" => (&["The weight of what it moves"], &["Friction", "Getting up to speed"]),
        "drive_time" => (&["The weight of what it moves", "The motor's speed and torque"], &["Play in the joints"]),
        _ => (&[], &[]),
    };
    ui.add_space(9.);
    if section(ui, t, "Assumptions", sim.assume_open) {
        sim.assume_open = !sim.assume_open;
    }
    reveal(ui, "assumptions", sim.assume_open, |ui| {
        let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        if let Some(i) = i {
            let slides = b.joints.iter().any(|j| j.part == i.part && j.kind == JointKind::Slide);
            let (lo, hi) = moving::range(i);
            let range = if i.endless { "All the way round".into() } else { format!("{} to {}", tested::turned(lo as f64, slides), tested::turned(hi as f64, slides)) };
            fact_with(ui, t, Some(icons::ROTATE_CW), "Range", &range, 0.);
        }
        strength::made(ui, t, b, part);
        ui.add_space(8.);
        for (name, v) in [("Counted", counts), ("Not counted", not)].into_iter().filter(|x| !x.1.is_empty()) {
            tags(ui, t, name, &own(v));
            ui.add_space(10.);
        }
        ui.add_space(4.);
    });
    let steps = |c: &crate::real::Check| {
        let tier = c.detail.split_once("[tier: ")?.1;
        tier.split([',', ' ', '(', ')']).zip(tier.split([',', ' ', '(', ')']).skip(1)).find(|(n, w)| n.parse::<u32>().is_ok() && matches!(*w, "steps" | "positions" | "poses")).map(|x| x.0.to_string())
    };
    let own = b.checks.iter().find(|c| c.text.starts_with("cycle(") && i.is_some_and(|i| tested::arguments(&c.text).first() == Some(&i.part.as_str())));
    let method = match what {
        "cycle" | "sequence" => "Moved in small steps",
        "holds_at" => "Balance of forces",
        "drive_torque" => "Balance of forces",
        "drive_time" => "Rigid parts in motion",
        _ => return,
    };
    if section(ui, t, "Simulation details", sim.solver_open) {
        sim.solver_open = !sim.solver_open;
    }
    reveal(ui, "solver", sim.solver_open, |ui| {
        fact(ui, t, None, "Method", method);
        if let Some(n) = check.or(own.filter(|_| what == "cycle")).and_then(steps) {
            fact(ui, t, None, "Positions checked", &n);
        }
        ui.add_space(8.);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const CASE: &str = include_str!("motion_case.weave");

    fn found(src: &str) -> (Build, Tested, Vec<Tested>) {
        let b = crate::real::test(src, std::path::Path::new("design.weave"), &[]);
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let reads: Vec<_> = b.checks.iter().map(|c| read(c, &b)).collect();
        let s = answers::summary(&b, &reads);
        let all = tested::all(&b, &reads, &s, &answers::cases(&b)).into_iter().find(|f| f.group == answers::Group::Motion).unwrap().parts;
        (b, all[0].clone(), all)
    }

    /// Each card's name, value, words and how it did, and under each what is listed: "title: name = value (words)".
    fn told(b: &Build, p: &Tested) -> Vec<(String, How, Vec<String>)> {
        let i = moving::input_of(b, p.part).unwrap_or_else(|| panic!("{} does not move: {:?}", p.part, p.blocks));
        let tr = moving::traces(b);
        cards(p).iter().map(|r| {
            let (spots, _) = shows(b, i, &tr, r.pick);
            let under = lists(b, i, r, &spots).iter().flat_map(|l| l.rows.iter().map(|x| format!("{}: {} = {} ({})", l.title, x.name, x.value, x.words)).collect::<Vec<_>>()).collect();
            (format!("{} = {} ({})", r.name, r.value, r.words), r.how, under)
        }).collect()
    }

    #[test]
    fn each_movement_has_its_hits_as_cards() {
        let (b, _, all) = found(CASE);
        let of = |n: &str| told(&b, all.iter().find(|p| p.part == n).unwrap());
        assert_eq!(all.iter().map(|p| p.part).collect::<Vec<_>>(), ["door", "flap", "drawer", "crank"]);
        assert_eq!(of("door"), [("Turns 90° = Hits the body (From −30° on)".to_string(), How::Fails, vec![
            "Where it hits: Back of the body = −30° ()".to_string(),
            "The fix: Make room at the body = (Cut it back where they touch, or move the hinge away from it.)".replace("= (", "=  ("),
            "The fix: Or stop it at −29° = (It keeps 29° of its 90°.)".replace("= (", "=  ("),
        ])]);
        let flap = of("flap");
        assert_eq!(flap[0].0, "Turns 60° = Hits the crank (From 48.5° on)");
        assert_eq!(flap[0].2[1], "The fix: Stop it at 48° =  (It keeps 48° of its 60°.)");
        let hold = flap.iter().find(|c| c.0.starts_with("Let go")).unwrap();
        assert_eq!((hold.0.as_str(), hold.1), ("Let go at 30° = Stays there ()", How::Passes));
        assert_eq!(hold.2, ["When let go: Its own weight turns it with = 4.9 N·mm (Friction holds up to 5 N·mm)"]);
        assert_eq!(flap.iter().find(|c| c.0.starts_with("Turns with")).unwrap().2, ["Hardest to move: At 1° = 5.61 N·mm ()"]);
        assert_eq!(of("drawer")[0].0, "Slides 50 mm = Hits nothing ()");
        assert_eq!(of("crank")[0].0, "Turns all the way = Hits nothing ()");
        // The list says the same as the page.
        assert_eq!((all[0].value.as_str(), all[0].words.as_str()), ("Hits the body", "From −30° on"));
        assert_eq!((all[2].value.as_str(), all[2].words.as_str()), ("Hits nothing", "Slides 50 mm"));
    }

    #[test]
    fn what_does_not_stay_says_what_would_hold_it() {
        let (b, _, all) = found(&CASE.replace("friction: 5 N*mm", "friction: 2 N*mm"));
        let flap = told(&b, all.iter().find(|p| p.part == "flap").unwrap());
        let hold = flap.iter().find(|c| c.0.starts_with("Let go")).unwrap();
        assert_eq!((hold.0.as_str(), hold.1), ("Let go at 30° = Does not stay ()", How::Fails));
        assert_eq!(hold.2[1], "The fix: Give it 5.2 N·mm of friction =  (A tighter hinge, or a washer that presses on it. Or make it lighter.)");
        // (And it does.)
        let (_, _, all) = found(&CASE.replace("friction: 5 N*mm", "friction: 5.2 N*mm"));
        assert!(all.iter().find(|p| p.part == "flap").unwrap().rows().any(|r| r.name == "Let go at 30°" && r.how == How::Passes));
    }

    /// Stopped where the page says, it hits nothing.
    #[test]
    fn stopping_it_there_clears_it() {
        let (b, _, _) = found(&CASE.replace("range [-90, 0]", "range [-29, 0]").replace("range [0, 60]", "range [0, 48]"));
        assert!(b.collisions.is_empty(), "{:?}", b.collisions);
    }

    /// What is meant to touch is no trouble, on the card or in the list.
    #[test]
    fn what_the_design_accepts_is_not_to_fix() {
        let src = CASE.replace("check cycle(door)\n", "accept W0570 door \"it is soft\"\n");
        let b = crate::real::test(&src, std::path::Path::new("design.weave"), &[]);
        if b.errors > 0 {
            panic!("{:?}", b.diags.iter().filter(|d| d.error).map(|d| &d.message).collect::<Vec<_>>());
        }
        let (_, _, all) = found(&src);
        let door = all.iter().find(|p| p.part == "door").unwrap();
        assert_eq!((door.how, door.value.as_str()), (How::Plain, "Hits the body"), "{door:?}");
    }

    /// Every collision has the card that its warning in the Motion menu opens.
    #[test]
    fn a_warning_opens_the_card_of_what_is_hit() {
        let (b, _, all) = found(CASE);
        assert!(b.collisions.len() > 1);
        for c in &b.collisions {
            let p = all.iter().find(|p| p.part == c.joint).unwrap();
            let Some(Pick::Moves(Some(k))) = card_of(&b, &cards(p), &c.joint, &c.other) else { panic!("{c:?}") };
            assert_eq!((&b.collisions[k].joint, &b.collisions[k].other), (&c.joint, &c.other));
        }
        let door = all.iter().find(|p| p.part == "door").unwrap();
        assert_eq!(card_of(&b, &cards(door), "door", "drawer"), None);
    }

    /// An order is played as it is written, each step from where the one before left off.
    #[test]
    fn an_order_goes_step_by_step() {
        let (b, _, all) = found(&format!("{}check sequence(\"drawer=max\", \"flap=30, drawer=10\")\n", CASE.replace("check cycle(flap)\n", "")));
        let steps = order(&b, &b.checks.last().unwrap().text);
        assert_eq!(steps, [vec![("drawer".to_string(), 50.)], vec![("flap".to_string(), 30.), ("drawer".to_string(), 10.)]]);
        let m = Moving { joint: "drawer", order: steps, ..Default::default() };
        let at = |v: f32| { let x = m.values(&b, v, 1.); (x["drawer"], x["flap"]) };
        assert_eq!((at(0.), at(1.), at(1.5), at(2.)), ((0., 0.), (50., 0.), (30., 15.), (10., 30.)));
        // (What passes is said too, with what is moved first.)
        let every: Vec<_> = all.iter().map(|f| (f.part, told(&b, f))).collect();
        assert!(every.iter().any(|(_, cards)| cards.iter().any(|c| c.0.starts_with("Moved in order = Hits nothing") && c.2.iter().any(|l| l.starts_with("Its steps: 1. Drawer to 50 mm")))), "{every:#?}");
    }

    #[test]
    fn a_stretch_is_told_from_where_it_is_built() {
        let of = |x: &[(f64, f64)], r: (f64, f64)| tested::stretches(x, r, 0f64.clamp(r.0, r.1), false, false);
        assert_eq!(of(&[(-90., -32.5)], (-90., 0.)), "From −32.5° on");
        assert_eq!(of(&[(-50., -32.5)], (-90., 0.)), "From −32.5° to −50°");
        assert_eq!(of(&[(0., 6.667)], (0., 24.)), "From the start to 6.7°");
        assert_eq!(of(&[(0., 24.)], (0., 24.)), "All the way");
        assert_eq!(of(&[(3., 5.), (20., 24.)], (0., 24.)), "From 3° to 5°, and from 20° on");
        assert_eq!(tested::jammed("`crank` can only go from 0° to 121.3° of the 0° to 360° asked: x"), Some("121.3°".into()));
        assert_eq!(tested::jammed("`crank` can only go from -40° to 90° of the -90° to 90° asked: x"), Some("−40°".into()));
    }
}
