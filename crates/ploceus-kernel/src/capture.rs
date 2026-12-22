//! Failed kernel operations kept with their operands, for debugging (`ploceus explain`).
//!
//! Off unless [`start`] is called, and then the only cost is on failure: each public
//! operation that fails (a boolean, a blend, a shell, the rest-of-outline check) is kept with
//! copies of the bodies it was given and its other arguments. Only the outermost failure on a
//! thread is kept: a blend's own booleans failing inside it are the blend's business. The
//! bodies can be saved with [`crate::dump::save`], and [`Call::replay`] runs the operation
//! again on them (on bodies read back from a dump, too).

use crate::topo::{Body, EdgeId, FaceId, Tag};
use crate::{BlendKind, BoolOp, KernelError, Size};
use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);
static LOG: Mutex<Vec<Failure>> = Mutex::new(Vec::new());

thread_local! {
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// How deep in captured operations this thread is, to hand on to a worker.
pub(crate) fn depth() -> u32 {
    DEPTH.with(Cell::get)
}

pub(crate) fn set_depth(d: u32) {
    DEPTH.with(|c| c.set(d));
}

/// A kernel operation and its arguments other than the bodies.
#[derive(Clone, Debug)]
pub enum Call {
    Boolean { op: BoolOp },
    FeatureBoolean { op: BoolOp },
    Blend { edges: Vec<EdgeId>, kind: BlendKind, size: Size, feature: String },
    Shell { thickness: f64, open: Vec<FaceId>, thick: Vec<(Tag, f64)>, feature: String },
    RestOfOutline { picked: Vec<EdgeId>, kind: BlendKind, size: f64, feature: String },
}

impl Call {
    /// The operation, as a failure record names it.
    pub fn op(&self) -> crate::FaultOp {
        use crate::FaultOp;
        match self {
            Call::Boolean { op } | Call::FeatureBoolean { op } => FaultOp::of_bool(*op),
            Call::Blend { kind, .. } | Call::RestOfOutline { kind, .. } => FaultOp::of_blend(*kind),
            Call::Shell { .. } => FaultOp::Shell,
        }
    }

    /// The kernel function's name.
    pub fn name(&self) -> &'static str {
        match self {
            Call::Boolean { .. } => "boolean",
            Call::FeatureBoolean { .. } => "feature_boolean",
            Call::Blend { .. } => "blend_sized",
            Call::Shell { .. } => "shell_varied",
            Call::RestOfOutline { .. } => "rest_of_outline",
        }
    }

    /// The names of the bodies it takes, in order.
    pub fn operand_names(&self) -> &'static [&'static str] {
        match self {
            Call::Boolean { .. } | Call::FeatureBoolean { .. } => &["a", "b"],
            Call::Blend { .. } | Call::Shell { .. } => &["b"],
            Call::RestOfOutline { .. } => &["old", "new"],
        }
    }

    /// The feature name it was given, where it takes one.
    pub fn feature(&self) -> Option<&str> {
        match self {
            Call::Blend { feature, .. } | Call::Shell { feature, .. } | Call::RestOfOutline { feature, .. } => Some(feature),
            _ => None,
        }
    }

    /// The edges or faces it works on, in its first body.
    pub fn edges(&self) -> &[EdgeId] {
        match self {
            Call::Blend { edges, .. } => edges,
            Call::RestOfOutline { picked, .. } => picked,
            _ => &[],
        }
    }

    /// The operation run again on `bodies` (in [`Call::operand_names`] order): its error, or
    /// `None` when it now succeeds.
    pub fn replay(&self, bodies: &[Body]) -> Option<KernelError> {
        let b = |k: usize| &bodies[k];
        match self {
            Call::Boolean { op } => crate::boolean(b(0), b(1), *op).err(),
            Call::FeatureBoolean { op } => crate::feature_boolean(b(0), b(1), *op).err(),
            Call::Blend { edges, kind, size, feature } => crate::blend_sized(b(0), edges, *kind, *size, feature).err(),
            Call::Shell { thickness, open, thick, feature } => crate::shell_varied(b(0), *thickness, open, thick, feature).err(),
            Call::RestOfOutline { picked, kind, size, feature } => crate::rest_of_outline(b(0), picked, b(1), *kind, *size, feature),
        }
    }

    /// The call as Rust, its bodies named by [`Call::operand_names`]: `boolean(&a, &b, BoolOp::Subtract)`.
    pub fn rust(&self) -> String {
        let f = |s: &str| format!("{s:?}");
        match self {
            Call::Boolean { op } => format!("boolean(&a, &b, BoolOp::{op:?})"),
            Call::FeatureBoolean { op } => format!("feature_boolean(&a, &b, BoolOp::{op:?})"),
            Call::Blend { edges, kind, size, feature } => format!("blend_sized(&b, &{edges:?}, BlendKind::{kind:?}, {}, {})", size_rust(size), f(feature)),
            Call::Shell { thickness, open, thick, feature } => format!("shell_varied(&b, {thickness:?}, &{open:?}, {}, {})", tags_rust(thick), f(feature)),
            Call::RestOfOutline { picked, kind, size, feature } => format!("rest_of_outline(&old, &{picked:?}, &new, BlendKind::{kind:?}, {size:?}, {})", f(feature)),
        }
    }
}

