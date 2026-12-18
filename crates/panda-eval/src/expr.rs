//! Expressions: numbers with units, names, face selectors, shapes and helper functions.

use crate::value::{PartRef, Shape, ShapeKind, Value};
use crate::{CheckReport, Ev, Fail, ParamReport, PartModel};
use panda_geom::{v2, v3};
use panda_kernel::Profile;
use panda_lang::Diag;
use panda_lang::ast::{Arg, BinOp, Expr, ExprKind, Param};
use panda_lang::diag::{Span, suggest};
use panda_lang::units::{Dim, trim, unit};
use std::f64::consts::PI;

pub const SHAPES: &[&str] = &["box", "block", "plate", "rounded_box", "rounded_plate", "cylinder", "tube", "slot", "hole", "pocket"];
const FUNCS: &[&str] = &["size", "corners", "min", "max", "abs", "sqrt", "sin", "cos", "tan"];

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
                    self.diags.push(
                        Diag::error("E0401", format!("`{}` = {} is outside its range {}..{}", p.name.name, trim(*x), trim(a), trim(b)), p.value.span)
                            .fix(format!("use a value in {}..{}, or widen the range if this is intended", trim(a), trim(b))),
                    );
                }
            let _ = d;
        }
        let r = ParamReport { name: p.name.name.clone(), value: v.show(), source: p.source.clone() };
        self.vars.insert(p.name.name.clone(), v);
        Some(r)
    }

    pub fn check(&mut self, e: &Expr) -> CheckReport {
        let text = check_text(e);
        // Built-in checks on parts.
        if let ExprKind::Call { callee, args } = &e.kind
            && let ExprKind::Name(n) = &callee.kind {
                if let Some(r) = self.builtin_check(n, args) {
                    return CheckReport { text, pass: Some(r.0), detail: r.1 };
                }
                if !matches!(n.as_str(), "min" | "max" | "abs" | "sqrt") {
                    return CheckReport { text, pass: None, detail: format!("`{n}` is not evaluated yet") };
                }
            }
        if let ExprKind::Binary { lhs, .. } = &e.kind
            && let ExprKind::Call { callee, .. } = &lhs.kind
                && let ExprKind::Name(n) = &callee.kind
                    && !FUNCS.contains(&n.as_str()) {
                        return CheckReport { text, pass: None, detail: format!("`{n}` is not evaluated yet") };
                    }
        match self.eval(e, None, false) {
            Ok(Value::Bool(b)) => CheckReport { text, pass: Some(b), detail: String::new() },
            Ok(v) => CheckReport { text, pass: None, detail: format!("a check must be true/false, got {}", v.describe()) },
            Err(Fail::D(d)) => CheckReport { text, pass: None, detail: d.message },
            Err(Fail::Cascade(f)) => CheckReport { text, pass: None, detail: format!("depends on `{f}`, which failed") },
        }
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
                        let shells = p.body.as_ref().map_or(0, |b| b.shells.len());
                        (shells != 1).then(|| format!("{} has {shells} solids", p.name))
                    })
                    .collect();
                Some((bad.is_empty(), bad.join(", ")))
            }
            "fits_bed" => {
                let bed = args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == "bed"))?;
                let Ok(Value::Size(b)) = self.eval(&bed.value, None, false) else { return None };
                let mut worst = Vec::new();
                for p in &parts {
                    if let Some((lo, hi)) = p.body.as_ref().and_then(|b| b.bounds()) {
                        let d = hi - lo;
                        let fits = [d.x, d.y, d.z].iter().zip(b.iter().chain(std::iter::repeat(&f64::INFINITY))).all(|(x, l)| x <= l);
                        if !fits {
                            worst.push(format!("{} is {} x {} x {} mm", p.name, trim(d.x), trim(d.y), trim(d.z)));
                        }
                    }
                }
                Some((worst.is_empty(), worst.join(", ")))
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
                let (k, d) = unit(u).expect("lexer only accepts known units");
                Value::Num(value * k, Some(d))
            }
            ExprKind::Str(t) => Value::Str(t.clone()),
            ExprKind::Bool(b) => Value::Bool(*b),
            ExprKind::Words(w) => Value::Words(w.clone()),
            ExprKind::Name(n) => self.name(n, s, cur, arg)?,
            ExprKind::Neg(x) => match self.eval(x, cur, arg)? {
                Value::Num(v, d) => Value::Num(-v, d),
                Value::Dir(d) => Value::Dir(flip(&d)),
                v => return Err(err("E0301", format!("cannot negate {}", v.describe()), s)),
            },
            ExprKind::Binary { op, lhs, rhs } => {
                let (a, b) = (self.eval(lhs, cur, false)?, self.eval(rhs, cur, false)?);
                binary(*op, a, b, s)?
            }
            ExprKind::Record(fs) => {
                let mut out = Vec::new();
                for (k, x) in fs {
                    if !matches!(k.name.as_str(), "x" | "y" | "z") {
                        return Err(Fail::D(Diag::error("E0302", format!("unknown coordinate `{}`", k.name), k.span).fix("coordinates are x, y and z")));
                    }
                    out.push((k.name.clone(), self.eval(x, cur, false)?));
                }
                Value::Record(out)
            }
            ExprKind::List(xs) => Value::List(xs.iter().map(|x| self.eval(x, cur, false)).collect::<R<_>>()?),
            ExprKind::Range { .. } => {
                return Err(Fail::D(Diag::error("E0303", "a range lo..hi is only used in `param … in lo..hi`", s)));
            }
            ExprKind::Index { .. } => return Err(err("E0304", "indexing is not supported yet", s)),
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
                _ => return Err(err("E0305", "only named functions can be called", s)),
            },
        })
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
            if i < self.parts.len() {
                return Ok(Value::Part(i));
            }
            if cur.is_some_and(|c| c.name == n) {
                return Err(Fail::D(Diag::error("E0306", format!("part `{n}` refers to itself"), s).fix("name one of its features instead, e.g. `body.top`")));
            }
            return Err(Fail::D(Diag::error("E0306", format!("part `{n}` is defined further down"), s).fix(format!("move `part {n}` above this line"))));
        }
        match n {
            "x" | "y" | "z" => return Ok(Value::Dir(format!("+{n}"))),
            "pi" => return Ok(Value::Num(PI, Some(Dim::NONE))),
            _ => {}
        }
        if arg {
            return Ok(Value::Words(vec![n.to_string()]));
        }
        let mut cands: Vec<&str> = self.vars.keys().map(String::as_str).collect();
        if let Some(c) = cur {
            cands.extend(c.feats.iter().map(|f| f.name.as_str()));
        }
        let d = Diag::error("E0206", format!("unknown name `{n}`"), s);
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
        part.feats.iter().find(|f| f.name == name)
    }

    fn field(&self, b: Value, f: &str, s: Span, cur: Option<&PartModel>) -> R<Value> {
        Ok(match b {
            Value::Feature(pr, name) => match f {
                "center" => {
                    let fi = self.feat_info(pr, &name, cur).expect("feature exists");
                    Value::Point(fi.instances[0].centroid)
                }
                "edges" => return Err(unsupported_edges(s)),
                "corners" => return Err(err("E0307", format!("`{name}.corners` needs parentheses: `{name}.corners(inset: 2)`"), s)),
                _ => Value::Faces(pr, name, vec![f.to_string()]),
            },
            Value::Faces(_, name, roles) => {
                if f == "edges" {
                    return Err(unsupported_edges(s));
                }
                return Err(err("E0308", format!("face `{name}.{}` has no `.{f}`", roles.join(",")), s));
            }
            Value::Part(i) => {
                let p = &self.parts[i];
                if p.failed.iter().any(|x| x == f) {
                    return Err(Fail::Cascade(format!("{}.{f}", p.name)));
                }
                if p.feats.iter().any(|x| x.name == f) {
                    Value::Feature(PartRef::Other(i), f.to_string())
                } else {
                    let d = Diag::error("E0309", format!("part `{}` has no feature `{f}`", p.name), s);
                    return Err(Fail::D(match suggest(f, p.feats.iter().map(|x| x.name.as_str())) {
                        Some(x) => d.fix(format!("did you mean `{x}`?")),
                        None => d.fix(format!("its features are: {}", p.feats.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", "))),
                    }));
                }
            }
            Value::Point(p) if matches!(f, "x" | "y" | "z") => Value::Num([p.x, p.y, p.z][axis(f)], Some(Dim::LENGTH)),
            Value::Size(v) if matches!(f, "x" | "y" | "z") => {
                Value::Num(*v.get(axis(f)).ok_or_else(|| err("E0310", format!("this size has no {f}"), s))?, Some(Dim::LENGTH))
            }
            other => return Err(err("E0310", format!("{} has no `.{f}`", other.describe()), s)),
        })
    }

    fn method(&self, b: Value, m: &str, ms: Span, args: &[Arg], cur: Option<&PartModel>) -> R<Value> {
        let Value::Feature(pr, name) = b else {
            return Err(err("E0311", format!("{} has no `.{m}(…)`", b.describe()), ms));
        };
        match m {
            "side" | "end" | "corner" => {
                let mut roles = Vec::new();
                for a in args {
                    match self.eval(&a.value, cur, false)? {
                        Value::Dir(d) => roles.push(format!("{m}({d})")),
                        v => return Err(err("E0312", format!("`{m}(…)` takes directions like +x or -y, got {}", v.describe()), a.value.span)),
                    }
                }
                Ok(Value::Faces(pr, name, roles))
            }
            "corners" => {
                let mut a = self.args("corners", args, ms, cur)?;
                let inset = a.len("inset", None)?.unwrap_or(0.0);
                a.finish(&["inset"])?;
                let fi = self.feat_info(pr, &name, cur).expect("feature exists");
                let mut pts = Vec::new();
                for inst in &fi.instances {
                    // The footprint the feature was built on: its floor or bottom face.
                    let fp = inst.faces.iter().find(|(r, p)| (r == "floor" || r == "bottom") && p.is_some()).and_then(|x| x.1);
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

    fn call(&self, n: &str, ns: Span, args: &[Arg], s: Span, cur: Option<&PartModel>) -> R<Value> {
        let mut a = self.args(n, args, s, cur)?;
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
                a.finish(&["w", "d"])?;
                let (x, y) = (w / 2.0, d / 2.0);
                Value::LocalPoints(vec![v2(-x, -y), v2(x, -y), v2(x, y), v2(-x, y)])
            }
            // Rows and grids of points centred on the face, in the face's directions.
            "row" | "grid" => {
                let grid = n == "grid";
                let nx = a.count(if grid { "nx" } else { "n" }, Some(0))?;
                let ny = if grid { a.count("ny", Some(1))? } else { 1 };
                let px = a.req_len(if grid { "px" } else { "pitch" }, Some(if grid { 2 } else { 1 }))?;
                let py = if grid { a.len("py", Some(3))?.unwrap_or(px) } else { 0.0 };
                a.finish(if grid { &["nx", "ny", "px", "py"] } else { &["n", "pitch"] })?;
                let mut pts = Vec::new();
                for j in 0..ny {
                    for i in 0..nx {
                        pts.push(v2((i as f64 - (nx - 1) as f64 / 2.0) * px, (j as f64 - (ny - 1) as f64 / 2.0) * py));
                    }
                }
                Value::LocalPoints(pts)
            }
            "min" | "max" => {
                let mut best: Option<(f64, Option<Dim>)> = None;
                for (v, sp) in a.pos.drain(..).flatten() {
                    let Value::Num(x, d) = v else { return Err(err("E0314", format!("`{n}` takes numbers, got {}", v.describe()), sp)) };
                    if best.is_none_or(|(b, _)| if n == "min" { x < b } else { x > b }) {
                        best = Some((x, d));
                    }
                }
                let (x, d) = best.ok_or_else(|| err("E0314", format!("`{n}` needs at least one value"), s))?;
                Value::Num(x, d)
            }
            "abs" | "sqrt" | "sin" | "cos" | "tan" => {
                let (v, sp) = a.take(None, Some(0)).ok_or_else(|| err("E0314", format!("`{n}` needs a value"), s))?;
                a.finish(&[])?;
                let Value::Num(x, d) = v else { return Err(err("E0314", format!("`{n}` takes a number"), sp)) };
                match n {
                    "abs" => Value::Num(x.abs(), d),
                    "sqrt" => {
                        if x < 0.0 {
                            return Err(err("E0315", "square root of a negative number", sp));
                        }
                        Value::Num(x.sqrt(), d.map(|d| Dim { length: d.length / 2, angle: d.angle / 2 }))
                    }
                    _ => {
                        let rad = if d.is_none() { x.to_radians() } else { x };
                        let r = match n {
                            "sin" => rad.sin(),
                            "cos" => rad.cos(),
                            _ => rad.tan(),
                        };
                        Value::Num(r, Some(Dim::NONE))
                    }
                }
            }
            _ if SHAPES.contains(&n) => Value::Shape(Box::new(shape(n, &mut a, s)?)),
            _ => {
                let mut cands: Vec<&str> = SHAPES.to_vec();
                cands.extend(FUNCS);
                let d = Diag::error("E0316", format!("unknown shape or function `{n}`"), ns);
                return Err(Fail::D(match suggest(n, cands) {
                    Some(x) => d.fix(format!("did you mean `{x}`?")),
                    None => d.fix(format!("shapes available now: {}", SHAPES.join(", "))),
                }));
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

fn unsupported_edges(s: Span) -> Fail {
    Fail::D(
        Diag::warning("E0902", "edge selection is not available yet", s)
            .fix("fillets and chamfers arrive with kernel stage K2; remove this line for now"),
    )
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

fn check_text(e: &Expr) -> String {
    render(e)
}

pub(crate) fn render(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Num { value, unit } => format!("{}{}", trim(*value), unit.as_ref().map(|u| format!(" {u}")).unwrap_or_default()),
        // Bare x, y, z are directions; `+x` parses to `x`, so put the sign back.
        ExprKind::Name(n) if matches!(n.as_str(), "x" | "y" | "z") => format!("+{n}"),
        ExprKind::Name(n) => n.clone(),
        ExprKind::Str(s) => format!("\"{s}\""),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Field { base, field } => format!("{}.{}", render(base), field.name),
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
        ExprKind::Binary { op, lhs, rhs } => format!("{} {} {}", render(lhs), op.symbol(), render(rhs)),
        ExprKind::Neg(x) => format!("-{}", render(x)),
        ExprKind::Words(w) => w.join(" "),
        _ => "…".into(),
    }
}

fn binary(op: BinOp, a: Value, b: Value, s: Span) -> R<Value> {
    use BinOp::*;
    match (a, b) {
        (Value::Num(x, dx), Value::Num(y, dy)) => match op {
            Add | Sub | Lt | Le | Gt | Ge | Eq | Ne => {
                let (x, y, d) = unify(x, dx, y, dy, op, s)?;
                Ok(match op {
                    Add => Value::Num(x + y, d),
                    Sub => Value::Num(x - y, d),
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
        (Value::Faces(_, n, r), Value::Num(..)) | (Value::Num(..), Value::Faces(_, n, r)) => Err(Fail::D(
            Diag::error("E0318", format!("offsets from a face (`{n}.{} + …`) are not supported yet", r.join(",")), s)
                .fix("compute the height from parameters instead"),
        )),
        (a, b) => Err(err("E0318", format!("cannot use `{}` on {} and {}", op.symbol(), a.describe(), b.describe()), s)),
    }
}

/// Bring two numbers to a common dimension for + - and comparisons. A bare number takes the
/// other side's unit (degrees for angles).
fn unify(x: f64, dx: Option<Dim>, y: f64, dy: Option<Dim>, op: BinOp, s: Span) -> R<(f64, f64, Option<Dim>)> {
    let bare = |v: f64, d: Dim| if d == Dim::ANGLE { v.to_radians() } else { v };
    match (dx, dy) {
        (None, None) => Ok((x, y, None)),
        (Some(d), None) => Ok((x, bare(y, d), Some(d))),
        (None, Some(d)) => Ok((bare(x, d), y, Some(d))),
        (Some(a), Some(b)) if a == b => Ok((x, y, Some(a))),
        (Some(a), Some(b)) => Err(err("E0319", format!("cannot use `{}` on {a} and {b}", op.symbol()), s)),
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
    pub fn take(&mut self, name: Option<&str>, pos: Option<usize>) -> Option<(Value, Span)> {
        if let Some(n) = name
            && let Some(slot) = self.named.iter_mut().find(|x| x.as_ref().is_some_and(|x| x.0 == n)) {
                let (_, v, s, _) = slot.take().unwrap();
                return Some((v, s));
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
                    Err(err("E0328", format!("`{name}` must be a whole number of at least 1 (got {})", trim(v)), s))
                }
            }
            Some((v, s)) => Err(err("E0328", format!("`{name}` is a count, got {}", v.describe()), s)),
            None => Err(Fail::D(Diag::error("E0320", format!("`{f}` needs `{name}`"), self.span).fix(format!("e.g. {f}(6, 20) for 6 points 20 mm apart")))),
        }
    }
    fn len_pos(&mut self, i: usize) -> R<f64> {
        let (v, s) = self.pos[i].take().unwrap();
        as_len(&v, s)
    }
    fn check_names(&self, allowed: &[&str]) -> R<()> {
        for (n, _, _, ns) in self.named.iter().flatten() {
            if !allowed.contains(&n.as_str()) {
                let d = Diag::error("E0321", format!("`{}` has no argument `{n}`", self.f), *ns);
                // Long forms models tend to write, mapped to the short names the language uses.
                const ALIASES: &[(&str, &str)] = &[
                    ("dia", "d"), ("diameter", "d"), ("radius", "r"), ("height", "h"),
                    ("thickness", "t"), ("thick", "t"), ("width", "w"), ("length", "l"), ("len", "l"),
                    ("outer", "od"), ("inner", "id"),
                ];
                let alias = ALIASES.iter().find(|(a, t)| a == n && allowed.contains(t)).map(|x| x.1);
                return Err(Fail::D(match alias.or_else(|| suggest(n, allowed.iter().copied())) {
                    Some(x) => d.fix(format!("did you mean `{x}:`?")),
                    None => d.fix(format!("`{}` takes {}", self.f, allowed.join(", "))),
                }));
            }
        }
        Ok(())
    }

    /// Report arguments nobody used.
    pub fn finish(&mut self, allowed: &[&str]) -> R<()> {
        if let Some((n, _, _, ns)) = self.named.drain(..).flatten().next() {
            let d = Diag::error("E0321", format!("`{}` has no argument `{n}`", self.f), ns);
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

fn shape(n: &str, a: &mut Args, s: Span) -> R<Shape> {
    // Misspelt argument names explain most "missing argument" errors: report them first.
    let allowed: &[&str] = match n {
        "box" | "block" => &["w", "d", "h"],
        "plate" => &["w", "d", "t"],
        "rounded_box" => &["w", "d", "h", "r"],
        "rounded_plate" => &["w", "d", "t", "r"],
        "cylinder" => &["d", "r", "h"],
        "tube" => &["od", "id", "wall", "h"],
        "slot" => &["l", "w", "h", "depth"],
        "hole" => &["d", "depth"],
        "pocket" => &["inset", "depth", "r"],
        _ => &[],
    };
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
        if x > 0.0 { Ok(x) } else { Err(err("E0324", format!("{what} must be positive (got {} mm)", trim(x)), s)) }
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
        "box" | "block" => {
            let (w, d, h3) = dims2(a)?;
            let h = a.len("h", Some(2))?.or(h3);
            a.finish(&["w", "d", "h"])?;
            Shape { kind: ShapeKind::Prism(Profile::rect(positive(w, "width")?, positive(d, "depth")?)), h, desc: format!("{n} {}x{}{}", trim(w), trim(d), h.map(|h| format!("x{}", trim(h))).unwrap_or_default()) }
        }
        "plate" => {
            let (w, d, _) = dims2(a)?;
            let t = a.req_len("t", None)?;
            a.finish(&["w", "d", "t"])?;
            Shape { kind: ShapeKind::Prism(Profile::rect(positive(w, "width")?, positive(d, "depth")?)), h: Some(t), desc: format!("plate {}x{}x{}", trim(w), trim(d), trim(t)) }
        }
        "rounded_box" | "rounded_plate" => {
            let (w, d, h3) = dims2(a)?;
            let h = if n == "rounded_plate" { Some(a.req_len("t", None)?) } else { a.len("h", Some(2))?.or(h3) };
            let r = a.len("r", None)?.unwrap_or(0.0);
            a.finish(&["w", "d", if n == "rounded_plate" { "t" } else { "h" }, "r"])?;
            if r * 2.0 > w.min(d) + 1e-9 {
                return Err(Fail::D(Diag::error("E0325", format!("corner radius {} is more than half the smaller side ({})", trim(r), trim(w.min(d))), s).fix(format!("use r <= {}", trim(w.min(d) / 2.0)))));
            }
            Shape { kind: ShapeKind::Prism(Profile::rounded_rect(w, d, r)), h, desc: format!("{n} {}x{}{} r{}", trim(w), trim(d), h.map(|h| format!("x{}", trim(h))).unwrap_or_default(), trim(r)) }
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
            Shape { kind: ShapeKind::Prism(Profile::circle(positive(r, "radius")?, "side")), h, desc: format!("cylinder d{}{}", trim(2.0 * r), h.map(|h| format!(" h{}", trim(h))).unwrap_or_default()) }
        }
        "tube" => {
            let od = a.req_len("od", Some(0))?;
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
            let p = Profile::circle(od / 2.0, "outside").with_hole(panda_kernel::profile::circle_loop(v2(0.0, 0.0), id / 2.0, "bore"));
            Shape { kind: ShapeKind::Prism(p), h, desc: format!("tube d{}/{}", trim(od), trim(id)) }
        }
        "slot" => {
            let l = a.req_len("l", Some(0))?;
            let w = a.req_len("w", Some(1))?;
            let h = a.len("h", Some(2))?.or(a.len("depth", None)?);
            a.finish(&["l", "w", "h", "depth"])?;
            if w > l {
                return Err(Fail::D(Diag::error("E0325", format!("slot width {} is more than its length {}", trim(w), trim(l)), s).fix("write slot(length, width)")));
            }
            Shape { kind: ShapeKind::Prism(Profile::slot(positive(l, "length")?, positive(w, "width")?)), h, desc: format!("slot {}x{}", trim(l), trim(w)) }
        }
        "hole" => {
            let mut note = String::new();
            let d = if let Some(d) = a.len("d", None)? {
                d
            } else if let Some((Value::Words(w), ws)) = a.take(None, Some(0)) {
                let (d, n) = screw_hole(&w).ok_or_else(|| {
                    Fail::D(Diag::error("E0327", format!("unknown hole spec `{}`", w.join(" ")), ws).fix("use e.g. `M3 clearance`, `M3 tap`, or give `d: 3.4`"))
                })?;
                note = n;
                d
            } else {
                return Err(Fail::D(Diag::error("E0320", "`hole` needs a diameter", s).fix("e.g. hole(d: 3.4, depth: 6) or hole(M3 clearance, depth: 6)")));
            };
            let depth = a.len("depth", None)?;
            a.finish(&["d", "depth"])?;
            Shape { kind: ShapeKind::Prism(Profile::circle(positive(d, "diameter")? / 2.0, "bore")), h: depth, desc: format!("hole d{}{note}", trim(d)) }
        }
        "pocket" => {
            let inset = a.req_len("inset", None)?;
            let depth = a.len("depth", None)?;
            let r = a.len("r", None)?.unwrap_or(0.0);
            a.finish(&["inset", "depth", "r"])?;
            Shape { kind: ShapeKind::Pocket { inset, r: r.max(0.0) }, h: depth, desc: format!("pocket inset {}", trim(inset)) }
        }
        _ => unreachable!(),
    })
}

/// ISO 273 medium clearance and ISO 2306 tap-drill diameters.
fn screw_hole(words: &[String]) -> Option<(f64, String)> {
    const TABLE: &[(&str, f64, f64)] = &[("M2", 2.4, 1.6), ("M3", 3.4, 2.5), ("M4", 4.5, 3.3), ("M5", 5.5, 4.2), ("M6", 6.6, 5.0), ("M8", 9.0, 6.8), ("M10", 11.0, 8.5)];
    let size = words.first()?;
    let &(_, clear, tap) = TABLE.iter().find(|(n, _, _)| n == size)?;
    let has = |w: &str| words.iter().any(|x| x == w);
    if has("tap") {
        // Printed holes come out undersize: open tap holes by 0.1 mm.
        Some(if has("printed") { (tap + 0.1, format!(" ({size} tap, printed)")) } else { (tap, format!(" ({size} tap)")) })
    } else if has("clearance") || words.len() == 1 || has("countersunk") {
        let cs = if has("countersunk") { ", countersink not modelled yet" } else { "" };
        Some((clear, format!(" ({size} clearance{cs})")))
    } else {
        None
    }
}
