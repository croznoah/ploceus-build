//! The checks on `crate::studies`: how a part rings, what heat does to its strength, how it bends
//! a long way, how parts hold together, and what it has to spare.

use std::cell::RefCell;
use super::{Answer, Climate, Cx, Res, heat, named, positional, pt};
use crate::loads::LoadCase;
use crate::sim::g;
use crate::studies::{self, Ask, Glued, Ride, ShakenBy, Shaking, Shop, Studied, Want, Warm, WarmedBy};
use crate::value::{PartRef, Value};
use ploceus_geom::Vec3;
use ploceus_geom::math::Math;
use ploceus_lang::ast::{Arg, Expr, ExprKind};
use ploceus_lang::units::{Dim, ZERO_C, trim};

pub(crate) const NAMES: &[&str] = &[
    "natural_frequency", "resonance_gap", "shake_distance", "shake_stress", "shake_safety", "heat_stress", "heat_deflection", "heat_safety", "flex", "flex_strain", "flex_force", "assembly_stress", "assembly_safety", "joint_gap", "spare_material", "weld_safety", "weld_fatigue",
];

/// The named arguments each takes.
fn takes(name: &str) -> &'static [&'static str] {
    match name {
        "natural_frequency" => &["ignore", "case", "fine"],
        "resonance_gap" => &["ignore", "at", "case", "fine"],
        "shake_distance" | "shake_stress" | "shake_safety" => &["at", "by", "along", "damping", "lasts", "ignore", "case", "fine"],
        "heat_stress" | "heat_deflection" | "heat_safety" => &["at", "case", "fine"],
        "flex" | "flex_strain" | "flex_force" => &["ignore", "case", "fine"],
        "weld_safety" => &["case", "fine"],
        "weld_fatigue" => &["cycles", "case", "fine"],
        "spare_material" => &["safety", "bend", "along", "hole", "case", "fine"],
        _ => &["glued", "tight", "ignore", "case", "fine"],
    }
}

pub(crate) fn only(name: &str, args: &[Arg], takes: &[&str]) -> Res<()> {
    match args.iter().find_map(|a| a.name.as_ref().filter(|n| !takes.contains(&n.name.as_str()))) {
        Some(n) => Err(format!("`{name}` has no `{}`; it takes {}", n.name, takes.iter().map(|t| format!("`{t}:`")).collect::<Vec<_>>().join(", "))),
        None => Ok(()),
    }
}

/// How a bend past what the material takes is said.
pub(crate) const TEARS: &str = ": it cracks or stays bent";

/// Worked out, with its value: more of it is worse, or less is.
/// Begins what is said of a figure that keeps its limit by less than it may be off by.
const UNPROVEN: &str = "\u{2}";

struct Found {
    value: f64,
    dim: Dim,
    detail: String,
    /// The case it is of, and what a picture of it needs to know.
    case: String,
    ask: Ask,
    /// How far off it may be, where its own solve says so.
    off: Option<Option<f64>>,
}

pub(crate) fn check(cx: &Cx, text: &str, name: &str, args: &[Arg], limit: Option<Value>, less: bool) -> Res<Answer> {
    only(name, args, takes(name))?;
    if crate::sim::reduced_only() {
        return Err("not worked out while sizes are being tried out (`ploceus optimize`): build the design to have it".into());
    }
    let first = (if name == "joint_gap" { positional(args).into_iter().next() } else { super::sole(name, args)? }).ok_or_else(|| format!("`{name}` needs a part: `{name}(bracket)`"))?;
    let i = cx.part_arg(first)?;
    // `ignore: [groove]`: asked of the part built without those.
    if let Some((e, file)) = named(args, "ignore").zip(cx.file) {
        let plain = crate::sim::without(cx.ev, file, i, e)?;
        let mut own = Cx::new(&plain.ev, cx.model);
        own.file = cx.file;
        let args: Vec<Arg> = args.iter().filter(|a| a.name.as_ref().is_none_or(|n| n.name != "ignore")).cloned().collect();
        let got = asked(&own, text, name, &args, i, limit, less, Some(&plain.cases));
        cx.diags.borrow_mut().append(&mut own.diags.borrow_mut());
        return got.map(|a| match a {
            Answer::Measure(v, d, detail) => Answer::Measure(v, d, detail + &plain.said),
            a => a,
        });
    }
    asked(cx, text, name, args, i, limit, less, None)
}

#[allow(clippy::too_many_arguments)]
fn asked(cx: &Cx, text: &str, name: &str, args: &[Arg], i: usize, limit: Option<Value>, less: bool, loads: Option<&[LoadCase]>) -> Res<Answer> {
    let mut shop = Shop::building(cx.ev, cx.model);
    if let Some(l) = loads {
        shop.loads = l;
    }
    let part = cx.ev.parts[i].name.clone();
    let limit = match limit {
        Some(Value::Num(x, _)) => Some(x),
        _ => None,
    };
    let case = case_name(args)?;
    let a = Asked { cx, shop: &shop, name, args, part: &part, i, case: case.as_deref(), limit, less, asking: RefCell::new(None) };
    let f = match name {
        "natural_frequency" | "resonance_gap" => a.rings(),
        "shake_distance" | "shake_stress" | "shake_safety" => a.shakes(),
        "heat_stress" | "heat_deflection" | "heat_safety" => a.hot(),
        "flex" | "flex_strain" | "flex_force" => a.bends(),
        "spare_material" => a.spare(),
        "weld_safety" | "weld_fatigue" => a.welded(),
        _ => a.holds(),
    }
    ?;
    cx.studied.borrow_mut().push(Studied { check: text.into(), part, case: f.case, ask: f.ask });
    Ok(Answer::Measure(f.value, f.dim, f.detail))
}

fn case_name(args: &[Arg]) -> Res<Option<String>> {
    match named(args, "case").map(|e| &e.kind) {
        None => Ok(None),
        Some(ExprKind::Name(n) | ExprKind::Str(n)) => Ok(Some(n.clone())),
        _ => Err("`case` names a load case: `case: lean`".into()),
    }
}

struct Asked<'a, 'b> {
    cx: &'a Cx<'b>,
    shop: &'a Shop<'a>,
    name: &'a str,
    args: &'a [Arg],
    part: &'a str,
    i: usize,
    case: Option<&'a str>,
    limit: Option<f64>,
    less: bool,
    /// What is being solved now: the case, and what of it.
    asking: RefCell<Option<(String, Ask)>>,
}

/// How well it is known what only friction holds: it is looked for on a rough mesh, which gives what slides
/// straight to a hair and what turns about a screw to a few hundredths.
const HELD: f64 = 0.05;
const LETS_GO: &str = "its screws press it on no harder than they are tightened, and only friction keeps it from sliding or turning about them: another screw away from the first, thicker or tighter ones, or a step or pin it runs against";

impl Asked<'_, '_> {
    fn arg(&self, k: &str) -> Option<&Expr> {
        named(self.args, k)
    }

    fn asks(&self, case: &LoadCase, ask: Ask) {
        crate::kept::about(&format!("{ask:?}"));
        *self.asking.borrow_mut() = Some((case.name.clone(), ask));
    }

    /// What `f` finds once a finer mesh no longer changes it: where it keeps its limit, or misses it, by
    /// less than it may still be off by, that it is not proven.
    fn sure(&self, f: impl Fn(studies::Level) -> Res<Found>) -> Res<Found> {
        let first = f(0)?;
        let (mut x, off) = match first.off {
            Some(off) => (first, off),
            None => {
                let first = RefCell::new(Some(first));
                studies::settled(|level| match first.borrow_mut().take() {
                    Some(x) if level == 0 => Ok(x),
                    _ => f(level),
                }, |x| vec![x.value])?
            }
        };
        if let Some(l) = self.limit
            && let Err(w) = crate::sim::proven(x.value, l, self.less, off)
        {
            x.detail = format!("{UNPROVEN}not proven: {w}. It is {}{}", g(x.value), x.detail);
        } else if let Some(said) = Some(crate::sim::rough(x.value, off)).filter(|s| !s.is_empty()) {
            x.detail += &format!(" [{said}]");
        }
        Ok(x)
    }

