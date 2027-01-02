//! Expressions: numbers with units, names, face selectors, shapes and helper functions.

use ploceus_geom::math::Math;
use crate::value::{EdgeSel, FaceSel, Head, PartRef, Shape, ShapeKind, Value};
use crate::{PLUG_ROUND, CheckReport, Ev, Fail, ParamReport, PartModel};
use ploceus_geom::{v2, v3};
use ploceus_kernel::Profile;
use ploceus_lang::Diag;
use ploceus_lang::ast::{Arg, BinOp, Expr, ExprKind, Param};
use ploceus_lang::diag::{Span, suggest};
use ploceus_lang::parser::IN_UNIT;
use ploceus_lang::units::{Dim, trim};
use std::f64::consts::PI;

pub const SHAPES: &[&str] = &["box", "block", "plate", "rounded_box", "rounded_plate", "cylinder", "cone", "tube", "slot", "port", "hole", "pocket", "polygon", "stroke", "revolve", "gear", "sphere", "ellipsoid", "dome", "hex", "cutout", "fit", "rib", "gusset", "web", "boss"];
pub(crate) const FUNCS: &[&str] = &["size", "corners", "row", "grid", "hexgrid", "circle", "around", "edges", "min", "max", "abs", "round", "round_down", "round_up", "sqrt", "pow", "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "material", "law", "clearance"];

pub(crate) type R<T> = Result<T, Fail>;

fn err(code: &'static str, msg: impl Into<String>, span: Span) -> Fail {
    Fail::D(Diag::error(code, msg, span))
}

impl Ev {
    pub fn param(&mut self, p: &Param) -> Option<ParamReport> {
        let v = match self.eval(&p.value, None, false) {
            Ok(v) => v,
            Err(e) => {
                self.report(e, None);
                return None;
            }
        };
        if let (Some((lo, hi)), Value::Num(x, d)) = (&p.range, &v) {
            if let (Ok(Value::Num(a, _)), Ok(Value::Num(b, _))) = (self.eval(lo, None, false), self.eval(hi, None, false))
                && (*x < a || *x > b) {
                    // `7 inch in 150..260`: the plain numbers were meant in mm.
                    let inch = 25.4;
                    let in_mm = *d == Some(Dim::LENGTH) && (a / inch..=b / inch).contains(x) && matches!(&p.value.kind, ExprKind::Num { unit: Some(u), .. } if matches!(u.as_str(), "in" | "inch"));
                    let as_mm = if in_mm { format!("the range's plain numbers are taken in the value's own unit, inches: write `in {} mm..{} mm`; or ", trim(a / inch), trim(b / inch)) } else { String::new() };
                    // A range that goes by another param moves with it, and the value stays behind.
                    let plain = |e: &Expr| match &e.kind {
                        ExprKind::Num { .. } => true,
                        ExprKind::Neg(x) => matches!(x.kind, ExprKind::Num { .. }),
                        _ => false,
                    };
                    let moves = if !plain(lo) || !plain(hi) { format!("; its range goes by other values, and a plain number does not follow them: make the param the difference (`param {0}_by = 0 in -1..1`) and the size a `let` from both", p.name.name) } else { String::new() };
                    self.diags.push(
                        Diag::error("E0401", format!("`{}` = {} is outside its range {}..{}", p.name.name, Value::Num(*x, *d).show(), Value::Num(a, *d).show(), Value::Num(b, *d).show()), p.value.span)
                            .fix(format!("{as_mm}use a value in {}..{}, or widen the range if this is intended{moves}", Value::Num(a, *d).show(), Value::Num(b, *d).show())),
                    );
                }
        }
        self.one_of(p, &v, p.value.span);
        let r = ParamReport { name: p.name.name.clone(), value: v.show(), source: p.source.clone() };
        self.vars.insert(p.name.name.clone(), v);
        Some(r)
    }

    /// `param belt = 9 in [9, 15]`: a value that is none of those is an error, said at `at`.
    pub(crate) fn one_of(&mut self, p: &Param, v: &Value, at: Span) {
        if p.choices.is_empty() {
            return;
        }
        let may: Vec<Value> = p.choices.iter().filter_map(|c| self.eval(c, None, false).ok()).collect();
        let same = |c: &Value| match (c, v) {
            (Value::Num(a, _), Value::Num(b, _)) => (a - b).abs() <= 1e-9 * a.abs().max(1.0),
            (Value::Str(a), Value::Str(b)) => a == b,
            _ => false,
        };
        // (One that does not read has its own error.)
        if may.len() == p.choices.len() && !may.iter().any(same) {
            let list = may.iter().map(|c| c.show()).collect::<Vec<_>>().join(", ");
            self.diags.push(Diag::error("E0401", format!("`{}` = {} is not one of its values: {list}", p.name.name, v.show()), at).fix(format!("use one of {list}, or add it to the list if this is intended")));
        }
    }

    /// `check`, taken from the rebuild cache when nothing it reads has changed. `written`: its
    /// text.
    pub(crate) fn check_kept(&mut self, e: &Expr, written: &str) -> CheckReport {
        let Some(k) = self.check_key(written) else { return self.check(e) };
        if let Some(s) = crate::cache::find(k, self)
            && let crate::cache::Made::Check(r) = &s.made
        {
            self.diags.extend(s.diags(e.span));
            return r.clone();
        }
        let mark = self.diags.len();
        self.reads.begin();
        let r = self.check(e);
        let read = self.reads.end();
        crate::cache::keep(k, self, read, crate::cache::Made::Check(r.clone()), &self.diags[mark..], e.span, (0, 0));
        r
    }

    /// Whether `check_kept` would take it from the cache.
    pub(crate) fn check_known(&self, _: &Expr, written: &str) -> bool {
        self.check_key(written).is_some_and(|k| crate::cache::find(k, self).is_some())
    }

    /// What a check starts from: its text and what is around it.
    fn check_key(&self, written: &str) -> Option<crate::reads::Key> {
        let around = self.around?;
        let mut h = crate::reads::Fp::new("check");
        h.key(around).str(written).debug(&crate::printing::loads()).debug(&self.held_loads).debug(&self.screwed);
        let mut endless: Vec<_> = self.endless.iter().collect();
        endless.sort();
        Some(h.debug(&endless).end())
    }

    pub fn check(&mut self, e: &Expr) -> CheckReport {
        let text = check_text(e);
        // Structural checks wait for the loads, read after every part is built (`sim`).
        if crate::sim::is_sim_check(e) {
            return CheckReport { text, pass: None, detail: "not worked out: the build stopped before it came to the loads".into(), look: None };
        }
        // A named argument the check does not have: nothing is judged as if it had been read.
        let called = if let ExprKind::Binary { lhs, .. } = &e.kind { lhs } else { e };
        if let ExprKind::Call { callee, args } = &called.kind
            && let ExprKind::Name(n) = &callee.kind
            && let Some(why) = crate::checks::stray_arg(n, args)
        {
            return CheckReport { text, pass: None, detail: why, look: None };
        }
        // Simulated checks run once every part, load and joint is read (`physics::run`).
        if let Some(r) = crate::physics::defer(&text, e) {
            return r;
        }
        // Built-in checks on parts.
        if let ExprKind::Call { callee, args } = &e.kind
            && let ExprKind::Name(n) = &callee.kind {
                // `check looks("a cat's face from the front: round head, pointed ears")`: a
                // goal no measure can test. It is drawn on every render to judge the picture by.
                if n == "looks" {
                    let pos: Vec<&Arg> = args.iter().filter(|a| a.name.is_none()).collect();
                    let seen = args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == "seen")).map(|a| &a.value.kind);
                    let goal = match pos.first().map(|a| &a.value.kind) {
                        Some(ExprKind::Str(t)) if pos.len() == 1 => t.clone(),
                        _ => return CheckReport { text, pass: None, detail: "write the look in words: `looks(\"a cat's face from the front: round head, pointed ears, whiskers\")`".into(), look: None },
                    };
                    // Judged by writing down what the views show (`seen:`), after looking: until
                    // then every build counts it as left to do (no warning: nothing is wrong, and
                    // no picture can have been looked at before the first build).
                    let detail = match seen {
                        Some(ExprKind::Str(t)) if t.split_whitespace().count() >= 6 => "what was seen is written down; no program judges the match".into(),
                        _ => {
"judge it in the picture: look at each view and write what it shows as `seen:` (`check looks(\"…\", seen: \"front: …; side: …\")`), the plain shapes you see, not the goal again; where they fall short of the goal, change the design first".into()
                        }
                    };
                    return CheckReport { text, pass: None, detail, look: Some(goal) };
                }
                if n == "installs_over" {
                    return match crate::installs::check(self, args) {
                        Ok(r) => CheckReport { text, pass: Some(r.pass), detail: r.detail, look: None },
                        Err(why) => CheckReport { text, pass: None, detail: why, look: None },
                    };
                }
                if n == "plugs_in" {
                    return match self.check_plugs_in(args) {
                        Ok((pass, detail)) => CheckReport { text, pass: Some(pass), detail, look: None },
                        Err(why) => CheckReport { text, pass: None, detail: why, look: None },
                    };
                }
                // Assemblies: an insertion path, and the order parts and screws go in.
                if n == "assembles" || n == "assembly_order" {
                    let r = if n == "assembles" { crate::plan::check_assembles(self, args) } else { crate::order::check_order(self, args) };
                    return match r {
                        Ok((pass, detail)) => CheckReport { text, pass, detail, look: None },
                        Err(why) => CheckReport { text, pass: None, detail: why, look: None },
                    };
                }
                if n == "lands" {
                    return match self.check_lands(args) {
                        Ok((pass, detail)) => CheckReport { text, pass: Some(pass), detail, look: None },
                        Err(why) => CheckReport { text, pass: None, detail: why, look: None },
                    };
                }
                if n == "meshes" {
                    return match crate::mech::check_meshes_args(self, args) {
                        Ok((pass, detail)) => CheckReport { text, pass: Some(pass), detail, look: None },
                        Err(why) => CheckReport { text, pass: None, detail: why, look: None },
                    };
                }
                if n == "seated" || n == "latched" {
                    let r = if n == "seated" { crate::seat::check_seated(self, args) } else { crate::snaps::check_latched(self, args) };
                    return match r {
                        Ok((pass, detail)) => CheckReport { text, pass: Some(pass), detail, look: None },
                        Err(why) => CheckReport { text, pass: None, detail: why, look: None },
                    };
                }
                // Each thing given is a part these check, never silently dropped.
                if matches!(n.as_str(), "single_solid" | "printable" | "makeable" | "fits_bed")
                    && let Some(a) = args.iter().filter(|a| a.name.is_none()).find(|a| !matches!(&a.value.kind, ExprKind::Name(p) if self.part_index.get(p).is_some_and(|&i| self.parts.built(i))))
                {
                    let what = crate::expr::render(&a.value);
                    let near = match &a.value.kind {
                        ExprKind::Name(p) => ploceus_lang::diag::suggest(p, self.parts.iter().map(|q| q.name.as_str())).map_or(String::new(), |k| format!(" (did you mean `{k}`?)")),
                        _ => String::new(),
                    };
                    return CheckReport { text, pass: None, detail: format!("`{what}` is not a part{near}: `{n}` takes whole parts, `{n}(base, lid)`, written below them"), look: None };
                }
                if matches!(n.as_str(), "single_solid" | "printable" | "makeable" | "fits_bed") && !args.iter().any(|a| a.name.is_none()) {
                    let all = self.parts.iter().filter(|p| !p.given).map(|p| p.name.as_str()).take(4).collect::<Vec<_>>().join(", ");
                    return CheckReport { text, pass: None, detail: format!("`{n}` needs the parts it is about: `{n}({all})`"), look: None };
                }
                if let Some(r) = self.builtin_check(n, args) {
                    return CheckReport { text, pass: Some(r.0), detail: r.1, look: None };
                }
                // A measure on its own, with nothing to compare it with.
                if crate::checks::MEASURES.contains(&n.as_str()) {
                    if n == "visible" {
                        // `check visible(phone.screen)`: more of it is seen than not.
                        return match self.measure_visible(args) {
                            Ok((v, how)) => CheckReport { text, pass: Some(v >= 50.0), detail: format!("{}% of it is seen{how}; `>= 90` asks for more than half", trim((v * 10.0).round() / 10.0)), look: None },
                            Err(why) => CheckReport { text, pass: None, detail: why, look: None },
                        };
                    }
                    return CheckReport { text: text.clone(), pass: None, detail: format!("`{n}` is a measure: compare it with a value, `{text} >= …`"), look: None };
                }
                if !matches!(n.as_str(), "min" | "max" | "abs" | "round" | "round_down" | "round_up" | "sqrt") {
                    return CheckReport { text, pass: None, detail: format!("`{n}` is not a check: the checks and measures are in `ploceus docs checks`"), look: None };
                }
            }
        // The value first (`6 <= width(p.slot)`): the same check turned round.
        if let ExprKind::Binary { op, lhs, rhs } = &e.kind
            && matches!(&rhs.kind, ExprKind::Call { callee, .. } if matches!(&callee.kind, ExprKind::Name(n) if crate::checks::MEASURES.contains(&n.as_str())))
            && !matches!(&lhs.kind, ExprKind::Call { .. })
            && let Some(flip) = match op {
                BinOp::Lt => Some(BinOp::Gt),
                BinOp::Le => Some(BinOp::Ge),
                BinOp::Gt => Some(BinOp::Lt),
                BinOp::Ge => Some(BinOp::Le),
                BinOp::Eq | BinOp::Ne => Some(*op),
                _ => None,
            }
        {
            let turned = Expr { kind: ExprKind::Binary { op: flip, lhs: rhs.clone(), rhs: lhs.clone() }, span: e.span };
            return CheckReport { text, ..self.check(&turned) };
        }
        // Measures added, subtracted or compared with each other: `top(cell) - top(sleeve) >= 1.5`.
        if let ExprKind::Binary { op, lhs, rhs } = &e.kind
            && (sums(lhs) || measured(rhs))
        {
            return self.check_sum(text, *op, lhs, rhs, e.span);
        }
        // A measure compared with a value: `min_wall(box) >= 1.6`, `volume(mug.cavity) >= 350 ml`.
        if let ExprKind::Binary { op, lhs, rhs } = &e.kind
            && let ExprKind::Call { callee, args } = &lhs.kind
            && let ExprKind::Name(n) = &callee.kind
            && crate::checks::MEASURES.contains(&n.as_str())
            // `clearance(slide)`, one fit class, is the printing value; `clearance(a, b)` measures.
            && !(n == "clearance" && args.len() == 1)
        {
            // A named argument the measure does not take is an error, not ignored.
            if let Err(why) = crate::checks::check_measure_args(n, args) {
                return CheckReport { text, pass: None, detail: why, look: None };
            }
            // Motion is followed once, for its value and what holds it.
            let mut how = String::new();
            // (Posed measures, `pose:`, are answered by `physics::defer` before this.)
            let got = if n == "moves" {
                self.measure_moves(args).map(|(v, t)| {
                    how = t;
                    (v, Dim::LENGTH)
                })
            } else if n == "stackup" || n == "stackup_rss" {
                crate::stackup::measure(self, args, n == "stackup_rss").map(|(v, t)| {
                    how = t;
                    (v, Dim::LENGTH)
                })
            } else if n == "gap" {
                self.measure_gap(args).map(|(v, t)| {
                    how = t;
                    (v, Dim::LENGTH)
                })
            } else if n == "clearance" {
                crate::seat::clearance(self, args).map(|(v, t)| {
                    how = t;
                    (v, Dim::LENGTH)
                })
            } else {
                self.measure(n, args)
            };
            let (v, dim) = match got {
                Ok(m) => m,
                Err(why) => return CheckReport { text, pass: None, detail: why, look: None },
            };
            // A feature made several times: every copy must pass, the worst one is shown.
            let mut copies_note = String::new();
            let v = match self.copy_values(n, args) {
                Some(vals) => {
                    let r = self.eval(rhs, None, false).ok();
                    let fails = |x: f64| r.clone().is_some_and(|r| matches!(binary(*op, Value::Num(x, Some(dim)), r, e.span), Ok(Value::Bool(false))));
                    let (x, words) = Self::decisive_copy(n, &vals, fails, *op);
                    copies_note = words;
                    x
                }
                None => v,
            };
            let shown = if n == "stackup" || n == "stackup_rss" {
                format!("{} is {} mm{how}", check_text(lhs), trim((v * 1000.0).round() / 1000.0))
            } else if n == "moves" || n == "clearance" {
                format!("{} is {}{how}", check_text(lhs), ploceus_lang::units::show((v * 100.0).round() / 100.0, dim))
            } else if n == "water_held" && v > 0.0 {
                let pools = self.measure_pools(args);
                format!("{} is {} mm³ ({} ml){}", check_text(lhs), trim(v.round()), trim((v / 100.0).round() / 10.0), pools)
            } else if n == "visible" {
                format!("{} is {}%{}", check_text(lhs), trim((v * 10.0).round() / 10.0), self.measure_visible(args).map(|x| x.1).unwrap_or_default())
            } else if n == "min_wall" {
                format!("{} is {}{}", check_text(lhs), ploceus_lang::units::show(v, dim), self.measure_wall(args))
            } else if n == "tip_angle" {
                format!("{} is {} deg{}", check_text(lhs), trim((v.to_degrees() * 10.0).round() / 10.0), if v < 0.0 { " (its centre of mass is outside its footprint: it falls over as it stands)" } else { "" }) + &self.stands_on(args)
            } else if crate::printing::MEASURES.contains(&n.as_str()) {
                let note = args.iter().find(|a| a.name.is_none()).and_then(|a| self.measure_target(&a.value).ok()).map_or(String::new(), |(pm, _)| crate::printing::measure_note(n, pm));
                let v = if dim == Dim::LENGTH || dim == Dim::AREA { v.round() } else { (v * 1e7).round() / 1e7 };
                format!("{} is {}{note}", check_text(lhs), ploceus_lang::units::show(v, dim))
            } else if n == "mass" {
                format!("{} is {}{}", check_text(lhs), ploceus_lang::units::show(v, dim), self.measure_mass_note(args))
            } else if n == "gap" && how.starts_with(": they overlap") {
                format!("{} is {}{how}: move them apart, or make room", check_text(lhs), ploceus_lang::units::show(v, dim))
            } else if n == "gap" && v <= crate::seat::CONTACT {
                // Touching: often a lid on its rim, meant to touch there.
                let ab: Vec<String> = args.iter().filter(|a| a.name.is_none()).take(2).map(|a| check_text(&a.value)).collect();
                let ab = ab.join(", ");
                format!("{} is {} (they touch): if they are meant to touch there (a lid on its rim), check `seated({ab})`, and the play where they should not touch with `clearance({ab}) >= …`", check_text(lhs), ploceus_lang::units::show(v, dim))
            } else if n == "gap" {
                let v = if v >= 0.1 { (v * 1000.0).round() / 1000.0 } else { v };
                format!("{} is {}{}", check_text(lhs), ploceus_lang::units::show(v, dim), if copies_note.is_empty() { &how } else { &copies_note })
            } else if dim == Dim::VOLUME {
                format!("{} is {} mm³ ({} ml){}", check_text(lhs), trim(v.round()), trim((v / 100.0).round() / 10.0), if n == "volume" { self.measure_volume_note(args) } else { String::new() })
            } else {
                format!("{} is {}{copies_note}", check_text(lhs), ploceus_lang::units::show(v, dim))
            };
            let mut no_unit = String::new();
            let judged = self.eval(rhs, None, false).and_then(|r| {
                // Equal to within what a measured solid can say: `depth(a) >= 6` holds at
                // 5.99999 mm.
                // (A part's or a hollow's volume is as well told in mm³: there, only where it is some thousand times the number.)
                if dim == Dim::VOLUME && let Value::Num(x, None) = &r && *x < 1000.0 && (n != "volume" || (300.0..3000.0).contains(&(v / *x))) {
                    no_unit = format!("; {0} has no unit and is taken as {0} mm³: `{0} ml` is a thousand times that", trim(*x));
                }
                let v = match &r {
                    // (Two that overlap have no gap or play at all, not one of 0: `gap(a, b) >= 0` asks for that.)
                    Value::Num(r, _) if matches!(n.as_str(), "gap" | "clearance") && how.starts_with(": they overlap") && matches!(op, BinOp::Ge | BinOp::Gt) => r.min(0.0) - 1.0,
                    Value::Num(r, _) if (v - r).abs() <= (r.abs() * 1e-4).min(1e-4) => *r,
                    _ => v,
                };
                binary(*op, Value::Num(v, Some(dim)), r, e.span)
            });
            return match judged {
                Ok(Value::Bool(b)) => {
                    let sharp = if n == "min_wall" && !b { self.sharp_in_rounded(args) } else { String::new() };
                    CheckReport { text, pass: Some(b), detail: shown + &no_unit + &sharp, look: None }
                }
                Ok(_) => CheckReport { text, pass: None, detail: "a check compares with <, <=, >, >= or ==".into(), look: None },
                Err(_) => CheckReport { text, pass: None, detail: format!("{shown}; {}", unread_limit(self, rhs, dim)), look: None },
            };
        }
        if let ExprKind::Binary { lhs, .. } = &e.kind
            && let ExprKind::Call { callee, .. } = &lhs.kind
                && let ExprKind::Name(n) = &callee.kind
                    && !FUNCS.contains(&n.as_str()) {
                        return CheckReport { text, pass: None, detail: format!("`{n}` is not a measure: checks measure {}", crate::checks::MEASURES.join(", ")), look: None };
                    }
        match self.eval(e, None, false) {
            Ok(Value::Bool(b)) => {
                // (`material(PETG).E >= 9 GPa`: what it is, not only that it is less.)
                let is = match &e.kind {
                    ExprKind::Binary { lhs, .. } if !matches!(lhs.kind, ExprKind::Num { .. }) => match self.eval(lhs, None, false) {
                        Ok(v @ Value::Num(..)) => format!("{} is {}", check_text(lhs), v.show()),
                        _ => String::new(),
                    },
                    _ => String::new(),
                };
                CheckReport { text, pass: Some(b), detail: is, look: None }
            }
            Ok(v) => CheckReport { text, pass: None, detail: format!("a check must be true/false, got {}", v.describe()), look: None },
            // A misspelt name: the check says what was meant, as the error would.
            Err(Fail::D(d)) => {
                let detail = match d.fix.as_deref().filter(|f| f.starts_with("did you mean")) {
                    Some(f) => format!("{}: {f}", d.message),
                    None => d.message,
                };
                CheckReport { text, pass: None, detail, look: None }
            }
            Err(Fail::Cascade(f)) => CheckReport { text, pass: None, detail: format!("depends on `{f}`, which failed"), look: None },
        }
    }

    /// A check that works with several measures, each put in as the number it came to.
    fn check_sum(&self, text: String, op: BinOp, lhs: &Expr, rhs: &Expr, span: Span) -> CheckReport {
        let mut each: Vec<String> = Vec::new();
        let mut side = |e: &Expr| -> Result<Value, String> {
            let e = self.with_measures(e, &mut each)?;
            self.eval(&e, None, false).map_err(|f| match f {
                Fail::D(d) => d.message,
                Fail::Cascade(f) => format!("depends on `{f}`, which failed"),
            })
        };
        let (l, r) = match side(lhs).and_then(|l| side(rhs).map(|r| (l, r))) {
            Ok(x) => x,
            Err(why) => return CheckReport { text, pass: None, detail: why, look: None },
        };
        // (Equal to within what a measured solid can say.)
        let l = match (l, &r) {
            (Value::Num(x, d), Value::Num(y, _)) if (x - y).abs() <= 1e-4 && d != Some(Dim::MASS) => Value::Num(*y, d),
            (l, _) => l,
        };
        let part = |e: &Expr, v: &Value| (!matches!(e.kind, ExprKind::Num { .. })).then(|| format!("{} is {}", check_text(e), match v { Value::Num(x, d) => Value::Num((x * 1e7).round() / 1e7, *d).show(), v => v.show() }));
        let mut said: Vec<String> = [part(lhs, &l), part(rhs, &r)].into_iter().flatten().collect();
        said.extend(each.into_iter().filter(|t| !said.contains(t)).collect::<Vec<_>>());
        match binary(op, l, r, span) {
            Ok(Value::Bool(b)) => CheckReport { text, pass: Some(b), detail: said.join("; "), look: None },
            Ok(_) => CheckReport { text, pass: None, detail: "a check compares with <, <=, >, >= or ==".into(), look: None },
            Err(Fail::D(d)) => CheckReport { text, pass: None, detail: format!("{}; {}", said.join("; "), d.message), look: None },
            Err(Fail::Cascade(f)) => CheckReport { text, pass: None, detail: format!("depends on `{f}`, which failed"), look: None },
        }
    }

    /// `e` with each measure in it as its number; what each came to goes in `each`.
    fn with_measures(&self, e: &Expr, each: &mut Vec<String>) -> Result<Expr, String> {
        let kind = match &e.kind {
            ExprKind::Binary { op, lhs, rhs } => ExprKind::Binary { op: *op, lhs: Box::new(self.with_measures(lhs, each)?), rhs: Box::new(self.with_measures(rhs, each)?) },
            ExprKind::Neg(x) => ExprKind::Neg(Box::new(self.with_measures(x, each)?)),
            ExprKind::Call { callee, args } => {
                let ExprKind::Name(n) = &callee.kind else { return Ok(e.clone()) };
                if !is_measure(n, args) {
                    let args = args.iter().map(|a| Ok(Arg { value: self.with_measures(&a.value, each)?, ..a.clone() })).collect::<Result<_, String>>()?;
                    return Ok(Expr { kind: ExprKind::Call { callee: callee.clone(), args }, span: e.span });
                }
                crate::checks::check_measure_args(n, args)?;
                let written = check_text(e);
                if !IN_SUMS.contains(&n.as_str()) {
                    return Err(format!("`{n}` is compared with a value on its own: write `check {written} >= …` (what can be added and subtracted: {})", IN_SUMS.join(", ")));
                }
                if args.iter().any(|a| a.name.as_ref().is_some_and(|k| k.name == "pose")) {
                    return Err(format!("`{written}` in a pose is compared with a value on its own: `check {written} >= …`"));
                }
                let (v, dim) = match n.as_str() {
                    "gap" => (self.measure_gap(args)?.0, Dim::LENGTH),
                    "clearance" => (crate::seat::clearance(self, args)?.0, Dim::LENGTH),
                    _ => self.measure(n, args)?,
                };
                if let Some(vals) = self.copy_values(n, args)
                    && vals.iter().any(|x| (x.1 - v).abs() > 1e-4)
                {
                    return Err(format!("`{written}` is of a feature made several times, each with its own: say which one, `{}[1]`", args.first().map_or(String::new(), |a| check_text(&a.value))));
                }
                each.push(format!("{written} is {}", Value::Num((v * 1e7).round() / 1e7, Some(dim)).show()));
                let (value, unit) = if dim == Dim::MASS { (v / 1e-6, "g") } else if dim == Dim::VOLUME { (v / 1000.0, "ml") } else { (v, "mm") };
                ExprKind::Num { value, unit: Some(unit.into()) }
            }
            _ => return Ok(e.clone()),
        };
        Ok(Expr { kind, span: e.span })
    }

    /// `check plugs_in(phone.usb)`: a plug and its cable can reach that `port`.
    fn check_plugs_in(&self, args: &[Arg]) -> Result<(bool, String), String> {
        let first = args.iter().find(|a| a.name.is_none()).ok_or("`plugs_in` needs a port: `plugs_in(phone.usb)`")?;
        let n = args.iter().filter(|a| a.name.is_none()).count();
        if n > 1 {
            return Err(format!("`plugs_in` is of one port, `plugs_in(phone.usb)`; it got {n}: write one check per port"));
        }
        let (pm, feat) = self.measure_target(&first.value)?;
        let Some(feat) = feat else {
            return Err(format!("give the socket a plug goes into, a `port` on `{p}`: `usb = cut port(9, 3.2) on <its face>` in `{p}`, then `plugs_in({p}.usb)`", p = pm.name));
        };
        let (n, hits, out) = self.plug_blocked(pm, &feat).ok_or_else(|| {
            format!("`{p}.{feat}` is not a `port`: write the socket as one where it really is, `{feat} = cut port(9, 3.2) on <its face>` in `{p}`, so the build knows a plug goes in there", p = pm.name)
        })?;
        if hits.is_empty() {
            return Ok((true, format!("a plug and its cable have room in front of it ({PLUG_ROUND} mm round, {out} mm straight out){}{}", if n > 1 { format!(", all {n}") } else { String::new() }, self.plug_or_block(pm, &feat).map_or(String::new(), |(t, o)| format!("; `{o}`, which is not made here, is {} mm in front of it: right if that is the plug, and in its way if it is not", trim((t * 10.0).round() / 10.0))))));
        }
        let (num, t, o) = &hits[0];
        let which = if n > 1 { format!(" ({} of {n}; [{num}] first)", hits.len()) } else { String::new() };
        Ok((false, format!("{} is in the way {} mm out from it{which}", if o == "the table" { "the table the design stands on".to_string() } else { format!("`{o}`") }, trim((t * 10.0).round() / 10.0)) + &self.plug_room(pm, &feat, o)))
    }

    fn builtin_check(&mut self, name: &str, args: &[Arg]) -> Option<(bool, String)> {
        let parts: Vec<&PartModel> = args
            .iter()
            .filter(|a| a.name.is_none())
            .filter_map(|a| match &a.value.kind {
                ExprKind::Name(n) => self.part_index.get(n).and_then(|&i| self.parts.get(i)),
                _ => None,
            })
            .collect();
        match name {
            "single_solid" => {
                let bad: Vec<String> = parts
                    .iter()
                    .filter_map(|p| {
                        // A sealed hollow is a shell of its own but not a separate solid.
                        let solids = p.topology().map_or_else(|| p.body.as_ref().map_or(0, |b| b.shells.len()), |t| t.solids);
                        (solids != 1).then(|| format!("{} has {solids} solids", p.name))
                    })
                    .collect();
                Some((bad.is_empty(), bad.join(", ")))
            }
            "printable" => Some(crate::printing::check_printable(&parts, &crate::printing::loads())),
            "makeable" => Some(crate::making::check(self, &parts)),
            "fits_bed" => {
                // Without `bed:`, the printer's bed (`printer { bed: … }`, or the default).
                let b = match args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == "bed")) {
                    Some(bed) => {
                        let Ok(Value::Size(b)) = self.eval(&bed.value, None, false) else { return None };
                        b
                    }
                    None => crate::printer::current().bed.to_vec(),
                };
                let bed = [b.first().copied().unwrap_or(f64::INFINITY), b.get(1).copied().unwrap_or(f64::INFINITY), b.get(2).copied().unwrap_or(f64::INFINITY)];
                let mut worst = Vec::new();
                let mut askew = Vec::new();
                for p in &parts {
                    if let Some((lo, hi)) = p.body.as_ref().and_then(|b| b.bounds()) {
                        let d = hi - lo;
                        // As it stands, or turned a quarter turn on the bed.
                        // As it lies on the bed: `print: -y` stands it on its -y side.
                        let side = crate::printing::side_for(p, &crate::printing::loads(), None).0;
                        let pose = crate::printer::pose_of(p, &side);
                        if !crate::printer::lies_on(p, &side, &bed) {
                            let other = ["-z", "-y", "-x"].into_iter().filter(|s| *s != side)
                                // (A flat thing stood on its edge fits and does not print well.)
                                .filter(|s| crate::printer::pose_of(p, s)[2] < 3.0 * pose[2].max(40.0))
                                .find(|s| crate::printer::lies_on(p, s, &bed)).map_or(String::new(), |s| format!("; it fits on its {s} side, `print: {s}` on the part"));
                            let how = if side == "-z" { String::new() } else { format!(" ({} x {} x {} mm with its {side} side down)", trim(pose[0]), trim(pose[1]), trim(pose[2])) };
                            worst.push(format!("{} is {} x {} x {} mm{how}{other}", p.name, trim(d.x), trim(d.y), trim(d.z)));
                        } else if pose[0].max(pose[1]) > bed[0].max(bed[1]) + 1e-6 {
                            askew.push(format!("`{}` ({} mm long) only corner to corner", p.name, trim(pose[0].max(pose[1]))));
                        }
                    }
                }
                let mut detail = if worst.is_empty() { askew } else { worst.clone() }.join(", ");
                if !args.iter().any(|a| a.name.as_ref().is_some_and(|n| n.name == "bed")) {
                    let pr = crate::printer::current();
                    let on = format!("on the {}{} bed", pr.bed_text(), if pr.given.contains(&"bed") { " printer" } else { " assumed (no `printer { bed: … }`)" });
                    detail = if detail.is_empty() { on } else { format!("{detail}, {on}") };
                }
                Some((worst.is_empty(), detail))
            }
            _ => None,
        }
    }

    /// Evaluate an expression. `cur` is the part being built (for feature names); `arg` allows a
    /// bare unknown word to stand for an option (`ends: pointed`).
    pub fn eval(&self, e: &Expr, cur: Option<&PartModel>, arg: bool) -> R<Value> {
        let s = e.span;
        Ok(match &e.kind {
            ExprKind::Num { value, unit: None } => Value::Num(*value, None),
            ExprKind::Num { value, unit: Some(u) } => {
                let (v, d) = ploceus_lang::units::quantity(*value, u).expect("lexer only accepts known units");
                Value::Num(v, Some(d))
            }
            ExprKind::Str(t) => Value::Str(t.clone()),
            ExprKind::Bool(b) => Value::Bool(*b),
            ExprKind::Words(w) => Value::Words(w.clone()),
            ExprKind::Name(n) => self.name(n, s, cur, arg)?,
            ExprKind::Neg(x) => match self.eval(x, cur, arg)? {
                // A temperature is negated as it is written, in °C: `-t` of 20 °C is -20 °C.
                Value::Num(v, Some(d)) if d == Dim::TEMPERATURE => Value::Num(2.0 * ploceus_lang::units::ZERO_C - v, Some(d)),
                Value::Num(v, d) => Value::Num(-v, d),
                Value::Dir(d) => Value::Dir(flip(&d)),
                v => return Err(err("E0301", format!("cannot negate {}", v.describe()), s)),
            },
            ExprKind::Binary { op, lhs, rhs } => {
                let (a, b) = (self.eval(lhs, cur, false)?, self.eval(rhs, cur, false)?);
                binary(*op, a, b, s).map_err(|e| self.unitless(e, lhs, rhs, cur))?
            }
            ExprKind::Record(fs) => {
                let mut out = Vec::new();
                for (k, x) in fs {
                    if !matches!(k.name.as_str(), "x" | "y" | "z" | "angle" | "lat" | "tube") {
                        return Err(Fail::D(Diag::error("E0302", format!("unknown coordinate `{}`", k.name), k.span).fix("coordinates are x, y and z (and `angle` around a round face, `lat` on a sphere, `tube` on a torus)")));
                    }
                    out.push((k.name.clone(), self.eval(x, cur, false)?));
                }
                Value::Record(out)
            }
            ExprKind::List(xs) => {
                let mut out = Vec::with_capacity(xs.len());
                for x in xs {
                    self.list_item(x, cur, &mut out)?;
                }
                Value::List(out)
            }
            ExprKind::For { .. } => return Err(Fail::D(Diag::error("E0303", "`for` is written inside a list", s).fix("e.g. `[for i in 0..8: [i * 5, 0]]`"))),
            ExprKind::Range { .. } => {
                return Err(Fail::D(Diag::error("E0303", "a range lo..hi is only used in `param … in lo..hi`", s)));
            }
            ExprKind::Index { base, index } => {
                // (`[for i in 1..n: card[i]]`: one of several made in a loop, by a number worked out.)
                let one = match &base.kind {
                    ExprKind::Name(n) if self.vars.get(n).is_none() && !self.part_index.contains_key(n) && !cur.is_some_and(|c| c.feats.iter().any(|f| f.name == *n)) => match self.eval(index, cur, false)? {
                        Value::Num(k, None) if k.fract() == 0.0 && k >= 0.0 => Some(format!("{n}{}", k as u64)).filter(|m| self.part_index.contains_key(m) || cur.is_some_and(|c| c.feats.iter().any(|f| f.name == *m))),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(m) = one {
                    return self.eval(&Expr { kind: ExprKind::Name(m), span: s }, cur, false);
                }
                let b = self.eval(base, cur, false)?;
                let k = self.eval(index, cur, false)?;
                self.index(b, k, s, cur)?
            }
            // `base.plate` inside `part base` is its own feature `plate`.
            ExprKind::Field { base, field }
                if let ExprKind::Name(n) = &base.kind
                    && cur.is_some_and(|c| c.name == *n && !c.feats.iter().any(|f| f.name == *n) && c.feats.iter().any(|f| f.name == field.name)) =>
            {
                Value::Feature(PartRef::Current, field.name.clone())
            }
            ExprKind::Field { base, field } => {
                let b = self.eval(base, cur, false)?;
                self.field(b, &field.name, field.span, cur)?
            }
            ExprKind::Call { callee, args } => match &callee.kind {
                ExprKind::Name(n) => self.call(n, callee.span, args, s, cur)?,
                ExprKind::Field { base, field } => {
                    let b = self.eval(base, cur, false)?;
                    self.method(b, &field.name, field.span, args, cur)?
                }
                // `web(2)(h: 4)`: an outline a function gives, with its height.
                _ => match self.eval(callee, cur, false)? {
                    Value::Shape(sh) => self.named_shape("this outline", &sh, args, s, cur)?,
                    _ => return Err(err("E0305", "only named functions can be called", s)),
                },
            },
        })
    }

    /// An item of a list: one value, or those a `for` stands for.
    fn list_item(&self, x: &Expr, cur: Option<&PartModel>, out: &mut Vec<Value>) -> R<()> {
        // Far more than any outline needs, and few enough that a slip answers at once.
        const MOST: usize = 2000;
        // `for i in 0..8 if i != 4: …`: nothing for that one.
        if let ExprKind::Call { callee, args } = &x.kind
            && let [when, body] = args.as_slice()
            && matches!(&callee.kind, ExprKind::Name(n) if n == "if")
        {
            return match self.eval(&when.value, cur, false)? {
                Value::Bool(true) => self.list_item(&body.value, cur, out),
                Value::Bool(false) => Ok(()),
                v => Err(Fail::D(Diag::error("E0303", format!("`if` takes what is true or not, got {}", v.describe()), when.value.span).fix("e.g. `[for i in 0..8 if i != 4: [i * 5, 0]]`"))),
            };
        }
        let ExprKind::For { var, lo, hi, body } = &x.kind else {
            out.push(self.eval(x, cur, false)?);
            return Ok(());
        };
        let Some(hi) = hi else {
            // `for p in pts: …`: each item of a list.
            let list = self.eval(lo, cur, false)?;
            let n = match &list {
                Value::List(v) => v.len(),
                Value::Points(p) => p.len(),
                Value::LocalPoints(p) => p.len(),
                v => {
                    return Err(Fail::D(
                        Diag::error("E0303", format!("`for` goes through a list or counts over a range, got {}", v.describe()), lo.span)
                            .fix(format!("e.g. `for {0} in 0..8: [{0} * 5, 0]`, or `for {0} in pts: [{0}[1], {0}[2] + 3]` with `let pts = [[0, 0], [10, 4]]`", var.name)),
                    ));
                }
            };
            for i in 1..=n {
                if out.len() >= MOST {
                    return Err(Fail::D(Diag::error("E0303", format!("this list has more than {MOST} items"), x.span).fix("use fewer: a spline through 10 to 30 points follows most curves")));
                }
                let item = ExprKind::Index { base: lo.clone(), index: Box::new(Expr { kind: ExprKind::Num { value: i as f64, unit: None }, span: lo.span }) };
                self.list_item(&with_value(body, &var.name, &item), cur, out)?;
            }
            return Ok(());
        };
        let whole = |e: &Expr| match self.eval(e, cur, false)? {
            // (`floor(length / pitch)` of two lengths too, whatever unit its number kept.)
            Value::Num(v, d) if d.is_none_or(|d| d.is_none()) && (v - v.round()).abs() < 1e-9 && v.abs() < 1e9 => Ok(v.round() as i64),
            v => Err(Fail::D(Diag::error("E0303", format!("`for` counts in whole numbers, got {}", v.describe()), e.span).fix("count with whole numbers and work the size out from them: `[for i in 0..8: [i * 2.5, 0]]`"))),
        };
        let (a, b) = (whole(lo)?, whole(hi)?);
        if b < a {
            return Err(Fail::D(Diag::error("E0303", format!("`for {} in {a}..{b}` counts up, so it has nothing to count", var.name), lo.span.to(hi.span)).fix(format!("to go backwards, count up and subtract: `for {0} in {b}..{a}: … {1} - {0} …`", var.name, a + b))));
        }
        for i in a..=b {
            if out.len() >= MOST {
                return Err(Fail::D(Diag::error("E0303", format!("this list has more than {MOST} items"), x.span).fix("use fewer: a spline through 10 to 30 points follows most curves")));
            }
            self.list_item(&with_value(body, &var.name, &ExprKind::Num { value: i as f64, unit: None }), cur, out)?;
        }
        Ok(())
    }

    fn name(&self, n: &str, s: Span, cur: Option<&PartModel>, arg: bool) -> R<Value> {
        if let Some(v) = self.vars.get(n) {
            return Ok(v.clone());
        }
        if let Some(c) = cur {
            if c.failed.iter().any(|f| f == n) {
                return Err(Fail::Cascade(n.to_string()));
            }
            if c.feats.iter().any(|f| f.name == n) {
                return Ok(Value::Feature(PartRef::Current, n.to_string()));
            }
        }
        if let Some(&i) = self.part_index.get(n) {
            if self.parts.built(i) {
                return Ok(Value::Part(i));
            }
            if cur.is_some_and(|c| c.name == n) {
                return Err(Fail::D(Diag::error("E0306", format!("part `{n}` refers to itself"), s).fix(match &cur.map_or(Vec::new(), |c| c.feats.iter().map(|f| f.name.as_str()).collect::<Vec<_>>())[..] {
                    [] => "name one of its features instead, once it has one".to_string(),
                    [all @ .., last] => format!("name the feature that makes the face, e.g. `{0}.top` (so far: `{1}`). Where several make up one outline: `edges({0}.top, [{0}, …])`", all.first().unwrap_or(last), [all, &[*last]].concat().join("`, `")),
                })));
            }
            return Err(Fail::D(Diag::error("E0306", format!("part `{n}` is defined further down"), s).fix(format!("move `part {n}` above this line"))));
        }
        match n {
            "x" | "y" | "z" => return Ok(Value::Dir(format!("+{n}"))),
            "pi" | "PI" => return Ok(Value::Num(PI, Some(Dim::NONE))),
            // The printer's material: `material.yield`, `material.softening`.
            "material" => return crate::matprops::design_material(s),
            "std" => {
                return Err(Fail::D(
                    Diag::error("E0581", "a standard part is a whole part: use it as a part's first line, one to a part", s)
                        .fix("give each one a part of its own: `part lock_nut bought { nut = std.<name>(…) at {…} }`"),
                ));
            }
            _ => {}
        }
        // (One whose own line has an error is no word either: that line is what to put right.)
        if arg && !self.valueless.iter().any(|v| v == n) {
            return Ok(Value::Words(vec![n.to_string()]));
        }
        let mut cands: Vec<&str> = self.vars.keys().map(String::as_str).collect();
        if let Some(c) = cur {
            cands.extend(c.feats.iter().map(|f| f.name.as_str()));
        }
        let d = Diag::error("E0206", format!("unknown name `{n}`"), s);
        // One of several made in a `for` round lines (`fin[i] = …`): `fin1`, `fin2`.
        let made = (1..).take_while(|i| cands.contains(&format!("{n}{i}").as_str()) || self.part_index.contains_key(&format!("{n}{i}"))).count();
        if made > 1 {
            return Err(Fail::D(d.fix(format!("`{n}` was made in a loop, once for each number: take one by it, `{n}[1]` to `{n}[{made}]`, all of them in a list `[for i in 1..{made}: {n}[i]]`, or put this line inside the loop, with a number of its own (`round[i] = … {n}[i] …`)"))));
        }
        Err(Fail::D(match suggest(n, cands) {
            Some(x) => d.fix(format!("did you mean `{x}`?")),
            None => d.fix("features can only use features defined above them"),
        }))
    }

    fn feat_info<'a>(&'a self, pr: PartRef, name: &str, cur: Option<&'a PartModel>) -> Option<&'a crate::FeatInfo> {
        let part = match pr {
            PartRef::Current => cur?,
            PartRef::Other(i) => self.parts.get(i)?,
        };
        let (name, _) = crate::value::split_copy(name);
        part.feats.iter().find(|f| f.name == name)
    }

    /// `posts[2]`: one copy of a feature made several times, counted from 1 in the order its
    /// places were written.
    fn index(&self, b: Value, k: Value, s: Span, cur: Option<&PartModel>) -> R<Value> {
        // `cols[2]`: one item of a list, counted from 1 like copies.
        let items = match &b {
            Value::List(v) => Some(v.clone()),
            Value::Points(p) => Some(p.iter().map(|p| Value::Point(*p)).collect()),
            Value::LocalPoints(p) => Some(p.iter().map(|p| Value::List(vec![Value::Num(p.x, None), Value::Num(p.y, None)])).collect()),
            Value::Size(v) => Some(v.iter().map(|x| Value::Num(*x, Some(Dim::LENGTH))).collect::<Vec<_>>()),
            _ => None,
        };
        if let Some(items) = items {
            return match k {
                Value::Num(v, None) if v.fract() == 0.0 && v >= 1.0 && v <= items.len() as f64 => Ok(items[v as usize - 1].clone()),
                k => Err(Fail::D(Diag::error("E0304", format!("this list has {} item{}, so there is no item {}", items.len(), if items.len() == 1 { "" } else { "s" }, k.show()), s).fix(format!("items are counted from 1: `[1]` to `[{}]`", items.len())))),
            };
        }
        // `holes.bore[2]` is copy 2's: `holes[2].bore`. `board.facing(+x)[2]`: one of several faces.
        if let (Value::Faces(pr, name, roles), Value::Num(v, None)) = (&b, &k)
            && v.fract() == 0.0
            && *v >= 1.0
        {
            let copies = self.feat_info(*pr, name, cur).map_or(0, |fi| fi.instances.len());
            if roles.len() == 1 && crate::value::split_copy(name).1.is_none() && copies > 1 && *v <= copies as f64 {
                return Ok(Value::Faces(*pr, format!("{name}[{}]", *v as u32), roles.clone()));
            }
            if roles.len() > 1 && *v <= roles.len() as f64 {
                return Ok(Value::Faces(*pr, name.clone(), vec![roles[*v as usize - 1].clone()]));
            }
        }
        let Value::Feature(pr, name) = b else {
            return Err(err("E0304", format!("only a feature made several times can be indexed, like `posts[2]`; got {}", b.describe()), s));
        };
        if crate::value::split_copy(&name).1.is_some() {
            return Err(err("E0304", format!("`{name}` is one copy already"), s));
        }
        let n = self.feat_info(pr, &name, cur).map_or(0, |fi| fi.instances.len());
        let k = match k {
            Value::Num(v, None) if v.fract() == 0.0 && v >= 1.0 && v <= n as f64 => v as u32,
            Value::Num(v, None) if v.fract() == 0.0 => {
                let fix = if n == 1 { format!("use `{name}` itself") } else { format!("its copies are `{name}[1]` to `{name}[{n}]`, in the order its places were written") };
                return Err(Fail::D(Diag::error("E0304", format!("`{name}` has {n} {}, so there is no `{name}[{v}]`", if n == 1 { "copy" } else { "copies" }), s).fix(fix)));
            }
            other => return Err(err("E0304", format!("a copy is picked by a whole number from 1, like `{name}[2]`; got {}", other.describe()), s)),
        };
        Ok(Value::Feature(pr, format!("{name}[{k}]")))
    }

    /// Which way a flat face looks, and a point on it, when all it names lies in one plane.
    fn level_of(&self, pr: PartRef, name: &str, roles: &[String], cur: Option<&PartModel>) -> Option<(ploceus_geom::Vec3, ploceus_geom::Vec3)> {
        let fi = self.feat_info(pr, name, cur)?;
        let copy = crate::value::split_copy(name).1;
        let mut found: Option<(ploceus_geom::Vec3, ploceus_geom::Vec3)> = None;
        for i in fi.instances.iter().filter(|i| copy.is_none_or(|c| i.number == c || fi.instances.len() == 1)) {
            for (_, p) in i.faces.iter().filter(|x| roles.contains(&x.0)) {
                let p = p.as_ref()?.frame;
                match found {
                    Some((n, o)) if n.dot(p.z) < 1.0 - 1e-9 || (p.origin - o).dot(n).abs() > 1e-6 => return None,
                    _ => found = Some((p.z, p.origin)),
                }
            }
        }
        found
    }

    fn field(&self, b: Value, f: &str, s: Span, cur: Option<&PartModel>) -> R<Value> {
        Ok(match b {
            Value::Feature(pr, name) => match f {
                "center" => {
                    let fi = self.feat_info(pr, &name, cur).expect("feature exists");
                    Value::Point(fi.first(crate::value::split_copy(&name).1).centroid)
                }
                "edges" => Value::Edges(vec![EdgeSel { a: face_sel(&Value::Feature(pr, name), s)?, b: None, along: None, planes: vec![] }]),
                "corners" => return Err(err("E0307", format!("`{name}.corners` needs parentheses: `{name}.corners(inset: 2)`"), s)),
                _ => {
                    // A component's inner feature: `posts.bore` is every face of its `bore`.
                    let known: Vec<String> = self.feat_info(pr, &name, cur).map(|fi| fi.instances[0].faces.iter().map(|(r, _)| r.clone()).collect()).unwrap_or_default();
                    let inner: Vec<String> = known.iter().filter(|r| r.strip_prefix(f).is_some_and(|rest| rest.starts_with('.'))).cloned().collect();
                    // `fan.body.holes`: a standard part's connector reached through the feature
                    // that made it (it belongs to the part: `fan.holes`).
                    let trimming = match pr {
                        PartRef::Other(i) => Some(&self.parts[i]),
                        PartRef::Current => cur,
                    }
                    .is_some_and(|p| p.trims.iter().any(|t| t == crate::value::split_copy(&name).0));
                    let part_feats = match pr {
                        PartRef::Other(i) => Some(&self.parts[i].feats),
                        PartRef::Current => cur.map(|p| &p.feats),
                    };
                    // A cut drawn from its closed end out through a face has its `floor` in the
                    // air: its floor is the end that is there, whichever way it was drawn.
                    let body = match pr {
                        PartRef::Other(i) => self.parts[i].body.as_ref(),
                        PartRef::Current => cur.and_then(|p| p.body.as_ref()),
                    };
                    let there = |role: &str| {
                        let (base, copy) = crate::value::split_copy(&name);
                        body.is_some_and(|b| b.faces.iter().flat_map(|x| std::iter::once(&x.tag).chain(&x.merged)).any(|t| t.feature == base && t.role == role && crate::value::is_copy(t.instance, copy)))
                    };
                    if f == "floor" && known.iter().any(|r| r == "opening") && known.iter().any(|r| r == "floor") && !there("floor") && there("opening") {
                        return Ok(Value::Faces(pr, name, vec!["opening".to_string()]));
                    }
                    if !known.iter().any(|r| r == f) && inner.is_empty() && part_feats.is_some_and(|fs| fs.iter().any(|x| x.name == f)) {
                        Value::Feature(pr, f.to_string())
                    } else if let (true, Some(own)) = (inner.is_empty() && !known.iter().any(|r| r == f), [("bore", "side"), ("side", "bore")].iter().find(|x| x.0 == f && known.iter().any(|r| r == x.1))) {
                        // The one round wall of a cylinder cut out (`side`) or of a hole (`bore`), by either name.
                        Value::Faces(pr, name, vec![own.1.to_string()])
                    } else if let (true, Some(own)) = (!known.iter().any(|r| r == f) && trimming, [("opening", "top"), ("floor", "bottom")].iter().find(|x| x.0 == f && known.iter().any(|r| r == x.1))) {
                        // The ends of an `intersect` shape, by the names they had.
                        Value::Faces(pr, name, vec![own.1.to_string()])
                    } else if !known.iter().any(|r| r == f) && !inner.is_empty() {
                        Value::Faces(pr, name, inner)
                    } else {
                        Value::Faces(pr, name, vec![f.to_string()])
                    }
                }
            },
            Value::Faces(pr, name, roles) => {
                if f == "edges" {
                    return Ok(Value::Edges(vec![EdgeSel { a: face_sel(&Value::Faces(pr, name, roles), s)?, b: None, along: None, planes: vec![] }]));
                }
                // `body.top.z`: how high a level face lies.
                if matches!(f, "x" | "y" | "z")
                    && let Some(at) = self.level_of(pr, &name, &roles, cur)
                {
                    let k = axis(f);
                    return match at {
                        (n, p) if n[k].abs() > 1.0 - 1e-9 => Ok(Value::Num(p[k], Some(Dim::LENGTH))),
                        (n, _) => {
                            let e = err("E0308", format!("`{name}.{}` lies at no one {f}: it runs along it", roles.join(",")), s);
                            Err(match ["x", "y", "z"].iter().find(|a| n[axis(a)].abs() > 1.0 - 1e-9) {
                                Some(a) => e.with_fix(&format!("it lies at one {a}: `{name}.{}.{a}`; its middle is `{name}.center.{f}`", roles.join(","))),
                                None => e,
                            })
                        }
                    };
                }
                // `posts.bore.floor`: one face of a component's inner feature.
                if let Some((pre, _)) = roles.first().and_then(|r| r.split_once('.'))
                    && roles.iter().all(|r| r.starts_with(&format!("{pre}.")))
                {
                    let want = format!("{pre}.{f}");
                    if roles.contains(&want) {
                        return Ok(Value::Faces(pr, name, vec![want]));
                    }
                    let names: Vec<String> = roles.iter().map(|r| format!("{name}.{r}")).collect();
                    return Err(err("E0308", format!("`{name}.{pre}` has no face `{f}`"), s).with_fix(&format!("its faces are: {}", names.join(", "))));
                }
                let e = err("E0308", format!("face `{name}.{}` has no `.{f}`", roles.join(",")), s);
                return Err(if matches!(f, "outer" | "outside" | "outline" | "edge" | "rim" | "perimeter") {
                    e.with_fix(&format!("the edges round it are `{name}.{}.edges`", roles.join(",")))
                } else {
                    e
                });
            }
            Value::Part(i) => {
                let p = &self.parts[i];
                if p.failed.iter().any(|x| x == f) {
                    return Err(Fail::Cascade(format!("{}.{f}", p.name)));
                }
                if p.feats.iter().any(|x| x.name == f) {
                    Value::Feature(PartRef::Other(i), f.to_string())
                } else if f == "material" {
                    // `box.material.yield`: what the part is made of, with its properties.
                    return crate::matprops::part_material(p, s);
                } else {
                    let d = Diag::error("E0309", format!("part `{}` has no feature `{f}`", p.name), s);
                    return Err(Fail::D(match suggest(f, p.feats.iter().map(|x| x.name.as_str())) {
                        Some(x) => d.fix(format!("did you mean `{x}`?")),
                        None => d.fix(format!("its features are: {}", p.feats.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", "))),
                    }));
                }
            }
            Value::Point(p) if matches!(f, "x" | "y" | "z") => Value::Num([p.x, p.y, p.z][axis(f)], Some(Dim::LENGTH)),
            // `size(w, d, h)` reads back by axis or by the names it was written with.
            Value::Size(v) if matches!(f, "w" | "l" | "d" | "h") => {
                let a = match f { "w" | "l" => "x", "d" => "y", _ => "z" };
                return self.field(Value::Size(v), a, s, cur);
            }
            Value::Size(v) if matches!(f, "x" | "y" | "z") => {
                Value::Num(*v.get(axis(f)).ok_or_else(|| Fail::D(Diag::error("E0310", format!("this size has no {f}"), s).fix("a size written with two values has x and y (or w and d) only: give it a third, `size(w, d, h)`")))?, Some(Dim::LENGTH))
            }
            // A material's properties (`material(PETG).yield`), or any named values.
            Value::Record(fs) => match fs.iter().find(|(k, _)| k == f) {
                Some((_, v)) => v.clone(),
                None => {
                    let d = Diag::error("E0310", format!("this has no `.{f}`"), s);
                    return Err(Fail::D(match suggest(f, fs.iter().map(|(k, _)| k.as_str())) {
                        Some(x) => d.fix(format!("did you mean `.{x}`?")),
                        None => d.fix(format!("it has {}", fs.iter().map(|(k, _)| format!("`.{k}`")).collect::<Vec<_>>().join(", "))),
                    }));
                }
            },
            // `[a.top, b.top].edges`: those of each.
            Value::List(xs) if f == "edges" && !xs.is_empty() && xs.iter().all(|x| matches!(x, Value::Feature(..) | Value::Faces(..))) => {
                Value::List(xs.into_iter().map(|x| self.field(x, f, s, cur)).collect::<R<_>>()?)
            }
            other => {
                // A value, not a feature or part: faces and fields belong to those. A param or
                // `let` with the same name as a feature hides the feature.
                let fix = match &other {
                    Value::Num(..) => format!("`.{f}` is read from a part, a feature or a face; this name is a number (a `param` or `let`): if a feature has the same name, rename one of them"),
                    _ => format!("`.{f}` is read from a part, a feature, a face, a point (`.x`), a size or a material"),
                };
                return Err(Fail::D(Diag::error("E0310", format!("{} has no `.{f}`", other.describe()), s).fix(fix)));
            }
        })
    }

    /// `arm.side(+z)` where no side has that name but one flat face of `arm` looks that way: that
    /// one (the top of a box, or the end of a bar that lies along it).
    fn side_facing(&self, pr: PartRef, name: &str, cur: Option<&PartModel>, role: &str, d: &str) -> Option<String> {
        let sign = if d.starts_with('-') { -1.0 } else { 1.0 };
        let want = match d.strip_prefix(['+', '-'])? {
            "x" => ploceus_geom::Vec3::X * sign,
            "y" => ploceus_geom::Vec3::Y * sign,
            "z" => ploceus_geom::Vec3::Z * sign,
            _ => return None,
        };
        let faces = &self.feat_info(pr, name, cur)?.first(crate::value::split_copy(name).1).faces;
        if faces.iter().any(|(r, _)| r == role) {
            return None;
        }
        // (Of a cut, `side(-z)` is the wall on its -z side, as its `side(-y)` is the one on its -y
        // side: they face into the cut, the other way.)
        let want = if faces.iter().any(|(r, _)| r == "opening") { -want } else { want };
        let mut of = faces.iter().filter(|(_, p)| p.as_ref().is_some_and(|p| p.frame.z.dot(want) > 1.0 - 1e-6));
        match (of.next(), of.next()) {
            (Some((r, _)), None) => Some(r.clone()),
            _ => None,
        }
    }

    fn method(&self, b: Value, m: &str, ms: Span, args: &[Arg], cur: Option<&PartModel>) -> R<Value> {
        if m == "edges" && matches!(b, Value::Feature(..) | Value::Faces(..)) {
            let mut a = self.args("edges", args, ms, cur)?;
            let along = along(&mut a)?;
            a.finish(&["along"])?;
            return Ok(Value::Edges(vec![EdgeSel { a: face_sel(&b, ms)?, b: None, along, planes: vec![] }]));
        }
        // `body.top.piece(+x)`: one piece of a face that a later feature split (see `refs`).
        if m == "piece"
            && let Value::Faces(pr, name, roles) = &b
        {
            let label = match args {
                [a] => match self.eval(&a.value, cur, false)? {
                    Value::Dir(d) => d,
                    Value::Num(i, None) if i >= 1.0 && i.fract() == 0.0 => format!("{i}"),
                    v => return Err(err("E0545", format!("`piece(…)` takes a direction like +x or a piece number, got {}", v.describe()), a.value.span)),
                },
                _ => return Err(err("E0545", "`piece(…)` takes one direction like +x, or a piece number", ms)),
            };
            return Ok(Value::Faces(*pr, name.clone(), roles.iter().map(|r| crate::refs::piece_role(r, &label)).collect()));
        }
        // `tray.back.side(+y)`: of the faces of a line inside a component, those that look that way.
        if let Value::Faces(pr, name, roles) = &b
            && m == "side"
            && roles.iter().all(|r| r.contains('.'))
        {
            let mut out: Vec<String> = Vec::new();
            for a in args {
                let word = match self.eval(&a.value, cur, true)? {
                    Value::Dir(d) => d,
                    Value::Words(w) if w.len() == 1 => w[0].clone(),
                    Value::Num(i, None) if i >= 1.0 && i.fract() == 0.0 => format!("{i}"),
                    v => return Err(err("E0312", format!("`side(…)` takes directions like +x or -y, or a point number of a polygon, got {}", odd_number(&v)), a.value.span)),
                };
                let of: Vec<&String> = roles.iter().filter(|r| r.ends_with(&format!(".side({word})"))).collect();
                if of.is_empty() {
                    let line = roles.first().and_then(|r| r.rsplit_once('.')).map_or("", |r| r.0);
                    let mut sides: Vec<&str> = roles.iter().filter_map(|r| r.rsplit_once('.')).map(|r| r.1).collect();
                    sides.sort_unstable();
                    sides.dedup();
                    return Err(err("E0311", format!("`{name}.{line}` has no `side({word})`"), ms).with_fix(&format!("it has {}", sides.iter().map(|s| format!("`.{s}`")).collect::<Vec<_>>().join(", "))));
                }
                for r in of {
                    if !out.contains(r) {
                        out.push(r.clone());
                    }
                }
            }
            return Ok(Value::Faces(*pr, name.clone(), out));
        }
        let Value::Feature(pr, name) = b else {
            return Err(err("E0311", format!("{} has no `.{m}(…)`", b.describe()), ms));
        };
        match m {
            "side" | "end" | "corner" | "round" => {
                let mut roles = Vec::new();
                for a in args {
                    // (`side(if k < 3 then cone else shaft)`: one name or the other.)
                    let mut value = &a.value;
                    while let ExprKind::Call { callee, args } = &value.kind
                        && let (ExprKind::Name(n), [when, yes, no]) = (&callee.kind, &args[..])
                        && n == "if"
                        && let Value::Bool(b) = self.eval(&when.value, cur, false)?
                    {
                        value = if b { &yes.value } else { &no.value };
                    }
                    // (A point's name is meant here also where a param has the same one.)
                    if let ExprKind::Name(n) = &value.kind
                        && let role = format!("{m}({n})")
                        && let Some(fi) = self.feat_info(pr, &name, cur)
                        && fi.first(crate::value::split_copy(&name).1).faces.iter().any(|f| f.0 == role)
                    {
                        roles.push(role);
                        continue;
                    }
                    match self.eval(value, cur, true)? {
                        Value::Dir(d) if m != "round" => {
                            let role = format!("{m}({d})");
                            roles.push(if m == "side" { self.side_facing(pr, &name, cur, &role, &d).unwrap_or(role) } else { role });
                        }
                        // A named point of an outline: the side from it, the round at it.
                        Value::Words(w) if (m == "side" || m == "round") && w.len() == 1 && crate::everyday::valid_point_name(&w[0]) => roles.push(format!("{m}({})", w[0])),
                        // Faces of an outline, by the number of the point their segment starts at.
                        Value::Num(i, None) if (m == "side" || m == "round") && i >= 1.0 && i.fract() == 0.0 => roles.push(format!("{m}({i})")),
                        v => {
                            return Err(err(
                                "E0312",
                                format!("`{m}(…)` takes directions like +x or -y, or a point number of a polygon, got {}", odd_number(&v)),
                                value.span,
                            ));
                        }
                    }
                }
                Ok(Value::Faces(pr, name, roles))
            }
            // A face of an imported part by its number, as messages and `ploceus import` give it:
            // a hole's wall faces no way, and has no name in its file.
            "face" => {
                let fi = self.feat_info(pr, &name, cur).expect("feature exists");
                let has: Vec<&str> = fi.first(crate::value::split_copy(&name).1).faces.iter().map(|f| f.0.as_str()).filter(|r| r.starts_with("face(")).collect();
                if has.is_empty() {
                    return Err(err("E0311", format!("the faces of `{name}` have names, not numbers"), ms).with_fix("numbers are for imported shapes; faces are named like body.top, body.side(+x)"));
                }
                let mut roles = Vec::new();
                for a in args {
                    let role = match self.eval(&a.value, cur, false)? {
                        Value::Num(i, None) if i >= 1.0 && i.fract() == 0.0 => format!("face({i})"),
                        v => return Err(err("E0312", format!("`face(…)` takes a face's number, got {}", v.describe()), a.value.span)),
                    };
                    if !has.contains(&role.as_str()) {
                        return Err(err("E0312", format!("`{name}` has no `{role}`"), a.value.span).with_fix(&format!("it has {} faces, numbered from 1; flat ones can be picked by where they look, `{name}.facing(+z)`", has.len())));
                    }
                    roles.push(role);
                }
                if roles.is_empty() {
                    return Err(err("E0312", "`face(…)` takes a face's number, like 7", ms));
                }
                Ok(Value::Faces(pr, name, roles))
            }
            // Faces by the way they face in the world, whatever the feature's placement made of
            // its names (`ledge.top` of a block laid along -y faces -y; `ledge.facing(+z)` is
            // its upper face).
            "facing" => {
                let [a] = args else {
                    return Err(err("E0312", "`facing(…)` takes one direction, like +z", ms));
                };
                let Value::Dir(d) = self.eval(&a.value, cur, false)? else {
                    return Err(err("E0312", "`facing(…)` takes a direction like +z or -y", a.value.span));
                };
                let sign = if d.starts_with('-') { -1.0 } else { 1.0 };
                let want = match d.trim_start_matches(['+', '-']) {
                    "x" => ploceus_geom::Vec3::X * sign,
                    "y" => ploceus_geom::Vec3::Y * sign,
                    "z" => ploceus_geom::Vec3::Z * sign,
                    _ => return Err(err("E0312", format!("`facing({d})` takes one axis direction: +x, -x, +y, -y, +z or -z"), a.value.span)),
                };
                let fi = self.feat_info(pr, &name, cur).expect("feature exists");
                let (base, copy) = crate::value::split_copy(&name);
                let inst = fi.first(copy);
                let body = match pr {
                    PartRef::Current => cur.and_then(|c| c.body.as_ref()),
                    PartRef::Other(i) => self.parts.get(i).and_then(|p| p.body.as_ref()),
                };
                // Only faces still in the part: an added block's bottom is buried in what it
                // stands on.
                let alive = |r: &str| body.is_some_and(|b| b.has_tag(&ploceus_kernel::Tag { feature: base.to_string(), role: r.to_string(), instance: inst.number }));
                let faces: Vec<&(String, Option<ploceus_kernel::FacePlace>)> = inst.faces.iter().filter(|(r, _)| alive(r)).collect();
                let roles: Vec<String> = faces.iter().filter(|(_, p)| p.as_ref().is_some_and(|p| p.frame.z.dot(want) > 1.0 - 1e-6)).map(|(r, _)| r.clone()).collect();
                if roles.is_empty() {
                    // The nearest to it first: that is most likely the one meant (a tilted pad).
                    let mut flat: Vec<_> = faces.iter().filter_map(|(r, p)| p.as_ref().map(|p| (r, p.frame.z))).collect();
                    flat.sort_by(|a, b| b.1.dot(want).total_cmp(&a.1.dot(want)));
                    let more = flat.len().saturating_sub(8);
                    let ways: Vec<String> = flat.iter().take(8).map(|(r, z)| format!("{name}.{r} faces {}", crate::part::lean_name(*z))).collect();
                    let more = if more > 0 { format!(", and {more} that face further away") } else { String::new() };
                    return Err(err("E0312", format!("`{name}` has no flat face facing {d}"), ms).with_fix(&format!("its flat faces, the nearest first: {}{more}", ways.join(", "))));
                }
                Ok(Value::Faces(pr, name, roles))
            }
            "corners" => {
                let mut a = self.args("corners", args, ms, cur)?;
                let inset = a.len("inset", None)?.unwrap_or(0.0);
                a.finish(&["inset"])?;
                let fi = self.feat_info(pr, &name, cur).expect("feature exists");
                let mut pts = Vec::new();
                for inst in fi.copies(crate::value::split_copy(&name).1) {
                    // The footprint the feature was built on: its floor or bottom face.
                    let fp = inst.faces.iter().find(|(r, p)| (r == "floor" || r == "bottom") && p.is_some()).and_then(|x| x.1.clone());
                    let Some(fp) = fp else { return Err(err("E0313", format!("`{name}` has no flat floor or bottom to take corners from"), ms)) };
                    let (lo, hi) = (fp.lo, fp.hi);
                    for (x, y) in [(lo.x + inset, lo.y + inset), (hi.x - inset, lo.y + inset), (hi.x - inset, hi.y - inset), (lo.x + inset, hi.y - inset)] {
                        pts.push(fp.frame.to_world(v3(x, y, 0.0)));
                    }
                }
                Ok(Value::Points(pts))
            }
            _ => Err(err("E0311", format!("`{name}` has no `.{m}(…)`"), ms).with_fix("faces are named like body.top, body.side(+x); points like cavity.corners(inset: 2)")),
        }
    }

    /// An outline with a name, given its height where it is used: `let shape = polygon(…)`, then
    /// `body = shape(h: 10)`; `shape(grow: 0.3, h: 4)` is a little larger all round, for the
    /// pocket that `shape` drops into.
    fn named_shape(&self, n: &str, sh: &Shape, args: &[Arg], s: Span, cur: Option<&PartModel>) -> R<Value> {
        let mut a = self.args(n, args, s, cur)?;
        let h = a.len("h", Some(0))?.or(a.len("depth", None)?);
        let grow = a.len("grow", None)?;
        a.finish(&["h", "depth", "grow"])?;
        let mut sh = sh.clone();
        if let Some(d) = grow {
            let ShapeKind::Prism(p) = &sh.kind else {
                return Err(Fail::D(Diag::error("E0321", format!("only a flat outline can `grow:`; `{n}` is {}", sh.desc), s).fix("a pocket for a whole part is `cut fit(part, 0.3)`")));
            };
            let p = p.clone().normalized();
            // The most of `d` every loop of it takes, to a tenth, towards none.
            let most = || {
                let fits = |x: f64| std::iter::once(&p.outer).chain(&p.holes).all(|l| ploceus_kernel::draft::offset_loop(l, -x).is_ok());
                let (mut lo, mut hi) = (0i64, (d.abs() * 10.0).ceil() as i64);
                while hi - lo > 1 {
                    let mid = (lo + hi) / 2;
                    if fits(d.signum() * mid as f64 * 0.1) { lo = mid } else { hi = mid }
                }
                (lo > 0).then(|| d.signum() * (lo as f64 * 0.1))
            };
            let grown = |l: &ploceus_kernel::ProfileLoop| {
                ploceus_kernel::draft::offset_loop(l, -d).map_err(|e| {
                    // (Which of them it is, where the kernel knows.)
                    let why = if e.message.contains("steep") { "a side or a round of it would vanish" } else { &e.message };
                    let r = |x: f64| trim((x * 10.0).round() / 10.0);
                    let at = e.fault.at.map_or(String::new(), |q| format!(", at ({}, {}) in the outline", r(q.x), r(q.y)));
                    let most = most().map_or(String::new(), |m| format!("`grow: {}` is the most it takes as drawn. For more, ease the outline there", r(m)));
                    let more = if most.is_empty() { "ease the outline there" } else { &most };
                    Fail::D(Diag::error("E0321", format!("`{n}` cannot grow by {} mm: {why}{at}", trim(d)), s).fix(format!("{more} (a wider round, a gentler bend, a longer side), or draw a second outline at the size wanted")))
                })
            };
            sh.kind = ShapeKind::Prism(Profile { outer: grown(&p.outer)?, holes: p.holes.iter().map(grown).collect::<R<_>>()? });
            // (How far its rounded corners reach was the outline's as written.)
            let was = sh.desc.split(" (in the outline's own x and y").next().unwrap_or_default().to_string();
            sh.desc = format!("{was} grown {}", trim(d));
            sh.was = Some(crate::value::outline_box(&p));
        }
        if let Some(h) = h {
            if h <= 0.0 {
                return Err(err("E0324", format!("height must be positive (got {} mm)", trim(h)), s));
            }
            sh.h = Some(h);
            sh.desc = format!("{} h{}", sh.desc.split(" h").next().unwrap_or(&sh.desc), trim(h));
        }
        Ok(Value::Shape(Box::new(sh)))
    }

    /// The same for a text that is an argument of a check: what is wrong with it, in words.
    pub(crate) fn words(&self, t: &str, s: Span) -> Result<String, String> {
        self.filled(t, s, None).map_err(|e| match e {
            Fail::D(d) => d.message.clone() + &d.fix.as_ref().map_or(String::new(), |f| format!(": {f}")),
            _ => format!("`{t}` has something in braces that did not build"),
        })
    }

    /// `text("{gap} mm")`: a value, or a sum of them, in braces reads as its number.
    fn filled(&self, t: &str, s: Span, cur: Option<&PartModel>) -> R<String> {
        let mut out = String::new();
        let mut rest = t;
        while let Some(i) = rest.find('{') {
            let Some(k) = rest[i..].find('}') else { break };
            let inside = &rest[i + 1..i + k];
            out += &rest[..i];
            rest = &rest[i + k + 1..];
            let (file, bad) = ploceus_lang::parser::parse(&format!("let v = {inside}\n"));
            let value = match file.items.first() {
                Some(ploceus_lang::ast::Item::Let { value, .. }) if bad.is_empty() => self.eval(&respanned(value, s), cur, false),
                _ => return Err(Fail::D(Diag::error("E0316", format!("`{{{inside}}}` in this text is no value"), s).fix("braces hold a param, a `let` or a sum of them: `text(\"{gap} mm\")`"))),
            };
            // (Said of the words, not of the whole text: its place is the text's.)
            let value = value.map_err(|e| match e {
                Fail::D(d) => {
                    let near = d.fix.as_deref().and_then(|f| f.strip_prefix("did you mean `")).and_then(|f| f.split('`').next()).map(str::to_string);
                    let own = d.fix.clone().filter(|f| near.is_none() && f.starts_with("to the nearest"));
                    let e = Diag::error(d.code, format!("`{{{inside}}}` in this text: {}", d.message), s);
                    Fail::D(e.fix(own.unwrap_or_else(|| near.map_or("braces hold a param, a `let` or a sum of them".into(), |n| format!("write `{{{n}}}` there")))))
                }
                e => e,
            });
            match value? {
                Value::Num(x, Some(d)) if d == Dim::ANGLE => out += &trim((x.to_degrees() * 1e3).round() / 1e3),
                Value::Num(x, _) => out += &trim((x * 1e3).round() / 1e3),
                Value::Str(w) => out += &w,
                Value::Words(w) => out += &w.join(" "),
                v => return Err(Fail::D(Diag::error("E0316", format!("`{{{inside}}}` in this text is {}, not a number or words", v.describe()), s))),
            }
        }
        Ok(out + rest)
    }

    fn call(&self, n: &str, ns: Span, args: &[Arg], s: Span, cur: Option<&PartModel>) -> R<Value> {
        if let Some(Value::Shape(sh)) = self.vars.get(n) {
            return self.named_shape(n, sh, args, s, cur);
        }
        // `if a > b then 4 else 2`: only the one that counts is worked out.
        if let ("if", [when, yes, no]) = (n, args) {
            return match self.eval(&when.value, cur, false)? {
                Value::Bool(b) => self.eval(if b { &yes.value } else { &no.value }, cur, false),
                v => Err(Fail::D(Diag::error("E0314", format!("`if` asks whether something is so, got {}", v.describe()), when.value.span).fix("compare two values: `if width > 40 then 3 else 2`"))),
            };
        }
        // `(h + 4) mm`: a number in that unit; what is of that kind already stays as it is.
        if let (IN_UNIT, [e, Arg { value: Expr { kind: ExprKind::Str(u), .. }, .. }]) = (n, args) {
            let (one, dim) = ploceus_lang::units::quantity(1.0, u).expect("the parser only takes known units");
            return match self.eval(&e.value, cur, false)? {
                Value::Num(v, d) if d.is_none_or(|d| d.is_none()) => {
                    let (v, d) = ploceus_lang::units::quantity(v, u).unwrap_or((v * one, dim));
                    Ok(Value::Num(v, Some(d)))
                }
                Value::Num(v, Some(d)) if d == dim => Ok(Value::Num(v, Some(d))),
                v => Err(Fail::D(Diag::error("E0301", format!("`{u}` cannot go behind `{}`: it is {}", render(&e.value), v.describe()), s).fix(match v {
                    Value::Num(_, Some(d)) if d == Dim::MASS && dim == Dim::FORCE => format!("a load takes a mass as its weight: `load ({}) on …`, without the `* 9.81` and the `{u}`", render(&e.value).replace(" * 9.81", "")),
                    _ => format!("a unit goes behind a plain number: leave `{u}` out, or make what is in the brackets a number"),
                }))),
            };
        }
        // `clearance(slide)`: the gap a side for a fit class with this printer.
        if n == "clearance" && !self.components.contains_key(n) {
            let names: Vec<&str> = crate::printing::fits::CLASSES.iter().map(|c| c.0).collect();
            let fix = format!("`clearance(slide)`: one of {}", names.join(", "));
            let [a] = args else { return Err(Fail::D(Diag::error("E0750", "`clearance(…)` takes one fit class", s).fix(format!("{fix}; the gap between two parts is a check: `check clearance(a, b) >= 0.3`")))) };
            let class = match self.eval(&a.value, cur, true)? {
                Value::Words(w) => w.join(" "),
                v => return Err(Fail::D(Diag::error("E0750", format!("`clearance(…)` takes a fit class, got {}", v.describe()), a.value.span).fix(fix))),
            };
            return match crate::printing::fits::clearance(&class) {
                Some(c) => Ok(Value::Num(c, Some(Dim::LENGTH))),
                None => Err(Fail::D(Diag::error("E0750", format!("`{class}` is not a fit class"), a.value.span).fix(match suggest(&class, names.iter().copied()) {
                    Some(x) => format!("did you mean `{x}`?"),
                    None => fix,
                }))),
            };
        }
        // `material(PETG)`, `material(box)`: a material's properties.
        if n == "material" && !self.components.contains_key(n) {
            let [a] = args else {
                return Err(Fail::D(Diag::error("E0314", "`material(…)` takes one material, like `material(PETG)`", s).fix("e.g. `material(PETG).yield`")));
            };
            return match self.eval(&a.value, cur, true)? {
                Value::Words(w) => crate::matprops::named(&w.join(" "), a.value.span),
                Value::Str(t) => crate::matprops::named(&t, a.value.span),
                Value::Part(i) => crate::matprops::part_material(&self.parts[i], a.value.span),
                v => Err(err("E0314", format!("`material(…)` takes a material name or a part, got {}", v.describe()), a.value.span)),
            };
        }
        if let Some(c) = self.components.get(n) {
            // Arguments by name, or in the order of the component's parameters.
            let names: Vec<&str> = c.params.iter().map(|(p, _)| p.name.as_str()).collect();
            let mut out: Vec<(String, Value)> = Vec::new();
            // A catalogue's entry with sizes: which one comes first, `gearmotor(N20, l: 30)`.
            let mut args = args;
            if let Some(cat) = crate::catalog::sizes_of(c) {
                let sizes = || cat.rows.iter().map(|r| r.size.as_str()).collect::<Vec<_>>().join(", ");
                let size = args.first().filter(|a| a.name.is_none()).and_then(|a| crate::catalog::size_arg(&a.value));
                let Some(size) = size else { return Err(Fail::D(Diag::error("E0560", format!("`{n}` comes in sizes: say which first"), s).fix(format!("its sizes are: {}", sizes())))) };
                if crate::catalog::row_of(cat, &size).is_none() {
                    return Err(Fail::D(Diag::error("E0560", format!("`{n}` has no size `{size}`"), args[0].value.span).fix(format!("its sizes are: {}", sizes()))));
                }
                out.push((crate::catalog::SIZE.to_string(), Value::Str(size)));
                args = &args[1..];
            }
            for (i, x) in args.iter().enumerate() {
                let v = self.eval(&x.value, cur, true)?;
                let key = match &x.name {
                    Some(k) => {
                        if !names.contains(&k.name.as_str()) {
                            let d = Diag::error("E0560", format!("component `{n}` has no parameter `{}`", k.name), k.span);
                            return Err(Fail::D(match suggest(&k.name, names.iter().copied()) {
                                Some(x) => d.fix(format!("did you mean `{x}`?")),
                                None => d.fix(format!("its parameters are: {}", names.join(", "))),
                            }));
                        }
                        k.name.clone()
                    }
                    None => match names.get(i) {
                        Some(k) => k.to_string(),
                        None => return Err(Fail::D(Diag::error("E0560", format!("component `{n}` takes {} values", names.len()), x.value.span))),
                    },
                };
                if out.iter().any(|(k, _)| *k == key) {
                    return Err(Fail::D(Diag::error("E0560", format!("`{key}` is given twice"), x.value.span)));
                }
                out.push((key, v));
            }
            for (p, def) in &c.params {
                if def.is_none() && !out.iter().any(|(k, _)| *k == p.name) {
                    return Err(Fail::D(Diag::error("E0560", format!("component `{n}` needs `{}`", p.name), s).fix(format!("e.g. `{n}({}: …)`", p.name))));
                }
            }
            let shown: Vec<String> = out.iter().map(|(k, v)| format!("{k}: {}", v.show())).collect();
            return Ok(Value::Shape(Box::new(crate::value::Shape { kind: ShapeKind::Component { name: n.to_string(), args: out }, h: None, desc: format!("{n}({})", shown.join(", ")), was: None })));
        }
        let mut a = self.args(n, args, s, cur)?;
        // `circle(6, d: 40, z: 12)`: the pattern lies level at that height, not on a face.
        if matches!(n, "circle" | "corners" | "row" | "grid" | "hexgrid")
            && let Some(z) = a.len("z", None)?
        {
            let args: Vec<Arg> = args.iter().filter(|a| a.name.as_ref().is_none_or(|n| n.name != "z")).cloned().collect();
            return Ok(match self.call(n, ns, &args, s, cur)? {
                Value::LocalPoints(p) => Value::Points(p.iter().map(|q| v3(q.x, q.y, z)).collect()),
                Value::Points(p) => Value::Points(p.iter().map(|q| v3(q.x, q.y, z)).collect()),
                Value::Extra(e) => match *e {
                    crate::everyday::Extra::Moved { points, by, mut centre } => {
                        centre.retain(|c| c.0 != "z");
                        centre.push(("z".into(), z));
                        Value::Extra(Box::new(crate::everyday::Extra::Moved { points, by, centre }))
                    }
                    e => Value::Extra(Box::new(e)),
                },
                v => v,
            });
        }
        let v = match n {
            "size" => {
                let mut v = Vec::new();
                for i in 0..a.pos.len() {
                    v.push(a.len_pos(i)?);
                }
                a.pos.clear();
                Value::Size(v)
            }
            "corners" => {
                let w = a.req_len("w", Some(0))?;
                let d = a.req_len("d", Some(1))?;
                let centre = a.take(Some("center"), None).or_else(|| a.take(Some("centre"), None));
                a.finish(&["w", "d", "center"])?;
                let (x, y) = (w / 2.0, d / 2.0);
                moved_to(n, Value::LocalPoints(vec![v2(-x, -y), v2(x, -y), v2(x, y), v2(-x, y)]), centre)?
            }
            // Rows and grids of points centred on the face, in the face's directions.
            "row" if a.has("from") => {
                let nx = a.count("n", Some(0))?;
                let px = a.req_len("pitch", Some(1))?;
                let (fv, fs) = a.take(Some("from"), None).expect("checked");
                if a.has("center") || a.has("centre") {
                    return Err(Fail::D(Diag::error("E0330", "a row is placed `from:` a face or by its `center:`, not both", s).fix("keep `from:` to measure from a face, or `center:` to put its middle at a point")));
                }
                a.finish(&["n", "pitch", "from"])?;
                let (face, offset) = row_from_face(fv, fs)?;
                Value::Extra(Box::new(crate::everyday::Extra::RowFrom { n: nx, pitch: px, face, offset, across: Vec::new() }))
            }
            // `law(1, 4, along: x)`: a size from 1 to 4 along x, one law for several features.
            "law" => {
                let lo = a.req_len("lo", Some(0))?;
                let hi = a.req_len("hi", Some(1))?;
                let (dv, ds) = a.take(Some("along"), Some(2)).ok_or_else(|| {
                    Fail::D(Diag::error("E0655", "a size law needs a direction to grow along", s).fix("e.g. law(1, 4, along: x): 1 mm at the part's lowest x, 4 at its highest"))
                })?;
                let (dir, name) = crate::everyday::vector(&dv).filter(|(d, _)| d.length() > 1e-9).ok_or_else(|| {
                    Fail::D(Diag::error("E0655", format!("`along:` takes a direction like x, -y or [1, 1, 0], got {}", dv.describe()), ds))
                })?;
                let from = a.len("from", None)?;
                let to = a.len("to", None)?;
                a.finish(&["lo", "hi", "along", "from", "to"])?;
                if lo < 0.0 || hi < 0.0 || lo.max(hi) <= 0.0 {
                    return Err(err("E0655", format!("a size law's sizes must not be negative, and one must be more than 0 (got {} and {})", trim(lo), trim(hi)), s));
                }
                let span = match (from, to) {
                    (None, None) => None,
                    (Some(a), Some(b)) if (b - a).abs() > 1e-6 => Some(if a < b { (a, b) } else { (b, a) }),
                    _ => {
                        return Err(Fail::D(
                            Diag::error("E0655", "a size law takes both `from:` and `to:` (different positions along its direction), or neither (then it runs over the whole part)", s)
                                .fix("e.g. law(1, 4, along: x, from: -40, to: 40)"),
                        ));
                    }
                };
                // `from` larger than `to`: the sizes run the other way.
                let (lo, hi) = match (from, to) {
                    (Some(f), Some(t)) if f > t => (hi, lo),
                    _ => (lo, hi),
                };
                Value::Extra(Box::new(crate::everyday::Extra::Law(crate::everyday::Law { lo, hi, dir: dir.normalized(), dir_name: name.trim_start_matches('+').to_string(), span, resolved: None })))
            }
            // `hexgrid(13, d: 84)`: a honeycomb of points this far apart, those within a circle
            // (or `w:`, `h:`: a rectangle), one in the middle.
            "hexgrid" => {
                let pitch = a.req_len("pitch", Some(0))?;
                let within = match (a.len("d", None)?, a.len("w", None)?, a.len("h", None)?) {
                    (Some(d), None, None) => (d / 2.0, d / 2.0, true),
                    (None, Some(w), Some(h)) => (w / 2.0, h / 2.0, false),
                    _ => return Err(Fail::D(Diag::error("E0320", "`hexgrid` needs what its points lie within: `d:` for a circle, or `w:` and `h:`", s).fix("e.g. hexgrid(13, d: 84 - 12): 12 mm holes 13 mm apart, all inside an 84 mm circle"))),
                };
                let up = match a.take(Some("along"), None) {
                    None => false,
                    Some((v, sp)) => match crate::everyday::vector(&v).map(|v| v.0) {
                        Some(d) if d.x == 0.0 && d.z == 0.0 && d.y != 0.0 => true,
                        Some(d) if d.y == 0.0 && d.z == 0.0 && d.x != 0.0 => false,
                        _ => return Err(err("E0656", format!("`along:` says which way its straight rows run, x or y, got {}", v.describe()), sp)),
                    },
                };
                let centre = a.take(Some("center"), None).or_else(|| a.take(Some("centre"), None));
                a.finish(&["pitch", "d", "w", "h", "along", "center", "centre"])?;
                let (rows, far) = (pitch * 3f64.sqrt() / 2.0, within.0.max(within.1));
                if !(pitch > 0.0) || far / pitch > 200.0 {
                    return Err(err("E0320", format!("`hexgrid` with points {} mm apart is {}", ploceus_lang::units::trim(pitch), if pitch > 0.0 { "too many points" } else { "no grid" }), s));
                }
                let n = (far / rows).ceil() as i64 + 1;
                let m = 2 * n;
                let mut pts = Vec::new();
                for j in -n..=n {
                    for i in -m..=m {
                        let (x, y) = (pitch * (i as f64 + if j % 2 != 0 { 0.5 } else { 0.0 }), rows * j as f64);
                        let (x, y) = if up { (y, x) } else { (x, y) };
                        let inside = if within.2 { x * x + y * y <= (within.0 + 1e-6).powi(2) } else { x.abs() <= within.0 + 1e-6 && y.abs() <= within.1 + 1e-6 };
                        if inside {
                            pts.push(v2(x, y));
                        }
                    }
                }
                return moved_to("hexgrid", Value::LocalPoints(pts), centre);
            }
            "row" | "grid" => {
                let grid = n == "grid";
                let nx = a.count(if grid { "nx" } else { "n" }, Some(0))?;
                let ny = if grid { a.count("ny", Some(1))? } else { 1 };
                // (`grid(4, 3, pitch: 16)`: the same both ways.)
                let px = match if grid { a.len("pitch", None)? } else { None } {
                    Some(p) => p,
                    None => a.req_len(if grid { "px" } else { "pitch" }, Some(if grid { 2 } else { 1 }))?,
                };
                let py = if grid { a.len("py", Some(3))?.unwrap_or(px) } else { 0.0 };
                // `center: {x: 10, y: 5}`: its middle there (part coordinates) instead of the
                // face's middle; `from: body.side(-x) - 5` (a grid): measured from a face.
                let centre = a.take(Some("center"), None).or_else(|| a.take(Some("centre"), None));
                let from = if grid { a.take(Some("from"), None) } else { None };
                // `row(4, 20, along: y)`: which way it runs, on any face.
                let along = if grid { None } else { a.take(Some("along"), None) };
                a.finish(if grid { &["nx", "ny", "px", "py", "pitch", "center", "centre", "from"] } else { &["n", "pitch", "center", "centre", "along", "from"] })?;
                if let Some((dv, ds)) = along {
                    let (dir, _) = crate::everyday::vector(&dv).filter(|(d, _)| d.length() > 1e-9).ok_or_else(|| {
                        Fail::D(Diag::error("E0656", format!("`along:` takes a direction like x, y, z or [1, 1, 0], got {}", dv.describe()), ds))
                    })?;
                    return moved_to(n, Value::Extra(Box::new(crate::everyday::Extra::RowAlong { n: nx, pitch: px, dir: dir.normalized() })), centre);
                }
                if let Some((fv, fs)) = from {
                    if centre.is_some() {
                        return Err(Fail::D(Diag::error("E0330", "a grid is placed `from:` a face or by its `center:`, not both", s).fix("keep `from:` to measure from a face, or `center:` to put its middle at a point")));
                    }
                    let (face, offset) = row_from_face(fv, fs)?;
                    let across = (0..ny).map(|j| (j as f64 - (ny - 1) as f64 / 2.0) * py).collect();
                    Value::Extra(Box::new(crate::everyday::Extra::RowFrom { n: nx, pitch: px, face, offset, across }))
                } else {
                    let mut pts = Vec::new();
                    for j in 0..ny {
                        for i in 0..nx {
                            pts.push(v2((i as f64 - (nx - 1) as f64 / 2.0) * px, (j as f64 - (ny - 1) as f64 / 2.0) * py));
                        }
                    }
                    moved_to(n, Value::LocalPoints(pts), centre)?
                }
            }
            // Edges where faces of two features (or named faces) meet.
            "edges" => {
                let (x, xs) = a.take(Some("of"), Some(0)).ok_or_else(|| {
                    Fail::D(Diag::error("E0320", "`edges` needs two faces or features", s).fix("e.g. edges(plate.top, holes): where the plate's top meets the holes"))
                })?;
                let fa = face_sel(&x, xs)?;
                let mut fb = match a.take(Some("and"), Some(1)) {
                    Some((y, ys)) => Some(face_sel(&y, ys)?),
                    None => None,
                };
                // `edges(plate.top, holes, slot)`: where the first meets any of the others.
                for k in 2..a.pos.len() {
                    if let (Some((y, ys)), Some(fb)) = (a.take(None, Some(k)), &mut fb) {
                        fb.extend(face_sel(&y, ys)?);
                    }
                }
                let along = along(&mut a)?;
                a.finish(&["along"])?;
                Value::Edges(vec![EdgeSel { a: fa, b: fb, along, planes: vec![] }])
            }
            // Points around a circle (a bolt circle), the first on +x, counter-clockwise.
            // `circle(d: 6)`, no count: a round outline (for sweeps and lofts).
            "circle" if !a.has("n") && a.pos.first().is_none_or(|p| p.is_none()) => crate::freeform::circle(&mut a, s)?,
            "circle" => {
                let n = a.count("n", Some(0))?;
                let r = match (a.len("d", Some(1))?, a.len("r", None)?) {
                    (Some(d), None) => d / 2.0,
                    (None, Some(r)) => r,
                    _ => return Err(Fail::D(Diag::error("E0320", "`circle` needs `d` (or `r`), not both", s).fix("e.g. circle(6, d: 40): 6 points on a 40 mm circle"))),
                };
                let start = match a.take(Some("start"), None) {
                    None => 0.0,
                    Some((Value::Num(x, None), _)) => x.to_radians(),
                    Some((Value::Num(x, Some(d)), _)) if d == Dim::ANGLE => x,
                    Some((v, sp)) => return Err(err("E0323", format!("`start` is an angle, got {}", v.describe()), sp)),
                };
                // `centre: {x: 0, y: 0, z: 5}`: a level circle round that point (world
                // coordinates), for copies placed `along outward` off any face.
                let centre = match a.take(Some("centre"), None).or_else(|| a.take(Some("center"), None)) {
                    None => None,
                    Some((v, sp)) => match crate::everyday::vector(&v) {
                        Some((c, _)) => Some(c),
                        None => return Err(Fail::D(Diag::error("E0323", format!("`centre` is a point like {{x: 0, y: 0, z: 5}}, got {}", v.describe()), sp).fix("e.g. circle(8, d: 35, centre: {z: 5}): 8 points on a level 35 mm circle 5 mm up"))),
                    },
                };
                a.finish(&["n", "d", "r", "start", "centre", "center"])?;
                let pts = (0..n).map(|i| {
                    let t = start + std::f64::consts::TAU * i as f64 / n as f64;
                    v2(r * t.dcos(), r * t.dsin())
                });
                match centre {
                    Some(c) => Value::Points(pts.map(|q| v3(c.x + q.x, c.y + q.y, c.z)).collect()),
                    None => Value::LocalPoints(pts.collect()),
                }
            }
            "around" => {
                // Spots around a round face: n angles evenly spaced, plus any coordinates given.
                let n = a.count("n", Some(0))?;
                let start = match a.take(Some("start"), None) {
                    None => 0.0,
                    Some((Value::Num(x, None), _)) => x,
                    Some((Value::Num(x, Some(d)), _)) if d == Dim::ANGLE => x.to_degrees(),
                    Some((v, sp)) => return Err(err("E0323", format!("`start` is an angle, got {}", v.describe()), sp)),
                };
                let mut fixed = Vec::new();
                for k in ["x", "y", "z"] {
                    if let Some(x) = a.len(k, None)? {
                        fixed.push((k.to_string(), Value::Num(x, None)));
                    }
                }
                // On a sphere or torus: the latitude, or the angle round the tube.
                for k in ["lat", "tube"] {
                    match a.take(Some(k), None) {
                        None => {}
                        Some((Value::Num(x, None), _)) => fixed.push((k.to_string(), Value::Num(x, None))),
                        Some((Value::Num(x, Some(d)), _)) if d == Dim::ANGLE => fixed.push((k.to_string(), Value::Num(x.to_degrees(), None))),
                        Some((v, sp)) => return Err(err("E0323", format!("`{k}` is an angle, got {}", v.describe()), sp)),
                    }
                }
                a.finish(&["n", "start", "x", "y", "z", "lat", "tube"])?;
                Value::List((0..n).map(|i| {
                    let mut fs = vec![("angle".to_string(), Value::Num(start + 360.0 * i as f64 / n as f64, None))];
                    fs.extend(fixed.iter().cloned());
                    Value::Record(fs)
                }).collect())
            }
            "min" | "max" => {
                let mut best: Option<(f64, Option<Dim>)> = None;
                for (v, sp) in a.pos.drain(..).flatten() {
                    let Value::Num(x, d) = v else { return Err(err("E0314", format!("`{n}` takes numbers, got {}", v.describe()), sp)) };
                    // Compared as `<` compares them: the same kind, a bare number in its unit.
                    let (x, d) = match best {
                        None => (x, d),
                        Some((b, bd)) => {
                            let (b2, x2, d2) = unify(b, bd, x, d, BinOp::Lt, sp)?;
                            best = Some((b2, d2));
                            (x2, d2)
                        }
                    };
                    if best.is_none_or(|(b, _)| if n == "min" { x < b } else { x > b }) {
                        best = Some((x, d));
                    }
                }
                let (x, d) = best.ok_or_else(|| err("E0314", format!("`{n}` needs at least one value"), s))?;
                Value::Num(x, d)
            }
            // The angle whose sine, cosine or tangent is given; `atan2(y, x)` all the way round.
            "asin" | "acos" | "atan" | "atan2" => {
                let mut number = |i: usize| match a.take(None, Some(i)) {
                    Some((Value::Num(x, d), sp)) => Ok((x, d.filter(|d| !d.is_none()), sp)),
                    Some((v, sp)) => Err(err("E0314", format!("`{n}` takes numbers, got {}", v.describe()), sp)),
                    None => Err(Fail::D(Diag::error("E0314", format!("`{n}` needs {}", if n == "atan2" { "two values" } else { "a value" }), s).fix(if n == "atan2" { "e.g. `atan2(y, x)`: the direction of the point [x, y]" } else { "e.g. `atan(rise / run)`" }))),
                };
                let (x, d, sp) = number(0)?;
                let r = if n == "atan2" {
                    x.datan2(number(1)?.0)
                } else {
                    if let Some(d) = d {
                        return Err(Fail::D(Diag::error("E0314", format!("`{n}` takes a plain number, got {d}"), sp).fix(match args.first().map(|a| &a.value.kind) {
                            // Divided already, by something that has no unit where it is defined.
                            Some(ExprKind::Binary { op: BinOp::Div, lhs, rhs }) => self.plain_side(lhs, rhs, cur).unwrap_or_else(|| format!("divide two lengths: `{n}(a / b)`")),
                            _ => format!("divide two lengths: `{n}(a / b)`"),
                        })));
                    }
                    if n != "atan" && x.abs() > 1.0 + 1e-9 {
                        return Err(Fail::D(Diag::error("E0315", format!("no angle has a {} of {}", if n == "asin" { "sine" } else { "cosine" }, trim(x)), sp).fix("the value must be from -1 to 1")));
                    }
                    match n {
                        "asin" => x.clamp(-1.0, 1.0).dasin(),
                        "acos" => x.clamp(-1.0, 1.0).dacos(),
                        _ => x.datan(),
                    }
                };
                a.finish(&[])?;
                Value::Num(r, Some(Dim::ANGLE))
            }
            "pow" => {
                let (v, sp) = a.take(None, Some(0)).ok_or_else(|| err("E0314", "`pow` needs a value and its power: `pow(x, 3)`", s))?;
                let (by, bs) = a.take(None, Some(1)).ok_or_else(|| err("E0314", "`pow` needs a power: `pow(x, 3)`", s))?;
                a.finish(&[])?;
                let Value::Num(x, d) = v else { return Err(err("E0314", format!("`pow` takes a number, got {}", v.describe()), sp)) };
                let Value::Num(p, _) = by.clone() else { return Err(err("E0314", format!("a power is a number, got {}", by.describe()), bs)) };
                if !matches!(by, Value::Num(_, None | Some(Dim::NONE))) {
                    return Err(err("E0314", format!("a power is a plain number, got {}", by.describe()), bs));
                }
                let whole = p.fract() == 0.0 && p.abs() <= 12.0;
                if (x < 0.0 && !whole) || (x == 0.0 && p < 0.0) {
                    return Err(err("E0315", format!("{} to the power {} is not a number", trim(x), trim(p)), s));
                }
                let r = if whole {
                    let r = (0..p.abs() as u32).fold(1.0, |r, _| r * x);
                    if p < 0.0 { 1.0 / r } else { r }
                } else if x == 0.0 { 0.0 } else { x.dpowf(p) };
                // (An area is a length squared; what is raised by halves has no such name.)
                let d = match d.filter(|d| !d.is_none()) {
                    None => d,
                    Some(k) if whole && (1.0..=4.0).contains(&p) && k != Dim::TEMPERATURE => Some((1..p as u32).fold(k, |r, _| r.times(k))),
                    Some(k) => return Err(Fail::D(Diag::error("E0315", format!("{k} to the power {} is not a quantity", trim(p)), sp).fix("divide it by one of its kind first: `pow(width / 10 mm, 0.5)`"))),
                };
                Value::Num(r, d)
            }
            "abs" | "round" | "round_down" | "round_up" | "sqrt" | "sin" | "cos" | "tan" => {
                let (v, sp) = a.take(None, Some(0)).ok_or_else(|| err("E0314", format!("`{n}` needs a value"), s))?;
                a.finish(&[])?;
                let Value::Num(x, d) = v else {
                    let d = Diag::error("E0314", format!("`{n}` takes a number, got {}", v.describe()), sp);
                    // `sin(turn deg)`: a unit goes after a number, not a name.
                    return Err(Fail::D(if matches!(n, "sin" | "cos" | "tan") { d.fix(format!("a plain number is read in degrees: `{n}(turn)`, `{n}(turn/2)`; a unit goes only after a number, `{n}(30 deg)`")) } else { d }));
                };
                match n {
                    "abs" if d == Some(Dim::TEMPERATURE) => Value::Num(ploceus_lang::units::ZERO_C + (x - ploceus_lang::units::ZERO_C).abs(), d),
                    "abs" => Value::Num(x.abs(), d),
                    // How many fit: a length over a length may fall a hair short of the whole
                    // number it is (0.3 / 0.1).
                    "round_down" => Value::Num((x + 1e-9).floor(), d),
                    "round" => Value::Num((x + 0.5 + 1e-9).floor(), d),
                    "round_up" => Value::Num((x - 1e-9).ceil(), d),
                    "sqrt" => {
                        if x < 0.0 {
                            return Err(err("E0315", "square root of a negative number", sp));
                        }
                        if let Some(d) = d.filter(|d| !d.has_sqrt()) {
                            return Err(Fail::D(Diag::error("E0315", format!("the square root of {d} is not a quantity"), sp).fix("take the root of a squared quantity (an area gives a length), or of a plain number")));
                        }
                        Value::Num(x.sqrt(), d.map(|d| d.sqrt()))
                    }
                    _ => {
                        if let Some(d) = d.filter(|d| *d != Dim::ANGLE && !d.is_none()) {
                            return Err(Fail::D(Diag::error("E0314", format!("`{n}` takes an angle, got {d}"), sp).fix(format!("e.g. `{n}(30 deg)`"))));
                        }
                        let rad = if Option::is_none(&d) { x.to_radians() } else { x };
                        let r = match n {
                            "sin" => rad.dsin(),
                            "cos" => rad.dcos(),
                            _ => rad.dtan(),
                        };
                        Value::Num(r, Some(Dim::NONE))
                    }
                }
            }
            "gear" if a.has("helix") || a.has("chamfer") || a.has("backlash") => crate::mech::call("helical_gear", &mut a, s)?,
            _ if crate::mech::NAMES.contains(&n) => crate::mech::call(n, &mut a, s)?,
            _ if SHAPES.contains(&n) => {
                if n == "polygon" {
                    a.named_points(&["h", "depth", "r"]);
                }
                if n == "stroke" {
                    a.named_points(&["w", "h", "depth", "r", "round"]);
                }
                let mut sh = shape(n, &mut a, s, self.components.own())?;
                if let crate::value::ShapeKind::Fit { part, clearance, port } = &sh.kind
                    && let Some(p) = self.parts.get(*part)
                {
                    let port = port.as_ref().map_or(String::new(), |f| format!(".{f}"));
                    sh.desc = format!("fit({}{port}, {})", p.name, trim(*clearance));
                }
                Value::Shape(Box::new(sh))
            }
            _ if crate::freeform::NAMES.contains(&n) => crate::freeform::call(n, &mut a, s)?,
            _ if crate::text::NAMES.contains(&n) || crate::import::NAMES.contains(&n) => {
                // What the file it reads (a font, a STEP file) says is part of the answer.
                let dir = self.base_dir.as_deref();
                for f in a.strings() {
                    self.reads.note(|| crate::reads::Dep::File(dir.map_or_else(|| f.into(), |d| d.join(f))));
                }
                if crate::text::NAMES.contains(&n) {
                    for (v, s) in a.values() {
                        if let Value::Str(t) = v
                            && t.contains('{')
                        {
                            *t = self.filled(t, s, cur)?;
                        }
                    }
                }
                if crate::text::NAMES.contains(&n) { crate::text::call(dir, &mut a, s)? } else { crate::import::call(dir, &mut a, s)? }
            }
            _ if crate::sculpt::NAMES.contains(&n) => crate::sculpt::call(n, &mut a, s)?,
            _ if crate::texture::NAMES.contains(&n) => crate::texture::call(n, &mut a, s)?,
            _ => {
                return Err(Fail::D(unknown_call(n, ns)));
            }
        };
        Ok(v)
    }

    fn args(&self, f: &str, args: &[Arg], s: Span, cur: Option<&PartModel>) -> R<Args> {
        let mut a = Args { f: f.to_string(), span: s, pos: Vec::new(), named: Vec::new() };
        for x in args {
            let v = self.eval(&x.value, cur, true)?;
            match &x.name {
                Some(n) => a.named.push(Some((n.name.clone(), v, x.value.span, n.span))),
                None => a.pos.push(Some((v, x.value.span))),
            }
        }
        Ok(a)
    }
}

