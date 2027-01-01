//! How little it takes until something gives, without a solve to the end for every step on the way there.

use super::*;

/// Rows taken together: what is done with all of the vectors on them stays close at hand.
const ROWS: usize = 1536;
/// A way that is as good as made of the others (this much of it is not) adds nothing.
const ADDS: f64 = 1e-10;
/// It has settled once it changed by no more than this over so many steps.
const STEADY: (f64, usize) = (5e-4, 6);

/// The way something gives first.
pub(crate) struct Gives {
    /// How much `more` takes away of what holds it there, as a share.
    pub share: f64,
    pub way: Vec<f64>,
    pub steps: usize,
}

/// Three vectors each: where, what holds there, and what `more` has there.
type Three = [Vec<f64>; 3];

/// The largest few `mu` with `a y = mu b y`, and their `y` (`y' b y = 1`): of small symmetric `a` and `b`, by row, `n` wide. What is as good
/// as made of those before it is left out.
fn small_ways(a: &[f64], b: &[f64], n: usize, want: usize) -> Vec<(f64, Vec<f64>)> {
    // `b = L L'` of those kept, each at its own scale.
    let scale: Vec<f64> = (0..n).map(|i| if b[i * n + i] > 0.0 { 1.0 / b[i * n + i].sqrt() } else { 0.0 }).collect();
    let mut kept: Vec<usize> = Vec::new();
    let mut l: Vec<Vec<f64>> = Vec::new();
    for i in 0..n {
        let mut row: Vec<f64> = Vec::with_capacity(kept.len() + 1);
        for (k, &j) in kept.iter().enumerate() {
            let s: f64 = (0..k).map(|q| row[q] * l[k][q]).sum();
            row.push((scale[i] * scale[j] * b[i * n + j] - s) / l[k][k]);
        }
        let left = if scale[i] > 0.0 { 1.0 - row.iter().map(|x| x * x).sum::<f64>() } else { 0.0 };
        if left > ADDS {
            row.push(left.sqrt());
            kept.push(i);
            l.push(row);
        }
    }
    let m = kept.len();
    // `c = L^-1 a L^-T`
    let mut c: Vec<f64> = (0..m * m).map(|q| { let (i, j) = (kept[q / m], kept[q % m]); scale[i] * scale[j] * a[i * n + j] }).collect();
    for _ in 0..2 {
        for j in 0..m {
            for i in 0..m {
                let s: f64 = (0..i).map(|q| l[i][q] * c[q * m + j]).sum();
                c[i * m + j] = (c[i * m + j] - s) / l[i][i];
            }
        }
        c = (0..m * m).map(|q| c[q % m * m + q / m]).collect();
    }
    // Turned until nothing is left beside its diagonal.
    let mut v: Vec<f64> = (0..m * m).map(|q| (q / m == q % m) as u8 as f64).collect();
    for _ in 0..30 {
        let off: f64 = (0..m).flat_map(|i| (0..i).map(move |j| (i, j))).map(|(i, j)| c[i * m + j] * c[i * m + j]).sum();
        let all: f64 = (0..m).map(|i| c[i * m + i] * c[i * m + i]).sum();
        if off <= 1e-30 * all {
            break;
        }
        for p in 0..m {
            for q in p + 1..m {
                let x = 0.5 * (c[p * m + q] + c[q * m + p]);
                if x == 0.0 {
                    continue;
                }
                let t = (c[q * m + q] - c[p * m + p]) / (2.0 * x);
                let t = if t >= 0.0 { 1.0 } else { -1.0 } / (t.abs() + (1.0 + t * t).sqrt());
                let cos = 1.0 / (1.0 + t * t).sqrt();
                let sin = t * cos;
                for k in 0..m {
                    let (x, y) = (c[k * m + p], c[k * m + q]);
                    (c[k * m + p], c[k * m + q]) = (cos * x - sin * y, sin * x + cos * y);
                }
                for k in 0..m {
                    let (x, y) = (c[p * m + k], c[q * m + k]);
                    (c[p * m + k], c[q * m + k]) = (cos * x - sin * y, sin * x + cos * y);
                }
                for k in 0..m {
                    let (x, y) = (v[k * m + p], v[k * m + q]);
                    (v[k * m + p], v[k * m + q]) = (cos * x - sin * y, sin * x + cos * y);
                }
            }
        }
    }
    let mut first: Vec<usize> = (0..m).collect();
    first.sort_by(|&i, &j| c[j * m + j].total_cmp(&c[i * m + i]).then(i.cmp(&j)));
    first
        .into_iter()
        .take(want)
        .map(|k| {
            // `y = L^-T v`
            let mut y: Vec<f64> = (0..m).map(|i| v[i * m + k]).collect();
            for i in (0..m).rev() {
                let s: f64 = (i + 1..m).map(|q| l[q][i] * y[q]).sum();
                y[i] = (y[i] - s) / l[i][i];
            }
            let mut all = vec![0.0; n];
            kept.iter().zip(&y).for_each(|(&i, y)| all[i] = scale[i] * y);
            (c[k * m + k], all)
        })
        .collect()
}

