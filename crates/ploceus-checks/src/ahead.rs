//! Work done at once on the other cores, each thread set up as the one that asks.

/// Whether anything is worth doing ahead on this thread.
pub fn on() -> bool {
    ploceus_kernel::par::threads() > 1 && crate::cache::on()
}

/// Runs `f` on every item at once, each on a thread set up as this one: the same printer and
/// loads. The thread is left as it was: it may be this one, or one in the middle of another
/// item.
pub fn each<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let setup = Setup::here();
    ploceus_kernel::par::map(items, |x| setup.run(|| f(x)))
}

/// What the evaluator keeps per thread and work done elsewhere needs.
pub struct Setup {
    pub printer: crate::printer::Printer,
    pub loads: Vec<crate::loads::LoadCase>,
    pub limit: std::time::Duration,
}

impl Setup {
    pub fn here() -> Setup {
        Setup { printer: crate::printer::current(), loads: crate::printing::loads(), limit: ploceus_kernel::budget::feature_limit() }
    }
    /// Runs `f` on this thread set up so, and leaves the thread as it was.
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        let was = (crate::printer::set(self.printer.clone()), crate::printing::loads(), crate::validate::timed_out(), crate::cache::last_built());
        crate::printing::set_loads(self.loads.clone());
        crate::validate::reset();
        let r = ploceus_kernel::budget::with_feature_limit(self.limit, f);
        crate::printer::set(was.0);
        crate::printing::set_loads(was.1);
        crate::validate::reset();
        if was.2 {
            crate::validate::set_timed_out();
        }
        crate::cache::set_built(was.3);
        r
    }
}
