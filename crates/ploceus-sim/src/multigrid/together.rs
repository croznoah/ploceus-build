//! Several loads on the same equations at once. Reading the matrix is what takes the time, so up to
//! [`LANES`] of them go through it side by side: each with the same sums in the same order as when
//! it is alone, so its answer is the same to the last bit whoever else is there. One that comes
//! while others are being solved joins them at their next step.

use super::*;
use ploceus_geom::math::Math;
use std::collections::VecDeque;
use std::sync::mpsc::Sender;

pub(crate) const LANES: usize = 4;
/// The steps whose rate says how many more a load needs.
const LATELY: usize = 15;
/// The same number of each lane.
type W = [f32; LANES];
type D = [f64; LANES];

/// A load to solve for, in the system's own order.
struct Job {
    b: Vec<f64>,
    x: Vec<f64>,
    opts: CgOptions,
    to: Sender<(Vec<f64>, CgReport)>,
}

/// Who waits, and whether somebody is solving.
#[derive(Default)]
pub(super) struct Queue(Mutex<(VecDeque<Job>, bool)>);

impl Queue {
    fn lock(&self) -> std::sync::MutexGuard<'_, (VecDeque<Job>, bool)> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Nobody solves any more: who waits is told (their line goes dead), and sees to it themself.
    fn let_go(&self) {
        *self.lock() = Default::default();
    }
}

/// Conjugate gradients on one load, between two steps.
pub(super) struct Lane {
    pub y: Vec<f64>,
    r: Vec<f64>,
    p: Vec<f64>,
    /// The residual at the last step.
    was: Vec<f64>,
    size: f64,
    enough: f64,
    rr: f64,
    rz: f64,
    it: usize,
    /// The least residual so far, and when. (A solve takes some 60 steps, a hard one 200: 300
    /// without getting closer, it never will.)
    least: (f64, usize),
    opts: CgOptions,
    /// It is over: whether for time.
    over: Option<bool>,
    /// The least residual when it had [`LATELY`] steps to go until it looks.
    lately: f64,
    /// It is to look, after [`LOOK`] steps, whether it had better go on another way.
    looks: bool,
}

/// So many steps with nothing gained, and it is given up. (What is left over grows at first where walls are
/// thin for the size of the part, over hundreds of steps, while the answer comes nearer all along.)
const PATIENCE: usize = 1000;

impl Lane {
    /// `r`: what `y` leaves of the load, which is `size` long.
    pub fn new(y: Vec<f64>, r: Vec<f64>, size: f64, opts: &CgOptions) -> Lane {
        let n = y.len();
        let rr = dot(&r, &r);
        Lane { y, r, p: vec![0.0; n], was: vec![0.0; n], size, enough: (opts.tol * size).powi(2), rr, rz: 1.0, it: 0, least: (rr, 0), opts: opts.clone(), over: None, lately: rr, looks: false }
    }
    /// Whether it needs no further step. (A few always run, so a spent budget still gives a usable
    /// answer.)
    fn done(&mut self, patient: bool) -> bool {
        if self.over.is_none() && !(self.looks && self.it >= LOOK) {
            if !(self.rr > self.enough && self.it < self.opts.max_iter && (patient || self.it < self.least.1 + PATIENCE)) {
                self.over = Some(false);
            } else if self.it >= 8 && self.opts.deadline.is_some_and(|d| Instant::now() > d) {
                self.over = Some(true);
            }
        }
        self.over.is_some() || self.looks && self.it >= LOOK
    }
    pub fn report(&self) -> CgReport {
        CgReport { iterations: self.it, rel_residual: self.rr.sqrt() / self.size, converged: self.rr <= self.enough, timed_out: self.over == Some(true) }
    }
    /// How many more steps it needs at the rate it has gone lately. (The first steps get a residual down
    /// little or not at all: by all of them it seems to need up to three times what it does.)
    fn left(&self) -> f64 {
        let (come, more) = ((self.lately / self.least.0).dln(), (self.least.0 / self.enough).dln());
        if come > 0.0 { LATELY as f64 * more / come } else { 300.0 }.clamp(0.0, 300.0)
    }
    fn stepped(&mut self, rr: f64) {
        self.rr = rr;
        self.it += 1;
        if self.it % 50 == 0 && std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() { eprintln!("R {} {:.2e} least {:.2e}", self.it, rr.sqrt() / self.size, self.least.0.sqrt() / self.size); }
        if rr < 0.98 * self.least.0 {
            self.least = (rr, self.it);
        }
        if self.it == LOOK - LATELY {
            self.lately = self.least.0;
        }
    }
}

/// What the lanes work in.
struct Wide {
    room: [Vec<W>; 6],
    below: Vec<[Vec<W>; 3]>,
    /// `y`, `r`, `p`, `was` and the matrix times `p`.
    of: [Vec<D>; 5],
    desk: [Vec<D>; 2],
}

#[inline(always)]
fn sum3(m: [f64; 3], x: [&D; 3]) -> D {
    std::array::from_fn(|l| m[0] * x[0][l] + m[1] * x[1][l] + m[2] * x[2][l])
}
#[inline(always)]
fn plus(to: &mut D, v: D) {
    (0..LANES).for_each(|l| to[l] += v[l]);
}
#[inline(always)]
unsafe fn read(x: Shared<W>, i: usize) -> F4 {
    unsafe { F4::new(*x.at(i)) }
}
#[inline(always)]
unsafe fn three(x: Shared<W>, i: usize) -> [F4; 3] {
    unsafe { [read(x, 3 * i), read(x, 3 * i + 1), read(x, 3 * i + 2)] }
}
#[inline(always)]
unsafe fn put(x: Shared<W>, i: usize, v: [F4; 3]) {
    unsafe { (0..3).for_each(|d| *x.at(3 * i + d) = v[d].get()) }
}

