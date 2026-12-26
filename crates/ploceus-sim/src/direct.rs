//! The equations of a mesh solved at once: a Cholesky factor made front by front, after which each
//! answer costs one pass down and one up. Worth its making where the same equations are asked many
//! things (how a part rings, how parts press on each other), or where a slender part would take
//! multigrid a hundred steps.
//!
//! The elements are halved again and again where the cut between them is narrowest. The nodes on a
//! cut are eliminated after both halves, so all that one half knows of the other is a dense matrix
//! over the cuts round it (George 1973, "Nested dissection of a regular finite element mesh"; Duff
//! and Reid 1983, "The multifrontal solution of indefinite sparse symmetric linear equations").

/// A piece of the mesh: what is eliminated once its halves are done, and what is left round it.
pub(crate) struct Front {
    /// Its halves (none: a leaf).
    pub halves: Option<[u32; 2]>,
    /// The elements of a leaf.
    pub elements: Vec<u32>,
    /// Nodes eliminated here, then those round it, which are eliminated later; the latter in the
    /// order of that.
    pub own: Vec<u32>,
    pub round: Vec<u32>,
}

/// In what order the nodes are eliminated.
pub(crate) struct Plan {
    /// Halves before what they are halves of; the last is the whole.
    pub fronts: Vec<Front>,
}

/// Elements in a leaf.
const LEAF: usize = 12;
/// A piece of fewer is not worth smoothing the cut of.
const SMOOTH: usize = 200;
/// How often the smoothing goes over a cut, and how many moves for the worse in a row it tries.
const PASSES: usize = 3;
const TRIES: usize = 40;

/// What ties nodes to each other: the elements, and links after them.
#[derive(Clone, Copy)]
pub(crate) struct Ties<'a> {
    pub tets: &'a [[u32; 10]],
    pub links: &'a [Vec<u32>],
}

impl<'a> Ties<'a> {
    fn len(self) -> usize {
        self.tets.len() + self.links.len()
    }
    #[inline(always)]
    fn of(self, e: u32) -> &'a [u32] {
        let e = e as usize;
        if e < self.tets.len() { &self.tets[e] } else { &self.links[e - self.tets.len()] }
    }
    /// Those that are enough to go from one to the next by: a tetrahedron's corners.
    fn ends(self, e: u32) -> &'a [u32] {
        if (e as usize) < self.tets.len() { &self.of(e)[..4] } else { self.of(e) }
    }
}

struct Halving<'a> {
    ties: Ties<'a>,
    mid: Vec<[f32; 3]>,
    /// Elements of each node.
    ptr: Vec<u32>,
    of: Vec<u32>,
}

/// A piece still to be looked at, as a tree.
struct Piece {
    halves: Option<Box<[Piece; 2]>>,
    elements: Vec<u32>,
    own: Vec<u32>,
}

/// A piece's elements, along each axis.
type Along = [Vec<u32>; 3];

/// A piece halved: each half's elements and the nodes only it has, those on the cut, and how many
/// are round the whole piece.
struct Cut {
    halves: [(Along, Vec<u32>); 2],
    own: Vec<u32>,
    round: usize,
}

/// Multiplications to eliminate `own` nodes with `round` round them.
fn work(own: usize, round: usize) -> f64 {
    let (b, m) = (3.0 * round as f64, 3.0 * (own + round) as f64);
    (m * m * m - b * b * b) / 6.0
}

/// Room for one thread: what is known of each node and element while a piece is being halved.
struct Marks {
    /// Per node: how many of the piece's elements have it, and those met so far.
    all: Vec<u16>,
    met: Vec<u16>,
    /// Per element: 1 in the piece, 2 seen.
    seen: Vec<u8>,
}