/// A shape or function nothing has the name of.
/// The points of an outline one by one, also where some come in lists: `polygon([a, b, c])`,
/// `polygon(for k in 0..4: [tip, dip])`.
pub(crate) fn one_by_one(items: Vec<(Value, Span)>) -> Vec<(Value, Span)> {
    let point = |x: &Value| matches!(x, Value::List(_) | Value::Record(_)) || crate::freeform::run_points(x).is_some() || crate::freeform::bow_points(x).is_some();
    items
        .into_iter()
        .flat_map(|(v, sp)| match v {
            Value::List(xs) if !xs.is_empty() && xs.iter().all(point) => one_by_one(xs.into_iter().map(|x| (x, sp)).collect()),
            v => vec![(v, sp)],
        })
        .collect()
}

pub(crate) fn unknown_call(n: &str, ns: Span) -> Diag {
    let mut cands: Vec<&str> = SHAPES.to_vec();
    cands.extend(FUNCS);
    cands.extend(crate::freeform::NAMES);
    cands.extend(crate::text::NAMES);
    cands.extend(crate::import::NAMES);
    cands.extend(crate::sculpt::NAMES);
    cands.extend(crate::texture::NAMES);
    cands.extend(crate::mech::NAMES);
    if crate::checks::MEASURES.contains(&n) {
        return Diag::error("E0316", format!("`{n}(…)` is a measure: it is for a `check`, not for a size or a `let`"), ns)
            .fix(format!("one `check` line for each, against a number worked out from the params: `check {n}(…) >= …`"));
    }
    let d = Diag::error("E0316", format!("unknown shape or function `{n}`"), ns);
    // Words from other CAD tools, said the way this language says them.
    let other = match n {
        "torus" | "ring" | "donut" => Some("a ring is a round outline turned round an axis away from it: `revolve(polygon([13, -6, 6], [25, -6, 6], [25, 6, 6], [13, 6, 6]))` is a 12 mm bar bent into a ring (each corner rounded by 6); a flat ring is a `tube(od:, id:, h:)`"),
        "rotate" | "rotation" | "turn" => Some("turn a feature with the `spin: 30 deg` clause (about its face's normal) or `tilt:`"),
        "translate" | "move" | "offset_by" => Some("place a feature with `on <part>.<face>` and `at {x:, y:}`, or `at {x:, y:, z:}` in the world"),
        "extrude" | "linear_extrude" => Some("an outline gets its height directly: `polygon([x, y], …, h: 10)`, `spline(…, h: 10)`"),
        "rotate_extrude" => Some("`revolve(polygon(…))`"),
        "union" => Some("join with `add`: `x = add box(…) on body.top`"),
        "difference" | "subtract" => Some("remove with `cut`: `x = cut box(…) on body.top`"),
        "intersection" | "intersect" => Some("there is no intersection yet: cut away what is outside instead"),
        "cube" | "cuboid" => Some("`box(w, d, h: )`"),
        "sign" | "sgn" => Some("`if x < 0 then -1 else 1`"),
        "hypot" => Some("`sqrt(x*x + y*y)`"),
        "lerp" | "mix" => Some("`a + (b - a)*t`"),
        "clamp" => Some("`min(max(x, low), high)`"),
        "hexagon" => Some("`hex(af: 20, h: 8)` is 20 mm across the flats"),
        "octagon" | "pentagon" | "triangle" | "ngon" | "regular_polygon" | "prism" => Some("points on a circle: `polygon(for k in 0..7: [20*cos(45*k), 20*sin(45*k)], h: 8)` has 8 sides (each point may take `r:` to round its corner)"),
        "star" => Some("points at two radii in turn: `polygon(for k in 0..4: [[30*cos(72*k), 30*sin(72*k)], [14*cos(72*k + 36), 14*sin(72*k + 36)]], h: 8)` has 5 tips (each point may take `r:` to round its corner)"),
        "wedge" | "pyramid" => Some("a wedge is its side view pushed out along an axis: `polygon([0, 0], [60, 0], [0, 20], h: 30) along +y`; a pyramid with its top cut off is `loft(rect(40, 40), rect(10, 10), at: [0, 30])`"),
        "pipe" => Some("straight, `tube(od: 20, id: 16, h: 50)`; along a path, `sweep(circle(d: 12), along: path([0, 0, 0], [0, 0, 40], [40, 0, 40], r: 15))`"),
        "cylinder_hole" | "drill" | "bore" => Some("`cut hole(d: 3, depth: 6)` or `hole(M3 clearance)`"),
        "rounded_rect" | "round_rect" | "rounded_rectangle" | "roundrect" | "rectangle" => Some("an outline (in `loft`, `sweep`) is `rect(60, 40, r: 8)`; a solid is `box(60, 40, h: 10)`, with its corners rounded `rounded_box(60, 40, h: 10, r: 8)`"),
        "circle" => Some("as a shape: `cylinder(d:, h:)`; `circle(n, d:)` is a pattern of points for `at`"),
        _ => None,
    };
    let all: Vec<&str> = SHAPES.iter().chain(crate::freeform::NAMES).chain(crate::text::NAMES).chain(crate::import::NAMES).chain(crate::sculpt::NAMES).chain(crate::texture::NAMES).chain(crate::mech::NAMES).copied().chain(crate::stdparts::shape_names()).collect();
    match (other, suggest(n, cands)) {
        (Some(t), _) => d.fix(t.to_string()),
        (None, Some(x)) => d.fix(format!("did you mean `{x}`?")),
        (None, None) => d.fix(format!("shapes: {}", all.join(", "))),
    }
}

