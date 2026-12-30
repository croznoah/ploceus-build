//! What a part's page has only for parts solved as they sit on each other: what it is held against
//! to pick from (how strong it is, and how far it lifts off another), where that one finds its worst,
//! what to do, and what all that assumes.
use super::answers::{self, Answer, Spot, figures, lower};
use super::panel::*;
use super::strength;
use super::study::{self, Asked, Told};
use super::tested::{self, Bar, How, Pick, Row, Tested};
use super::vibration::{self, List, Shown};
use super::*;
use field::Metric;
use ploceus_eval::Model;
use ploceus_eval::studies::{self, Glued};
use ploceus_sim::assembly::{AssemblyResult, Spot as Touch};
use std::sync::Arc;

pub(super) const GAPS: &str = "Widest gap";
pub(super) const GLUE: &str = "Hardest pull on the glue";

/// Two parts that lie on each other, one of them the page's.
#[derive(Clone, Debug)]
pub struct Gap {
    /// The other.
    pub to: &'static str,
    /// The one that moves away from the other, and how far, mm.
    pub lifts: &'static str,
    pub mm: f64,
    /// Glued or welded: the most that is pulled with, MPa.
    pub glue: Option<f64>,
}

/// What of a part is the first to give way.
#[derive(Clone, Debug, PartialEq)]
pub enum Weak {
    Stress,
    /// Its printed layers: pulled apart with, and what they hold, MPa.
    Layers(f64, f64),
    /// A screw in it: its size, what it is pulled with and what it takes, N, and whether that is of
    /// the thread it is in.
    Screw { size: String, pulled: f64, takes: f64, thread: bool },
}

/// One part, as solved with those it lies on.
#[derive(Clone, Debug)]
pub struct Held {
    /// Nothing ends up holding it, or these others.
    pub loose: bool,
    pub others_loose: Vec<&'static str>,
    pub with: Vec<&'static str>,
    pub safety: f64,
    pub weak: Weak,
    /// Its places by how much of its strength they use (%), and by stress (MPa).
    pub used: Vec<(Spot, f64)>,
    pub stressed: Vec<(Spot, f64)>,
    /// In the order of the last places of `Told::spots`.
    pub gaps: Vec<Gap>,
    /// "M4 into base", and how many; what each is tightened to, N, and whether the design says so.
    pub screws: Vec<(String, usize)>,
    pub tight: Option<(f64, bool)>,
    /// The most one is pulled with, N.
    pub pulled: f64,
    /// Tightened to this instead, N, the first gap would be this, mm.
    pub tighter: Option<(f64, f64)>,
    /// Bought parts of no material, so left out.
    pub without: Vec<String>,
    /// How long a screw is was not said.
    pub long_enough: bool,
}

/// The number that comes after `what`.
fn after(s: &str, what: &str) -> Option<f64> {
    let rest = s.split_once(what)?.1;
    let end = rest.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ','))).unwrap_or(rest.len());
    rest[..end].trim_end_matches(['.', ',']).replace(',', "").parse().ok()
}

/// What gives first, from what the solve says that it is judged against.
fn weak(why: &str) -> Weak {
    if let Some(v) = after(why, "pulled at ").zip(after(why, "they hold ")).filter(|_| why.contains("layers coming apart")) {
        return Weak::Layers(v.0, v.1);
    }
    let Some((size, _)) = why.strip_prefix("the ").and_then(|w| w.split_once(" screw `")) else { return Weak::Stress };
    let takes = ["pulls out at ", "takes ", "holds about "].iter().find_map(|w| after(why, w));
    match after(why, "pulled with ").zip(takes) {
        Some((pulled, takes)) => Weak::Screw { size: size.split('x').next().unwrap_or(size).trim_end_matches(" wood").into(), pulled, takes, thread: why.contains("pulls out at ") },
        None => Weak::Stress,
    }
}

