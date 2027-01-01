//! The shapes, functions and checks a design calls by a name that nothing has: told before anything
//! is built (`ploceus check`), as the build would tell it.

use crate::files::Plan;
use crate::expr::{FUNCS, SHAPES, unknown_call};
use ploceus_lang::parser::IN_UNIT;
use ploceus_lang::Diag;
use ploceus_lang::ast::*;
use std::collections::HashSet;

/// Of the design's own file.
pub(crate) fn unknown(file: &File, plan: &Plan) -> Vec<Diag> {
    let mut own: HashSet<String> = ["if", IN_UNIT, "clearance"].into_iter().chain(crate::stdparts::shape_names()).map(String::from).collect();
    for it in file.items.iter().chain(plan.used.values().flat_map(|f| &f.items)) {
        match it {
            Item::Component(c) => {
                own.insert(c.name.name.clone());
                own.extend(c.params.iter().map(|p| p.0.name.clone()));
                own.extend(c.catalog.iter().flat_map(|c| &c.columns).map(|n| n.name.clone()));
            }
            Item::Param(Param { name, .. }) | Item::Let { name, .. } | Item::Sketch { name, .. } => _ = own.insert(name.name.clone()),
            _ => {}
        }
    }
    let mut out = Vec::new();
    let mut shapes = |e: &Expr| calls(e, &mut |n, at| if !own.contains(n) && !is_shape(n) { out.push(unknown_call(n, at)) });
    for it in &file.items {
        match it {
            Item::Param(p) => shapes(&p.value),
            Item::Let { value, .. } => shapes(value),
            Item::Part(Part { features, .. }) | Item::Component(Component { features, .. }) => {
                for f in features {
                    if let FeatureOp::Shape { shape, .. } = &f.op {
                        shapes(shape);
                    }
                }
            }
            _ => {}
        }
    }
    for it in &file.items {
        let (Item::Check { expr, .. } | Item::Require { expr, .. }) = it else { continue };
        let of = match &expr.kind {
            ExprKind::Binary { lhs, .. } => lhs,
            _ => expr,
        };
        if let ExprKind::Call { callee, .. } = &of.kind
            && let ExprKind::Name(n) = &callee.kind
            && !own.contains(n)
            && !is_shape(n)
            && crate::finding::check_code(&format!("{n}()")) == "C0001"
        {
            out.push(Diag::error("E0316", format!("`{n}` is not a check"), callee.span).fix("the checks and measures are in `ploceus docs checks`"));
        }
    }
    out
}

/// Whether the language has a shape or function of that name.
pub fn is_shape(n: &str) -> bool {
    [SHAPES, FUNCS, crate::freeform::NAMES, crate::text::NAMES, crate::import::NAMES, crate::sculpt::NAMES, crate::texture::NAMES, crate::mech::NAMES].iter().any(|all| all.contains(&n))
}

/// The parts of each `joint_gap(lid, box)`, where no check asks more of parts solved together.
pub(crate) fn only_gaps(file: &ploceus_lang::ast::File) -> Vec<(String, String)> {
    use ploceus_lang::ast::Item;
    let (mut more, mut gaps) = (false, 0);
    let mut out = Vec::new();
    for e in file.items.iter().filter_map(|i| if let Item::Check { expr, .. } | Item::Require { expr, .. } = i { Some(expr) } else { None }) {
        calls(e, &mut |n, _| {
            more |= n.starts_with("assembly_");
            gaps += (n == "joint_gap") as usize;
        });
        let of = if let ExprKind::Binary { lhs, .. } = &e.kind { lhs } else { e };
        if let ExprKind::Call { callee, args } = &of.kind
            && matches!(&callee.kind, ExprKind::Name(n) if n == "joint_gap")
        {
            let parts: Vec<&String> = args.iter().filter(|a| a.name.is_none()).filter_map(|a| if let ExprKind::Name(n) = &a.value.kind { Some(n) } else { None }).collect();
            if let [a, b] = parts[..] {
                out.push((a.clone(), b.clone()));
            }
        }
    }
    if more || out.len() != gaps { Vec::new() } else { out }
}

/// Whether a check asks how strong parts solved together are, for which how they buckle is looked at too.
pub(crate) fn asks_together(file: &ploceus_lang::ast::File) -> bool {
    use ploceus_lang::ast::Item;
    let mut any = false;
    for e in file.items.iter().filter_map(|i| if let Item::Check { expr, .. } | Item::Require { expr, .. } = i { Some(expr) } else { None }) {
        calls(e, &mut |n, _| any |= n.starts_with("assembly_"));
    }
    any
}

/// Every call by a name in `e`.
fn calls(e: &Expr, seen: &mut dyn FnMut(&str, ploceus_lang::Span)) {
    match &e.kind {
        ExprKind::Call { callee, args } => {
            match &callee.kind {
                ExprKind::Name(n) => seen(n, callee.span),
                _ => calls(callee, seen),
            }
            args.iter().for_each(|a| calls(&a.value, seen));
        }
        ExprKind::Field { base, .. } => calls(base, seen),
        ExprKind::Neg(x) => calls(x, seen),
        ExprKind::Index { base: a, index: b } | ExprKind::Binary { lhs: a, rhs: b, .. } | ExprKind::Range { lo: a, hi: b } => {
            calls(a, seen);
            calls(b, seen);
        }
        ExprKind::Record(fs) => fs.iter().for_each(|(_, x)| calls(x, seen)),
        ExprKind::List(xs) => xs.iter().for_each(|x| calls(x, seen)),
        ExprKind::For { lo, hi, body, .. } => {
            calls(lo, seen);
            hi.iter().for_each(|h| calls(h, seen));
            calls(body, seen);
        }
        ExprKind::Num { .. } | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::Words(_) | ExprKind::Name(_) => {}
    }
}

#[cfg(test)]
mod gap_tests {
    #[test]
    fn a_design_that_asks_only_how_far_a_joint_opens() {
        let of = |checks: &str| super::only_gaps(&ploceus_lang::parser::parse(&format!("part a {{ b = box(10, 10, h: 5) }}\n{checks}")).0);
        let gap = "check joint_gap(lid, box, tight: 300 N) <= 0.1 mm\n";
        assert_eq!(of(&format!("{gap}check safety_factor(lid) >= 2\n")), [("lid".to_string(), "box".to_string())]);
        // Whatever else asks of the same solve wants all of it.
        assert!(of(&format!("{gap}check assembly_safety(lid) >= 2\n")).is_empty());
        assert!(of(&format!("{gap}check 2 * joint_gap(lid, leg) <= 0.1 mm\n")).is_empty());
    }
}
