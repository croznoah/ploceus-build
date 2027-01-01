//! The equations of elasticity on quadratic tetrahedra: put together, and solved by conjugate
//! gradients preconditioned with one V-cycle of multigrid.
//!
//! The levels are the quadratic mesh, its corner nodes (the linear mesh, put together from the same
//! elements), then smoothed aggregation. Each is smoothed by a Gauss-Seidel sweep over its nodes,
//! forwards on the way down and backwards on the way up. A sweep that starts from nothing reads
//! only the part of the matrix before the diagonal, and what it leaves needs only the part behind.
//!
//! Reading the matrix from memory is what takes the time, so little is read: the matrix itself in
//! double precision by its upper half, and the sweeps' copy with 16 bits a number (they only have to
//! be about right). The conjugate gradients, their residual and their tolerance are in double
//! precision, and so is the answer.
//!
//! The mesh is cut into small blocks of nodes, and the blocks coloured so that two of a colour never
//! touch: a sweep goes colour by colour, the blocks of one at once. (Many small ones, so that no
//! thread waits long for another.) Every sum is made in the same order whatever the number of
//! threads, and no fused multiply-add is used here (`direct` uses it everywhere, by hand where the
//! processor has none): the same answer on every machine, to the last bit.

use crate::pool;
use crate::sparse::{CgOptions, CgReport, invert_dense, mat3_inv, mat3_mul};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

type M3 = [f64; 9];

/// Four numbers at a time, the same on every processor (no fused multiply-add).
#[cfg(target_arch = "x86_64")]
mod four {
    use std::arch::x86_64::*;
    #[derive(Clone, Copy)]
    pub struct F4(__m128);
    // (SSE is part of every x86-64 processor.)
    impl F4 {
        #[inline(always)]
        pub fn new(v: [f32; 4]) -> F4 {
            unsafe { F4(_mm_loadu_ps(v.as_ptr())) }
        }
        #[inline(always)]
        pub fn all(v: f32) -> F4 {
            unsafe { F4(_mm_set1_ps(v)) }
        }
        /// # Safety
        /// `p` is good for four numbers.
        #[inline(always)]
        pub unsafe fn whole(p: *const i16) -> F4 {
            unsafe {
                let v = _mm_loadl_epi64(p.cast());
                F4(_mm_cvtepi32_ps(_mm_srai_epi32::<16>(_mm_unpacklo_epi16(v, v))))
            }
        }
        #[inline(always)]
        pub fn mul(self, o: F4) -> F4 {
            unsafe { F4(_mm_mul_ps(self.0, o.0)) }
        }
        /// Times number `L` of `o`.
        #[inline(always)]
        pub fn by<const L: i32>(self, o: F4) -> F4 {
            F4::all(o.get()[L as usize]).mul(self)
        }
        #[inline(always)]
        pub fn add(self, o: F4) -> F4 {
            unsafe { F4(_mm_add_ps(self.0, o.0)) }
        }
        #[inline(always)]
        pub fn sub(self, o: F4) -> F4 {
            unsafe { F4(_mm_sub_ps(self.0, o.0)) }
        }
        #[inline(always)]
        pub fn get(self) -> [f32; 4] {
            let mut v = [0.0; 4];
            unsafe { _mm_storeu_ps(v.as_mut_ptr(), self.0) };
            v
        }
    }
}
#[cfg(target_arch = "aarch64")]
mod four {
    use std::arch::aarch64::*;
    #[derive(Clone, Copy)]
    pub struct F4(float32x4_t);
    impl F4 {
        #[inline(always)]
        pub fn new(v: [f32; 4]) -> F4 {
            unsafe { F4(vld1q_f32(v.as_ptr())) }
        }
        #[inline(always)]
        pub fn all(v: f32) -> F4 {
            unsafe { F4(vdupq_n_f32(v)) }
        }
        /// # Safety
        /// `p` is good for four numbers.
        #[inline(always)]
        pub unsafe fn whole(p: *const i16) -> F4 {
            unsafe { F4(vcvtq_f32_s32(vmovl_s16(vld1_s16(p)))) }
        }
        #[inline(always)]
        pub fn mul(self, o: F4) -> F4 {
            unsafe { F4(vmulq_f32(self.0, o.0)) }
        }
        /// Times number `L` of `o`.
        #[inline(always)]
        pub fn by<const L: i32>(self, o: F4) -> F4 {
            unsafe { F4(vmulq_laneq_f32::<L>(self.0, o.0)) }
        }
        #[inline(always)]
        pub fn add(self, o: F4) -> F4 {
            unsafe { F4(vaddq_f32(self.0, o.0)) }
        }
        #[inline(always)]
        pub fn sub(self, o: F4) -> F4 {
            unsafe { F4(vsubq_f32(self.0, o.0)) }
        }
        #[inline(always)]
        pub fn get(self) -> [f32; 4] {
            let mut v = [0.0; 4];
            unsafe { vst1q_f32(v.as_mut_ptr(), self.0) };
            v
        }
    }
}
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
mod four {
    #[derive(Clone, Copy)]
    pub struct F4([f32; 4]);
    impl F4 {
        #[inline(always)]
        pub fn new(v: [f32; 4]) -> F4 {
            F4(v)
        }
        #[inline(always)]
        pub fn all(v: f32) -> F4 {
            F4([v; 4])
        }
        /// # Safety
        /// `p` is good for four numbers.
        #[inline(always)]
        pub unsafe fn whole(p: *const i16) -> F4 {
            F4(unsafe { p.cast::<[i16; 4]>().read_unaligned() }.map(f32::from))
        }
        #[inline(always)]
        pub fn mul(self, o: F4) -> F4 {
            F4(std::array::from_fn(|i| self.0[i] * o.0[i]))
        }
        /// Times number `L` of `o`.
        #[inline(always)]
        pub fn by<const L: i32>(self, o: F4) -> F4 {
            F4(self.0.map(|v| v * o.0[L as usize]))
        }
        #[inline(always)]
        pub fn add(self, o: F4) -> F4 {
            F4(std::array::from_fn(|i| self.0[i] + o.0[i]))
        }
        #[inline(always)]
        pub fn sub(self, o: F4) -> F4 {
            F4(std::array::from_fn(|i| self.0[i] - o.0[i]))
        }
        #[inline(always)]
        pub fn get(self) -> [f32; 4] {
            self.0
        }
    }
}
use four::F4;

mod gives;
mod together;
pub(crate) use gives::Gives;
pub(crate) use together::LANES;

// ---------------------------------------------------------------------------------------
// Threads that stay for the whole of a solve

/// Threads that take pieces of one short job after another. They look out for the next job
/// without sleeping (a solve has thousands, some microseconds long each); one that is late, or
/// kept from running, only leaves more pieces to the others.
pub(crate) struct Team {
    /// Which job this is (upper half), how many pieces it has and how many are taken.
    next: AtomicU64,
    done: AtomicUsize,
    job: std::cell::UnsafeCell<*const (dyn Fn(usize) + Sync)>,
    stop: AtomicBool,
    broken: AtomicBool,
    alone: bool,
}
// Safety: `job` is written only between jobs, and read only by who has taken a piece of one.
unsafe impl Sync for Team {}

impl Team {
    /// `work` with a team of up to `threads`: those of the program's that are free ([`pool`]).
    pub fn with<R: Send>(threads: usize, work: impl FnOnce(&Team) -> R + Send) -> R {
        fn nothing(_: usize) {}
        // (A slow one keeps the others waiting at the end of every job.)
        let threads = threads.min(pool::strong());
        let team = Team {
            next: AtomicU64::new(0),
            done: AtomicUsize::new(0),
            job: std::cell::UnsafeCell::new(&nothing as &(dyn Fn(usize) + Sync)),
            stop: AtomicBool::new(false),
            broken: AtomicBool::new(false),
            alone: threads <= 1,
        };
        if team.alone {
            return work(&team);
        }
        struct Stop<'a>(&'a Team);
        impl Drop for Stop<'_> {
            fn drop(&mut self) {
                self.0.stop.store(true, Ordering::Release);
            }
        }
        // The first place leads; one that is never filled is missed by nobody.
        let work = Mutex::new(Some(work));
        let mut out = pool::map(threads, |place| {
            if place == 0 {
                let _stop = Stop(&team);
                let work = work.lock().unwrap().take().expect("one leads");
                return Some(work(&team));
            }
            let mut idle = 0;
            while !team.stop.load(Ordering::Acquire) {
                if team.piece() {
                    idle = 0;
                } else if idle < 4000 {
                    idle += 1;
                    std::hint::spin_loop();
                } else {
                    std::thread::yield_now();
                }
            }
            None
        });
        out.swap_remove(0).expect("the leader's answer")
    }
    /// Takes and does one piece; `false` when none is left.
    fn piece(&self) -> bool {
        let mut now = self.next.load(Ordering::Acquire);
        loop {
            let (of, taken) = ((now >> 16) & 0xffff, now & 0xffff);
            if taken >= of {
                return false;
            }
            match self.next.compare_exchange_weak(now, now + 1, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => {
                    struct Done<'a>(&'a Team);
                    impl Drop for Done<'_> {
                        fn drop(&mut self) {
                            if std::thread::panicking() {
                                self.0.broken.store(true, Ordering::Release);
                            }
                            self.0.done.fetch_add(1, Ordering::Release);
                        }
                    }
                    let _done = Done(self);
                    // Safety: this job is not over before this piece is done.
                    unsafe { (**self.job.get())(taken as usize) };
                    return true;
                }
                Err(new) => now = new,
            }
        }
    }
    /// `f` of each of `0..n`, on whoever is free.
    pub fn run(&self, n: usize, f: impl Fn(usize) + Sync) {
        if self.alone || n <= 1 {
            (0..n).for_each(f);
            return;
        }
        assert!(n < 1 << 16);
        let f: &(dyn Fn(usize) + Sync) = &f;
        self.done.store(0, Ordering::Relaxed);
        // Safety: every piece of the last job is done, and nobody takes one of this before `next`
        // says so; `f` outlives the wait below.
        unsafe { *self.job.get() = std::mem::transmute::<&(dyn Fn(usize) + Sync), &'static (dyn Fn(usize) + Sync)>(f) };
        let job = (self.next.load(Ordering::Relaxed) >> 32).wrapping_add(1) & 0xffff_ffff;
        self.next.store(job << 32 | (n as u64) << 16, Ordering::Release);
        while self.piece() {}
        let mut waits = 0;
        while self.done.load(Ordering::Acquire) < n {
            waits += 1;
            if waits < 4000 { std::hint::spin_loop() } else { std::thread::yield_now() }
        }
        assert!(!self.broken.load(Ordering::Acquire), "a piece of the solve failed");
    }
    /// The sum of `f` over `0..n`, added up in order.
    pub fn sum(&self, n: usize, f: impl Fn(usize) -> f64 + Sync) -> f64 {
        let mut parts = vec![0.0; n];
        let to = Shared::of(&mut parts);
        // Safety: each piece writes its own.
        self.run(n, |k| unsafe { *to.at(k) = f(k) });
        parts.iter().sum()
    }
    /// `f` of each of `0..n`, some at a time.
    fn each<R: Send>(&self, n: usize, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
        const RUN: usize = 64;
        self.map(n.div_ceil(RUN), |k| (k * RUN..n.min((k + 1) * RUN)).map(&f).collect::<Vec<R>>()).into_iter().flatten().collect()
    }
    pub fn map<R: Send>(&self, n: usize, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
        let mut out: Vec<Option<R>> = (0..n).map(|_| None).collect();
        let to = Shared::of(&mut out);
        // Safety: each piece writes its own.
        self.run(n, |k| unsafe { *to.at(k) = Some(f(k)) });
        out.into_iter().map(|r| r.expect("every piece is done")).collect()
    }
}

/// A slice the pieces of a job write to, each in its own places (and read where none writes).
pub(crate) struct Shared<T>(*mut T, usize);
impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Shared<T> {}
unsafe impl<T: Send> Send for Shared<T> {}
unsafe impl<T: Send> Sync for Shared<T> {}
impl<T> Shared<T> {
    /// Where it begins, as all of it goes to each thread.
    fn start(self) -> *mut T {
        self.0
    }
    pub fn of(v: &mut [T]) -> Shared<T> {
        Shared(v.as_mut_ptr(), v.len())
    }
    /// # Safety
    /// `i` is in the slice, and no other piece writes there (or reads, when this one writes).
    #[inline(always)]
    pub unsafe fn at(self, i: usize) -> *mut T {
        debug_assert!(i < self.1);
        unsafe { self.0.add(i) }
    }
    /// # Safety
    /// As for [`Self::at`], of all of them.
    pub unsafe fn part<'a>(self, of: std::ops::Range<usize>) -> &'a mut [T] {
        debug_assert!(of.start <= of.end && of.end <= self.1);
        unsafe { std::slice::from_raw_parts_mut(self.0.add(of.start), of.len()) }
    }
    /// # Safety
    /// As for [`Self::at`], but `i` may be the end.
    unsafe fn at_or_end(self, i: usize) -> *mut T {
        debug_assert!(i <= self.1);
        unsafe { self.0.add(i) }
    }
}
impl Shared<f32> {
    /// # Safety
    /// As for [`Shared::at`], for node `i`'s three numbers.
    #[inline(always)]
    unsafe fn get3(self, i: usize) -> F4 {
        unsafe { F4::new([*self.at(3 * i), *self.at(3 * i + 1), *self.at(3 * i + 2), 0.0]) }
    }
    /// # Safety
    /// As for [`Self::get3`].
    #[inline(always)]
    unsafe fn put3(self, i: usize, v: F4) {
        let v = v.get();
        unsafe {
            *self.at(3 * i) = v[0];
            *self.at(3 * i + 1) = v[1];
            *self.at(3 * i + 2) = v[2];
        }
    }
}

// ---------------------------------------------------------------------------------------
// The matrix

/// The rows of one block of nodes: each node's own entry, and its entries with nodes numbered after
/// it (the other half of the matrix is their transpose).
struct Upper {
    own: Vec<M3>,
    vals: Vec<M3>,
    at: std::sync::Arc<Places>,
}

impl std::ops::Deref for Upper {
    type Target = Places;
    fn deref(&self) -> &Places {
        &self.at
    }
}

/// Where an [`Upper`]'s entries are: the same whenever the same elements are put together.
#[derive(Default)]
struct Places {
    ptr: Vec<u32>,
    cols: Vec<u32>,
    /// The nodes of later blocks among `cols`, in order; and each of `cols` as a place among this
    /// block's nodes followed by those.
    beyond: Vec<u32>,
    near: Vec<u32>,
    /// The earlier blocks with nodes of this one in their `beyond`, and where there.
    gets: Vec<(u32, u32, u32)>,
}

/// A level's nodes `from[k]..from[k + 1]` are block `k`.
struct Matrix {
    from: Vec<usize>,
    parts: Vec<Upper>,
}

/// What a product with a [`Matrix`] works in: per block, its nodes and those beyond, in and out.
struct Desk {
    from: Vec<usize>,
    x: Vec<f64>,
    y: Vec<f64>,
}

impl Matrix {
    fn nodes(&self) -> usize {
        self.from[self.parts.len()]
    }
    fn desk(&self) -> Desk {
        let mut from = vec![0];
        for s in &self.parts {
            from.push(from[from.len() - 1] + 3 * (s.own.len() + s.beyond.len()));
        }
        let n = from[self.parts.len()];
        Desk { from, x: vec![0.0; n], y: vec![0.0; n] }
    }
    /// `y = a x`.
    fn mul(&self, team: &Team, x: &[f64], y: &mut [f64], desk: &mut Desk) {
        assert!(x.len() == 3 * self.nodes() && y.len() == x.len());
        let at = &desk.from;
        let (dx, dy, y) = (Shared::of(&mut desk.x), Shared::of(&mut desk.y), Shared::of(y));
        // Safety: each block writes to its own part of the desk, then to its own nodes, from what
        // is on the desk by then.
        team.run(self.parts.len(), |k| unsafe {
            let (s, n) = (&self.parts[k], at[k + 1] - at[k]);
            let (dx, dy) = (std::slice::from_raw_parts_mut(dx.at_or_end(at[k]), n), std::slice::from_raw_parts_mut(dy.at_or_end(at[k]), n));
            let own = 3 * s.own.len();
            dx[..own].copy_from_slice(&x[3 * self.from[k]..3 * self.from[k] + own]);
            for (to, &j) in dx[own..].chunks_exact_mut(3).zip(&s.beyond) {
                to.copy_from_slice(&x[3 * j as usize..3 * j as usize + 3]);
            }
            dy.fill(0.0);
            s.mul(dx, dy);
        });
        team.run(self.parts.len(), |k| unsafe {
            let s = &self.parts[k];
            let to = std::slice::from_raw_parts_mut(y.at_or_end(3 * self.from[k]), 3 * s.own.len());
            to.copy_from_slice(std::slice::from_raw_parts(dy.at_or_end(at[k]), to.len()));
            for &(q, start, end) in &s.gets {
                let q = q as usize;
                let there = &self.parts[q];
                for h in start as usize..end as usize {
                    let (i, from) = (3 * (there.beyond[h] as usize - self.from[k]), at[q] + 3 * (there.own.len() + h));
                    for d in 0..3 {
                        to[i + d] += *dy.at(from + d);
                    }
                }
            }
        });
    }
}