/// Where to look at how far two faces come apart, and from where: along the edge that opens, at its
/// end toward the front, to see the wedge between them from its side.
fn beside(all: &[Touch], opened: f64, at: Vec3) -> (Vec3, Vec3) {
    let p = |s: &Touch| Vec3::from(s.at.map(|x| x as f32));
    let mid = all.iter().map(p).sum::<Vec3>() / all.len().max(1) as f32;
    let far = all.iter().map(p).max_by(|a, b| a.distance_squared(mid).total_cmp(&b.distance_squared(mid))).unwrap_or(mid) - mid;
    let across = all.iter().map(|s| far.cross(p(s) - mid)).max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap_or_default().normalize_or_zero();
    let out = at - mid;
    let side = across.cross(out - across * out.dot(across)).normalize_or_zero();
    // (Toward where it is seen from at first.)
    let side = if side.dot(Vec3::new(1., -1., 0.4)) < 0. { -side } else { side };
    let wide = || all.iter().filter(|s| s.gap > 0.85 * opened);
    let last = wide().map(|s| p(s).dot(side)).fold(f32::NEG_INFINITY, f32::max);
    let end = wide().filter(|s| p(s).dot(side) > last - 0.1 * far.length()).max_by(|a, b| a.gap.total_cmp(&b.gap)).map(p);
    (end.unwrap_or(at), side)
}

/// The node nearest to a place.
fn nearest_of(f: &field::Field, at: Vec3) -> Option<usize> {
    (0..f.nodes.len()).min_by(|&x, &y| f.nodes[x].pos.distance_squared(at).total_cmp(&f.nodes[y].pos.distance_squared(at)))
}

/// The most a check of the design lets two parts come apart.
fn most_apart(b: &Build, x: &str, y: &str) -> Option<f64> {
    let of = |c: &&Check| tested::apart(b, c).is_some_and(|p| p == (x, y) || p == (y, x));
    b.checks.iter().filter(of).filter_map(|c| answers::limit(&c.text).filter(|l| l.0).and_then(|l| answers::quantity(l.1))).filter(|q| q.1 == "mm").map(|q| q.0).min_by(f64::total_cmp)
}

