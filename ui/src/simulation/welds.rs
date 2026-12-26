//! What a part's page has only for its welds: what they are held against to pick from (one load, or
//! that load over and over), how hard each works, what to do about one that gives, and what all that
//! assumes.
use super::answers::{self, Answer, figures, lower};
use super::panel::*;
use super::strength;
use super::study::{self, Asked, Told};
use super::tested::{self, Bar, How, Pick, Row, Tested};
use super::vibration::{self, List, Shown};
use super::*;
use ploceus_eval::Model;
use ploceus_eval::welds::{Kind, Weld};
use ploceus_lang::ast::Item;
use std::sync::Arc;

/// Something else in the place of a weld.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Other {
    /// A bead with legs this long, mm.
    Bead(f64),
    Through,
    /// Right through, and looked through for gaps.
    Checked,
}

/// One weld of the page's part.
#[derive(Clone, Debug)]
pub struct Seam {
    /// What it joins that part to, and which of the two stands on the other.
    pub to: &'static str,
    pub stands: &'static str,
    pub kind: Kind,
    /// How long it is, and how thick the thinner part, mm.
    pub length: f64,
    pub thin: f64,
    /// Of what it takes, once or as often as is asked, %.
    pub used: f64,
    /// What goes through it, N.
    pub force: f64,
    /// The part that gives right beside it, before the weld does.
    pub beside: Option<&'static str>,
    pub one_side: bool,
    /// What would hold in its place, and how much of that is used then. (Tried on the design.)
    pub better: Option<(Other, f64)>,
    pub tried: bool,
}

/// The welds of one part: in the order of `Told::spots`, the one that works hardest first.
#[derive(Clone, Debug)]
pub struct Welded {
    pub seams: Vec<Seam>,
    pub cycles: Option<f64>,
    pub aluminium: bool,
    pub care: Vec<&'static str>,
    /// All that was solved as one piece with it.
    pub with: Vec<&'static str>,
}

/// The least the checks of the design ask of this.
pub(super) fn needs(b: &Build, a: &Asked) -> Option<f64> {
    let of = (0..b.checks.len()).filter(|&i| study::of_check(b, i).as_ref() == Some(a));
    of.filter_map(|i| answers::limit(&b.checks[i].text).filter(|l| !l.0).and_then(|l| answers::quantity(l.1))).map(|q| q.0).max_by(f64::total_cmp)
}

/// The design without its checks and with one weld made another way.
fn with(src: &str, w: &Weld, other: Other) -> Option<String> {
    let (file, _) = ploceus_lang::parser::parse(src);
    let mut cuts: Vec<(u32, u32, String)> = vec![];
    for it in &file.items {
        match it {
            Item::Check { span, .. } | Item::Require { span, .. } => cuts.push((span.start, span.end, String::new())),
            // (One of a file it includes is not to be found here.)
            Item::Weld { a, b, size, span, .. } if *span == w.span => {
                let said = |e: &ploceus_lang::ast::Expr| src.get(e.span.start as usize..e.span.end as usize);
                match (other, size) {
                    (Other::Bead(leg), Some(s)) => cuts.push((s.span.start, s.span.end, format!("{leg} mm"))),
                    (Other::Bead(_), None) => return None,
                    _ => cuts.push((span.start, span.end, format!("weld {} to {} butt{}", said(a)?, said(b)?, if other == Other::Checked { " checked" } else { "" }))),
                }
            }
            _ => {}
        }
    }
    if !cuts.iter().any(|c| !c.2.is_empty()) {
        return None;
    }
    cuts.sort_by_key(|c| std::cmp::Reverse(c.0));
    let mut out = src.to_string();
    for (from, to, put) in cuts {
        out.replace_range(from as usize..to as usize, &put);
    }
    Some(out)
}

/// Whether a weld is written in this file, for it to be tried another way.
pub(super) fn here(src: &str, w: &Weld) -> bool {
    with(src, w, Other::Through).is_some()
}