/// A number as it was written: a limit of 0.0075 is not 0.007.
fn exact(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.len() > trim(v).len() { s.to_string() } else { trim(v) }
}

/// An expression all of whose words are at `s`.
fn respanned(e: &Expr, s: Span) -> Expr {
    let own = |x: &Expr| Box::new(respanned(x, s));
    let kind = match &e.kind {
        ExprKind::Binary { op, lhs, rhs } => ExprKind::Binary { op: *op, lhs: own(lhs), rhs: own(rhs) },
        ExprKind::Neg(x) => ExprKind::Neg(own(x)),
        ExprKind::Index { base, index } => ExprKind::Index { base: own(base), index: own(index) },
        ExprKind::Call { callee, args } => ExprKind::Call { callee: own(callee), args: args.iter().map(|a| Arg { name: a.name.clone(), value: respanned(&a.value, s) }).collect() },
        k => k.clone(),
    };
    Expr { kind, span: s }
}

/// The faces an edge selector starts from: features (all their faces) or named faces of this part.
fn face_sel(v: &Value, s: Span) -> R<Vec<FaceSel>> {
    match v {
        Value::Feature(PartRef::Current, n) => Ok(vec![FaceSel::of(n, None)]),
        Value::Faces(PartRef::Current, n, r) if r.iter().any(|x| crate::refs::split_role(x).1.is_some()) => Err(Fail::D(
            Diag::error("E0545", format!("`{n}.{}.piece(…)` picks where a feature stands; edges are picked from the whole face", crate::refs::split_role(&r[0]).0), s).fix(format!("write `{n}.{}.edges`", crate::refs::split_role(&r[0]).0)),
        )),
        Value::Faces(PartRef::Current, n, r) => Ok(vec![FaceSel::of(n, Some(r.clone()))]),
        Value::List(xs) => {
            let mut out = Vec::new();
            for x in xs {
                out.extend(face_sel(x, s)?);
            }
            Ok(out)
        }
        Value::Feature(..) | Value::Faces(..) => Err(Fail::D(
            Diag::error("E0513", "these faces belong to another part", s).fix("select edges of the part being built"),
        )),
        Value::Words(w) => Err(Fail::D(
            Diag::error("E0206", format!("unknown feature `{}`", w.join(" ")), s).fix("name a feature defined above this line, or one of its faces like `body.top`"),
        )),
        Value::Edges(_) => Err(Fail::D(
            Diag::error("E0329", "expected a feature or face like `body.top`, got edges", s).fix("`edges(face, feature)` takes faces and features: `edges(body.top, body)` is the outline of that face alone, without the holes in it; `body.top.edges` is all its edges, and stands by itself, not inside `edges(…)`"),
        )),
        other => Err(err("E0329", format!("expected a feature or face like `body.top`, got {}", other.describe()), s)),
    }
}