/// How one part of a solve is, and the places of it: its own, then those of its joints.
#[allow(clippy::too_many_arguments)]
pub(super) fn held(b: &Build, m: &Model, a: &Asked, t: &studies::Together, f: &field::Field, from: &[usize], (glued, tight, between): (&Glued, Option<f64>, Option<&str>)) -> Result<(Held, Vec<Spot>), String> {
    let r: &AssemblyResult = &t.result;
    let name = |k: usize| b.part(&m.parts[t.parts[k]].name).map_or("", |p| p.name);
    let me = (0..t.parts.len()).find(|&k| name(k) == a.part).ok_or("It is not among the parts solved")?;
    let (safety, stress, place, why) = &t.strength[me];
    let weak = weak(why);
    let body = &r.bodies[me];
    let place = Vec3::new(place.x as f32, place.y as f32, place.z as f32);
    let mut own = field::Field::of(field::Kind::Hot, &body.mesh);
    own.spikes = body.at_spikes.clone();
    let used = study::percent(t.used(m, me)?.into_iter().map(f64::from));
    let most = (100. / safety).min(field::MOST as f64) as f32;
    let peak = Vec3::from(body.max_von_mises_away_from_sharp_edges.unwrap_or(body.max_von_mises).at.map(|x| x as f32));
    // (Where a screw gives first, the part itself is at its worst where the stress is.)
    let (place_of, says) = match weak {
        Weak::Screw { .. } => (peak, nearest_of(&own, peak).map_or(most, |n| used[n].min(most))),
        _ => (place, most),
    };
    own.layer_of(Metric::Used, used, 0., Some(says.clamp(1., 100.)));
    own.layer_of(Metric::Stress, body.von_mises.iter().map(|x| *x as f32).collect(), 0., Some(*stress as f32));
    let part = b.part(a.part).ok_or("It is not on the model")?;
    let near = own.near_sharp(part);
    for (metric, worst, says) in [(Metric::Used, place_of, says), (Metric::Stress, peak, *stress as f32)] {
        let Some(k) = own.layers.iter().position(|l| l.metric == metric) else { continue };
        let mut places = own.find_places(4, |i| if near[i] { 0. } else { own.layers[k].values[i].min(says) });
        own.worst_at(&mut places, worst, says);
        own.layers[k].places = places;
    }
    let listed = |metric: Metric| -> Vec<(Spot, f64)> {
        let mut all: Vec<_> = answers::stressed(Some(part), &own, metric).into_iter().zip(own.places_of(metric).iter().map(|p| p.value as f64)).collect();
        for (s, _) in &mut all {
            s.node = s.node.map(|n| n + from[me]);
            s.hides = field::shut_in(b, a.part, s.at + s.normal * 0.05);
        }
        all
    };
    let (mut used, stressed) = (listed(Metric::Used), listed(Metric::Stress));
    if let Weak::Screw { size, .. } = &weak {
        let v = 100. / safety;
        used.insert(0, (Spot { name: format!("{size} screw"), value: Metric::Used.say(v), share: 1., at: place, normal: Vec3::ZERO, node: None, hides: vec![] }, v));
        used.truncate(4);
    }
    // Its joints, the one asked about first, then the one that opens the most.
    let mut joints: Vec<_> = r.joints.iter().filter(|j| (j.parts.0 == me || j.parts.1 == me) && j.area.0 > 0.).collect();
    let to = |j: &studies::JointResult| if j.parts.0 == me { j.parts.1 } else { j.parts.0 };
    joints.sort_by(|x, y| (between == Some(name(to(y)))).cmp(&(between == Some(name(to(x))))).then(y.opened.total_cmp(&x.opened)));
    // (Of one that comes off, no place says anything.)
    let loose = r.loose.contains(&me);
    let mut spots: Vec<Spot> = used.iter().filter(|_| !loose).map(|s| s.0.clone()).collect();
    let mut gaps = vec![];
    for j in joints {
        let at = Vec3::from(if j.opened > 0. { j.opened_at } else { j.hardest.1 }.map(|x| x as f32));
        let nearest = |k: usize| {
            let end = from.get(k + 1).copied().unwrap_or(f.nodes.len());
            (from[k]..end).min_by(|&x, &y| f.nodes[x].pos.distance_squared(at).total_cmp(&f.nodes[y].pos.distance_squared(at)))
        };
        let moves = |k: usize| nearest(k).map_or(0., |n| f.nodes[n].displacement.length());
        let lifts = if moves(j.parts.0) > moves(j.parts.1) { j.parts.0 } else { j.parts.1 };
        let value = if j.glued { format!("{} MPa", figures(j.glue)) } else { apart(j.opened) };
        let (at, normal) = if j.opened > 0. { beside(&j.spots, j.opened, at) } else { (at, Vec3::ZERO) };
        // (Out to where the first of the two ends: just inside there, the parts are in the way.)
        let ends = |k: usize| {
            let end = from.get(k + 1).copied().unwrap_or(f.nodes.len());
            let out = f.nodes[from[k]..end].iter().map(|n| n.pos - at).filter(|v| (*v - normal * v.dot(normal)).length() < 3.);
            out.map(|v| v.dot(normal)).fold(0., f32::max)
        };
        let at = at + normal * (ends(j.parts.0).min(ends(j.parts.1)) + 0.1);
        // (Between two faces that stay shut, one is seen through.)
        let hides = if normal == Vec3::ZERO { b.part(name(to(j))).into_iter().map(|p| p.name).collect() } else { vec![] };
        if !loose {
            spots.push(Spot { name: tested::title(name(to(j))), value, share: (j.opened / 0.2).clamp(0., 1.) as f32, at, normal, node: nearest(lifts), hides });
        }
        gaps.push(Gap { to: name(to(j)), lifts: name(lifts), mm: j.opened, glue: j.glued.then_some(j.glue) });
    }
    let mut screws: Vec<(String, usize)> = vec![];
    let mut pulled = 0f64;
    let mut set = 0f64;
    for (s, bolt) in t.screws.iter().zip(&r.bolts).filter(|(s, _)| s.0 == t.parts[me] || s.1 == t.parts[me]) {
        let size = s.2.trim_end_matches(" wood");
        let said = format!("{size} into {}", lower(&runs::pretty(&m.parts[s.1].name)));
        match screws.iter_mut().find(|x| x.0 == said) {
            Some(x) => x.1 += 1,
            None => screws.push((said, 1)),
        }
        (pulled, set) = (pulled.max(bolt.tension), set.max(s.3));
    }
    // Whether tightening them would help is tried, where it opens too far.
    let first = gaps.first().filter(|g| g.glue.is_none() && !loose && set > 0.);
    let tighter = first.filter(|g| most_apart(b, a.part, g.to).is_some_and(|m| g.mm > m)).and_then(|g| {
        let more = 2. * set;
        let t = studies::together(m, a.part, &a.case, glued, Some(tight.unwrap_or(set).max(more))).ok()?;
        let of = |k: usize| m.parts[t.parts[k]].name.as_str();
        let j = t.result.joints.iter().find(|j| [(a.part, g.to), (g.to, a.part)].contains(&(of(j.parts.0), of(j.parts.1))))?;
        (t.result.loose.is_empty() && t.strength.iter().all(|s| s.0 >= 1.5) && j.opened < 0.8 * g.mm).then_some((more, j.opened))
    });
    let held = Held {
        loose,
        others_loose: r.loose.iter().filter(|&&k| k != me).map(|&k| name(k)).collect(),
        with: (0..t.parts.len()).filter(|&k| k != me).map(name).collect(),
        safety: *safety,
        weak,
        used,
        stressed,
        gaps,
        tight: (!screws.is_empty()).then_some((set, tight.is_some())),
        screws,
        pulled,
        tighter,
        without: t.without.get(me).cloned().unwrap_or_default(),
        long_enough: t.notes.iter().any(|n| n.contains("taken as long enough")),
    };
    Ok((held, spots))
}

