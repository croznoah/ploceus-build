//! Static checks before anything is built: every name resolves, nothing is defined twice,
//! features only refer to things defined before them. Unknown names get a "did you mean".

use crate::ast::*;
use crate::diag::{Diag, Span, suggest};
use std::collections::HashMap;

/// Names the language provides (functions, directions, words usable as values).
pub const BUILTINS: &[&str] = &[
    // shapes
    "box", "block", "plate", "cylinder", "tube", "rounded_box", "rounded_plate", "slot", "pocket", "hole",
    // values and helpers
    "size", "corners", "grid", "row", "circle", "min", "max", "abs", "sqrt", "sin", "cos", "tan", "pi",
    // edge sets: `fillet outside 1.5`
    "outside",
    // directions
    "x", "y", "z",
];

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Part,
    Component,
}

pub fn resolve(file: &File) -> Vec<Diag> {
    let mut diags = Vec::new();
    let mut globals: HashMap<String, (Kind, Span)> = HashMap::new();
    // Parts and components may be referenced from anywhere (assemblies, checks, other parts' faces),
    // values only after they are defined.
    for item in &file.items {
        let (name, kind) = match item {
            Item::Part(p) => (&p.name, Kind::Part),
            Item::Component(c) => (&c.name, Kind::Component),
            _ => continue,
        };
        if let Some((_, prev)) = globals.insert(name.name.clone(), (kind, name.span)) {
            let _ = prev;
            diags.push(Diag::error("E0201", format!("`{}` is defined twice", name.name), name.span).fix("rename one of them"));
        }
    }
    let mut values: HashMap<String, Span> = HashMap::new();
    for item in &file.items {
        match item {
            Item::Param(p) => {
                check_expr(&p.value, &values, &globals, &mut diags, None);
                if let Some((lo, hi)) = &p.range {
                    check_expr(lo, &values, &globals, &mut diags, None);
                    check_expr(hi, &values, &globals, &mut diags, None);
                }
                define(&mut values, &globals, &p.name, &mut diags);
            }
            Item::Let { name, value, .. } => {
                check_expr(value, &values, &globals, &mut diags, None);
                define(&mut values, &globals, name, &mut diags);
            }
            Item::Part(p) => check_features(&p.features, &values, &globals, &mut diags, &[]),
            Item::Component(c) => {
                let params: Vec<&str> = c.params.iter().map(|(n, _)| n.name.as_str()).collect();
                check_features(&c.features, &values, &globals, &mut diags, &params);
            }
            Item::Check { expr, .. } | Item::Require { expr, .. } => check_expr(expr, &values, &globals, &mut diags, None),
            Item::Assembly { lines, .. } => {
                for l in lines {
                    if !matches!(globals.get(&l.subject.name), Some((Kind::Part, _))) {
                        diags.push(unknown(&l.subject.name, l.subject.span, globals.iter().filter(|g| g.1.0 == Kind::Part).map(|g| g.0.as_str())));
                    }
                    for c in &l.clauses {
                        if let Some(v) = &c.value {
                            check_expr(v, &values, &globals, &mut diags, None);
                        }
                    }
                }
            }
            Item::Hardware { clauses, .. } => {
                for c in clauses {
                    if let Some(v) = &c.value {
                        check_expr(v, &values, &globals, &mut diags, None);
                    }
                }
            }
            // Names inside a sketch are its own points: checked when it is solved.
            Item::Sketch { name, .. } => define(&mut values, &globals, name, &mut diags),
            Item::Design { .. } | Item::Use { .. } => {}
        }
    }
    diags
}

fn define(values: &mut HashMap<String, Span>, globals: &HashMap<String, (Kind, Span)>, name: &Ident, diags: &mut Vec<Diag>) {
    if values.contains_key(&name.name) || globals.contains_key(&name.name) {
        diags.push(Diag::error("E0201", format!("`{}` is defined twice", name.name), name.span).fix("rename one of them"));
    } else if BUILTINS.contains(&name.name.as_str()) {
        diags.push(
            Diag::error("E0202", format!("`{}` is a built-in name", name.name), name.span)
                .fix(format!("choose another name, e.g. `{}_size`", name.name)),
        );
    } else {
        values.insert(name.name.clone(), name.span);
    }
}