/// The optional `along: z` filter of an edge selector.
fn along(a: &mut Args) -> R<Option<String>> {
    match a.take(Some("along"), Some(0)) {
        None => Ok(None),
        Some((Value::Dir(d), _)) => Ok(Some(d.trim_start_matches(['+', '-']).to_string())),
        Some((v, s)) => Err(Fail::D(Diag::error("E0329", format!("`along` takes an axis x, y or z, got {}", v.describe()), s).fix("edges that run at a slant go by the two faces they lie between: `edges(front.side(2), front.round(3))`"))),
    }
}

trait WithFix {
    fn with_fix(self, f: &str) -> Fail;
}
impl WithFix for Fail {
    fn with_fix(self, f: &str) -> Fail {
        match self {
            Fail::D(d) => Fail::D(d.fix(f)),
            c => c,
        }
    }
}

fn axis(f: &str) -> usize {
    match f {
        "x" => 0,
        "y" => 1,
        _ => 2,
    }
}

fn flip(d: &str) -> String {
    if let Some(r) = d.strip_prefix('-') { format!("+{r}") } else { format!("-{}", d.trim_start_matches('+')) }
}

pub(crate) fn check_text(e: &Expr) -> String {
    // (The steps of a `sequence` are what it is told from another by.)
    if let ExprKind::Call { callee, args } = &e.kind
        && matches!(&callee.kind, ExprKind::Name(n) if n == "sequence")
    {
        let step = |a: &Arg| match &a.value.kind {
            ExprKind::Record(f) => format!("{{{}}}", f.iter().map(|(k, v)| format!("{}: {}", k.name, render(v))).collect::<Vec<_>>().join(", ")),
            _ => render(&a.value),
        };
        return format!("sequence({})", args.iter().map(step).collect::<Vec<_>>().join(", "));
    }
    render(e)
}