/// How far two faces are apart: "Closed" where that is nothing.
fn apart(mm: f64) -> String {
    if mm >= 0.0005 { format!("{} mm", figures((1000. * mm).round() / 1000.)) } else { "Closed".into() }
}

/// What the page listed last: it stays up until another card's is there.
#[derive(Clone, Default)]
pub(super) struct Joined {
    part: &'static str,
    of: Option<Asked>,
    /// The card its places were last put up for.
    on: Option<usize>,
    lists: Vec<Shown>,
    told: Option<Arc<Told>>,
    /// It is about its part and those round it, not that part alone.
    pub both: bool,
    /// Which of the places are gaps: from this one on.
    pub gaps: Option<usize>,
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
pub(super) fn page(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, p: &Tested, a: &Answer, mut told: Option<&Arc<Told>>) {
    let b = frame.build;
    let cards: Vec<Row> = p.blocks.iter().filter(|x| x.title == tested::JOINED).flat_map(|x| x.rows.clone()).collect();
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
    if let (Some(f), Some(of), Some(h)) = (told, of, told.and_then(|f| f.held.as_ref())) {
        let kind = measures(b, on);
        // (One held to a stress has its places, and the view, in that.)
        let stress = kind == Some("assembly_stress");
        let own = if stress { &h.stressed } else { &h.used };
        sim.joined.gaps = Some(own.len());
        let other = std::mem::take(&mut sim.relisted) || sim.joined.part != p.part || sim.joined.on != on;
        if other {
            match sim.metric {
                Metric::Used if stress => sim.metric = Metric::Stress,
                Metric::Stress if !stress => sim.metric = Metric::Used,
                _ => {}
            }
        }
        if !sim.spots.is_empty() {
            let spots: Vec<Spot> = own.iter().map(|s| s.0.clone()).chain(f.spots[h.used.len().min(f.spots.len())..].iter().cloned()).collect();
            if sim.spots.iter().map(|s| &s.value).ne(spots.iter().map(|s| &s.value)) {
                (sim.spots, sim.spot) = (spots, 0);
            }
            // (A card of a gap is about where that is.)
            if other && sim.spot == 0 && kind == Some("joint_gap") && !h.gaps.is_empty() && !h.loose {
                parts::show_spot(sim, own.len(), false);
            }
        }
        sim.joined.both = h.loose || !matches!(kind, Some("assembly_stress" | "assembly_safety"));
        let lists = lists(frame, p, on, h, own);
        let same = sim.joined.part == p.part;
        vibration::put(&mut sim.joined.lists, lists, None, same);
        (sim.joined.part, sim.joined.of, sim.joined.on, sim.joined.told) = (p.part, Some(of), on, Some(f.clone()));
    }
    let joined = sim.joined.clone();
    if joined.part != p.part {
        let r = parts::boxed(ui, t, parts::PLACE);
        widgets::spinner(ui, r.left_center() + vec2(19., 0.), 13., t.muted);
        ui.painter().text(r.left_center() + vec2(33., 0.), Align2::LEFT_CENTER, "Pushing on the parts together…", sans(13., 500), t.text2);
        ui.add_space(8.);
        return;
    }
    vibration::shown(ui, t, sim, p.part, &joined.lists);
    for (n, x) in p.blocks.iter().filter(|x| x.title != tested::JOINED).enumerate() {
        parts::block(ui, t, sim, frame, a, x, n == 0 && cards.is_empty());
    }
    if let (Some(of), Some(h)) = (&joined.of, joined.told.as_ref().and_then(|f| f.held.as_ref())) {
        rest(ui, t, sim, frame, of, h);
    }
}

/// What goes under the cards for the one that is picked: only what that one is about.
fn lists(frame: &Frame<'_>, p: &Tested, on: Option<usize>, h: &Held, own: &[(Spot, f64)]) -> Vec<List> {
    let b = frame.build;
    let kind = measures(b, on);
    let read = on.and_then(|i| answers::reading(&b.checks[i], &frame.reads[i])).filter(|r| r.limit.0 > 0.);
    let failed = on.and_then(|i| p.rows().find(|r| r.pick == Pick::Check(i))).is_some_and(|r| r.how == How::Fails);
    let mut out = vec![];
    // (One that comes off has no places: what is in it then means nothing.)
    if !h.loose && kind != Some("joint_gap") {
        let limit = read.as_ref().and_then(|r| match r.name {
            "assembly_safety" if !r.less => Some(100. / r.limit.0),
            "assembly_stress" if r.less && r.limit.1 == "MPa" => Some(r.limit.0),
            _ => None,
        });
        let said = match (kind, limit) {
            (Some("assembly_stress"), l) => l.map_or("MPa".into(), |l| format!("At most {} MPa", figures(l))),
            (_, Some(l)) => format!("At most {}% of its strength", figures(l)),
            _ => "Of its strength".into(),
        };
        let scale = own.iter().map(|s| s.1).fold(limit.unwrap_or(0.), f64::max) * 1.18;
        let row = |(k, (s, v)): (usize, &(Spot, f64))| {
            let bar = limit.map(|l| Bar { has: *v, need: Some(l), less: true, scale, ratio: false });
            Row { bar, pick: Pick::Spot(k), ..Row::plain(&s.name, s.value.clone(), limit.map_or(How::Plain, |l| tested::against(*v, l, *v <= l))) }
        };
        let rows: Vec<Row> = own.iter().enumerate().map(row).collect();
        out.push(List { title: vibration::STRESSED, most: Some(said), first: rows.len(), rows });
    }
    if !h.loose {
        let most = read.as_ref().filter(|r| r.name == "joint_gap" && r.less && r.limit.1 == "mm").map(|r| r.limit.0);
        let mut open = vec![];
        let mut glued = vec![];
        for (k, g) in h.gaps.iter().enumerate() {
            let pick = Pick::Spot(own.len() + k);
            let to = tested::title(g.to);
            if kind == Some("joint_gap") {
                // (Of the one that is asked about.)
                if k > 0 {
                    continue;
                }
            } else if g.glue.is_none() && (g.mm < 0.1 || most_apart(b, p.part, g.to).is_some()) {
                // (What has a card of its own is said there.)
                continue;
            }
            if let Some(mpa) = g.glue {
                glued.push(Row { pick, ..Row::plain(&format!("To {}", lower(&to)), format!("{} MPa", figures(mpa)), How::Plain).under("Your glue has to hold more than this.".into()) });
            } else if g.mm >= 0.0005 {
                let still = if g.lifts == g.to { p.part } else { g.to };
                let bar = most.map(|m| Bar::against(g.mm, m, true, false));
                let how = most.map_or(How::Plain, |m| tested::against(g.mm, m, g.mm <= m));
                open.push(Row { bar, pick, ..Row::plain(&format!("{} lifts off the {}", tested::title(g.lifts), lower(&tested::title(still))), apart(g.mm), how) });
            }
        }
        if !open.is_empty() {
            out.push(List { title: GAPS, most: most.map(|m| format!("At most {} mm", figures(m))), first: open.len(), rows: open });
        }
        if !glued.is_empty() {
            out.push(List { title: GLUE, most: None, first: glued.len(), rows: glued });
        }
    }
    if failed || h.loose {
        let rows = fix(p.part, h, kind == Some("joint_gap"), read.as_ref().map(|r| r.limit.0));
        out.push(List { title: vibration::FIX, most: None, first: rows.len(), rows });
    }
    out
}

/// What would help, from what of it is wrong: it comes off, it opens, or something in it gives way.
fn fix(part: &str, h: &Held, gap: bool, limit: Option<f64>) -> Vec<Row> {
    let row = |name: &str, words: String| Row::plain(name, String::new(), How::ToFix).under(words);
    let the = |p: &str| format!("the {}", lower(&tested::title(p)));
    if h.loose {
        let to = h.gaps.first().map_or("what it sits on".into(), |g| the(g.to));
        let has = if h.screws.is_empty() { "Add screws, glue or a weld between them." } else { "The screws do not hold it. Add more, or glue or weld it." };
        return vec![row("Fasten it", format!("Nothing keeps it on {to}. {has}"))];
    }
    if gap {
        let Some(g) = h.gaps.first() else { return vec![] };
        let mut out = vec![];
        let still = if g.lifts == g.to { part } else { g.to };
        if let Some((n, mm)) = h.tighter {
            let set = h.tight.map_or(0., |t| t.0);
            out.push((limit.is_some_and(|l| mm <= l), row("Tighten the screws more", format!("At {} N each instead of {} N, the gap is {}.", figures(n), figures(set), if mm >= 0.0005 { apart(mm) } else { "gone".into() }))));
        }
        out.push((true, match h.screws.is_empty() {
            true => row("Screw them together", format!("Nothing pulls {} and {} together here.", the(g.lifts), the(still))),
            false => row("Add a screw near the gap", format!("The {} is held down only where its screws are.", lower(&tested::title(g.lifts)))),
        }));
        out.push((true, row(&format!("Make {} thicker", the(g.lifts)), "It bends away. Twice as thick bends about 8 times less.".into())));
        // (What does not do it alone comes last.)
        out.sort_by_key(|x| !x.0);
        return out.into_iter().map(|x| x.1).collect();
    }
    let mut out = vec![];
    match &h.weak {
        Weak::Screw { size, pulled, takes, thread } => {
            let gives = if *thread { format!("Its thread pulls out at {} N", figures(*takes)) } else { format!("It takes {} N", figures(*takes)) };
            let set = h.tight.map_or(0., |t| t.0);
            // (Most of what is on it may be only what it was drawn up with.)
            if set > 0.7 * pulled && set > 0.5 * takes {
                out.push(row("Tighten the screws less", format!("They are tightened to {} N. {}.", figures(set), gives.replacen("Its", "The", 1).replacen("It takes", "One takes", 1))));
            }
            out.push(row("Use more screws, or bigger ones", format!("The {size} screw is pulled with {} N. {gives}.", figures(*pulled))));
        }
        weak => {
            if let Weak::Layers(pulled, hold) = weak {
                out.push(row("Print it another way up", format!("Its layers are pulled apart with {} MPa, and hold {} MPa.", figures(*pulled), figures(*hold))));
            }
            let over = h.used.first().zip(limit).map_or(1., |(u, l)| if l > 0. { l * u.1 / 100. } else { 1. });
            let over = if h.safety > 0. && over > 1. { over } else { 1. };
            let words = if over > 1. && over < 25. { format!("About {}× as thick where it is most stressed. A rib helps too.", figures((over.sqrt() * 20.).ceil() / 20.)) } else { "Thicker where it is most stressed, or with a rib.".into() };
            out.push(row("Make it thicker", words));
            if !h.screws.is_empty() {
                out.push(row("Spread the load", "More screws, or larger washers under their heads.".into()));
            }
        }
    }
    out
}

fn rest(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, of: &Asked, h: &Held) {
    let b = frame.build;
    let Some(m) = b.analysis.as_ref() else { return };
    let Some(index) = m.loads.iter().position(|c| c.name == of.case) else { return };
    let found = b.strength.iter().find(|s| s.part == of.part && s.case == of.case);
    let named = |all: &[&str]| all.iter().map(|p| tested::title(p)).enumerate().map(|(i, p)| if i > 0 { lower(&p) } else { p }).collect::<Vec<_>>().join(", ");
    if !h.others_loose.is_empty() {
        ui.add_space(2.);
        amber(ui, t, &format!("{} {} off: nothing keeps {} on.", named(&h.others_loose), if h.others_loose.len() > 1 { "come" } else { "comes" }, if h.others_loose.len() > 1 { "them" } else { "it" }));
        ui.add_space(6.);
    }
    ui.add_space(9.);
    if section(ui, t, "Assumptions", sim.assume_open) {
        sim.assume_open = !sim.assume_open;
    }
    reveal(ui, "assumptions", sim.assume_open, |ui| {
        // (What pushes on the others gets to it through them.)
        let mut facts: Vec<(&'static str, &'static str, String)> = vec![];
        for l in m.loads[index].loads.iter().filter(|l| l.part != of.part && !l.of_height && h.with.contains(&l.part.as_str())) {
            let way = if l.kind == ploceus_eval::loads::LoadKind::Force { format!(" {}", strength::way(l.direction)) } else { String::new() };
            facts.push((strength::arrow(l), "Load", format!("{}{way} on {}", answers::amount(l), lower(&tested::title(&l.part)))));
        }
        facts.push((icons::COMBINE, "Together with", named(&h.with)));
        let glued: Vec<&str> = h.gaps.iter().filter(|g| g.glue.is_some()).map(|g| g.to).collect();
        if !glued.is_empty() {
            facts.push((icons::DROPLET, "Glued to", named(&glued)));
        }
        for (what, n) in &h.screws {
            facts.push((icons::SCREW, "Screws", if *n > 1 { format!("{n} × {what}") } else { what.clone() }));
        }
        if let Some((n, said)) = h.tight {
            facts.push((icons::SCREW, "Tightened to", format!("{} N each{}", figures(n), if said { "" } else { ", a guess" })));
            facts.push((icons::SCREW, "Hardest pull on one", format!("{} N", figures(h.pulled))));
            if h.long_enough {
                facts.push((icons::SCREW, "Screw length", "Long enough, a guess".into()));
            }
        }
        let mut also = strength::Also { facts, ..Default::default() };
        if h.gaps.iter().any(|g| g.glue.is_none()) {
            also.counts.push("Parts pressing on each other".into());
            also.counts.push("Sliding and friction".into());
        }
        also.not.extend(h.without.iter().map(|p| tested::title(p)));
        strength::assumptions(ui, t, sim, b, index, of.part, found, also);
        ui.add_space(14.);
    });
    strength::solver(ui, t, sim, b, of.part, &[("Method", "Contact FEA")]);
}

#[cfg(test)]
mod tests {
    use super::*;

