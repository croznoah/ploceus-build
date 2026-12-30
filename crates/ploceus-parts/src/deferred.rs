//! Checks that wait for the loads.

use ploceus_lang::ast::Expr;

/// A check line waiting for the loads: where its report is, the line, and the values it is
/// read with.
#[derive(Clone)]
pub struct Deferred {
    pub index: usize,
    pub expr: Expr,
    pub vars: crate::reads::Vars,
}

impl Deferred {
    /// For another thread: what it reads is not noted here.
    pub fn copy(&self) -> Deferred {
        Deferred { index: self.index, expr: self.expr.clone(), vars: self.vars.with(&crate::reads::Reads::new()) }
    }
}