impl Upper {
    /// `y += a x`, by the places of `near`.
    fn mul(&self, x: &[f64], y: &mut [f64]) {
        let n = 3 * (self.own.len() + self.beyond.len());
        assert!(x.len() == n && y.len() == n && self.near.len() == self.vals.len() && self.ptr.len() == self.own.len() + 1);
        let (x, y) = (x.as_ptr(), y.as_mut_ptr());
        // Safety: `near` are places below `n / 3`, `ptr` ones in `near` (`pattern`).
        unsafe {
            for (r, own) in self.own.iter().enumerate() {
                let i = 3 * r;
                let (a, b, c) = (*x.add(i), *x.add(i + 1), *x.add(i + 2));
                let mut t = [
                    own[0] * a + own[1] * b + own[2] * c,
                    own[3] * a + own[4] * b + own[5] * c,
                    own[6] * a + own[7] * b + own[8] * c,
                ];
                let row = *self.ptr.get_unchecked(r) as usize..*self.ptr.get_unchecked(r + 1) as usize;
                // (The same sums in the same order, two at a time.)
                #[cfg(target_arch = "aarch64")]
                {
                    use std::arch::aarch64::*;
                    let (aa, bb, cc) = (vdupq_n_f64(a), vdupq_n_f64(b), vdupq_n_f64(c));
                    let (mut t01, mut t2) = (vld1q_f64(t.as_ptr()), t[2]);
                    for q in row {
                        let j = 3 * *self.near.get_unchecked(q) as usize;
                        let v = self.vals.get_unchecked(q).as_ptr();
                        let (r0, r1, r2) = (vld1q_f64(v), vld1q_f64(v.add(3)), vld1q_f64(v.add(6)));
                        let (v2, v5, v8) = (*v.add(2), *v.add(5), *v.add(8));
                        let (de, f) = (vld1q_f64(x.add(j)), *x.add(j + 2));
                        let c2 = vcombine_f64(vcreate_f64(v2.to_bits()), vcreate_f64(v5.to_bits()));
                        let s = vaddq_f64(vaddq_f64(vmulq_laneq_f64::<0>(vzip1q_f64(r0, r1), de), vmulq_laneq_f64::<1>(vzip2q_f64(r0, r1), de)), vmulq_n_f64(c2, f));
                        t01 = vaddq_f64(t01, s);
                        t2 += vgetq_lane_f64::<0>(r2) * vgetq_lane_f64::<0>(de) + vgetq_lane_f64::<1>(r2) * vgetq_lane_f64::<1>(de) + v8 * f;
                        let g = vaddq_f64(vaddq_f64(vmulq_f64(r0, aa), vmulq_f64(r1, bb)), vmulq_f64(r2, cc));
                        vst1q_f64(y.add(j), vaddq_f64(vld1q_f64(y.add(j)), g));
                        *y.add(j + 2) += v2 * a + v5 * b + v8 * c;
                    }
                    vst1q_f64(t.as_mut_ptr(), t01);
                    t[2] = t2;
                }
                #[cfg(not(target_arch = "aarch64"))]
                for q in row {
                    let j = 3 * *self.near.get_unchecked(q) as usize;
                    let v = self.vals.get_unchecked(q);
                    let (d, e, f) = (*x.add(j), *x.add(j + 1), *x.add(j + 2));
                    t[0] += v[0] * d + v[1] * e + v[2] * f;
                    t[1] += v[3] * d + v[4] * e + v[5] * f;
                    t[2] += v[6] * d + v[7] * e + v[8] * f;
                    *y.add(j) += v[0] * a + v[3] * b + v[6] * c;
                    *y.add(j + 1) += v[1] * a + v[4] * b + v[7] * c;
                    *y.add(j + 2) += v[2] * a + v[5] * b + v[8] * c;
                }
                for d in 0..3 {
                    *y.add(i + d) += t[d];
                }
            }
        }
    }
}

/// The sweeps' copy of one block's rows, both halves of the matrix: the blocks of the nodes swept
/// before each node and behind it, by columns in whole numbers of `unit`.
struct Swept {
    inverse: Vec<[f32; 12]>,
    unit: Vec<f32>,
    /// Where each node's blocks before it begin, and those behind it.
    ptr: Vec<[u32; 2]>,
    cols: Vec<u32>,
    /// One block's worth more at the end, so that four numbers can always be read.
    vals: Vec<[i16; 9]>,
}

/// By columns, as the sweeps have it.
fn inverted(own: &M3) -> [f32; 12] {
    let v = inverse(own).map(|v| v as f32);
    [v[0], v[3], v[6], 0.0, v[1], v[4], v[7], 0.0, v[2], v[5], v[8], 0.0]
}

impl Swept {
    /// Block `k` of `m`.
    fn new(m: &Matrix, k: usize) -> Swept {
        let (from, s) = (m.from[k], &m.parts[k]);
        let n = s.own.len();
        // The entries with nodes numbered before, from the rows of those: by node here.
        let mut low: Vec<Vec<(u32, &M3)>> = vec![Vec::new(); n];
        for q in s.gets.iter().map(|g| g.0 as usize).chain([k]) {
            let (f, s) = (m.from[q], &m.parts[q]);
            for r in 0..s.own.len() {
                for e in s.ptr[r] as usize..s.ptr[r + 1] as usize {
                    if let Some(at) = (s.cols[e] as usize).checked_sub(from).filter(|&at| at < n) {
                        low[at].push(((f + r) as u32, &s.vals[e]));
                    }
                }
            }
        }
        let blocks = s.cols.len() + low.iter().map(Vec::len).sum::<usize>();
        let mut out = Swept { inverse: Vec::with_capacity(n), unit: Vec::with_capacity(n), ptr: Vec::with_capacity(n + 1), cols: Vec::with_capacity(blocks), vals: Vec::with_capacity(blocks + 1) };
        let mut behind: Vec<(u32, M3)> = Vec::new();
        for r in 0..n {
            let mut most = 0.0f64;
            let mut size = |b: &M3| b.iter().for_each(|v| most = most.max(v.abs()));
            low[r].iter().for_each(|(_, b)| size(b));
            let row = s.ptr[r] as usize..s.ptr[r + 1] as usize;
            s.vals[row.clone()].iter().for_each(&mut size);
            let per = if most > 0.0 { 32767.0 / most } else { 0.0 };
            out.unit.push((most / 32767.0) as f32);
            let first = out.cols.len() as u32;
            behind.clear();
            let mut put = |j: u32, b: M3| {
                if (j as usize) < from + r {
                    out.cols.push(j);
                    out.vals.push(b.map(|v| (v * per).round() as i16));
                } else {
                    behind.push((j, b));
                }
            };
            // (By columns: a block's transpose by rows.)
            low[r].iter().for_each(|&(j, b)| put(j, *b));
            row.for_each(|e| put(s.cols[e], turned(&s.vals[e])));
            out.ptr.push([first, out.cols.len() as u32]);
            for (j, b) in &behind {
                out.cols.push(*j);
                out.vals.push(b.map(|v| (v * per).round() as i16));
            }
            out.inverse.push(inverted(&s.own[r]));
        }
        out.ptr.push([out.cols.len() as u32; 2]);
        out.vals.push([0; 9]);
        out
    }
    /// The blocks `at` times `x`, in units.
    ///
    /// # Safety
    /// `at` are entries of this block, `x` has three numbers per node of the level, and nobody writes
    /// to those of these blocks' nodes.
    #[inline(always)]
    unsafe fn times(&self, at: std::ops::Range<u32>, x: Shared<f32>) -> F4 {
        let mut s = F4::all(0.0);
        unsafe {
            for q in at.start as usize..at.end as usize {
                let j = 3 * *self.cols.get_unchecked(q) as usize;
                let v = self.vals.as_ptr().add(q).cast::<i16>();
                let a = F4::whole(v).mul(F4::all(*x.at(j)));
                let b = F4::whole(v.add(3)).mul(F4::all(*x.at(j + 1)));
                let c = F4::whole(v.add(6)).mul(F4::all(*x.at(j + 2)));
                s = s.add(a.add(b).add(c));
            }
        }
        s
    }
    #[inline(always)]
    fn solve(&self, r: usize, s: F4) -> F4 {
        let (v, s) = (&self.inverse[r], s.get());
        let col = |c: usize| F4::new([v[c], v[c + 1], v[c + 2], v[c + 3]]);
        col(0).mul(F4::all(s[0])).add(col(4).mul(F4::all(s[1]))).add(col(8).mul(F4::all(s[2])))
    }
    /// The sweep forwards on `a x = b` from nothing.
    ///
    /// # Safety
    /// `from` is this block's first node; `b` and `x` are the level's; the colours before this
    /// block's are done, and nobody is at a block that touches it.
    unsafe fn down(&self, from: usize, b: Shared<f32>, x: Shared<f32>) {
        for r in 0..self.unit.len() {
            unsafe {
                let s = self.times(self.ptr[r][0]..self.ptr[r][1], x).mul(F4::all(self.unit[r]));
                x.put3(from + r, self.solve(r, b.get3(from + r).sub(s)));
            }
        }
    }
    /// What the sweep forwards has left of `b`.
    ///
    /// # Safety
    /// As for [`Self::down`], with every block done.
    unsafe fn left(&self, from: usize, x: Shared<f32>, left: Shared<f32>) {
        for r in 0..self.unit.len() {
            unsafe { left.put3(from + r, self.times(self.ptr[r][1]..self.ptr[r + 1][0], x).mul(F4::all(-self.unit[r]))) };
        }
    }
    /// The sweep backwards on `a x = b` from `x`.
    ///
    /// # Safety
    /// As for [`Self::down`], the last colour first.
    unsafe fn up(&self, from: usize, b: Shared<f32>, x: Shared<f32>) {
        for r in (0..self.unit.len()).rev() {
            unsafe {
                let s = self.times(self.ptr[r][0]..self.ptr[r + 1][0], x).mul(F4::all(self.unit[r]));
                x.put3(from + r, self.solve(r, b.get3(from + r).sub(s)));
            }
        }
    }
}

#[inline]
fn turned(b: &M3) -> M3 {
    [b[0], b[3], b[6], b[1], b[4], b[7], b[2], b[5], b[8]]
}

/// A diagonal block's inverse (by its diagonal alone if it has none).
fn inverse(b: &M3) -> M3 {
    mat3_inv(b).unwrap_or_else(|| std::array::from_fn(|t| if t % 4 == 0 && b[t].abs() > 0.0 { 1.0 / b[t] } else { 0.0 }))
}

// ---------------------------------------------------------------------------------------
// Coarse levels: small blocks

/// `to += by x y`, a number of `by` to a row.
#[inline(always)]
fn plus_product<const R: usize, const C: usize, const D: usize>(to: &mut [[f64; D]; R], x: &[[f64; C]; R], y: &[[f64; D]; C], by: &[f64; R]) {
    let mut sum = *to;
    for r in 0..R {
        for k in 0..C {
            let f = by[r] * x[r][k];
            for d in 0..D {
                sum[r][d] += f * y[k][d];
            }
        }
    }
    *to = sum;
}

/// Rows of a [`Bsr`] being made: where each column is in the last of them, if it is there.
struct Row<const R: usize, const C: usize> {
    start: usize,
    at: Vec<u32>,
    cols: Vec<u32>,
    vals: Vec<[[f64; C]; R]>,
}

impl<const R: usize, const C: usize> Row<R, C> {
    /// The row's block in column `c`.
    #[inline(always)]
    fn at(&mut self, c: usize) -> &mut [[f64; C]; R] {
        let mut k = self.at[c] as usize;
        if k < self.start || self.at[c] == u32::MAX {
            k = self.cols.len();
            self.at[c] = k as u32;
            self.cols.push(c as u32);
            self.vals.push([[0.0; C]; R]);
        }
        &mut self.vals[k]
    }
}

/// Rows of `R` by `C` blocks.
#[derive(Clone)]
struct Bsr<const R: usize, const C: usize> {
    /// Block columns.
    width: usize,
    ptr: Vec<u32>,
    cols: Vec<u32>,
    vals: Vec<[[f64; C]; R]>,
}

impl<const R: usize, const C: usize> Bsr<R, C> {
    fn rows(&self) -> usize {
        self.ptr.len() - 1
    }
    fn row(&self, i: usize) -> impl Iterator<Item = (usize, &[[f64; C]; R])> {
        let r = self.ptr[i] as usize..self.ptr[i + 1] as usize;
        self.cols[r.clone()].iter().map(|&c| c as usize).zip(&self.vals[r])
    }
    /// Rows made by `row(i, to)`, which adds blocks up by column ([`Row::at`]).
    fn build(team: &Team, rows: usize, width: usize, row: impl Fn(usize, &mut Row<R, C>) + Sync) -> Bsr<R, C> {
        let run = (rows / 64).clamp(4, 48);
        // (Where each column is: as wide as the whole matrix, and handed on from piece to piece. A new one for each was gigabytes to clear.)
        let spare: Mutex<Vec<Vec<u32>>> = Mutex::new(Vec::new());
        let some = team.map(rows.div_ceil(run), |k| {
            let at = spare.lock().unwrap().pop().unwrap_or_else(|| vec![u32::MAX; width]);
            let mut to = Row { start: 0, at, cols: Vec::new(), vals: Vec::new() };
            let mut ptr = Vec::with_capacity(run);
            for i in k * run..rows.min((k + 1) * run) {
                to.start = to.cols.len();
                row(i, &mut to);
                ptr.push(to.cols.len() as u32);
            }
            to.cols.iter().for_each(|&c| to.at[c as usize] = u32::MAX);
            spare.lock().unwrap().push(to.at);
            Bsr { width, ptr, cols: to.cols, vals: to.vals }
        });
        // (Each piece to its own place at once: one after the other that took longer than making them.)
        let mut ptr = Vec::with_capacity(rows + 1);
        ptr.push(0u32);
        let mut from = Vec::with_capacity(some.len());
        for s in &some {
            let at = *ptr.last().expect("one at the least");
            from.push(at as usize);
            ptr.extend(s.ptr.iter().map(|p| at + p));
        }
        let all = ptr[rows] as usize;
        let (mut cols, mut vals): (Vec<u32>, Vec<[[f64; C]; R]>) = (Vec::with_capacity(all), Vec::with_capacity(all));
        let (to, put) = (Shared(cols.as_mut_ptr(), all), Shared(vals.as_mut_ptr(), all));
        team.run(some.len(), |k| {
            let s = &some[k];
            // Safety: the pieces lie one after the other, each in its own place, and are as many as there is room for.
            unsafe {
                std::ptr::copy_nonoverlapping(s.cols.as_ptr(), to.start().add(from[k]), s.cols.len());
                std::ptr::copy_nonoverlapping(s.vals.as_ptr(), put.start().add(from[k]), s.vals.len());
            }
        });
        // Safety: every piece is there.
        unsafe {
            cols.set_len(all);
            vals.set_len(all);
        }
        Bsr { width, ptr, cols, vals }
    }
    fn times<const D: usize>(&self, team: &Team, b: &Bsr<C, D>) -> Bsr<R, D> {
        Bsr::build(team, self.rows(), b.width, |i, put| {
            for (j, x) in self.row(i) {
                for (c, y) in b.row(j) {
                    plus_product(put.at(c), x, y, &[1.0; R]);
                }
            }
        })
    }
    fn turned(&self) -> Bsr<C, R> {
        let mut ptr = vec![0u32; self.width + 1];
        self.cols.iter().for_each(|&c| ptr[c as usize + 1] += 1);
        for i in 0..self.width {
            ptr[i + 1] += ptr[i];
        }
        let mut fill = ptr.clone();
        let mut cols = vec![0; self.cols.len()];
        let mut vals = vec![[[0.0; R]; C]; self.cols.len()];
        for i in 0..self.rows() {
            for (c, v) in self.row(i) {
                let k = fill[c] as usize;
                fill[c] += 1;
                cols[k] = i as u32;
                vals[k] = std::array::from_fn(|a| std::array::from_fn(|b| v[b][a]));
            }
        }
        Bsr { width: self.rows(), ptr, cols, vals }
    }
}

/// Such rows in single precision, each block by columns, for the cycles: `R` numbers a column in
/// `H` fours.
#[derive(Default)]
struct Rows<const R: usize, const C: usize, const H: usize> {
    ptr: Vec<u32>,
    cols: Vec<u32>,
    vals: Vec<[[[f32; 4]; H]; C]>,
}

impl<const R: usize, const C: usize, const H: usize> Rows<R, C, H> {
    /// The blocks of each row that are `kept`.
    fn of(team: &Team, a: &Bsr<R, C>, kept: impl Fn(usize, usize) -> bool + Sync) -> Rows<R, C, H> {
        let kept = &kept;
        let few = |i: usize| a.cols[a.ptr[i] as usize..a.ptr[i + 1] as usize].iter().filter(|&&j| kept(i, j as usize)).count();
        Rows::made(team, a.rows(), few, |i| a.row(i).filter(move |b| kept(i, b.0)).map(|(j, b)| (j, *b)))
    }
    /// `n` rows of `few(i)` blocks each.
    fn made<I: Iterator<Item = (usize, [[f64; C]; R])>>(team: &Team, n: usize, few: impl Fn(usize) -> usize, row: impl Fn(usize) -> I + Sync) -> Rows<R, C, H> {
        let mut ptr = Vec::with_capacity(n + 1);
        ptr.push(0u32);
        for i in 0..n {
            ptr.push(ptr[i] + few(i) as u32);
        }
        let all = ptr[n] as usize;
        let (mut cols, mut vals) = (vec![0u32; all], vec![[[[0.0f32; 4]; H]; C]; all]);
        let (to, put) = (Shared::of(&mut cols), Shared::of(&mut vals));
        let some = n.div_ceil(4096).max(64);
        team.run(n.div_ceil(some), |k| {
            for i in some * k..n.min(some * k + some) {
                for (q, (j, v)) in (ptr[i] as usize..ptr[i + 1] as usize).zip(row(i)) {
                    // Safety: each row writes to its own.
                    unsafe {
                        *to.at(q) = j as u32;
                        *put.at(q) = std::array::from_fn(|c| std::array::from_fn(|h| std::array::from_fn(|r| if 4 * h + r < R { v[4 * h + r][c] as f32 } else { 0.0 })));
                    }
                }
            }
        });
        Rows { ptr, cols, vals }
    }
    fn rows(&self) -> usize {
        self.ptr.len() - 1
    }
    /// Row `i` times `x`.
    ///
    /// # Safety
    /// `x` has `C` numbers per column, and nobody writes to those of this row's.
    #[inline(always)]
    unsafe fn times(&self, i: usize, x: Shared<f32>) -> [F4; H] {
        let mut s = [F4::all(0.0); H];
        for q in self.ptr[i] as usize..self.ptr[i + 1] as usize {
            unsafe {
                let (v, j) = (self.vals.get_unchecked(q), C * *self.cols.get_unchecked(q) as usize);
                for c in 0..C {
                    let x = F4::all(*x.at(j + c));
                    for h in 0..H {
                        s[h] = s[h].add(F4::new(v[c][h]).mul(x));
                    }
                }
            }
        }
        s
    }
    /// `y = start + by a x`, each piece some rows.
    fn put(&self, team: &Team, x: &mut [f32], y: &mut [f32], by: f32, start: bool) {
        assert!(y.len() == R * self.rows());
        let (x, y) = (Shared::of(x), Shared::of(y));
        let few = if R == 3 { 128 } else { 24 };
        team.run(self.rows().div_ceil(few), |k| {
            for i in k * few..self.rows().min((k + 1) * few) {
                // Safety: each row at its own of `y`; nobody writes to `x`.
                unsafe {
                    let s = self.times(i, x).map(|s| s.get());
                    for r in 0..R {
                        let to = y.at(R * i + r);
                        *to = if start { *to } else { 0.0 } + by * s[r / 4][r % 4];
                    }
                }
            }
        });
    }
}

/// In no group.
const NO: u32 = u32::MAX;