    const LID: &str = "design d \"d\"\nprinter { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG, infill: 100 }\npart base {\n  block = box(60, 40, h: 12)\n  pilots = cut hole(d: 3.3, depth: 10) on block.top at {x: -20, y: -10}, {x: -20, y: 10}\n}\npart arm {\n  bar = box(100, 40, h: 6) at {x: 20, y: 0, z: 12}\n  screws = cut hole(M4 clearance) on bar.top at {x: -20, y: -10}, {x: -20, y: 10} through\n}\nfixed base.block.bottom\nload 25 N on arm.bar.side(+x) toward +z\n";

    fn told(src: &str) -> (Build, Arc<Told>) {
        let b = crate::real::test(src, std::path::Path::new("design.weave"), &[]);
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let a = study::of_check(&b, 0).expect(&b.checks[0].detail);
        let f = study::field(&b, src, None, &a).unwrap();
        (b, f.told.clone().unwrap())
    }

    #[test]
    fn a_gap_is_where_the_check_has_it_and_seen_from_its_side() {
        let (b, t) = told(&format!("{LID}check joint_gap(arm, base) <= 0.05 mm\n"));
        let h = t.held.as_ref().unwrap();
        assert_eq!((h.gaps[0].to, h.gaps[0].lifts, h.loose), ("base", "arm", false));
        assert!(b.checks[0].detail.contains(&format!("is {} mm", figures(h.gaps[0].mm))), "{} not in {}", h.gaps[0].mm, b.checks[0].detail);
        // At the far edge of what it lies on, from the front.
        let s = &t.spots[h.used.len()];
        assert!(s.at.x > 25. && s.at.y < -15. && s.normal.dot(-Vec3::Y) > 0.99, "{s:?}");
        // Its screws are far from there: drawing them up more was tried, and is no help.
        assert!(h.tighter.is_none() && h.screws == [("M4 into base".to_string(), 2)] && h.tight.is_some_and(|t| !t.1) && h.long_enough, "{h:?}");
        let names: Vec<_> = fix("arm", h, true, Some(0.05)).into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["Add a screw near the gap", "Make the arm thicker"]);
    }