    /// The worst of the cases.
    fn worst(&self, cases: &[&LoadCase], low_is_bad: bool, f: impl Fn(&LoadCase, studies::Level) -> Res<Found>) -> Res<Found> {
        // (`flex_force(clip) >= 5 N`: the case with the least is the one to judge.)
        let low_is_bad = if self.limit.is_some() { !self.less } else { low_is_bad };
        let mut worst: Option<Found> = None;
        // (One that fails for sure decides, whatever another could not say: why the first that could not did not.)
        let mut open: Option<String> = None;
        for c in cases {
            let about = format!("{} {} {:?} {} {} {c:?}", self.name, self.part, self.limit.map(f64::to_bits), self.less, self.inside(None));
            let x = crate::kept::answered(&about, || self.sure(|level| f(c, level)), |x| (x.value, &x.detail), |value, detail| {
                let dim = match self.name {
                    "natural_frequency" => Dim::FREQUENCY,
                    "heat_stress" | "assembly_stress" | "shake_stress" => Dim::PRESSURE,
                    "heat_deflection" | "flex" | "joint_gap" | "shake_distance" => Dim::LENGTH,
                    "flex_force" => Dim::FORCE,
                    _ => Dim::NONE,
                };
                let ask = self.asking.borrow().as_ref().expect("said before it is solved").1.clone();
                Found { value, dim, detail, case: String::new(), ask, off: None }
            });
            let mut x = match x {
                Ok(x) => match x.detail.strip_prefix(UNPROVEN) {
                    Some(w) => {
                        open.get_or_insert_with(|| format!("{w} [case {}]", c.name));
                        continue;
                    }
                    None => x,
                },
                Err(e) => {
                    open.get_or_insert(e);
                    continue;
                }
            };
            x.detail += &format!(" [case {}]", c.name);
            x.case = c.name.clone();
            if worst.as_ref().is_none_or(|w| if low_is_bad { x.value < w.value } else { x.value > w.value }) {
                worst = Some(x);
            }
        }
        if let Some(why) = open {
            let fails = |x: &Found| self.limit.is_some_and(|l| if self.less { x.value > l } else { x.value < l });
            if !worst.as_ref().is_some_and(fails) {
                return Err(why);
            }
        }
        // (Which of them it is comes first: a long line is cut off at its end.)
        if let Some(w) = worst.as_mut().filter(|_| cases.len() > 1) {
            w.detail = format!(" in case {}, the worst of {},{}", w.case, cases.len(), w.detail);
        }
        worst.ok_or_else(|| "no load case".into())
    }

    /// What to change, when the limit is not met.
    fn fix(&self, value: f64, how: impl FnOnce(f64) -> String) -> String {
        match self.limit {
            Some(l) if if self.less { value > l } else { value < l } => format!("; fix: {}", how(l)),
            _ => String::new(),
        }
    }

    /// What it is taken to be made of, and as warm as it is in this case.
    fn inside(&self, case: Option<&LoadCase>) -> String {
        let pm = &self.cx.ev.parts[self.i];
        (self.shop.mat)(pm).ok().map(|m| m.in_room(case.and_then(|c| c.room.as_ref()))).map_or(String::new(), |m| format!("{}{}", crate::sim::mat::inside_note(pm, &m).map_or(String::new(), |n| format!("; {} {}; assumes {n}", m.name, m.lies)), m.warm_note()))
    }

    /// What it shakes as one piece with.
    fn piece(&self) -> String {
        match &self.shop.piece(self.part)[1..] {
            [] => String::new(),
            with => {
                let names = self.shop.piece(self.part);
                let mut over: Vec<&str> = self.shop.loads.iter().filter(|c| self.case.is_none_or(|n| c.name == n)).flat_map(|c| self.shop.welded_over(&names, c)).collect();
                over.sort_unstable();
                over.dedup();
                let over = if over.is_empty() { String::new() } else { format!(", which hold{} it where {} said", if with.len() == 1 { "s" } else { "" }, over.iter().map(|w| format!("`fixed {w}`")).collect::<Vec<_>>().join(" and ") + if over.len() == 1 { " is" } else { " are" }) };
                format!("; one piece with {}, welded to it{over}", with.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(" and "))
            }
        }
    }

