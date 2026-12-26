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