/// What in the place of a weld that gives would hold, by building the design with it: a bead as much
/// larger as it takes (none much larger than the part is thick), or one right through.
pub(super) fn better(src: &str, dir: Option<&std::path::Path>, m: &Model, a: &Asked, w: &Weld, cycles: Option<f64>, (safety, need): (f64, f64)) -> Option<(Other, f64)> {
    let mut all = vec![];
    if let Kind::Fillet(leg) = w.kind {
        let most = 1.2 * w.thick.0.min(w.thick.1);
        // (And no smaller than melts in.)
        let least = ploceus_sim::welds::least_leg(w.thick.0.min(w.thick.1)).min(most.floor());
        let larger = (leg * need / safety).ceil().max(leg + 1.).max(least);
        if larger <= most {
            all.push(Other::Bead(larger));
        }
        all.push(Other::Through);
    }
    if cycles.is_some() && w.kind != (Kind::Butt { checked: true }) {
        all.push(Other::Checked);
    }
    let at = m.welds.iter().position(|x| x.span == w.span)?;
    all.into_iter().find_map(|other| {
        let next = ploceus_eval::evaluate_in(&with(src, w, other)?, dir);
        if next.errors() > 0 {
            return None;
        }
        let r = ploceus_eval::welds::welded(&next, a.part, &a.case, cycles, a.fine).ok()?;
        let u = r.welds.iter().find(|u| u.weld == at)?;
        let holds = if cycles.is_some() { u.tires?.0 } else { u.least().0 };
        (holds >= need).then_some((other, 100. / holds))
    })
}

/// Which of the two parts of a weld stands on the other: the one its bead goes up.
pub(super) fn stands(b: &Build, w: &Weld) -> &'static str {
    let named = |n: &str| b.part(n);
    let mid = w.beads.first().map(|(x, _)| {
        let v = |p: [f64; 3]| Vec3::from(p.map(|x| x as f32));
        v(x.at(0.5)) + v(x.up) - 0.5 * v(x.out)
    });
    let on = |p: &&crate::real::Part| mid.is_some_and(|m| m.cmpge(p.lo - 0.01).all() && m.cmple(p.hi + 0.01).all());
    let all = [named(&w.names.0), named(&w.names.1)];
    all.iter().flatten().copied().find(on).or(all[0]).map_or("", |p| p.name)
}