/// Nodes grouped with those they are strongly joined to (a block is strong from `theta` of the two
/// diagonals' geometric mean): which group each is in, and how many there are. Nodes that cannot
/// move (`fixed`) are in none.
fn groups<const N: usize>(team: &Team, a: &Bsr<N, N>, theta: f64, fixed: impl Fn(usize) -> bool) -> (Vec<u32>, usize) {
    let n = a.rows();
    let size = |v: &[[f64; N]; N]| v.iter().flatten().map(|x| x * x).sum::<f64>().sqrt();
    let own: Vec<f64> = team.each(n, |i| a.row(i).find(|b| b.0 == i).map_or(0.0, |b| size(b.1)));
    let strong: Vec<Vec<u32>> = team.each(n, |i| a.row(i).filter(|&(j, v)| j != i && size(v) >= theta * (own[i] * own[j]).sqrt()).map(|b| b.0 as u32).collect());
    let mut of = vec![NO; n];
    let mut count = 0;
    // Around each node with all its strong neighbours still free.
    for i in 0..n {
        if of[i] == NO && !strong[i].is_empty() && strong[i].iter().all(|&j| of[j as usize] == NO) {
            of[i] = count;
            strong[i].iter().for_each(|&j| of[j as usize] = count);
            count += 1;
        }
    }
    // The rest with a neighbour's, then by themselves.
    let first = of.clone();
    for i in 0..n {
        if of[i] == NO && let Some(&j) = strong[i].iter().find(|&&j| first[j as usize] != NO) {
            of[i] = first[j as usize];
        }
    }
    for i in 0..n {
        if of[i] == NO && !fixed(i) {
            of[i] = count;
            for &j in &strong[i] {
                if of[j as usize] == NO {
                    of[j as usize] = count;
                }
            }
            count += 1;
        }
    }
    (of, count as usize)
}

/// A coarse level's matrix for its sweeps: what is before each row's own block, and behind it.
struct Small {
    before: Rows<6, 6, 2>,
    behind: Rows<6, 6, 2>,
    /// By columns.
    inverse: Vec<[[[f32; 4]; 2]; 6]>,
}

impl Small {
    fn new(team: &Team, a: &Bsr<6, 6>) -> Small {
        let inverse = team
            .each(a.rows(), |i| {
                let own = a.row(i).find(|b| b.0 == i).map_or([[0.0; 6]; 6], |b| *b.1);
                let mut m = own.as_flattened().to_vec();
                let v: [[f64; 6]; 6] = if invert_dense(&mut m, 6) {
                    std::array::from_fn(|r| std::array::from_fn(|c| m[6 * r + c]))
                } else {
                    std::array::from_fn(|r| std::array::from_fn(|c| if r == c && own[r][r].abs() > 0.0 { 1.0 / own[r][r] } else { 0.0 }))
                };
                std::array::from_fn(|c| std::array::from_fn(|h| std::array::from_fn(|r| if 4 * h + r < 6 { v[4 * h + r][c] as f32 } else { 0.0 })))
            });
        Small { before: Rows::of(team, a, |i, j| j < i), behind: Rows::of(team, a, |i, j| j > i), inverse }
    }
    /// Row `i`'s step of a sweep: `x` there from `b` less `s`.
    ///
    /// # Safety
    /// `b` and `x` have six numbers per row.
    #[inline(always)]
    unsafe fn step(&self, i: usize, b: &[f32], s: [F4; 2], x: Shared<f32>) {
        let s = s.map(|s| s.get());
        let mut to = [F4::all(0.0); 2];
        for c in 0..6 {
            let v = F4::all(b[6 * i + c] - s[c / 4][c % 4]);
            for h in 0..2 {
                to[h] = to[h].add(F4::new(self.inverse[i][c][h]).mul(v));
            }
        }
        let to = to.map(|s| s.get());
        (0..6).for_each(|r| unsafe { *x.at(6 * i + r) = to[r / 4][r % 4] });
    }
    /// The sweep forwards from nothing, and what it leaves.
    fn down(&self, team: &Team, b: &[f32], x: &mut [f32], left: &mut [f32]) {
        let n = self.inverse.len();
        assert!(b.len() == 6 * n && x.len() == 6 * n);
        let to = Shared::of(x);
        // Safety: nobody else is at `x`.
        (0..n).for_each(|i| unsafe { self.step(i, b, self.before.times(i, to), to) });
        self.behind.put(team, x, left, -1.0, false);
    }
    fn up(&self, b: &[f32], x: &mut [f32]) {
        let n = self.inverse.len();
        assert!(b.len() == 6 * n && x.len() == 6 * n);
        let to = Shared::of(x);
        for i in (0..n).rev() {
            // Safety: nobody else is at `x`.
            unsafe {
                let (p, q) = (self.before.times(i, to), self.behind.times(i, to));
                self.step(i, b, [p[0].add(q[0]), p[1].add(q[1])], to);
            }
        }
    }
}

/// The ways between the levels under the corner nodes. They go by the parts themselves, and by nothing that ties them together or
/// holds them by springs: so they are the same however often that changes. (By the ties too, each corner of a seat had a part in
/// dozens of groups, and each round of the contact took longer to make the levels than to solve. And two parts that move as one are
/// moved so exactly.)
struct Ways {
    /// From the first of them to the corner nodes, and back.
    first: Rows<3, 6, 1>,
    first_t: Rows<6, 3, 2>,
    /// To each from the next, and down.
    between: Vec<(Rows<6, 6, 2>, Rows<6, 6, 2>)>,
    sizes: Vec<usize>,
}

/// The same in full, and what is on each level of the parts themselves: for what ties them to be added to.
struct Exact {
    first: Bsr<3, 6>,
    first_t: Bsr<6, 3>,
    own: Vec<Bsr<6, 6>>,
    between: Vec<(Bsr<6, 6>, Bsr<6, 6>)>,
}

/// The levels under the corner nodes.
struct Below {
    ways: std::sync::Arc<Ways>,
    levels: Vec<Small>,
    /// The last one's matrix as its Cholesky factor by rows, and that turned.
    factor: Vec<f32>,
    factor_t: Vec<f32>,
    last: usize,
    slack: Slack,
}

/// [`System::slack`] for the corners.
#[derive(Default)]
struct Slack {
    /// The corners that have any.
    at: Vec<u32>,
    rows: Rows<3, 3, 1>,
    /// The [`WIDE`] links: each corner's share in how far they come apart, and in how they pull.
    wide: Vec<Vec<(u32, [f32; 9], [f32; 9])>>,
}

impl Slack {
    fn add(&self, team: &Team, x: Shared<f32>, y: Shared<f32>) {
        team.run(self.at.len().div_ceil(128), |k| {
            for &i in &self.at[128 * k..self.at.len().min(128 * k + 128)] {
                // Safety: each row at its own of `y`; nobody writes to `x`.
                unsafe {
                    let [s] = self.rows.times(i as usize, x);
                    y.put3(i as usize, y.get3(i as usize).add(s));
                }
            }
        });
        for of in &self.wide {
            let mut pull = [0.0f32; 3];
            for (i, _, gs) in of {
                // Safety: nobody else is at work.
                let v: [f32; 3] = std::array::from_fn(|d| unsafe { *x.at(3 * *i as usize + d) });
                (0..3).for_each(|c| pull[c] += gs[c] * v[0] + gs[3 + c] * v[1] + gs[6 + c] * v[2]);
            }
            for (i, g, _) in of {
                (0..3).for_each(|r| unsafe { *y.at(3 * *i as usize + r) -= g[3 * r] * pull[0] + g[3 * r + 1] * pull[1] + g[3 * r + 2] * pull[2] });
            }
        }
    }
}

/// One coarsening: the way up from groups of `a`'s nodes, the matrix between those, and what they
/// can do as a rigid whole. `rigid`: the same for `a`'s nodes.
fn coarsen<const N: usize>(team: &Team, a: &Bsr<N, N>, rigid: &[[[f64; 6]; N]], theta: f64) -> (Bsr<N, 6>, Bsr<6, 6>, Vec<[[f64; 6]; 6]>) {
    let n = a.rows();
    let (of, count) = groups(team, a, theta, |i| rigid[i].as_flattened().iter().all(|&v| v == 0.0));
    let mut members: Vec<Vec<u32>> = vec![Vec::new(); count];
    of.iter().enumerate().filter(|g| *g.1 != NO).for_each(|(i, &g)| members[g as usize].push(i as u32));
    // Each group's rigid motions made orthonormal; what is no motion of its own is left out.
    let mut t = vec![[[0.0; 6]; N]; n];
    let mut coarse = vec![[[0.0; 6]; 6]; count];
    for (m, coarse) in members.iter().zip(&mut coarse) {
        let mut q: Vec<[f64; 6]> = m.iter().flat_map(|&i| rigid[i as usize]).collect();
        for c in 0..6 {
            let norm = |q: &[[f64; 6]]| q.iter().map(|r| r[c] * r[c]).sum::<f64>().sqrt();
            let whole = norm(&q);
            for _ in 0..2 {
                for p in 0..c {
                    let h: f64 = q.iter().map(|r| r[p] * r[c]).sum();
                    q.iter_mut().for_each(|r| r[c] -= h * r[p]);
                    coarse[p][c] += h;
                }
            }
            let left = norm(&q);
            if left > 1e-8 * whole.max(1e-300) {
                q.iter_mut().for_each(|r| r[c] /= left);
                coarse[c][c] = left;
            } else {
                q.iter_mut().for_each(|r| r[c] = 0.0);
            }
        }
        for (k, &i) in m.iter().enumerate() {
            t[i as usize].copy_from_slice(&q[N * k..N * k + N]);
        }
    }
    // Smoothed: less `w` of the diagonal's inverse times the matrix times it.
    let inv: Vec<[f64; N]> = (0..n).map(|i| a.row(i).find(|b| b.0 == i).map_or([0.0; N], |b| std::array::from_fn(|r| if b.1[r][r].abs() > 0.0 { 1.0 / b.1[r][r] } else { 0.0 }))).collect();
    let w = 4.0 / (3.0 * largest(team, a, &inv).max(1e-300));
    let p = Bsr::<N, 6>::build(team, n, count, |i, put| {
        if of[i] == NO {
            return;
        }
        *put.at(of[i] as usize) = t[i];
        let less = inv[i].map(|d| -(w * d));
        for (j, v) in a.row(i).filter(|b| of[b.0] != NO) {
            plus_product(put.at(of[j] as usize), v, &t[j], &less);
        }
    });
    let mut next = p.turned().times(team, &a.times(team, &p));
    // What a group cannot do on its own has nothing in the matrix: held.
    for i in 0..count {
        for q in next.ptr[i] as usize..next.ptr[i + 1] as usize {
            if next.cols[q] as usize == i {
                let v = &mut next.vals[q];
                (0..6).filter(|&r| !(coarse[i][r][r] > 0.0)).for_each(|r| v[r][r] = 1.0);
            }
        }
    }
    (p, next, coarse)
}

/// About the largest eigenvalue of `inv` (a diagonal) times `a`, by a few power steps.
fn largest<const N: usize>(team: &Team, a: &Bsr<N, N>, inv: &[[f64; N]]) -> f64 {
    let n = a.rows();
    let mut x: Vec<[f64; N]> = (0..n).map(|i| std::array::from_fn(|r| 1.0 + (((N * i + r) * 2654435761) % 1000) as f64 / 1000.0)).collect();
    let mut most = 1.0;
    for _ in 0..8 {
        let y: Vec<[f64; N]> = team.each(n, |i| {
            let mut s = [0.0; N];
            for (j, v) in a.row(i) {
                for r in 0..N {
                    for k in 0..N {
                        s[r] += v[r][k] * x[j][k];
                    }
                }
            }
            std::array::from_fn(|r| s[r] * inv[i][r])
        });
        let norm = |v: &[[f64; N]]| v.iter().flatten().map(|x| x * x).sum::<f64>().sqrt();
        let (ny, nx) = (norm(&y), norm(&x));
        if ny == 0.0 || nx == 0.0 {
            break;
        }
        most = ny / nx;
        x = y;
        x.iter_mut().flatten().for_each(|v| *v /= ny);
    }
    most
}

/// The last level has at most this many blocks (a dense solve).
const LAST: usize = 48;
/// From where two groups of a coarse level are strongly joined: the first of these by which it gets smaller.
/// (Vanek, Mandel and Brezina 1996 ask for half as much from level to level.)
const STRONG: [f64; 4] = [0.04, 0.02, 0.01, 0.0];
/// How much of a coarse level the next one is at the most, if any of those does it. (On that tube 0.7 took 37 s
/// to set up, 0.35 took 9 to 34 and a fifth 6 to 10.)
const ENOUGH: f64 = 0.2;

impl Ways {
    /// `a` is between the corners in another order: corner `place[i]` in its row `i`.
    fn new(team: &Team, a: &Bsr<3, 3>, rigid: &[[[f64; 6]; 3]], place: &[u32]) -> (Ways, Exact) {
        let (p, mut m, mut rigid) = coarsen(team, a, rigid, 0.08);
        let mut row = vec![0u32; place.len()];
        place.iter().enumerate().for_each(|(i, &c)| row[c as usize] = i as u32);
        let mut first = Bsr::<3, 6> { width: p.width, ptr: vec![0], cols: Vec::new(), vals: Vec::new() };
        for &i in &row {
            p.row(i as usize).for_each(|(c, v)| {
                first.cols.push(c as u32);
                first.vals.push(*v);
            });
            first.ptr.push(first.cols.len() as u32);
        }
        let mut ways = Ways { first: Rows::of(team, &first, |_, _| true), first_t: Rows::of(team, &first.turned(), |_, _| true), between: Vec::new(), sizes: vec![6 * m.rows()] };
        let mut exact = Exact { first_t: p.turned(), first: p, own: Vec::new(), between: Vec::new() };
        while m.rows() > LAST && exact.between.len() < 8 {
            // (Where too little is that strongly joined to get smaller by, what is joined less will do. A level
            // that hardly shrinks fills up, and what is left at the end goes into one dense solve: a tube of
            // thin wall came to one of 6,804 that took minutes.)
            let mut least: Option<(Bsr<6, 6>, Bsr<6, 6>, Vec<[[f64; 6]; 6]>)> = None;
            for theta in STRONG {
                let c = coarsen(team, &m, &rigid, theta);
                if least.as_ref().is_none_or(|l| c.1.rows() < l.1.rows()) {
                    least = Some(c);
                }
                if least.as_ref().is_some_and(|l| l.1.rows() as f64 <= ENOUGH * m.rows() as f64) {
                    break;
                }
            }
            let Some((p, next, r)) = least.filter(|l| l.1.rows() as f64 <= 0.7 * m.rows() as f64) else { break };
            let down = p.turned();
            ways.between.push((Rows::of(team, &p, |_, _| true), Rows::of(team, &down, |_, _| true)));
            exact.own.push(std::mem::replace(&mut m, next));
            exact.between.push((p, down));
            rigid = r;
            ways.sizes.push(6 * m.rows());
        }
        exact.own.push(m);
        (ways, exact)
    }
}

/// A link's spring, and how far each group's six ways take it apart.
type Grouped = ([[f64; 3]; 3], std::collections::BTreeMap<usize, [[f64; 6]; 3]>);

impl Below {
    /// `tied`: what links and springs add between the corners, in the order `exact` was made in (the upper half of each block).
    fn new(team: &Team, ways: std::sync::Arc<Ways>, exact: &Exact, tied: Option<(Bsr<6, 3>, Vec<Grouped>)>, slack: Slack) -> Below {
        let joined = tied.is_some();
        let mut tied = tied.map(|(t, wide)| {
            let t = exact.first_t.times(team, &Bsr::<3, 6>::build(team, t.rows(), exact.first.width, |i, put| {
                for (j, x) in t.row(i) {
                    for (c, y) in exact.first.row(j) {
                        plus_product(put.at(c), &[x[0], x[1], x[2]], y, &[1.0; 3]);
                    }
                }
            }));
            if wide.is_empty() {
                return t;
            }
            Bsr::<6, 6>::build(team, t.rows(), t.width, |i, put| {
                t.row(i).for_each(|(j, b)| *put.at(j) = *b);
                for (spring, of) in &wide {
                    let Some(own) = of.get(&i) else { continue };
                    let mut pulls = [[0.0; 3]; 6];
                    plus_product(&mut pulls, &std::array::from_fn(|r| std::array::from_fn(|c| own[c][r])), spring, &[1.0; 6]);
                    of.iter().for_each(|(&j, b)| plus_product(put.at(j), &pulls, b, &[1.0; 6]));
                }
            })
        });
        let mut levels = Vec::new();
        let with = |own: &Bsr<6, 6>, tied: &Bsr<6, 6>| Bsr::<6, 6>::build(team, own.rows(), own.width, |i, put| {
            own.row(i).for_each(|(j, b)| *put.at(j) = *b);
            for (j, b) in tied.row(i) {
                let to = put.at(j);
                (0..6).for_each(|r| (0..6).for_each(|c| to[r][c] += b[r][c]));
            }
        });
        for (own, (up, down)) in exact.own.iter().zip(&exact.between) {
            levels.push(match &tied {
                Some(t) => Small::new(team, &with(own, t)),
                None => Small::new(team, own),
            });
            tied = tied.map(|t| down.times(team, &t.times(team, up)));
        }
        let own = exact.own.last().expect("one at the least");
        let n = 6 * own.rows();
        let mut dense = vec![0.0; n * n];
        for m in std::iter::once(own).chain(&tied) {
            for i in 0..m.rows() {
                for (j, v) in m.row(i) {
                    for r in 0..6 {
                        dense[(6 * i + r) * n + 6 * j..(6 * i + r) * n + 6 * j + 6].iter_mut().zip(&v[r]).for_each(|(d, v)| *d += v);
                    }
                }
            }
        }
        if joined {
            (0..n).for_each(|i| dense[i * n + i] *= 1.0 + PROP);
        }
        let most = (0..n).map(|i| dense[i * n + i].abs()).fold(0.0, f64::max);
        crate::sparse::cholesky(&mut dense, n, most);
        let factor = dense.iter().map(|&v| v as f32).collect();
        let factor_t = (0..n * n).map(|k| dense[(k % n) * n + k / n] as f32).collect();
        Below { ways, levels, factor, factor_t, last: n, slack }
    }
    /// One cycle from level `k` on `b`, its answer in `x`.
    fn cycle(&self, team: &Team, k: usize, room: &mut [[Vec<f32>; 3]]) {
        let Some((a, (up, down))) = self.levels.get(k).zip(self.ways.between.get(k)) else {
            let (n, [b, x, _]) = (self.last, &mut room[k]);
            for i in 0..n {
                let row = &self.factor[i * n..(i + 1) * n];
                x[i] = (b[i] - dot32(&row[..i], &x[..i])) / row[i];
            }
            for i in (0..n).rev() {
                let row = &self.factor_t[i * n..(i + 1) * n];
                x[i] = (x[i] - dot32(&row[i + 1..], &x[i + 1..n])) / row[i];
            }
            return;
        };
        let (here, next) = room.split_at_mut(k + 1);
        let [b, x, left] = &mut here[k];
        a.down(team, b, x, left);
        down.put(team, left, &mut next[0][0], 1.0, false);
        self.cycle(team, k + 1, room);
        let (here, next) = room.split_at_mut(k + 1);
        let [b, x, _] = &mut here[k];
        up.put(team, &mut next[0][1], x, 1.0, true);
        a.up(b, x);
    }
}