/// One failed operation.
#[derive(Clone, Debug)]
pub struct Failure {
    pub call: Call,
    /// Its bodies, as they were passed in (named by `call.operand_names()`).
    pub operands: Vec<Body>,
    pub error: KernelError,
}

/// Keep failures from now on (and forget those kept so far).
pub fn start() {
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clear();
    ON.store(true, Ordering::SeqCst);
}

/// Stop keeping failures; the ones kept, in the order they happened.
pub fn stop() -> Vec<Failure> {
    ON.store(false, Ordering::SeqCst);
    std::mem::take(&mut *LOG.lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Runs `f`, an operation on `operands`; when it fails at the outermost level while keeping
/// is on, keeps it (`call` is only worked out then).
pub(crate) fn watch(operands: &[&Body], call: impl FnOnce() -> Call, f: impl FnOnce() -> Result<Body, KernelError>) -> Result<Body, KernelError> {
    if !on() && crate::fault::dump_dir().is_none() && crate::lab::record_dir().is_none() {
        // The failure record names the operation it was found inside.
        return f().map_err(|e| {
            let op = call().op();
            e.within(op)
        });
    }
    let depth = DEPTH.with(|d| {
        let v = d.get();
        d.set(v + 1);
        v
    });
    struct Down;
    impl Drop for Down {
        fn drop(&mut self) {
            DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
        }
    }
    let down = Down;
    let r = f();
    drop(down);
    let call = call();
    if let (0, Some(dir)) = (depth, crate::lab::record_dir()) {
        crate::lab::record(dir, &call, operands);
    }
    let Err(e) = r else { return r };
    let e = e.within(call.op());
    if depth == 0 {
        let fail = Failure { call, operands: operands.iter().map(|b| (*b).clone()).collect(), error: e.clone() };
        if let Some(dir) = crate::fault::dump_dir() {
            crate::snapshot::write_numbered(dir, &fail);
        }
        if on() {
            LOG.lock().unwrap_or_else(|e| e.into_inner()).push(fail);
        }
    }
    Err(e)
}

/// As [`watch`] for an operation whose failure is a returned `Some(error)`.
pub(crate) fn watch_opt(operands: &[&Body], call: impl FnOnce() -> Call, f: impl FnOnce() -> Option<KernelError>) -> Option<KernelError> {
    let mut out = None;
    let _ = watch(operands, call, || match f() {
        Some(e) => {
            out = Some(e.clone());
            Err(e)
        }
        None => Ok(Body::default()),
    });
    out
}

/// A blend size as Rust (`Size::constant(2.0)`).
pub fn size_rust(s: &Size) -> String {
    match s.along {
        None if s.start == s.end => format!("Size::constant({:?})", s.start),
        None => format!("Size {{ start: {:?}, end: {:?}, along: None }}", s.start, s.end),
        Some((d, a, b)) => format!("Size {{ start: {:?}, end: {:?}, along: Some((v3({:?}, {:?}, {:?}), {a:?}, {b:?})) }}", s.start, s.end, d.x, d.y, d.z),
    }
}

/// Walls of their own thickness as Rust (`&[(Tag { … }, 2.0)]`).
pub fn tags_rust(thick: &[(Tag, f64)]) -> String {
    let items: Vec<String> = thick.iter().map(|(t, w)| format!("(Tag {{ feature: {:?}.into(), role: {:?}.into(), instance: {} }}, {w:?})", t.feature, t.role, t.instance)).collect();
    format!("&[{}]", items.join(", "))
}
