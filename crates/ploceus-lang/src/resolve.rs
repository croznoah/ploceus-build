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
    "size", "corners", "grid", "row", "circle", "min", "max", "abs", "round_down", "round_up", "sqrt", "pow", "if", "sin", "cos", "tan", "pi",
    // edge sets: `fillet outside 1.5`; a size: `fillet rib.top full`
    "outside", "full",
    // directions
    "x", "y", "z",
    // the standard parts library: `body = std.raspberry_pi_4b(pcb_t: 1.4)`
    "std",
    // the design's material and its properties: `material.yield`, `material(PETG).softening`
    "material",
];

/// Those of [`BUILTINS`] that a `param` or `let` may take for its own: the language uses them only
/// with brackets behind (`plate(80, 40, h: 4)`), so `let plate = 6` beside it means one thing. An
/// outline of that name (`let plate = polygon(…)`) is what `plate(h: 4)` then calls.
pub const ONLY_CALLED: &[&str] = &["box", "block", "plate", "cylinder", "tube", "rounded_box", "rounded_plate", "slot", "pocket", "hole", "size", "corners", "grid", "row", "circle"];

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Part,
    Component,
}

/// Names a file gets from other files, worked out by whoever reads those files.
#[derive(Clone, Debug, Default)]
pub struct Outside {
    /// For each `use` line (by its span's start): the file and the params, lets and sketches
    /// it brings in.
    pub uses: HashMap<u32, (String, Vec<String>)>,
    /// For each `include` line (by its span's start): the file and the parts it brings in, as
    /// they are named here.
    pub includes: HashMap<u32, (String, Vec<String>)>,
}

pub fn resolve(file: &File) -> Vec<Diag> {
    resolve_with(file, &Outside::default())
}

