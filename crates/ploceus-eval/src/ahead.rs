//! Work done ahead of the build on the other cores.
//!
//! A build runs its lines one after another, and what each says comes out in that order. The
//! order is kept: here the parts, checks and later phases that can be worked out from what is
//! there already are run first, all at once, each on a copy of the evaluator ([`Ev::copy`])
//! whose output is thrown away. What stays is what they put in the rebuild cache. The build
//! then goes through its lines as it always does and takes each result from there, if
//! everything the work looked up still gives what it gave (`reads`); one guessed wrong is
//! worked out again in its place. So nothing here can change what a build says, only how soon.
//!
//! With one thread, or with the cache off, nothing is done ahead.

pub use ploceus_checks::ahead::*;
use crate::expr::Checking;
use crate::reads::{Dep, Key};
use crate::{Ev, Model, PartModel, Phase};
use ploceus_lang::Diag;
use ploceus_lang::ast::{File, Item, Part};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// Lines whose answer depends on how much gets done in a stretch of wall-clock time: they are
/// left to run on their own, as they would otherwise share the cores.
const TIMED: [&str; 5] = ["outside", "assembles", "assembly_order", "plugs_in", "installs_over"];

/// A part a worker built that the rebuild cache does not keep (a line of it ran out of time):
/// not to be built, and waited for, twice.
pub(crate) struct Late {
    read: Vec<(Dep, Key)>,
    pm: PartModel,
    diags: Vec<Diag>,
}

/// What has been done ahead in one unit.
#[derive(Default)]
pub(crate) struct Ahead {
    /// Items looked at already (by place).
    done: HashSet<usize>,
    /// Parts built (not all taken from the cache) by a worker.
    built: HashSet<usize>,
    late: HashMap<usize, Late>,
}

/// Whether a line runs for a stretch of time of its own ([`TIMED`]).
pub(crate) fn is_timed(text: &str) -> bool {
    words(text).iter().any(|w| TIMED.contains(w))
}

/// The names in a piece of design text.
fn words(text: &str) -> HashSet<&str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()).collect()
}

/// Whether `text` can be worked out now: every part it names is built, no value it names comes
/// from a line still to run, and nothing in it is timed.
fn ready(ev: &Ev, text: &str, later: &HashSet<&str>) -> bool {
    words(text).iter().all(|w| !TIMED.contains(w) && !later.contains(w) && ev.part_index.get(w).is_none_or(|&i| ev.parts.built(i)))
}

/// The names lines from `items[at..]` give values to.
fn values_after(items: &[Item], at: usize) -> HashSet<&str> {
    items[at..]
        .iter()
        .filter_map(|i| match i {
            Item::Let { name, .. } | Item::Sketch { name, .. } => Some(name.name.as_str()),
            Item::Param(p) => Some(p.name.name.as_str()),
            _ => None,
        })
        .collect()
}

impl Ahead {
    /// Before the part at `items[at]` is built: builds it and every later part that needs none
    /// still to be built, all at once.
    pub fn parts(&mut self, ev: &Ev, items: &[Item], at: usize, text: (&str, u32)) {
        if !on() || self.done.contains(&at) {
            return;
        }
        let later = values_after(items, at);
        let written = |f: &ploceus_lang::ast::Feature| crate::cache::written(text.0, text.1, f.span, f);
        let todo: Vec<(usize, &Part)> = items
            .iter()
            .enumerate()
            .skip(at)
            .filter(|(i, _)| !self.done.contains(i))
            .filter_map(|(i, x)| if let Item::Part(p) = x { Some((i, p)) } else { None })
            // (Its own name is not built yet.)
            .filter(|(_, p)| p.features.iter().all(|f| ready(ev, &written(f).replace(&format!("{}.", p.name.name), " "), &later)))
            .collect();
        if todo.len() < 2 || todo[0].0 != at {
            return;
        }
        let made = each(&todo, |(_, p)| {
            let mut ev = ev.copy();
            ev.reads.begin();
            let (pm, _, built) = ev.part_kept(p, text);
            let read = ev.reads.end();
            let late = crate::validate::timed_out().then(|| Late { read: read.into_iter().map(|d| (ev.now(&d), d)).map(|(k, d)| (d, k)).collect(), pm, diags: std::mem::take(&mut ev.diags) });
            (built, late)
        });
        for ((i, _), (built, late)) in todo.iter().zip(made) {
            self.done.insert(*i);
            if built {
                self.built.insert(*i);
            }
            if let Some(l) = late {
                self.late.insert(*i, l);
            }
        }
    }

