//! Expressions ([`ploceus_parts::expr`]), and the lines that check something: what was asked,
//! measured and compared.

pub use ploceus_parts::expr::*;
use crate::checks::{Measures, Moves, Weighs};
use crate::value::Value;
use crate::{CheckReport, Ev, Fail, PLUG_ROUND, PartModel};
use ploceus_lang::Diag;
use ploceus_lang::ast::{Arg, BinOp, Expr, ExprKind};
use ploceus_lang::diag::Span;
use ploceus_lang::units::{Dim, trim};

/// A design's `check` lines, answered.
pub trait Checking {
    /// `check`, taken from the rebuild cache when nothing it reads has changed. `written`: its
    /// text.
    fn check_kept(&mut self, e: &Expr, written: &str) -> CheckReport;
    /// Whether `check_kept` would take it from the cache.
    fn check_known(&self, _: &Expr, written: &str) -> bool;
    /// What a check starts from: its text and what is around it.
    fn check_key(&self, written: &str) -> Option<crate::reads::Key>;
    fn check(&mut self, e: &Expr) -> CheckReport;
    /// A check that works with several measures, each put in as the number it came to.
    fn check_sum(&self, text: String, op: BinOp, lhs: &Expr, rhs: &Expr, span: Span) -> CheckReport;
    /// `e` with each measure in it as its number; what each came to goes in `each`.
    fn with_measures(&self, e: &Expr, each: &mut Vec<String>) -> Result<Expr, String>;
    /// `check plugs_in(phone.usb)`: a plug and its cable can reach that `port`.
    fn check_plugs_in(&self, args: &[Arg]) -> Result<(bool, String), String>;
    fn builtin_check(&mut self, name: &str, args: &[Arg]) -> Option<(bool, String)>;
}