// ---------------------------------------------------------------------------------------
// Putting it together

/// The order of a mesh's nodes: block by block and colour by colour, a block's corners outwards
/// from the edge of the mesh, each followed by the middles of its sides to corners after it.
struct Order {
    /// Per level (every node, corners): new number by old, old by new, and where each block begins.
    new: Vec<u32>,
    old: Vec<u32>,
    from: Vec<usize>,
    /// (A middle has no number among the corners.)
    corner_new: Vec<u32>,
    corner_old: Vec<u32>,
    corner_from: Vec<usize>,
    /// Where each corner (by its new number) comes going outwards from the edge of the mesh.
    ring: Vec<u32>,
    /// Which blocks are of each colour, in one piece.
    colours: Vec<std::ops::Range<usize>>,
}

/// Corners in a block, at most.
const BLOCK: usize = 64;

/// The edge each middle node (4 to 9) of an element is on.
pub(crate) const EDGES: [(usize, usize); 6] = [(0, 1), (1, 2), (0, 2), (0, 3), (1, 3), (2, 3)];

/// How many nodes one piece takes where each has next to nothing to do.
const SOME: usize = 2048;

/// A link between more corners than this is not written out between each two of them. (A screw's head is held to thousands at once:
/// four of them came to ten million blocks, and a joint's rounds took twice as long as without all this.)
const WIDE: usize = 48;

/// How much of what stands for the links on each corner alone is left in the coarse levels with the links themselves. (A shaft pressed into a ring
/// it does not rub on is free to turn in it: with none of it that turning was held by next to nothing there, what is rounded in single precision
/// turned it, and the conjugate gradients took a thousand steps and did not settle. They take 45 with this, and as many with a hundred times
/// as much or a tenth.)
const HOLD: f64 = 1e-5;
/// And how much more than it is the coarsest level is held where parts are joined, of its own stiffness. (A part that only just touches others
/// is held by next to nothing as a whole, which [`HOLD`] takes its share of. An oak shelf resting on two rods was pushed so far by what is
/// rounded in single precision that nothing else came through: the conjugate gradients stood still from the fortieth step to the thousandth, at
/// 5e-5 of the load. They take 16 with this, and with a tenth of it 26. What the parts do as a whole comes from [`crate::spine`].)
const PROP: f64 = 1e-5;

/// See [`System::ties_of_corners`].
struct CornerTies {
    /// To be taken off: where each corner's row begins, and there the column, which of [`System::lumps`] and how much of that.
    less_ptr: Vec<u32>,
    less: Vec<(u32, u32, f64)>,
    pulls: Vec<Vec<(u32, M3, M3)>>,
    /// Of each corner, its links and which of theirs it is.
    ptr: Vec<u32>,
    of: Vec<(u32, u32)>,
}

impl CornerTies {
    /// What is to be taken off in corner `i`'s row.
    fn less_of<'a>(&'a self, lumps: &'a [(u32, M3)], i: usize) -> impl Iterator<Item = (usize, [[f64; 3]; 3])> + 'a {
        self.less[self.less_ptr[i] as usize..self.less_ptr[i + 1] as usize].iter().map(|&(j, of, f)| {
            let m = &lumps[of as usize].1;
            (j as usize, std::array::from_fn(|r| std::array::from_fn(|c| -f * m[3 * r + c])))
        })
    }

    /// What the links are in corner `i`'s row, with the column of each: those that are not [`WIDE`].
    fn add(&self, i: usize, mut to: impl FnMut(usize, &[[f64; 3]; 3])) {
        for &(k, a) in &self.of[self.ptr[i] as usize..self.ptr[i + 1] as usize] {
            let link = &self.pulls[k as usize];
            if link.len() > WIDE {
                continue;
            }
            let gs = &link[a as usize].2;
            for (j, g, _) in link {
                to(*j as usize, &std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|t| gs[3 * r + t] * g[3 * c + t]).sum())));
            }
        }
    }
}

/// What is added up at some of many nodes.
struct Sums {
    /// Where each node's is, or none.
    at: Vec<u32>,
    of: Vec<M3>,
}

impl Sums {
    fn of(nodes: usize) -> Sums {
        Sums { at: vec![u32::MAX; nodes], of: Vec::new() }
    }
    fn plus(&mut self, v: u32, m: &M3, f: f64) {
        let at = &mut self.at[v as usize];
        if *at == u32::MAX {
            *at = self.of.len() as u32;
            self.of.push([0.0; 9]);
        }
        let to = &mut self.of[*at as usize];
        (0..9).for_each(|t| to[t] += f * m[t]);
    }
    /// By the nodes' numbers.
    fn sorted(&self) -> impl Iterator<Item = (u32, &M3)> {
        self.at.iter().enumerate().filter(|a| *a.1 != u32::MAX).map(|(v, &at)| (v as u32, &self.of[at as usize]))
    }
}

/// From how many links on they are added up node by node, on all threads.
const MANY_LINKS: usize = 2000;

/// The links of each node that has any: each such node with where its own begin, and there the link and how much the node counts in it.
fn by_node(links: &Links, nodes: usize) -> (Vec<(u32, u32)>, Vec<(u32, f64)>) {
    let mut ptr = vec![0u32; nodes + 1];
    links.nodes.iter().for_each(|n| ptr[n.node as usize + 1] += 1);
    (0..nodes).for_each(|i| ptr[i + 1] += ptr[i]);
    let of = (0..nodes).filter(|&i| ptr[i + 1] > ptr[i]).map(|i| (i as u32, ptr[i])).collect();
    let mut tied = vec![(0, 0.0); ptr[nodes] as usize];
    for q in 0..links.len() {
        for n in links.nodes(q) {
            let to = &mut ptr[n.node as usize];
            tied[*to as usize] = (q as u32, n.share);
            *to += 1;
        }
    }
    (of, tied)
}

/// What a system is made from.
pub struct Elements<'a> {
    pub nodes: usize,
    /// Four corners, then the middles of [`EDGES`].
    pub tets: &'a [[u32; 10]],
    /// An element's 55 blocks from its `a`th node to its `b`th, `a <= b` by rows, and the ten of the
    /// straight linear element on its corners.
    pub blocks: &'a (dyn Fn(usize) -> Element + Sync),
    /// Each node's projector onto the directions it is free in.
    pub free: &'a [M3],
    /// Where the nodes are.
    pub at: &'a [[f64; 3]],
    /// How much work a factor of them is worth ([`worth`]).
    pub worth: f64,
    /// The order the nodes are eliminated in, for whoever makes the equations of the same elements
    /// and links again and again: found the first time.
    pub kin: Option<&'a Kin>,
    /// Nodes to be left to the end, their numbers going up ([`System::seen`]).
    pub last: &'a [u32],
    /// What holds or links them will change ([`System::relink`]).
    pub changes: bool,
}

/// What [`System`]s of the same elements share, and the pairs of nodes that any of them links.
#[derive(Default)]
pub struct Kin {
    pub links: Vec<Vec<u32>>,
    plan: std::sync::OnceLock<Option<std::sync::Arc<crate::direct::Plan>>>,
    layout: std::sync::OnceLock<Layout>,
    /// Without a factor, and with one, which has no use for it.
    corner: [std::sync::OnceLock<Pattern<6>>; 2],
}

impl Kin {
    pub fn of(links: Vec<Vec<u32>>) -> Kin {
        Kin { links, ..Default::default() }
    }
}

/// A spring between two spots, each somewhere among nodes.
#[derive(Clone, Default, PartialEq)]
pub struct Link {
    /// Each node and how much it counts: on one side more than nothing, on the other less.
    pub nodes: Vec<(u32, f64)>,
    pub spring: [f64; 9],
}

/// Many of them in one piece, by the system's own numbers. (Each by itself, the solver waited longer for them than it was at work on them.)
#[derive(Default)]
struct Links {
    /// Where each one's nodes begin, and where the last one's end.
    ptr: Vec<u32>,
    nodes: Vec<Tied>,
    springs: Vec<M3>,
}

/// A node of a link, how much it counts, and whether it is free to go any way.
#[derive(Clone, Copy, Default)]
struct Tied {
    node: u32,
    loose: bool,
    share: f64,
}

impl Links {
    fn of(links: &[Link], new: &[u32], free: &[M3]) -> Links {
        let mut ptr = Vec::with_capacity(links.len() + 1);
        ptr.push(0u32);
        links.iter().for_each(|l| ptr.push(ptr[ptr.len() - 1] + l.nodes.len() as u32));
        let mut nodes = vec![Tied::default(); ptr[links.len()] as usize];
        let to = Shared::of(&mut nodes);
        pool::map(links.len().div_ceil(SOME), |k| {
            for q in k * SOME..links.len().min((k + 1) * SOME) {
                // Safety: each link's own.
                let to = unsafe { to.part(ptr[q] as usize..ptr[q + 1] as usize) };
                for (to, &(v, share)) in to.iter_mut().zip(&links[q].nodes) {
                    let node = new[v as usize];
                    *to = Tied { node, loose: crate::sparse::is_identity(&free[node as usize]), share };
                }
            }
        });
        Links { ptr, nodes, springs: links.iter().map(|l| l.spring).collect() }
    }
    fn len(&self) -> usize {
        self.springs.len()
    }
    fn is_empty(&self) -> bool {
        self.springs.is_empty()
    }
    #[inline]
    fn nodes(&self, q: usize) -> &[Tied] {
        &self.nodes[self.ptr[q] as usize..self.ptr[q + 1] as usize]
    }
    /// What link `q` pulls with where the nodes are `at`.
    #[inline]
    fn pull(&self, q: usize, free: &[M3], at: impl Fn(u32) -> [f64; 3]) -> [f64; 3] {
        let mut apart = [0.0; 3];
        for t in self.nodes(q) {
            let v = if t.loose { at(t.node) } else { times3(&free[t.node as usize], at(t.node)) };
            (0..3).for_each(|d| apart[d] += t.share * v[d]);
        }
        times3(&self.springs[q], apart)
    }
    /// What it puts between two of its nodes.
    fn block(&self, q: usize, a: usize, b: usize, free: &[M3]) -> M3 {
        let (i, j) = (self.nodes(q)[a], self.nodes(q)[b]);
        mat3_mul(&mat3_mul(&free[i.node as usize], &self.springs[q]), &free[j.node as usize]).map(|v| i.share * j.share * v)
    }
}

#[inline]
fn times3(m: &M3, v: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|r| m[3 * r] * v[0] + m[3 * r + 1] * v[1] + m[3 * r + 2] * v[2])
}

/// How many multiplications a node a factor may take to make, by how often and how exactly the
/// equations are to be solved: it costs more to make than multigrid does, and next to nothing after.
/// (Measured on parts of 7,000 to 55,000 nodes; a slender part takes some 50,000 a node, a lump of
/// as many nodes a million.)
pub mod worth {
    /// For a load or a few, to eight figures.
    pub const ONCE: f64 = 2.5e5;
    /// The same on a mesh with nearly flat elements, which multigrid takes twice the steps over.
    pub const POOR: f64 = 4e5;
    /// Several times, each time a little different ([`super::Kin`]).
    pub const AGAIN: f64 = 4e5;
    /// As often, from near the answer and to four figures.
    pub const ROUGHLY: f64 = 1e5;
    /// Some twenty times or more.
    pub const OFTEN: f64 = 3e6;
    /// Some fifty times, where each takes multigrid over a hundred steps: how parts buckle together.
    pub const SEARCH: f64 = 2e7;
    /// Whatever it takes: one layer of elements, which multigrid takes hundreds of steps over (its
    /// coarse meshes hardly bend) and a factor next to nothing.
    pub const LAYER: f64 = f64::INFINITY;
    /// The same with no thought to its size but whether there is memory for it: what the steps got
    /// nowhere with (thin walls, on several levels).
    pub const LAST: f64 = -1.0;
}

/// No factor of more multiplications than this: it would be over a gigabyte.
const MOST: f64 = 1.2e11;
/// Of this many for what is solved some twenty times or more: a thin cup of 400,000 nodes, whose every
/// solve takes steps half a minute.
const MOST_OFTEN: f64 = 1.5e12;
/// Nor of more than this where nothing else gets there.
const MOST_AT_LAST: f64 = 6e12;
/// After this many steps a load looks how far it has come.
const LOOK: usize = 30;
/// The most steps by a factor of what the equations were before; then they get their own.
const BY_THE_OLD: usize = 10;
/// What a step costs beside a factor, in multiplications a node.
const STEP: f64 = 6e3;

/// An element's stiffness ([`Elements::blocks`]).
pub struct Element {
    pub quadratic: [M3; 55],
    pub linear: [M3; 10],
    /// Its sides are bent: `linear` is not quite what it is to its corners.
    pub curved: bool,
}

/// An element's stiffness to moves of its corners, each middle going with half of its two ends (as
/// far as it is free to: `held`).
fn restricted<'a>(k: &[M3; 55], held: impl Fn(usize) -> Option<&'a M3>) -> [M3; 10] {
    let mut to = [[0.0; 9]; 10];
    let ends = |a: usize| if a < 4 { [(a, 0.5), (a, 0.5)] } else { [(EDGES[a - 4].0, 0.5), (EDGES[a - 4].1, 0.5)] };
    for a in 0..10 {
        for b in a..10 {
            let mut m = k[upper_index(10, a, b)];
            if let Some(p) = held(a) {
                m = mat3_mul(p, &m);
            }
            if let Some(p) = held(b) {
                m = mat3_mul(&m, p);
            }
            for (p, f) in ends(a) {
                for (q, g) in ends(b) {
                    // Block (a, b) at (p, q), and off the diagonal its transpose at (q, p).
                    if p <= q {
                        let to = &mut to[upper_index(4, p, q)];
                        (0..9).for_each(|t| to[t] += f * g * m[t]);
                    }
                    if a != b && q <= p {
                        let (to, m) = (&mut to[upper_index(4, q, p)], turned(&m));
                        (0..9).for_each(|t| to[t] += f * g * m[t]);
                    }
                }
            }
        }
    }
    to
}

/// Where block (a, b) of `n` nodes' upper half is, `a <= b`.
#[inline(always)]
pub const fn upper_index(n: usize, a: usize, b: usize) -> usize {
    a * n - a * (a + 1) / 2 + b
}

fn order(e: &Elements) -> Order {
    // Corner to corner, along the sides: corners by a number of their own.
    let mut id = vec![u32::MAX; e.nodes];
    e.tets.iter().flat_map(|t| &t[..4]).for_each(|&c| id[c as usize] = 0);
    let mut nc = 0;
    let mut corners = Vec::new();
    for (i, id) in id.iter_mut().enumerate().filter(|c| *c.1 == 0) {
        *id = nc as u32;
        corners.push(i as u32);
        nc += 1;
    }
    let mut ends = vec![([0u32; 2], u32::MAX); e.nodes];
    for t in e.tets {
        for (k, &(a, b)) in EDGES.iter().enumerate() {
            ends[t[4 + k] as usize] = ([id[t[a] as usize], id[t[b] as usize]], t[4 + k]);
        }
    }
    ends.retain(|e| e.1 != u32::MAX);
    let mut ptr = vec![0u32; nc + 1];
    ends.iter().flat_map(|e| &e.0).for_each(|&c| ptr[c as usize + 1] += 1);
    for i in 0..nc {
        ptr[i + 1] += ptr[i];
    }
    let mut fill = ptr.clone();
    let mut side = vec![(0u32, 0u32); 2 * ends.len()];
    for &([a, b], m) in &ends {
        for (a, b) in [(a, b), (b, a)] {
            side[fill[a as usize] as usize] = (b, m);
            fill[a as usize] += 1;
        }
    }
    let sides = |c: u32| &side[ptr[c as usize] as usize..ptr[c as usize + 1] as usize];
    let spread = |start: u32, seen: &mut [bool], out: &mut Vec<u32>| {
        let mut from = out.len();
        seen[start as usize] = true;
        out.push(start);
        while from < out.len() {
            let to = out.len();
            for k in from..to {
                for &(j, _) in sides(out[k]) {
                    if !std::mem::replace(&mut seen[j as usize], true) {
                        out.push(j);
                    }
                }
            }
            from = to;
        }
    };
    let mut corner_old = Vec::with_capacity(nc);
    let (mut seen, mut tried) = (vec![false; nc], vec![false; nc]);
    for s in 0..nc as u32 {
        if !seen[s as usize] {
            // From the far side of the piece `s` is in.
            let mut all = Vec::new();
            spread(s, &mut tried, &mut all);
            spread(all[all.len() - 1], &mut seen, &mut corner_old);
        }
    }
    let mut rank = vec![0u32; nc];
    corner_old.iter().enumerate().for_each(|(k, &c)| rank[c as usize] = k as u32);
    // Halved across its longest side until every block is small enough.
    let mut blocks: Vec<Vec<u32>> = Vec::new();
    let mut todo = vec![corner_old];
    while let Some(mut b) = todo.pop() {
        if b.len() <= BLOCK {
            b.sort_unstable_by_key(|&c| rank[c as usize]);
            blocks.push(b);
            continue;
        }
        let at = |c: u32, d: usize| e.at[corners[c as usize] as usize][d];
        let wide = |d: usize| {
            let (lo, hi) = b.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &c| (lo.min(at(c, d)), hi.max(at(c, d))));
            hi - lo
        };
        let w = [wide(0), wide(1), wide(2)];
        let d = if w[0] >= w[1] && w[0] >= w[2] { 0 } else if w[1] >= w[2] { 1 } else { 2 };
        let half = b.len() / 2;
        b.select_nth_unstable_by(half, |&p, &q| at(p, d).total_cmp(&at(q, d)).then(p.cmp(&q)));
        let rest = b.split_off(half);
        todo.push(rest);
        todo.push(b);
    }
    // Two with nodes in one element touch. Each gets the colour with least in it so far.
    let mut block_of = vec![0u32; nc];
    blocks.iter().enumerate().for_each(|(k, b)| b.iter().for_each(|&c| block_of[c as usize] = k as u32));
    let mut touch: Vec<Vec<u32>> = vec![Vec::new(); blocks.len()];
    for t in e.tets {
        let b = [0, 1, 2, 3].map(|k| block_of[id[t[k] as usize] as usize]);
        for p in 0..4 {
            for q in 0..4 {
                if b[p] != b[q] && !touch[b[p] as usize].contains(&b[q]) {
                    touch[b[p] as usize].push(b[q]);
                }
            }
        }
    }
    let mut most: Vec<usize> = (0..blocks.len()).collect();
    most.sort_by_key(|&k| std::cmp::Reverse(touch[k].len()));
    let mut colour = vec![usize::MAX; blocks.len()];
    let mut held: Vec<usize> = Vec::new();
    for k in most {
        let free = (0..held.len()).filter(|&c| touch[k].iter().all(|&o| colour[o as usize] != c)).min_by_key(|&c| (held[c], c));
        colour[k] = free.unwrap_or_else(|| {
            held.push(0);
            held.len() - 1
        });
        held[colour[k]] += blocks[k].len();
    }
    let mut by_colour: Vec<usize> = (0..blocks.len()).collect();
    by_colour.sort_by_key(|&k| (colour[k], k));
    let mut colours = Vec::new();
    let mut done = 0;
    for c in 0..held.len() {
        let end = done + colour.iter().filter(|&&x| x == c).count();
        colours.push(done..end);
        done = end;
    }
    let (mut corner_old, mut corner_from) = (Vec::with_capacity(nc), vec![0]);
    for &k in &by_colour {
        corner_old.extend_from_slice(&blocks[k]);
        corner_from.push(corner_old.len());
    }
    let mut corner_new = vec![0; nc];
    corner_old.iter().enumerate().for_each(|(k, &c)| corner_new[c as usize] = k as u32);
    let mut old = Vec::with_capacity(e.nodes);
    let mut from = vec![0];
    for b in corner_from.windows(2) {
        for k in b[0]..b[1] {
            let c = corner_old[k];
            old.push(corners[c as usize]);
            old.extend(sides(c).iter().filter(|s| corner_new[s.0 as usize] > k as u32).map(|s| s.1));
        }
        from.push(old.len());
    }
    assert_eq!(old.len(), e.nodes, "every node is a corner or the middle of a side");
    let ring = corner_old.iter().map(|&c| rank[c as usize]).collect();
    let (corner_old, corner_new) = (
        corner_old.iter().map(|&c| corners[c as usize]).collect(),
        id.iter().map(|&c| if c == u32::MAX { c } else { corner_new[c as usize] }).collect(),
    );
    let mut new = vec![0; e.nodes];
    old.iter().enumerate().for_each(|(k, &i)| new[i as usize] = k as u32);
    Order { new, old, from, corner_new, corner_old, corner_from, ring, colours }
}