    /// Whether a worker built part `at` just now (the cache has it only since then).
    pub fn built(&self, at: usize) -> bool {
        self.built.contains(&at)
    }

    /// Part `at` as a worker left it, when it ran out of time and would be built the same now.
    pub fn late(&mut self, ev: &mut Ev, at: usize) -> Option<PartModel> {
        let l = self.late.remove(&at)?;
        if !l.read.iter().all(|(d, was)| ev.now(d) == *was) {
            return None;
        }
        crate::validate::set_timed_out();
        ev.diags.extend(l.diags);
        Some(l.pm)
    }

    /// Before the check at `items[at]` is made: makes it and the later ones that need nothing
    /// still to come, all at once.
    pub fn checks(&mut self, ev: &Ev, items: &[Item], at: usize, text: (&str, u32)) {
        if !on() || self.done.contains(&at) {
            return;
        }
        let later = values_after(items, at);
        let written = |e: &ploceus_lang::ast::Expr| crate::cache::written(text.0, text.1, e.span, e);
        let todo: Vec<(usize, &ploceus_lang::ast::Expr)> = items
            .iter()
            .enumerate()
            .skip(at)
            .filter(|(i, _)| !self.done.contains(i))
            .filter_map(|(i, x)| if let Item::Check { expr, .. } | Item::Require { expr, .. } = x { Some((i, expr)) } else { None })
            .filter(|(_, e)| ready(ev, &written(e), &later))
            .collect();
        self.done.extend(todo.iter().map(|t| t.0));
        // (Those the cache has are quickly said; threads are for the rest.)
        let todo: Vec<&ploceus_lang::ast::Expr> = todo.into_iter().map(|t| t.1).filter(|e| !ev.check_known(e, &written(e))).collect();
        if todo.len() < 2 {
            return;
        }
        each(&todo, |e| {
            ev.copy().check_kept(e, &written(e));
        });
    }
}

/// The place in a file's `items` from which its lines only ask about what is built (checks, and
/// what is read after the build), with at least one check among them and none of them timed:
/// from there on the phases after the build have all they read.
pub(crate) fn asks_only_from<'a>(items: &[Item], written: impl Fn(ploceus_lang::Span) -> &'a str) -> Option<usize> {
    let last = items.iter().rposition(|it| match it {
        Item::Check { expr, .. } | Item::Require { expr, .. } => is_timed(written(expr.span)),
        Item::Settings { .. } | Item::Loads { .. } | Item::Accept { .. } | Item::Hardware { .. } | Item::Weld { .. } | Item::Precise { .. } | Item::Design { .. } | Item::Component(_) => false,
        Item::Param(_) | Item::Let { .. } | Item::Part(_) | Item::Assembly { .. } | Item::Use { .. } | Item::Include { .. } | Item::Sketch { .. } => true,
    })?;
    let from = last + 1;
    let asks = items[from..].iter().any(|it| matches!(it, Item::Check { .. } | Item::Require { .. }));
    (asks && items[..from].iter().any(|it| matches!(it, Item::Part(_)))).then_some(from)
}

/// The phases that look at the finished parts ([`crate::after`]), done by idle threads while
/// the build goes through them in order: each on a copy of its own, for what it leaves in the
/// caches. The build meets a result there, or one being worked out (it then waits for it, and
/// helps), or works it out itself.
pub(crate) struct Phases {
    /// The phase the build is at.
    at: Arc<AtomicUsize>,
    _offer: Option<ploceus_kernel::par::Offer>,
}