    /// What is fastened to it and has no known weight makes it swing slower and further than was worked out:
    /// only a limit that is missed already is sure.
    fn known(&self, hz: Option<f64>, unknown: &[String]) -> Res<()> {
        let Some(n) = unknown.first() else { return Ok(()) };
        if hz.zip(self.limit).is_some_and(|(hz, l)| !self.less && hz < l) {
            return Ok(());
        }
        Err(format!("`{n}` is fastened to `{}` and goes with it, but how heavy it is is not known, so how this swings is not: say it on its line, `part {n} bought weighs 340 g`, or give it a `material`{}", self.part, if unknown.len() > 1 { format!(" (and so {})", unknown[1..].iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")) } else { String::new() }))
    }

    // ---- How it rings

    fn rings(&self) -> Res<Found> {
        let at = match (self.name, self.arg("at")) {
            ("resonance_gap", None) => return Err(format!("what shakes it? `resonance_gap({}, at: 3000 rpm)` (a motor's or fan's speed, or `at: 50 Hz`)", self.part)),
            (_, None) => None,
            (_, Some(e)) => Some(self.speed(e)?),
        };
        let cases = self.shop.cases_of_piece(self.part, self.case)?;
        let piece = self.piece();
        self.worst(&cases, true, |c, level| {
            self.asks(c, Ask::Rings(at.as_ref().map(|a| a.0)));
            let v = studies::ring(self.shop, self.part, &c.name, at.as_ref().map(|a| a.0), level)?;
            if v.result.cut {
                crate::kept::passing();
            }
            let first = v.result.modes.first().ok_or("no way it rings was found")?;
            let all: Vec<String> = v.result.modes.iter().take(6).map(|m| g(m.hz)).collect();
            self.known(at.is_none().then_some(first.hz), &v.unknown)?;
            // (Held there too it rings faster: what is fast enough without is sure.)
            if let Some(n) = v.held.first()
                && !(at.is_none() && self.limit.is_some_and(|l| first.hz >= l))
            {
                return Err(format!("`{n}` is held and fastened to `{}` where that is not held itself, so it holds it there as well, which is not in this: alone it rings at {} Hz, and held there too faster. Where `{n}` holds it, say so: `fixed {}.<face> within x a..b`", self.part, g(first.hz), self.part));
            }
            let with = if v.carried.is_empty() {
                format!(", {} g and nothing on it (a weight on it, `load 200 g on {}.<feature>.<face>`, lowers this)", g(1000.0 * v.result.mass), self.part)
            } else {
                format!(", {} g with {}", g(1000.0 * v.result.mass), studies::on_it(&v.carried))
            };
            let short = if v.result.cut { "; stopped before the next ones" } else { "" };
            let stands = if c.supports.iter().filter(|s| s.part == self.part).all(|s| s.pushes) { "; taken as stuck to what it rests on: loose, it hops and rattles sooner" } else { "" };
            let tier = format!(" [its slowest ways to ring: {} Hz; {} quadratic tets{short}{piece}{stands}]{}", all.join(", "), v.result.mesh.tets.len(), self.inside(Some(c)));
            // (One it did not get to may be nearer.)
            if let Some((hz, said)) = at.as_ref().filter(|a| v.result.cut && v.result.modes.last().is_some_and(|m| m.hz < a.0)) {
                return Err(format!("How it rings of `{}` was stopped: it rings at {} Hz, and the ones near {said} ({} Hz) were not reached{}", self.part, all.join(", "), g(*hz), crate::sim::short_of_processor()));
            }
            Ok(match &at {
                None => Found {
                    value: first.hz,
                    dim: Dim::FREQUENCY,
                    case: String::new(),
                    off: None,
                    ask: Ask::Rings(None),
                    detail: format!(": it swings most at {}{with}{}{tier}", pt(Vec3 { x: first.peak.1[0], y: first.peak.1[1], z: first.peak.1[2] }), self.fix(first.hz, |l| stiffer(l / first.hz))),
                },
                Some((hz, said)) => {
                    let near = v.result.modes.iter().min_by(|a, b| (a.hz / hz - 1.0).abs().total_cmp(&(b.hz / hz - 1.0).abs())).expect("there is a first");
                    let gap = (near.hz / hz - 1.0).abs();
                    let more = ploceus_sim::modal::amplification(*hz, near.hz, v.damping);
                    Found {
                        value: gap,
                        dim: Dim::NONE,
                        case: String::new(),
                        off: None,
                        ask: Ask::Rings(Some(*hz)),
                        detail: format!(
                            " ({}% {} {said}: it rings at {} Hz there, and is shaken {}× as far as the same push would move it standing still, with {}% damping){with}{}{tier}",
                            g((1000.0 * gap).round() / 10.0),
                            if near.hz >= *hz { "above" } else { "below" },
                            g(near.hz),
                            g(more),
                            trim(100.0 * v.damping),
                            self.fix(gap, |l| stiffer((1.0 + l) * hz / near.hz)),
                        ),
                    }
                }
            })
        })
    }

    /// `3000 rpm` or `50 Hz`: in Hz, and as said.
    fn speed(&self, e: &Expr) -> Res<(f64, String)> {
        match self.cx.eval(e)? {
            Value::Num(x, Some(d)) if d == Dim::FREQUENCY && x > 0.0 => Ok((x, format!("{} Hz", g(x)))),
            Value::Num(x, Some(d)) if d == Dim::ANGULAR_VELOCITY && x > 0.0 => Ok((x / std::f64::consts::TAU, format!("{} rpm ({} Hz)", g(x * 30.0 / std::f64::consts::PI), g(x / std::f64::consts::TAU)))),
            o => Err(format!("`at` is a speed or a frequency, `3000 rpm` or `50 Hz`, got {}", o.describe())),
        }
    }

    // ---- Shaken

    /// What shakes it, as asked, and in words.
    fn shaking(&self) -> Res<(Shaking, String)> {
        let ways = || format!("`{0}({1}, at: 3000 rpm, by: 0.2 mm)` (what holds it moves that far each way; or `by: 2 gee`; without `by`, the case's loads push and pull), or `{0}({1}, by: truck)`", self.name, self.part);
        let ride = self.arg("by").and_then(|e| if let ExprKind::Name(n) = &e.kind { Ride::known(n) } else { None });
        let along = self.arg("along").map(|e| match self.cx.eval(e)? {
            Value::Dir(d) => heat::dir(&d).ok_or_else(|| "`along` is a direction, `+z`".to_string()),
            o => Err(format!("`along` is a direction, `+z`, got {}", o.describe())),
        }).transpose()?;
        let damping = self.arg("damping").map(|e| self.cx.num(e, Dim::NONE, "damping")).transpose()?;
        if damping.is_some_and(|d| !(0.001..=0.5).contains(&d)) {
            return Err("`damping` is how much of what shakes it the part swallows, 0.001 to 0.5 (`0.02` is 2%)".into());
        }
        let lasts = self.arg("lasts").map(|e| self.cx.num(e, Dim::TIME, "lasts")).transpose()?;
        if lasts.is_some_and(|t| t <= 0.0) {
            return Err("`lasts` is how long it is shaken for: `lasts: 2 h`".into());
        }
        let (by, said) = match (ride, self.arg("at")) {
            (Some(_), Some(_)) => return Err("a ride shakes at all speeds at once: leave out `at`".into()),
            (Some(r), None) => {
                let said = format!("{} ({} g over all speeds)", r.name, g(r.overall()));
                (ShakenBy::Ride(r), said)
            }
            (None, None) => return Err(format!("what shakes it? {}; the rides are {}", ways(), Ride::names())),
            (None, Some(e)) => {
                let (hz, at) = match &e.kind {
                    ExprKind::Range { lo, hi } => {
                        let (a, b) = (self.speed(lo)?, self.speed(hi)?);
                        if a.0 >= b.0 {
                            return Err("`at` goes from the slower speed to the faster one: `2000 rpm..4000 rpm`".into());
                        }
                        ((a.0, b.0), format!("anywhere from {} to {}", a.1, b.1))
                    }
                    // A part made is never just as stiff as the one worked out, so nor is where it rings.
                    _ => {
                        let (hz, at) = self.speed(e)?;
                        ((0.9 * hz, 1.1 * hz), format!("{at} (tried 10% either side, as what it rings at is never exact)"))
                    }
                };
                match self.arg("by") {
                    None => (ShakenBy::Loads(hz), format!("its loads pushing and pulling at {at}")),
                    Some(e) => match self.cx.eval(e).map_err(|m| format!("{m}; `by` is how far what holds it moves each way, `0.2 mm`, or how hard, `2 gee`; the rides ({}) go without `at`", Ride::names()))? {
                        Value::Num(x, Some(d)) if d == Dim::LENGTH && x > 0.0 => (ShakenBy::Distance(hz, x), format!("what holds it going {} mm each way at {at}", g(x))),
                        Value::Num(x, Some(d)) if d == Dim::ACCELERATION && x > 0.0 => (ShakenBy::Acceleration(hz, x), format!("what holds it shaken with {} g at {at}", g(x / ploceus_lang::units::G_MM))),
                        o => return Err(format!("`by` is how far what holds it moves each way, `0.2 mm`, or how hard, `2 gee`, got {}", o.describe())),
                    },
                }
            }
        };
        if along.is_some() && matches!(by, ShakenBy::Loads(_)) {
            return Err("without `by` the loads shake it, along their own way: leave out `along`".into());
        }
        Ok((Shaking { by, along, damping, lasts }, said))
    }

    fn shakes(&self) -> Res<Found> {
        let (by, said) = self.shaking()?;
        let mut cases = self.shop.cases_of_piece(self.part, self.case)?;
        let (piece, all) = (self.piece(), self.shop.piece(self.part));
        // (Its loads shake it: a case with none says nothing of that, unless no case has any.)
        if matches!(by.by, ShakenBy::Loads(_)) && self.case.is_none() {
            let some: Vec<&LoadCase> = cases.iter().copied().filter(|c| c.loads.iter().any(|l| all.contains(&l.part.as_str()) && !l.weight)).collect();
            if !some.is_empty() {
                cases = some;
            }
        }
        // (Its loads shake it, and so does what is on something that lies on it.)
        if matches!(by.by, ShakenBy::Loads(_))
            && let Some(why) = crate::loads::reached(&all, self.shop.loads, self.case)
        {
            return Err(why);
        }
        self.worst(&cases, self.name == "shake_safety", |c, level| {
            crate::kept::about(&said);
            self.asks(c, Ask::Shakes(by.clone()));
            let r = studies::shake(self.shop, self.part, &c.name, &by, level)?;
            if r.cut {
                crate::kept::passing();
            }
            let ride = matches!(by.by, ShakenBy::Ride(_));
            let way = r.along.map_or(String::new(), |a| {
                let k = [a.x, a.y, a.z].iter().position(|x| x.abs() > 0.999);
                format!(", along {}{}", k.map_or_else(|| pt(a), |k| ["x", "y", "z"][k].into()), if by.along.is_none() { " (the worst way)" } else { "" })
            });
            let near = r.rings.iter().copied().min_by(|a, b| (a / r.hz - 1.0).abs().total_cmp(&(b / r.hz - 1.0).abs())).unwrap_or(0.0);
            let what = if ride { format!("{said}{way}, judged at 3× its mean as such shaking is; it goes to and fro {} times a second", g(r.hz)) } else { format!("{said}{way}; worst at {} Hz, and it rings at {} Hz", g(r.hz), g(near)) };
            self.known(None, &r.unknown)?;
            let with = if r.carried.is_empty() { String::new() } else { format!(", with {}", studies::on_it(&r.carried)) };
            let tier = format!(" [{} ways of ringing, {}% damping{}; {} quadratic tets{piece}]{}", r.rings.len(), trim(100.0 * r.damping), if by.damping.is_none() { format!(" (assumed for {}; `damping: 0.03` to say)", r.material) } else { String::new() }, r.swing.mesh.tets.len(), self.inside(Some(c)));
            let ask = || Ask::Shakes(by.clone());
            // (Close to where it rings, being stiffer helps far more than being thicker does.)
            let ease = || {
                let away = if ride { "make it stiffer or lighter at its far end".to_string() } else { format!("move what it rings at ({} Hz) away from what shakes it: thicker where it bends, a rib, or held nearer its end", g(near)) };
                format!("{away}; or shake it less (rubber feet between it and what shakes)")
            };
            let more = |value, dim, detail| Found { value, dim, detail, case: String::new(), ask: ask(), off: r.off.filter(|_| dim != Dim::LENGTH) };
            Ok(match self.name {
                "shake_distance" => more(r.far.0, Dim::LENGTH, format!(" each way at {}, {what}{with}{}{tier}", pt(r.far.1), self.fix(r.far.0, |_| ease()))),
                "shake_stress" => more(r.stress.0, Dim::PRESSURE, format!(" each way at {}, {what}{with}{}{tier}", pt(r.stress.1), self.fix(r.stress.0, |_| ease()))),
                _ => {
                    let (s, at, tired) = r.safety();
                    let how = match (tired, r.tires.is_some()) {
                        (true, _) => format!("tiring it, {} times over", many(r.times)),
                        (_, true) => format!("bending or breaking it once ({} times over it takes {}×)", many(r.times), g(r.tires.map_or(0.0, |t| t.0))),
                        _ => format!("bending or breaking it once: how {} tires is not known", r.material),
                    };
                    more(s, Dim::NONE, format!(" at {}, {how}: shaken with {} MPa each way, {what}{with}{}{tier}", pt(at), g(r.stress.0), self.fix(s, |_| ease())))
                }
            })
        })
    }

    // ---- Hot

    /// How warm it is in a case: `at:`, or the heat solve, or the room.
    fn warm(&self, case: &LoadCase, under: Option<&(String, Climate)>) -> Res<(Warm, String, WarmedBy)> {
        if let Some(e) = self.arg("at") {
            let t = self.cx.num(e, Dim::TEMPERATURE, "at")? - ZERO_C;
            return Ok((Warm::Even(t), format!("all of it at {} °C", g(t)), WarmedBy::Even(t)));
        }
        let cl = &self.cx.climates;
        let (name, c): (String, Climate) = cl.iter().find(|(n, _)| *n == case.name).or(under).cloned().unwrap_or_default();
        if c.sources.is_empty() && c.held.is_empty() {
            let Some((t, what)) = &c.ambient else {
                return Err(format!("nothing heats `{0}`: say how warm it gets, `{1}({0}, at: 60 degC)`, or what heats it, `heat 5 W in <part>`, `heat 80 degC on {0}.<feature>.<face>`, `ambient car`", self.part, self.name));
            };
            return Ok((Warm::Even(*t), format!("all of it {what}"), WarmedBy::Even(*t)));
        }
        let run = heat::run(self.cx, &name, &c);
        let h = run.as_ref().as_ref().map_err(|e| e.clone())?;
        let k = h.parts.iter().position(|&p| p == self.i).ok_or_else(|| format!("`{}` is not in the heat solve", self.part))?;
        Ok((Warm::Solved(h.r.clone(), k), format!("warmed by {}", heat::heat_list(&c)), WarmedBy::Case(name)))
    }

    /// The heat a case is under that says nothing of it: what is written outside the cases, or in one that only says how warm it
    /// is. The warmest of those, and the coldest too: what is held at both ends is pulled as it shrinks, and forty degrees of frost
    /// are further from the 23 °C it was made at than forty of heat.
    fn warmest(&self) -> Vec<(String, Climate)> {
        let cl = &self.cx.climates;
        let alone: Vec<&(String, Climate)> = cl.iter().filter(|(n, _)| n == "main" || !self.shop.loads.iter().any(|c| c.name == *n)).collect();
        let of = if alone.is_empty() { cl.iter().collect() } else { alone };
        let warm = |(name, c): &(String, Climate)| {
            if c.sources.is_empty() && c.held.is_empty() {
                return c.ambient.as_ref().map_or(f64::NEG_INFINITY, |a| a.0);
            }
            let run = heat::run(self.cx, name, c);
            // (One that has no answer is the one to ask about.)
            run.as_ref().as_ref().ok().and_then(|h| Some(h.r.parts[h.parts.iter().position(|&p| p == self.i)?].max_c)).unwrap_or(f64::INFINITY)
        };
        if of.len() < 2 {
            return of.into_iter().cloned().collect();
        }
        // (Of two as warm the first.)
        let of: Vec<(f64, &(String, Climate))> = of.into_iter().map(|c| (warm(c), c)).collect();
        let (hot, cold) = (of.iter().rev().max_by(|a, b| a.0.total_cmp(&b.0)), of.iter().min_by(|a, b| a.0.total_cmp(&b.0)));
        hot.into_iter().chain(cold.filter(|c| hot.is_some_and(|h| h.0 != c.0))).map(|c| c.1.clone()).collect()
    }

    /// Each case that holds it, with the heat it is under: a case with heat, air or a room alone
    /// takes the loads and holds written outside the cases.
    fn warmed(&self) -> Res<Vec<LoadCase>> {
        let all = &self.cx.climates;
        let own: Vec<&String> = all.iter().map(|(n, _)| n).filter(|n| !self.shop.loads.iter().any(|c| c.name == **n)).collect();
        if self.arg("at").is_some() || own.is_empty() || self.case.is_some_and(|n| !own.iter().any(|o| *o == n)) {
            return Ok(self.shop.cases(self.part, self.case, false)?.into_iter().cloned().collect());
        }
        let main = self.shop.loads.iter().find(|c| c.name == "main");
        let of_heat = |m: &LoadCase| own.iter().filter(|o| self.case.is_none_or(|n| **o == n)).map(|n| LoadCase { name: (*n).clone(), ..m.clone() }).collect::<Vec<_>>();
        let mut out: Vec<LoadCase> = match self.case {
            Some(_) => Vec::new(),
            // (Outside the cases there is heat of its own, or that is no state it is ever in.)
            None => self.shop.cases(self.part, None, false)?.into_iter().filter(|c| c.name != "main" || all.iter().any(|(n, _)| n == "main")).cloned().collect(),
        };
        if let Some(m) = main {
            self.shop.cases(self.part, Some("main"), false)?;
            out.extend(of_heat(m));
        }
        if out.is_empty() { Err(format!("nothing holds `{0}` outside the load cases, and the ones with heat do not either: `fixed {0}.<feature>.<face>`", self.part)) } else { Ok(out) }
    }

    fn hot(&self) -> Res<Found> {
        let mut with_heat: Vec<(LoadCase, Option<(String, Climate)>)> = Vec::new();
        let others = if self.arg("at").is_some() { Vec::new() } else { self.warmest() };
        for c in self.warmed()? {
            if let Some(why) = crate::loads::reached(&[self.part], std::slice::from_ref(&c), None) {
                return Err(why);
            }
            if others.is_empty() || self.cx.climates.iter().any(|(n, _)| *n == c.name) {
                with_heat.push((c, None));
                continue;
            }
            // (Each named, so that the answers of the two are kept apart.)
            with_heat.extend(others.iter().map(|o| (LoadCase { room: Some((0.0, format!("as in `{}`", o.0))), ..c.clone() }, Some(o.clone()))));
        }
        let cases: Vec<&LoadCase> = with_heat.iter().map(|c| &c.0).collect();
        let known = |c: &LoadCase| self.shop.loads.iter().any(|l| l.name == c.name);
        let found = self.worst(&cases, self.name == "heat_safety", |c, level| {
            let (warm, how, by) = self.warm(c, with_heat.iter().find(|x| std::ptr::eq(&x.0, c)).and_then(|x| x.1.as_ref()))?;
            // (The same loads as outside the cases, for the solve.)
            let main = LoadCase { name: "main".into(), ..c.clone() };
            let c = if known(c) { c } else { &main };
            crate::kept::about(&how);
            let more = |value, dim, detail| Found { value, dim, detail, case: String::new(), ask: Ask::Hot(by.clone()), off: None };
            self.asks(c, Ask::Hot(by.clone()));
            let r = studies::warm_stress(self.shop, self.part, &c.name, &warm, level)?;
            let more = |value, dim, detail| Found { off: r.off.map(|o| if dim == Dim::LENGTH { o.1 } else { o.0 }), ..more(value, dim, detail) };
            let peak = r.result.max_von_mises_away_from_sharp_edges.unwrap_or(r.result.max_von_mises);
            let far = r.result.max_displacement;
            let loaded = c.loads.iter().any(|l| l.part == self.part);
            let state = format!("{how}{}{}", if matches!(warm, Warm::Even(_)) { String::new() } else { format!(", up to {} °C", g(r.hottest)) }, if loaded { " and loaded" } else { "" });
            let metal = crate::material::of(&self.cx.ev.parts[self.i]).is_some_and(|m| m.row.class.is_metal());
            let softer = if metal { "as strong and stiff as such metal is that warm" } else { "softer and weaker while warm, as its heat-deflection temperatures say" };
            let tier = format!(" [grown from {} °C, held faces fixed; {}; {} quadratic tets]{}", trim(studies::ROOM), softer, r.result.stats.tets, self.inside(None));
            let at = |p: [f64; 3]| pt(Vec3 { x: p[0], y: p[1], z: p[2] });
            let ease = || format!("let it grow: hold it at one end and let the other slide (slotted screw holes), keep it cooler, or use a material that keeps its strength warmer ({} here)", r.material);
            Ok(match self.name {
                "heat_stress" => more(peak.value, Dim::PRESSURE, format!(" at {}, {state}{}{tier}", at(peak.at), self.fix(peak.value, |_| ease()))),
                "heat_deflection" => more(far.value, Dim::LENGTH, format!(" at {}, {state}{}{tier}", at(far.at), self.fix(far.value, |_| ease()))),
                _ => {
                    let w = r.weakest;
                    more(
                        w.safety,
                        Dim::NONE,
                        format!(" at {}, {state}: stressed to {} MPa there, where at {} °C it still takes {} MPa{}{tier}", pt(w.at), g(w.stress), g(w.temp), g(w.takes), self.fix(w.safety, |_| ease())),
                    )
                }
            })
        })?;
        Ok(if self.shop.loads.iter().any(|l| l.name == found.case) { found } else { Found { case: "main".into(), ..found } })
    }

    // ---- Bent a long way

    fn bends(&self) -> Res<Found> {
        let cases: Vec<&LoadCase> = self.shop.cases(self.part, self.case, true)?;
        let cases: Vec<&LoadCase> = if self.name == "flex_force" { cases.into_iter().filter(|c| c.loads.iter().any(|l| l.part == self.part && l.moved.is_some())).collect() } else { cases };
        if cases.is_empty() {
            return Err(format!("`flex_force` is what it takes to push `{0}` a set way: say how far, `load 1.5 mm on {0}.<feature>.<face> toward +x`", self.part));
        }
        self.worst(&cases, false, |c, level| {
            self.asks(c, Ask::Bends);
            let b = studies::bend(self.shop, self.part, &c.name, level)?;
            let r = &b.result;
            let at = |p: [f64; 3]| pt(Vec3 { x: p[0], y: p[1], z: p[2] });
            let (often, once) = b.takes;
            let strain = b.stretched.0;
            let takes = match strain {
                s if s <= often => format!("{} takes {}% over and over", b.material, g(100.0 * often)),
                s if s <= once => format!("{} takes {}% once and {}% over and over: it will not last many times", b.material, g(100.0 * once), g(100.0 * often)),
                _ => format!("{} takes {}% once{TEARS}", b.material, g(100.0 * once)),
            };
            let force: f64 = r.steps.last().map_or(0.0, |s| s.force.iter().sum());
            let pushed = if b.pushed.is_empty() { String::new() } else { format!(", pushed {} with {} N", b.pushed.iter().map(|(w, by)| format!("`{w}` {} mm", g(*by))).collect::<Vec<_>>().join(" and "), g(force)) + ", every point of a pushed face by the same (one pushed square on cannot tilt; a force lets it)" };
            let gave = r.reached < 0.999;
            let gives = if gave { format!("; it gives way (folds or snaps through) at {}% of its load", g((100.0 * r.reached).round())) } else { String::new() };
            let tier = format!(
                " [followed in {} steps as it turns, {}; {} quadratic tets]{}",
                r.steps.len() - 1,
                if b.soft { "as rubber" } else { "with its stiffness as when straight" },
                r.mesh.tets.len(),
                self.inside(None)
            );
            let more = |value, dim, detail| Found { value, dim, detail, case: String::new(), ask: Ask::Bends, off: None };
            let or_all = |x: f64| if gave { f64::INFINITY } else { x };
            Ok(match self.name {
                "flex" => more(or_all(r.max_displacement.value), Dim::LENGTH, format!(" at {}{pushed}; stretched {}% at most, {takes}{gives}{}{tier}", at(r.max_displacement.at), g(100.0 * strain), self.fix(or_all(r.max_displacement.value), |l| format!("make it {} where it bends (it bends as 1/thickness³) or {}", if self.less || l < r.max_displacement.value { "thicker" } else { "thinner" }, if self.less || l < r.max_displacement.value { "shorter" } else { "longer" })))),
                "flex_strain" => more(or_all(strain), Dim::NONE, format!(" ({}% at {}; {takes}){pushed}{gives}{}{tier}", g(100.0 * strain), pt(b.stretched.1), self.fix(or_all(strain), |_| "make the bending arm longer or thinner, or round its root".into()))),
                // (Asked to hold at least so much: what it held up to where it gave way.)
                _ if gave && self.limit.is_some() && !self.less => more(force, Dim::FORCE, format!("{pushed}; stretched {}% at most, {takes}{gives}{tier}", g(100.0 * strain))),
                _ => more(or_all(force), Dim::FORCE, format!("{pushed}; stretched {}% at most, {takes}{gives}{}{tier}", g(100.0 * strain), self.fix(or_all(force), |l| format!("make the arm about {}× as thick (force goes as thickness³), or {}", g((l / force).dcbrt()), if l > force { "shorter" } else { "longer" })))),
            })
        })
    }

    // ---- Welded

    fn welded(&self) -> Res<Found> {
        let tiring = self.name == "weld_fatigue";
        let cycles = match (self.arg("cycles"), tiring) {
            (Some(e), _) => Some(self.cx.num(e, Dim::NONE, "cycles")?).filter(|n| *n >= 1.0),
            (None, true) => return Err(format!("how many times does the load come and go? `weld_fatigue({}, cycles: 1000000)`", self.part)),
            _ => None,
        };
        // (Any part of it may be the one held.)
        let cases: Vec<&LoadCase> = self.shop.loads.iter().filter(|c| self.case.is_none_or(|n| c.name == n)).filter(|c| !c.supports.is_empty() && (!c.loads.is_empty() || c.gravity.is_some())).collect();
        if cases.is_empty() {
            return Err("nothing is held and loaded: `fixed base.<feature>.<face>` and `load 200 N on arm.<feature>.<face> toward -z`".into());
        }
        if let Some(why) = self.case.map_or_else(|| crate::loads::amiss_of_all(self.part, self.shop.loads), |_| None) {
            return Err(why);
        }
        self.worst(&cases, true, |c, _| {
            // (What the beads are is not in the solve.)
            for w in self.shop.welds {
                crate::kept::about(&format!("{:?} {:?} {:?} {:?} {:?} {:?}", w.names, w.kind, w.beads, w.length, w.thick, w.rule));
            }
            self.asks(c, Ask::Welds(cycles));
            let r = crate::welds::work(self.shop, self.part, &c.name, cycles, false)?;
            let off = r.together.off();
            let of = |u: &crate::welds::Use| if tiring { u.tires.map_or(f64::INFINITY, |t| t.0) } else { u.least().0 };
            let u = r.welds.iter().min_by(|a, b| of(a).total_cmp(&of(b))).ok_or("it has no weld")?;
            let w = &self.shop.welds[u.weld];
            let others = if r.welds.len() > 1 { format!("; the others: {}", r.welds.iter().filter(|o| o.weld != u.weld).map(|o| format!("{} {}×", self.shop.welds[o.weld].title(), g(of(o)))).collect::<Vec<_>>().join(", ")) } else { String::new() };
            let head = format!("weld {}, {}, passes on {} N", w.title(), w.said(), g(u.force));
            let care = w.rule.care.iter().map(|c| format!("; {c}")).collect::<String>() + &u.over_webs.map_or(String::new(), |l| format!("; what it is on is thin beside the web behind it, so only {} mm of it, over that, carry what pulls (EN 1993-1-8, 4.10): stiffeners behind the rest of it let all of it do so", g(l)));
            // (Said, and not refused: a bead that short holds, where it is welded well.)
            let short = w.short().filter(|_| !tiring).map_or(String::new(), |(l, least)| format!("; but a run of its bead is {} mm long as the code counts it, and the code relies on none under {}: weld it all round, or longer, where much hangs on it", g(l), g(least)));
            // (Pulled, a rod gives before 0.43 of its thickness of weld round it does: `d / 4 = t / sqrt(3)`.)
            let short = short + &w.deep().filter(|d| d.0 > d.1 + 0.05).map_or(String::new(), |(deep, wide)| format!("; all {} mm down the hole count as welded, where a groove from its end only gets so far: one {} mm deep holds a pull as well as the rod does, if both are of one metal", g(deep), g(0.5 * wide)));
            let grow = |by: f64| match w.kind {
                // (A bead much larger than the parts are thick is none.)
                crate::welds::Kind::Fillet(l) if l * by > 1.2 * w.thick.0.min(w.thick.1).max(l) => {
                    let more = if w.one_line() { "it is in one line and bends about that: a bead on the other side too, where the part it stands on goes on past it, or `butt`" } else if crate::welds::open(&[w]).contains(&true) { "it does not go all round, so each run of it bends open at its root: `butt`, which takes the sides where the two end flush as well, or bead round all of it" } else { "bead further apart (a wider part, a plate or a gusset in the corner), or `butt`" };
                    format!("{more}; a larger one alone does not do it")
                }
                crate::welds::Kind::Fillet(l) => format!("a longer bead (more of the corner, or a wider part), or a larger one (`fillet {} mm`)", trim((l * by).ceil())),
                _ => "a thicker part there, or a wider one".to_string(),
            };
            let more = |value, detail| Found { value, dim: Dim::NONE, detail, case: String::new(), ask: Ask::Welds(cycles), off: Some(off) };
            Ok(if tiring {
                let (s, at, beside) = u.tires.ok_or("nothing goes through it")?;
                let where_ = match (beside, w.kind) {
                    (true, _) => "in the part right beside it",
                    (_, crate::welds::Kind::Fillet(_)) => "through the bead, from the corner under it",
                    _ => "through the weld",
                };
                let code = if w.rule.aluminium { "EN 1999-1-3" } else { "EN 1993-1-9" };
                let better = match (beside, w.kind) {
                    (true, _) => "make the part thicker there, move the weld to where it is stressed less".to_string(),
                    (_, crate::welds::Kind::Butt { checked: false }) if !w.rule.aluminium => "have it checked for gaps by X-ray or ultrasound (`butt checked`), or make it thicker".to_string(),
                    _ => grow((1.0 / s).max(1.0)),
                };
                more(s, format!(" at {}: {head}, {} times over all of it and none; it would crack {where_}{}{others}{care} [{code}, its own {} in it; {}]", pt(at), many(cycles.unwrap_or(0.0)), self.fix(s, |_| better), trim(ploceus_sim::welds::FATIGUE_FACTOR), w.rule.judged))
            } else {
                let (s, at, beside) = u.least();
                let what = match u.beside {
                    Some((b, _, p)) if beside => format!("the metal of `{}` beside it, soft from the heat, takes {}× what is on it (the weld itself {}×)", self.cx.ev.parts[p].name, g(b), g(u.safety.0)),
                    _ => format!("stressed to {} MPa across its throat, where the code allows {}", g(u.stress.0), g(u.stress.1)),
                };
                let code = if w.rule.aluminium { "EN 1999-1-1" } else { "EN 1993-1-8" };
                more(s, format!(" at {}: {head}: {what}{}{others}{care}{short} [{code}, {}, for loads as given: it asks for 1.35 to 1.5 on those; {}; the parts solved as one piece along their welds, {} quadratic tets]", pt(at), self.fix(s, |l| if beside { "make the part thicker beside the weld, or move the weld to where it is stressed less".into() } else { grow(l / s) }), if matches!(w.kind, crate::welds::Kind::Butt { .. }) { "as strong as the weaker part" } else { "its own 1.25 in it" }, w.rule.judged, r.together.result.bodies.iter().map(|b| b.stats.tets).sum::<usize>()))
            })
        })
    }

    // ---- Together

    /// Where it comes loose under `most` times what pushes on it: about how many times it still holds, and does
    /// not. Not proven where that is too close to `most` to tell.
    fn lets_go(&self, case: &str, glued: &Glued, tight: Option<f64>, most: f64) -> Res<Option<(f64, f64)>> {
        let looks = |less| studies::hold(self.shop, self.part, case, glued, tight, studies::Asked::Loose(less)).map(|t| !t.result.loose.is_empty()).map_err(|e| format!("not proven: it is strong enough, but whether it also holds together with that much to spare was not found out: {e}"));
        let loose = |by: f64| Ok::<_, String>(looks(studies::Less::Friction(by))? || looks(studies::Less::Loads(by))?);
        if !loose(most * (1.0 + HELD))? {
            return Ok(None);
        }
        let (mut holds, mut goes) = (1.0, most / (1.0 + HELD));
        if goes <= holds || !loose(goes)? {
            return Err(format!("not proven: it is strong enough, but it comes apart under about the {} times what pushes on it that is asked for, and that is known to {}% at best: hold it a little better, or ask for a little less", g(most), g(100.0 * HELD)));
        }
        for _ in 0..2 {
            let by = 0.5 * (holds + goes);
            if loose(by)? { goes = by } else { holds = by }
        }
        Ok(Some((holds, goes)))
    }

    fn holds(&self) -> Res<Found> {
        let glued = match self.arg("glued") {
            None => Glued::None,
            Some(e) => match self.cx.eval(e) {
                Ok(Value::Bool(true)) => Glued::All,
                Ok(Value::Bool(false)) => Glued::None,
                Ok(Value::List(v)) if v.iter().all(|x| matches!(x, Value::Part(_))) => Glued::These(v.iter().filter_map(|x| if let Value::Part(i) = x { Some(self.cx.ev.parts[*i].name.clone()) } else { None }).collect()),
                _ => return Err("`glued:` is `true` (all that touch) or the parts glued to each other: `glued: [lid, box]`".into()),
            },
        };
        let tight = self.arg("tight").map(|e| self.cx.num(e, Dim::FORCE, "tight")).transpose()?;
        let other = match self.name {
            "joint_gap" => {
                let b = positional(self.args).into_iter().nth(1).ok_or("`joint_gap` is between two parts: `joint_gap(lid, box)`")?;
                Some(self.cx.part_arg(b)?)
            }
            _ => None,
        };
        // (Any of them may be the one held.)
        let named = self.case;
        if let Some(n) = named
            && !self.shop.loads.iter().any(|c| c.name == n)
        {
            self.shop.cases(self.part, named, false)?;
        }
        let cases: Vec<&LoadCase> = self.shop.loads.iter().filter(|c| named.is_none_or(|n| c.name == n)).filter(|c| !c.supports.is_empty() && (!c.loads.is_empty() || c.gravity.is_some())).collect();
        if cases.is_empty() {
            return Err("nothing is held and loaded: `fixed base.<feature>.<face>` and `load 20 N on lid.<feature>.<face> toward -z`".into());
        }
        if let Some(why) = named.map_or_else(|| crate::loads::amiss_of_all(self.part, self.shop.loads), |_| None) {
            return Err(why);
        }
        self.worst(&cases, self.name == "assembly_safety", |c, _| {
            self.asks(c, Ask::Holds { glued: glued.clone(), tight, between: other.map(|o| self.cx.ev.parts[o].name.clone()) });
            let t = studies::hold(self.shop, self.part, &c.name, &glued, tight, studies::Asked::All)?;
            let name = |k: usize| format!("`{}`", self.cx.ev.parts[t.parts[k]].name);
            let r = &t.result;
            let me = t.parts.iter().position(|&p| p == self.i).ok_or("it is not among the parts solved")?;
            // (A load on a part that comes off goes nowhere: what is left is strong under nothing.)
            let on = |k: usize| c.loads.iter().filter(|l| l.part == self.cx.ev.parts[t.parts[k]].name).map(|l| l.resultant().length()).sum::<f64>();
            let all: f64 = c.loads.iter().map(|l| l.resultant().length()).sum();
            let ghosts = |k: usize| {
                t.without.get(k).filter(|v| !v.is_empty()).map_or(String::new(), |v| {
                    let (has, is) = if v.len() == 1 { ("has", "it is") } else { ("have", "they are") };
                    format!(" {} against it {has} no `material`, so {is} not in the solve: if that is what holds it, `material steel` on it.", v.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", "))
                })
            };
            if r.loose.contains(&me) && !ghosts(me).is_empty() {
                return Err(format!("{} comes off: nothing in the solve ends up holding it.{}", name(me), ghosts(me)));
            }
            if !r.loose.contains(&me)
                && let Some(&k) = r.loose.iter().find(|&&k| on(k) > 0.1 * all)
            {
                return Err(format!("{} comes off: nothing ends up holding it, so the {} N on it never reaches {} and its strength says nothing.{} What holds {0} in the real thing is missing from the model: a screw with its nut or thread, glue (`glue a to b 15 MPa`), a weld, or `fixed` where it is held", name(k), g(on(k)), name(me), ghosts(k)));
            }
            let screws = if t.screws.is_empty() {
                String::new()
            } else {
                let top = r.bolts.iter().map(|b| b.tension).fold(0.0, f64::max);
                format!("; {} screw{} tightened to {} N{}, pulled with up to {} N{}", t.screws.len(), if t.screws.len() == 1 { "" } else { "s" }, g(t.screws.iter().map(|s| s.3).fold(0.0, f64::max)), if tight.is_some() { "" } else { " (assumed; `tight: 300 N` to say)" }, g(top), if t.screws.iter().any(|s| crate::studies::wood_screw(&s.2).is_none()) { let mut of = t.grades.clone(); of.sort(); of.dedup(); format!(", {}", of.join(" and ")) } else { String::new() })
            };
            let loose = if r.loose.is_empty() { String::new() } else { format!("; {} comes loose: nothing ends up holding it", r.loose.iter().map(|&k| name(k)).collect::<Vec<_>>().join(" and ")) };
            let joints: Vec<String> = r.joints.iter().filter(|j| j.area.0 > 0.0 || j.area.1 > 0.0).map(|j| {
                let named = |k: usize| self.cx.ev.parts[t.parts[k]].name.as_str();
                let how = match j.glued {
                    true if crate::welds::joined(self.shop.welds, named(j.parts.0), named(j.parts.1)) => "welded".to_string(),
                    true => format!("glued, the glue pulled at up to {} MPa{}", g(j.glue), match crate::glues::joined(self.shop.glues, named(j.parts.0), named(j.parts.1)).and_then(|x| x.takes) { Some(t) => format!(", and it takes {}", g(t)), None => " (compare with your glue's strength)".into() }),
                    false if crate::welds::joined(self.shop.welds, named(j.parts.0), named(j.parts.1)) => if j.area.1 < 1e-9 { "away from the beads apart".into() } else { format!("away from the beads pressed with {} N", g(j.press)) },
                    false if j.area.1 < 1e-9 => "apart".into(),
                    false => format!("pressed with {} N{}, {}", g(j.press), t.rubs.iter().find(|r| r.0 == j.parts).map(|r| format!(", friction {}", g(r.1))).unwrap_or_default(), if j.slides > 0.9 { "sliding".to_string() } else if j.slides > 0.02 { format!("{}% of that slipping", g((100.0 * j.slides).round())) } else { "not slipping".into() }),
                };
                format!("{} on {} {how}", name(j.parts.0), name(j.parts.1))
            }).collect();
            // (What decides whether it holds and was not said is on the check's own line.)
            let mut soft: Vec<String> = t.warmed.iter().flatten().map(|w| w.1.clone()).collect();
            soft.sort();
            soft.dedup();
            let guess = if tight.is_none() && t.screws.iter().any(|s| s.3 > 0.0) { format!("; each screw taken as tightened to {} N: say the real one with `tight:`", g(t.screws.iter().map(|s| s.3).filter(|x| *x > 0.0).fold(f64::INFINITY, f64::min))) } else { String::new() };
            let whole = if t.parts.len() == 1 { "solved by itself".to_string() } else { format!("{} parts solved together: {}", t.parts.len(), joints.join(", ")) };
            let tier = format!("{guess} [{whole}{screws}; {} quadratic tets, {} round{}]{}", r.bodies.iter().map(|b| b.stats.tets).sum::<usize>(), r.rounds, if r.rounds == 1 { "" } else { "s" }, t.notes.iter().chain(soft.iter()).map(|n| format!("; {n}")).collect::<String>());
            // (Nor does what is pushed on hold where another part that is pushed on gets away: what pushes
            // that one reaches none of the rest.)
            let pushed = |k: usize| { let p = &self.cx.ev.parts[t.parts[k]].name; c.loads.iter().any(|l| &l.part == p) || c.gravity.as_ref().is_some_and(|g| g.parts.iter().any(|x| &x.0 == p)) };
            let gone: Vec<usize> = r.loose.iter().copied().filter(|&k| k == me || pushed(k)).collect();
            let off = !gone.is_empty();
            // Where the part's own `fixed` faces take nearly all of what pushes on it, the answer
            // is of the part alone, whatever it is asked of.
            let through: f64 = r.joints.iter().filter(|j| j.parts.0 == me || j.parts.1 == me).map(|j| if j.glued { f64::INFINITY } else { j.press.abs() + j.shear.abs() }).sum();
            let tier = if !off && t.screws.is_empty() && through < 0.05 * all && r.joints.iter().any(|j| j.parts.0 == me || j.parts.1 == me) {
                format!("{tier}; of the {} N that push, only {} N goes through its joints: its own `fixed` faces take the rest, so this says little about the parts it stands on. Hold it by those (`fixed` or `rests` on them alone) to test them too", g(all), g(through))
            } else {
                tier
            };
            let between = other.map(|o| self.cx.ev.parts[o].name.clone());
            let more = |value, dim, detail| Found { value, dim, detail, case: String::new(), ask: Ask::Holds { glued: glued.clone(), tight, between: between.clone() }, off: Some(if other.is_some() { t.off() } else { t.off_of(me) }) };
            Ok(match (self.name, other) {
                ("joint_gap", Some(o)) if !t.parts.contains(&o) => return Err(format!("nothing pushes on `{}` in this case and it only lies there, so how far it is off says nothing: give it a load, its weight, or what holds it", self.cx.ev.parts[o].name)),
                ("joint_gap", Some(o)) => {
                    let k = t.parts.iter().position(|&p| p == o).ok_or_else(|| format!("`{}` does not touch `{}`, straight or through others", self.cx.ev.parts[o].name, self.part))?;
                    let j = r.joints.iter().filter(|j| (j.parts == (me, k) || j.parts == (k, me)) && j.area.0 > 0.0).max_by(|x, y| x.opened.total_cmp(&y.opened)).ok_or_else(|| format!("{} and {} do not lie against each other", name(me), name(k)))?;
                    // (A screw that breaks or strips holds nothing shut.)
                    let gives = [me, k].iter().filter_map(|&k| t.broken[k].as_ref()).min_by(|a, b| a.0.total_cmp(&b.0)).map(|s| s.1.clone());
                    let value = if off || r.loose.contains(&k) || gives.is_some() { f64::INFINITY } else { j.opened };
                    let gives = gives.map_or(String::new(), |g| format!("; {g}: it gives"));
                    // (By how much the gap itself is off, and not by the stress in one of the parts, which it hangs little on.)
                    let off = if value.is_finite() { t.opens_off(j) } else { t.off() };
                    Found { off: Some(off), ..more(value, Dim::LENGTH, format!("{}{loose}{gives}{}{tier}", if j.opened > 0.0 { format!(" at {}", pt(Vec3 { x: j.opened_at[0], y: j.opened_at[1], z: j.opened_at[2] })) } else { String::new() }, self.fix(value, |_| "add a screw near there, tighten what there is, or make the parts stiffer between the screws".into()))) }
                }
                (n, _) => {
                    let (safety, stress, at, why) = &t.strength[me];
                    if let Some(o) = &t.open[me] {
                        return Err(format!("not proven: whether the parts buckle first is not known ({o}). Leaving that out, {} holds {} times these loads", name(me), g(*safety)));
                    }
                    // (Asked of one part: which of the others gives first. Where its weld, its glue or the friction that holds it is what gives, too: a post at 0.87
                    // stood on a base that passed by its weld, and it was not said.)
                    let weaker = |than: f64| t.strength.iter().enumerate().filter(|(k, x)| *k != me && !r.loose.contains(k) && x.0 < 0.95 * than).min_by(|a, b| a.1.0.total_cmp(&b.1.0)).map_or(String::new(), |(k, x)| {
                        // (Of a bought part the solve does not wait for it to settle.)
                        let sure = t.off_of(k).is_some_and(|o| o <= 0.1);
                        let how = if x.3.starts_with("the parts together buckle") { format!(", {}", studies::TIPS) } else { String::new() };
                        if sure { format!("; {} is nearer its limit, at {}{how}: check it too", name(k), g(x.0)) } else { format!("; {} may be nearer its limit ({} so far, not worked out to the end, as nothing asks of it): `check assembly_safety({}) >= 1` says", name(k), g(x.0), self.cx.ev.parts[t.parts[k]].name) }
                    });
                    let welded = self.shop.welds.iter().any(|w| t.parts.contains(&w.parts.0) && t.parts.contains(&w.parts.1));
                    let how = || if why.contains(crate::studies::AS_A_WHOLE) { "join or hold it over more area there, or at more places further apart" } else if why.starts_with("the parts together buckle") { "make what is slim and pressed in it thicker across its thinnest direction (what buckles it goes with the cube of that) or shorter, or brace it from the side" } else if why.contains(" wood screw `") { "more screws, thicker ones, or longer ones that go deeper into the wood behind; or tighten them less, if `tight:` is most of the pull" } else if welded { "thicken it there, a gusset or a plate at the joint, or a shorter reach" } else { "spread the load over more screws or a larger washer, thicken it round them, or add a rib" }.to_string();
                    if off {
                        let who = gone.iter().map(|&k| name(k)).collect::<Vec<_>>().join(" and ");
                        let (v, dim) = if n == "assembly_stress" { (f64::INFINITY, Dim::PRESSURE) } else { (0.0, Dim::NONE) };
                        // (In a hole of its own size, or a smaller one.)
                        let pressed = gone.iter().any(|&k| r.joints.iter().filter(|j| j.parts.0 == k || j.parts.1 == k).any(|j| super::expand::fits(self.cx, t.parts[j.parts.0], t.parts[j.parts.1]).iter().any(|(a, b, ..)| (a.r - b.r).abs() < 0.06)));
                        let fix = self.fix(v, |_| if pressed {
                            "a pin or bush pressed into a hole of its own size is not held by that here (how tight it sits is not counted): say what keeps it in, with glue (`glue a to b 15 MPa`) or a shoulder, or, where the press fit is known to hold, `glue` with the grip it was tested at"
                        } else if t.screws.is_empty() {
                            "hold it: screws, a weld or glue between it and what it is on (contact alone only pushes), or `fixed` on the faces that something outside the design holds"
                        } else {
                            LETS_GO
                        }.into());
                        // (Where a screw of it is pulled out, that is why: with nothing pressing any more, nothing holds it sideways.)
                        let gave = gone.iter().map(|&k| &t.strength[k]).filter(|s| n == "assembly_safety" && s.0 < 1.0 && self.limit.is_none_or(|l| s.0 < l) && s.3.starts_with("the ") && s.3.contains(" screw `")).min_by(|a, b| a.0.total_cmp(&b.0));
                        if let Some((v, _, at, why)) = gave {
                            let fix = self.fix(*v, |_| "more or larger screws, or longer ones that go deeper into what holds them".into());
                            return Ok(more(*v, dim, format!(" at {}: {why}: it gives, and {who} comes loose{fix}{tier}", pt(*at))));
                        }
                        return Ok(more(v, dim, format!(" as {who} comes loose: nothing holds it against what pushes on it{fix}{tier}")));
                    }
                    // What holds it is part of how strong it is: a weld gives as a screw does.
                    if n != "assembly_stress" && welded {
                        for w in self.shop.welds {
                            crate::kept::about(&format!("{:?} {:?} {:?} {:?} {:?} {:?}", w.names, w.kind, w.beads, w.length, w.thick, w.rule));
                        }
                        let r = crate::welds::judged(self.shop, self.part, &c.name, t.clone(), None, true)?;
                        if let Some((u, (s, at, beside))) = r.welds.iter().map(|u| (u, u.least())).min_by(|a, b| a.1.0.total_cmp(&b.1.0)).filter(|x| x.1.0 < *safety) {
                            let w = &self.shop.welds[u.weld];
                            let what = if beside { "the metal beside it, soft from the heat, gives first".to_string() } else { format!("{} MPa across its throat, where the code allows {}", g(u.stress.0), g(u.stress.1)) };
                            let fix = self.fix(s, |_| format!("a longer or larger bead, or one on the other side too: `check weld_safety({}) >= 1` says how much", self.part));
                            return Ok(Found { off: Some(t.off()), ..more(s, Dim::NONE, format!(" at {}: the weld {}, {}, gives first: it passes on {} N, {what} (the part itself {}×){}{loose}{fix}{tier}", pt(at), w.title(), w.said(), g(u.force), g(*safety), weaker(s))) });
                        }
                    }
                    // And what glues it, and what it is held by further on: the one that gives first, where that is before
                    // the part does. (Three blocks in a row passed on the glue of the top one.)
                    let glue = |k: usize| if n == "assembly_stress" { None } else { Some(&r.joints[k]) }.filter(|j| j.glued && j.glue > 0.0).and_then(|j| {
                        let (a, b) = (&self.cx.ev.parts[t.parts[j.parts.0]].name, &self.cx.ev.parts[t.parts[j.parts.1]].name);
                        (!crate::welds::joined(self.shop.welds, a, b)).then(|| (j, a, b, crate::glues::joined(self.shop.glues, a, b).and_then(|x| x.takes)))
                    });
                    let glues: Vec<_> = (0..r.joints.len()).filter_map(glue).collect();
                    if let Some((j, a, b, takes)) = glues.iter().filter_map(|x| x.3.map(|t| (x.0, x.1, x.2, t))).min_by(|x, y| (x.3 / x.0.glue).total_cmp(&(y.3 / y.0.glue))).filter(|x| x.3 / x.0.glue < *safety) {
                        let v = takes / j.glue;
                        let fix = self.fix(v, |_| "glue it over a larger face, best one that is pushed along or pressed and not peeled open; a stronger glue; or a screw as well".into());
                        return Ok(Found { off: Some(t.off()), ..more(v, Dim::NONE, format!(" at {}: the glue between `{a}` and `{b}` gives first: a patch of it is pulled and sheared with {} MPa, and it takes {} (the part itself {}×; {}){}{loose}{fix}{tier}", pt(Vec3 { x: j.glue_at[0], y: j.glue_at[1], z: j.glue_at[2] }), g(j.glue), g(takes), g(*safety), crate::glues::LEAVES, weaker(v))) });
                    }
                    if let Some((j, a, b, _)) = glues.iter().find(|x| x.3.is_none()).filter(|_| self.limit.is_some_and(|l| *safety >= l)) {
                        return Err(format!("not proven: what the glue between `{a}` and `{b}` takes is not said, and it is pulled and sheared with up to {} MPa: `glue {a} to {b} 15 MPa`, with the strength off its data sheet. Leaving the glue out, {} holds {} times {}{tier}", g(j.glue), name(me), g(*safety), if c.name == "main" { "these loads".to_string() } else { format!("the loads of case {}", c.name) }));
                    }
                    if n == "assembly_stress" {
                        let v = *stress;
                        more(v, Dim::PRESSURE, format!(" at {}{}{}{loose}{}{tier}", pt(*at), crate::sim::whereabouts(&self.cx.ev.parts[t.parts[me]], c, *at), [crate::studies::UNDER_A_PIN, crate::studies::AS_A_WHOLE].into_iter().find(|w| why.contains(w)).unwrap_or(""), self.fix(v, |_| how())))
                    } else if let Some((holds, goes)) = self.limit.filter(|l| *l > 1.0 && *safety >= *l && r.loose.is_empty() && r.joints.iter().any(|j| !j.glued)).map(|l| self.lets_go(&c.name, &glued, tight, l)).transpose()?.flatten() {
                        // (How strong it is says nothing of what only friction holds: that gives no more under more.)
                        let fix = self.fix(holds, |_| LETS_GO.into());
                        // (And how sure that is has nothing to do with the stress at an edge that no mesh settles.)
                        let sure = |f| Found { off: Some(Some(0.0)), ..f };
                        sure(more(holds, Dim::NONE, format!(": it holds together under {}what pushes on it and comes apart under {} times that, as friction gives no more (its strength alone would do for {}){}{fix}{tier}", if holds > 1.0 { format!("{} times ", g(holds)) } else { String::new() }, g(goes / holds), g(*safety), weaker(holds))))
                    } else {
                        let v = *safety;
                        more(v, Dim::NONE, format!(" at {}{} ({why}; peak {} MPa){}{loose}{}{tier}", pt(*at), crate::sim::whereabouts(&self.cx.ev.parts[t.parts[me]], c, *at), g(*stress), weaker(v), self.fix(v, |_| how())))
                    }
                }
            })
        })
    }

    // ---- To spare

    fn spare(&self) -> Res<Found> {
        let mut want = Want::default();
        let number = |k: &str, least: f64| -> Res<Option<f64>> {
            match self.arg(k).map(|e| self.cx.eval(e)).transpose()? {
                None => Ok(None),
                Some(Value::Num(x, d)) if d.is_none_or(|d| d.is_none()) && x >= least => Ok(Some(x)),
                Some(o) => Err(format!("`{k}:` is a number of at least {}, got {}", trim(least), o.describe())),
            }
        };
        want.safety = number("safety", 1.0)?.unwrap_or(want.safety);
        want.bend = number("bend", 1.0)?;
        if let Some(e) = self.arg("hole") {
            want.least = self.cx.num(e, Dim::LENGTH, "hole")?.max(2.0);
        }
        if let Some(e) = self.arg("along") {
            want.along = Some(match self.cx.eval(e)? {
                Value::Dir(s) => heat::dir(&s).ok_or("`along` is a direction: `along: +y`")?,
                Value::Faces(PartRef::Other(_), ..) => self.cx.spot(e)?.normal,
                o => return Err(format!("`along` is the way the holes go, like +y, got {}", o.describe())),
            });
        }
        let cases = self.shop.cases(self.part, self.case, true)?;
        self.asks(cases[0], Ask::Spares { want: want.clone(), cases: cases.iter().map(|c| c.name.clone()).collect(), holes: Vec::new(), lines: Vec::new(), tried: Err(String::new()) });
        let mut s = studies::lighter(self.shop, self.part, &cases, &want)?;
        let kept = s.result.kept;
        let tried = match self.cx.file {
            Some(f) => studies::proven(self.cx.ev, f, self.cx.model, self.part, &cases, &mut s),
            None => Err("not tried".into()),
        };
        let way = crate::part::lean_name(s.along);
        let holes = match &tried {
            Ok(t) => format!(
                ". Tried and solved again: {} round hole{} along {way} take{} {}% of it away, with a safety factor of {} left ({} as it is), and it bends {}× as far. At the end of the part: `{}`",
                s.holes.len(),
                if s.holes.len() == 1 { "" } else { "s" },
                if s.holes.len() == 1 { "s" } else { "" },
                g((1000.0 * (1.0 - t.weighs)).round() / 10.0),
                g(t.safety),
                g(s.has),
                g(t.bends),
                s.lines.join("`, `")
            ),
            Err(why) => format!(". No holes to add: {why}"),
        };
        let stop = match s.result.stopped_by {
            Some((_, true)) => "its stress stops more from going",
            Some((_, false)) => "how far it bends stops more from going",
            None => "the rest is where it is held and pushed",
        };
        Ok(Found {
            off: None,
            value: 1.0 - kept,
            dim: Dim::NONE,
            case: cases[0].name.clone(),
            ask: Ask::Spares { want, cases: cases.iter().map(|c| c.name.clone()).collect(), holes: s.holes.clone(), lines: s.lines.clone(), tried },
            detail: format!(
                " ({}% of it carries next to nothing in {}, cut along {way} for a safety factor of {} and bending {} mm at most; {stop}){holes} [{} steps, {} quadratic tets]{}",
                g((100.0 * (1.0 - kept)).round()),
                if cases.len() == 1 { format!("case {}", cases[0].name) } else { format!("any of its {} cases", cases.len()) },
                g(want.safety),
                g(s.bends.iter().copied().fold(0.0, f64::max)),
                s.result.steps.len(),
                s.result.mesh.tets.len(),
                self.inside(Some(cases[0]))
            ),
        })
    }
}

fn stiffer(by: f64) -> String {
    format!("make it about {}× as stiff (it rings as the square root of that: some {}× as thick where it bends, a rib, or held nearer its end), or lighter at its far end", g(by * by), g(by.max(1.0).dpowf(2.0 / 3.0)))
}

/// `10 million`, `4,300`.
fn many(n: f64) -> String {
    if n >= 1e6 { format!("{} million", g(n / 1e6)) } else { g(n) }
}
