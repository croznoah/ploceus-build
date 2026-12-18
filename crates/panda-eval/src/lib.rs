//! Evaluates a Panda program into exact B-rep parts and a text digest.
//!
//! Evaluation is partial: a feature that fails is reported where it is written and skipped,
//! features that depend on it are marked as skipped, and everything else is still built.
//! One build therefore reports every problem, and the agent fixes them in one edit.
// Diagnostics are the error type everywhere; they are built rarely and returned by value.
#![allow(clippy::result_large_err)]

mod digest;
mod expr;
mod part;
pub mod value;

use panda_geom::{Frame, Vec3};
use panda_kernel::{Body, FacePlace};
use panda_lang::ast::{File, Item};
use panda_lang::{Diag, Severity};
use std::collections::HashMap;
use std::time::Instant;
pub use value::Value;

pub use digest::{digest, json};

pub struct Model {
    pub design: Option<(String, Option<String>)>,
    pub params: Vec<ParamReport>,
    pub parts: Vec<PartModel>,
    pub checks: Vec<CheckReport>,
    pub notes: Vec<String>,
    pub diags: Vec<Diag>,
    pub elapsed_ms: f64,
}

impl Model {
    pub fn errors(&self) -> usize {
        self.diags.iter().filter(|d| d.severity == Severity::Error).count()
    }
}

pub struct ParamReport {
    pub name: String,
    pub value: String,
    pub source: Option<String>,
}

pub struct PartModel {
    pub name: String,
    pub reference: bool,
    pub material: Option<String>,
    pub body: Option<Body>,
    pub features: Vec<FeatureReport>,
    pub(crate) feats: Vec<FeatInfo>,
    pub(crate) failed: Vec<String>,
}

pub struct FeatureReport {
    pub name: String,
    pub summary: String,
    pub status: Status,
    /// Volume of the part after this feature, mm³.
    pub volume: Option<f64>,
    pub ms: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Ok,
    Failed,
    /// Not built because a feature it uses failed.
    Skipped(String),
    /// Not built: the language accepts it, the kernel does not do it yet.
    Unsupported,
}

pub struct CheckReport {
    pub text: String,
    pub pass: Option<bool>,
    pub detail: String,
}

/// What a feature made: one instance per placement, with the faces it created.
#[derive(Clone, Debug)]
pub(crate) struct FeatInfo {
    pub name: String,
    pub instances: Vec<Inst>,
}

#[derive(Clone, Debug)]
pub(crate) struct Inst {
    pub frame: Frame,
    /// Faces the feature created, by role, as placement targets (flat faces only).
    pub faces: Vec<(String, Option<FacePlace>)>,
    pub centroid: Vec3,
    /// Instance number in face names (0 when the feature has one instance).
    pub number: u32,
}

pub(crate) struct Ev {
    pub vars: HashMap<String, Value>,
    pub parts: Vec<PartModel>,
    pub part_index: HashMap<String, usize>,
    pub diags: Vec<Diag>,
}

pub fn evaluate(src: &str) -> Model {
    let t0 = Instant::now();
    let (file, diags) = panda_lang::check(src);
    let syntax_errors = diags.iter().any(|d| d.code.starts_with("E01"));
    let mut ev = Ev { vars: HashMap::new(), parts: Vec::new(), part_index: HashMap::new(), diags };
    let mut model = Model {
        design: None,
        params: Vec::new(),
        parts: Vec::new(),
        checks: Vec::new(),
        notes: Vec::new(),
        diags: Vec::new(),
        elapsed_ms: 0.0,
    };
    if !syntax_errors {
        run(&mut ev, &file, &mut model);
    }
    // One report per location and code.
    let mut seen = Vec::new();
    ev.diags.retain(|d| {
        let k = (d.code, d.span);
        if seen.contains(&k) {
            false
        } else {
            seen.push(k);
            true
        }
    });
    ev.diags.sort_by_key(|d| d.span.start);
    model.diags = ev.diags;
    model.parts = ev.parts;
    model.elapsed_ms = t0.elapsed().as_secs_f64() * 1e3;
    model
}

fn run(ev: &mut Ev, file: &File, model: &mut Model) {
    let mut n_parts = 0;
    for item in &file.items {
        if let Item::Part(p) = item {
            ev.part_index.insert(p.name.name.clone(), n_parts);
            n_parts += 1;
        }
    }
    for item in &file.items {
        match item {
            Item::Design { name, title, .. } => model.design = Some((name.name.clone(), title.clone())),
            Item::Param(p) => {
                if let Some(r) = ev.param(p) {
                    model.params.push(r);
                }
            }
            Item::Let { name, value, .. } => match ev.eval(value, None, false) {
                Ok(v) => {
                    ev.vars.insert(name.name.clone(), v);
                }
                Err(e) => ev.report(e, None),
            },
            Item::Part(p) => {
                let pm = ev.part(p);
                ev.parts.push(pm);
            }
            Item::Component(c) => ev.diags.push(
                Diag::warning("E0904", format!("component `{}` is not built yet", c.name.name), c.name.span)
                    .fix("write its features inside the part for now"),
            ),
            Item::Assembly { lines, .. } => {
                model.notes.push(format!("assembly: {} lines read; positions are not solved yet", lines.len()))
            }
            Item::Hardware { words, count, .. } => model.notes.push(format!("hardware: {} x{count}", words.join(" "))),
            Item::Check { expr, .. } | Item::Require { expr, .. } => {
                let r = ev.check(expr);
                model.checks.push(r);
            }
        }
    }
}

/// An evaluation failure: a diagnostic to report, or a dependency on a feature that failed.
pub(crate) enum Fail {
    D(Diag),
    Cascade(String),
}

impl From<Diag> for Fail {
    fn from(d: Diag) -> Fail {
        Fail::D(d)
    }
}

impl Ev {
    pub fn report(&mut self, f: Fail, path: Option<&str>) {
        if let Fail::D(mut d) = f {
            if let (Some(p), None) = (path, &d.path) {
                d.path = Some(p.to_string());
            }
            self.diags.push(d);
        }
    }
}