impl Halving<'_> {
    /// Where along `seq` the fewest nodes are in elements of both sides, and how many (by `kept`,
    /// those last to be eliminated count nothing: they stay whatever is done).
    fn narrowest(&self, seq: &[u32], m: &mut Marks) -> (f64, usize) {
        let n = seq.len();
        let (lo, hi) = ((n * 3 / 10).max(1), (n * 7 / 10).max(2).min(n - 1));
        let (mut open, mut best) = (0i64, (f64::INFINITY, n / 2));
        for (i, &e) in seq.iter().enumerate() {
            for &v in self.ties.of(e) {
                let v = v as usize;
                m.met[v] += 1;
                open += (m.met[v] == 1) as i64;
                open -= (m.met[v] == m.all[v]) as i64;
            }
            let k = i + 1;
            if k >= lo && k <= hi {
                // (An even cut is worth a little more: the halves are halved again.)
                let off = (2.0 * k as f64 / n as f64 - 1.0).abs();
                let cost = open as f64 * (1.0 + 0.6 * off * off);
                if cost < best.0 {
                    best = (cost, k);
                }
            }
        }
        for &e in seq {
            self.ties.of(e).iter().for_each(|&v| m.met[v as usize] = 0);
        }
        best
    }

    /// The piece's elements by how far they are from one end of it, going from element to element.
    fn outwards(&self, piece: &[u32], m: &mut Marks) -> Vec<u32> {
        piece.iter().for_each(|&e| m.seen[e as usize] = 1);
        let mut out: Vec<u32> = Vec::with_capacity(piece.len());
        let mut start = piece[0];
        for pass in 0..2u8 {
            out.clear();
            let (was, is) = (1 + pass, 2 + pass);
            let mut next = 0;
            let mut rest = piece.iter();
            let mut from = Some(start);
            while let Some(s) = from {
                if m.seen[s as usize] == was {
                    m.seen[s as usize] = is;
                    out.push(s);
                }
                while next < out.len() {
                    let e = out[next];
                    next += 1;
                    for &v in self.ties.ends(e) {
                        for &o in &self.of[self.ptr[v as usize] as usize..self.ptr[v as usize + 1] as usize] {
                            if m.seen[o as usize] == was {
                                m.seen[o as usize] = is;
                                out.push(o);
                            }
                        }
                    }
                }
                from = rest.find(|&&e| m.seen[e as usize] == was).copied();
            }
            start = out[out.len() - 1];
        }
        piece.iter().for_each(|&e| m.seen[e as usize] = 0);
        out
    }

    /// Moves elements from one side of a cut to the other while that leaves fewer nodes on it: one
    /// after another the best there is, a few for the worse too, and back to the least there was
    /// (Fiduccia and Mattheyses 1982, "A linear-time heuristic for improving network partitions").
    /// `all`: how many of the piece's elements each node is in.
    fn smooth(&self, piece: &[u32], first: usize, m: &mut Marks) {
        let n = piece.len();
        let (lo, hi) = (n * 3 / 10, n * 7 / 10);
        // Per element (`seen`): 1 on the first side, 2 on the second, 0 not in the piece, and 4 more
        // once moved. Per node (`met`): how many of its elements are on the first side.
        piece[..first].iter().for_each(|&e| self.ties.of(e).iter().for_each(|&v| m.met[v as usize] += 1));
        // Nodes fewer on the cut with `e` on the other side.
        let gain = |e: u32, m: &Marks| -> i32 {
            let on_first = m.seen[e as usize] & 1 == 1;
            self.ties.of(e)
                .iter()
                .map(|&v| {
                    let (a, all) = (m.met[v as usize], m.all[v as usize]);
                    let own = if on_first { a } else { all - a };
                    // (Alone on its side with others across: off the cut. None across: on it now.)
                    if own == all { -((all > 1) as i32) } else { (own == 1) as i32 }
                })
                .sum()
        };
        let mut size = first;
        for _ in 0..PASSES {
            // By gain, best first; stale ones are left in and passed over.
            let mut heap: std::collections::BinaryHeap<(i32, std::cmp::Reverse<u32>)> = Default::default();
            for &e in piece {
                if self.ties.of(e).iter().any(|&v| { let a = m.met[v as usize]; a > 0 && a < m.all[v as usize] }) {
                    heap.push((gain(e, m), std::cmp::Reverse(e)));
                }
            }
            let (mut sum, mut best, mut upto) = (0, 0, 0);
            let mut moved: Vec<u32> = Vec::new();
            let was = size;
            let mut size_best = size;
            let off = |size: usize| (2 * size).abs_diff(n);
            while let Some((g, std::cmp::Reverse(e))) = heap.pop() {
                let side = m.seen[e as usize];
                if side & 4 != 0 || gain(e, m) != g {
                    continue;
                }
                let to = if side == 1 { size - 1 } else { size + 1 };
                if (to < lo || to > hi) && off(to) > off(size) {
                    continue;
                }
                size = to;
                m.seen[e as usize] = (3 - side) | 4;
                sum += g;
                moved.push(e);
                for &v in self.ties.of(e) {
                    if side == 1 { m.met[v as usize] -= 1 } else { m.met[v as usize] += 1 }
                }
                for &v in self.ties.of(e) {
                    for &o in &self.of[self.ptr[v as usize] as usize..self.ptr[v as usize + 1] as usize] {
                        if matches!(m.seen[o as usize], 1 | 2) && m.all[v as usize] < 200 {
                            heap.push((gain(o, m), std::cmp::Reverse(o)));
                        }
                    }
                }
                if sum > best || sum == best && off(size) < off(size_best) {
                    (best, upto, size_best) = (sum, moved.len(), size);
                }
                if moved.len() > upto + TRIES {
                    break;
                }
            }
            for (k, &e) in moved.iter().enumerate() {
                let s = m.seen[e as usize] & 3;
                m.seen[e as usize] = if k < upto { s } else { 3 - s };
                if k >= upto {
                    for &v in self.ties.of(e) {
                        if s == 1 { m.met[v as usize] -= 1 } else { m.met[v as usize] += 1 }
                    }
                }
            }
            size = if upto == 0 { was } else { size_best };
            if best == 0 {
                break;
            }
        }
        piece.iter().for_each(|&e| self.ties.of(e).iter().for_each(|&v| m.met[v as usize] = 0));
    }

    /// `elements`: those of the piece, along each axis; `inner`: the nodes all of whose elements are
    /// in it.
    fn halve(&self, elements: Along, inner: Vec<u32>, m: &mut Marks) -> Piece {
        match self.cut(elements, inner, m) {
            Err(leaf) => leaf,
            Ok(Cut { halves: [(first, a), (second, b)], own, .. }) => {
                let halves = Box::new([self.halve(first, a, m), self.halve(second, b, m)]);
                Piece { halves: Some(halves), elements: Vec::new(), own }
            }
        }
    }

    /// The elements and nodes of each half, and the nodes between them; or a leaf.
    fn cut(&self, elements: Along, inner: Vec<u32>, m: &mut Marks) -> Result<Cut, Piece> {
        let n = elements[0].len();
        if n <= LEAF {
            let [e, ..] = elements;
            return Err(Piece { halves: None, elements: e, own: inner });
        }
        let mut all = 0;
        for &e in &elements[0] {
            for &v in self.ties.of(e) {
                all += (m.all[v as usize] == 0) as usize;
                m.all[v as usize] += 1;
            }
        }
        let out = if n >= SMOOTH { self.outwards(&elements[0], m) } else { Vec::new() };
        let ways = elements.iter().chain((n >= SMOOTH).then_some(&out));
        let (_, at, seq) = ways.map(|seq| { let (cost, at) = self.narrowest(seq, m); (cost, at, seq) }).reduce(|a, b| if b.0 < a.0 { b } else { a }).expect("three at least");
        // Per element (`seen`): which half it is in.
        seq[..at].iter().for_each(|&e| m.seen[e as usize] = 1);
        seq[at..].iter().for_each(|&e| m.seen[e as usize] = 2);
        if n >= SMOOTH {
            self.smooth(seq, at, m);
        }
        let mut halves: [(Along, Vec<u32>); 2] = Default::default();
        for (d, along) in elements.iter().enumerate() {
            for &e in along {
                halves[m.seen[e as usize] as usize - 1].0[d].push(e);
            }
        }
        // Whose are the nodes now: of one half, of the other, or on the cut.
        for &e in &elements[0] {
            let side = m.seen[e as usize] as u16;
            m.seen[e as usize] = 0;
            for &v in self.ties.of(e) {
                m.all[v as usize] = 0;
                m.met[v as usize] |= side;
            }
        }
        let mut own = Vec::new();
        for &v in &inner {
            match m.met[v as usize] {
                k @ 1..=2 => halves[k as usize - 1].1.push(v),
                _ => own.push(v),
            }
        }
        elements[0].iter().for_each(|&e| self.ties.of(e).iter().for_each(|&v| m.met[v as usize] = 0));
        Ok(Cut { halves, own, round: all - inner.len() })
    }
}