/// Elements put together at a time (their matrices then fit in the processor's nearer memory).
const BATCH: usize = 384;

/// The empty matrix between nodes numbered `new`, of elements with `N` nodes each (`node(e, a)`),
/// and where each element's entries between two different nodes go: in the block of the first.
fn pattern<const N: usize, const PAIRS: usize>(team: &Team, from: &[usize], count: usize, node: impl Fn(usize, usize) -> u32 + Sync) -> Pattern<PAIRS> {
    let n = from[from.len() - 1];
    let mut ptr = vec![0u32; n + 1];
    for e in 0..count {
        (0..N).for_each(|a| ptr[node(e, a) as usize + 1] += 1);
    }
    for i in 0..n {
        ptr[i + 1] += ptr[i];
    }
    let mut fill = ptr.clone();
    let mut of = vec![(0u32, 0u8); N * count];
    for e in 0..count {
        for a in 0..N {
            let f = &mut fill[node(e, a) as usize];
            of[*f as usize] = (e as u32, a as u8);
            *f += 1;
        }
    }
    let mut slots = vec![[0u32; PAIRS]; count];
    let to = Shared::of(&mut slots);
    let mut parts = team.map(from.len() - 1, |k| {
        let own = from[k + 1] - from[k];
        let mut s = Places { ptr: vec![0], ..Default::default() };
        thread_local! {
            /// Where each node is in the row at hand, if it is there (left as it was: looked at).
            static AT: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        AT.with_borrow_mut(|at| {
            at.resize(at.len().max(n), 0);
            for i in from[k]..from[k + 1] {
                let start = s.cols.len();
                for &(e, a) in &of[ptr[i] as usize..ptr[i + 1] as usize] {
                    for b in 0..N {
                        let j = node(e as usize, b) as usize;
                        if j <= i {
                            continue;
                        }
                        let mut p = at[j] as usize;
                        if p < start || s.cols.get(p) != Some(&(j as u32)) {
                            p = s.cols.len();
                            at[j] = p as u32;
                            s.cols.push(j as u32);
                        }
                        let (a, b) = ((a as usize).min(b), (a as usize).max(b));
                        // Safety: a pair of nodes has one first node, and it is in one block.
                        unsafe { (*to.at(e as usize))[upper_index(N, a, b) - a - 1] = p as u32 };
                    }
                }
                s.ptr.push(s.cols.len() as u32);
            }
            let end = from[k + 1] as u32;
            s.beyond = s.cols.iter().copied().filter(|&j| j >= end).collect();
            s.beyond.sort_unstable();
            s.beyond.dedup();
            s.beyond.iter().enumerate().for_each(|(h, &j)| at[j as usize] = (own + h) as u32);
            s.near = s.cols.iter().map(|&j| if j < end { j - from[k] as u32 } else { at[j as usize] }).collect();
        });
        s
    });
    for q in 0..parts.len() {
        let beyond = std::mem::take(&mut parts[q].beyond);
        let mut h = 0;
        while h < beyond.len() {
            let k = from.partition_point(|&f| f <= beyond[h] as usize) - 1;
            let end = h + beyond[h..].partition_point(|&j| (j as usize) < from[k + 1]);
            parts[k].gets.push((q as u32, h as u32, end as u32));
            h = end;
        }
        parts[q].beyond = beyond;
    }
    Pattern { from: from.to_vec(), parts: parts.into_iter().map(std::sync::Arc::new).collect(), slots }
}

/// Does each of so many pieces, on the threads a solve has.
pub type Each<'a> = &'a dyn Fn(usize, &(dyn Fn(usize) + Sync));
/// See [`System::solve_with`].
pub type Aid<'a> = &'a (dyn Fn(Each, &[f64], &mut [f64]) + Sync);

/// The empty matrix of some elements, and where each one's entries go in it.
struct Pattern<const PAIRS: usize> {
    from: Vec<usize>,
    parts: Vec<std::sync::Arc<Places>>,
    slots: Vec<[u32; PAIRS]>,
}

impl<const PAIRS: usize> Pattern<PAIRS> {
    fn matrix(&self) -> Matrix {
        let upper = |(k, at): (usize, &std::sync::Arc<Places>)| Upper { own: vec![[0.0; 9]; self.from[k + 1] - self.from[k]], vals: vec![[0.0; 9]; at.cols.len()], at: at.clone() };
        Matrix { from: self.from.clone(), parts: self.parts.iter().enumerate().map(upper).collect() }
    }
}

/// The order of a mesh's nodes, and the pattern of its matrix.
type Layout = (std::sync::Arc<Order>, Pattern<45>);

/// The equations `a x = b` of a mesh, in their own order, ready to solve.
pub struct System {
    order: std::sync::Arc<Order>,
    a: Matrix,
    corner: Matrix,
    /// Each node's two corners by their new numbers (a corner: itself twice), and the nodes in
    /// between that are not free in every direction, with their projectors.
    ends: Vec<[u32; 2]>,
    held: Vec<(u32, [f32; 9])>,
    rigid: Vec<[[f64; 6]; 3]>,
    threads: usize,
    ready: std::sync::OnceLock<Cycle>,
    /// Solved by a factor instead, made in this order (and without the corners' matrix).
    plan: Option<std::sync::Arc<crate::direct::Plan>>,
    factor: std::sync::OnceLock<Made>,
    /// The factor of these equations with the links and springs they had before ([`Self::relink`]): a few
    /// steps by it cost less than another, where little has changed.
    before: std::sync::Mutex<Option<std::sync::Arc<Made>>>,
    /// The memory it was promised, until it is made.
    room: std::sync::Mutex<Option<crate::budget::Room>>,
    /// Nodes that wait to be eliminated ([`Self::seen`]).
    open: usize,
    /// What ties nodes to each other beside the elements: in the system's own order, and how each
    /// node moves only as it is free to; less what of it is in the matrix.
    links: Links,
    /// Of many links, each node that any has with where in `tied` its own begin; there the link and how much the node counts in it, in order.
    ties: Vec<(u32, u32)>,
    tied: Vec<(u32, f64)>,
    lumps: Vec<(u32, M3)>,
    /// What holds nodes to where they are, as [`System::relink`] was told.
    springs: Vec<(u32, M3)>,
    /// See [`Ways`]: made when something first ties or holds the mesh.
    ways: std::sync::OnceLock<(std::sync::Arc<Ways>, Exact)>,
    /// What the blocks that [`Self::relink`] adds to are without it.
    bare: Vec<(Place, M3)>,
    free: Vec<M3>,
    /// Solved so often that each time should be the least there is.
    often: bool,
    /// Loads that wait for whoever is solving.
    queue: together::Queue,
    /// What a plan is made of, where none is worth it from the start: the elements and where the nodes
    /// are. And the plan and the factor after all, for loads that get on badly ([`Self::rather`]).
    shape: Option<(Vec<[u32; 10]>, Vec<[f64; 3]>)>,
    late: std::sync::OnceLock<Option<crate::direct::Plan>>,
    late_factor: std::sync::OnceLock<Made>,
}

impl System {
    /// About how much memory it takes, as far as it is made.
    pub(crate) fn bytes(&self) -> usize {
        let matrix = |m: &Matrix| m.parts.iter().map(|p| size_of_val(&p.own[..]) + size_of_val(&p.vals[..])).sum::<usize>();
        let factors = self.factor.get().map_or(0, Made::bytes) + self.late_factor.get().map_or(0, Made::bytes);
        matrix(&self.a) + matrix(&self.corner) + factors
    }
}

/// A block of the matrix, or of the corners': which block of rows, and which in there (past those off
/// the diagonal: on it).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Place {
    corner: bool,
    part: u32,
    at: u32,
}

/// The preconditioner.
struct Cycle {
    fine: Vec<Swept>,
    corner: Vec<Swept>,
    /// Per corner, its middle nodes.
    middles: (Vec<u32>, Vec<u32>),
    below: Below,
}

/// A factor, in single precision where that is enough: half the work and half the memory.
enum Made {
    Single(crate::direct::Factor<f32>),
    Double(crate::direct::Factor<f64>),
}

impl Made {
    fn bytes(&self) -> usize {
        match self {
            Made::Single(f) => f.bytes(),
            Made::Double(f) => f.bytes(),
        }
    }
    fn turn(&self) -> &[u32] {
        match self {
            Made::Single(f) => &f.turn,
            Made::Double(f) => &f.turn,
        }
    }
}