/// `e` with the name `var` standing for `v` (a `for`'s own name).
pub(crate) fn with_value(e: &Expr, var: &str, v: &ExprKind) -> Expr {
    let go = |x: &Expr| with_value(x, var, v);
    let bx = |x: &Expr| Box::new(go(x));
    let kind = match &e.kind {
        ExprKind::Name(w) if w == var => v.clone(),
        ExprKind::Field { base, field } => ExprKind::Field { base: bx(base), field: field.clone() },
        // (The callee is a function's or a feature's name, never the number.)
        ExprKind::Call { callee, args } => ExprKind::Call { callee: callee.clone(), args: args.iter().map(|a| Arg { name: a.name.clone(), value: go(&a.value) }).collect() },
        ExprKind::Index { base, index } => ExprKind::Index { base: bx(base), index: bx(index) },
        ExprKind::Binary { op, lhs, rhs } => ExprKind::Binary { op: *op, lhs: bx(lhs), rhs: bx(rhs) },
        ExprKind::Neg(x) => ExprKind::Neg(bx(x)),
        ExprKind::Range { lo, hi } => ExprKind::Range { lo: bx(lo), hi: bx(hi) },
        ExprKind::Record(fs) => ExprKind::Record(fs.iter().map(|(k, x)| (k.clone(), go(x))).collect()),
        ExprKind::List(xs) => ExprKind::List(xs.iter().map(go).collect()),
        // An inner `for` of the same name counts its own.
        ExprKind::For { var: v, lo, hi, body } => ExprKind::For { var: v.clone(), lo: bx(lo), hi: hi.as_ref().map(|h| bx(h)), body: if v.name == var { body.clone() } else { bx(body) } },
        ExprKind::Name(_) | ExprKind::Num { .. } | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Words(_) => e.kind.clone(),
    };
    Expr { kind, span: e.span }
}

pub(crate) fn render(e: &Expr) -> String {
    match &e.kind {
        ExprKind::For { var, lo, hi, body } => {
            let range = format!("for {} in {}{}", var.name, render(lo), hi.as_ref().map_or(String::new(), |h| format!("..{}", render(h))));
            match &body.kind {
                ExprKind::Call { callee, args } if args.len() == 2 && matches!(&callee.kind, ExprKind::Name(n) if n == "if") => format!("{range} if {}: {}", render(&args[0].value), render(&args[1].value)),
                _ => format!("{range}: {}", render(body)),
            }
        }
        ExprKind::Num { value, unit } => format!("{}{}", exact(*value), unit.as_ref().map(|u| format!(" {u}")).unwrap_or_default()),
        // Bare x, y, z are directions; `+x` parses to `x`, so put the sign back.
        ExprKind::Name(n) if matches!(n.as_str(), "x" | "y" | "z") => format!("+{n}"),
        ExprKind::Name(n) => n.clone(),
        ExprKind::Str(s) => format!("\"{s}\""),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Field { base, field } => format!("{}.{}", render(base), field.name),
        // `(h + 4) mm`
        ExprKind::Call { callee, args } if matches!(&callee.kind, ExprKind::Name(n) if n == IN_UNIT) => match args.as_slice() {
            [e, Arg { value: Expr { kind: ExprKind::Str(u), .. }, .. }] => {
                let e = render(&e.value);
                if e.starts_with('(') && e.ends_with(')') { format!("{e} {u}") } else { format!("({e}) {u}") }
            }
            _ => String::new(),
        },
        ExprKind::Call { callee, args } if matches!(&callee.kind, ExprKind::Name(n) if n == "if") && args.len() == 3 => {
            format!("(if {} then {} else {})", render(&args[0].value), render(&args[1].value), render(&args[2].value))
        }
        ExprKind::Call { callee, args } => format!(
            "{}({})",
            render(callee),
            args.iter()
                .map(|a| match &a.name {
                    Some(n) => format!("{}: {}", n.name, render(&a.value)),
                    None => render(&a.value),
                })
                .collect::<Vec<_>>()
                .join(", ")
        ),
        ExprKind::Binary { op, lhs, rhs } => {
            // Directions written together (`+x+y`) read as one corner direction.
            let axis = |e: &Expr| match &e.kind {
                ExprKind::Name(n) if matches!(n.trim_start_matches(['+', '-']), "x" | "y" | "z") => Some(if n.starts_with(['+', '-']) { n.clone() } else { format!("+{n}") }),
                ExprKind::Neg(x) => match &x.kind { ExprKind::Name(n) if matches!(n.as_str(), "x" | "y" | "z") => Some(format!("-{n}")), _ => None },
                _ => None,
            };
            if matches!(op.symbol(), "+" | "-") && let (Some(_), Some(b)) = (axis(lhs), axis(rhs)) {
                let b = if op.symbol() == "-" { if let Some(r) = b.strip_prefix('-') { format!("+{r}") } else { format!("-{}", &b[1..]) } } else { b };
                format!("{}{b}", render(lhs))
            } else {
                // Brackets where the text would otherwise read another way: `(t - a) * 2`,
                // `a - (b + c)`.
                let prec = |o: BinOp| match o {
                    BinOp::Mul | BinOp::Div | BinOp::Rem => 3,
                    BinOp::Add | BinOp::Sub => 2,
                    _ => 1,
                };
                let side = |e: &Expr, right: bool| match &e.kind {
                    ExprKind::Binary { op: o, .. } if prec(*o) < prec(*op) || (right && prec(*o) == prec(*op) && axis(e).is_none()) => format!("({})", render(e)),
                    _ => render(e),
                };
                format!("{} {} {}", side(lhs, false), op.symbol(), side(rhs, true))
            }
        }
        ExprKind::Neg(x) => match &x.kind {
            ExprKind::Name(n) if matches!(n.as_str(), "x" | "y" | "z") => format!("-{n}"),
            ExprKind::Binary { .. } => format!("-({})", render(x)),
            _ => format!("-{}", render(x)),
        },
        ExprKind::Words(w) => w.join(" "),
        ExprKind::Index { base, index } => format!("{}[{}]", render(base), render(index)),
        ExprKind::Range { lo, hi } => format!("{}..{}", render(lo), render(hi)),
        _ => "…".into(),
    }
}

/// Why a limit does not go with what is measured.
/// The measures a check can add, subtract and compare with each other.
const IN_SUMS: &[&str] = &["top", "bottom", "width", "depth", "height", "gap", "clearance", "min_wall", "volume", "mass"];

/// (`clearance(slide)`, one fit class, is the printing value; `clearance(a, b)` measures.)
fn is_measure(n: &str, args: &[Arg]) -> bool {
    crate::checks::MEASURES.contains(&n) && !(n == "clearance" && args.len() == 1)
}

/// Whether there is a measure in `e`.
fn measured(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Binary { lhs, rhs, .. } => measured(lhs) || measured(rhs),
        ExprKind::Neg(x) => measured(x),
        ExprKind::Call { callee, args } => matches!(&callee.kind, ExprKind::Name(n) if is_measure(n, args)) || args.iter().any(|a| measured(&a.value)),
        _ => false,
    }
}

/// Whether `e` works with a measure, not only is one.
fn sums(e: &Expr) -> bool {
    measured(e) && !matches!(&e.kind, ExprKind::Call { callee, args } if matches!(&callee.kind, ExprKind::Name(n) if is_measure(n, args)))
}

pub(crate) fn unread_limit(ev: &crate::Ev, limit: &Expr, dim: Dim) -> String {
    match ev.eval(limit, None, false) {
        Ok(v) => other_limit(dim, &v),
        Err(Fail::D(d)) => {
            let how = if dim == Dim::TEMPERATURE { "a temperature less a number of degrees is `80 degC - 3 K`, with a param `80 degC - drop * 1 K`".to_string() } else { d.fix.clone().unwrap_or_default() };
            format!("its limit `{}`: {}{}{how}", check_text(limit), d.message, if how.is_empty() { "" } else { "; " })
        }
        Err(Fail::Cascade(f)) => format!("its limit depends on `{f}`, which failed"),
    }
}

/// The same for a limit that is worked out, but is another kind of thing.
pub(crate) fn other_limit(dim: Dim, limit: &Value) -> String {
    format!("compare it with {dim}, not {}", limit.describe())
}