/// Check a file whose `use` and `include` lines bring in the names in `outside`.
pub fn resolve_with(file: &File, outside: &Outside) -> Vec<Diag> {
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
            if prev != name.span {
                diags.push(Diag::error("E0201", format!("`{}` is defined twice", name.name), name.span).fix("rename one of them"));
            } else if !diags.iter().any(|d: &Diag| d.code == "E0201" && d.span == name.span) {
                diags.push(each_pass(&name.name, if matches!(item, Item::Part(_)) { "part " } else { "component " }, name.span));
            }
        }
    }
    // Parts from included files (a clash of names is reported where the files are read).
    for item in &file.items {
        let Item::Include { span, .. } = item else { continue };
        let Some((_, names)) = outside.includes.get(&span.start) else { continue };
        for n in names {
            globals.entry(n.clone()).or_insert((Kind::Part, *span));
        }
    }
    let mut values: HashMap<String, Span> = HashMap::new();
    let mut used: HashMap<String, String> = HashMap::new();
    for item in &file.items {
        match item {
            Item::Use { span, .. } => {
                let Some((path, names)) = outside.uses.get(&span.start) else { continue };
                for n in names {
                    if values.contains_key(n) || globals.contains_key(n) {
                        diags.push(Diag::error("E0201", format!("`{n}` is defined twice: `{path}` defines it too"), *span).fix("rename one of them"));
                    } else {
                        values.insert(n.clone(), *span);
                        used.insert(n.clone(), path.clone());
                    }
                }
            }
            Item::Include { args, clauses, .. } => {
                for a in args {
                    check_expr(&a.value, &values, &globals, &mut diags, None);
                }
                for c in clauses {
                    if let Some(v) = &c.value {
                        check_expr(v, &values, &globals, &mut diags, None);
                    }
                }
            }
            Item::Param(p) => {
                check_expr(&p.value, &values, &globals, &mut diags, None);
                if let Some((lo, hi)) = &p.range {
                    check_expr(lo, &values, &globals, &mut diags, None);
                    check_expr(hi, &values, &globals, &mut diags, None);
                }
                p.choices.iter().for_each(|c| check_expr(c, &values, &globals, &mut diags, None));
                define(&mut values, &globals, &p.name, &mut diags, &used);
            }
            Item::Let { name, value, .. } => {
                check_expr(value, &values, &globals, &mut diags, None);
                define(&mut values, &globals, name, &mut diags, &used);
            }
            Item::Part(p) => check_features(&p.features, &values, &globals, &mut diags, &[]),
            Item::Component(c) => {
                let mut params: Vec<&str> = c.params.iter().map(|(n, _)| n.name.as_str()).collect();
                if let Some(cat) = &c.catalog {
                    params.extend(cat.columns.iter().map(|n| n.name.as_str()));
                }
                check_features(&c.features, &values, &globals, &mut diags, &params);
            }
            Item::Check { expr, .. } | Item::Require { expr, .. } => check_expr(expr, &values, &globals, &mut diags, None),
            Item::Motion { lines, .. } => {
                for l in lines {
                    // `mate a to b` / `align a to b`: the word is the line's, not a part.
                    let mate_line = matches!(l.subject.name.as_str(), "mate" | "align") && l.clauses.first().is_some_and(|c| c.kw.name == l.subject.name);
                    if !mate_line && !matches!(globals.get(&l.subject.name), Some((Kind::Part, _))) {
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
                // (`washer: both` and `nut: lock` are words; `nut: base.traps` names a feature.)
                let word = |c: &&Clause| matches!(c.kw.name.as_str(), "washer" | "washers") || (c.kw.name == "nut" && matches!(c.value.as_ref().map(|v| &v.kind), Some(ExprKind::Name(_))));
                for c in clauses.iter().filter(|c| !word(c)) {
                    if let Some(v) = &c.value {
                        check_expr(v, &values, &globals, &mut diags, None);
                    }
                }
            }
            Item::Weld { a, b, size, on, .. } => {
                for v in [Some(a), Some(b), size.as_ref(), on.as_ref()].into_iter().flatten() {
                    check_expr(v, &values, &globals, &mut diags, None);
                }
            }
            Item::Glue { a, b, takes, .. } => {
                for v in [Some(a), Some(b), takes.as_ref()].into_iter().flatten() {
                    check_expr(v, &values, &globals, &mut diags, None);
                }
            }
            Item::Precise { of, word, value, .. } => {
                // (The faces a length is between are the arguments of a call, `distance(a, b)`.)
                // (`arm.base.side(toe)` names a side, which the faces know.)
                if let ExprKind::Call { args, callee } = &of.kind
                    && matches!(callee.kind, ExprKind::Name(_))
                {
                    args.iter().filter(|a| matches!(a.value.kind, ExprKind::Name(_))).for_each(|a| check_expr(&a.value, &values, &globals, &mut diags, None));
                }
                // (`general fine`: a class, not a value.)
                let value = value.as_ref().filter(|_| word.as_ref().is_none_or(|w| w.name != "general"));
                for v in [Some(of), value].into_iter().flatten() {
                    check_expr(v, &values, &globals, &mut diags, None);
                }
            }
            // Names inside a sketch are its own points: checked when it is solved.
            Item::Sketch { name, .. } => define(&mut values, &globals, name, &mut diags, &used),
            // (A group's parts, and an assembly's, are looked up where all files' parts are known.)
            Item::Design { .. } | Item::Accept { .. } | Item::Group { .. } | Item::Assembly { .. } => {}
            // A bare word is a value of its own (`material: PETG`); a variant's names are params,
            // checked against them when it is built.
            Item::Settings { fields, .. } => {
                for (_, v) in fields {
                    if !matches!(v.kind, ExprKind::Name(_)) {
                        check_expr(v, &values, &globals, &mut diags, None);
                    }
                }
            }
            Item::Loads { lines, .. } => {
                for l in lines {
                    // `ambient car`: a bare word is an environment preset, checked by the evaluator.
                    if let Some(v) = l.value.as_ref().filter(|v| !(matches!(l.kind.name.as_str(), "ambient" | "contact") && matches!(v.kind, ExprKind::Name(_)))) {
                        check_expr(v, &values, &globals, &mut diags, None);
                    }
                    for c in &l.clauses {
                        if let Some(v) = &c.value {
                            check_expr(v, &values, &globals, &mut diags, None);
                        }
                    }
                }
            }
        }
    }
    diags
}

/// A name made anew by each pass of a `for`, with no number to tell them apart.
fn each_pass(name: &str, what: &str, at: Span) -> Diag {
    Diag::error("E0201", format!("`{name}` is made again by each pass of the `for`"), at)
        .fix(format!("number it by the loop: `{what}{name}[i]` (`for i, s in [-1, 1] {{` counts the passes in `i`, 1, 2, and has the item in `s`); one of them is then `{name}1`"))
}

fn define(values: &mut HashMap<String, Span>, globals: &HashMap<String, (Kind, Span)>, name: &Ident, diags: &mut Vec<Diag>, used: &HashMap<String, String>) {
    if let Some(path) = used.get(&name.name) {
        diags.push(
            Diag::error("E0201", format!("`{}` is defined twice: it comes from `{path}`", name.name), name.span)
                .fix(format!("remove this line and change it in `{path}`, or give it another name")),
        );
    } else if values.contains_key(&name.name) || globals.contains_key(&name.name) {
        diags.push(Diag::error("E0201", format!("`{}` is defined twice", crate::scope::written(&name.name)), name.span).fix("rename one of them"));
    } else if BUILTINS.contains(&name.name.as_str()) && !ONLY_CALLED.contains(&name.name.as_str()) {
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
                // `bend(…)`, `twist(…)`, `bulge(…)`, `pinch(…)` change the whole part as it is.
                let sculpt = matches!(&shape.kind, ExprKind::Call { callee, .. } if matches!(&callee.kind, ExprKind::Name(n) if SCULPT_WORDS.contains(&n.as_str())));
                if i > 0 && *mode == Mode::Base && !sculpt {
                    diags.push(
                        Diag::error("E0204", format!("`{}` must say how it changes the body", f.name.name), f.name.span)
                            .fix(format!("write `{} = add …`, `cut …` or `intersect …`", f.name.name)),
                    );
                }
                check_expr(shape, values, globals, diags, scope);
                for c in clauses {
                    let wall = c.kw.name == "through" && c.value.as_ref().is_some_and(|v| v.kind == ExprKind::Name("wall".into()))
                        // `along outward`, `spin inward`: each copy faces away from (toward) the middle.
                        || (matches!(c.kw.name.as_str(), "along" | "spin") && c.value.as_ref().is_some_and(|v| matches!(&v.kind, ExprKind::Name(n) if n == "outward" || n == "inward")))
                        // `draft auto`: the usual moulding draft.
                        || (c.kw.name == "draft" && c.value.as_ref().is_some_and(|v| matches!(&v.kind, ExprKind::Name(n) if n == "auto")));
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
        if local.iter().any(|n| *n == f.name.name) {
            // (The same line twice: each pass of a `for` makes it.)
            if !features.iter().any(|x| x.name.name == f.name.name && x.name.span == f.name.span && !std::ptr::eq(x, f)) {
                diags.push(Diag::error("E0201", format!("feature `{}` is defined twice in this part", f.name.name), f.name.span).fix("rename one"));
            } else if !diags.iter().any(|d| d.code == "E0201" && d.span == f.name.span) {
                diags.push(each_pass(&f.name.name, "", f.name.span));
            }
        } else if values.contains_key(&f.name.name) {
            diags.push(
                Diag::error("E0205", format!("feature `{}` has the same name as a `param` or `let` of the design", f.name.name), f.name.span)
                    .fix("rename the feature, or the `param` or `let`"),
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
                || n == "PI"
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
                // `ignore: [heads, lead]` names features of the part the check is about.
                if matches!(a.value.kind, ExprKind::Name(_)) || a.name.as_ref().is_some_and(|n| n.name == "ignore") {
                    continue;
                }
                rec(&a.value, diags);
            }
        }
        ExprKind::Index { base, index } => {
            // (`[for i in 1..3: card[i]]`: the first or second of several made in a loop is there.)
            let looped = matches!(&base.kind, ExprKind::Name(n) if (0..3).any(|k| {
                let one = format!("{n}{k}");
                values.contains_key(&one) || globals.contains_key(&one) || features.is_some_and(|f| f.contains(&one))
            }));
            if !looped {
                rec(base, diags);
            }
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
        ExprKind::For { var, lo, hi, body } => {
            rec(lo, diags);
            if let Some(hi) = hi {
                rec(hi, diags);
            }
            // One meaning per name, so an edit that renames a param never reaches a `for`'s own.
            if values.contains_key(&var.name) || globals.contains_key(&var.name) || features.is_some_and(|f| f.contains(&var.name)) {
                diags.push(Diag::error("E0205", format!("`for {0}` has the same name as something else in the design", var.name), var.span).fix("use another name for the `for` number"));
            }
            let mut inner = values.clone();
            inner.insert(var.name.clone(), var.span);
            check_expr(body, &inner, globals, diags, features);
        }
        // Words name specifications (`M3 countersunk`), checked where they are used.
        ExprKind::Num { .. } | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Words(_) => {}
    }
}

/// Whole-part operations written as a feature line without `add`/`cut`.
pub const SCULPT_WORDS: &[&str] = &["bend", "twist", "bulge", "pinch"];

fn unknown<'a>(name: &str, span: Span, cands: impl Iterator<Item = &'a str>) -> Diag {
    let d = Diag::error("E0206", format!("unknown name `{name}`"), span);
    let cands: Vec<&str> = cands.collect();
    let mut whose: Vec<&str> = cands.iter().filter(|c| crate::scope::written(c) == name).filter_map(|c| crate::scope::owner(c)).collect();
    if !whose.is_empty() {
        whose.sort_unstable();
        whose.dedup();
        let at = if whose.iter().any(|w| w.starts_with(|c: char| c.is_ascii_digit())) { "each pass of a `for`".to_string() } else { whose.iter().map(|w| format!("`{w}`")).collect::<Vec<_>>().join(" and ") };
        return d.fix(format!("`{name}` is a `let` of {at} alone: write it above the parts to use it here, or give each its own name"));
    }
    // One of several made in a `for` round lines (`fin[i] = …`): `fin1`, `fin2`.
    let made = (1..).take_while(|i| cands.contains(&format!("{name}{i}").as_str())).count();
    if made > 1 {
        return d.fix(format!("`{name}` was made in a loop, once for each number: take one by it, `{name}[1]` to `{name}[{made}]`, all of them in a list `[for i in 1..{made}: {name}[i]]`, or put this line inside the loop, with a number of its own (`round[i] = … {name}[i] …`)"));
    }
    let cands = cands.into_iter().filter(|c| crate::scope::owner(c).is_none());
    match suggest(name, cands) {
        _ if matches!(name, "inf" | "infinity" | "infinite" | "endless") => d.fix("for a hinge that turns round and round, write `continuous` in place of its `range`: `axle hinge +y at {…} continuous`"),
        Some(s) => d.fix(format!("did you mean `{s}`?")),
        None if matches!(name, "vertical" | "upright" | "horizontal" | "inside" | "inner" | "sharp") => d.fix(match name {
            "vertical" | "upright" => "if you mean edges: `body.edges(along: z)` are the upright ones of `body`",
            "horizontal" => "if you mean edges: `body.top.edges` are those round the top of `body`",
            "sharp" => "if you mean edges: `outside` is all of the part's outer ones, `body.edges` all of one feature's",
            _ => "if you mean edges: an inside corner is where two features meet, `edges(body, rib)`; the rim of a hole is `hole.edges`",
        }),
        None => d.fix(format!("define it first with `param {name} = …` or `let {name} = …`")),
    }
}