impl Plan {
    /// `last`: nodes to be eliminated after all others.
    /// None when it would take more than `most` multiplications (which is mostly plain from the
    /// first few cuts).
    pub fn new(nodes: usize, ties: Ties, at: &[[f64; 3]], last: &[bool], most: f64, run: Run) -> Option<Plan> {
        let count = ties.len();
        let all = || (0..count as u32).flat_map(|e| ties.of(e));
        let mid = (0..count as u32).map(|e| { let v = ties.ends(e); std::array::from_fn(|d| (v.iter().map(|&k| at[k as usize][d]).sum::<f64>() / v.len() as f64) as f32) }).collect();
        let mut ptr = vec![0u32; nodes + 1];
        all().for_each(|&v| ptr[v as usize + 1] += 1);
        for i in 0..nodes {
            ptr[i + 1] += ptr[i];
        }
        let mut fill = ptr.clone();
        let mut of = vec![0; ptr[nodes] as usize];
        for e in 0..count as u32 {
            for &v in ties.of(e) {
                of[fill[v as usize] as usize] = e;
                fill[v as usize] += 1;
            }
        }
        let h = Halving { ties, mid, ptr, of };
        let is_last = |v: usize| last.get(v).copied().unwrap_or(false);
        let inner = (0..nodes).filter(|&v| h.ptr[v + 1] > h.ptr[v] && !is_last(v)).map(|v| v as u32).collect();
        // The first halvings one level at a time, each piece on whichever thread is free; from there
        // on each piece to its end. The same pieces come out in whatever order they are made.
        let marks = || Marks { all: vec![0; nodes], met: vec![0; nodes], seen: vec![0; count] };
        let spare: std::sync::Mutex<Vec<Marks>> = Default::default();
        let with = |f: &mut dyn FnMut(&mut Marks)| {
            let mut m = spare.lock().unwrap().pop().unwrap_or_else(marks);
            f(&mut m);
            spare.lock().unwrap().push(m);
        };
        enum Tree { Todo(Along, Vec<u32>), Cut([usize; 2], Vec<u32>), Done(Piece) }
        let along: Vec<std::sync::Mutex<Vec<u32>>> = (0..3).map(|_| Default::default()).collect();
        run(3, &|d| {
            let mut by: Vec<(f32, u32)> = h.mid.iter().enumerate().map(|(e, m)| (m[d], e as u32)).collect();
            by.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            *along[d].lock().unwrap() = by.into_iter().map(|b| b.1).collect();
        });
        let mut along = along.into_iter().map(|a| a.into_inner().unwrap());
        let along: Along = std::array::from_fn(|_| along.next().expect("three"));
        let mut tree: Vec<Tree> = vec![Tree::Todo(along, inner)];
        let mut level = vec![0usize];
        let mut sure = 0.0;
        while !level.is_empty() && level.len() < 32 && count > 4000 {
            let slots: Vec<std::sync::Mutex<Option<Tree>>> = level.iter().map(|&i| std::sync::Mutex::new(Some(std::mem::replace(&mut tree[i], Tree::Cut([0; 2], Vec::new()))))).collect();
            let made: Vec<std::sync::Mutex<Option<Result<Cut, Piece>>>> = level.iter().map(|_| Default::default()).collect();
            run(level.len(), &|k| {
                let Some(Tree::Todo(e, i)) = slots[k].lock().unwrap().take() else { unreachable!("each once") };
                let (mut e, mut i) = (Some(e), Some(i));
                with(&mut |m| *made[k].lock().unwrap() = Some(h.cut(e.take().unwrap_or_default(), i.take().unwrap_or_default(), m)));
            });
            let mut next = Vec::new();
            let of_level: f64 = made.iter().map(|m| if let Some(Ok(c)) = m.lock().unwrap().as_ref() { work(c.own.len(), c.round) } else { 0.0 }).sum();
            sure += of_level;
            // (What is below a level takes about as much again.)
            if sure + 0.8 * of_level > most {
                return None;
            }
            for (&i, made) in level.iter().zip(made) {
                match made.into_inner().unwrap().expect("each was made") {
                    Ok(Cut { halves: [(e1, n1), (e2, n2)], own, .. }) => {
                        let k = tree.len();
                        tree.push(Tree::Todo(e1, n1));
                        tree.push(Tree::Todo(e2, n2));
                        next.extend([k, k + 1]);
                        tree[i] = Tree::Cut([k, k + 1], own);
                    }
                    Err(leaf) => tree[i] = Tree::Done(leaf),
                }
            }
            level = next;
        }
        let slots: Vec<std::sync::Mutex<Option<Tree>>> = level.iter().map(|&i| std::sync::Mutex::new(Some(std::mem::replace(&mut tree[i], Tree::Cut([0; 2], Vec::new()))))).collect();
        run(level.len(), &|k| {
            let mut slot = slots[k].lock().unwrap();
            let Some(Tree::Todo(e, i)) = slot.take() else { unreachable!("each once") };
            let mut out = None;
            let (mut e, mut i) = (Some(e), Some(i));
            with(&mut |m| out = Some(h.halve(e.take().unwrap_or_default(), i.take().unwrap_or_default(), m)));
            *slot = out.map(Tree::Done);
        });
        for (&i, slot) in level.iter().zip(slots) {
            tree[i] = slot.into_inner().unwrap().expect("each was made");
        }
        // (Children come after what they are halves of.)
        let mut pieces: Vec<Option<Piece>> = tree.iter().map(|_| None).collect();
        for (i, t) in tree.into_iter().enumerate().rev() {
            pieces[i] = Some(match t {
                Tree::Done(p) => p,
                Tree::Cut([a, b], own) => Piece { halves: Some(Box::new([pieces[a].take().expect("made"), pieces[b].take().expect("made")])), elements: Vec::new(), own },
                Tree::Todo(..) => unreachable!("all were halved"),
            });
        }
        let mut whole = pieces[0].take().expect("the whole");
        whole.own.extend((0..nodes).filter(|&v| is_last(v)).map(|v| v as u32));
        let mut plan = Plan { fronts: Vec::new() };
        plan.put(whole);
        plan.surround(nodes, ties);
        (plan.cost().1 <= most).then_some(plan)
    }

    fn put(&mut self, p: Piece) -> u32 {
        let halves = p.halves.map(|h| {
            let [a, b] = *h;
            [self.put(a), self.put(b)]
        });
        self.fronts.push(Front { halves, elements: p.elements, own: p.own, round: Vec::new() });
        self.fronts.len() as u32 - 1
    }

    /// What is left round each front.
    fn surround(&mut self, nodes: usize, ties: Ties) {
        let mut turn = vec![u32::MAX; nodes];
        let mut k = 0;
        for f in &self.fronts {
            for &v in &f.own {
                turn[v as usize] = k;
                k += 1;
            }
        }
        let mut done = 0;
        for i in 0..self.fronts.len() {
            let f = &self.fronts[i];
            done += f.own.len() as u32;
            let mut round: Vec<u32> = match f.halves {
                None => f.elements.iter().flat_map(|&e| ties.of(e)).copied().collect(),
                Some([a, b]) => self.fronts[a as usize].round.iter().chain(&self.fronts[b as usize].round).copied().collect(),
            };
            round.retain(|&v| turn[v as usize] >= done);
            round.sort_unstable_by_key(|&v| turn[v as usize]);
            round.dedup();
            self.fronts[i].round = round;
        }
    }

    /// Numbers in the factor, and multiplications to make it.
    pub fn cost(&self) -> (f64, f64) {
        self.fronts.iter().fold((0.0, 0.0), |(z, w), f| {
            let (e, b) = (3.0 * f.own.len() as f64, 3.0 * f.round.len() as f64);
            (z + 0.5 * e * e + e * b, w + work(f.own.len(), f.round.len()))
        })
    }
}

// ---------------------------------------------------------------------------------------
// Dense pieces

/// Rows and columns of the block worked on at once, and how many columns a panel has.
const NR: usize = 6;
const PANEL: usize = 96;
const SMALL: usize = 16;

/// The few loops all the time goes into. Every number is `c = c - a b` rounded once, in the order
/// of the columns, whatever is used to work it out: the same on every machine, to the last bit.
mod kernel {
    use super::NR;

    /// What this processor has.
    #[derive(Clone, Copy, PartialEq)]
    pub enum Has {
        #[cfg(target_arch = "aarch64")]
        Neon,
        #[cfg(target_arch = "x86_64")]
        Fma,
        #[allow(dead_code)]
        Plain,
    }