pub(crate) fn binary(op: BinOp, a: Value, b: Value, s: Span) -> R<Value> {
    use BinOp::*;
    match (a, b) {
        // A temperature on a scale is not an amount: twice 20 °C is not 40 °C (nor 586 K).
        (Value::Num(_, dx), Value::Num(_, dy)) if matches!(op, Mul | Div | Rem) && (dx == Some(Dim::TEMPERATURE) || dy == Some(Dim::TEMPERATURE)) => Err(Fail::D(
            Diag::error("E0319", format!("cannot use `{}` on a temperature (degC): a temperature is a point on a scale, not an amount", op.symbol()), s)
                .fix("scale a difference instead: `(t - 20 degC) * 2` is in K, and `20 degC + (t - 20 degC) * 2` a temperature again"),
        )),
        (Value::Num(x, dx), Value::Num(y, dy)) => match op {
            Rem if y == 0.0 => Err(err("E0317", "division by zero", s)),
            Add | Sub | Rem | Lt | Le | Gt | Ge | Eq | Ne => {
                let (x, y, d) = unify(x, dx, y, dy, op, s)?;
                Ok(match op {
                    Add => Value::Num(x + y, d),
                    Sub => Value::Num(x - y, d),
                    Rem => Value::Num(x.rem_euclid(y), d),
                    Lt => Value::Bool(x < y),
                    Le => Value::Bool(x <= y + 1e-12),
                    Gt => Value::Bool(x > y),
                    Ge => Value::Bool(x >= y - 1e-12),
                    Eq => Value::Bool((x - y).abs() <= 1e-9),
                    _ => Value::Bool((x - y).abs() > 1e-9),
                })
            }
            Mul => Ok(Value::Num(
                x * y,
                match (dx, dy) {
                    (None, None) => None,
                    // A pure number (pi, tan(a)) times a bare one stays bare: `depth * tan(a)`
                    // is still a length when depth is.
                    (Some(d), None) | (None, Some(d)) if d == Dim::NONE => None,
                    (Some(d), None) | (None, Some(d)) => Some(d),
                    (Some(a), Some(b)) => Some(a.times(b)),
                },
            )),
            Div => {
                if y == 0.0 {
                    return Err(err("E0317", "division by zero", s));
                }
                Ok(Value::Num(
                    x / y,
                    match (dx, dy) {
                        (None, None) => None,
                        (Some(d), None) | (None, Some(d)) if d == Dim::NONE => None,
                        (Some(d), None) => Some(d),
                        (None, Some(d)) => Some(Dim::NONE.per(d)),
                        (Some(a), Some(b)) => Some(a.per(b)),
                    },
                ))
            }
        },
        (Value::Size(v), Value::Num(y, d)) if matches!(op, Add | Sub | Mul | Div) && d.is_none_or(|d| d == Dim::LENGTH || d == Dim::NONE) => {
            Ok(Value::Size(
                v.iter()
                    .map(|x| match op {
                        Add => x + y,
                        Sub => x - y,
                        Mul => x * y,
                        _ => x / y,
                    })
                    .collect(),
            ))
        }
        (Value::Num(y, _), Value::Size(v)) if op == Mul => Ok(Value::Size(v.iter().map(|x| x * y).collect())),
        (Value::Size(a), Value::Size(b)) if matches!(op, Add | Sub) && a.len() == b.len() => {
            Ok(Value::Size(a.iter().zip(&b).map(|(x, y)| if op == Add { x + y } else { x - y }).collect()))
        }
        // `+x+y` is the corner direction between +x and +y (as in `corner(+x+y)`).
        (Value::Dir(a), Value::Dir(b)) if matches!(op, Add | Sub) => {
            let b = if op == Sub { if let Some(r) = b.strip_prefix('-') { format!("+{r}") } else { format!("-{}", b.trim_start_matches('+')) } } else { b };
            Ok(Value::Dir(format!("{a}{b}")))
        }
        // `posts.top + 3.5`: that face's plane moved 3.5 out of it (`- 2`: 2 into it).
        (f @ Value::Faces(..), Value::Num(d, dim)) if matches!(op, Add | Sub) && dim.is_none_or(|d| d == Dim::LENGTH) => {
            Ok(Value::Extra(Box::new(crate::everyday::Extra::FaceOffset { face: f, offset: if op == Sub { -d } else { d } })))
        }
        (Value::Extra(x), Value::Num(d, dim)) if matches!(op, Add | Sub) && dim.is_none_or(|d| d == Dim::LENGTH) && matches!(*x, crate::everyday::Extra::FaceOffset { .. }) => {
            let crate::everyday::Extra::FaceOffset { face, offset } = *x else { unreachable!() };
            Ok(Value::Extra(Box::new(crate::everyday::Extra::FaceOffset { face, offset: offset + if op == Sub { -d } else { d } })))
        }
        (Value::Faces(_, n, r), Value::Num(..)) | (Value::Num(..), Value::Faces(_, n, r)) => Err(Fail::D(
            Diag::error("E0318", format!("offsets from a face are written face + length (`{n}.{} + 3`, a length in mm)", r.join(",")), s)
                .fix("write the face first and add or take away a length: `posts.top + 3.5`; it is used by `row(…, from: …)` and `up_to`"),
        )),
        // `grid(3, 2, 10, 10) + {x: 10}`: the points moved (part coordinates).
        (p, v) if matches!(op, Add | Sub) && points_like(&p) && let Some(by) = shift_of(&v) => Ok(moved(p, if op == Sub { by * -1.0 } else { by })),
        (v, p) if op == Add && points_like(&p) && let Some(by) = shift_of(&v) => Ok(moved(p, by)),
        (a, b) if points_like(&a) || points_like(&b) => Err(Fail::D(
            Diag::error("E0318", format!("cannot use `{}` on {} and {}", op.symbol(), a.describe(), b.describe()), s)
                .fix("move points by adding a coordinate in mm, `grid(…) + {x: 10, y: -5}`; or place a row or grid with `center: {x: 10}` (its middle there) or `from: <face> - 5` (measured from a face)"),
        )),
        (a, b) => Err(err("E0318", format!("cannot use `{}` on {} and {}", op.symbol(), a.describe(), b.describe()), s)),
    }
}

/// Points moved by `by` (part coordinates).
fn moved(p: Value, by: ploceus_geom::Vec3) -> Value {
    match p {
        Value::Points(ps) => Value::Points(ps.into_iter().map(|q| q + by).collect()),
        Value::Extra(mut x) if matches!(*x, crate::everyday::Extra::Moved { .. }) => {
            if let crate::everyday::Extra::Moved { by: b0, .. } = x.as_mut() {
                *b0 = *b0 + by;
            }
            Value::Extra(x)
        }
        p => Value::Extra(Box::new(crate::everyday::Extra::Moved { points: p, by, centre: Vec::new() })),
    }
}

/// Points placed as a set: a row, a grid, corners, a circle, or those moved.
fn points_like(v: &Value) -> bool {
    match v {
        Value::Points(_) | Value::LocalPoints(_) => true,
        Value::Extra(x) => matches!(**x, crate::everyday::Extra::RowFrom { .. } | crate::everyday::Extra::RowAlong { .. } | crate::everyday::Extra::Moved { .. }),
        _ => false,
    }
}

/// How far a coordinate moves points: `{x: 10, z: -1}` or [10, 0, -1], in mm.
fn shift_of(v: &Value) -> Option<ploceus_geom::Vec3> {
    let len = |x: &Value| matches!(x, Value::Num(_, d) if d.is_none_or(|d| d == Dim::LENGTH));
    match v {
        Value::Record(fs) if fs.iter().all(|(k, x)| matches!(k.as_str(), "x" | "y" | "z") && len(x)) => crate::everyday::vector(v).map(|x| x.0),
        Value::List(xs) if xs.len() == 3 && xs.iter().all(len) => crate::everyday::vector(v).map(|x| x.0),
        Value::Point(p) => Some(*p),
        _ => None,
    }
}

/// `from: body.side(-x) - 10`: the face a row or grid is measured from, and how far out of it
/// (into it, when negative) the first point is.
fn row_from_face(fv: Value, fs: Span) -> R<(Value, f64)> {
    match fv {
        f @ Value::Faces(..) => Ok((f, 0.0)),
        Value::Extra(x) if matches!(*x, crate::everyday::Extra::FaceOffset { .. }) => {
            let crate::everyday::Extra::FaceOffset { face, offset } = *x else { unreachable!() };
            Ok((face, offset))
        }
        other => Err(Fail::D(
            Diag::error("E0656", format!("`from:` takes a face, or a face and a distance from it (`posts.top + 3.5`); got {}", other.describe()), fs)
                .fix("e.g. `at row(4, 20, from: body.side(-x) - 10)`: the first point 10 mm in from that side, the rest 20 mm apart going in"),
        )),
    }
}

/// Bring two numbers to a common dimension for + - and comparisons. A bare number takes the
/// other side's unit, the one the digest prints for it (degrees for angles, °C for
/// temperatures, g for masses: see `units::bare`).
fn unify(x: f64, dx: Option<Dim>, y: f64, dy: Option<Dim>, op: BinOp, s: Span) -> R<(f64, f64, Option<Dim>)> {
    let bare = ploceus_lang::units::bare;
    // `force / volume <= 20`: 20 of what? A unit was left out, or is one too many. (0 is 0 of anything.)
    if let ((Some(d), None) | (None, Some(d)), false) = ((dx, dy), matches!(op, BinOp::Add | BinOp::Sub))
        && !d.named()
        && (if dx.is_none() { x } else { y }) != 0.0
    {
        return Err(Fail::D(Diag::error("E0319", format!("cannot use `{}` on {d} and a plain number", op.symbol()), s).fix("one side has a unit too many, or lacks one: a plain number that stands for a length, a force or a pressure is written with its unit where it is defined (`param pull = 20 N`)")));
    }
    match (dx, dy) {
        (None, None) => Ok((x, y, None)),
        // A bare number added to a temperature is a difference (`20 degC + 5`), not a temperature.
        (Some(d), None) if d == Dim::TEMPERATURE && matches!(op, BinOp::Add | BinOp::Sub) => Ok((x, y, Some(d))),
        (Some(d), None) => Ok((x, bare(y, d), Some(d))),
        (None, Some(d)) => Ok((bare(x, d), y, Some(d))),
        // A mass stands for its weight beside a force: `5 kg > 49 N`.
        (Some(a), Some(b)) if a == Dim::MASS && b == Dim::FORCE => Ok((x * ploceus_lang::units::G_MM, y, Some(b))),
        (Some(a), Some(b)) if a == Dim::FORCE && b == Dim::MASS => Ok((x, y * ploceus_lang::units::G_MM, Some(a))),
        (Some(a), Some(b)) if !a.same_kind(b) => Err(err("E0319", format!("cannot use `{}` on {a} and {b}", op.symbol()), s)),
        (Some(a), Some(b)) if matches!(op, BinOp::Add | BinOp::Sub) => match a.sum(b, op == BinOp::Sub) {
            Ok(d) => Ok((x, y, Some(d))),
            Err(why) => Err(err("E0319", format!("cannot use `{}` on {a} and {b}: {why}", op.symbol()), s)),
        },
        (Some(a), Some(b)) => match a.comparable(b) {
            Ok(()) => Ok((x, y, Some(a))),
            Err(why) => Err(err("E0319", format!("cannot use `{}` on {a} and {b}: {why}", op.symbol()), s)),
        },
    }
}

// ---- arguments ----

pub(crate) struct Args {
    f: String,
    span: Span,
    pub pos: Vec<Option<(Value, Span)>>,
    named: Vec<Option<(String, Value, Span, Span)>>,
}

impl Args {
    /// Every argument that is a piece of text.
    fn strings(&self) -> impl Iterator<Item = &str> {
        self.pos.iter().flatten().map(|x| &x.0).chain(self.named.iter().flatten().map(|x| &x.1)).filter_map(|v| if let Value::Str(t) = v { Some(t.as_str()) } else { None })
    }
    /// Every value, to change it.
    fn values(&mut self) -> impl Iterator<Item = (&mut Value, Span)> {
        self.pos.iter_mut().flatten().map(|x| (&mut x.0, x.1)).chain(self.named.iter_mut().flatten().map(|x| (&mut x.1, x.2)))
    }
    /// Whether an argument of this name was given.
    pub fn has(&self, name: &str) -> bool {
        self.named.iter().flatten().any(|x| x.0 == name)
    }
    pub fn take(&mut self, name: Option<&str>, pos: Option<usize>) -> Option<(Value, Span)> {
        // A shape's height and a cut's depth are the same length: either name works.
        let twin = match name {
            Some("h") => Some("depth"),
            Some("depth") => Some("h"),
            _ => None,
        };
        for n in name.into_iter().chain(twin) {
            if let Some(slot) = self.named.iter_mut().find(|x| x.as_ref().is_some_and(|x| x.0 == n)) {
                let (_, v, s, _) = slot.take().unwrap();
                return Some((v, s));
            }
        }
        pos.and_then(|i| self.pos.get_mut(i)).and_then(Option::take)
    }
    pub fn len(&mut self, name: &str, pos: Option<usize>) -> R<Option<f64>> {
        match self.take(Some(name), pos) {
            None => Ok(None),
            Some((v, s)) => as_len(&v, s).map(Some),
        }
    }
    pub fn req_len(&mut self, name: &str, pos: Option<usize>) -> R<f64> {
        let f = self.f.clone();
        self.len(name, pos)?.ok_or_else(|| {
            Fail::D(Diag::error("E0320", format!("`{f}` needs `{name}`"), self.span).fix(format!("add `{name}: <length>`")))
        })
    }
    /// A whole number of things, at least 1.
    pub fn count(&mut self, name: &str, pos: Option<usize>) -> R<usize> {
        let f = self.f.clone();
        match self.take(Some(name), pos) {
            Some((Value::Num(v, d), s)) if d.is_none_or(|d| d == Dim::NONE) => {
                if v >= 1.0 && v.fract() == 0.0 && v <= 10_000.0 {
                    Ok(v as usize)
                } else {
                    Err(Fail::D(Diag::error("E0328", format!("`{name}` must be a whole number of at least 1 (got {})", trim(v)), s).fix(if v >= 1.0 && v <= 10_000.0 {
                        format!("a count is not rounded for you: give it its own whole-number `param` (`param {name}_count = {} in 1..{}`) and work the spacing out from it, or make the length a whole multiple of the spacing", v.round().max(1.0), (v.round() * 2.0).max(2.0))
                    } else {
                        "give a whole number of at least 1 (and at most 10000)".to_string()
                    })))
                }
            }
            Some((v, s)) => Err(Fail::D(Diag::error("E0328", format!("`{name}` is a count, got {}", v.describe()), s).fix(format!("give a plain whole number, e.g. `{name}: 4` (no unit)")))),
            None => Err(Fail::D(Diag::error("E0320", format!("`{f}` needs `{name}`"), self.span).fix(format!("e.g. {f}(6, 20) for 6 points 20 mm apart")))),
        }
    }
    fn len_pos(&mut self, i: usize) -> R<f64> {
        let (v, s) = self.pos[i].take().unwrap();
        as_len(&v, s)
    }
    fn check_names(&self, allowed: &[&str]) -> R<()> {
        for (n, _, _, ns) in self.named.iter().flatten() {
            let twin = match n.as_str() { "h" => "depth", "depth" => "h", _ => "" };
            if !allowed.contains(&n.as_str()) && !allowed.contains(&twin) {
                let d = Diag::error("E0321", format!("`{}` has no argument `{n}`", self.f), *ns);
                if self.f == "revolve" && matches!(n.as_str(), "r" | "d" | "radius") {
                    return Err(Fail::D(d.fix("how far the outline is from the axis is where it is drawn, or its `at`: `revolve(circle(d: 10) at [30, 0])` is a ring of 10 mm bar, its middle 30 mm from the axis")));
                }
                // Long forms models tend to write, mapped to the short names the language uses.
                const ALIASES: &[(&str, &str)] = &[
                    ("dia", "d"), ("diameter", "d"), ("radius", "r"), ("height", "h"),
                    ("thickness", "t"), ("thick", "t"), ("width", "w"), ("length", "l"), ("len", "l"),
                    ("outer", "od"), ("inner", "id"), ("h", "t"), ("depth", "t"), ("height", "t"),
                ];
                let alias = ALIASES.iter().find(|(a, t)| a == n && allowed.contains(t)).map(|x| x.1);
                if matches!(n.as_str(), "x" | "y" | "z") && matches!(self.f.as_str(), "rounded_box" | "rounded_plate") {
                    return Err(Fail::D(d.fix(format!("`{}`: its width, depth and height as it stands on the face it is on (`x:`, `y:`, `z:` are for `box`)", if self.f == "rounded_box" { "rounded_box(w: 40, d: 30, h: 20, r: 3)" } else { "rounded_plate(w: 40, d: 30, t: 3, r: 3)" }))));
                }
                return Err(Fail::D(match alias.or_else(|| suggest(n, allowed.iter().copied())) {
                    Some(x) => d.fix(format!("did you mean `{x}:`?")),
                    None => d.fix(format!("`{}` takes {}", self.f, allowed.join(", "))),
                }));
            }
        }
        Ok(())
    }

    /// `polygon(toe: [40, 0], …)`: named points become positional ones carrying their name
    /// (a trailing text item, see `everyday::point_name`), in the order written.
    pub fn named_points(&mut self, reserved: &[&str]) {
        let mut moved: Vec<(Value, Span)> = Vec::new();
        for slot in self.named.iter_mut() {
            // (An `arc(…)` or a `spline(…)` among them is named like a point.)
            if let Some((n, v, _, _)) = slot
                && (matches!(v, Value::List(_)) || crate::freeform::bow_points(v).is_some() || crate::freeform::run_points(v).is_some())
                && !reserved.contains(&n.as_str())
            {
                let (n, v, vs, ns) = slot.take().expect("checked");
                let mut xs = match v {
                    Value::List(xs) => xs,
                    arc => vec![arc],
                };
                xs.push(Value::Str(n));
                moved.push((Value::List(xs), Span { start: ns.start, end: vs.end }));
            }
        }
        if moved.is_empty() {
            return;
        }
        let mut all: Vec<(Value, Span)> = self.pos.drain(..).flatten().collect();
        all.extend(moved);
        all.sort_by_key(|x| x.1.start);
        self.pos = all.into_iter().map(Some).collect();
    }

    /// Report arguments nobody used.
    pub fn finish(&mut self, allowed: &[&str]) -> R<()> {
        if let Some((n, _, _, ns)) = self.named.drain(..).flatten().next() {
            if allowed.contains(&n.as_str()) {
                // Given twice: the first was used.
                return Err(Fail::D(Diag::error("E0321", format!("`{}` has no second argument `{n}`: it takes `{n}:` once", self.f), ns).fix(if self.f == "loft" && n == "at" { "`at:` is one list with a place for every outline, last in the brackets: `loft(rect(40, 40), circle(d: 30), at: [[0, 0, 0], [0, 0, 50]])`".to_string() } else { format!("keep one `{n}:`") })));
            }
            let d = Diag::error("E0321", format!("`{}` has no argument `{n}`", self.f), ns);
            if n == "grow" {
                return Err(Fail::D(d.fix(format!("`grow:` is for an outline that has a name: `let edge = {}(…)`, then `edge(grow: 0.3, h: 5)`", self.f))));
            }
            return Err(Fail::D(match suggest(&n, allowed.iter().copied()) {
                Some(x) => d.fix(format!("did you mean `{x}:`?")),
                None if allowed.is_empty() => d.fix("remove it"),
                None => d.fix(format!("`{}` takes {}", self.f, allowed.join(", "))),
            }));
        }
        if let Some((_, s)) = self.pos.drain(..).flatten().next() {
            return Err(Fail::D(Diag::error("E0322", format!("too many values for `{}`", self.f), s).fix(format!("`{}` takes {}", self.f, allowed.join(", ")))));
        }
        Ok(())
    }
}

pub(crate) fn as_len(v: &Value, s: Span) -> R<f64> {
    match v {
        Value::Num(x, None) => Ok(*x),
        Value::Num(x, Some(d)) if *d == Dim::LENGTH => Ok(*x),
        other => Err(err("E0323", format!("expected a length, got {}", other.describe()), s)),
    }
}

// ---- shapes ----

/// What the words of a shape's argument name in the catalogue.
fn self_item<'a>(own: &'a [crate::catalog::Entry], w: &[String], ws: Span) -> R<crate::catalog::Item<'a>> {
    crate::catalog::find(w, own).map_err(|m| Fail::D(Diag { severity: ploceus_lang::diag::Severity::Error, code: "E0327", ..crate::catalog::unknown(&w.join(" "), &m, ws) }))
}

