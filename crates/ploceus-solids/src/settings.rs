//! How blends are made on this thread now. It stands below the blends themselves because every
//! thread that takes work off this one (`par`) takes it over.

/// Of `blend`: what a blend may run past, and be cut off by.
pub mod cuts {
    thread_local! {
        pub static RUNNING_OUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        pub static LEAVES_CUT_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    thread_local! {
        /// How often `cut_off` would have let a blend through that was not given that leave, in the
        /// work this thread does for one caller: threads that help it count here too (`par`), those
        /// blending something else do not.
        pub static CUT_OFFS: std::cell::RefCell<CutOffs> = std::cell::RefCell::default();
    }

    pub type CutOffs = std::sync::Arc<std::sync::atomic::AtomicU64>;

    pub fn cut_offs() -> CutOffs {
        CUT_OFFS.with(|c| c.borrow().clone())
    }

    pub fn set_cut_offs(n: CutOffs) {
        CUT_OFFS.with(|c| *c.borrow_mut() = n);
    }

    /// Need a blend not fit where a face it ends on cuts it off (`cut_off`)?
    pub fn leaves_cut_off() -> bool {
        LEAVES_CUT_OFF.with(std::cell::Cell::get)
    }

    pub fn set_leaves_cut_off(on: bool) {
        LEAVES_CUT_OFF.with(|c| c.set(on));
    }

    /// While `f` runs, a blend may reach past the edge of a face beside it (`junction::guarded`
    /// looks at what comes of it).
    pub fn running_out<R>(f: impl FnOnce() -> R) -> R {
        let was = RUNNING_OUT.with(|c| c.replace(true));
        let r = f();
        RUNNING_OUT.with(|c| c.set(was));
        r
    }

    pub fn set_runs_out(on: bool) {
        RUNNING_OUT.with(|c| c.set(on));
    }

    pub fn runs_out() -> bool {
        RUNNING_OUT.with(std::cell::Cell::get)
    }
}

/// Of `carry`.
pub mod carry {
    use std::cell::Cell;

    /// How blends are carried on past corners.
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub enum How {
        Off,
        /// Past corners two picked edges make, and out through the face an edge leaves the part by.
        Out,
        /// Past corners two picked edges make only; an edge that leaves the part ends there.
        Corners,
        /// As `Out`, with chamfers measured to meet at one height (`even`).
        OutEven,
        /// As `Corners`, with chamfers measured to meet at one height (`even`).
        CornersEven,
        /// As `Out`, each blend at a corner that turns in carried on only past where the two contacts
        /// cross, not as far as the other takes (which may run into something else).
        Near,
    }

    thread_local! {
        pub static HOW: Cell<How> = const { Cell::new(How::Off) };
    }

    pub fn how() -> How {
        HOW.with(Cell::get)
    }

    pub fn set(how: How) {
        HOW.with(|c| c.set(how));
    }
}

/// Of `blend_end`.
pub mod ends {
    use std::cell::Cell;

    thread_local! {
        /// Set while a blend is built with its open ends cut by the faces they run into.
        pub static ON: Cell<bool> = const { Cell::new(false) };
    }

    /// Is the blend being built with ends on faces?
    pub fn on() -> bool {
        ON.with(|c| c.get())
    }

    pub fn set(on: bool) {
        ON.with(|c| c.set(on));
    }

    /// `f` with blends' open ends cut by the faces they run into.
    pub fn with<R>(f: impl FnOnce() -> R) -> R {
        let was = ON.with(|c| c.replace(true));
        let r = f();
        ON.with(|c| c.set(was));
        r
    }
}

/// Of `rollball`: how close blends are fitted, and whether they are G2.
pub mod fit {
    /// Contact curves and cross-sections stay this close to the exact blend (mm).
    pub const FIT: f64 = 2e-7;

    thread_local! {
        pub static FIT_NOW: std::cell::Cell<f64> = const { std::cell::Cell::new(FIT) };
        /// Let feet on spline faces run past the face's edge (only to explain a failure).
        pub static PAST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    thread_local! {
        /// Fillets made curvature-continuous (G2) with the faces they join: see `with_g2`.
        pub static G2: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Run `f` with fillets made curvature-continuous (G2) where they meet their faces: each
    /// cross-section is a quartic from contact to contact, through the same contact points as
    /// the ball of that radius and tangent to the faces there like it, but bending at each end
    /// exactly as the face it runs into bends across the blend (a flat face: not at all), so
    /// the faces run on into the blend with no jump in curvature (no visible line in a
    /// reflection). Chamfers are unchanged.
    pub fn with_g2<R>(f: impl FnOnce() -> R) -> R {
        let old = G2.with(|c| c.replace(true));
        let r = f();
        G2.with(|c| c.set(old));
        r
    }

    /// Are fillets being made G2 (inside `with_g2`)?
    pub fn g2() -> bool {
        G2.with(|c| c.get())
    }

    pub fn fit_tol() -> f64 {
        FIT_NOW.with(|f| f.get())
    }

    /// Whether `PAST` is set on this thread.
    pub fn is_past() -> bool {
        PAST.with(|p| p.get())
    }

    /// How blends are made on this thread now (`fit_tol`, `PAST`, `g2`), to hand on to a worker.
    #[derive(Clone, Copy)]
    pub struct Flags(f64, bool, bool);

    pub fn flags() -> Flags {
        Flags(fit_tol(), PAST.with(|p| p.get()), g2())
    }

    pub fn set_flags(f: Flags) {
        FIT_NOW.with(|c| c.set(f.0));
        PAST.with(|c| c.set(f.1));
        G2.with(|c| c.set(f.2));
    }

    /// Run `f` with blends fitted to `tol` instead of `FIT` (to watch a blend converge). At most
    /// 2e-6: contact curves must lie on their faces well within the kernel's edge tolerance.
    pub fn with_fit<R>(tol: f64, f: impl FnOnce() -> R) -> R {
        let old = FIT_NOW.with(|c| c.replace(tol.min(2e-6)));
        let r = f();
        FIT_NOW.with(|c| c.set(old));
        r
    }
}