/// What the conjugate gradients go by.
#[derive(Clone, Copy)]
enum By<'a> {
    Cycle(&'a Cycle),
    Factor(&'a Made),
    /// The diagonal blocks alone.
    Own,
}

impl System {
    pub fn new(e: &Elements, threads: usize) -> System {
        let dbg = std::env::var_os("PLOCEUS_SIM_DEBUG").is_some();
        let t = Instant::now();
        let threads = crate::sparse::threads_for(3 * e.nodes, threads);
        // (By what the mesh is alone, so that the answer is the same however long either takes.)
        let most = if e.worth == worth::LAST { MOST_AT_LAST } else { (e.worth * e.nodes as f64).min(if [worth::OFTEN, worth::SEARCH].contains(&e.worth) { MOST_OFTEN } else { MOST }) };
        let mut last = vec![false; if e.last.is_empty() { 0 } else { e.nodes }];
        e.last.iter().for_each(|&v| last[v as usize] = true);
        let find = |ties: &[Vec<u32>]| Team::with(threads, |team| crate::direct::Plan::new(e.nodes, crate::direct::Ties { tets: e.tets, links: ties }, e.at, &last, most, &|n, f| team.run(n, f))).map(std::sync::Arc::new);
        let alone = Kin::default();
        let kin = e.kin.unwrap_or(&alone);
        // (Whichever it is to be, the order of the nodes is needed: found meanwhile.)
        crate::pool::map(2, |k| {
            if k == 0 {
                kin.plan.get_or_init(|| find(&kin.links));
            } else {
                kin.layout.get_or_init(|| {
                    let order = order(e);
                    let all = Team::with(threads, |team| pattern::<10, 45>(team, &order.from, e.tets.len(), |t, k| order.new[e.tets[t][k] as usize]));
                    (std::sync::Arc::new(order), all)
                });
            }
        });
        // (Without the memory for it, the other way: in double precision, as it may have to be.)
        // (Kept until the factor is made: two at once would else each be told that there is room.)
        let mut room = None;
        let plan = kin.plan.get().expect("just found").clone().filter(|p| {
            room = crate::budget::Room::of((8.0 * p.held()) as u64);
            if dbg {
                eprintln!("    a factor of {:.2} GB, {:.0} G mult, room for it: {}", 8e-9 * p.held(), p.cost().1 / 1e9, room.is_some());
            }
            room.is_some()
        });
        let (order, all) = kin.layout.get().expect("just made");
        let direct = plan.is_some();
        let corners = kin.corner[direct as usize].get_or_init(|| {
            // (A factor has no use for the corners.)
            let none = vec![0; order.corner_from.len()];
            Team::with(threads, |team| pattern::<4, 6>(team, if direct { &none } else { &order.corner_from }, if direct { 0 } else { e.tets.len() }, |t, k| order.corner_new[e.tets[t][k] as usize]))
        });
        let (order, slots, corner_slots) = (order.clone(), &all.slots, &corners.slots);
        let t2 = t.elapsed();
        if dbg {
            eprintln!("    plan: {} nodes, at most {:.2} G mult, {:?}, with the order {t2:?}", e.nodes, most / 1e9, plan.as_ref().map(|p| p.cost()));
        }
        let (a, corner) = Team::with(threads, |team| {
            let (mut a, mut corner) = (all.matrix(), corners.matrix());
            // Elements by the block of their first corner, a batch at a time: worked out by whoever
            // is free, then added up by the blocks they are in (each its own, in this order).
            let nb = a.parts.len();
            let block_of = |from: &[usize]| {
                let mut of = vec![0u32; from[nb]];
                (0..nb).for_each(|k| of[from[k]..from[k + 1]].fill(k as u32));
                of
            };
            let (fa, fc) = (&order.from, &order.corner_from);
            let (in_a, in_c) = (block_of(fa), block_of(fc));
            let mut seq: Vec<u32> = (0..e.tets.len() as u32).collect();
            seq.sort_by_key(|&t| e.tets[t as usize][..4].iter().map(|&c| in_c[order.corner_new[c as usize] as usize]).min());
            let whole: Vec<bool> = e.free.iter().map(crate::sparse::is_identity).collect();
            let (sa, sc) = (Shared::of(&mut a.parts), Shared::of(&mut corner.parts));
            let plus = |to: &mut M3, b: &M3| to.iter_mut().zip(b).for_each(|(t, v)| *t += v);
            let mut made: Vec<Element> = Vec::new();
            made.resize_with(BATCH.min(seq.len()), || Element { quadratic: [[0.0; 9]; 55], linear: [[0.0; 9]; 10], curved: false });
            // The mean of the diagonal, before anything is held.
            let mut mean = 0.0;
            for batch in seq.chunks(BATCH) {
                let to = Shared::of(&mut made);
                const FEW: usize = 8;
                mean += team.sum(batch.len().div_ceil(FEW), |c| {
                    let mut trace = 0.0;
                    for (k, &t) in batch.iter().enumerate().skip(c * FEW).take(FEW) {
                        let (mut el, nodes) = ((e.blocks)(t as usize), &e.tets[t as usize]);
                        let held = |k: usize| (!whole[nodes[k] as usize]).then(|| &e.free[nodes[k] as usize]);
                        let holds = (0..10).any(|k| held(k).is_some());
                        for p in 0..10 {
                            let b = &el.quadratic[upper_index(10, p, p)];
                            trace += b[0] + b[4] + b[8];
                        }
                        // What the corners see of an element that is curved or held. (A held corner
                        // still moves the free middles beside it: without that the corners know
                        // little of what goes on next to a held face, and it takes half as many
                        // steps again.)
                        if !direct && (el.curved || holds) {
                            el.linear = restricted(&el.quadratic, held);
                        }
                        if holds {
                            for p in 0..10 {
                                for q in p..10 {
                                    if held(p).is_some() || held(q).is_some() {
                                        let b = &mut el.quadratic[upper_index(10, p, q)];
                                        *b = mat3_mul(&mat3_mul(&e.free[nodes[p] as usize], b), &e.free[nodes[q] as usize]);
                                    }
                                }
                            }
                        }
                        // Safety: each piece its own.
                        unsafe { *to.at(k) = el };
                    }
                    trace
                });
                // Each block's elements of the batch.
                let mut lists: Vec<(u32, u32)> = Vec::with_capacity(4 * batch.len());
                for (k, &t) in batch.iter().enumerate() {
                    let from = lists.len();
                    for &i in &e.tets[t as usize] {
                        let b = in_a[order.new[i as usize] as usize];
                        if !lists[from..].iter().any(|l| l.0 == b) {
                            lists.push((b, k as u32));
                        }
                    }
                }
                lists.sort_unstable();
                let blocks: Vec<&[(u32, u32)]> = lists.chunk_by(|a, b| a.0 == b.0).collect();
                let made = &made;
                team.run(blocks.len(), |k| {
                    let b = blocks[k][0].0 as usize;
                    // Safety: each piece its own block.
                    let (sa, sc) = unsafe { (&mut *sa.at(b), &mut *sc.at(b)) };
                    for &(_, k) in blocks[k] {
                        let (t, el) = (batch[k as usize] as usize, &made[k as usize]);
                        let nodes = &e.tets[t];
                        let new = nodes.map(|i| order.new[i as usize] as usize);
                        for p in 0..10 {
                            for q in p..10 {
                                let (i, j) = (new[p].min(new[q]), new[p].max(new[q]));
                                if !(fa[b]..fa[b + 1]).contains(&i) {
                                    continue;
                                }
                                let v = &el.quadratic[upper_index(10, p, q)];
                                if i == j {
                                    plus(&mut sa.own[i - fa[b]], v);
                                } else {
                                    let to = &mut sa.vals[slots[t][upper_index(10, p, q) - p - 1] as usize];
                                    if new[p] < new[q] { plus(to, v) } else { plus(to, &turned(v)) }
                                }
                            }
                        }
                        if direct {
                            continue;
                        }
                        let new: [usize; 4] = std::array::from_fn(|k| order.corner_new[nodes[k] as usize] as usize);
                        for p in 0..4 {
                            for q in p..4 {
                                let (i, j) = (new[p].min(new[q]), new[p].max(new[q]));
                                if !(fc[b]..fc[b + 1]).contains(&i) {
                                    continue;
                                }
                                let v = &el.linear[upper_index(4, p, q)];
                                if i == j {
                                    plus(&mut sc.own[i - fc[b]], v);
                                } else {
                                    let to = &mut sc.vals[corner_slots[t][upper_index(4, p, q) - p - 1] as usize];
                                    if new[p] < new[q] { plus(to, v) } else { plus(to, &turned(v)) }
                                }
                            }
                        }
                    }
                });
            }
            let mean = mean / (3 * e.nodes).max(1) as f64;
            // Held directions: an equation of their own each, of about the others' size.
            for (m, old) in [(&mut a, &order.old), (&mut corner, &order.corner_old)] {
                for k in 0..m.parts.len() {
                    for (r, own) in m.parts[k].own.iter_mut().enumerate() {
                        let i = old[m.from[k] + r] as usize;
                        if !whole[i] {
                            (0..9).for_each(|t| own[t] += mean * (if t % 4 == 0 { 1.0 } else { 0.0 } - e.free[i][t]));
                        }
                    }
                }
            }
            (a, corner)
        });
        let mut ends = vec![[0u32; 2]; e.nodes];
        for t in e.tets {
            for &c in &t[..4] {
                ends[order.new[c as usize] as usize] = [order.corner_new[c as usize]; 2];
            }
            for (k, &(p, q)) in EDGES.iter().enumerate() {
                ends[order.new[t[4 + k] as usize] as usize] = [order.corner_new[t[p] as usize], order.corner_new[t[q] as usize]];
            }
        }
        let held = (0..e.nodes).filter(|&k| order.corner_new[order.old[k] as usize] == u32::MAX && !crate::sparse::is_identity(&e.free[order.old[k] as usize])).map(|k| (k as u32, e.free[order.old[k] as usize].map(|v| v as f32))).collect();
        // Rigid motions about the middle, turns by about as much as moves.
        let nc = order.corner_old.len();
        let at = |&c: &u32| e.at[c as usize];
        let mid: [f64; 3] = std::array::from_fn(|d| order.corner_old.iter().map(at).map(|p| p[d]).sum::<f64>() / nc.max(1) as f64);
        let far = order.corner_old.iter().map(at).map(|p| (0..3).map(|d| (p[d] - mid[d]).powi(2)).sum::<f64>()).fold(0.0, f64::max).sqrt().max(1e-300);
        let rigid = order
            .corner_old
            .iter()
            .map(|&c| {
                let [x, y, z]: [f64; 3] = std::array::from_fn(|d| (e.at[c as usize][d] - mid[d]) / far);
                let m = [[1.0, 0.0, 0.0, 0.0, z, -y], [0.0, 1.0, 0.0, -z, 0.0, x], [0.0, 0.0, 1.0, y, -x, 0.0]];
                let p = &e.free[c as usize];
                std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| p[3 * r + k] * m[k][c]).sum()))
            })
            .collect();
        if dbg {
            eprintln!("    system: {} nodes, {} blocks of {} colours, {threads} threads; elements {:?}", e.nodes, a.parts.len(), order.colours.len(), t.elapsed() - t2);
        }
        let free: Vec<M3> = if !e.changes { Vec::new() } else { order.old.iter().map(|&i| e.free[i as usize]).collect() };
        System { order, a, corner, ends, held, rigid, threads, ready: Default::default(), plan, factor: Default::default(), before: Default::default(), room: std::sync::Mutex::new(room), open: e.last.len(), links: Links::default(), ties: Vec::new(), tied: Vec::new(), lumps: Vec::new(), springs: Vec::new(), ways: Default::default(), bare: Vec::new(), free, often: [worth::OFTEN, worth::SEARCH].contains(&e.worth) || !e.last.is_empty(), queue: Default::default(), shape: (!direct).then(|| (e.tets.to_vec(), e.at.to_vec())), late: Default::default(), late_factor: Default::default() }
    }

    fn block(&mut self, p: Place) -> &mut M3 {
        let s = &mut if p.corner { &mut self.corner } else { &mut self.a }.parts[p.part as usize];
        let off = s.vals.len();
        if (p.at as usize) < off { &mut s.vals[p.at as usize] } else { &mut s.own[p.at as usize - off] }
    }

    /// Other links than before, and other springs that hold a node to where it is: as if made with
    /// them.
    pub fn relink(&mut self, links: &[Link], springs: &[(u32, M3)]) {
        if let Some(f) = self.factor.take() {
            *self.before.get_mut().unwrap_or_else(|e| e.into_inner()) = Some(std::sync::Arc::new(f));
        }
        self.late_factor = Default::default();
        let mut touched: Vec<Place> = Vec::with_capacity(2 * self.bare.len());
        for (p, b) in std::mem::take(&mut self.bare) {
            *self.block(p) = b;
            touched.push(p);
        }
        // Per node. (Of a link, for the sweeps, how stiff it holds each node by itself: no less
        // than all it does, so what is taken off again beside it leaves it positive.)
        // (A table and not a tree: with 900,000 links of a dozen nodes each the trees took as long as the solve between them.)
        let (mut adds, mut lumps) = (Sums::of(self.free.len()), Sums::of(if self.plan.is_none() { self.free.len() } else { 0 }));
        for (v, m) in springs {
            adds.plus(self.order.new[*v as usize], m, 1.0);
        }
        if self.plan.is_none() {
            for l in links {
                let all: f64 = l.nodes.iter().map(|c| c.1.abs()).sum();
                for &(v, c) in &l.nodes {
                    lumps.plus(self.order.new[v as usize], &l.spring, c.abs() * all);
                }
            }
            lumps.sorted().for_each(|(v, m)| adds.plus(v, m, 1.0));
        }
        let within = |p: &M3, m: &M3| mat3_mul(&mat3_mul(p, m), p);
        let part = |m: &Matrix, i: usize| m.from.partition_point(|&f| f <= i) - 1;
        let mut put: Vec<(Place, M3)> = Vec::new();
        for (v, m) in adds.sorted() {
            let (v, m) = (v as usize, within(&self.free[v as usize], m));
            let k = part(&self.a, v);
            put.push((Place { corner: false, part: k as u32, at: (self.a.parts[k].vals.len() + v - self.a.from[k]) as u32 }, m));
            if self.plan.is_some() {
                continue;
            }
            // The corners have it by how far each takes the node along.
            let [p, q] = self.ends[v].map(|c| c as usize);
            let own = |i: usize| { let k = part(&self.corner, i); Place { corner: true, part: k as u32, at: (self.corner.parts[k].vals.len() + i - self.corner.from[k]) as u32 } };
            if p == q {
                put.push((own(p), m));
                continue;
            }
            let quarter = m.map(|x| 0.25 * x);
            put.push((own(p), quarter));
            put.push((own(q), quarter));
            let (p, q) = (p.min(q), p.max(q));
            let k = part(&self.corner, p);
            let s = &self.corner.parts[k];
            let r = p - self.corner.from[k];
            let row = s.ptr[r] as usize..s.ptr[r + 1] as usize;
            if let Some(at) = s.cols[row.clone()].iter().position(|&c| c as usize == q) {
                put.push((Place { corner: true, part: k as u32, at: (row.start + at) as u32 }, quarter));
            }
        }
        let mut seen: std::collections::HashSet<Place> = Default::default();
        for (p, m) in put {
            let b = self.block(p);
            let was = *b;
            (0..9).for_each(|t| b[t] += m[t]);
            if seen.insert(p) {
                self.bare.push((p, was));
                touched.push(p);
            }
        }
        self.links = Links::of(links, &self.order.new, &self.free);
        let all: Vec<(u32, &M3)> = lumps.sorted().collect();
        self.lumps = pool::runs(all.len(), SOME, |i| (all[i].0, within(&self.free[all[i].0 as usize], all[i].1)));
        self.springs = springs.iter().map(|(v, m)| { let v = self.order.new[*v as usize]; (v, within(&self.free[v as usize], m)) }).collect();
        (self.ties, self.tied) = if self.lumps.is_empty() { Default::default() } else { by_node(&self.links, self.free.len()) };
        assert!(self.ties.iter().map(|t| t.0).eq(self.lumps.iter().map(|l| l.0)), "a node's links and what stands for them do not match");
        // The sweeps: a node's own block is all that is different of the mesh's.
        let Some(mut c) = self.ready.take() else { return };
        let mut of = vec![false; self.corner.parts.len()];
        for p in touched {
            let k = p.part as usize;
            if p.corner {
                of[k] = true;
            } else {
                let r = p.at as usize - self.a.parts[k].vals.len();
                c.fine[k].inverse[r] = inverted(&self.a.parts[k].own[r]);
            }
        }
        let again: Vec<usize> = (0..of.len()).filter(|&k| of[k] || self.corner.parts[k].gets.iter().any(|g| of[g.0 as usize])).collect();
        let (made, below) = Team::with(self.threads, |team| (team.map(again.len(), |i| Swept::new(&self.corner, again[i])), self.below(team)));
        again.iter().zip(made).for_each(|(&k, s)| c.corner[k] = s);
        c.below = below;
        self.ready = c.into();
    }

    fn cycle(&self, team: &Team) -> Cycle {
        let dbg = std::env::var_os("PLOCEUS_SIM_DEBUG").is_some();
        let t = Instant::now();
        let ns = self.a.parts.len();
        let fine = team.map(ns, |k| Swept::new(&self.a, k));
        let corner = team.map(ns, |k| Swept::new(&self.corner, k));
        let nc = self.corner.nodes();
        let mut ptr = vec![0u32; nc + 1];
        let mid = |e: &&[u32; 2]| e[0] != e[1];
        self.ends.iter().filter(mid).flatten().for_each(|&c| ptr[c as usize + 1] += 1);
        for i in 0..nc {
            ptr[i + 1] += ptr[i];
        }
        let mut fill = ptr.clone();
        let mut list = vec![0; ptr[nc] as usize];
        for (k, e) in self.ends.iter().enumerate().filter(|e| mid(&e.1)) {
            for &c in e {
                list[fill[c as usize] as usize] = k as u32;
                fill[c as usize] += 1;
            }
        }
        let t1 = t.elapsed();
        let below = self.below(team);
        if dbg {
            eprintln!("    cycle: sweeps {t1:?}, below {:?}, levels {:?}", t.elapsed() - t1, below.ways.sizes);
        }
        Cycle { fine, corner, middles: (ptr, list), below }
    }

    /// What is under the corners.
    fn below(&self, team: &Team) -> Below {
        let rows = |b: &M3| [[b[0], b[1], b[2]], [b[3], b[4], b[5]], [b[6], b[7], b[8]]];
        // (Outwards through the whole mesh: groups made in that order fit together.)
        let ring = &self.order.ring;
        let mut place = vec![0u32; ring.len()];
        ring.iter().enumerate().for_each(|(i, &r)| place[r as usize] = i as u32);
        if self.links.is_empty() && self.springs.is_empty() {
            let (ways, exact) = self.ways_down(team, &place);
            return Below::new(team, ways.into(), &exact, None, Slack::default());
        }
        let (ways, exact) = self.ways.get_or_init(|| { let (s, e) = self.ways_down(team, &place); (s.into(), e) });
        let ties = self.ties_of_corners(team);
        // (As in [`Self::relink`]: the corners have a spring by how far each takes its node along.)
        let mut springs: Vec<(u32, u32, [[f64; 3]; 3])> = self.springs.iter().flat_map(|(v, m)| {
            let [p, q] = self.ends[*v as usize];
            let quarter = rows(&m.map(|x| 0.25 * x));
            if p == q { vec![(p, p, rows(m))] } else { vec![(p, p, quarter), (q, q, quarter), (p, q, quarter), (q, p, quarter)] }
        }).collect();
        springs.sort_by_key(|l| (l.0, l.1));
        let nc = self.corner.nodes();
        // (Both at once, one over the other: in the coarse levels' order what stands between the corners there, and how that is
        // less than what stands on each of them.)
        let both = Bsr::<6, 3>::build(team, nc, nc, |i, put| {
            let i = place[i] as usize;
            springs[springs.partition_point(|l| (l.0 as usize) < i)..].iter().take_while(|l| l.0 as usize == i).for_each(|(_, j, b)| {
                let to = put.at(ring[*j as usize] as usize);
                (0..3).for_each(|r| (0..3).for_each(|c| to[r][c] += b[r][c]));
            });
            let mut add = |j: usize, b: &[[f64; 3]; 3], f: f64| {
                let to = put.at(ring[j] as usize);
                for r in 0..3 {
                    for c in 0..3 {
                        to[r][c] += f * b[r][c];
                        to[3 + r][c] -= b[r][c];
                    }
                }
            };
            ties.less_of(&self.lumps, i).for_each(|(j, b)| add(j, &b, -HOLD));
            ties.add(i, |j, b| add(j, b, 1.0));
        });
        // (A wide one at once by what it takes of each group: see [`WIDE`].)
        let many: Vec<usize> = (0..ties.pulls.len()).filter(|&k| ties.pulls[k].len() > WIDE).collect();
        let groups: Vec<Grouped> = many.iter().map(|&k| {
            let mut of: std::collections::BTreeMap<usize, [[f64; 6]; 3]> = Default::default();
            for (i, g, _) in &ties.pulls[k] {
                for (to, p) in exact.first.row(ring[*i as usize] as usize) {
                    plus_product(of.entry(to).or_insert([[0.0; 6]; 3]), &std::array::from_fn(|r| std::array::from_fn(|c| g[3 * c + r])), p, &[1.0; 3]);
                }
            }
            (rows(&self.links.springs[k]), of)
        }).collect();
        let wide = many.iter().map(|&k| ties.pulls[k].iter().map(|(i, g, gs)| (*i, g.map(|x| x as f32), gs.map(|x| x as f32))).collect()).collect();
        let many = |i: usize| { let i = ring[i] as usize; (both.ptr[i + 1] - both.ptr[i]) as usize };
        let at = (0..nc as u32).filter(|&i| many(i as usize) > 0).collect();
        let beyond = Rows::made(team, nc, many, |i| both.row(ring[i] as usize).map(|(j, b)| (place[j] as usize, [b[3], b[4], b[5]])));
        Below::new(team, ways.clone(), exact, Some((both, groups)), Slack { at, rows: beyond, wide })
    }

    /// The ways between the levels, by the mesh as it is without links and springs.
    fn ways_down(&self, team: &Team, place: &[u32]) -> (Ways, Exact) {
        let (nc, m, ring) = (self.corner.nodes(), &self.corner, &self.order.ring);
        let bare: std::collections::HashMap<(u32, u32), &M3> = self.bare.iter().filter(|b| b.0.corner).map(|(p, b)| ((p.part, p.at), b)).collect();
        let block = |k: usize, at: usize| -> &M3 {
            let s = &m.parts[k];
            bare.get(&(k as u32, at as u32)).copied().unwrap_or_else(|| if at < s.vals.len() { &s.vals[at] } else { &s.own[at - s.vals.len()] })
        };
        // Both halves, by rows.
        let mut low: Vec<Vec<(u32, &M3)>> = vec![Vec::new(); nc];
        for (k, s) in m.parts.iter().enumerate() {
            for r in 0..s.own.len() {
                for q in s.ptr[r] as usize..s.ptr[r + 1] as usize {
                    low[s.cols[q] as usize].push(((m.from[k] + r) as u32, block(k, q)));
                }
            }
        }
        let rows = |b: &M3| [[b[0], b[1], b[2]], [b[3], b[4], b[5]], [b[6], b[7], b[8]]];
        let own = Bsr::<3, 3>::build(team, nc, nc, |i, put| {
            let i = place[i] as usize;
            let k = m.from.partition_point(|&f| f <= i) - 1;
            let (s, r) = (&m.parts[k], i - m.from[k]);
            let mut row: Vec<(u32, [[f64; 3]; 3])> = low[i].iter().map(|(j, b)| (ring[*j as usize], rows(&turned(b)))).collect();
            row.push((ring[i], rows(block(k, s.vals.len() + r))));
            row.extend((s.ptr[r] as usize..s.ptr[r + 1] as usize).map(|q| (ring[s.cols[q] as usize], rows(block(k, q)))));
            row.sort_unstable_by_key(|b| b.0);
            row.iter().for_each(|b| *put.at(b.0 as usize) = b.1);
        });
        let rigid: Vec<[[f64; 6]; 3]> = place.iter().map(|&i| self.rigid[i as usize]).collect();
        Ways::new(team, &own, &rigid, place)
    }

    /// What links do between the corners, less what of it stands on them one by one ([`Self::relink`]): each part pressed on another
    /// was tied to its own place by that, and not to the other part. (Two parts that go together have nothing in the links between
    /// them, and that took the conjugate gradients a hundred steps and more to find: a pipe's clamp takes 7 to 22 now for 16 to 132.)
    fn ties_of_corners(&self, team: &Team) -> CornerTies {
        let free = |c: u32| &self.free[self.order.new[self.order.corner_old[c as usize] as usize] as usize];
        let nc = self.corner.nodes();
        let mut less_ptr = vec![0u32; nc + 1];
        for (v, _) in &self.lumps {
            let [p, q] = self.ends[*v as usize];
            if p == q { less_ptr[p as usize + 1] += 1 } else { [p, q].iter().for_each(|&i| less_ptr[i as usize + 1] += 2) }
        }
        (0..nc).for_each(|i| less_ptr[i + 1] += less_ptr[i]);
        let mut fill = less_ptr.clone();
        let mut less = vec![(0u32, 0u32, 0.0f64); less_ptr[nc] as usize];
        for (k, (v, _)) in self.lumps.iter().enumerate() {
            let [p, q] = self.ends[*v as usize];
            let mut put = |i: u32, j: u32, f: f64| {
                less[fill[i as usize] as usize] = (j, k as u32, f);
                fill[i as usize] += 1;
            };
            if p == q { put(p, p, 1.0) } else { [(p, p), (q, q), (p, q), (q, p)].iter().for_each(|&(i, j)| put(i, j, 0.25)) }
        }
        let to = Shared::of(&mut less);
        team.run(nc.div_ceil(SOME), |k| {
            for i in k * SOME..nc.min((k + 1) * SOME) {
                // Safety: each corner's own.
                unsafe { to.part(less_ptr[i] as usize..less_ptr[i + 1] as usize) }.sort_unstable_by_key(|l| (l.0, l.1));
            }
        });
        // Of each link, what each corner takes of it, and that times its spring.
        let pulls: Vec<Vec<(u32, M3, M3)>> = team.each(self.links.len(), |k| {
            let mut of: Vec<(u32, M3, M3)> = Vec::with_capacity(8);
            for &Tied { node: v, share: c, .. } in self.links.nodes(k) {
                let [p, q] = self.ends[v as usize];
                let f = &self.free[v as usize];
                for (e, w) in if p == q { [(p, c), (p, 0.0)] } else { [(p, 0.5 * c), (q, 0.5 * c)] } {
                    if w == 0.0 {
                        continue;
                    }
                    let k = of.iter().position(|o| o.0 == e).unwrap_or_else(|| { of.push((e, [0.0; 9], [0.0; 9])); of.len() - 1 });
                    (0..9).for_each(|t| of[k].1[t] += w * f[t]);
                }
            }
            for (e, g, gs) in &mut of {
                *g = mat3_mul(free(*e), g);
                *gs = mat3_mul(g, &self.links.springs[k]);
            }
            of
        });
        let mut ptr = vec![0u32; nc + 1];
        pulls.iter().flatten().for_each(|o| ptr[o.0 as usize + 1] += 1);
        (0..nc).for_each(|i| ptr[i + 1] += ptr[i]);
        let mut fill = ptr.clone();
        let mut of = vec![(0, 0); ptr[nc] as usize];
        for (k, l) in pulls.iter().enumerate() {
            for (a, o) in l.iter().enumerate() {
                of[fill[o.0 as usize] as usize] = (k as u32, a as u32);
                fill[o.0 as usize] += 1;
            }
        }
        CornerTies { less_ptr, less, pulls, ptr, of }
    }

    fn there(&self, v: &[f64]) -> Vec<f64> {
        self.order.old.iter().flat_map(|&i| [v[3 * i as usize], v[3 * i as usize + 1], v[3 * i as usize + 2]]).collect()
    }
    fn back(&self, y: &[f64], x: &mut [f64]) {
        for (k, &i) in self.order.old.iter().enumerate() {
            x[3 * i as usize..3 * i as usize + 3].copy_from_slice(&y[3 * k..3 * k + 3]);
        }
    }

    /// [`Self::back`] on all threads.
    fn back_by(&self, team: &Team, y: &[f64], x: &mut [f64]) {
        let (old, to) = (&self.order.old, Shared::of(x));
        team.run(old.len().div_ceil(SOME), |k| {
            for q in k * SOME..old.len().min((k + 1) * SOME) {
                // Safety: each node has its own place.
                (0..3).for_each(|d| unsafe { *to.at(3 * old[q] as usize + d) = y[3 * q + d] });
            }
        });
    }

    /// `y = a x`, in the system's own order.
    fn times(&self, team: &Team, x: &[f64], y: &mut [f64], desk: &mut Desk) {
        self.a.mul(team, x, y, desk);
        let at = |x: &[f64], i: u32| -> [f64; 3] { std::array::from_fn(|d| x[3 * i as usize + d]) };
        if self.links.len() < MANY_LINKS || self.ties.is_empty() {
            for q in 0..self.links.len() {
                let f = self.links.pull(q, &self.free, |i| at(x, i));
                for t in self.links.nodes(q) {
                    let v = times3(&self.free[t.node as usize], f);
                    (0..3).for_each(|d| y[3 * t.node as usize + d] += t.share * v[d]);
                }
            }
            for (i, m) in &self.lumps {
                let v = times3(m, at(x, *i));
                (0..3).for_each(|d| y[3 * *i as usize + d] -= v[d]);
            }
        } else {
            // (Each node adds up its own, in the order of the links: the same to the last bit as one link after another. On one thread the
            // 900,000 of a hub's bore took two thirds of every step.)
            let size = self.links.len().div_ceil(1024).max(64);
            let mut pulls = vec![[0.0; 3]; self.links.len()];
            let to = Shared::of(&mut pulls);
            // Safety: each piece writes its own links, and then its own nodes.
            team.run(self.links.len().div_ceil(size), |k| {
                for q in k * size..((k + 1) * size).min(self.links.len()) {
                    unsafe { *to.at(q) = self.links.pull(q, &self.free, |i| at(x, i)) };
                }
            });
            let size = self.ties.len().div_ceil(1024).max(16);
            let to = Shared::of(y);
            team.run(self.ties.len().div_ceil(size), |k| {
                for q in k * size..((k + 1) * size).min(self.ties.len()) {
                    let (i, from) = self.ties[q];
                    let until = self.ties.get(q + 1).map_or(self.tied.len(), |t| t.1 as usize);
                    let free = &self.free[i as usize];
                    let loose = crate::sparse::is_identity(free);
                    for &(l, c) in &self.tied[from as usize..until] {
                        let v = if loose { pulls[l as usize] } else { times3(free, pulls[l as usize]) };
                        (0..3).for_each(|d| unsafe { *to.at(3 * i as usize + d) += c * v[d] });
                    }
                    // (Nor of what stands for them in the nodes' own blocks: those are in the same order.)
                    let v = times3(&self.lumps[q].1, at(x, i));
                    (0..3).for_each(|d| unsafe { *to.at(3 * i as usize + d) -= v[d] });
                }
            });
        }
    }

    /// `y = a x`.
    pub fn mul(&self, x: &[f64], y: &mut [f64]) {
        let there = self.there(x);
        let mut q = vec![0.0; y.len()];
        Team::with(self.threads, |team| self.times(team, &there, &mut q, &mut self.a.desk()));
        self.back(&q, y);
    }

    /// The factor there was room for from the start.
    fn made(&self, team: &Team, plan: &crate::direct::Plan) -> Made {
        let f = self.factored(team, plan);
        self.room.lock().unwrap().take();
        f
    }

    fn factored(&self, team: &Team, plan: &crate::direct::Plan) -> Made {
        if !self.often {
            let f = self.factor_in::<f32>(team, plan);
            if f.poor == 0 {
                return Made::Single(f);
            }
        }
        Made::Double(self.factor_in::<f64>(team, plan))
    }

    fn factor_in<T: crate::direct::Num>(&self, team: &Team, plan: &crate::direct::Plan) -> crate::direct::Factor<T> {
        let t = Instant::now();
        let n = self.a.nodes();
        let (turn, of) = plan.turns(n);
        // Each block goes in where the first of its two nodes is eliminated.
        let first = |i: usize, j: usize| if turn[i] <= turn[j] { of[i] } else { of[j] };
        let old = &self.order.old;
        let mut ptr = vec![0u32; plan.fronts.len() + 1];
        let each = |put: &mut dyn FnMut(usize, u32, u32, u32, u32)| {
            for (k, s) in self.a.parts.iter().enumerate() {
                for r in 0..s.own.len() {
                    let i = old[self.a.from[k] + r];
                    put(of[i as usize] as usize, i, i, k as u32, (s.vals.len() + r) as u32);
                    for q in s.ptr[r]..s.ptr[r + 1] {
                        let j = old[s.cols[q as usize] as usize];
                        put(first(i as usize, j as usize) as usize, i, j, k as u32, q);
                    }
                }
            }
        };
        let mut tied: Vec<(u32, u32, u32, M3)> = Vec::new();
        for q in 0..self.links.len() {
            let nodes = self.links.nodes(q);
            for a in 0..nodes.len() {
                for b in a..nodes.len() {
                    let (i, j) = (old[nodes[a].node as usize], old[nodes[b].node as usize]);
                    let m = self.links.block(q, a, b, &self.free);
                    // (The same node on both sides of a link: both ways round.)
                    if a != b && i == j {
                        tied.push((of[i as usize], i, i, turned(&m)));
                    }
                    tied.push((first(i as usize, j as usize), i, j, m));
                }
            }
        }
        tied.sort_by_key(|t| t.0);
        each(&mut |f, _, _, _, _| ptr[f + 1] += 1);
        for f in 0..plan.fronts.len() {
            ptr[f + 1] += ptr[f];
        }
        let mut fill = ptr.clone();
        let mut blocks = vec![(0u32, 0u32, 0u32, 0u32); ptr[plan.fronts.len()] as usize];
        each(&mut |f, i, j, k, q| {
            blocks[fill[f] as usize] = (i, j, k, q);
            fill[f] += 1;
        });
        let t1 = t.elapsed();
        let out = crate::direct::Factor::new(
            plan,
            n,
            self.open,
            &|v| {
                let v = self.order.new[v as usize] as usize;
                let k = self.a.from.partition_point(|&f| f <= v) - 1;
                let b = &self.a.parts[k].own[v - self.a.from[k]];
                [b[0], b[4], b[8]]
            },
            &|f, put| {
                for &(i, j, k, q) in &blocks[ptr[f] as usize..ptr[f + 1] as usize] {
                    let s = &self.a.parts[k as usize];
                    let q = q as usize;
                    put(i, j, if q < s.vals.len() { &s.vals[q] } else { &s.own[q - s.vals.len()] });
                }
                let from = tied.partition_point(|t| (t.0 as usize) < f);
                tied[from..].iter().take_while(|t| t.0 as usize == f).for_each(|(_, i, j, b)| put(*i, *j, b));
            },
            &|n, f| team.run(n, f),
        );
        if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
            let (z, w) = plan.cost();
            eprintln!("    factor: {n} nodes, {} bytes a number,", std::mem::size_of::<T>());
            eprintln!("    factor: {n} nodes, {:.1}M numbers, {:.2} G mult, {} poor pivots, sorted {t1:?}, made {:?}", z / 1e6, w / 1e9, out.poor, t.elapsed() - t1);
        }
        out
    }

    /// The factor, for a load that has some `steps` to go without: if it costs less than those. (By the
    /// numbers alone, never the clock: the answer is the same however long either takes.)
    fn rather(&self, team: &Team, steps: f64) -> Option<&Made> {
        let (tets, at) = self.shape.as_ref().filter(|_| self.links.is_empty() && self.lumps.is_empty() && self.bare.is_empty())?;
        let n = self.a.nodes();
        // (Finding the order of a factor is not worth it for less.)
        if steps * STEP < worth::POOR {
            return None;
        }
        let plan = self.late.get_or_init(|| crate::direct::Plan::new(n, crate::direct::Ties { tets, links: &[] }, at, &[], MOST, &|n, f| team.run(n, f))).as_ref()?;
        if plan.cost().1 >= steps * STEP * n as f64 {
            return None;
        }
        if let Some(f) = self.late_factor.get() {
            return Some(f);
        }
        // (Or another load of these had it made while this one waited.)
        let Some(_room) = crate::budget::Room::of((8.0 * plan.held()) as u64) else { return self.late_factor.get() };
        Some(self.late_factor.get_or_init(|| self.factored(team, plan)))
    }

    /// Whether a factor solves them.
    pub fn direct(&self) -> bool {
        self.plan.is_some()
    }

    /// Of equations that left nodes to the end, if they are solved by a factor: what they come to as
    /// those see them, a full square by columns, its lower half good.
    pub fn seen(&self) -> Option<&[f64]> {
        let p = self.plan.as_ref()?;
        let Made::Double(f) = Team::with(self.threads, |team| self.factor.get_or_init(|| self.made(team, p))) else { return None };
        Some(&f.seen)
    }

    /// And what `b` comes to as those see it.
    pub fn left_open(&self, b: &[f64]) -> Vec<f64> {
        let Some(Made::Double(f)) = self.factor.get() else { return Vec::new() };
        let mut turned = vec![0.0; b.len()];
        for (b, &t) in b.chunks_exact(3).zip(&f.turn) {
            turned[3 * t as usize..3 * t as usize + 3].copy_from_slice(b);
        }
        Team::with(self.threads, |team| f.left_open(&mut turned, &mut f.room(), &|n, f| team.run(n, f)))
    }

    /// Ready to solve: with springs that hold some of the nodes left to the end, which then see `seen`.
    pub fn close(&mut self, springs: &[(u32, M3)], seen: &[f64]) {
        let made = self.factor.take();
        self.relink(&[], springs);
        self.open = 0;
        if let Some(Made::Double(mut f)) = made {
            f.close(seen);
            self.factor = Made::Double(f).into();
        }
    }

    /// Makes the preconditioner now.
    pub fn prepare(&self) {
        Team::with(self.threads, |team| {
            match &self.plan {
                Some(p) => { self.factor.get_or_init(|| self.made(team, p)); }
                None => { self.ready.get_or_init(|| self.cycle(team)); }
            }
        });
    }

    /// Conjugate gradients on `a x = b` from `x`, until the residual is `opts.tol` of `b`.
    /// `plain`: preconditioned by the diagonal blocks alone.
    pub fn solve(&self, b: &[f64], x: &mut [f64], opts: &CgOptions, plain: bool) -> CgReport {
        self.solve_with(b, x, opts, plain, None)
    }

    /// [`Self::solve`] from nothing, for equations of [`worth::OFTEN`]: by the factor alone where that
    /// is as good as exact (in double precision, no pivot lost).
    pub fn solve_often(&self, b: &[f64], x: &mut [f64], opts: &CgOptions) -> CgReport {
        let Some(p) = &self.plan else { return self.solve(b, x, opts, false) };
        let done = Team::with(self.threads, |team| {
            let Made::Double(f) = self.factor.get_or_init(|| self.made(team, p)) else { return false };
            if f.poor > 0 {
                return false;
            }
            let mut turned = vec![0.0; x.len()];
            for (b, &t) in b.chunks_exact(3).zip(&f.turn) {
                turned[3 * t as usize..3 * t as usize + 3].copy_from_slice(b);
            }
            f.solve(&mut turned, &mut f.room(), &|n, f| team.run(n, f));
            for (x, &t) in x.chunks_exact_mut(3).zip(&f.turn) {
                x.copy_from_slice(&turned[3 * t as usize..3 * t as usize + 3]);
            }
            true
        });
        if done { CgReport { iterations: 0, rel_residual: 0.0, converged: true, timed_out: false } } else { self.solve(b, x, opts, false) }
    }

    /// The same, with what `aid(each, r, z)` adds to each step's `z` for the residual `r` (symmetric:
    /// part of the preconditioner, where that is no factor).
    pub fn solve_with(&self, b: &[f64], x: &mut [f64], opts: &CgOptions, plain: bool, aid: Option<Aid>) -> CgReport {
        let dbg = std::env::var_os("PLOCEUS_SIM_DEBUG").is_some();
        let t = Instant::now();
        let (b, mut y) = (self.there(b), self.there(x));
        if !plain && aid.is_none() && self.plan.is_none() {
            let (y, rep) = self.together(vec![(b, y, opts.clone())]).swap_remove(0);
            self.back(&y, x);
            return rep;
        }
        let rep = Team::with(self.threads, |team| {
            let mut had = 0;
            let before = || self.before.lock().unwrap_or_else(|e| e.into_inner());
            if !plain && self.plan.is_some() && self.factor.get().is_none() {
                let old = before().clone();
                if let Some(f) = old {
                    let rep = self.iterate(team, By::Factor(&f), &b, &mut y, &CgOptions { max_iter: opts.max_iter.min(BY_THE_OLD), ..opts.clone() }, None);
                    if dbg {
                        eprintln!("multigrid by the factor before: pcg {:?} ({} it), residual {:.1e}", t.elapsed(), rep.iterations, rep.rel_residual);
                    }
                    if rep.converged || rep.timed_out {
                        return rep;
                    }
                    had = rep.iterations;
                }
                // (Not two of them at a time.)
                before().take();
            }
            let by = match &self.plan {
                _ if plain => By::Own,
                Some(p) => By::Factor(self.factor.get_or_init(|| self.made(team, p))),
                None => By::Cycle(self.ready.get_or_init(|| self.cycle(team))),
            };
            let t1 = t.elapsed();
            let mut rep = self.iterate(team, by, &b, &mut y, opts, aid);
            rep.iterations += had;
            if dbg {
                eprintln!("multigrid setup {t1:?}; pcg {:?} ({} it)", t.elapsed() - t1, rep.iterations);
            }
            rep
        });
        self.back(&y, x);
        rep
    }

    /// Conjugate gradients on what the factor makes of it: it is nearly the matrix itself, so they
    /// are a step or two. (All in double precision: what single leaves out of one step of a part
    /// with a sliver in it is more than the step.)
    fn by_the_factor(&self, team: &Team, f: &Made, b: &[f64], size: f64, y: &mut [f64], opts: &CgOptions) -> CgReport {
        let n = b.len();
        let from = &self.a.from;
        let ns = self.a.parts.len();
        let of = |k: usize| 3 * from[k]..3 * from[k + 1];
        let mut desk = self.a.desk();
        let mut times = |x: &[f64], y: &mut [f64]| self.times(team, x, y, &mut desk);
        let turn = f.turn();
        let place = |k: usize| 3 * turn[self.order.old[k] as usize] as usize;
        fn by<T: crate::direct::Num>(team: &Team, f: &crate::direct::Factor<T>, from: &[usize], place: &(dyn Fn(usize) -> usize + Sync), room: &mut (Vec<T>, Vec<T>), r: &[f64], z: &mut [f64]) {
            let ns = from.len() - 1;
            if room.0.is_empty() {
                *room = (vec![T::default(); r.len()], f.room());
            }
            // (In units of what is left, so nothing gets too small for single precision.)
            let unit = r.iter().fold(0.0f64, |m, x| m.max(x.abs())).max(1e-300);
            let (turned, carry) = room;
            let to = Shared::of(turned);
            // Safety (both): each node has its own turn, and its own place.
            team.run(ns, |k| (from[k]..from[k + 1]).for_each(|i| { let p = place(i); (0..3).for_each(|d| unsafe { *to.at(p + d) = T::of(r[3 * i + d] / unit) }) }));
            f.solve(turned, carry, &|n, f| team.run(n, f));
            let z = Shared::of(z);
            team.run(ns, |k| (from[k]..from[k + 1]).for_each(|i| { let p = place(i); (0..3).for_each(|d| unsafe { *z.at(3 * i + d) = unit * turned[p + d].wide() }) }));
        }
        let (mut single, mut double) = Default::default();
        let mut solve = |r: &[f64], z: &mut [f64]| match f {
            Made::Single(f) => by(team, f, from, &place, &mut single, r, z),
            Made::Double(f) => by(team, f, from, &place, &mut double, r, z),
        };
        let mut r = b.to_vec();
        if y.iter().any(|y| *y != 0.0) {
            times(y, &mut r);
            r.iter_mut().zip(b).for_each(|(r, b)| *r = b - *r);
        }
        let (mut p, mut q, mut z, mut was) = (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        let enough = (opts.tol * size).powi(2);
        let all = |a: &[f64], b: &[f64]| team.sum(ns, |k| dot(&a[of(k)], &b[of(k)]));
        let (mut rr, mut rz, mut it, mut timed_out) = (all(&r, &r), 1.0, 0, false);
        let mut least = (rr, 0);
        while rr > enough && it < opts.max_iter && it < least.1 + 300 {
            if it >= 8 && opts.deadline.is_some_and(|d| Instant::now() > d) {
                timed_out = true;
                break;
            }
            solve(&r, &mut z);
            let (now, before) = (all(&r, &z), all(&was, &z));
            let beta = if it == 0 { 0.0 } else { (now - before) / rz };
            rz = now;
            was.copy_from_slice(&r);
            p.iter_mut().zip(&z).for_each(|(p, z)| *p = z + beta * *p);
            times(&p, &mut q);
            let pq = all(&p, &q);
            if !(pq > 0.0) {
                break;
            }
            let alpha = rz / pq;
            y.iter_mut().zip(&p).for_each(|(y, p)| *y += alpha * p);
            r.iter_mut().zip(&q).for_each(|(r, q)| *r -= alpha * q);
            rr = all(&r, &r);
            it += 1;
            if rr < 0.98 * least.0 {
                least = (rr, it);
            }
        }
        let rel = rr.sqrt() / size;
        CgReport { iterations: it, rel_residual: rel, converged: rel <= opts.tol, timed_out }
    }

    fn iterate(&self, team: &Team, by: By, b: &[f64], y: &mut Vec<f64>, opts: &CgOptions, aid: Option<Aid>) -> CgReport {
        if let By::Factor(f) = by {
            let from = &self.a.from;
            let size = team.sum(self.a.parts.len(), |k| dot(&b[3 * from[k]..3 * from[k + 1]], &b[3 * from[k]..3 * from[k + 1]])).sqrt();
            if size == 0.0 {
                y.fill(0.0);
                return CgReport { iterations: 0, rel_residual: 0.0, converged: true, timed_out: false };
            }
            return self.by_the_factor(team, f, b, size, y, opts);
        }
        match self.start(team, b, std::mem::take(y), opts) {
            Err((x, rep)) => { *y = x; rep }
            Ok(mut lane) => {
                let mut room = Room::new(self, if let By::Cycle(c) = by { Some(c) } else { None });
                self.steps(team, by, &mut lane, &mut room, aid, &|| false);
                let rep = lane.report();
                *y = lane.y;
                rep
            }
        }
    }

    /// Adds to `y` what the links' parts that stand on their nodes one by one hold `x` with beyond what the links themselves do. (The
    /// sweeps go by the first, which are in each node's own block; what is left for the corners has to go by the second. Going by the
    /// first there too, parts that are pressed on each other and go together were held back where they were.)
    fn slack(&self, team: &Team, x: Shared<f32>, y: Shared<f32>) {
        if self.lumps.is_empty() {
            return;
        }
        // Safety, all through: each piece writes to its own nodes only, and nobody to `x`.
        let at = |i: u32| -> [f64; 3] { std::array::from_fn(|d| unsafe { *x.at(3 * i as usize + d) as f64 }) };
        let mut pulls = vec![[0.0; 3]; self.links.len()];
        let to = Shared::of(&mut pulls);
        team.run(self.links.len().div_ceil(256), |k| {
            for q in 256 * k..self.links.len().min(256 * k + 256) {
                unsafe { *to.at(q) = self.links.pull(q, &self.free, at) };
            }
        });
        // (The lumps are those of the nodes that have links, in the same order.)
        team.run(self.lumps.len().div_ceil(64), |k| {
            for q in 64 * k..self.lumps.len().min(64 * k + 64) {
                let (i, m) = &self.lumps[q];
                let mut f = times3(m, at(*i));
                let free = &self.free[*i as usize];
                let loose = crate::sparse::is_identity(free);
                let until = self.ties.get(q + 1).map_or(self.tied.len(), |t| t.1 as usize);
                for &(l, c) in &self.tied[self.ties[q].1 as usize..until] {
                    let v = if loose { pulls[l as usize] } else { times3(free, pulls[l as usize]) };
                    (0..3).for_each(|d| f[d] -= c * v[d]);
                }
                (0..3).for_each(|d| unsafe { *y.at(3 * *i as usize + d) += f[d] as f32 });
            }
        });
    }

    /// `room.x`: one cycle on `r` times `by`.
    fn precondition(&self, team: &Team, c: &Cycle, r: &[f64], by: f64, room: &mut Room) {
        let ns = c.fine.len();
        let (fa, fc) = (&self.a.from, &self.corner.from);
        let [b, x, left, cb, cx, cleft] = [&mut room.b, &mut room.x, &mut room.left, &mut room.cb, &mut room.cx, &mut room.cleft].map(|v| Shared::of(v));
        let first = |of: &std::ops::Range<usize>, k: usize| of.start + k;
        // Safety, all through: a job's pieces write to their own blocks only, and read from others
        // only what an earlier job has written (blocks of a colour do not touch).
        for of in &self.order.colours {
            team.run(of.len(), |k| unsafe {
                let k = first(of, k);
                for i in 3 * fa[k]..3 * fa[k + 1] {
                    *b.at(i) = (r[i] * by) as f32;
                }
                c.fine[k].down(fa[k], b, x);
            });
        }
        team.run(ns, |k| unsafe { c.fine[k].left(fa[k], x, left) });
        self.slack(team, x, left);
        for &(i, m) in &self.held {
            let i = 3 * i as usize;
            unsafe {
                let v = [*left.at(i), *left.at(i + 1), *left.at(i + 2)];
                (0..3).for_each(|d| *left.at(i + d) = m[3 * d] * v[0] + m[3 * d + 1] * v[1] + m[3 * d + 2] * v[2]);
            }
        }
        // Down to the corners: each its own and half of each middle beside it.
        let corner_start = |k: usize| unsafe {
            for i in fc[k]..fc[k + 1] {
                let own = self.order.new[self.order.corner_old[i] as usize] as usize;
                let mut s = F4::all(0.0);
                for &m in &c.middles.1[c.middles.0[i] as usize..c.middles.0[i + 1] as usize] {
                    s = s.add(left.get3(m as usize));
                }
                cb.put3(i, left.get3(own).add(s.mul(F4::all(0.5))));
            }
            c.corner[k].down(fc[k], cb, cx);
        };
        for of in &self.order.colours {
            team.run(of.len(), |k| corner_start(first(of, k)));
        }
        team.run(ns, |k| unsafe { c.corner[k].left(fc[k], cx, cleft) });
        c.below.slack.add(team, cx, cleft);
        c.below.ways.first_t.put(team, &mut room.cleft, &mut room.below[0][0], 1.0, false);
        c.below.cycle(team, 0, &mut room.below);
        c.below.ways.first.put(team, &mut room.below[0][1], &mut room.cx, 1.0, true);
        let cx = Shared::of(&mut room.cx);
        c.below.slack.add(team, cx, cb);
        for of in self.order.colours.iter().rev() {
            team.run(of.len(), |k| unsafe { c.corner[first(of, k)].up(fc[first(of, k)], cb, cx) });
        }
        // And back up.
        let half = F4::all(0.5);
        let mut held = self.held.iter().peekable();
        let mut kept: Vec<(u32, F4)> = Vec::with_capacity(self.held.len());
        for &(i, m) in held.by_ref() {
            unsafe {
                let e = self.ends[i as usize];
                let v = cx.get3(e[0] as usize).add(cx.get3(e[1] as usize)).mul(half).get();
                let v: [f32; 4] = std::array::from_fn(|d| if d < 3 { m[3 * d] * v[0] + m[3 * d + 1] * v[1] + m[3 * d + 2] * v[2] } else { 0.0 });
                kept.push((i, x.get3(i as usize).add(F4::new(v))));
            }
        }
        team.run(ns, |k| unsafe {
            for i in fa[k]..fa[k + 1] {
                let e = self.ends[i];
                x.put3(i, x.get3(i).add(cx.get3(e[0] as usize).add(cx.get3(e[1] as usize)).mul(half)));
            }
        });
        kept.iter().for_each(|&(i, v)| unsafe { x.put3(i as usize, v) });
        self.slack(team, x, b);
        for of in self.order.colours.iter().rev() {
            team.run(of.len(), |k| unsafe { c.fine[first(of, k)].up(fa[first(of, k)], b, x) });
        }
    }
}