fn check_features(
    features: &[Feature],
    values: &HashMap<String, Span>,
    globals: &HashMap<String, (Kind, Span)>,
    diags: &mut Vec<Diag>,
    extra: &[&str],
) {
    let mut local: Vec<String> = extra.iter().map(|s| s.to_string()).collect();
    for (i, f) in features.iter().enumerate() {
        let scope = Some(local.as_slice());
        match &f.op {
            FeatureOp::Shape { mode, shape, clauses } => {
                if i == 0 && *mode != Mode::Base {
                    diags.push(
                        Diag::error("E0203", "the first feature of a part creates its body; it cannot add or cut", f.span)
                            .fix("remove `add`/`cut` from the first feature"),
                    );
                }
                if i > 0 && *mode == Mode::Base {
                    diags.push(
                        Diag::error("E0204", format!("`{}` must say how it changes the body", f.name.name), f.name.span)
                            .fix(format!("write `{} = add …`, `cut …` or `intersect …`", f.name.name)),
                    );
                }
                check_expr(shape, values, globals, diags, scope);
                for c in clauses {
                    let wall = c.kw.name == "through" && c.value.as_ref().is_some_and(|v| v.kind == ExprKind::Name("wall".into()));
                    if let (Some(v), false) = (&c.value, wall) {
                        check_expr(v, values, globals, diags, scope);
                    }
                }
            }
            FeatureOp::Dress { edges, size, clauses, .. } => {
                check_expr(edges, values, globals, diags, scope);
                check_expr(size, values, globals, diags, scope);
                for c in clauses {
                    if let Some(v) = &c.value {
                        check_expr(v, values, globals, diags, scope);
                    }
                }
            }
        }
        if local.contains(&f.name.name) {
            diags.push(Diag::error("E0201", format!("feature `{}` is defined twice in this part", f.name.name), f.name.span).fix("rename one"));
        } else if values.contains_key(&f.name.name) {
            diags.push(
                Diag::error("E0205", format!("feature `{}` has the same name as a parameter", f.name.name), f.name.span)
                    .fix("rename the feature"),
            );
        }
        local.push(f.name.name.clone());
    }
}

fn check_expr(
    e: &Expr,
    values: &HashMap<String, Span>,
    globals: &HashMap<String, (Kind, Span)>,
    diags: &mut Vec<Diag>,
    features: Option<&[String]>,
) {
    let rec = |x: &Expr, d: &mut Vec<Diag>| check_expr(x, values, globals, d, features);
    match &e.kind {
        ExprKind::Name(n) => {
            let known = values.contains_key(n)
                || globals.contains_key(n)
                || BUILTINS.contains(&n.as_str())
                || features.is_some_and(|f| f.iter().any(|x| x == n));
            if !known {
                let mut cands: Vec<&str> = values.keys().map(String::as_str).collect();
                cands.extend(globals.keys().map(String::as_str));
                cands.extend(BUILTINS.iter().copied());
                if let Some(f) = features {
                    cands.extend(f.iter().map(String::as_str));
                }
                diags.push(unknown(n, e.span, cands.into_iter()));
            }
        }
        // Fields are resolved against geometry when the model is built.
        ExprKind::Field { base, .. } => rec(base, diags),
        ExprKind::Call { callee, args } => {
            // Calls of names are functions/shapes: unknown callees are reported by the evaluator,
            // which knows every shape's arguments.
            if !matches!(callee.kind, ExprKind::Name(_)) {
                rec(callee, diags);
            }
            for a in args {
                // A lone word in an argument may be an option of the shape (`ends: pointed`, `M3`):
                // the evaluator checks it against the shape's signature, with suggestions.
                if matches!(a.value.kind, ExprKind::Name(_)) {
                    continue;
                }
                rec(&a.value, diags);
            }
        }
        ExprKind::Index { base, index } => {
            rec(base, diags);
            rec(index, diags);
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            rec(lhs, diags);
            rec(rhs, diags);
        }
        ExprKind::Range { lo, hi } => {
            rec(lo, diags);
            rec(hi, diags);
        }
        ExprKind::Neg(x) => rec(x, diags),
        ExprKind::Record(fs) => fs.iter().for_each(|(_, x)| rec(x, diags)),
        ExprKind::List(xs) => xs.iter().for_each(|x| rec(x, diags)),
        // Words name specifications (`M3 countersunk`), checked where they are used.
        ExprKind::Num { .. } | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Words(_) => {}
    }
}

fn unknown<'a>(name: &str, span: Span, cands: impl Iterator<Item = &'a str>) -> Diag {
    let d = Diag::error("E0206", format!("unknown name `{name}`"), span);
    match suggest(name, cands) {
        Some(s) => d.fix(format!("did you mean `{s}`?")),
        None => d.fix(format!("define it first with `param {name} = …` or `let {name} = …`")),
    }
}