/// [`dot`] of each lane.
fn dots(a: &[D], b: &[D]) -> D {
    let (ca, cb) = (a.chunks_exact(4), b.chunks_exact(4));
    let mut rest = [std::iter::empty::<f64>().sum::<f64>(); LANES];
    for (x, y) in ca.remainder().iter().zip(cb.remainder()) {
        (0..LANES).for_each(|l| rest[l] += x[l] * y[l]);
    }
    let mut s = [[0.0f64; LANES]; 4];
    for (x, y) in ca.zip(cb) {
        for k in 0..4 {
            (0..LANES).for_each(|l| s[k][l] += x[k][l] * y[k][l]);
        }
    }
    std::array::from_fn(|l| (s[0][l] + s[2][l]) + (s[1][l] + s[3][l]) + rest[l])
}

/// [`dot32`] of `a` with each lane.
fn dots32(a: &[f32], b: &[W]) -> F4 {
    let (ca, cb) = (a.chunks_exact(8), b.chunks_exact(8));
    let mut rest = F4::all(std::iter::empty::<f32>().sum::<f32>());
    for (x, y) in ca.remainder().iter().zip(cb.remainder()) {
        rest = rest.add(F4::all(*x).mul(F4::new(*y)));
    }
    let mut s = [F4::all(0.0); 8];
    for (x, y) in ca.zip(cb) {
        for k in 0..8 {
            s[k] = s[k].add(F4::all(x[k]).mul(F4::new(y[k])));
        }
    }
    s[0].add(s[4]).add(s[1].add(s[5])).add(s[2].add(s[6]).add(s[3].add(s[7]))).add(rest)
}

/// The sums of each lane's parts, in order.
fn total(parts: Vec<D>) -> D {
    std::array::from_fn(|l| parts.iter().map(|p| p[l]).sum())
}

impl Upper {
    /// [`Upper::mul`] of each lane.
    fn mul_wide(&self, x: &[D], y: &mut [D]) {
        let n = 3 * (self.own.len() + self.beyond.len());
        assert!(x.len() == n && y.len() == n && self.near.len() == self.vals.len() && self.ptr.len() == self.own.len() + 1);
        for (r, own) in self.own.iter().enumerate() {
            let i = 3 * r;
            let here = [&x[i], &x[i + 1], &x[i + 2]];
            let mut t: [D; 3] = std::array::from_fn(|d| sum3([own[3 * d], own[3 * d + 1], own[3 * d + 2]], here));
            for q in self.ptr[r] as usize..self.ptr[r + 1] as usize {
                // Safety: `near` are places below `n / 3`, `ptr` ones in `near` (`pattern`).
                unsafe {
                    let j = 3 * *self.near.get_unchecked(q) as usize;
                    let v = self.vals.get_unchecked(q);
                    let there = [x.get_unchecked(j), x.get_unchecked(j + 1), x.get_unchecked(j + 2)];
                    for d in 0..3 {
                        plus(&mut t[d], sum3([v[3 * d], v[3 * d + 1], v[3 * d + 2]], there));
                        plus(y.get_unchecked_mut(j + d), sum3([v[d], v[3 + d], v[6 + d]], here));
                    }
                }
            }
            (0..3).for_each(|d| plus(&mut y[i + d], t[d]));
        }
    }
}

impl Swept {
    /// # Safety
    /// As for [`Swept::times`].
    #[inline(always)]
    unsafe fn times_wide(&self, at: std::ops::Range<u32>, x: Shared<W>) -> [F4; 3] {
        let mut s = [F4::all(0.0); 3];
        unsafe {
            for q in at.start as usize..at.end as usize {
                let v = self.vals.as_ptr().add(q).cast::<i16>();
                let (a, b, c) = (F4::whole(v), F4::whole(v.add(3)), F4::whole(v.add(6)));
                let [d, e, f] = three(x, *self.cols.get_unchecked(q) as usize);
                s[0] = s[0].add(d.by::<0>(a).add(e.by::<0>(b)).add(f.by::<0>(c)));
                s[1] = s[1].add(d.by::<1>(a).add(e.by::<1>(b)).add(f.by::<1>(c)));
                s[2] = s[2].add(d.by::<2>(a).add(e.by::<2>(b)).add(f.by::<2>(c)));
            }
        }
        s
    }
    /// `r`'s step of a sweep, from what is beside it.
    ///
    /// # Safety
    /// As for [`Swept::down`].
    #[inline(always)]
    unsafe fn step_wide(&self, r: usize, i: usize, s: [F4; 3], b: Shared<W>, x: Shared<W>) {
        unsafe {
            let (b, u, v) = (three(b, i), F4::all(self.unit[r]), &self.inverse[r]);
            let s: [F4; 3] = std::array::from_fn(|d| b[d].sub(s[d].mul(u)));
            put(x, i, std::array::from_fn(|d| F4::all(v[d]).mul(s[0]).add(F4::all(v[4 + d]).mul(s[1])).add(F4::all(v[8 + d]).mul(s[2]))));
        }
    }
    /// # Safety
    /// As for [`Swept::down`].
    unsafe fn down_wide(&self, from: usize, b: Shared<W>, x: Shared<W>) {
        for r in 0..self.unit.len() {
            unsafe { self.step_wide(r, from + r, self.times_wide(self.ptr[r][0]..self.ptr[r][1], x), b, x) };
        }
    }
    /// # Safety
    /// As for [`Swept::left`].
    unsafe fn left_wide(&self, from: usize, x: Shared<W>, left: Shared<W>) {
        for r in 0..self.unit.len() {
            unsafe {
                let s = self.times_wide(self.ptr[r][1]..self.ptr[r + 1][0], x);
                put(left, from + r, s.map(|s| s.mul(F4::all(-self.unit[r]))));
            }
        }
    }
    /// # Safety
    /// As for [`Swept::up`].
    unsafe fn up_wide(&self, from: usize, b: Shared<W>, x: Shared<W>) {
        for r in (0..self.unit.len()).rev() {
            unsafe { self.step_wide(r, from + r, self.times_wide(self.ptr[r][0]..self.ptr[r + 1][0], x), b, x) };
        }
    }
}