/// What the page listed last: it stays up until another card's is there.
#[derive(Clone, Default)]
pub(super) struct Seen {
    part: &'static str,
    of: Option<Asked>,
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
pub(super) fn page(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, p: &Tested, a: &Answer, mut told: Option<&Arc<Told>>, actions: &mut Actions) {
    let b = frame.build;
    let cards: Vec<Row> = p.blocks.iter().filter(|x| x.title == tested::WELDED).flat_map(|x| x.rows.clone()).collect();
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
    if of.is_some() && refused(ui, t, sim, frame, a, actions) {
        return;
    }
    if let (Some(f), Some(of), Some(w)) = (told, of, told.and_then(|f| f.welded.as_ref())) {
        let read = on.and_then(|i| answers::reading(&b.checks[i], &frame.reads[i])).filter(|r| r.limit.0 > 0. && !r.less);
        let mut lists = lists(b, p.part, w, &f.spots, read.map(|r| 100. / r.limit.0));
        // (Where another of its cards fails, what to do is said there.)
        if p.how == How::Fails {
            lists.retain(|l| l.title != tested::SUGGESTION);
        }
        let same = sim.welded.part == p.part;
        vibration::put(&mut sim.welded.lists, lists, None, same);
        (sim.welded.part, sim.welded.of, sim.welded.told) = (p.part, Some(of), Some(f.clone()));
    }
    // (A weld nobody asked about, listed for how it is made.)
    if cards.is_empty() && sim.source.is_none() {
        for (n, x) in p.blocks.iter().enumerate() {
            parts::block(ui, t, sim, frame, a, x, n == 0);
        }
        return;
    }
    let seen = sim.welded.clone();
    if seen.part != p.part {
        let r = parts::boxed(ui, t, parts::PLACE);
        widgets::spinner(ui, r.left_center() + vec2(19., 0.), 13., t.muted);
        ui.painter().text(r.left_center() + vec2(33., 0.), Align2::LEFT_CENTER, "Pulling on the welds…", sans(13., 500), t.text2);
        ui.add_space(8.);
        return;
    }
    vibration::shown(ui, t, sim, p.part, &seen.lists);
    // (Its warnings are listed with those.)
    for (n, x) in p.blocks.iter().filter(|x| !matches!(x.title.as_str(), tested::WELDED | tested::SUGGESTION)).enumerate() {
        parts::block(ui, t, sim, frame, a, x, n == 0 && cards.is_empty());
    }
    if let (Some(of), Some(w)) = (&seen.of, seen.told.as_ref().and_then(|f| f.welded.as_ref())) {
        rest(ui, t, sim, b, of, w);
    }
}

fn the(part: &str) -> String {
    format!("the {}", lower(&tested::title(part)))
}

/// What goes under the cards. `most`: how much of a weld may be used, %.
fn lists(b: &Build, part: &str, w: &Welded, spots: &[answers::Spot], most: Option<f64>) -> Vec<List> {
    let of = if w.cycles.is_some() { "limit" } else { "strength" };
    let scale = w.seams.iter().map(|s| s.used).fold(most.unwrap_or(0.), f64::max).min(field::MOST as f64) * 1.18;
    let row = |(k, (s, spot)): (usize, (&Seam, &answers::Spot))| {
        let bar = most.map(|l| Bar { has: s.used.min(field::MOST as f64), need: Some(l), less: true, scale });
        let how = most.map_or(How::Plain, |l| tested::against(s.used, l, s.used <= l * 1.0001));
        let words = match s.beside {
            Some(p) if w.cycles.is_none() => format!("{} gives first, softened by the heat.", tested::title(&format!("the {p}"))),
            Some(p) => format!("{} cracks first, beside the weld.", tested::title(&format!("the {p}"))),
            None => String::new(),
        };
        Row { bar, pick: Pick::Spot(k), ..Row::plain(&spot.name, spot.value.clone(), how).under(words) }
    };
    let rows: Vec<Row> = w.seams.iter().zip(spots).enumerate().map(row).collect();
    let said = most.map_or(format!("Of its {of}"), |l| format!("At most {}% of its {of}", figures(l)));
    let mut out = vec![List { title: vibration::STRESSED, most: Some(said), first: rows.len(), rows }];
    let poor: Vec<(usize, &'static str, Poor)> = b.diags.iter().filter_map(|d| says(b, d)).filter_map(|p| {
        let to = if p.parts.0 == part { p.parts.1 } else if p.parts.1 == part { p.parts.0 } else { return None };
        Some((w.seams.iter().position(|s| s.to == to)?, to, p))
    }).collect();
    let least = |k: usize| poor.iter().find(|p| p.0 == k).and_then(|p| p.2.least.as_deref());
    let gives: Vec<Row> = w.seams.iter().enumerate().filter(|(_, s)| most.is_some_and(|l| s.used > l * 1.0001)).flat_map(|(k, s)| fix(s, w.cycles.is_some(), w.seams.len() > 1, least(k)).into_iter().map(move |r| Row { pick: Pick::Spot(k), ..r })).collect();
    // (While one gives, that comes first: how the welds could be made better waits until they hold.)
    if !gives.is_empty() {
        out.push(List { title: vibration::FIX, most: None, first: gives.len(), rows: gives });
        return out;
    }
    let mut other: Vec<Row> = poor.into_iter().map(|(k, to, p)| {
        Row { pick: Pick::Spot(k), ..Row::plain(&p.named(Some(to).filter(|_| w.seams.len() > 1)), String::new(), How::Plain).under(p.words) }
    }).collect();
    other.extend(w.care.iter().map(|c| {
        let c = c.strip_prefix("heat it to ").and_then(|c| c.split_once(" before welding and "));
        let words = c.map_or(String::new(), |(to, then)| format!("To {to}, then {then}. Otherwise it can crack as it cools."));
        Row::plain("Heat it before welding", String::new(), How::Plain).under(words)
    }));
    if !other.is_empty() {
        out.push(List { title: tested::SUGGESTION, most: None, first: other.len(), rows: other });
    }
    out
}