impl System {
    /// The way it gives first as more and more is taken away from what holds it: the largest `share` with `more x = share K x`. `None` where
    /// that does not settle in the steps there are, or a factor does it sooner.
    ///
    /// By the locally optimal steps of Knyazev (2001): from where it is, the way the cycle would have it put right, and the way it went last,
    /// whatever of those gives first. A step costs about one of a solve's, and there are as many as a solve takes, where steps that each
    /// want a solve to the end took forty of those.
    /// From `from`, and from where a cycle has each of `pushes` move it.
    pub(crate) fn gives(&self, from: &[f64], pushes: &[&[f64]], more: Aid, aid: Option<Aid>, opts: &CgOptions) -> Option<Gives> {
        if self.plan.is_some() {
            return None;
        }
        let dbg = std::env::var_os("PLOCEUS_SIM_DEBUG").is_some();
        let n = 3 * self.a.nodes();
        let pieces = n.div_ceil(ROWS);
        let of = |k: usize| k * ROWS..((k + 1) * ROWS).min(n);
        Team::with(self.threads, |team| {
            let c = self.ready.get_or_init(|| self.cycle(team));
            let mut room = Room::new(self, Some(c));
            let mut desk = self.a.desk();
            let each = |n: usize, f: &(dyn Fn(usize) + Sync)| team.run(n, f);
            let (mut there, mut back) = (vec![0.0; n], vec![0.0; n]);
            let none = || [vec![0.0; n], vec![0.0; n], vec![0.0; n]];
            // What holds and what `more` has at `v[0]`.
            let mut fill = |v: &mut Three| {
                let [x, k, p] = v;
                self.times(team, x, k, &mut desk);
                self.back_by(team, x, &mut there);
                more(&each, &there, &mut back);
                let p = Shared::of(p);
                // Safety: each number has its own place.
                self.from_back(team, &|k, i| unsafe { *p.at(k) = back[i] });
            };
            let mut far = vec![0.0; n];
            let mut pulled = vec![0.0; n];
            // (As in a solve: one cycle, and what moves whole parts.)
            let mut righted = |r: &[f64], size: f64, z: &mut [f64]| {
                self.precondition(team, c, r, 1.0 / size, &mut room);
                let to = Shared::of(z);
                // Safety, all through: each piece at its own.
                team.run(pieces, |k| of(k).for_each(|i| unsafe { *to.at(i) = size * room.x[i] as f64 }));
                if let Some(aid) = aid {
                    self.back_by(team, r, &mut far);
                    pulled.fill(0.0);
                    aid(&each, &far, &mut pulled);
                    self.from_back(team, &|k, i| unsafe { *to.at(k) += pulled[i] });
                }
            };
            // (Where it is, the way to put it right, the way it went.)
            let mut at: Vec<Three> = vec![[self.there(from), vec![0.0; n], vec![0.0; n]]];
            for b in pushes {
                let (b, mut v) = (self.there(b), none());
                righted(&b, dot(&b, &b).sqrt().max(1e-300), &mut v[0]);
                at.push(v);
            }
            let wide = at.len();
            at.iter_mut().for_each(&mut fill);
            let mut put: Vec<Three> = (0..wide).map(|_| none()).collect();
            let mut went: Vec<Three> = Vec::new();
            let mut shares: Vec<f64> = Vec::new();
            let mut first: Vec<f64> = Vec::new();
            for step in 0..opts.max_iter {
                if opts.deadline.is_some_and(|d| Instant::now() > d) {
                    return None;
                }
                let with_put = step > 0;
                if with_put {
                    let mut off = Vec::new();
                    for ((v, to), &share) in at.iter().zip(&mut put).zip(&shares) {
                        let r = Shared::of(&mut to[1]);
                        let size = team.sum(pieces, |k| of(k).map(|i| unsafe { let x = v[2][i] - share * v[1][i]; *r.at(i) = x; x * x }).sum()).sqrt();
                        if size > 0.0 {
                            let [z, r, _] = to;
                            righted(r, size, z);
                        } else {
                            to[0].fill(0.0);
                        }
                        // (How far off it is, by how much holds what would put it right.)
                        off.push((team.sum(pieces, |k| dot(&to[0][of(k)], &to[1][of(k)])).max(0.0)).sqrt() / share.abs().max(1e-300));
                    }
                    let steady = first.len() > STEADY.1 && (first[first.len() - 1] - first[first.len() - 1 - STEADY.1]).abs() <= STEADY.0 * first[first.len() - 1].abs();
                    if dbg && step % 10 == 0 {
                        eprintln!("  gives {step}: {:?}, off by {off:?}", shares.iter().map(|m| 1.0 / m).collect::<Vec<_>>());
                    }
                    if shares[0] > 0.0 && off[0] <= opts.tol && steady {
                        let mut way = vec![0.0; n];
                        self.back_by(team, &at[0][0], &mut way);
                        return Some(Gives { share: shares[0], way, steps: step });
                    }
                    // (Less what it already has: that only makes the rest of it small.)
                    for to in &mut put {
                        let has: Vec<f64> = at.iter().map(|v| team.sum(pieces, |k| dot(&to[0][of(k)], &v[1][of(k)]))).collect();
                        let z = Shared::of(&mut to[0]);
                        team.run(pieces, |k| {
                            let own = unsafe { z.part(of(k)) };
                            for (v, h) in at.iter().zip(&has) {
                                own.iter_mut().zip(&v[0][of(k)]).for_each(|(z, x)| *z -= h * x);
                            }
                        });
                        fill(to);
                    }
                }
                let begun = !went.is_empty();
                let mut all: Vec<&mut Three> = at.iter_mut().chain(put.iter_mut().filter(|_| with_put)).chain(went.iter_mut()).collect();
                let m = all.len();
                let sums = team.map(pieces, |k| {
                    let mut s = vec![0.0; 2 * m * m];
                    for i in 0..m {
                        for j in 0..=i {
                            s[i * m + j] = dot(&all[i][0][of(k)], &all[j][2][of(k)]);
                            s[m * m + i * m + j] = dot(&all[i][0][of(k)], &all[j][1][of(k)]);
                        }
                    }
                    s
                });
                let mut s = vec![0.0; 2 * m * m];
                sums.iter().for_each(|p| s.iter_mut().zip(p).for_each(|(s, p)| *s += p));
                for o in [0, m * m] {
                    (0..m).for_each(|i| (0..i).for_each(|j| s[o + j * m + i] = s[o + i * m + j]));
                }
                let best = small_ways(&s[..m * m], &s[m * m..], m, wide);
                if best.len() < wide || best.iter().any(|b| !b.0.is_finite() || b.1.iter().any(|y| !y.is_finite())) {
                    return None;
                }
                shares = best.iter().map(|b| b.0).collect();
                first.push(shares[0]);
                // Where that is, and the way there.
                let mut next: Vec<Three> = if !begun { (0..wide).map(|_| none()).collect() } else { Vec::new() };
                {
                    let places: Vec<[Shared<f64>; 3]> = all.iter_mut().map(|v| v.each_mut().map(|v| Shared::of(v))).collect();
                    let fresh: Vec<[Shared<f64>; 3]> = next.iter_mut().map(|v| v.each_mut().map(|v| Shared::of(v))).collect();
                    team.run(pieces, |k| {
                        let len = of(k).len();
                        let (mut x, mut d) = (vec![0.0; wide * len], vec![0.0; wide * len]);
                        for q in 0..3 {
                            x.fill(0.0);
                            d.fill(0.0);
                            for (w, (_, y)) in best.iter().enumerate() {
                                for (i, y) in y.iter().enumerate().filter(|y| *y.1 != 0.0) {
                                    // Safety: each piece at its own rows, of all of them.
                                    let v: &[f64] = unsafe { places[i][q].part(of(k)) };
                                    let to = if i < wide { &mut x } else { &mut d };
                                    to[w * len..(w + 1) * len].iter_mut().zip(v).for_each(|(t, v)| *t += y * v);
                                }
                            }
                            for w in 0..wide {
                                let way = if fresh.is_empty() { places[m - wide + w][q] } else { fresh[w][q] };
                                let (at, way) = unsafe { (places[w][q].part(of(k)), way.part(of(k))) };
                                for i in 0..len {
                                    at[i] = x[w * len + i] + d[w * len + i];
                                    way[i] = d[w * len + i];
                                }
                            }
                        }
                    });
                }
                if !begun && with_put {
                    went = next;
                }
            }
            None
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ways of two small matrices are theirs, also where one of the vectors is made of the others.
    #[test]
    fn the_ways_of_small_matrices() {
        let n = 5;
        let at = |i: usize, k: usize| (((i * 7919 + k * 104729 + 13) % 997) as f64 / 997.0) - 0.5;
        // Five vectors of 8 numbers, the last made of the first two; `b` holds each number by 1 to 8, `a` takes a share of that.
        let mut v: Vec<Vec<f64>> = (0..4).map(|i| (0..8).map(|k| at(i, k)).collect()).collect();
        v.push((0..8).map(|k| 2.0 * v[0][k] - v[1][k]).collect());
        let takes = |k: usize| [0.9, -3.0, 0.1, 0.5, 0.2, -0.4, 0.7, 0.3][k];
        let (mut a, mut b) = (vec![0.0; n * n], vec![0.0; n * n]);
        for i in 0..n {
            for j in 0..n {
                b[i * n + j] = (0..8).map(|k| (k + 1) as f64 * v[i][k] * v[j][k]).sum();
                a[i * n + j] = (0..8).map(|k| takes(k) * (k + 1) as f64 * v[i][k] * v[j][k]).sum();
            }
        }
        let got = small_ways(&a, &b, n, 4);
        assert_eq!(got.len(), 4);
        for (p, (mu, y)) in got.iter().enumerate() {
            assert!(p == 0 || *mu <= got[p - 1].0);
            let times = |m: &[f64], i: usize| (0..n).map(|j| m[i * n + j] * y[j]).sum::<f64>();
            assert!((0..n).all(|i| (times(&a, i) - mu * times(&b, i)).abs() < 1e-10), "{mu}");
            assert!(((0..n).map(|i| y[i] * times(&b, i)).sum::<f64>() - 1.0).abs() < 1e-10);
        }
    }
}