impl Checking for Ev {
    fn check_kept(&mut self, e: &Expr, written: &str) -> CheckReport {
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

    fn check_known(&self, _: &Expr, written: &str) -> bool {
        self.check_key(written).is_some_and(|k| crate::cache::find(k, self).is_some())
    }

    fn check_key(&self, written: &str) -> Option<crate::reads::Key> {
        let around = self.around?;
        let mut h = crate::reads::Fp::new("check");
        h.key(around).str(written).debug(&crate::printing::loads()).debug(&self.held_loads).debug(&self.screwed);
        let mut endless: Vec<_> = self.endless.iter().collect();
        endless.sort();
        Some(h.debug(&endless).end())
    }

    fn check(&mut self, e: &Expr) -> CheckReport {
        let text = check_text(e);
        // Structural checks wait for the loads, read after every part is built (`sim`).
        if crate::simulated::is_sim_check(e) {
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
        if let Some(r) = crate::simulated::defer(&text, e) {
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
                    // then it is a warning, so it is not passed over.
                    let detail = match seen {
                        Some(ExprKind::Str(t)) if t.split_whitespace().count() >= 6 => "observation recorded, visual match unverified".into(),
                        _ => {
                            self.diags.push(
                                Diag::warning("W0553", "this look has not been judged: nothing says what the pictures show against it", e.span)
                                    .fix("render, look at each view, and write what it shows as `seen:` (`check looks(\"…\", seen: \"front: …; side: …\")`), the plain shapes you see, not the goal again. Where they fall short of the goal, change the design first"),
                            );
                            "judge it in the picture: write what each view shows as `seen:`".into()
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
                if !matches!(n.as_str(), "min" | "max" | "abs" | "round_down" | "round_up" | "sqrt") {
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
                if dim == Dim::VOLUME && n != "volume" && let Value::Num(x, None) = &r && *x < 1000.0 {
                    no_unit = format!("; {0} has no unit and is taken as {0} mm³: `{0} ml` is a thousand times that", trim(*x));
                }
                let v = match &r {
                    Value::Num(r, _) if (v - r).abs() <= (r.abs() * 1e-4).min(1e-4) => *r,
                    _ => v,
                };
                binary(*op, Value::Num(v, Some(dim)), r, e.span)
            });
            return match judged {
                Ok(Value::Bool(b)) => CheckReport { text, pass: Some(b), detail: shown + &no_unit, look: None },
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

    fn check_plugs_in(&self, args: &[Arg]) -> Result<(bool, String), String> {
        let first = args.iter().find(|a| a.name.is_none()).ok_or("`plugs_in` needs a port: `plugs_in(phone.usb)`")?;
        let (pm, feat) = self.measure_target(&first.value)?;
        let Some(feat) = feat else {
            return Err(format!("give the socket a plug goes into, a `port` on `{p}`: `usb = cut port(9, 3.2) on <its face>` in `{p}`, then `plugs_in({p}.usb)`", p = pm.name));
        };
        let (n, hits, out) = self.plug_blocked(pm, &feat).ok_or_else(|| {
            format!("`{p}.{feat}` is not a `port`: write the socket as one where it really is, `{feat} = cut port(9, 3.2) on <its face>` in `{p}`, so the build knows a plug goes in there", p = pm.name)
        })?;
        if hits.is_empty() {
            return Ok((true, format!("a plug and its cable have room in front of it ({PLUG_ROUND} mm round, {out} mm straight out){}", if n > 1 { format!(", all {n}") } else { String::new() })));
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
                for p in &parts {
                    if let Some((lo, hi)) = p.body.as_ref().and_then(|b| b.bounds()) {
                        let d = hi - lo;
                        // As it stands, or turned a quarter turn on the bed.
                        // As it lies on the bed: `print: -y` stands it on its -y side.
                        let side = crate::printing::side_for(p, &crate::printing::loads(), None).0;
                        let pose = crate::printer::pose_of(p, &side);
                        if !crate::printer::lies_on(p, &side, &bed) {
                            let other = ["-z", "-y", "-x"].into_iter().filter(|s| *s != side).find(|s| crate::printer::lies_on(p, s, &bed)).map_or(String::new(), |s| format!("; it fits on its {s} side, `print: {s}` on the part"));
                            let how = if side == "-z" { String::new() } else { format!(" ({} x {} x {} mm with its {side} side down)", trim(pose[0]), trim(pose[1]), trim(pose[2])) };
                            worst.push(format!("{} is {} x {} x {} mm{how}{other}", p.name, trim(d.x), trim(d.y), trim(d.z)));
                        }
                    }
                }
                let mut detail = worst.join(", ");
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
}

/// Why a limit does not go with what is measured.
/// The measures a check can add, subtract and compare with each other.
pub const IN_SUMS: &[&str] = &["top", "bottom", "width", "depth", "height", "gap", "clearance", "min_wall", "volume", "mass"];

/// (`clearance(slide)`, one fit class, is the printing value; `clearance(a, b)` measures.)
pub fn is_measure(n: &str, args: &[Arg]) -> bool {
    crate::checks::MEASURES.contains(&n) && !(n == "clearance" && args.len() == 1)
}

/// Whether there is a measure in `e`.
pub fn measured(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Binary { lhs, rhs, .. } => measured(lhs) || measured(rhs),
        ExprKind::Neg(x) => measured(x),
        ExprKind::Call { callee, args } => matches!(&callee.kind, ExprKind::Name(n) if is_measure(n, args)) || args.iter().any(|a| measured(&a.value)),
        _ => false,
    }
}

/// Whether `e` works with a measure, not only is one.
pub fn sums(e: &Expr) -> bool {
    measured(e) && !matches!(&e.kind, ExprKind::Call { callee, args } if matches!(&callee.kind, ExprKind::Name(n) if is_measure(n, args)))
}

pub fn unread_limit(ev: &crate::Ev, limit: &Expr, dim: Dim) -> String {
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
pub fn other_limit(dim: Dim, limit: &Value) -> String {
    format!("compare it with {dim}, not {}", limit.describe())
}