    pub fn has() -> Has {
        #[cfg(target_arch = "aarch64")]
        return Has::Neon;
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma") {
            return Has::Fma;
        }
        #[cfg(not(target_arch = "aarch64"))]
        Has::Plain
    }

    // (Written once: what differs is how a whole number of lanes is fused, and that the compiler may
    // use the processor's instructions for it.)
    macro_rules! loops {
        ($name:ident, $t:ty, $v:ty, $lanes:expr, $mr:expr, $load:expr, $store:expr, $all:expr, $less:expr, $more:expr, $times:expr, $(#[$attr:meta])*) => {
            pub mod $name {
                #[allow(unused_imports)]
                use super::*;
                const MR: usize = $mr;
                const W: usize = MR / $lanes;
                /// `c -= a b^T`, `c` being `MR` by `NR`, by columns `ldc` apart, over `k` columns.
                ///
                /// # Safety
                /// The processor has what this is for; the pointers are good for that much.
                $(#[$attr])*
                pub unsafe fn block(k: usize, a: *const $t, b: *const $t, c: *mut $t, ldc: usize) {
                    unsafe {
                        let mut s: [[$v; W]; NR] = std::array::from_fn(|j| std::array::from_fn(|w| $load(c.add(j * ldc + w * $lanes))));
                        for p in 0..k {
                            let x: [$v; W] = std::array::from_fn(|w| $load(a.add(p * MR + w * $lanes)));
                            for j in 0..NR {
                                let y = $all(*b.add(p * NR + j));
                                for w in 0..W {
                                    s[j][w] = $less(s[j][w], x[w], y);
                                }
                            }
                        }
                        for j in 0..NR {
                            for w in 0..W {
                                $store(c.add(j * ldc + w * $lanes), s[j][w]);
                            }
                        }
                    }
                }
                /// `MR` rows `a` (by columns, `n` of them) times the inverse of `l^T`; `l` by columns
                /// `ld` apart, with one over its diagonal in `inv`.
                ///
                /// # Safety
                /// As for [`block`].
                $(#[$attr])*
                pub unsafe fn behind(n: usize, a: *mut $t, l: *const $t, ld: usize, inv: *const $t) {
                    unsafe {
                        for j in 0..n {
                            let mut s: [$v; W] = std::array::from_fn(|w| $load(a.add(j * MR + w * $lanes)));
                            for p in 0..j {
                                let y = $all(*l.add(p * ld + j));
                                for w in 0..W {
                                    s[w] = $less(s[w], $load(a.add(p * MR + w * $lanes)), y);
                                }
                            }
                            let i = $all(*inv.add(j));
                            for w in 0..W {
                                $store(a.add(j * MR + w * $lanes), $times(s[w], i));
                            }
                        }
                    }
                }
                /// Eliminates `w` columns from the first `w` rows only, one over the diagonal in `inv`.
                /// A pivot not above its `least` is taken as endless.
                ///
                /// # Safety
                /// As for [`block`].
                $(#[$attr])*
                pub unsafe fn corner(w: usize, d: *mut $t, ld: usize, inv: *mut $t, least: *const $t) -> usize {
                    let mut poor = 0;
                    unsafe {
                        for j in 0..w {
                            for k in 0..j {
                                let x = *d.add(k * ld + j);
                                for i in j..w {
                                    let to = d.add(j * ld + i);
                                    *to = (-*d.add(k * ld + i)).mul_add(x, *to);
                                }
                            }
                            let own = *d.add(j * ld + j);
                            let (root, over) = if own > *least.add(j) && own.is_finite() { (own.sqrt(), 1.0 / own.sqrt()) } else { poor += 1; (1e18, 1e-18) };
                            *d.add(j * ld + j) = root;
                            *inv.add(j) = over;
                            for i in j + 1..w {
                                *d.add(j * ld + i) *= over;
                            }
                        }
                    }
                    poor
                }
                /// `x` for `l x = t` over the first `e` of `m` rows, what that leaves in the others.
                ///
                /// # Safety
                /// As for [`block`].
                $(#[$attr])*
                pub unsafe fn fore(m: usize, e: usize, l: *const $t, inv: *const $t, t: *mut $t) {
                    unsafe {
                        let mut j = 0;
                        while j < e {
                            let c = if j + 8 <= e { 8 } else { 1 };
                            let mut x = [0.0 as $t; 8];
                            for a in 0..c {
                                let v = *t.add(j + a) * *inv.add(j + a);
                                *t.add(j + a) = v;
                                x[a] = v;
                                for b in a + 1..c {
                                    let to = t.add(j + b);
                                    *to = (-*l.add((j + a) * m + j + b)).mul_add(v, *to);
                                }
                            }
                            let at = j + c;
                            if c == 8 { down::<8>(m - at, l.add(j * m + at), m, &x, t.add(at)) } else { down::<1>(m - at, l.add(j * m + at), m, &x, t.add(at)) }
                            j = at;
                        }
                    }
                }
                /// `x` for `l^T x = t` over the first `e` of `m` rows, the others being known.
                ///
                /// # Safety
                /// As for [`block`].
                $(#[$attr])*
                pub unsafe fn back(m: usize, e: usize, l: *const $t, inv: *const $t, t: *mut $t) {
                    unsafe {
                        let mut end = e;
                        while end > 0 {
                            let c = if end % 8 == 0 { 8 } else { 1 };
                            let j = end - c;
                            let s = if c == 8 { up::<8>(m - end, l.add(j * m + end), m, t.add(end)) } else { up::<1>(m - end, l.add(j * m + end), m, t.add(end)) };
                            for a in (0..c).rev() {
                                let mut v = *t.add(j + a) - s[a];
                                for b in a + 1..c {
                                    v = (-*l.add((j + a) * m + j + b)).mul_add(*t.add(j + b), v);
                                }
                                *t.add(j + a) = v * *inv.add(j + a);
                            }
                            end = j;
                        }
                    }
                }
                /// `y -= l x` over some columns `ld` apart and `n` rows.
                ///
                /// # Safety
                /// As for [`block`].
                $(#[$attr])*
                pub unsafe fn down<const C: usize>(n: usize, l: *const $t, ld: usize, x: &[$t; 8], y: *mut $t) {
                    unsafe {
                        let v: [$v; C] = std::array::from_fn(|j| $all(x[j]));
                        let whole = n / $lanes * $lanes;
                        let mut i = 0;
                        while i < whole {
                            let mut s = $load(y.add(i));
                            for j in 0..C {
                                s = $less(s, $load(l.add(j * ld + i)), v[j]);
                            }
                            $store(y.add(i), s);
                            i += $lanes;
                        }
                        while i < n {
                            let mut s = *y.add(i);
                            for j in 0..C {
                                s = (-*l.add(j * ld + i)).mul_add(x[j], s);
                            }
                            *y.add(i) = s;
                            i += 1;
                        }
                    }
                }
                /// `l^T y` over some columns and `n` rows, summed in eight lanes.
                ///
                /// # Safety
                /// As for [`block`].
                $(#[$attr])*
                pub unsafe fn up<const C: usize>(n: usize, l: *const $t, ld: usize, y: *const $t) -> [$t; 8] {
                    unsafe {
                        const H: usize = 8 / $lanes;
                        let mut s: [[$v; H]; C] = [[$all(0.0); H]; C];
                        let whole = n / 8 * 8;
                        let mut i = 0;
                        while i < whole {
                            let v: [$v; H] = std::array::from_fn(|h| $load(y.add(i + h * $lanes)));
                            for j in 0..C {
                                for h in 0..H {
                                    s[j][h] = $more(s[j][h], $load(l.add(j * ld + i + h * $lanes)), v[h]);
                                }
                            }
                            i += 8;
                        }
                        std::array::from_fn(|j| {
                            if j >= C {
                                return 0.0;
                            }
                            let mut t = [0.0 as $t; 8];
                            (0..H).for_each(|h| $store(t.as_mut_ptr().add(h * $lanes), s[j][h]));
                            let mut all = ((t[0] + t[1]) + (t[2] + t[3])) + ((t[4] + t[5]) + (t[6] + t[7]));
                            for i in whole..n {
                                all = (*l.add(j * ld + i)).mul_add(*y.add(i), all);
                            }
                            all
                        })
                    }
                }
            }
        };
    }

    #[cfg(target_arch = "aarch64")]
    use std::arch::aarch64::*;
    #[cfg(target_arch = "aarch64")]
    loops!(neon32, f32, float32x4_t, 4, 16, |p| vld1q_f32(p), |p, v| vst1q_f32(p, v), |x| vdupq_n_f32(x), |s, a, b| vfmsq_f32(s, a, b), |s, a, b| vfmaq_f32(s, a, b), |a, b| vmulq_f32(a, b), #[inline]);
    #[cfg(target_arch = "aarch64")]
    loops!(neon64, f64, float64x2_t, 2, 8, |p| vld1q_f64(p), |p, v| vst1q_f64(p, v), |x| vdupq_n_f64(x), |s, a, b| vfmsq_f64(s, a, b), |s, a, b| vfmaq_f64(s, a, b), |a, b| vmulq_f64(a, b), #[inline]);

    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::*;
    #[cfg(target_arch = "x86_64")]
    loops!(fma32, f32, __m256, 8, 16, |p| _mm256_loadu_ps(p), |p, v| _mm256_storeu_ps(p, v), |x| _mm256_set1_ps(x), |s, a, b| _mm256_fnmadd_ps(a, b, s), |s, a, b| _mm256_fmadd_ps(a, b, s), |a, b| _mm256_mul_ps(a, b), #[target_feature(enable = "avx2,fma")]);
    #[cfg(target_arch = "x86_64")]
    loops!(fma64, f64, __m256d, 4, 8, |p| _mm256_loadu_pd(p), |p, v| _mm256_storeu_pd(p, v), |x| _mm256_set1_pd(x), |s, a, b| _mm256_fnmadd_pd(a, b, s), |s, a, b| _mm256_fmadd_pd(a, b, s), |a, b| _mm256_mul_pd(a, b), #[target_feature(enable = "avx2,fma")]);

    loops!(plain32, f32, f32, 1, 16, |p: *const f32| *p, |p: *mut f32, v: f32| *p = v, |x: f32| x, |s: f32, a: f32, b: f32| (-a).mul_add(b, s), |s: f32, a: f32, b: f32| a.mul_add(b, s), |a: f32, b: f32| a * b, #[inline]);
    loops!(plain64, f64, f64, 1, 8, |p: *const f64| *p, |p: *mut f64, v: f64| *p = v, |x: f64| x, |s: f64, a: f64, b: f64| (-a).mul_add(b, s), |s: f64, a: f64, b: f64| a.mul_add(b, s), |a: f64, b: f64| a * b, #[inline]);

    /// A number a factor is made of, and the loops for it.
    ///
    /// # Safety
    /// (Of each loop: as said where it is written.)
    #[allow(clippy::missing_safety_doc)]
    pub trait Num: Copy + Default + Send + Sync + std::ops::AddAssign + 'static {
        /// Rows of the block worked on at once.
        const MR: usize;
        /// What is left of a pivot when nothing is, of what it was.
        const NOTHING: f64;
        fn of(x: f64) -> Self;
        fn wide(self) -> f64;
        fn desk() -> &'static std::thread::LocalKey<std::cell::RefCell<(Vec<Self>, Vec<u32>, Vec<Self>)>>;
        unsafe fn block(has: Has, k: usize, a: *const Self, b: *const Self, c: *mut Self, ldc: usize);
        unsafe fn behind(has: Has, n: usize, a: *mut Self, l: *const Self, ld: usize, inv: *const Self);
        unsafe fn corner(has: Has, w: usize, d: *mut Self, ld: usize, inv: *mut Self, least: *const Self) -> usize;
        unsafe fn fore(has: Has, m: usize, e: usize, l: *const Self, inv: *const Self, t: *mut Self);
        unsafe fn back(has: Has, m: usize, e: usize, l: *const Self, inv: *const Self, t: *mut Self);
    }
    macro_rules! num {
        ($t:ident, $mr:expr, $nothing:expr, $neon:ident, $fma:ident, $plain:ident) => {
            impl Num for $t {
                const MR: usize = $mr;
                const NOTHING: f64 = $nothing;
                #[inline(always)]
                fn of(x: f64) -> $t {
                    x as $t
                }
                #[inline(always)]
                fn wide(self) -> f64 {
                    self as f64
                }
                fn desk() -> &'static std::thread::LocalKey<std::cell::RefCell<(Vec<$t>, Vec<u32>, Vec<$t>)>> {
                    thread_local! {
                        /// A front being made, where each node is in it, and room for its panels.
                        static DESK: std::cell::RefCell<(Vec<$t>, Vec<u32>, Vec<$t>)> = const { std::cell::RefCell::new((Vec::new(), Vec::new(), Vec::new())) };
                    }
                    &DESK
                }
                num!(@ $neon, $fma, $plain, block(k: usize, a: *const $t, b: *const $t, c: *mut $t, ldc: usize));
                num!(@ $neon, $fma, $plain, behind(n: usize, a: *mut $t, l: *const $t, ld: usize, inv: *const $t));
                num!(@ $neon, $fma, $plain, corner(w: usize, d: *mut $t, ld: usize, inv: *mut $t, least: *const $t) -> usize);
                num!(@ $neon, $fma, $plain, fore(m: usize, e: usize, l: *const $t, inv: *const $t, t: *mut $t));
                num!(@ $neon, $fma, $plain, back(m: usize, e: usize, l: *const $t, inv: *const $t, t: *mut $t));
            }
        };
        (@ $neon:ident, $fma:ident, $plain:ident, $f:ident($($a:ident: $ty:ty),*) $(-> $r:ty)?) => {
            #[inline(always)]
            unsafe fn $f(has: Has, $($a: $ty),*) $(-> $r)? {
                unsafe {
                    match has {
                        #[cfg(target_arch = "aarch64")]
                        Has::Neon => $neon::$f($($a),*),
                        #[cfg(target_arch = "x86_64")]
                        Has::Fma => $fma::$f($($a),*),
                        Has::Plain => $plain::$f($($a),*),
                    }
                }
            }
        };
    }
    num!(f32, 16, 1e-8, neon32, fma32, plain32);
    num!(f64, 8, 1e-17, neon64, fma64, plain64);
}
use kernel::Has;
pub(crate) use kernel::Num;

/// A matrix shared by the pieces of a job, each writing to its own columns or rows.
#[derive(Clone, Copy)]
struct Raw<T>(*mut T);
unsafe impl<T> Send for Raw<T> {}
unsafe impl<T> Sync for Raw<T> {}
impl<T: Copy> Raw<T> {
    #[inline(always)]
    fn get(self) -> *mut T {
        self.0
    }
}

/// Runs `0..n`, on threads or not.
type Run<'a> = &'a dyn Fn(usize, &(dyn Fn(usize) + Sync));

/// How far apart the columns of a front of `m` are, and how many numbers it takes: whole blocks may
/// reach past its end.
fn span<T: Num>(m: usize) -> (usize, usize) {
    (m + T::MR, (m + T::MR) * (m + NR))
}

/// Eliminates the first `e` of the `m` columns of `f` (its lower half, by columns, as [`span`] says): there the
/// factor is left, with one over its diagonal in `inv`, and behind it what they leave of the rest.
/// A pivot not above its `least` is taken as endless: the factor stays one of a positive matrix.
fn eliminate<T: Num>(has: Has, f: &mut [T], m: usize, e: usize, inv: &mut [T], least: &[T], room: &mut Vec<T>, run: Option<Run>) -> usize {
    let (ld, all) = span::<T>(m);
    assert!(f.len() >= all && inv.len() >= e && least.len() >= e && e <= m);
    let p = f.as_mut_ptr();
    // Safety: all within `f` and `room`, sized below.
    unsafe { panels(has, p, ld, m, e, inv, least, room, if e > 2 * SMALL { PANEL } else { SMALL }, run) }
}

/// # Safety
/// `f` has `m` columns `ld` apart, and a block's worth of room past the end both ways.
#[allow(clippy::too_many_arguments)]
unsafe fn panels<T: Num>(has: Has, f: *mut T, ld: usize, m: usize, e: usize, inv: &mut [T], least: &[T], room: &mut Vec<T>, wide: usize, run: Option<Run>) -> usize {
    let mut poor = 0;
    let mut at = 0;
    while at < e {
        let w = wide.min(e - at);
        unsafe {
            let d = f.add(at * ld + at);
            if w > SMALL {
                poor += panels(has, d, ld, w, w, &mut inv[at..at + w], &least[at..at + w], room, SMALL, None);
            } else {
                poor += T::corner(has, w, d, ld, inv.as_mut_ptr().add(at), least.as_ptr().add(at));
            }
            let below = m - at - w;
            if below == 0 {
                at += w;
                continue;
            }
            // The rows below, `T::MR` at a time: solved in the order the update reads them, and once
            // more by `NR`.
            let (na, nb) = (below.div_ceil(T::MR), below.div_ceil(NR));
            let need = na * T::MR * w + nb * NR * w;
            if room.len() < need {
                room.resize(need, T::default());
            }
            let (pa, pb) = (Raw(room.as_mut_ptr()), Raw(room.as_mut_ptr().add(na * T::MR * w)));
            let (to, over) = (Raw(f), Raw(inv.as_mut_ptr().add(at)));
            let solve = |q: usize| {
                let (a, rows) = (pa.get().add(q * T::MR * w), T::MR.min(below - q * T::MR));
                let from = to.get().add(at * ld + at + w + q * T::MR);
                for j in 0..w {
                    for i in 0..T::MR {
                        *a.add(j * T::MR + i) = if i < rows { *from.add(j * ld + i) } else { T::default() };
                    }
                }
                T::behind(has, w, a, to.get().add(at * ld + at), ld, over.get());
                for j in 0..w {
                    std::ptr::copy_nonoverlapping(a.add(j * T::MR), from.add(j * ld), rows);
                }
            };
            let turn = |q: usize| {
                let (b, rows) = (pb.get().add(q * NR * w), NR.min(below - q * NR));
                let from = to.get().add(at * ld + at + w + q * NR);
                for j in 0..w {
                    for i in 0..NR {
                        *b.add(j * NR + i) = if i < rows { *from.add(j * ld + i) } else { T::default() };
                    }
                }
            };
            // Column by column of blocks, what is on and under the diagonal.
            let update = |q: usize| {
                let (b, first) = (pb.get().add(q * NR * w), q * NR);
                for r in first / T::MR..na {
                    let a = pa.get().add(r * T::MR * w);
                    let c = to.get().add((at + w + first) * ld + at + w + r * T::MR);
                    // (Past the end of either there is room, and nothing is taken off.)
                    T::block(has, w, a, b, c, ld);
                }
            };
            match run.filter(|_| below * below * w > 400_000) {
                Some(run) => {
                    const FEW: usize = 8;
                    run(na.div_ceil(FEW), &|k| (k * FEW..na.min((k + 1) * FEW)).for_each(solve));
                    run(nb.div_ceil(4 * FEW), &|k| (k * 4 * FEW..nb.min((k + 1) * 4 * FEW)).for_each(turn));
                    // (The first columns are the longest.)
                    run(nb.div_ceil(4), &|k| (k * 4..nb.min((k + 1) * 4)).for_each(update));
                }
                None => {
                    (0..na).for_each(solve);
                    (0..nb).for_each(turn);
                    (0..nb).for_each(update);
                }
            }
        }
        at += w;
    }
    poor
}

// ---------------------------------------------------------------------------------------
// The factor

type M3 = [f64; 9];

/// One front's columns of the factor.
struct Done<T> {
    /// Where its own nodes begin in the order they are eliminated in, how many there are, and those
    /// round it.
    first: usize,
    own: usize,
    round: Vec<u32>,
    /// Where those are in the front this is a half of.
    up: Vec<u32>,
    halves: Option<[u32; 2]>,
    /// By columns, `own` of them, `own + round` nodes long; one over the diagonal.
    l: Vec<T>,
    inv: Vec<T>,
    /// Where what it leaves for the front above goes while solving.
    carry: usize,
}

/// `l l^T` of a matrix, about: as near as `T` is.
pub(crate) struct Factor<T> {
    fronts: Vec<Done<T>>,
    has: Has,
    /// Runs of fronts that need nothing of each other, and then the rest, one level after another.
    apart: Vec<std::ops::Range<usize>>,
    rest: Vec<Vec<usize>>,
    carries: usize,
    longest: usize,
    /// Each node's turn.
    pub turn: Vec<u32>,
    /// Pivots that were not positive.
    pub poor: usize,
    /// How many of the last front's own nodes are still to be eliminated, and what it comes to as
    /// they see it: a full square by columns, its lower half good ([`Self::close`]).
    open: usize,
    pub seen: Vec<T>,
}

impl<T> Factor<T> {
    /// About how much memory it takes.
    pub fn bytes(&self) -> usize {
        self.fronts.iter().map(|f| size_of_val(&f.l[..]) + size_of_val(&f.inv[..]) + 4 * f.round.len()).sum()
    }
}

/// What a front begins with: `put(i, j, b)` adds block `b` of nodes `i` and `j` (either way round),
/// to be added up.
pub(crate) type Fill<'a> = &'a (dyn Fn(usize, &mut dyn FnMut(u32, u32, &M3)) + Sync);

impl Plan {
    /// Each node's turn, and the front it goes in.
    pub fn turns(&self, nodes: usize) -> (Vec<u32>, Vec<u32>) {
        let (mut turn, mut of) = (vec![u32::MAX; nodes], vec![u32::MAX; nodes]);
        let mut k = 0;
        for (i, f) in self.fronts.iter().enumerate() {
            for &v in &f.own {
                (turn[v as usize], of[v as usize]) = (k, i as u32);
                k += 1;
            }
        }
        (turn, of)
    }
    /// About how many numbers are held at the most while a factor is made, itself counted in.
    pub fn held(&self) -> f64 {
        let square = |f: &Front, all: bool| (3.0 * (f.round.len() + if all { f.own.len() } else { 0 }) as f64).powi(2);
        let (apart, rest) = self.shares();
        let left = |i: usize| square(&self.fronts[i], false);
        // (One subtree on each thread, all of its halves left at once at the worst.)
        let mut each: Vec<f64> = apart.iter().map(|r| r.clone().map(|i| square(&self.fronts[i], true) + left(i)).fold(0.0, f64::max) * 3.0).collect();
        each.sort_unstable_by(|a, b| b.total_cmp(a));
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let subtrees = apart.iter().map(|r| left(r.end - 1)).sum::<f64>() + each.iter().take(threads).sum::<f64>();
        let above = rest.iter().map(|l| l.iter().map(|&i| square(&self.fronts[i], true) + left(i) + self.fronts[i].halves.map_or(0.0, |[a, b]| left(a as usize) + left(b as usize))).sum::<f64>()).fold(0.0, f64::max);
        // (Its columns are kept whole.)
        2.0 * self.cost().0 + subtrees.max(above)
    }

    /// Subtrees of about even work, each a run of fronts, and the fronts above them.
    fn shares(&self) -> (Vec<std::ops::Range<usize>>, Vec<Vec<usize>>) {
        let n = self.fronts.len();
        let mut first: Vec<usize> = (0..n).collect();
        let mut work = vec![0.0; n];
        for (i, f) in self.fronts.iter().enumerate() {
            let (m, b) = ((f.own.len() + f.round.len()) as f64, f.round.len() as f64);
            work[i] = m * m * m - b * b * b;
            if let Some([a, b]) = f.halves {
                work[i] += work[a as usize] + work[b as usize];
                first[i] = first[a as usize];
            }
        }
        let small = work[n - 1] / 48.0;
        let (mut apart, mut rest, mut todo) = (Vec::new(), Vec::new(), vec![n - 1]);
        while let Some(i) = todo.pop() {
            match self.fronts[i].halves {
                Some([a, b]) if work[i] > small => {
                    rest.push(i);
                    todo.extend([a as usize, b as usize]);
                }
                _ => apart.push((work[i], first[i]..i + 1)),
            }
        }
        // (The longest first, for whoever is free.)
        apart.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.start.cmp(&b.1.start)));
        rest.sort_unstable();
        // Those above by how many are under them: of as many, none needs another.
        let mut height = vec![0; n];
        let mut levels: Vec<Vec<usize>> = Vec::new();
        for i in rest {
            let h = self.fronts[i].halves.map_or(0, |[a, b]| height[a as usize].max(height[b as usize]));
            height[i] = h + 1;
            if levels.len() <= h {
                levels.push(Vec::new());
            }
            levels[h].push(i);
        }
        (apart.into_iter().map(|a| a.1).collect(), levels)
    }
}

impl<T: Num> Factor<T> {
    /// `open`: so many nodes, the last to be eliminated, are left ([`Self::close`]).
    pub fn new(plan: &Plan, nodes: usize, open: usize, diagonal: &(dyn Fn(u32) -> [f64; 3] + Sync), fill: Fill, run: Run) -> Factor<T> {
        let has = kernel::has();
        let (turn, _) = plan.turns(nodes);
        let (apart, rest) = plan.shares();
        let (mut first, mut carry, mut longest) = (0, 0, 0);
        let mut fronts: Vec<Done<T>> = plan
            .fronts
            .iter()
            .map(|f| {
                let d = Done { first, own: f.own.len(), round: f.round.iter().map(|&v| turn[v as usize]).collect(), up: Vec::new(), halves: f.halves, l: Vec::new(), inv: Vec::new(), carry };
                first += f.own.len();
                carry += 3 * f.round.len();
                longest = longest.max(3 * (f.own.len() + f.round.len()));
                d
            })
            .collect();
        let left: Vec<std::sync::Mutex<Vec<T>>> = plan.fronts.iter().map(|_| Default::default()).collect();
        struct Slots<T>(*mut Done<T>);
        unsafe impl<T> Sync for Slots<T> {}
        impl<T> Slots<T> {
            /// # Safety
            /// No two at once for the same front.
            #[allow(clippy::mut_from_ref)]
            unsafe fn at(&self, i: usize) -> &mut Done<T> {
                unsafe { &mut *self.0.add(i) }
            }
        }
        let poor = std::sync::atomic::AtomicUsize::new(0);
        let seen: std::sync::Mutex<Vec<T>> = Default::default();
        let slots = Slots(fronts.as_mut_ptr());
        let make = |i: usize, run: Option<Run>| {
            let f = &plan.fronts[i];
            let (own, all) = (f.own.len(), f.own.len() + f.round.len());
            let (m, e) = (3 * all, 3 * own);
            T::desk().with_borrow_mut(|(front, place, room)| {
                if place.len() < nodes {
                    place.resize(nodes, 0);
                }
                let (ld, all) = span::<T>(m);
                if front.len() < all {
                    front.resize(all, T::default());
                }
                let front = &mut front[..all];
                for j in 0..m {
                    front[j * ld + j / 3 * 3..j * ld + m].fill(T::default());
                }
                f.own.iter().chain(&f.round).enumerate().for_each(|(k, &v)| place[v as usize] = k as u32);
                // (Less than this left of a pivot is what rounding leaves.)
                let least: Vec<T> = f.own.iter().flat_map(|&v| diagonal(v)).map(|x| T::of(T::NOTHING * x)).collect();
                fill(i, &mut |a, b, v| {
                    let (p, q) = (place[a as usize] as usize, place[b as usize] as usize);
                    for r in 0..3 {
                        for c in 0..3 {
                            let at = if p >= q { (3 * q + c) * ld + 3 * p + r } else { (3 * p + r) * ld + 3 * q + c };
                            front[at] += T::of(v[3 * r + c]);
                        }
                    }
                });
                // What its halves leave.
                for h in f.halves.into_iter().flatten() {
                    let half = &plan.fronts[h as usize].round;
                    let from = std::mem::take(&mut *left[h as usize].lock().unwrap());
                    let b = 3 * half.len();
                    let up: Vec<u32> = half.iter().map(|&v| place[v as usize]).collect();
                    for (q, &c) in up.iter().enumerate() {
                        for d in 0..3 {
                            let (from, to) = (&from[(3 * q + d) * b..(3 * q + d + 1) * b], &mut front[(3 * c as usize + d) * ld..(3 * c as usize + d) * ld + m]);
                            for (p, &r) in up.iter().enumerate().skip(q) {
                                let (from, to) = (&from[3 * p..3 * p + 3], &mut to[3 * r as usize..3 * r as usize + 3]);
                                to[0] += from[0];
                                to[1] += from[1];
                                to[2] += from[2];
                            }
                        }
                    }
                    // Safety: its halves are done, and each is a half of one front.
                    unsafe { slots.at(h as usize).up = up };
                }
                let mut inv = vec![T::default(); e];
                let now = if open > 0 && i + 1 == plan.fronts.len() { e - 3 * open } else { e };
                poor.fetch_add(eliminate(has, front, m, now, &mut inv, &least, room, run), std::sync::atomic::Ordering::Relaxed);
                if now < e {
                    *seen.lock().unwrap() = (now..e).flat_map(|j| &front[j * ld + now..j * ld + e]).copied().collect();
                }
                let b = m - e;
                if b > 0 {
                    let mut out: Vec<T> = Vec::with_capacity(b * b);
                    (e..m).for_each(|j| out.extend_from_slice(&front[j * ld + e..j * ld + m]));
                    *left[i].lock().unwrap() = out;
                }
                // Safety: this is the only one at this front.
                let d = unsafe { slots.at(i) };
                let mut l = Vec::with_capacity(e * m);
                (0..e).for_each(|j| l.extend_from_slice(&front[j * ld..j * ld + m]));
                (d.l, d.inv) = (l, inv);
            });
        };
        run(apart.len(), &|k| apart[k].clone().for_each(|i| make(i, None)));
        for level in &rest {
            if level.len() > 2 {
                run(level.len(), &|k| make(level[k], None));
            } else {
                level.iter().for_each(|&i| make(i, Some(run)));
            }
        }
        Factor { fronts, has, apart, rest, carries: carry, longest, turn, poor: poor.into_inner(), open, seen: seen.into_inner().unwrap() }
    }

    /// Eliminates the nodes left open, which see `seen` (as [`Self::seen`], with what is changed in it).
    pub fn close(&mut self, seen: &[T]) {
        let n = 3 * std::mem::take(&mut self.open);
        let f = self.fronts.last_mut().expect("the last one");
        let (m, done) = (3 * f.own, 3 * f.own - n);
        let (l, inv, poor) = whole(self.has, seen, n);
        for j in 0..n {
            f.l[(done + j) * m + done..(done + j + 1) * m].copy_from_slice(&l[j * n..(j + 1) * n]);
        }
        f.inv[done..].copy_from_slice(&inv);
        self.poor += poor;
        self.seen = Vec::new();
    }

    /// What `x` (three numbers a node by its turn) comes to as the nodes left open see it.
    pub fn left_open(&self, x: &mut [T], carry: &mut [T], run: Run) -> Vec<T> {
        self.down(x, carry, run);
        x[x.len() - 3 * self.open..].to_vec()
    }

    /// Room for [`Self::solve`].
    pub fn room(&self) -> Vec<T> {
        vec![T::default(); self.carries]
    }

    /// `x` for `l l^T x = x`, three numbers a node by its turn.
    pub fn solve(&self, x: &mut [T], carry: &mut [T], run: Run) {
        self.down(x, carry, run);
        self.up(x, run);
    }

    // Safety (both ways): a front reads and writes its own nodes and what it leaves, reads what
    // its halves left, or what is known by then; nobody else is at those.
    fn down(&self, x: &mut [T], carry: &mut [T], run: Run) {
        assert!(x.len() == 3 * self.fronts.last().map_or(0, |f| f.first + f.own) && carry.len() == self.carries);
        let (x, carry) = (Raw(x.as_mut_ptr()), Raw(carry.as_mut_ptr()));
        let down = |i: usize, t: &mut Vec<T>| unsafe {
            let f = &self.fronts[i];
            let (e, m) = (3 * f.own, 3 * (f.own + f.round.len()));
            t.clear();
            t.extend_from_slice(std::slice::from_raw_parts(x.get().add(3 * f.first), e));
            t.resize(m, T::default());
            for h in f.halves.into_iter().flatten() {
                let h = &self.fronts[h as usize];
                for (k, &u) in h.up.iter().enumerate() {
                    for d in 0..3 {
                        t[3 * u as usize + d] += *carry.get().add(h.carry + 3 * k + d);
                    }
                }
            }
            // (Those left open: what the others leave of theirs.)
            let done = if i + 1 == self.fronts.len() { e - 3 * self.open } else { e };
            T::fore(self.has, m, done, f.l.as_ptr(), f.inv.as_ptr(), t.as_mut_ptr());
            std::ptr::copy_nonoverlapping(t.as_ptr(), x.get().add(3 * f.first), e);
            std::ptr::copy_nonoverlapping(t.as_ptr().add(e), carry.get().add(f.carry), m - e);
        };
        run(self.apart.len(), &|k| {
            let mut t = Vec::with_capacity(self.longest);
            self.apart[k].clone().for_each(|i| down(i, &mut t));
        });
        for level in &self.rest {
            run(level.len(), &|k| down(level[k], &mut Vec::with_capacity(self.longest)));
        }
    }

    fn up(&self, x: &mut [T], run: Run) {
        let x = Raw(x.as_mut_ptr());
        let up = |i: usize, t: &mut Vec<T>| unsafe {
            let f = &self.fronts[i];
            let (e, m) = (3 * f.own, 3 * (f.own + f.round.len()));
            t.clear();
            t.extend_from_slice(std::slice::from_raw_parts(x.get().add(3 * f.first), e));
            for &v in &f.round {
                t.extend_from_slice(std::slice::from_raw_parts(x.get().add(3 * v as usize), 3));
            }
            T::back(self.has, m, e, f.l.as_ptr(), f.inv.as_ptr(), t.as_mut_ptr());
            std::ptr::copy_nonoverlapping(t.as_ptr(), x.get().add(3 * f.first), e);
        };
        for level in self.rest.iter().rev() {
            run(level.len(), &|k| up(level[k], &mut Vec::with_capacity(self.longest)));
        }
        run(self.apart.len(), &|k| {
            let mut t = Vec::with_capacity(self.longest);
            self.apart[k].clone().rev().for_each(|i| up(i, &mut t));
        });
    }
}

/// The factor of `a`, a full square of `n` by columns, its lower half good: by columns, one over its
/// diagonal, and how many pivots were not positive.
fn whole<T: Num>(has: Has, a: &[T], n: usize) -> (Vec<T>, Vec<T>, usize) {
    let (ld, all) = span::<T>(n);
    let (mut f, mut inv) = (vec![T::default(); all], vec![T::default(); n]);
    (0..n).for_each(|j| f[j * ld..j * ld + n].copy_from_slice(&a[j * n..(j + 1) * n]));
    let least: Vec<T> = (0..n).map(|j| T::of(T::NOTHING * a[j * n + j].wide())).collect();
    let poor = eliminate(has, &mut f, n, n, &mut inv, &least, &mut Vec::new(), Some(&|n, g| { crate::pool::map(n, g); }));
    ((0..n).flat_map(|j| &f[j * ld..j * ld + n]).copied().collect(), inv, poor)
}

/// The `x` with `a x = b`, `a` a full square by columns, its lower half good.
pub(crate) fn dense(a: &[f64], b: &[f64]) -> Vec<f64> {
    let (n, has) = (b.len(), kernel::has());
    let (l, inv, _) = whole(has, a, n);
    let mut x = b.to_vec();
    // Safety: the processor has what `has` says; all are `n` long, `l` its square.
    unsafe {
        f64::fore(has, n, n, l.as_ptr(), inv.as_ptr(), x.as_mut_ptr());
        f64::back(has, n, n, l.as_ptr(), inv.as_ptr(), x.as_mut_ptr());
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_square_is_solved() {
        for n in [1, 7, 40, 200] {
            let f: Vec<f64> = random(n);
            let ld = span::<f64>(n).0;
            let a: Vec<f64> = (0..n).flat_map(|j| f[j * ld..j * ld + n].to_vec()).collect();
            let b: Vec<f64> = (0..n).map(|i| (i % 5) as f64 - 1.5).collect();
            let x = dense(&a, &b);
            for i in 0..n {
                let s: f64 = (0..n).map(|j| a[j * n + i] * x[j]).sum();
                assert!((s - b[i]).abs() < 1e-8, "{n}: {i}: {s} {}", b[i]);
            }
        }
    }

    fn random<T: Num>(n: usize) -> Vec<T> {
        // A A^T and something on the diagonal.
        let mut s = 7u64;
        let mut next = || { s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (s >> 40) as f64 / (1u64 << 24) as f64 - 0.5 };
        let a: Vec<f64> = (0..n * n).map(|_| next()).collect();
        let (ld, all) = span::<T>(n);
        let mut m = vec![T::default(); all];
        for i in 0..n {
            for j in 0..n {
                m[j * ld + i] = T::of((0..n).map(|k| a[k * n + i] * a[k * n + j]).sum::<f64>() + if i == j { 1.0 } else { 0.0 });
            }
        }
        m
    }

    fn gives_back<T: Num>(near: f64) {
        for (m, e) in [(5, 5), (40, 13), (131, 131), (210, 120), (300, 97)] {
            let a: Vec<T> = random(m);
            let made: Vec<(Vec<T>, Vec<T>)> = [kernel::has(), Has::Plain].into_iter().map(|has| {
                let (mut f, mut inv) = (a.clone(), vec![T::default(); e]);
                assert_eq!(eliminate(has, &mut f, m, e, &mut inv, &vec![T::default(); e], &mut Vec::new(), None), 0);
                (f, inv)
            }).collect();
            let f = &made[0].0;
            let ld = span::<T>(m).0;
            for j in 0..m {
                for i in j..m {
                    assert_eq!(f[j * ld + i].wide().to_bits(), made[1].0[j * ld + i].wide().to_bits(), "{m} {e}: {i} {j}");
                    let mut s: f64 = (0..=j.min(e.wrapping_sub(1))).take(e).map(|k| f[k * ld + i].wide() * f[k * ld + j].wide()).sum();
                    if j >= e {
                        s += f[j * ld + i].wide();
                    }
                    assert!((s - a[j * ld + i].wide()).abs() < near * a[j * ld + j].wide(), "{m} {e}: {i} {j}: {s} {}", a[j * ld + i].wide());
                }
            }
        }
    }

    #[test]
    fn a_front_is_what_its_factor_gives_back_on_any_processor() {
        gives_back::<f32>(2e-3);
        gives_back::<f64>(1e-11);
    }
}