fn shape(n: &str, a: &mut Args, s: Span, own: &[crate::catalog::Entry]) -> R<Shape> {
    // Misspelt argument names explain most "missing argument" errors: report them first.
    let allowed: &[&str] = match n {
        "box" | "block" | "plate" if (a.has("x") || a.has("y") || a.has("z")) => &["x", "y", "z"],
        "box" | "block" => &["w", "d", "h"],
        "plate" => &["w", "d", "t"],
        "rounded_box" => &["w", "d", "h", "r"],
        "rounded_plate" => &["w", "d", "t", "r"],
        "cylinder" => &["d", "r", "h"],
        "tube" => &["od", "d", "id", "wall", "h"],
        "slot" => &["l", "w", "h", "depth"],
        "port" => &["w", "h", "depth", "plug"],
        "hole" => &["d", "depth", "csk", "cbore", "cbore_depth", "flat", "print", "fit"],
        "rib" | "gusset" | "web" => &["size", "t", "root", "n"],
        "boss" => &["d", "h", "root"],
        "hex" => &["af", "h", "depth"],
        "cutout" => &["clearance", "depth"],
        "cone" => &["d1", "d2", "h", "depth"],
        "polygon" => &["h", "depth", "r"],
        "stroke" => &["w", "h", "depth", "r", "round"],
        "revolve" => &["angle", "start", "at"],
        "sphere" | "ball" => &["d", "r"],
        "ellipsoid" => &["w", "d", "h"],
        "dome" => &["d", "h", "depth"],
        "gear" => &["teeth", "module", "h", "depth", "pressure", "helix", "chamfer", "backlash"],
        "pocket" => &["inset", "depth", "r"],
        "fit" => &["clearance"],
        _ => &[],
    };
    // A cone has a diameter at each end; `d:` alone (as on a cylinder) does not say which.
    if n == "cone" && a.has("d") {
        return Err(Fail::D(
            Diag::error("E0321", "`cone` has a diameter at each end: `d1:` where it starts (on the face) and `d2:` at its tip", s)
                .fix("`cone(d1: 10, d2: 1, h: 8)` narrows from 10 to 1 over 8 mm (a sharp point, d2: 0, is not built yet: give it a small flat)"),
        ));
    }
    a.check_names(allowed)?;
    let pos_size = |a: &mut Args| -> R<Option<Vec<f64>>> {
        if let Some(Some((Value::Size(v), _))) = a.pos.first() {
            let v = v.clone();
            a.pos[0] = None;
            return Ok(Some(v));
        }
        Ok(None)
    };
    let positive = |x: f64, what: &str| -> R<f64> {
        if x > 0.0 {
            Ok(x)
        } else {
            Err(Fail::D(Diag::error("E0324", format!("{what} must be positive (got {} mm)", trim(x)), s).fix(format!("the {what} works out at {} for these values: change the params that set it, or keep it above 0 with `max(..., 0.4)`", trim(x)))))
        }
    };
    let dims2 = |a: &mut Args| -> R<(f64, f64, Option<f64>)> {
        if let Some(v) = pos_size(a)? {
            let w = *v.first().ok_or_else(|| err("E0320", "size needs two values", s))?;
            let d = *v.get(1).ok_or_else(|| err("E0320", "size needs two values", s))?;
            return Ok((w, d, v.get(2).copied()));
        }
        let w = a.req_len("w", Some(0))?;
        let d = a.req_len("d", Some(1))?;
        Ok((w, d, None))
    };
    Ok(match n {
        "box" | "block" | "plate" if (a.has("x") || a.has("y") || a.has("z")) => {
            // One size may be left out of a cut that goes `through`: it is the way it goes, and is
            // refused where a size that way is needed (`axis_size`).
            let given = ["x", "y", "z"].iter().filter(|k| a.has(k)).count();
            let mut get = |k: &str| -> R<f64> {
                if given == 2 && !a.has(k) {
                    return Ok(f64::NAN);
                }
                a.len(k, None)?.ok_or_else(|| Fail::D(Diag::error("E0329", format!("`{n}` by axis needs all three sizes: `x:`, `y:` and `z:`; `{k}:` is missing"), s).fix(format!("e.g. `{n}(x: 2, y: 60, z: 3)`: its size along each world axis, however it is placed"))))
            };
            let (x, y, z) = (get("x")?, get("y")?, get("z")?);
            let size_of = |v: f64, what: &str| if v.is_nan() { Ok(v) } else { positive(v, what) };
            let part = |k: &str, v: f64| if v.is_nan() { String::new() } else { format!("{k}{}", trim(v)) };
            a.finish(&["x", "y", "z"])?;
            Shape { kind: ShapeKind::Sized { x: size_of(x, "x size")?, y: size_of(y, "y size")?, z: size_of(z, "z size")? }, h: None, desc: format!("{n}{}{}{}", part(" x", x), part(" y", y), part(" z", z)), was: None }
        }
        "box" | "block" => {
            let (w, d, h3) = dims2(a)?;
            let h = a.len("h", Some(2))?.or(h3);
            a.finish(&["w", "d", "h"])?;
            Shape { kind: ShapeKind::Prism(Profile::rect(positive(w, "width")?, positive(d, "depth")?)), h, desc: format!("{n} {}x{}{}", trim(w), trim(d), h.map(|h| format!("x{}", trim(h))).unwrap_or_default()), was: None }
        }
        "plate" => {
            let (w, d, _) = dims2(a)?;
            let t = a.req_len("t", None)?;
            a.finish(&["w", "d", "t"])?;
            Shape { kind: ShapeKind::Prism(Profile::rect(positive(w, "width")?, positive(d, "depth")?)), h: Some(t), desc: format!("plate {}x{}x{}", trim(w), trim(d), trim(t)), was: None }
        }
        "rounded_box" | "rounded_plate" => {
            let (w, d, h3) = dims2(a)?;
            let h = if n == "rounded_plate" { Some(a.req_len("t", None)?) } else { a.len("h", Some(2))?.or(h3) };
            let r = a.len("r", None)?.unwrap_or(0.0);
            a.finish(&["w", "d", if n == "rounded_plate" { "t" } else { "h" }, "r"])?;
            if r * 2.0 > w.min(d) + 1e-9 {
                return Err(Fail::D(Diag::error("E0325", format!("corner radius {} is more than half the smaller side ({})", trim(r), trim(w.min(d))), s).fix(format!("use r <= {}", trim(w.min(d) / 2.0)))));
            }
            Shape { kind: ShapeKind::Prism(Profile::rounded_rect(w, d, r)), h, desc: format!("{n} {}x{}{} r{}", trim(w), trim(d), h.map(|h| format!("x{}", trim(h))).unwrap_or_default(), trim(r)), was: None }
        }
        "cylinder" => {
            let r = match (a.len("d", Some(0))?, a.len("r", None)?) {
                (Some(d), None) => d / 2.0,
                (None, Some(r)) => r,
                (Some(_), Some(_)) => return Err(err("E0326", "give `d` or `r`, not both", s)),
                (None, None) => return Err(Fail::D(Diag::error("E0320", "`cylinder` needs `d` or `r`", s).fix("e.g. cylinder(d: 7, h: 5)"))),
            };
            let h = a.len("h", Some(1))?;
            a.finish(&["d", "r", "h"])?;
            Shape { kind: ShapeKind::Prism(Profile::circle(positive(r, "radius")?, "side")), h, desc: format!("cylinder d{}{}", trim(2.0 * r), h.map(|h| format!(" h{}", trim(h))).unwrap_or_default()), was: None }
        }
        "tube" => {
            let od = match a.len("d", None)? {
                Some(d) => d,
                None => a.req_len("od", Some(0))?,
            };
            let id = match (a.len("id", Some(1))?, a.len("wall", None)?) {
                (Some(id), _) => id,
                (None, Some(w)) => od - 2.0 * w,
                _ => return Err(Fail::D(Diag::error("E0320", "`tube` needs `id` or `wall`", s).fix("e.g. tube(od: 10, wall: 1.5, h: 20)"))),
            };
            if id >= od || id <= 0.0 {
                return Err(err("E0324", format!("inner diameter {} must be between 0 and the outer {}", trim(id), trim(od)), s));
            }
            let h = a.len("h", Some(2))?;
            a.finish(&["od", "id", "wall", "h"])?;
            let p = Profile::circle(od / 2.0, "outside").with_hole(ploceus_kernel::profile::circle_loop(v2(0.0, 0.0), id / 2.0, "bore"));
            Shape { kind: ShapeKind::Prism(p), h, desc: format!("tube d{}/{}", trim(od), trim(id)), was: None }
        }
        "hex" => {
            // Across flats, written or from a nut size (`hex(M3 nut)`: a nut trap with 0.3 mm
            // clearance, as deep as the nut plus 0.2 unless `depth` says otherwise).
            let (af, h0, note) = if let Some(af) = a.len("af", None)? {
                (af, None, String::new())
            } else if let Some((Value::Words(w), ws)) = a.take(None, Some(0)) {
                let size = w.first().cloned().unwrap_or_default();
                let of = |e: &Fail| if let Fail::D(d) = e { d.fix.clone() } else { None };
                let (af, t) = match crate::catalog::nut(&size).filter(|_| w.len() == 1 || (w.len() == 2 && w[1] == "nut")) {
                    Some(n) => n,
                    None => match self_item(own, &w, ws) {
                        Ok(it) if it.number("hex").is_some() => (it.number("hex").unwrap_or(0.0), it.number("depth").unwrap_or(0.0)),
                        Ok(it) => return Err(Fail::D(Diag::error("E0327", format!("{} does not sit in a hex pocket", it.label()), ws).fix("e.g. hex(M3 nut), hex(M4 lock nut) or hex(af: 5.5, depth: 2.4)"))),
                        Err(e) => return Err(Fail::D(Diag::error("E0327", format!("unknown nut `{}`", w.join(" ")), ws).fix(of(&e).unwrap_or_else(|| "e.g. hex(M3 nut) or hex(af: 5.5, depth: 2.4)".into())))),
                    },
                };
                (af + 0.3, Some(t + 0.2), format!(" ({size} nut, {} across flats)", trim(af)))
            } else if let Some((v, vs)) = a.take(None, Some(0)) {
                (as_len(&v, vs)?, None, String::new())
            } else {
                return Err(Fail::D(Diag::error("E0320", "`hex` needs its size across the flats", s).fix("e.g. hex(af: 10, h: 5) or hex(M3 nut)")));
            };
            let h = a.len("h", None)?.or(h0);
            a.finish(&["af", "h", "depth"])?;
            Shape { kind: ShapeKind::Prism(Profile::hex(positive(af, "across flats")?)), h, desc: format!("hex af{}{note}", trim(af)), was: None }
        }
        "fit" => {
            // A part, or a socket on one (`fit(board.usb)`): the room its plug needs in front of it.
            let (i, port) = match a.take(None, Some(0)) {
                Some((Value::Part(i), _)) => (i, None),
                Some((Value::Feature(crate::value::PartRef::Other(i), f), _)) => (i, Some(f)),
                _ => {
                    return Err(Fail::D(
                        Diag::error("E0328", "`fit` takes the part to make room for, or a `port` on it, then the clearance", s)
                            .fix("e.g. `cavity = cut fit(phone, 0.3)`: the phone's shape, 0.3 mm bigger all round; `opening = cut fit(phone.usb)`: room for the plug that goes into its `port`"),
                    ));
                }
            };
            let c = a.len("clearance", Some(1))?.unwrap_or(if port.is_some() { PLUG_ROUND + 0.3 } else { 0.3 });
            a.finish(&["clearance"])?;
            if c < 0.0 {
                return Err(Fail::D(Diag::error("E0328", "the clearance is how much bigger the cavity is: give a positive length", s)));
            }
            Shape { kind: ShapeKind::Fit { part: i, clearance: c, port }, h: None, desc: format!("fit (part {i}), {} mm clearance", trim(c)), was: None }
        }
        "slot" => {
            let l = a.req_len("l", Some(0))?;
            let w = a.req_len("w", Some(1))?;
            let h = a.len("h", Some(2))?.or(a.len("depth", None)?);
            a.finish(&["l", "w", "h", "depth"])?;
            let (pl, pw) = (positive(l, "length")?, positive(w, "width")?);
            // `slot(4.5, 11)`: longer the other way, so it stands upright.
            let outline = if w > l { Profile::slot(pw, pl).quarter_turn() } else { Profile::slot(pl, pw) };
            Shape { kind: ShapeKind::Prism(outline), h, desc: format!("slot {}x{}", trim(l), trim(w)), was: None }
        }
        // A socket a plug goes into from outside (`cut port(9, 3.2) on phone.bottom`): a rounded
        // slot, 7 mm deep unless told. The build checks a plug and its cable can reach it.
        "port" => {
            let w = a.req_len("w", Some(0))?;
            // (`h` also answers to `depth` in `take`: here they are two sizes.)
            let h = match if a.has("h") { None } else { a.take(None, Some(1)) } {
                Some((v, s)) => as_len(&v, s)?,
                None => a.req_len("h", None)?,
            };
            let depth = a.len("depth", None)?.unwrap_or(7.0);
            // How far the plug and the first bend of its cable reach straight out of the socket.
            let plug = a.len("plug", None)?.unwrap_or(crate::PLUG_OUT);
            // Longer only: a plug with the first bend of its cable is never shorter than that.
            if plug < crate::PLUG_OUT {
                return Err(Fail::D(
                    Diag::error("E0323", format!("`plug: {}` is shorter than a plug and the first bend of its cable (about {} mm)", trim(plug), trim(crate::PLUG_OUT)), s)
                        .fix(format!("leave `plug:` out ({} mm), or give a longer one; make room for the plug instead", trim(crate::PLUG_OUT))),
                ));
            }
            a.finish(&["w", "h", "depth", "plug"])?;
            let (w, h) = (positive(w, "width")?, positive(h, "height")?);
            Shape { kind: ShapeKind::Prism(Profile::rounded_rect(w, h, w.min(h) * 0.45)), h: Some(depth), desc: format!("port {}x{} plug {}", trim(w), trim(h), trim(plug)), was: None }
        }
        "hole" => {
            let mut note = String::new();
            let mut head: Option<Head> = None;
            // A bought part's seat: its depth and fit, unless given.
            let (mut seat_depth, mut seat_fit): (Option<f64>, Option<(String, Span)>) = (None, None);
            let named = a.len("d", None)?;
            let first = if named.is_none() { a.take(None, Some(0)) } else { None };
            let d = if let Some(d) = named {
                d
            } else if let Some((Value::Num(d, k), _)) = &first
                && k.is_none_or(|k| k == Dim::LENGTH)
            {
                *d
            } else if let Some((Value::Words(w), ws)) = first {
                if let Some((d, n, h)) = screw_hole(&w) {
                    note = n;
                    head = h;
                    d
                } else if let Some((d, n, h)) = wood_screw_hole(own, &w) {
                    note = n;
                    head = h;
                    d
                } else {
                    let hint = "a screw's hole is `M3 clearance`, `M3 tap` (`M12x1.5 tap` for a fine thread), `M3 countersunk` or `M3 counterbore`; a wood screw's `4x20 wood screw countersunk` or `4x20 wood screw pilot`; a bought part's is its name, `608 bearing`, `M3 insert` or `G1/4x13 bsp thread`; or give `d: 3.4`";
                    let it = self_item(own, &w, ws).map_err(|e| match e {
                        Fail::D(d) => {
                            let known = d.message.contains("is not a size");
                            let fix = d.fix.clone().filter(|_| known).unwrap_or_else(|| hint.to_string());
                            Fail::D(Diag::error("E0327", if known { d.message.split(", so").next().unwrap_or("").to_string() } else { format!("unknown hole spec `{}`", w.join(" ")) }, ws).fix(fix))
                        }
                        e => e,
                    })?;
                    let Some(d) = it.number("hole") else {
                        let l = it.label();
                        let fix = if it.number("hex").is_some() { format!("cut its pocket with `hex({})`", w.join(" ")) } else if it.cutout().is_some() || it.cutout_d().is_some() { format!("cut its panel opening with `cutout({})`", w.join(" ")) } else { hint.to_string() };
                        return Err(Fail::D(Diag::error("E0327", format!("{l} does not go in a round hole of its own"), ws).fix(fix)));
                    };
                    note = format!(" ({})", it.label());
                    seat_depth = it.number("depth");
                    seat_fit = it.word("fit").map(|f| (f.to_string(), ws));
                    d
                }
            } else {
                return Err(Fail::D(Diag::error("E0320", "`hole` needs a diameter", s).fix("e.g. hole(d: 3.4, depth: 6) or hole(M3 clearance, depth: 6)")));
            };
            let depth = a.len("depth", None)?.or(seat_depth);
            let csk = a.len("csk", None)?;
            let cbore = a.len("cbore", None)?;
            let cbore_depth = a.len("cbore_depth", None)?;
            let flat = match a.take(Some("flat"), None) {
                None => None,
                Some((Value::Bool(_), vs)) => {
                    return Err(Fail::D(
                        Diag::error("E0323", "`flat:` is a length: the across-flat size of a D-shaped hole, from the flat to the far side of the round", vs)
                            .fix("e.g. `hole(d: 6, flat: 5.5)` for a 6 mm D-shaft. A blind hole's floor is flat already: leave `flat` out"),
                    ));
                }
                Some((v, vs)) => Some(as_len(&v, vs)?),
            };
            // `print: teardrop | diamond | auto | round`: the section of a hole printed sideways.
            let print = match a.take(Some("print"), None) {
                None => None,
                Some((Value::Words(w), ws)) if w.len() == 1 && crate::everyday::HoleForm::parse(&w[0]).is_some() => Some((crate::everyday::HoleForm::parse(&w[0]).expect("checked"), ws)),
                // The word is also a feature's name (`auto = …`): the word is meant.
                Some((Value::Feature(_, n), ws)) if crate::everyday::HoleForm::parse(&n).is_some() => Some((crate::everyday::HoleForm::parse(&n).expect("checked"), ws)),
                Some((v, ws)) => {
                    return Err(Fail::D(
                        Diag::error("E0650", format!("`print:` takes teardrop, diamond, auto or round, got {}", v.describe()), ws)
                            .fix("`print: auto` makes the holes that lie sideways as printed teardrops (point up) and leaves upright ones round"),
                    ));
                }
            };
            // `fit: slide`: a hole a shaft of `d` fits, cut larger for the printer and material.
            let fit = match a.take(Some("fit"), None) {
                None => None,
                Some((Value::Words(w), ws)) if w.len() == 1 => {
                    let names: Vec<&str> = crate::printing::fits::CLASSES.iter().map(|c| c.0).collect();
                    if crate::printing::fits::class(&w[0]).is_none() {
                        let near = names.iter().find(|n| n.chars().zip(w[0].chars()).take_while(|(a, b)| a == b).count() >= 4).copied().or_else(|| suggest(&w[0], names.iter().copied()));
                        return Err(Fail::D(Diag::error("E0750", format!("`{}` is not a fit class", w[0]), ws).fix(match near {
                            Some(x) => format!("did you mean `fit: {x}`?"),
                            None => format!("`fit: slide`: one of {}", names.join(", ")),
                        })));
                    }
                    Some((w[0].clone(), ws))
                }
                Some((v, ws)) => return Err(Fail::D(Diag::error("E0750", format!("`fit` takes a fit class, got {}", v.describe()), ws).fix("`fit: slide` (press, snug, slide or loose)"))),
            };
            let seat = seat_fit.is_some() || (seat_depth.is_some() && head.is_none());
            let fit = fit.or(seat_fit.filter(|_| print.is_none() && flat.is_none() && csk.is_none() && cbore.is_none()));
            a.finish(&["d", "depth", "csk", "cbore", "cbore_depth", "flat", "print", "fit"])?;
            let d = positive(d, "diameter")?;
            if let (Some(_), Some((_, ws))) = (&print, &fit) {
                return Err(Fail::D(
                    Diag::error("E0750", "a fit hole is cut round, sized for the way it prints: it takes no `print:` shape", *ws)
                        .fix("keep `fit:` for a shaft or pin that must fit, or `print:` for a hole that only needs to print cleanly sideways"),
                ));
            }
            if let Some((form, ws)) = print {
                if flat.is_some() || head.is_some() || csk.is_some() || cbore.is_some() {
                    return Err(Fail::D(
                        Diag::error("E0650", "`print:` shapes a plain hole; a D-flat, countersunk or counterbored hole keeps its own shape", ws)
                            .fix("leave out `print:` here, or make the hole plain (`hole(d: 3.4, print: auto)`)"),
                    ));
                }
                let kind = ShapeKind::Everyday(std::sync::Arc::new(crate::everyday::Spec::PrintHole { r: d / 2.0, form }));
                let label = if note.is_empty() { String::new() } else { note.clone() };
                return Ok(Shape { kind, h: depth, desc: format!("hole d{}{label} print {}", trim(d), form.name()), was: None });
            }
            if let Some((class, ws)) = fit {
                if (!note.is_empty() && !seat) || head.is_some() || csk.is_some() || cbore.is_some() || flat.is_some() {
                    return Err(Fail::D(
                        Diag::error("E0750", "a fit hole is a plain round hole for a shaft or pin: no screw size, head or flat", ws)
                            .fix(format!("give the shaft's diameter: `hole(d: {}, fit: {class})`; screw holes are sized by `hole(M3 clearance)`", trim(d))),
                    ));
                }
                // Cut for a hole standing upright; turned to the way it lies once placed.
                let k = crate::printing::fits::cut(d, crate::printing::fits::class(&class).unwrap_or(0.0), crate::printer::current().nozzle, crate::printer::current().layer, &crate::printer::current().material.unwrap_or_default(), true);
                return Ok(Shape { kind: ShapeKind::Prism(Profile::circle(k.d / 2.0, "bore")), h: depth, desc: format!("hole d{} fit {class}{note}", trim(d)), was: None });
            }
            // A D-shaft bore: `flat` is across the flat, from the flat to the far side.
            if let Some(f) = flat {
                if head.is_some() || csk.is_some() || cbore.is_some() {
                    return Err(err("E0326", "a D-shaped hole has no screw head; give `flat` or a head, not both", s));
                }
                if !(f > d / 2.0 && f < d) {
                    return Err(Fail::D(
                        Diag::error("E0325", format!("`flat: {}` must be between half the diameter and the diameter ({}..{})", trim(f), trim(d / 2.0), trim(d)), s)
                            .fix("`flat` is the across-flat size, from the flat to the far side of the round (a 6 mm D-shaft is often 4.5 or 5.5 across the flat)"),
                    ));
                }
                return Ok(Shape { kind: ShapeKind::Prism(Profile::d_flat(d / 2.0, f)), h: depth, desc: format!("hole d{} flat {} (flat {} from centre)", trim(d), trim(f), trim(f - d / 2.0)), was: None });
            }
            match (csk, cbore, cbore_depth) {
                (Some(_), Some(_), _) => return Err(err("E0326", "give `csk` or `cbore`, not both", s)),
                (Some(c), None, _) => head = Some(Head::Csk { r: c / 2.0 }),
                (None, Some(c), Some(cd)) => head = Some(Head::Cbore { r: c / 2.0, depth: positive(cd, "counterbore depth")? }),
                (None, Some(_), None) => {
                    return Err(Fail::D(Diag::error("E0320", "a counterbore needs `cbore_depth`", s).fix("e.g. hole(d: 3.4, cbore: 6.5, cbore_depth: 3.3)")));
                }
                (None, None, Some(_)) => return Err(err("E0320", "`cbore_depth` needs `cbore: <diameter>`", s)),
                (None, None, None) => {}
            }
            let hr = match head {
                Some(Head::Csk { r }) | Some(Head::Cbore { r, .. }) => r,
                None => 0.0,
            };
            if head.is_some() && hr <= d / 2.0 + 1e-9 {
                return Err(err("E0325", format!("the head diameter {} must be larger than the hole's {}", trim(2.0 * hr), trim(d)), s));
            }
            let kind = match head {
                None => ShapeKind::Prism(Profile::circle(d / 2.0, "bore")),
                Some(h) => ShapeKind::Hole { r: d / 2.0, head: h },
            };
            if note.is_empty() {
                note = match head {
                    Some(Head::Csk { r }) => format!(" csk d{}", trim(2.0 * r)),
                    Some(Head::Cbore { r, depth }) => format!(" cbore d{}x{}", trim(2.0 * r), trim(depth)),
                    None => String::new(),
                };
            }
            Shape { kind, h: depth, desc: format!("hole d{}{note}", trim(d)), was: None }
        }
        // The opening a panel needs for a bought part: `cutout(IEC inlet)`.
        "cutout" => {
            let Some((Value::Words(w), ws)) = a.take(None, Some(0)) else {
                return Err(Fail::D(Diag::error("E0320", "`cutout` takes the part that goes in the opening", s).fix("e.g. `power = cut cutout(C14 inlet) on box.side(-x) through wall`")));
            };
            let it = self_item(own, &w, ws)?;
            let c = a.len("clearance", None)?.unwrap_or(0.0);
            let depth = a.len("depth", None)?;
            a.finish(&["clearance", "depth"])?;
            if let Some((w, h, r)) = it.cutout() {
                let (w, h) = (w + 2.0 * c, h + 2.0 * c);
                let profile = if r + c > 0.0 { Profile::rounded_rect(w, h, (r + c).min(0.499 * w.min(h))) } else { Profile::rect(w, h) };
                Shape { kind: ShapeKind::Prism(profile), h: depth, desc: format!("cutout {}x{} ({})", trim(w), trim(h), it.label()), was: None }
            } else if let Some(d) = it.cutout_d().or(it.number("hole")) {
                Shape { kind: ShapeKind::Prism(Profile::circle(d / 2.0 + c, "bore")), h: depth, desc: format!("cutout d{} ({})", trim(d + 2.0 * c), it.label()), was: None }
            } else {
                return Err(Fail::D(Diag::error("E0327", format!("the catalogue gives no panel opening for {}", it.label()), ws).fix("cut it by size, or make room for the part itself: `cut fit(part, 0.3)`")));
            }
        }
        // A round boss whose foot is rounded into the face it stands on (`root:`).
        "boss" => {
            let d = positive(a.req_len("d", Some(0))?, "diameter")?;
            let h = a.len("h", Some(1))?;
            let root = crate::roots::root_arg(a, s)?;
            a.finish(&["d", "h", "root"])?;
            let root_shown = if root == crate::roots::AUTO { format!(" root auto r{}", trim(crate::roots::boss_root(d, h))) } else { crate::roots::shown(root) };
            let desc = format!("boss d{}{}{root_shown}", trim(d), h.map(|h| format!(" h{}", trim(h))).unwrap_or_default());
            Shape { kind: ShapeKind::Everyday(std::sync::Arc::new(crate::everyday::Spec::Boss { d, root })), h, desc, was: None }
        }
        // A triangular rib in the corner between two faces (`between floor and wall`).
        "rib" | "gusset" | "web" => {
            let legs = match a.take(Some("size"), Some(0)) {
                None => None,
                Some((Value::Num(x, dim), _)) if dim.is_none_or(|d| d == Dim::LENGTH) => Some((positive(x, "size")?, positive(x, "size")?)),
                Some((Value::List(xs), sp)) if xs.len() == 2 => Some((positive(as_len(&xs[0], sp)?, "size")?, positive(as_len(&xs[1], sp)?, "size")?)),
                Some((Value::Size(v), _)) if v.len() == 2 => Some((positive(v[0], "size")?, positive(v[1], "size")?)),
                Some((v, sp)) => {
                    return Err(Fail::D(
                        Diag::error("E0320", format!("`{n}` size is a length (both legs) or [along the floor, up the wall]; got {}", v.describe()), sp)
                            .fix(format!("e.g. {n}(size: 15) or {n}(size: [20, 12]); leave it out to size it to the faces")),
                    ));
                }
            };
            let t = match a.len("t", None)? {
                Some(t) => Some(positive(t, "thickness")?),
                None => None,
            };
            let root = crate::roots::root_arg(a, s)?;
            let count = if a.has("n") { Some(a.count("n", None)?) } else { None };
            a.finish(&["size", "t", "root", "n"])?;
            let shown = match (legs, t) {
                (Some((x, _)), Some(t)) if n == "web" => format!("{n} h{} t{}", trim(x), trim(t)),
                (Some((x, _)), None) if n == "web" => format!("{n} h{}", trim(x)),
                (Some((x, y)), Some(t)) => format!("{n} {}x{} t{}", trim(x), trim(y), trim(t)),
                (Some((x, y)), None) => format!("{n} {}x{}", trim(x), trim(y)),
                (None, Some(t)) => format!("{n} t{}", trim(t)),
                (None, None) => n.to_string(),
            };
            let shown = format!("{shown}{}", crate::roots::shown(root));
            let g = crate::everyday::Gusset { legs, t, root, n: count, word: n.to_string() };
            Shape { kind: ShapeKind::Everyday(std::sync::Arc::new(crate::everyday::Spec::Gusset(g))), h: None, desc: shown, was: None }
        }
        "polygon" => {
            let h = a.len("h", None)?.or(a.len("depth", None)?);
            let r_all = a.len("r", None)?.unwrap_or(0.0);
            let mut pts: Vec<(ploceus_geom::Vec2, f64)> = Vec::new();
            // Points passed through smoothly (`spline([x, y], …)` between two corners).
            let mut smooth: Vec<bool> = Vec::new();
            let items: Vec<(Value, Span)> = a.pos.drain(..).flatten().collect();
            let items = one_by_one(items);
            // Points named in the outline (`toe: [40, 0]`, a sketch's points): their sides and
            // rounds answer to the name too, so later edits that insert points do not move them.
            let mut names: Vec<(usize, String)> = Vec::new();
            // Stretches of a circle (`arc(…)`): from which point to which, and which item.
            let mut bows: Vec<(usize, usize, usize)> = Vec::new();
            for (k, (v, sp)) in items.iter().enumerate() {
                let (v, pname) = crate::everyday::point_name(v);
                let v = match &v {
                    Value::List(xs) if xs.len() == 1 && (crate::freeform::bow_points(&xs[0]).is_some() || crate::freeform::run_points(&xs[0]).is_some()) => &xs[0],
                    v => v,
                };
                let bow = crate::freeform::bow_points(v);
                // (An arc's ends may be written as points beside it too, or be another arc's: one point, the
                // one this arc starts from. Before anything is counted: the names go by the count.)
                if bow.as_ref().is_some_and(|b| pts.last().is_some_and(|p| p.0.distance(b[0].0) < 1e-6)) && smooth.last() == Some(&false) {
                    if let Some(b) = bows.last_mut().filter(|b| b.1 == pts.len()) {
                        b.1 -= 1;
                    }
                    pts.pop();
                    smooth.pop();
                }
                let named = pname.is_some();
                if let Some(nm) = pname {
                    if !crate::everyday::valid_point_name(&nm) {
                        return Err(Fail::D(Diag::error("E0340", format!("point {} of the polygon is named `{nm}`, which cannot name a face", k + 1), *sp).fix("name points with a word (letters, digits and _), like `toe: [40, 0]`")));
                    }
                    if names.iter().any(|(_, x)| *x == nm) {
                        return Err(Fail::D(Diag::error("E0340", format!("two points of the polygon are named `{nm}`"), *sp).fix("give each point its own name")));
                    }
                    // (A run is the side that starts at the point before it.)
                    let run = crate::freeform::run_points(v).is_some();
                    names.push((pts.len() + usize::from(!run) - bows.iter().map(|b| b.1 - b.0 - 1).sum::<usize>(), nm));
                }
                if let Some(bow) = bow {
                    bows.push((pts.len(), pts.len() + bow.len(), k));
                    for p in bow {
                        pts.push(*p);
                        smooth.push(false);
                    }
                    continue;
                }
                if let Some(run) = crate::freeform::run_points(v) {
                    // (It runs from the point written before it to the one after: either may be
                    // written in it once more.)
                    let again = usize::from(run.len() > 1 && pts.last().is_some_and(|p| p.0.distance(run[0]) < 1e-6));
                    for p in run.into_iter().skip(again) {
                        pts.push((p, 0.0));
                        smooth.push(true);
                    }
                    continue;
                }
                smooth.push(false);
                let nums: Vec<f64> = match v {
                    Value::List(xs) => xs.iter().map(|x| as_len(x, *sp)).collect::<R<_>>()?,
                    Value::Record(fs) => fs.iter().map(|(_, x)| as_len(x, *sp)).collect::<R<_>>()?,
                    other => {
                        return Err(Fail::D(
                            Diag::error("E0340", format!("point {} of the polygon is {}, not [x, y]", k + 1, other.describe()), *sp).fix("write each point as [x, y], or [x, y, r] to round that corner"),
                        ));
                    }
                };
                // The end of the arc before it, written once more.
                if let [x, y] = nums.as_slice() && bows.last().is_some_and(|b| b.1 == pts.len()) && pts.last().is_some_and(|p| p.0.distance(v2(*x, *y)) < 1e-6) {
                    smooth.pop();
                    if let Some(n) = names.last_mut().filter(|_| named) {
                        n.0 -= 1;
                    }
                    continue;
                }
                if let [x, y, ..] = nums.as_slice()
                    && let [.., _, true, false] = smooth.as_slice()
                    && pts.last().is_some_and(|p| p.0.distance(v2(*x, *y)) < 1e-6)
                {
                    pts.pop();
                    smooth.remove(smooth.len() - 2);
                    if let Some(n) = names.last_mut().filter(|_| named) {
                        n.0 -= 1;
                    }
                }
                match nums.as_slice() {
                    [x, y] => pts.push((v2(*x, *y), r_all)),
                    [x, y, r] => pts.push((v2(*x, *y), *r)),
                    _ => return Err(err("E0340", format!("point {} of the polygon has {} numbers; write [x, y] or [x, y, r]", k + 1, nums.len()), *sp)),
                }
            }
            a.finish(&["h", "depth", "r"])?;
            // (A run written first is the side of the last point; an arc first, its start last.)
            for n in names.iter_mut().filter(|n| n.0 == 0) {
                n.0 = pts.len() - bows.iter().map(|b| b.1 - b.0 - 1).sum::<usize>();
            }
            // (A run written last, that ends by coming to the first point.)
            if smooth.last() == Some(&true) && pts.len() > 3 && pts[pts.len() - 1].0.distance(pts[0].0) < 1e-6 {
                pts.pop();
                smooth.pop();
            }
            // (The last point is the first once more: beside an arc at either end.)
            let ends_bow = bows.last().is_some_and(|b| b.1 == pts.len());
            if (bows.first().is_some_and(|b| b.0 == 0) || ends_bow) && smooth.last() == Some(&false) && pts.len() > 3 && pts[pts.len() - 1].0.distance(pts[0].0) < 1e-6 {
                if let Some(b) = bows.last_mut().filter(|_| ends_bow) {
                    b.1 -= 1;
                }
                pts.pop();
                smooth.pop();
            }
            let runs = smooth.iter().filter(|x| **x).count();
            let p = if runs == 0 {
                ploceus_kernel::polygon(&pts)
            } else {
                // A corner radius given to every point (`r:`) rounds only the corners between straight sides.
                let given: Vec<(ploceus_geom::Vec2, f64, bool)> = pts.iter().zip(&smooth).enumerate().map(|(i, (p, sm))| {
                    let n = pts.len();
                    let next_to_run = smooth[(i + 1) % n] || smooth[(i + n - 1) % n];
                    (p.0, if next_to_run && p.1 == r_all { 0.0 } else { p.1 }, *sm)
                }).collect();
                ploceus_kernel::polygon_smooth(&given)
            }
            .map_err(|m| {
                let fix = crate::expr::polygon_fix(&m);
                Fail::D(Diag::error("E0341", m, s).fix(fix))
            })?;
            let mut p = p;
            if !bows.is_empty() {
                p.outer.segs = crate::everyday::joined_arcs(std::mem::take(&mut p.outer.segs), &bows);
            }
            crate::everyday::name_segments(&mut p, &names);
            let mut desc = if runs == 0 { format!("polygon {} points", pts.len() - bows.iter().map(|b| b.1 - b.0 - 1).sum::<usize>()) } else { format!("polygon {} points ({runs} smooth)", pts.len()) };
            // A round on a sharp corner that is the outline's furthest point draws it in: the size
            // written there is no longer the part's.
            if runs == 0 && pts.iter().enumerate().any(|(i, q)| q.1 > 0.0 && !bows.iter().any(|b| (b.0..b.1).contains(&i))) {
                let on: Vec<ploceus_geom::Vec2> = p.outer.segs.iter().flat_map(|s| s.sample(24)).collect();
                let far = |of: &mut dyn Iterator<Item = ploceus_geom::Vec2>, d: (f64, f64)| of.map(|q| q.x * d.0 + q.y * d.1).fold(f64::NEG_INFINITY, f64::max);
                let less: Vec<String> = [((1.0, 0.0), "x"), ((-1.0, 0.0), "x"), ((0.0, 1.0), "y"), ((0.0, -1.0), "y")]
                    .into_iter()
                    .filter_map(|(d, n)| {
                        let (was, now) = (far(&mut pts.iter().enumerate().filter(|(i, _)| !bows.iter().any(|b| (b.0..b.1).contains(i))).map(|(_, q)| q.0), d), far(&mut on.iter().copied(), d));
                        let sign = d.0 + d.1;
                        // (A round size reached from a corner drawn at an odd one: it was put right already.)
                        let even = |v: f64| (v * 2.0 - (v * 2.0).round()).abs() < 0.1;
                        (was - now > 0.3 && !(even(now) && !even(was))).then(|| {
                            let r = |v: f64| trim((sign * v * 100.0).round() / 100.0);
                            format!("{n} {} and not the {} its sharp corner is drawn at; should it reach {}, draw that corner at about {}", r(now), r(was), r(was), r(2.0 * was - now))
                        })
                    })
                    .collect();
                if !less.is_empty() {
                    desc += &format!(" (in the outline's own x and y: rounded, it reaches {})", less.join(", "));
                }
            }
            // Where a named side runs: from its point to the next, which is not always the one meant.
            if (1..=6).contains(&names.len()) {
                let at = |q: ploceus_geom::Vec2| format!("({}, {})", trim((q.x * 100.0).round() / 100.0), trim((q.y * 100.0).round() / 100.0));
                let runs: Vec<String> = names
                    .iter()
                    .filter_map(|(k, n)| {
                        let s = p.outer.segs.iter().find(|s| s.role().split(crate::everyday::NAME_SEP).next() == Some(format!("side({k})").as_str()))?;
                        Some(format!("`{n}` {} to {}", at(s.start()), at(s.end())))
                    })
                    .collect();
                if !runs.is_empty() {
                    desc += &format!(" (side{} {})", if runs.len() == 1 { "" } else { "s" }, runs.join(", "));
                }
            }
            Shape { kind: ShapeKind::Prism(p), h, desc: format!("{desc}{}", h.map(|h| format!(" h{}", trim(h))).unwrap_or_default()), was: None }
        }
        "stroke" => {
            let w = positive(a.req_len("w", None)?, "width")?;
            let h = a.len("h", None)?.or(a.len("depth", None)?);
            let r = a.len("r", None)?.unwrap_or(0.0);
            let round = match a.take(Some("round"), None) {
                None => [false; 2],
                Some((Value::Bool(b), _)) => [b; 2],
                Some((Value::Words(w), _)) if matches!(w[..].first().map(String::as_str), Some("start" | "end")) && w.len() == 1 => [w[0] == "start", w[0] == "end"],
                Some((v, vs)) => return Err(Fail::D(Diag::error("E0323", format!("`round:` is true, false, start or end, got {}", v.describe()), vs).fix("`round: true` rounds both ends of the stroke, `round: end` the last alone, `round: start` the first; `r:` rounds its bends"))),
            };
            let items: Vec<(Value, Span)> = a.pos.drain(..).flatten().collect();
            a.finish(&["w", "h", "depth", "r", "round"])?;
            let (p, n) = crate::stroke::outline(items, w, r, round, s)?;
            Shape { kind: ShapeKind::Prism(p), h, desc: format!("stroke{} w{}{}", if n > 1 { format!(" {n} points") } else { String::new() }, trim(w), h.map(|h| format!(" h{}", trim(h))).unwrap_or_default()), was: None }
        }
        "revolve" => {
            let (v, sp) = a.take(None, Some(0)).ok_or_else(|| {
                Fail::D(Diag::error("E0320", "`revolve` needs an outline", s).fix("e.g. revolve(polygon([0, 0], [10, 0], [10, 20], [0, 20])): x is the radius, y the height"))
            })?;
            let angle = match a.take(Some("angle"), None) {
                None => std::f64::consts::TAU,
                Some((Value::Num(x, None), _)) => x.to_radians(),
                Some((Value::Num(x, Some(d)), _)) if d == Dim::ANGLE => x,
                Some((v, sp)) => return Err(err("E0323", format!("`angle` is an angle, got {}", v.describe()), sp)),
            };
            let start = match a.take(Some("start"), None) {
                None => 0.0,
                Some((Value::Num(x, None), _)) => x.to_radians(),
                Some((Value::Num(x, Some(d)), _)) if d == Dim::ANGLE => x,
                Some((v, sp)) => return Err(err("E0323", format!("`start` is an angle, got {}", v.describe()), sp)),
            };
            // `revolve(circle(d: 10) at [30, 0])`: a ring. The outline's middle, out from the axis
            // and up it.
            let at = match a.take(Some("at"), None) {
                None => None,
                Some((Value::List(xs), sp)) if xs.len() == 2 => match (as_len(&xs[0], sp), as_len(&xs[1], sp)) {
                    (Ok(x), Ok(y)) => Some((v2(x, y), sp)),
                    (Err(e), _) | (_, Err(e)) => return Err(e),
                },
                Some((v, sp)) => match crate::everyday::vector(&v) {
                    Some((c, _)) if c.y == 0.0 || c.z == 0.0 => Some((v2(c.x, c.y + c.z), sp)),
                    _ => return Err(Fail::D(Diag::error("E0323", format!("the outline of a `revolve` is placed by its distance from the axis and its height, got {}", v.describe()), sp).fix("`revolve(circle(d: 10) at [30, 0])`: a ring of 10 mm bar, its middle 30 mm from the axis"))),
                },
            };
            a.finish(&["angle", "start", "at"])?;
            let Value::Shape(sh) = v else {
                return Err(err("E0342", format!("`revolve` turns an outline like polygon(…), got {}", v.describe()), sp));
            };
            let ShapeKind::Prism(mut profile) = sh.kind else {
                return Err(err("E0342", "`revolve` turns an outline like polygon(…)", sp));
            };
            if let Some((at, _)) = at {
                for s in &mut profile.outer.segs {
                    *s = s.mapped(|p| p + at);
                }
            }
            if !profile.holes.is_empty() {
                return Err(err("E0342", "`revolve` turns an outline without holes", sp));
            }
            let deg = angle.to_degrees();
            Shape { kind: ShapeKind::Revolve { profile, angle, start }, h: None, desc: format!("revolve {}{}", sh.desc.split(" h").next().unwrap_or(""), if (deg - 360.0).abs() < 1e-9 { String::new() } else { format!(" {}°", trim(deg)) }), was: None }
        }
        "cone" => {
            let d1 = a.req_len("d1", Some(0))?;
            let d2 = a.req_len("d2", Some(1))?;
            let h = a.len("h", Some(2))?.or(a.len("depth", None)?);
            a.finish(&["d1", "d2", "h", "depth"])?;
            // One end may come to a point (diameter 0): a pointed tip.
            if d1 < 0.0 || d2 < 0.0 || (d1 == 0.0 && d2 == 0.0) {
                return Err(err("E0905", "a cone needs a positive diameter at one end at least (the other may be 0 for a point)", s));
            }
            Shape { kind: ShapeKind::Cone { r0: d1 / 2.0, r1: d2 / 2.0 }, h, desc: format!("cone d{}/{}{}", trim(d1), trim(d2), h.map(|h| format!(" h{}", trim(h))).unwrap_or_default()), was: None }
        }
        "sphere" => {
            let r = match (a.len("d", Some(0))?, a.len("r", None)?) {
                (Some(d), None) => d / 2.0,
                (None, Some(r)) => r,
                (Some(_), Some(_)) => return Err(err("E0322", "give `d` or `r`, not both", s)),
                (None, None) => return Err(Fail::D(Diag::error("E0320", "`sphere` needs a size", s).fix("e.g. sphere(d: 20)"))),
            };
            a.finish(&["d", "r"])?;
            Shape { kind: ShapeKind::Ball { r: positive(r, "radius")?, stretch: None }, h: None, desc: format!("sphere d{}", trim(2.0 * r)), was: None }
        }
        "ellipsoid" => {
            let (w, d, h) = (a.len("w", Some(0))?, a.len("d", Some(1))?, a.len("h", Some(2))?);
            a.finish(&["w", "d", "h"])?;
            let (Some(w), Some(d), Some(h)) = (w, d, h) else {
                return Err(Fail::D(Diag::error("E0320", "`ellipsoid` needs its three sizes, end to end", s).fix("`ellipsoid(80, 60, h: 40)`: 80 along the face, 60 up it, 40 out of it")));
            };
            let (w, d, h) = (positive(w, "width")?, positive(d, "depth")?, positive(h, "height")?);
            Shape { kind: ShapeKind::Ball { r: h / 2.0, stretch: Some((w / h, d / h)) }, h: None, desc: format!("ellipsoid {}x{}x{}", trim(w), trim(d), trim(h)), was: None }
        }
        "gear" => {
            let teeth = a.count("teeth", Some(0))?;
            let m = a.req_len("module", Some(1))?;
            let h = a.len("h", Some(2))?.or(a.len("depth", None)?);
            let pressure = match a.take(Some("pressure"), None) {
                None => 20f64.to_radians(),
                Some((Value::Num(v, d), _)) if d == Some(Dim::ANGLE) => v,
                Some((Value::Num(v, d), _)) if d.is_none_or(|d| d == Dim::NONE) => v.to_radians(),
                Some((v, vs)) => return Err(err("E0329", format!("`pressure` is an angle, got {}", v.describe()), vs)),
            };
            a.finish(&["teeth", "module", "h", "depth", "pressure"])?;
            let m = positive(m, "module")?;
            if !(pressure > 5f64.to_radians() && pressure < 35f64.to_radians()) {
                return Err(err("E0329", "`pressure` must be between 5 and 35 degrees (20 is standard)", s));
            }
            let profile = Profile::spur_gear(teeth, m, pressure).map_err(|e| Fail::D(Diag::error("E0329", e, s).fix("use more teeth or a smaller module")))?;
            Shape { kind: ShapeKind::Prism(profile), h, desc: format!("gear {} teeth m{}{}", teeth, trim(m), if (pressure.to_degrees() - 20.0).abs() > 1e-6 { format!(" pressure {} deg", trim(pressure.to_degrees())) } else { String::new() }), was: None }
        }
        "dome" => {
            let d = a.req_len("d", Some(0))?;
            let h = a.len("h", Some(1))?.or(a.len("depth", None)?).unwrap_or(d / 2.0);
            a.finish(&["d", "h", "depth"])?;
            let (d, h) = (positive(d, "diameter")?, positive(h, "height")?);
            Shape { kind: ShapeKind::Dome { a: d / 2.0, h }, h: Some(h), desc: format!("dome d{} h{}", trim(d), trim(h)), was: None }
        }
        "pocket" => {
            let inset = a.req_len("inset", None)?;
            let depth = a.len("depth", None)?;
            let r = a.len("r", None)?.unwrap_or(0.0);
            a.finish(&["inset", "depth", "r"])?;
            Shape { kind: ShapeKind::Pocket { inset, r: r.max(0.0) }, h: depth, desc: format!("pocket inset {}", trim(inset)), was: None }
        }
        _ => unreachable!(),
    })
}