impl<const R: usize, const C: usize, const H: usize> Rows<R, C, H> {
    /// # Safety
    /// As for [`Rows::times`].
    #[inline(always)]
    unsafe fn times_wide(&self, i: usize, x: Shared<W>) -> [F4; R] {
        let mut s = [F4::all(0.0); R];
        for q in self.ptr[i] as usize..self.ptr[i + 1] as usize {
            unsafe {
                let (v, j) = (self.vals.get_unchecked(q), C * *self.cols.get_unchecked(q) as usize);
                for c in 0..C {
                    let x = read(x, j + c);
                    for r in 0..R {
                        s[r] = s[r].add(F4::all(v[c][r / 4][r % 4]).mul(x));
                    }
                }
            }
        }
        s
    }
    /// [`Rows::put`] of each lane.
    fn put_wide(&self, team: &Team, x: &mut [W], y: &mut [W], by: f32, start: bool) {
        assert!(y.len() == R * self.rows());
        let (x, y) = (Shared::of(x), Shared::of(y));
        let few = if R == 3 { 128 } else { 24 };
        team.run(self.rows().div_ceil(few), |k| {
            for i in k * few..self.rows().min((k + 1) * few) {
                // Safety: each row at its own of `y`; nobody writes to `x`.
                unsafe {
                    for (r, s) in self.times_wide(i, x).into_iter().enumerate() {
                        let to = y.at(R * i + r);
                        let from = if start { F4::new(*to) } else { F4::all(0.0) };
                        *to = from.add(F4::all(by).mul(s)).get();
                    }
                }
            }
        });
    }
}

impl Small {
    /// # Safety
    /// As for [`Small::step`].
    #[inline(always)]
    unsafe fn step_wide(&self, i: usize, b: &[W], s: [F4; 6], x: Shared<W>) {
        let mut to = [F4::all(0.0); 6];
        for c in 0..6 {
            let v = F4::new(b[6 * i + c]).sub(s[c]);
            for r in 0..6 {
                to[r] = to[r].add(F4::all(self.inverse[i][c][r / 4][r % 4]).mul(v));
            }
        }
        (0..6).for_each(|r| unsafe { *x.at(6 * i + r) = to[r].get() });
    }
    fn down_wide(&self, team: &Team, b: &[W], x: &mut [W], left: &mut [W]) {
        let n = self.inverse.len();
        assert!(b.len() == 6 * n && x.len() == 6 * n);
        let to = Shared::of(x);
        // Safety: nobody else is at `x`.
        (0..n).for_each(|i| unsafe { self.step_wide(i, b, self.before.times_wide(i, to), to) });
        self.behind.put_wide(team, x, left, -1.0, false);
    }
    fn up_wide(&self, b: &[W], x: &mut [W]) {
        let n = self.inverse.len();
        assert!(b.len() == 6 * n && x.len() == 6 * n);
        let to = Shared::of(x);
        for i in (0..n).rev() {
            // Safety: nobody else is at `x`.
            unsafe {
                let (p, q) = (self.before.times_wide(i, to), self.behind.times_wide(i, to));
                self.step_wide(i, b, std::array::from_fn(|r| p[r].add(q[r])), to);
            }
        }
    }
}

impl Below {
    fn cycle_wide(&self, team: &Team, k: usize, room: &mut [[Vec<W>; 3]]) {
        let Some((a, (up, down))) = self.levels.get(k).zip(self.ways.between.get(k)) else {
            let (n, [b, x, _]) = (self.last, &mut room[k]);
            for i in 0..n {
                let row = &self.factor[i * n..(i + 1) * n];
                let v = F4::new(b[i]).sub(dots32(&row[..i], &x[..i])).get();
                x[i] = v.map(|v| v / row[i]);
            }
            for i in (0..n).rev() {
                let row = &self.factor_t[i * n..(i + 1) * n];
                let v = F4::new(x[i]).sub(dots32(&row[i + 1..], &x[i + 1..n])).get();
                x[i] = v.map(|v| v / row[i]);
            }
            return;
        };
        let (here, next) = room.split_at_mut(k + 1);
        let [b, x, left] = &mut here[k];
        a.down_wide(team, b, x, left);
        down.put_wide(team, left, &mut next[0][0], 1.0, false);
        self.cycle_wide(team, k + 1, room);
        let (here, next) = room.split_at_mut(k + 1);
        let [b, x, _] = &mut here[k];
        up.put_wide(team, &mut next[0][1], x, 1.0, true);
        a.up_wide(b, x);
    }
}