/// What is done as one piece: the phase it is for, and those it needs something of.
const PIECES: [(Phase, &[Phase]); 11] = [
    // (The longest first.)
    (Phase::Simulations, &[Phase::Loads]),
    (Phase::Walls, &[]),
    (Phase::Overlaps, &[]),
    (Phase::Uses, &[]),
    // (The nuts and screws of the hardware lines hold the parts it solves together.)
    (Phase::Physics, &[Phase::Hardware, Phase::Loads, Phase::Uses, Phase::Settle]),
    (Phase::Motion, &[]),
    (Phase::Gaps, &[]),
    (Phase::Loops, &[]),
    (Phase::Locked, &[]),
    (Phase::Hardware, &[Phase::Loads]),
    (Phase::Openings, &[Phase::Loads, Phase::Uses]),
];

impl Phases {
    pub fn new(ev: &Ev, src: &str, file: &File, units: &[usize], model: &Model) -> Phases {
        let at = Arc::new(AtomicUsize::new(0));
        if !on() || ploceus_kernel::par::is_spare() {
            return Phases { at, _offer: None };
        }
        // The checks that wait for the loads: those met so far, or (begun early) all there are.
        let asked = if ev.sim_checks.is_empty() { crate::sim::all_checks(ev, file) } else { ev.sim_checks.iter().map(crate::sim::Deferred::copy).collect() };
        let asked: Vec<crate::sim::Deferred> = asked.into_iter().filter(|d| ev.run.wants(&crate::expr::check_text(&d.expr))).collect();
        let given = Arc::new((ev.copy(), src.to_string(), file.clone(), units.to_vec(), model.clone(), Setup::here(), asked));
        let (now, next) = (at.clone(), AtomicUsize::new(0));
        let _offer = ploceus_kernel::par::offer(move || {
            loop {
                let (phase, with) = *PIECES.get(next.fetch_add(1, Ordering::Relaxed))?;
                if phase as usize <= now.load(Ordering::Relaxed)
                    || (given.6.is_empty() && phase == Phase::Simulations)
                    || (matches!(phase, Phase::Simulations | Phase::Physics) && given.0.run.solve == crate::asked::Which::None)
                    || (given.0.parts.len() < 2 && matches!(phase, Phase::Overlaps | Phase::Gaps | Phase::Locked | Phase::Motion | Phase::Loops))
                {
                    continue;
                }
                let given = given.clone();
                return Some(Box::new(move || {
                    let (ev, src, file, units, model, setup, asked) = &*given;
                    setup.run(|| {
                        let mut ev = ev.copy();
                        // Do not run the report builder ten times. Independent
                        // queries can start directly on the finished parts.
                        if phase == Phase::Simulations {
                            crate::sim::rehearse(&mut ev, file, asked);
                        } else if phase == Phase::Gaps {
                            crate::gaps(&ev);
                        } else if phase == Phase::Overlaps {
                            crate::overlaps(&mut ev, file);
                        } else if phase == Phase::Walls {
                            crate::checks::thin_walls(&mut ev, file);
                        } else if phase == Phase::Uses {
                            let (_, meshes) = crate::checks::use_notes(&mut ev);
                            for (i, m) in meshes.iter().enumerate().filter(|(i, _)| !ev.parts[*i].given && !ev.parts[*i].fixed) {
                                crate::printing::part_print(&ev.parts[i], &[], m.as_ref());
                            }
                        } else {
                            crate::after(&mut ev, src, file, units, &mut model.clone(), &|p| p == phase || with.contains(&p), Some(phase));
                        }
                    });
                }));
            }
        });
        Phases { at, _offer }
    }

    /// The phases, started while the build still answers its checks: every part is built and
    /// placed, and the lines left only ask about them (`asks_only_from`). `None` where nothing
    /// is done ahead.
    pub fn early(ev: &Ev, src: &str, file: &File, model: &Model) -> Option<Phases> {
        if !on() || ploceus_kernel::par::is_spare() {
            return None;
        }
        // The parts as the phases meet them once the checks are through.
        let mut then = ev.copy();
        crate::printer_material(&mut then, model);
        if let Some(own) = then.scopes.first_mut() {
            *own = then.vars.clone();
        }
        Some(Phases::new(&then, src, file, &[], model))
    }

    /// The build has come to phase `p`.
    pub fn at(&self, p: Phase) -> bool {
        self.at.store(p as usize, Ordering::Relaxed);
        true
    }
}