impl crate::Ev {
    /// A sum refused because one side is a plain number where the other has a unit (E0319): which
    /// side, and the names in it that were written without a unit.
    fn unitless(&self, e: Fail, lhs: &Expr, rhs: &Expr, cur: Option<&PartModel>) -> Fail {
        let Fail::D(d) = e else { return e };
        if d.code != "E0319" || d.fix.is_some() || !d.message.contains("a plain number") {
            return Fail::D(d);
        }
        match self.plain_side(lhs, rhs, cur) {
            Some(fix) => Fail::D(d.fix(fix)),
            None => Fail::D(d),
        }
    }

    /// Of two sides that do not go together, the one that is a plain number, and the names in it
    /// that have no unit.
    fn plain_side(&self, lhs: &Expr, rhs: &Expr, cur: Option<&PartModel>) -> Option<String> {
        let num = |e: &Expr| match self.eval(e, cur, false) {
            Ok(Value::Num(_, d)) => Some(d),
            _ => None,
        };
        let plain = |e: &Expr| num(e).is_some_and(|d| d.is_none_or(|d| d.to_string() == "a plain number"));
        let side = [lhs, rhs].into_iter().find(|e| plain(e))?;
        fn names<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
            match &e.kind {
                ExprKind::Name(_) => out.push(e),
                ExprKind::Binary { lhs, rhs, .. } => {
                    names(lhs, out);
                    names(rhs, out);
                }
                ExprKind::Neg(x) => names(x, out),
                ExprKind::Call { args, .. } => args.iter().for_each(|a| names(&a.value, out)),
                _ => {}
            }
        }
        let mut all = Vec::new();
        names(side, &mut all);
        let mut bare: Vec<String> = all.into_iter().filter(|e| num(e) == Some(None)).map(|e| format!("`{}`", check_text(e))).collect();
        bare.dedup();
        let which = format!("`{}` comes out as a plain number", check_text(side));
        Some(if bare.is_empty() {
            format!("{which} (its units divide away): multiply it by a size, or by `1 mm`")
        } else {
            format!("{which}, as {} {} no unit: write it with one where it is defined (`let t = 1.5 mm`)", bare.join(", "), if bare.len() == 1 { "has" } else { "have" })
        })
    }
}

/// What to change for a polygon outline that cannot be made (E0341), by what went wrong.
pub(crate) fn polygon_fix(why: &str) -> &'static str {
    if why.contains("do not fit") {
        "write the radii it says fit, or move those points apart; where a param sets the side, `min(r, side / 2)` keeps a radius in step with it"
    } else if why.contains("are the same") {
        "two points land on the same place for these values: move one apart, or leave it out (a param that can shrink a side to 0 can start its range above 0)"
    } else if why.contains("next to a smooth run") {
        "a corner beside a `spline(…)` run takes no radius: list that point inside the run, without its radius, so the outline runs through it smoothly; or to keep the radius, end the run sooner, so that a straight side lies between the two (`spline(…, [x, y]), [x, y], [corner, r: 3]`)"
    } else if why.contains("crosses itself") {
        "for these values one side runs across another: move the points so the outline goes round once without crossing (work each point out from the params in order round the outline, so a long side cannot pass a short one)"
    } else {
        "give at least 3 points that go round once without crossing, with corner radii that fit their sides"
    }
}

/// A screw's hole, from the thread tables (`std/threads.weave`): ISO 273 medium clearance,
/// ISO 2306 tap drills, countersinks for ISO 10642 flat heads (90 degrees) and counterbores for
/// ISO 4762 socket heads.
fn screw_hole(words: &[String]) -> Option<(f64, String, Option<Head>)> {
    const KINDS: &[&str] = &["tap", "printed", "countersunk", "csk", "counterbore", "counterbored", "cbore", "clearance"];
    let size = words.first()?;
    if words.len() > 1 && !words[1..].iter().any(|w| KINDS.contains(&w.as_str())) {
        return None;
    }
    let t = crate::catalog::thread(size)?;
    let (clear, tap) = (t.clearance, t.tap);
    let has = |w: &str| words.iter().any(|x| x == w);
    if has("tap") {
        // Printed holes come out undersize: open tap holes by 0.1 mm.
        Some(if has("printed") { (tap + 0.1, format!(" ({size} tap, printed)"), None) } else { (tap, format!(" ({size} tap)"), None) })
    } else if has("countersunk") || has("csk") {
        let csk = t.csk?;
        Some((clear, format!(" ({size} countersunk, d{})", trim(csk)), Some(Head::Csk { r: csk / 2.0 })))
    } else if has("counterbore") || has("counterbored") || has("cbore") {
        let (cb, cbd) = t.cbore?;
        Some((clear, format!(" ({size} counterbore d{}x{})", trim(cb), trim(cbd)), Some(Head::Cbore { r: cb / 2.0, depth: cbd })))
    } else if has("clearance") || words.len() == 1 {
        Some((clear, format!(" ({size} clearance)"), None))
    } else {
        None
    }
}

/// The hole for a wood or chipboard screw of the catalogue: (diameter, digest note, head).
/// Through what it holds (`4x20 wood screw`, half a millimetre of play), with the cone its
/// head sinks into (`… countersunk`), or to drive it into (`… pilot`: its core).
fn wood_screw_hole(own: &[crate::catalog::Entry], words: &[String]) -> Option<(f64, String, Option<Head>)> {
    const KINDS: &[&str] = &["clearance", "countersunk", "csk", "pilot", "tap"];
    let plain: Vec<String> = words.iter().filter(|w| !KINDS.contains(&w.as_str())).cloned().collect();
    let it = crate::catalog::find(&plain, own).ok().filter(|it| it.entry.kind == "wood_screw")?;
    let has = |w: &str| words.iter().any(|x| x == w);
    let d = it.value("d")?;
    let size = format!("{} mm wood screw", trim(d));
    if has("pilot") || has("tap") {
        let core = it.value("core").unwrap_or(0.7 * d);
        return Some((core, format!(" ({size} pilot)"), None));
    }
    if has("countersunk") || has("csk") {
        // (A little wider than the head, so it sits below the face.)
        let csk = it.value("head_d")? + 0.6;
        return Some((d + 0.5, format!(" ({size} countersunk, d{})", trim(csk)), Some(Head::Csk { r: csk / 2.0 })));
    }
    Some((d + 0.5, format!(" ({size} clearance)"), None))
}

impl Ev {
    /// A `let` with an error of its own has no value, and every line that uses it fails for
    /// that alone: those go, and the cause says how many wait on it.
    pub(crate) fn only_the_cause(&mut self) {
        if self.valueless.is_empty() {
            return;
        }
        let dead = |d: &Diag, names: &[String]| {
            names.iter().position(|n| match d.code {
                "E0206" => d.message.starts_with(&format!("unknown name `{n}`")),
                "E0316" => d.message.starts_with(&format!("unknown shape or function `{n}`")),
                "E0323" => d.message.ends_with(&format!("got the words `{n}`")),
                _ => false,
            })
        };
        let names = std::mem::take(&mut self.valueless);
        let before = self.diags.len();
        let first = self.diags.iter().find(|d| dead(d, &names).is_some()).cloned();
        self.diags.retain(|d| dead(d, &names).is_none());
        // Values that need each other: each error is the other's, and one of them has to stay.
        if !self.diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error)
            && let Some(d) = first
        {
            let list: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
            self.diags.push(d.fix(format!("{} need each other, so none of them can be worked out: give one of them a value of its own", list.join(", "))));
        }
        let gone = before - self.diags.len();
        if gone > 0
            && let Some(first) = self.diags.iter_mut().filter(|d| d.severity == ploceus_lang::Severity::Error).min_by_key(|d| d.span.start)
        {
            first.message += &format!(" ({gone} more line{} wait{} on this)", if gone == 1 { "" } else { "s" }, if gone == 1 { "s" } else { "" });
        }
    }
}

/// Points of `row`, `grid` or `corners` with their middle at `center: {x: 10, y: 5}`.
fn moved_to(n: &str, points: Value, centre: Option<(Value, Span)>) -> R<Value> {
    let (fs, sp) = match centre {
        None => return Ok(points),
        Some((Value::Record(fs), sp)) => (fs, sp),
        Some((v, sp)) => {
            return Err(Fail::D(Diag::error("E0330", format!("`center:` is a point like {{x: 10, y: 5}}, got {}", v.describe()), sp).fix(format!("e.g. {n}(…, center: {{x: 10, y: 5}}): its middle at x 10, y 5"))));
        }
    };
    let mut at = Vec::new();
    for (k, v) in fs {
        match (k.as_str(), &v) {
            ("x" | "y" | "z", Value::Num(x, d)) if d.is_none_or(|d| d == Dim::LENGTH) => at.push((k, *x)),
            _ => return Err(Fail::D(Diag::error("E0330", format!("`center:` takes x, y and z lengths; `{k}` is {}", v.describe()), sp).fix(format!("e.g. {n}(…, center: {{x: 10, y: 5}})")))),
        }
    }
    Ok(Value::Extra(Box::new(crate::everyday::Extra::Moved { points, by: ploceus_geom::Vec3::ZERO, centre: at })))
}

/// What was given for a side's number: a number is told with its value, since only some will do.
fn odd_number(v: &Value) -> String {
    match v {
        Value::Num(x, None) => format!("{}: points are numbered from 1, in the order written (`ploceus build` lists a part's sides by number)", trim(*x)),
        v => v.describe(),
    }
}