/// What would help one that gives: what was tried and holds, or else what takes load off it.
/// `least`: how large its bead has to be to melt in, where it is not.
fn fix(s: &Seam, often: bool, several: bool, least: Option<&str>) -> Vec<Row> {
    let row = |name: String, words: String| Row::plain(&name, String::new(), How::ToFix).under(words);
    let of = if often { "limit" } else { "strength" };
    let to = if several { format!(" to {}", the(s.to)) } else { String::new() };
    if let Some((other, used)) = s.better {
        let then = format!("It then uses {}% of its {of}.", figures(used));
        return vec![match other {
            Other::Bead(leg) => {
                let was = if let Kind::Fillet(l) = s.kind { format!("Instead of {} mm. ", figures(l)) } else { String::new() };
                row(format!("Make the weld{to} {} mm", figures(leg)), was + &then)
            }
            Other::Through => row(format!("Weld right through{to}"), format!("A butt weld, not a bead in the corner. {then}")),
            Other::Checked if matches!(s.kind, Kind::Butt { .. }) => row(format!("Check the weld{to} for gaps"), format!("With X-ray or ultrasound: cracks start at gaps inside. {then}")),
            Other::Checked => row(format!("Weld right through{to}"), format!("A butt weld, checked for gaps with X-ray or ultrasound. {then}")),
        }];
    }
    // (Of several, by which: the part that is welded is one, the place on it another.)
    let by = |p: &str| if several && p != s.to { format!(" at {}", the(s.to)) } else { String::new() };
    // (Of the bead itself all is said in one line.)
    let bead = match (least, s.tried) {
        (Some(mm), true) => format!("Make the weld {mm} mm too. That alone is not enough."),
        (Some(mm), false) => format!("Make the weld {mm} mm too."),
        (None, true) if matches!(s.kind, Kind::Fillet(_)) => "A bigger weld alone is not enough.".into(),
        _ => String::new(),
    };
    let mut out = vec![];
    if s.one_side {
        out.push(row(format!("Weld the other side too{to}"), "With a bead on one side only, it bends open there.".into()));
    }
    // (What helps the weld is that its sides are further apart.)
    match s.beside {
        Some(p) => out.push(row(format!("Make {} thicker{}", the(p), by(p)), bead)),
        None if matches!(s.kind, Kind::Butt { .. }) => out.push(row(format!("Make both parts thicker{}", by("")), "A weld right through is as thick as they are.".into())),
        None => out.push(row(format!("Make {} thicker{}", the(s.stands), by(s.stands)), bead)),
    }
    // (Two that lie end to end have no corner.)
    if matches!(s.kind, Kind::Fillet(_)) {
        out.push(row(format!("Add a gusset{}", by("")), "A plate in the corner, welded to both, takes load off this weld.".into()));
    }
    out
}

/// A weld that is not made well: the two parts, what to do, and why.
pub(super) struct Poor {
    pub parts: (&'static str, &'static str),
    name: &'static str,
    pub words: String,
    /// The least its bead is to be, mm, where it is too small to melt in.
    least: Option<String>,
}

impl Poor {
    /// What to do, on the page of one of the two: the weld to the other.
    pub fn named(&self, to: Option<&str>) -> String {
        self.name.replace("{}", &to.map(|p| format!(" to {}", the(p))).unwrap_or_default())
    }
}

pub(super) fn says(b: &Build, d: &crate::real::Diag) -> Option<Poor> {
    if d.code != "W0645" {
        return None;
    }
    let (names, what) = d.message.strip_prefix("weld ")?.split_once(": ")?;
    let (x, y) = names.split_once(" to ")?;
    let (x, y) = (b.part(x)?.name, b.part(y)?.name);
    let number = |s: &str| s.split(|c: char| !(c.is_ascii_digit() || c == '.')).find(|n| n.parse::<f64>().is_ok()).map(str::to_string);
    let better = d.fix.as_deref().filter(|f| f.starts_with("`fillet ")).and_then(number);
    let small = what.contains("too small for parts");
    let least = better.clone().filter(|_| small);
    let (name, words) = if small {
        ("Make the weld{} bigger", format!("{} mm or more, not {} mm. Parts this thick cool a small weld before it melts in.", better?, number(what)?))
    } else if what.contains("is large for a part") {
        ("Make the weld{} smaller", format!("{} mm, not {} mm. It can melt through the thinner part, and is no stronger.", better?, number(what)?))
    } else if what.starts_with("the two are flush") {
        ("Weld both sides{}", format!("The two parts are flush, so only one side has a corner. Let {} stick out past it.", the(y)))
    } else {
        ("Leave more room for the weld{}", format!("Part of the corner is too tight for a {} mm weld.", number(what.rsplit(" for a ").next()?)?))
    };
    Some(Poor { parts: (x, y), name, words, least })
}

/// "5 mm fillet, 104 mm long".
fn made(s: &Seam) -> String {
    match s.kind {
        Kind::Fillet(leg) => format!("{} mm fillet, {} mm long", figures(leg), figures(s.length.round())),
        Kind::Butt { checked } => format!("Right through {} mm{}", figures(s.thin), if checked { ", checked" } else { "" }),
    }
}