/// Room for the cycles of one solve.
struct Room {
    b: Vec<f32>,
    x: Vec<f32>,
    left: Vec<f32>,
    cb: Vec<f32>,
    cx: Vec<f32>,
    cleft: Vec<f32>,
    below: Vec<[Vec<f32>; 3]>,
}

impl Room {
    fn new(s: &System, c: Option<&Cycle>) -> Room {
        let (n, nc) = (3 * s.a.nodes(), 3 * s.corner.nodes());
        let v = |n: usize| vec![0.0f32; n];
        let below = c.map_or(Vec::new(), |c| c.below.ways.sizes.iter().map(|&n| [v(n), v(n), v(n)]).collect());
        Room { b: v(n), x: v(n), left: v(n), cb: v(nc), cx: v(nc), cleft: v(nc), below }
    }
}

/// Added up in eight sums, the same way everywhere.
fn dot32(a: &[f32], b: &[f32]) -> f32 {
    let (ca, cb) = (a.chunks_exact(8), b.chunks_exact(8));
    let rest: f32 = ca.remainder().iter().zip(cb.remainder()).map(|(x, y)| x * y).sum();
    let mut s = [0.0f32; 8];
    for (x, y) in ca.zip(cb) {
        for k in 0..8 {
            s[k] += x[k] * y[k];
        }
    }
    ((s[0] + s[4]) + (s[1] + s[5])) + ((s[2] + s[6]) + (s[3] + s[7])) + rest
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    let (ca, cb) = (a.chunks_exact(4), b.chunks_exact(4));
    let rest: f64 = ca.remainder().iter().zip(cb.remainder()).map(|(x, y)| x * y).sum();
    let mut s = [0.0f64; 4];
    for (x, y) in ca.zip(cb) {
        for k in 0..4 {
            s[k] += x[k] * y[k];
        }
    }
    (s[0] + s[2]) + (s[1] + s[3]) + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each of 100 nodes on a ring is joined to all the others alike: to none of them strongly. A thin tube's
    /// levels came near that, and what was left went into one dense solve of 6,804.
    #[test]
    fn levels_get_smaller_where_nothing_is_strongly_joined() {
        let n = 100usize;
        let at = |i: usize| {
            let (s, c) = ploceus_geom::math::Math::dsin_cos(i as f64 * std::f64::consts::TAU / n as f64);
            [40.0 * c, 40.0 * s, (i % 7) as f64]
        };
        let rigid: Vec<[[f64; 6]; 3]> = (0..n).map(at).map(|[x, y, z]| [[1.0, 0.0, 0.0, 0.0, z, -y], [0.0, 1.0, 0.0, -z, 0.0, x], [0.0, 0.0, 1.0, y, -x, 0.0]]).collect();
        let place: Vec<u32> = (0..n as u32).collect();
        Team::with(2, |team| {
            let a = Bsr::<3, 3>::build(team, n, n, |i, put| {
                for j in (0..n).filter(|&j| j != i) {
                    (0..3).for_each(|r| put.at(j)[r][r] = -1.0);
                }
                (0..3).for_each(|r| put.at(i)[r][r] = n as f64);
            });
            let (ways, _) = Ways::new(team, &a, &rigid, &place);
            assert!(ways.sizes.last().is_some_and(|&l| l <= 6 * LAST), "levels {:?}", ways.sizes);
        });
    }
    /// A block that another only just holds: how far it goes as a whole drowned all the rest in single precision, and the steps stood still. See [`PROP`].
    #[test]
    fn a_part_held_by_next_to_nothing_takes_few_steps() {
        use crate::fea::{tensor_of, stiffness, Elastic, QuadMesh};
        use crate::tetmesh::{self, SizeGrid, TetMeshOptions};
        let block = |lo: [f64; 3], hi: [f64; 3]| {
            let (v, t) = tetmesh::box_surface(lo, hi);
            QuadMesh::from_linear(&tetmesh::tetrahedralize(&v, &t, &SizeGrid::uniform(lo, hi, 2.5, 12), &TetMeshOptions::default()).unwrap())
        };
        let meshes = [block([0.0; 3], [20.0, 20.0, 10.0]), block([0.0, 0.0, 10.0], [20.0, 20.0, 40.0])];
        let c = tensor_of(&Elastic::isotropic(2100.0, 0.35, 1.0).stiffness());
        let under = meshes[0].nodes.len();
        let at: Vec<[f64; 3]> = meshes.iter().flat_map(|m| m.nodes.iter().copied()).collect();
        let tets: Vec<[u32; 10]> = meshes[0].tets.iter().copied().chain(meshes[1].tets.iter().map(|t| t.map(|i| i + under as u32))).collect();
        let few = meshes[0].tets.len();
        let blocks = |e: usize| if e < few { stiffness(&meshes[0], e, &c) } else { stiffness(&meshes[1], e - few, &c) };
        let free: Vec<M3> = at.iter().map(|p| if p[2] < 1e-9 { [0.0; 9] } else { [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0] }).collect();
        let mut system = System::new(&Elements { nodes: at.len(), tets: &tets, blocks: &blocks, free: &free, at: &at, worth: 0.0, kin: None, last: &[], changes: true }, 4);
        let mut spine = crate::spine::Spine::new(&meshes.iter().map(|m| (&m.nodes[..], &m.tets[..])).collect::<Vec<_>>(), &free, &at, &system);
        let top: Vec<u32> = (0..under as u32).filter(|&i| at[i as usize][2] > 10.0 - 1e-9).collect();
        let links: Vec<Link> = (under..at.len()).filter(|&i| at[i][2] < 10.0 + 1e-9).map(|i| {
            let far = |j: u32| { let (p, q) = (at[i], at[j as usize]); (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) };
            let near = top.iter().copied().min_by(|&a, &b| far(a).total_cmp(&far(b)).then(a.cmp(&b))).unwrap();
            Link { nodes: vec![(i as u32, 1.0), (near, -1.0)], spring: [1e-6, 0.0, 0.0, 0.0, 1e-6, 0.0, 0.0, 0.0, 1e-6] }
        }).collect();
        system.relink(&links, &[]);
        spine.joined(&at, links.iter().map(|l| (&l.nodes[..], l.spring)));
        let load: Vec<f64> = at.iter().flat_map(|p| if p[2] > 40.0 - 1e-9 { [1.0, 0.0, -2.0] } else { [0.0; 3] }).collect();
        let aid = |each: Each, r: &[f64], z: &mut [f64]| spine.go(each, &at, r, z);
        let mut u = vec![0.0; load.len()];
        let done = system.solve_with(&load, &mut u, &CgOptions { tol: 1e-5, threads: 4, ..Default::default() }, false, Some(&aid));
        assert!(done.converged && done.iterations < 60, "{done:?}");
    }
    /// A block that stands on another by nothing but the links between them, pushed aside and down: the two lean as one.
    /// (Where the levels knew of the links only what each does to its own node, this took 154 steps, and now 34.)
    #[test]
    fn parts_that_press_on_each_other_take_few_steps() {
        use crate::fea::{tensor_of, stiffness, Elastic, QuadMesh};
        use crate::tetmesh::{self, SizeGrid, TetMeshOptions};
        let block = |lo: [f64; 3], hi: [f64; 3]| {
            let (v, t) = tetmesh::box_surface(lo, hi);
            QuadMesh::from_linear(&tetmesh::tetrahedralize(&v, &t, &SizeGrid::uniform(lo, hi, 2.5, 12), &TetMeshOptions::default()).unwrap())
        };
        let meshes = [block([0.0; 3], [20.0, 20.0, 10.0]), block([0.0, 0.0, 10.0], [20.0, 20.0, 40.0])];
        let c = tensor_of(&Elastic::isotropic(2100.0, 0.35, 1.0).stiffness());
        let under = meshes[0].nodes.len();
        let at: Vec<[f64; 3]> = meshes.iter().flat_map(|m| m.nodes.iter().copied()).collect();
        let tets: Vec<[u32; 10]> = meshes[0].tets.iter().copied().chain(meshes[1].tets.iter().map(|t| t.map(|i| i + under as u32))).collect();
        let few = meshes[0].tets.len();
        let blocks = |e: usize| if e < few { stiffness(&meshes[0], e, &c) } else { stiffness(&meshes[1], e - few, &c) };
        let free: Vec<M3> = at.iter().map(|p| if p[2] < 1e-9 { [0.0; 9] } else { [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0] }).collect();
        // Each node of the one's foot to the four nearest it of the other's top.
        let top: Vec<u32> = (0..under as u32).filter(|&i| at[i as usize][2] > 10.0 - 1e-9).collect();
        let links: Vec<Link> = (under..at.len()).filter(|&i| at[i][2] < 10.0 + 1e-9).map(|i| {
            let far = |j: u32| { let (p, q) = (at[i], at[j as usize]); (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) };
            let mut near = top.clone();
            near.sort_by(|&a, &b| far(a).total_cmp(&far(b)).then(a.cmp(&b)));
            Link { nodes: std::iter::once((i as u32, 1.0)).chain(near[..4].iter().map(|&j| (j, -0.25))).collect(), spring: [3e3, 0.0, 0.0, 0.0, 3e3, 0.0, 0.0, 0.0, 1e4] }
        }).collect();
        let load: Vec<f64> = at.iter().flat_map(|p| if p[2] > 40.0 - 1e-9 { [1.0, 0.0, -2.0] } else { [0.0; 3] }).collect();
        // And a screw's worth: the whole of the upper one's top held to the whole of the lower one's, by their means.
        let roof: Vec<u32> = (under as u32..at.len() as u32).filter(|&i| at[i as usize][2] > 40.0 - 1e-9).collect();
        let mean = |of: &[u32], by: f64| of.iter().map(|&i| (i, by / of.len() as f64)).collect::<Vec<_>>();
        let screw = Link { nodes: [mean(&roof, 1.0), mean(&top, -1.0)].concat(), spring: [2e4, 0.0, 0.0, 0.0, 2e4, 0.0, 0.0, 0.0, 2e5] };
        assert!(screw.nodes.len() > 4 * WIDE);
        let bits = |threads: usize, screwed: bool| {
            let mut system = System::new(&Elements { nodes: at.len(), tets: &tets, blocks: &blocks, free: &free, at: &at, worth: 0.0, kin: None, last: &[], changes: true }, threads);
            let all: Vec<Link> = links.iter().chain(Some(&screw).filter(|_| screwed)).map(|l| Link { nodes: l.nodes.clone(), spring: l.spring }).collect();
            system.relink(&all, &[]);
            let mut u = vec![0.0; load.len()];
            let done = system.solve(&load, &mut u, &CgOptions { tol: 1e-8, threads, ..Default::default() }, false);
            assert!(done.converged && done.iterations < 40, "{screwed} {done:?}");
            // And what it found does hold the load.
            let mut f = vec![0.0; u.len()];
            system.mul(&u, &mut f);
            assert!(f.iter().zip(&load).enumerate().all(|(i, (f, l))| at[i / 3][2] < 1e-9 || (f - l).abs() < 1e-5));
            u.iter().map(|v| v.to_bits()).collect::<Vec<u64>>()
        };
        for screwed in [false, true] {
            assert!(bits(1, screwed) == bits(4, screwed), "not the same on four threads");
        }
    }
}