    /// What the page says to do about that gap does help: to a twentieth of a millimetre, from more than one.
    #[test]
    fn a_screw_near_the_gap_closes_it() {
        let more = LID.replace("{x: -20, y: 10}", "{x: -20, y: 10}, {x: 22, y: 0}");
        assert_eq!(crate::real::test(&format!("{more}check joint_gap(arm, base) <= 0.1 mm\n"), std::path::Path::new("design.weave"), &[]).checks[0].pass, Some(true));
    }

    #[test]
    fn the_place_most_used_is_what_the_check_says_and_none_is_over_it() {
        let (b, t) = told(&format!("{LID}check assembly_safety(arm) >= 1.5\n"));
        let h = t.held.as_ref().unwrap();
        assert!(b.checks[0].detail.contains(&format!("is {}", figures(h.safety))), "{} not in {}", h.safety, b.checks[0].detail);
        assert!((h.used[0].1 - 100. / h.safety).abs() < 0.1 && h.used.iter().all(|u| u.1 <= h.used[0].1), "{:?}", h.used);
    }

    #[test]
    fn one_that_nothing_holds_comes_off_and_has_no_places() {
        let loose = "design d \"d\"\nprinter { nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }\npart pot { body = box(50, 40, h: 20) }\npart lid { plate = box(50, 40, h: 5) at {x: 0, y: 0, z: 20} }\nfixed pot.body.bottom\nload 10 N on lid.plate.bottom toward +z\ncheck assembly_safety(lid) >= 2\n";
        let (_, t) = told(loose);
        let h = t.held.as_ref().unwrap();
        assert!(h.loose && t.spots.is_empty(), "{:?}", t.spots);
        let all = fix("lid", h, false, Some(2.));
        assert!(all.len() == 1 && all[0].name == "Fasten it" && all[0].words.starts_with("Nothing keeps it on the pot."), "{all:?}");
    }

    #[test]
    fn what_gives_first_is_read_from_the_words_of_the_solve() {
        let screw = weak("the M3 screw `lid.screws`: drawn up with 1500 N, pulled with 1504 N and pushed sideways with 26.5 N, where its thread pulls out at 1397 N");
        assert_eq!(screw, Weak::Screw { size: "M3".into(), pulled: 1504., takes: 1397., thread: true });
        let steel = weak("the M4x20 screw `a.b`: drawn up with 10 N, pulled with 99 N and pushed sideways with 2 N, where steel of class 8.8 takes 7025 N and 4215 N");
        assert_eq!(steel, Weak::Screw { size: "M4".into(), pulled: 99., takes: 7025., thread: false });
        assert_eq!(weak("against its layers coming apart: pulled at 1.66 MPa, they hold 32"), Weak::Layers(1.66, 32.));
        assert_eq!(weak("against PETG yield 30.1 MPa"), Weak::Stress);
    }
}