impl System {
    /// Each of `loads` (what it is, where to start, how near) solved for: by whoever is at these
    /// equations already, or else here, with all that come meanwhile.
    pub(super) fn together(&self, loads: Vec<(Vec<f64>, Vec<f64>, CgOptions)>) -> Vec<(Vec<f64>, CgReport)> {
        let mut answers: Vec<Option<(Vec<f64>, CgReport)>> = loads.iter().map(|_| None).collect();
        // (Once, unless who solves is cut short: spare work is, when nobody wants it any more.)
        while answers.iter().any(|a| a.is_none()) {
            let mut lines = Vec::new();
            let leads = {
                let mut q = self.queue.lock();
                for (k, (b, x, opts)) in loads.iter().enumerate().filter(|(k, _)| answers[*k].is_none()) {
                    let (to, from) = std::sync::mpsc::channel();
                    q.0.push_back(Job { b: b.clone(), x: x.clone(), opts: opts.clone(), to });
                    lines.push((k, from));
                }
                !std::mem::replace(&mut q.1, true)
            };
            if leads {
                struct Lead<'a>(&'a Queue);
                impl Drop for Lead<'_> {
                    fn drop(&mut self) {
                        if std::thread::panicking() {
                            self.0.let_go();
                        }
                    }
                }
                let _lead = Lead(&self.queue);
                Team::with(self.threads, |team| self.lead(team));
            }
            for (k, from) in lines {
                answers[k] = from.recv().ok();
            }
        }
        answers.into_iter().map(|a| a.expect("solved")).collect()
    }

    fn lead(&self, team: &Team) {
        let dbg = std::env::var_os("PLOCEUS_SIM_DEBUG").is_some();
        let t = Instant::now();
        let c = self.ready.get_or_init(|| self.cycle(team));
        let made = t.elapsed();
        // (Links are for one at a time.)
        let most = if self.links.is_empty() { LANES } else { 1 };
        let mut lanes: Vec<(Lane, Sender<(Vec<f64>, CgReport)>)> = Vec::new();
        let mut loads: Vec<Vec<f64>> = Vec::new();
        let (mut one, mut wide) = (None, None);
        let waiting = || !self.queue.lock().0.is_empty();
        loop {
            let new: Vec<Job> = {
                let mut q = self.queue.lock();
                let some = q.0.len().min(most - lanes.len());
                if some == 0 && lanes.is_empty() {
                    q.1 = false;
                    return;
                }
                q.0.drain(..some).collect()
            };
            for j in new {
                match self.start(team, &j.b, j.x, &j.opts) {
                    Ok(mut lane) => {
                        lane.looks = self.shape.is_some();
                        lanes.push((lane, j.to));
                        loads.push(j.b);
                    }
                    Err(done) => { let _ = j.to.send(done); }
                }
            }
            // (Another that comes is let in only where there is room.)
            let room_for = lanes.len() < most;
            match &mut lanes[..] {
                [] => continue,
                [(lane, _)] => {
                    let room = one.get_or_insert_with(|| Room::new(self, Some(c)));
                    self.steps(team, By::Cycle(c), lane, room, None, &|| room_for && waiting());
                }
                some => {
                    let room = wide.get_or_insert_with(|| self.wide(c));
                    self.steps_wide(team, c, &mut some.iter_mut().map(|l| &mut l.0).collect::<Vec<_>>(), room, &|| room_for && waiting());
                }
            }
            let mut k = 0;
            while k < lanes.len() {
                let lane = &mut lanes[k].0;
                if lane.over.is_none() && lane.looks && lane.it >= LOOK {
                    lane.looks = false;
                    if lane.rr > lane.enough && let Some(f) = self.rather(team, lane.left()) {
                        let (size, had) = (lane.size, lane.it);
                        let mut rep = self.by_the_factor(team, f, &loads[k], size, &mut lane.y, &lane.opts);
                        rep.iterations += had;
                        if dbg {
                            eprintln!("multigrid setup {made:?}; pcg {:?} ({had} it, {} with a factor)", t.elapsed() - made, rep.iterations - had);
                        }
                        loads.remove(k);
                        let (lane, to) = lanes.remove(k);
                        let _ = to.send((lane.y, rep));
                        continue;
                    }
                }
                if lanes[k].0.over.is_none() {
                    k += 1;
                    continue;
                }
                loads.remove(k);
                let (lane, to) = lanes.remove(k);
                let rep = lane.report();
                if dbg {
                    eprintln!("multigrid setup {made:?}; pcg {:?} ({} it), {} beside it", t.elapsed() - made, rep.iterations, lanes.len());
                }
                // (Who asked may have gone.)
                let _ = to.send((lane.y, rep));
            }
        }
    }

    /// The first residual; or the answer to nothing.
    #[allow(clippy::type_complexity)]
    pub(super) fn start(&self, team: &Team, b: &[f64], mut y: Vec<f64>, opts: &CgOptions) -> Result<Lane, (Vec<f64>, CgReport)> {
        let from = &self.a.from;
        let of = |k: usize| 3 * from[k]..3 * from[k + 1];
        let size = team.sum(self.a.parts.len(), |k| dot(&b[of(k)], &b[of(k)])).sqrt();
        if size == 0.0 {
            y.fill(0.0);
            return Err((y, CgReport { iterations: 0, rel_residual: 0.0, converged: true, timed_out: false }));
        }
        let mut r = vec![0.0; b.len()];
        self.times(team, &y, &mut r, &mut self.a.desk());
        r.iter_mut().zip(b).for_each(|(r, b)| *r = b - *r);
        Ok(Lane::new(y, r, size, opts))
    }

    /// Steps of one load until it is over, or `stop` says so.
    pub(super) fn steps(&self, team: &Team, by: By, l: &mut Lane, room: &mut Room, aid: Option<Aid>, stop: &dyn Fn() -> bool) {
        let from = &self.a.from;
        let ns = self.a.parts.len();
        let of = |k: usize| 3 * from[k]..3 * from[k + 1];
        let mut desk = self.a.desk();
        let mut q = vec![0.0; l.y.len()];
        let mut helped = if aid.is_some() { (vec![0.0; q.len()], vec![0.0; q.len()]) } else { Default::default() };
        while !l.done(matches!(by, By::Own)) && !stop() {
            let r = &mut l.r;
            // In units of the residual, so nothing gets too small for single precision.
            let unit = l.rr.sqrt();
            match by {
                By::Cycle(c) => self.precondition(team, c, r, 1.0 / unit, room),
                By::Factor(_) => unreachable!("goes its own way"),
                By::Own => {
                    let z = Shared::of(&mut room.x);
                    team.run(ns, |k| {
                        for (i, own) in self.a.parts[k].own.iter().enumerate() {
                            let (v, i) = (inverse(own), 3 * (from[k] + i));
                            for d in 0..3 {
                                // Safety: each block writes its own.
                                unsafe { *z.at(i + d) = ((v[3 * d] * r[i] + v[3 * d + 1] * r[i + 1] + v[3 * d + 2] * r[i + 2]) / unit) as f32 };
                            }
                        }
                    });
                }
            }
            if let Some(aid) = aid {
                self.back_by(team, r, &mut helped.0);
                helped.1.fill(0.0);
                aid(&|n, f| team.run(n, f), &helped.0, &mut helped.1);
                let z = Shared::of(&mut room.x);
                self.from_back(team, &|k, i| unsafe { *z.at(k) += (helped.1[i] / unit) as f32 });
            }
            let z = &room.x;
            // Against the change of the residual: the cycle is symmetric only to about its precision.
            let was = Shared::of(&mut l.was);
            let both = team.map(ns, |k| {
                let (mut now, mut before) = (0.0, 0.0);
                for i in of(k) {
                    let z = z[i] as f64;
                    now += r[i] * z;
                    // Safety: each block at its own.
                    unsafe {
                        before += *was.at(i) * z;
                        *was.at(i) = r[i];
                    }
                }
                (now, before)
            });
            let (now, before) = both.iter().fold((0.0, 0.0), |s, x| (s.0 + x.0, s.1 + x.1));
            let beta = if l.it == 0 { 0.0 } else { unit * (now - before) / l.rz };
            l.rz = unit * now;
            let p = Shared::of(&mut l.p);
            team.run(ns, |k| {
                for i in of(k) {
                    // Safety: each block at its own.
                    unsafe { *p.at(i) = unit * z[i] as f64 + beta * *p.at(i) };
                }
            });
            let p = &l.p;
            self.times(team, p, &mut q, &mut desk);
            let pq = team.sum(ns, |k| dot(&p[of(k)], &q[of(k)]));
            if !(pq > 0.0) {
                l.over = Some(false);
                return;
            }
            let alpha = l.rz / pq;
            let (ty, tr) = (Shared::of(&mut l.y), Shared::of(r));
            let rr = team.sum(ns, |k| {
                let mut s = 0.0;
                for i in of(k) {
                    // Safety: each block at its own.
                    unsafe {
                        *ty.at(i) += alpha * p[i];
                        let v = *tr.at(i) - alpha * q[i];
                        *tr.at(i) = v;
                        s += v * v;
                    }
                }
                s
            });
            l.stepped(rr);
        }
    }

    /// For each number of each node, its place in the system's own order and in the caller's.
    pub(super) fn from_back(&self, team: &Team, each: &(dyn Fn(usize, usize) + Sync)) {
        let old = &self.order.old;
        team.run(old.len().div_ceil(SOME), |k| {
            for q in k * SOME..old.len().min((k + 1) * SOME) {
                (0..3).for_each(|d| each(3 * q + d, 3 * old[q] as usize + d));
            }
        });
    }

    /// Whether they stay stiff every way with `more` of `x` (some way of pushing back less) added to
    /// them: `None` where the steps do not get there. By one solve of a push `b` that has some of
    /// every way in it. While all the steps have met is stiff, what is left over of a way that is not
    /// only grows: so they come to a way that gives, or never to the end. (Not for a factor, which
    /// has steps to spare.)
    pub fn stands(&self, b: &[f64], more: Aid, aid: Option<Aid>, opts: &CgOptions) -> Option<bool> {
        self.under(b, more, aid, opts, None)
    }

    /// [`Self::stands`], and where `b` moves it with that added.
    pub fn under(&self, b: &[f64], more: Aid, aid: Option<Aid>, opts: &CgOptions, mut to: Option<&mut [f64]>) -> Option<bool> {
        if self.plan.is_some() {
            return None;
        }
        let b = self.there(b);
        let from = &self.a.from;
        let of = |k: usize| 3 * from[k]..3 * from[k + 1];
        Team::with(self.threads, |team| {
            let ns = self.a.parts.len();
            let c = self.ready.get_or_init(|| self.cycle(team));
            let mut room = Room::new(self, Some(c));
            let mut desk = self.a.desk();
            let n = b.len();
            let (mut r, mut p, mut q, mut was, mut z) = (b.clone(), vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
            let (mut there, mut back) = (vec![0.0; n], vec![0.0; n]);
            let mut y = if to.is_some() { vec![0.0; n] } else { Vec::new() };
            let sum = |x: &[f64], y: &[f64]| team.sum(ns, |k| dot(&x[of(k)], &y[of(k)]));
            let each = |n: usize, f: &(dyn Fn(usize) + Sync)| team.run(n, f);
            let size = sum(&b, &b).sqrt();
            let mut unit = size;
            let mut rz = 0.0;
            for it in 0..opts.max_iter {
                if unit <= opts.tol * size {
                    if let Some(to) = &mut to {
                        self.back_by(team, &y, to);
                    }
                    return Some(true);
                }
                if opts.deadline.is_some_and(|d| Instant::now() > d) {
                    return None;
                }
                self.precondition(team, c, &r, 1.0 / unit, &mut room);
                // Safety, all through: each block, or node, at its own.
                let to = Shared::of(&mut z);
                team.run(ns, |k| of(k).for_each(|i| unsafe { *to.at(i) = unit * room.x[i] as f64 }));
                if let Some(aid) = aid {
                    self.back_by(team, &r, &mut there);
                    back.fill(0.0);
                    aid(&each, &there, &mut back);
                    self.from_back(team, &|k, i| unsafe { *to.at(k) += back[i] });
                }
                let now = sum(&r, &z);
                let beta = if it == 0 { 0.0 } else { (now - sum(&was, &z)) / rz };
                rz = now;
                let to = Shared::of(&mut p);
                team.run(ns, |k| of(k).for_each(|i| unsafe { *to.at(i) = z[i] + beta * *to.at(i) }));
                self.times(team, &p, &mut q, &mut desk);
                self.back_by(team, &p, &mut there);
                more(&each, &there, &mut back);
                let to = Shared::of(&mut q);
                self.from_back(team, &|k, i| unsafe { *to.at(k) += back[i] });
                let pq = sum(&p, &q);
                if !(pq > 0.0) {
                    return Some(false);
                }
                let alpha = rz / pq;
                let (to, had) = (Shared::of(&mut r), Shared::of(&mut was));
                team.run(ns, |k| of(k).for_each(|i| unsafe {
                    *had.at(i) = *to.at(i);
                    *to.at(i) -= alpha * q[i];
                }));
                if !y.is_empty() {
                    let to = Shared::of(&mut y);
                    team.run(ns, |k| of(k).for_each(|i| unsafe { *to.at(i) += alpha * p[i] }));
                }
                unit = sum(&r, &r).sqrt();
            }
            None
        })
    }

    fn wide(&self, c: &Cycle) -> Wide {
        let (n, nc) = (3 * self.a.nodes(), 3 * self.corner.nodes());
        let v = |n: usize| vec![[0.0f32; LANES]; n];
        let desk = self.a.desk().x.len();
        Wide {
            room: [v(n), v(n), v(n), v(nc), v(nc), v(nc)],
            below: c.below.ways.sizes.iter().map(|&n| [v(n), v(n), v(n)]).collect(),
            of: std::array::from_fn(|_| vec![[0.0; LANES]; n]),
            desk: std::array::from_fn(|_| vec![[0.0; LANES]; desk]),
        }
    }

    /// [`Self::steps`] of several, until one is over or `stop` says so. (A lane with nobody in it
    /// goes along with nothing in it.)
    fn steps_wide(&self, team: &Team, c: &Cycle, lanes: &mut [&mut Lane], w: &mut Wide, stop: &(dyn Fn() -> bool + '_)) {
        let from = &self.a.from;
        let ns = self.a.parts.len();
        let of = |k: usize| 3 * from[k]..3 * from[k + 1];
        let m = lanes.len();
        // Safety (all through): each block at its own.
        {
            let to = w.of.each_mut().map(|v| Shared::of(v));
            let lanes = &*lanes;
            team.run(ns, |k| for i in of(k) {
                let get = |f: &dyn Fn(&Lane) -> f64| -> D { std::array::from_fn(|l| if l < m { f(&*lanes[l]) } else { 0.0 }) };
                unsafe {
                    *to[0].at(i) = get(&|l| l.y[i]);
                    *to[1].at(i) = get(&|l| l.r[i]);
                    *to[2].at(i) = get(&|l| l.p[i]);
                    *to[3].at(i) = get(&|l| l.was[i]);
                }
            });
        }
        let steps = lanes.iter().map(|l| l.it).collect::<Vec<_>>();
        // (Every one of them, so each knows whether it is over.)
        while lanes.iter_mut().filter_map(|l| l.done(false).then_some(())).count() == 0 && !stop() {
            let [y, r, p, was, q] = &mut w.of;
            let each = |f: &dyn Fn(&Lane) -> f64| -> D { std::array::from_fn(|l| if l < m { f(&*lanes[l]) } else { 0.0 }) };
            let unit = each(&|l| l.rr.sqrt());
            self.precondition_wide(team, c, r, unit.map(|u| if u > 0.0 { 1.0 / u } else { 0.0 }), &mut w.room, &mut w.below);
            let z = &w.room[1];
            let to = Shared::of(was);
            let both = team.map(ns, |k| {
                let (mut now, mut before) = ([0.0; LANES], [0.0; LANES]);
                for i in of(k) {
                    let was = unsafe { &mut *to.at(i) };
                    for l in 0..LANES {
                        let z = z[i][l] as f64;
                        now[l] += r[i][l] * z;
                        before[l] += was[l] * z;
                    }
                    *was = r[i];
                }
                (now, before)
            });
            let mut now = [0.0; LANES];
            let mut before = [0.0; LANES];
            both.iter().for_each(|b| { plus(&mut now, b.0); plus(&mut before, b.1) });
            let beta: D = std::array::from_fn(|l| if l >= m || lanes[l].it == 0 { 0.0 } else { unit[l] * (now[l] - before[l]) / lanes[l].rz });
            lanes.iter_mut().enumerate().for_each(|(l, lane)| lane.rz = unit[l] * now[l]);
            let to = Shared::of(p);
            team.run(ns, |k| for i in of(k) {
                let p = unsafe { &mut *to.at(i) };
                (0..LANES).for_each(|l| p[l] = unit[l] * z[i][l] as f64 + beta[l] * p[l]);
            });
            self.a.mul_wide(team, p, q, &mut w.desk);
            let pq = total(team.map(ns, |k| dots(&p[of(k)], &q[of(k)])));
            // (One that cannot go on stays where it is.)
            let alpha: D = std::array::from_fn(|l| if l < m && pq[l] > 0.0 { lanes[l].rz / pq[l] } else { 0.0 });
            let (ty, tr) = (Shared::of(y), Shared::of(r));
            let rr = total(team.map(ns, |k| {
                let mut s = [0.0; LANES];
                for i in of(k) {
                    let (y, r) = unsafe { (&mut *ty.at(i), &mut *tr.at(i)) };
                    for l in 0..LANES {
                        y[l] += alpha[l] * p[i][l];
                        let v = r[l] - alpha[l] * q[i][l];
                        r[l] = v;
                        s[l] += v * v;
                    }
                }
                s
            }));
            for (l, lane) in lanes.iter_mut().enumerate() {
                if pq[l] > 0.0 { lane.stepped(rr[l]) } else { lane.over = Some(false) }
            }
        }
        if lanes.iter().zip(&steps).all(|(l, s)| l.it == *s) {
            return;
        }
        for (l, lane) in lanes.iter_mut().enumerate() {
            let from = &w.of;
            let to = [Shared::of(&mut lane.y), Shared::of(&mut lane.r), Shared::of(&mut lane.p), Shared::of(&mut lane.was)];
            team.run(ns, |k| for i in of(k) {
                (0..4).for_each(|v| unsafe { *to[v].at(i) = from[v][i][l] });
            });
        }
    }

    /// [`Self::precondition`] of each lane.
    fn precondition_wide(&self, team: &Team, c: &Cycle, r: &[D], by: D, room: &mut [Vec<W>; 6], below: &mut [[Vec<W>; 3]]) {
        let ns = c.fine.len();
        let (fa, fc) = (&self.a.from, &self.corner.from);
        let [b, x, left, cb, cx, cleft] = room.each_mut().map(|v| Shared::of(v));
        // Safety, all through: as there.
        for of in &self.order.colours {
            team.run(of.len(), |k| unsafe {
                let k = of.start + k;
                for i in 3 * fa[k]..3 * fa[k + 1] {
                    *b.at(i) = std::array::from_fn(|l| (r[i][l] * by[l]) as f32);
                }
                c.fine[k].down_wide(fa[k], b, x);
            });
        }
        team.run(ns, |k| unsafe { c.fine[k].left_wide(fa[k], x, left) });
        let turn = |m: &[f32; 9], v: [F4; 3]| -> [F4; 3] { std::array::from_fn(|d| F4::all(m[3 * d]).mul(v[0]).add(F4::all(m[3 * d + 1]).mul(v[1])).add(F4::all(m[3 * d + 2]).mul(v[2]))) };
        for (i, m) in &self.held {
            unsafe { put(left, *i as usize, turn(m, three(left, *i as usize))) };
        }
        let half = F4::all(0.5);
        for of in &self.order.colours {
            team.run(of.len(), |k| unsafe {
                let k = of.start + k;
                for i in fc[k]..fc[k + 1] {
                    let own = self.order.new[self.order.corner_old[i] as usize] as usize;
                    let mut s = [F4::all(0.0); 3];
                    for &m in &c.middles.1[c.middles.0[i] as usize..c.middles.0[i + 1] as usize] {
                        let v = three(left, m as usize);
                        s = std::array::from_fn(|d| s[d].add(v[d]));
                    }
                    let v = three(left, own);
                    put(cb, i, std::array::from_fn(|d| v[d].add(s[d].mul(half))));
                }
                c.corner[k].down_wide(fc[k], cb, cx);
            });
        }
        team.run(ns, |k| unsafe { c.corner[k].left_wide(fc[k], cx, cleft) });
        c.below.ways.first_t.put_wide(team, &mut room[5], &mut below[0][0], 1.0, false);
        c.below.cycle_wide(team, 0, below);
        c.below.ways.first.put_wide(team, &mut below[0][1], &mut room[4], 1.0, true);
        let cx = Shared::of(&mut room[4]);
        for of in self.order.colours.iter().rev() {
            team.run(of.len(), |k| unsafe { c.corner[of.start + k].up_wide(fc[of.start + k], cb, cx) });
        }
        let between = |i: usize| -> [F4; 3] {
            let e = self.ends[i];
            unsafe {
                let (p, q) = (three(cx, e[0] as usize), three(cx, e[1] as usize));
                std::array::from_fn(|d| p[d].add(q[d]).mul(half))
            }
        };
        let kept: Vec<(usize, [F4; 3])> = self.held.iter().map(|(i, m)| {
            let (v, x) = (turn(m, between(*i as usize)), unsafe { three(x, *i as usize) });
            (*i as usize, std::array::from_fn(|d| x[d].add(v[d])))
        }).collect();
        team.run(ns, |k| for i in fa[k]..fa[k + 1] {
            let v = between(i);
            unsafe {
                let x3 = three(x, i);
                put(x, i, std::array::from_fn(|d| x3[d].add(v[d])));
            }
        });
        kept.into_iter().for_each(|(i, v)| unsafe { put(x, i, v) });
        for of in self.order.colours.iter().rev() {
            team.run(of.len(), |k| unsafe { c.fine[of.start + k].up_wide(fa[of.start + k], b, x) });
        }
    }
}

impl System {
    /// [`System::mul`] of [`LANES`] at once, `times` over, while no links are in it: each the same to the last bit, in little more than
    /// the time of one. `x(t, v)` is what node `v` has the `t`th time, and `y` is told that time and how to get at what came out.
    #[allow(clippy::type_complexity)]
    pub(crate) fn mul_lanes(&self, times: usize, x: &(dyn Fn(usize, usize) -> [D; 3] + Sync), y: &mut dyn FnMut(usize, &(dyn Fn(usize) -> [D; 3] + Sync))) {
        assert!(self.links.is_empty());
        let (old, new) = (&self.order.old, &self.order.new);
        let v = |n: usize| vec![[0.0; LANES]; n];
        let (n, wide) = (3 * old.len(), self.a.desk().x.len());
        let (mut p, mut q, mut desk) = (v(n), v(n), [v(wide), v(wide)]);
        for t in 0..times {
            Team::with(self.threads, |team| {
                let to = Shared::of(&mut p);
                team.run(old.len().div_ceil(SOME), |k| {
                    for i in k * SOME..old.len().min((k + 1) * SOME) {
                        // Safety: each node has its own place.
                        unsafe { to.part(3 * i..3 * i + 3) }.copy_from_slice(&x(t, old[i] as usize));
                    }
                });
                self.a.mul_wide(team, &p, &mut q, &mut desk);
            });
            y(t, &|v| { let i = 3 * new[v] as usize; [q[i], q[i + 1], q[i + 2]] });
        }
    }
}

impl Matrix {
    /// [`Matrix::mul`] of each lane.
    fn mul_wide(&self, team: &Team, x: &[D], y: &mut [D], desk: &mut [Vec<D>; 2]) {
        let at: Vec<usize> = std::iter::once(0).chain(self.parts.iter().scan(0, |n, s| { *n += 3 * (s.own.len() + s.beyond.len()); Some(*n) })).collect();
        let [dx, dy] = desk.each_mut().map(|v| Shared::of(v));
        let y = Shared::of(y);
        // Safety: as there.
        team.run(self.parts.len(), |k| unsafe {
            let s = &self.parts[k];
            let (dx, dy) = (dx.part(at[k]..at[k + 1]), dy.part(at[k]..at[k + 1]));
            let own = 3 * s.own.len();
            dx[..own].copy_from_slice(&x[3 * self.from[k]..3 * self.from[k] + own]);
            for (to, &j) in dx[own..].chunks_exact_mut(3).zip(&s.beyond) {
                to.copy_from_slice(&x[3 * j as usize..3 * j as usize + 3]);
            }
            dy.fill([0.0; LANES]);
            s.mul_wide(dx, dy);
        });
        team.run(self.parts.len(), |k| unsafe {
            let s = &self.parts[k];
            let to = y.part(3 * self.from[k]..3 * self.from[k + 1]);
            for (i, to) in to.iter_mut().enumerate() {
                *to = *dy.at(at[k] + i);
            }
            for &(q, start, end) in &s.gets {
                let q = q as usize;
                let there = &self.parts[q];
                for h in start as usize..end as usize {
                    let (i, from) = (3 * (there.beyond[h] as usize - self.from[k]), at[q] + 3 * (there.own.len() + h));
                    (0..3).for_each(|d| plus(&mut to[i + d], *dy.at(from + d)));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fea::tests::bent_bar;

    /// The answers to `loads`, each on its own.
    fn alone(system: &dyn Fn() -> System, loads: &[Vec<f64>], opts: &[CgOptions]) -> Vec<(Vec<u64>, usize)> {
        loads.iter().zip(opts).map(|(b, o)| {
            let mut x = vec![0.0; b.len()];
            let rep = system().solve(b, &mut x, o, false);
            assert!(rep.converged && rep.iterations > 10, "{rep:?}");
            (x.iter().map(|v| v.to_bits()).collect(), rep.iterations)
        }).collect()
    }

    /// Whoever is solved for beside it, before or after, a load's answer is the same to the bit.
    #[test]
    fn loads_solved_together_come_out_as_each_alone() {
        for threads in [1, 4] {
            let system = || bent_bar(0.0, threads);
            let n = 3 * system().a.nodes();
            // (More than there are lanes, some of them harder: they come and go at different steps.)
            let loads: Vec<Vec<f64>> = (0..7).map(|k| (0..n).map(|i| ((i * (7919 + 2 * k)) % 13) as f64 - 6.0).collect()).collect();
            let opts: Vec<CgOptions> = (0..7).map(|k| CgOptions { tol: [1e-4, 1e-10, 1e-7][k % 3], threads, ..Default::default() }).collect();
            let want = alone(&system, &loads, &opts);
            let s = system();
            let at_once: Vec<(Vec<u64>, usize)> = std::thread::scope(|scope| {
                let all: Vec<_> = loads.iter().zip(&opts).map(|(b, o)| { let s = &s; scope.spawn(move || {
                    let mut x = vec![0.0; b.len()];
                    let rep = s.solve(b, &mut x, o, false);
                    (x.iter().map(|v| v.to_bits()).collect(), rep.iterations)
                }) }).collect();
                all.into_iter().map(|t| t.join().unwrap()).collect()
            });
            assert!(at_once == want, "{threads} threads, separate callers");
            let one_call = s.together(loads.iter().zip(&opts).map(|(b, o)| (s.there(b), vec![0.0; n], o.clone())).collect());
            for ((y, rep), (bits, its)) in one_call.iter().zip(&want) {
                let mut x = vec![0.0; n];
                s.back(y, &mut x);
                assert!(rep.iterations == *its && x.iter().zip(bits).all(|(a, b)| a.to_bits() == *b), "{threads} threads, one call");
            }
        }
    }

    /// A load that gets on badly goes on with a factor, to the same answer, to the bit whoever is
    /// solved for beside it and on however many threads; what is easy does not.
    #[test]
    fn a_slow_load_goes_on_with_a_factor() {
        use crate::fea::{stiffness, tests::bar};
        let (mesh, c, free) = bar();
        let n = 3 * mesh.nodes.len();
        // Elements thousands of times as stiff as those beside them.
        {
            let blocks = |e: usize| {
                let mut s = stiffness(&mesh, e, &c);
                let by = [1.0, 3e3, 1.0, 4e-3][e * 31 % 4];
                s.quadratic.iter_mut().flatten().chain(s.linear.iter_mut().flatten()).for_each(|x| *x *= by);
                s
            };
            let system = |threads| System::new(&Elements { nodes: n / 3, tets: &mesh.tets, blocks: &blocks, free: &free, at: &mesh.nodes, worth: 0.0, kin: None, last: &[], changes: false }, threads);
            let loads: Vec<Vec<f64>> = (0..5).map(|k| (0..n).map(|i| ((i * (7919 + 2 * k)) % 13) as f64 - 6.0).collect()).collect();
            let opts = |tol| CgOptions { tol, threads: 4, ..Default::default() };
            let solve = |s: &System, b: &[f64], tol: f64| {
                let mut x = vec![0.0; n];
                let rep = s.solve(b, &mut x, &opts(tol), false);
                assert!(rep.converged, "{rep:?}");
                x
            };
            let bits = |x: &[f64]| x.iter().map(|v| v.to_bits()).collect::<Vec<u64>>();
            let want: Vec<Vec<f64>> = loads.iter().map(|b| solve(&system(1), b, 1e-9)).collect();
            let s = system(4);
            let at_once: Vec<Vec<f64>> = std::thread::scope(|scope| {
                let all: Vec<_> = loads.iter().map(|b| scope.spawn(|| solve(&s, b, 1e-9))).collect();
                all.into_iter().map(|t| t.join().unwrap()).collect()
            });
            assert!(s.late_factor.get().is_some(), "none was slow");
            assert!(want.iter().zip(&at_once).all(|(a, b)| bits(a) == bits(b)));
            // Without the way out: the same answer, as near as it was asked for.
            let mut plain = system(4);
            plain.shape = None;
            for (b, x) in loads.iter().zip(&want) {
                let exact = solve(&plain, b, 1e-12);
                let far = exact.iter().zip(x).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max) / exact.iter().fold(0.0, |m: f64, v| m.max(v.abs()));
                assert!(far < 1e-6, "{far}");
            }
        }
        let s = crate::fea::tests::bent_bar(0.0, 4);
        let load: Vec<f64> = (0..n).map(|i| if i % 3 == 2 { 1.0 } else { 0.0 }).collect();
        assert!(s.solve(&load, &mut vec![0.0; n], &CgOptions { tol: 1e-8, ..Default::default() }, false).converged);
        assert!(s.late_factor.get().is_none());
    }

    /// Who waits for a solve that is cut short solves for themself.
    #[test]
    fn a_load_whose_solver_is_gone_is_still_solved() {
        let s = bent_bar(0.0, 1);
        let n = 3 * s.a.nodes();
        let b: Vec<f64> = (0..n).map(|i| ((i * 7919) % 13) as f64 - 6.0).collect();
        s.queue.lock().1 = true;
        std::thread::scope(|scope| {
            let waits = scope.spawn(|| { let mut x = vec![0.0; n]; s.solve(&b, &mut x, &CgOptions { tol: 1e-6, ..Default::default() }, false) });
            while s.queue.lock().0.is_empty() {
                std::thread::yield_now();
            }
            s.queue.let_go();
            assert!(waits.join().unwrap().converged);
        });
        assert!(!s.queue.lock().1);
    }
}