fn rest(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, of: &Asked, w: &Welded) {
    let Some(m) = b.analysis.as_ref() else { return };
    let Some(index) = m.loads.iter().position(|c| c.name == of.case) else { return };
    let found = b.strength.iter().find(|s| s.part == of.part && s.case == of.case);
    ui.add_space(9.);
    if section(ui, t, "Assumptions", sim.assume_open) {
        sim.assume_open = !sim.assume_open;
    }
    reveal(ui, "assumptions", sim.assume_open, |ui| {
        // (What pushes on the others gets to it through them.)
        let mut facts: Vec<(&'static str, &'static str, String)> = vec![];
        for l in m.loads[index].loads.iter().filter(|l| l.part != of.part && !l.of_height && w.with.contains(&l.part.as_str())) {
            let way = if l.kind == ploceus_eval::loads::LoadKind::Force { format!(" {}", strength::way(l.direction)) } else { String::new() };
            facts.push((strength::arrow(l), "Load", format!("{}{way} on {}", answers::amount(l), lower(&tested::title(&l.part)))));
        }
        if let Some(n) = w.cycles {
            facts.push((icons::FATIGUE, "Comes and goes", fatigue::times(n)));
        }
        let several = w.seams.len() > 1;
        for s in &w.seams {
            let to = lower(&tested::title(s.to));
            facts.push((icons::WELD, "Weld", format!("{}{}", made(s), if several { format!(", to {to}") } else { String::new() })));
            facts.push((icons::WELD, "Load through it", format!("{} N", figures(s.force))));
        }
        let mut also = strength::Also { facts, ..Default::default() };
        also.counts.push(if w.aluminium { "Safety margin of Eurocode 9" } else { "Safety margin of Eurocode 3" }.into());
        if w.seams.iter().any(|s| matches!(s.kind, Kind::Fillet(_))) {
            also.counts.push("Weak ends of each weld".into());
        }
        if w.aluminium {
            also.counts.push("Metal softened by the heat".into());
        }
        also.not.push("Badly made welds".into());
        if w.cycles.is_some() {
            also.said.push("Repeated loads");
        }
        strength::assumptions(ui, t, sim, b, index, of.part, found, also);
        ui.add_space(14.);
    });
    strength::solver(ui, t, sim, b, of.part, &[("Method", "Solid FEA"), ("Welds judged by", if w.aluminium { "Eurocode 9" } else { "Eurocode 3" })]);
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIB: &str = "design d \"d\"\npart base material S235 { plate = box(120, 80, h: 10) }\npart rib material S235 { r = box(60, 10, h: 160) at {x: 0, y: 0, z: 10} }\nweld rib to base fillet 3 mm\nfixed base.plate.bottom\nload 1500 N on rib.r.top toward +y\n";
    const ARM: &str = "design d \"d\"\npart post material s235 { p = box(50, 50, h: 160) at {x: -30, y: 0, z: 10} }\npart arm material s235 { a = box(110, 40, h: 12) at {x: 50, y: 0, z: 130} }\nfixed post.p.bottom\nload 4500 N on arm.a.side(+x) toward -z\nweld arm to post fillet 5 mm\n";

    fn told(src: &str) -> (Build, Welded, Vec<answers::Spot>) {
        let b = crate::real::build(src, std::path::Path::new("design.weave"));
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let a = study::of_check(&b, 0).expect(&b.checks[0].detail);
        let f = study::field(&b, src, None, &a).unwrap();
        let t = f.told.clone().unwrap();
        (b, t.welded.clone().unwrap(), t.spots.clone())
    }
    fn titles(b: &Build, part: &str, w: &Welded, s: &[answers::Spot], most: f64) -> Vec<(&'static str, Vec<String>)> {
        lists(b, part, w, s, Some(most)).into_iter().map(|l| (l.title, l.rows.into_iter().map(|r| r.name).collect())).collect()
    }

    #[test]
    fn a_larger_bead_is_advised_only_where_the_design_holds_with_it() {
        let src = format!("{RIB}check weld_safety(rib) >= 2.5\n");
        let (b, w, s) = told(&src);
        assert_eq!(b.checks[0].pass, Some(false), "{}", b.checks[0].detail);
        let Some((Other::Bead(leg), used)) = w.seams[0].better else { panic!("{w:?}") };
        let next = crate::real::build(&src.replace("fillet 3 mm", &format!("fillet {leg} mm")), std::path::Path::new("design.weave"));
        assert!(next.checks[0].pass == Some(true) && next.checks[0].detail.contains(&format!("is {}", figures(100. / used))), "{leg} {used}: {}", next.checks[0].detail);
        assert_eq!(titles(&b, "rib", &w, &s, 40.), [("Most stressed", vec!["Weld to base".to_string()]), ("The fix", vec![format!("Make the weld {leg} mm")])]);
        // (That it is too small to melt in as well goes without saying: it is no longer.)
        assert!(next.diags.iter().all(|d| says(&next, d).is_none()) && titles(&b, "rib", &w, &s, 40.).len() == 2);
        // The corner by this one has no room for a larger bead: what helps is the part.
        let (b, w, s) = told(&format!("{ARM}check weld_safety(arm) >= 1.5\n"));
        assert!(b.checks[0].pass == Some(false) && w.seams[0].better.is_none() && w.seams[0].stands == "arm", "{w:?}");
        assert_eq!(titles(&b, "arm", &w, &s, 66.7)[1].1, ["Make the arm thicker", "Add a gusset"]);
        let thick = crate::real::build(&format!("{}check weld_safety(arm) >= 1.5\n", ARM.replace("h: 12", "h: 25")), std::path::Path::new("design.weave"));
        assert_eq!(thick.checks[0].pass, Some(true), "{}", thick.checks[0].detail);
    }

    #[test]
    fn a_weld_that_gives_has_one_answer_and_no_suggestion_beside_it() {
        // Too small to melt in as well, and making it larger is not enough.
        let (b, w, s) = told(&format!("{RIB}check weld_fatigue(rib, cycles: 1000000) >= 1\n"));
        let all = lists(&b, "rib", &w, &s, Some(100.));
        assert_eq!(all.iter().map(|l| l.title).collect::<Vec<_>>(), [vibration::STRESSED, vibration::FIX]);
        assert_eq!((all[1].rows[0].name.as_str(), all[1].rows[0].words.as_str()), ("Make the rib thicker", "Make the weld 5 mm too. That alone is not enough."));
    }

    #[test]
    fn a_weld_end_to_end_that_cracks_is_checked_for_gaps_or_made_thicker() {
        let strap = |n: f64| format!("design d \"d\"\npart left material s235 {{ l = box(80, 40, h: 8) at {{x: -40, y: 0, z: 0}} }}\npart right material s235 {{ r = box(80, 40, h: 8) at {{x: 40, y: 0, z: 0}} }}\nfixed left.l.side(-x)\nload {n} N on right.r.side(+x) toward +x\nweld left to right butt\ncheck weld_fatigue(right, cycles: 2000000) >= 1\n");
        for (n, advice) in [(14000., "Check the weld for gaps"), (40000., "Make both parts thicker")] {
            let (b, w, s) = told(&strap(n));
            assert_eq!(titles(&b, "right", &w, &s, 100.)[1].1, [advice], "{w:?}");
        }
    }

    #[test]
    fn metal_softened_beside_a_weld_is_what_gives_and_is_said() {
        let (b, w, s) = told("design d \"d\"\npart plate material al6061 { p = box(120, 80, h: 8) }\npart rib material al6061 { r = box(60, 8, h: 90) at {x: 0, y: 0, z: 8} }\nfixed plate.p.bottom\nload 900 N on rib.r.top toward +y\nweld rib to plate fillet 6 mm\ncheck weld_safety(rib) >= 1.5\n");
        assert!(w.aluminium && w.seams[0].beside == Some("rib"), "{w:?}");
        let all = lists(&b, "rib", &w, &s, Some(66.7));
        assert_eq!(all[0].rows[0].words, "The rib gives first, softened by the heat.");
        assert_eq!(all[1].rows[0].name, "Make the rib thicker");
    }

    #[test]
    fn a_weld_made_too_small_is_a_suggestion_on_both_its_parts() {
        let (b, w, s) = told(&format!("{RIB}check weld_safety(rib) >= 1\n"));
        for part in ["rib", "base"] {
            let w = Welded { seams: vec![Seam { to: if part == "rib" { "base" } else { "rib" }, ..w.seams[0].clone() }], ..w.clone() };
            let all = lists(&b, part, &w, &s, Some(100.));
            let last = all.last().unwrap();
            assert_eq!((last.title, last.rows[0].name.as_str()), (tested::SUGGESTION, "Make the weld bigger"));
            assert_eq!(last.rows[0].words, "5 mm or more, not 3 mm. Parts this thick cool a small weld before it melts in.");
        }
    }

    #[test]
    fn steel_that_cracks_as_it_cools_is_to_be_heated_first() {
        let (b, w, s) = told(&format!("{}check weld_safety(rib) >= 1\n", RIB.replace("S235", "chromoly")));
        let all = lists(&b, "rib", &w, &s, Some(100.));
        let r = all.last().unwrap().rows.last().unwrap();
        assert_eq!((r.name.as_str(), r.words.as_str()), ("Heat it before welding", "To 200–315 °C, then let it cool slowly. Otherwise it can crack as it cools."));
    }
}
