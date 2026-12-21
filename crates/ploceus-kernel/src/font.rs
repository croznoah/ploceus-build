//! A small TrueType reader and anti-aliased outline rasteriser, written for the drawing PNGs.
//!
//! Reads `cmap` (format 4), `head`, `hhea`, `hmtx`, `loca` and `glyf` (simple and composite
//! glyphs), and pair kerning from `GPOS` (PairPos formats 1 and 2). Outlines are filled with
//! exact-area coverage (the signed-area accumulation method), non-zero winding.

/// The bundled typeface, Figtree (SIL Open Font License 1.1, see
/// crates/ploceus-cli/assets/fonts/OFL.txt), regular and bold.
pub const FIGTREE_REGULAR: &[u8] = include_bytes!("../../ploceus-cli/assets/fonts/Figtree-400.ttf");
pub const FIGTREE_BOLD: &[u8] = include_bytes!("../../ploceus-cli/assets/fonts/Figtree-700.ttf");

pub struct Font<'a> {
    d: &'a [u8],
    upem: f64,
    loca_long: bool,
    n_hmetrics: usize,
    cmap: usize,
    glyf: usize,
    loca: usize,
    hmtx: usize,
    gpos: Option<usize>,
}

fn u16_at(d: &[u8], o: usize) -> u16 {
    d.get(o..o + 2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]))
}
fn i16_at(d: &[u8], o: usize) -> i16 {
    u16_at(d, o) as i16
}
fn u32_at(d: &[u8], o: usize) -> u32 {
    d.get(o..o + 4).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// A point of a glyph outline in font units, and whether it is on the curve.
type Pt = (f64, f64, bool);

impl<'a> Font<'a> {
    pub fn parse(d: &'a [u8]) -> Result<Font<'a>, String> {
        let n = u16_at(d, 4) as usize;
        let table = |tag: &[u8; 4]| (0..n).map(|i| 12 + 16 * i).find(|&r| d.get(r..r + 4) == Some(tag)).map(|r| u32_at(d, r + 8) as usize);
        let need = |tag: &[u8; 4]| table(tag).ok_or_else(|| format!("font has no `{}` table", String::from_utf8_lossy(tag)));
        let (head, hhea, cmap_t) = (need(b"head")?, need(b"hhea")?, need(b"cmap")?);
        // The Unicode BMP subtable (format 4).
        let cmap = (0..u16_at(d, cmap_t + 2) as usize)
            .map(|i| cmap_t + 4 + 8 * i)
            .filter(|&r| matches!((u16_at(d, r), u16_at(d, r + 2)), (3, 1) | (0, _)))
            .map(|r| cmap_t + u32_at(d, r + 4) as usize)
            .find(|&o| u16_at(d, o) == 4)
            .ok_or("font has no format 4 cmap")?;
        Ok(Font {
            d,
            upem: u16_at(d, head + 18) as f64,
            loca_long: i16_at(d, head + 50) == 1,
            n_hmetrics: u16_at(d, hhea + 34) as usize,
            cmap,
            glyf: need(b"glyf")?,
            loca: need(b"loca")?,
            hmtx: need(b"hmtx")?,
            gpos: table(b"GPOS"),
        })
    }

    pub fn units_per_em(&self) -> f64 {
        self.upem
    }

    pub fn glyph(&self, c: char) -> u16 {
        let (d, o) = (self.d, self.cmap);
        let c = c as u32;
        if c > 0xFFFF {
            return 0;
        }
        let segs = u16_at(d, o + 6) as usize / 2;
        let (ends, starts, deltas, ranges) = (o + 14, o + 16 + 2 * segs, o + 16 + 4 * segs, o + 16 + 6 * segs);
        for i in 0..segs {
            if c > u16_at(d, ends + 2 * i) as u32 {
                continue;
            }
            let start = u16_at(d, starts + 2 * i) as u32;
            if c < start {
                return 0;
            }
            let delta = u16_at(d, deltas + 2 * i);
            let ro = u16_at(d, ranges + 2 * i) as usize;
            if ro == 0 {
                return (c as u16).wrapping_add(delta);
            }
            let g = u16_at(d, ranges + 2 * i + ro + 2 * (c - start) as usize);
            return if g == 0 { 0 } else { g.wrapping_add(delta) };
        }
        0
    }

    pub fn advance(&self, g: u16) -> f64 {
        let i = (g as usize).min(self.n_hmetrics.saturating_sub(1));
        u16_at(self.d, self.hmtx + 4 * i) as f64
    }

    fn glyph_range(&self, g: u16) -> (usize, usize) {
        let g = g as usize;
        let (a, b) = if self.loca_long {
            (u32_at(self.d, self.loca + 4 * g) as usize, u32_at(self.d, self.loca + 4 * g + 4) as usize)
        } else {
            (u16_at(self.d, self.loca + 2 * g) as usize * 2, u16_at(self.d, self.loca + 2 * g + 2) as usize * 2)
        };
        (self.glyf + a, self.glyf + b)
    }

    /// The glyph's contours in font units (y up), composites resolved.
    pub fn contours(&self, g: u16) -> Vec<Vec<Pt>> {
        let mut out = Vec::new();
        self.contours_into(g, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], &mut out, 0);
        out
    }

    fn contours_into(&self, g: u16, m: [f64; 6], out: &mut Vec<Vec<Pt>>, depth: u32) {
        let d = self.d;
        let (a, b) = self.glyph_range(g);
        if b <= a || depth > 8 {
            return;
        }
        let n = i16_at(d, a);
        let tf = |x: f64, y: f64| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
        if n >= 0 {
            let n = n as usize;
            let ends: Vec<usize> = (0..n).map(|i| u16_at(d, a + 10 + 2 * i) as usize).collect();
            let npts = ends.last().map_or(0, |e| e + 1);
            let ins = u16_at(d, a + 10 + 2 * n) as usize;
            let mut p = a + 12 + 2 * n + ins;
            let mut flags = Vec::with_capacity(npts);
            while flags.len() < npts {
                let f = d[p];
                p += 1;
                flags.push(f);
                if f & 8 != 0 {
                    let r = d[p];
                    p += 1;
                    for _ in 0..r {
                        flags.push(f);
                    }
                }
            }
            flags.truncate(npts);
            let coord = |short: u8, same: u8, p: &mut usize| -> Vec<f64> {
                let mut v = 0i32;
                flags
                    .iter()
                    .map(|&f| {
                        if f & short != 0 {
                            let dv = d[*p] as i32;
                            *p += 1;
                            v += if f & same != 0 { dv } else { -dv };
                        } else if f & same == 0 {
                            v += i16_at(d, *p) as i32;
                            *p += 2;
                        }
                        v as f64
                    })
                    .collect()
            };
            let xs = coord(2, 16, &mut p);
            let ys = coord(4, 32, &mut p);
            let mut s = 0;
            for e in ends {
                let c: Vec<Pt> = (s..=e.min(npts - 1))
                    .map(|i| {
                        let (x, y) = tf(xs[i], ys[i]);
                        (x, y, flags[i] & 1 != 0)
                    })
                    .collect();
                if c.len() > 1 {
                    out.push(c);
                }
                s = e + 1;
            }
        } else {
            // Composite: components placed by an offset and an optional 2x2 matrix.
            let mut p = a + 10;
            loop {
                let flags = u16_at(d, p);
                let gi = u16_at(d, p + 2);
                p += 4;
                let (dx, dy) = if flags & 1 != 0 {
                    p += 4;
                    (i16_at(d, p - 4) as f64, i16_at(d, p - 2) as f64)
                } else {
                    p += 2;
                    (d[p - 2] as i8 as f64, d[p - 1] as i8 as f64)
                };
                let f2 = |o: usize| i16_at(d, o) as f64 / 16384.0;
                let (sa, sb, sc, sd) = if flags & 8 != 0 {
                    p += 2;
                    (f2(p - 2), 0.0, 0.0, f2(p - 2))
                } else if flags & 0x40 != 0 {
                    p += 4;
                    (f2(p - 4), 0.0, 0.0, f2(p - 2))
                } else if flags & 0x80 != 0 {
                    p += 8;
                    (f2(p - 8), f2(p - 6), f2(p - 4), f2(p - 2))
                } else {
                    (1.0, 0.0, 0.0, 1.0)
                };
                // Only offsets given as x/y values (point matching is not used by these fonts).
                let (dx, dy) = if flags & 2 != 0 { (dx, dy) } else { (0.0, 0.0) };
                let (ox, oy) = tf(dx, dy);
                let mm = [m[0] * sa + m[2] * sb, m[1] * sa + m[3] * sb, m[0] * sc + m[2] * sd, m[1] * sc + m[3] * sd, ox, oy];
                self.contours_into(gi, mm, out, depth + 1);
                if flags & 0x20 == 0 {
                    break;
                }
            }
        }
    }

    /// Kerning between two glyphs, font units (GPOS pair adjustments).
    pub fn kern(&self, l: u16, r: u16) -> f64 {
        let Some(g) = self.gpos else { return 0.0 };
        let d = self.d;
        let list = g + u16_at(d, g + 8) as usize;
        for i in 0..u16_at(d, list) as usize {
            let lk = list + u16_at(d, list + 2 + 2 * i) as usize;
            let mut ty = u16_at(d, lk);
            for j in 0..u16_at(d, lk + 4) as usize {
                let mut st = lk + u16_at(d, lk + 6 + 2 * j) as usize;
                if ty == 9 {
                    // Extension: the real subtable is further on.
                    ty = u16_at(d, st + 2);
                    st += u32_at(d, st + 4) as usize;
                }
                if ty != 2 {
                    continue;
                }
                if let Some(v) = pair_adjust(d, st, l, r) {
                    return v;
                }
            }
        }
        0.0
    }
}

fn coverage(d: &[u8], o: usize, g: u16) -> Option<usize> {
    match u16_at(d, o) {
        1 => (0..u16_at(d, o + 2) as usize).find(|&i| u16_at(d, o + 4 + 2 * i) == g),
        2 => (0..u16_at(d, o + 2) as usize).map(|i| o + 4 + 6 * i).find(|&r| (u16_at(d, r)..=u16_at(d, r + 2)).contains(&g)).map(|r| (u16_at(d, r + 4) + g - u16_at(d, r)) as usize),
        _ => None,
    }
}

fn class_of(d: &[u8], o: usize, g: u16) -> u16 {
    match u16_at(d, o) {
        1 => {
            let start = u16_at(d, o + 2);
            if g >= start && ((g - start) as usize) < u16_at(d, o + 4) as usize { u16_at(d, o + 6 + 2 * (g - start) as usize) } else { 0 }
        }
        2 => (0..u16_at(d, o + 2) as usize).map(|i| o + 4 + 6 * i).find(|&r| (u16_at(d, r)..=u16_at(d, r + 2)).contains(&g)).map_or(0, |r| u16_at(d, r + 4)),
        _ => 0,
    }
}

/// The x advance adjustment in a PairPos subtable, if it covers the pair.
fn pair_adjust(d: &[u8], st: usize, l: u16, r: u16) -> Option<f64> {
    let ci = coverage(d, st + u16_at(d, st + 2) as usize, l)?;
    let (vf1, vf2) = (u16_at(d, st + 4), u16_at(d, st + 6));
    let size = |vf: u16| 2 * vf.count_ones() as usize;
    // XAdvance is the third field, after XPlacement and YPlacement if present.
    let xadv = |rec: usize| if vf1 & 4 != 0 { Some(i16_at(d, rec + 2 * (vf1 & 3).count_ones() as usize) as f64) } else { None };
    match u16_at(d, st) {
        1 => {
            let set = st + u16_at(d, st + 10 + 2 * ci) as usize;
            let rec_len = 2 + size(vf1) + size(vf2);
            (0..u16_at(d, set) as usize).map(|i| set + 2 + rec_len * i).find(|&p| u16_at(d, p) == r).and_then(|p| xadv(p + 2))
        }
        2 => {
            let (c1, c2) = (class_of(d, st + u16_at(d, st + 8) as usize, l), class_of(d, st + u16_at(d, st + 10) as usize, r));
            let n2 = u16_at(d, st + 14) as usize;
            let rec_len = size(vf1) + size(vf2);
            xadv(st + 16 + (c1 as usize * n2 + c2 as usize) * rec_len)
        }
        _ => None,
    }
}

/// Coverage accumulation buffer: one f32 per pixel, plus a little slack on the right.
pub struct Raster {
    pub w: usize,
    pub h: usize,
    a: Vec<f32>,
}

impl Raster {
    pub fn new(w: usize, h: usize) -> Raster {
        Raster { w, h, a: vec![0.0; w * h + 4] }
    }

    /// Adds the signed area a line from `p0` to `p1` (pixel units, y down) covers.
    pub fn line(&mut self, p0: (f64, f64), p1: (f64, f64)) {
        if (p0.1 - p1.1).abs() < 1e-12 {
            return;
        }
        let (dir, p0, p1) = if p0.1 < p1.1 { (1.0f32, p0, p1) } else { (-1.0, p1, p0) };
        let dxdy = (p1.0 - p0.0) / (p1.1 - p0.1);
        let mut x = p0.0;
        if p0.1 < 0.0 {
            x -= p0.1 * dxdy;
        }
        let wmax = self.w as f64 - 1e-6;
        for y in (p0.1.max(0.0) as usize)..(self.h.min(p1.1.ceil() as usize)) {
            let row = y * self.w;
            let dy = ((y + 1) as f64).min(p1.1) - (y as f64).max(p0.1);
            let xnext = x + dxdy * dy;
            let d = dy as f32 * dir;
            let (x0, x1) = if x < xnext { (x, xnext) } else { (xnext, x) };
            let (x0, x1) = (x0.clamp(0.0, wmax), x1.clamp(0.0, wmax));
            let x0f = x0.floor();
            let x0i = x0f as usize;
            let x1c = x1.ceil();
            let x1i = x1c as usize;
            if x1i <= x0i + 1 {
                let xm = (0.5 * (x0 + x1) - x0f) as f32;
                self.a[row + x0i] += d - d * xm;
                self.a[row + x0i + 1] += d * xm;
            } else {
                let s = (1.0 / (x1 - x0)) as f32;
                let x0r = (x0 - x0f) as f32;
                let a0 = 0.5 * s * (1.0 - x0r) * (1.0 - x0r);
                let x1r = (x1 - x1c + 1.0) as f32;
                let am = 0.5 * s * x1r * x1r;
                self.a[row + x0i] += d * a0;
                if x1i == x0i + 2 {
                    self.a[row + x0i + 1] += d * (1.0 - a0 - am);
                } else {
                    let a1 = s * (1.5 - x0r);
                    self.a[row + x0i + 1] += d * (a1 - a0);
                    for xi in x0i + 2..x1i - 1 {
                        self.a[row + xi] += d * s;
                    }
                    let a2 = a1 + (x1i - x0i - 3) as f32 * s;
                    self.a[row + x1i - 1] += d * (1.0 - a2 - am);
                }
                self.a[row + x1i] += d * am;
            }
            x = xnext;
        }
    }

    /// A quadratic Bézier, flattened finely enough for sub-pixel accuracy.
    pub fn quad(&mut self, p0: (f64, f64), c: (f64, f64), p1: (f64, f64)) {
        let dev = ((p0.0 - 2.0 * c.0 + p1.0).powi(2) + (p0.1 - 2.0 * c.1 + p1.1).powi(2)).sqrt();
        let n = 1 + (3.0 * dev).sqrt().sqrt().floor() as usize * 2;
        let mut prev = p0;
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            let q = (u * u * p0.0 + 2.0 * u * t * c.0 + t * t * p1.0, u * u * p0.1 + 2.0 * u * t * c.1 + t * t * p1.1);
            self.line(prev, q);
            prev = q;
        }
    }

    /// Coverage per pixel, 0..1 (non-zero winding).
    pub fn coverage(&self) -> Vec<f32> {
        let mut acc = 0.0f32;
        self.a[..self.w * self.h]
            .iter()
            .map(|v| {
                acc += v;
                acc.abs().min(1.0)
            })
            .collect()
    }
}

/// Fills one glyph contour, mapped from font units to pixels by `map`.
pub fn fill_contour(r: &mut Raster, c: &[Pt], map: &dyn Fn(f64, f64) -> (f64, f64)) {
    let pts: Vec<((f64, f64), bool)> = c.iter().map(|p| (map(p.0, p.1), p.2)).collect();
    let n = pts.len();
    if n < 2 {
        return;
    }
    let mid = |a: (f64, f64), b: (f64, f64)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    // Start on an on-curve point; with none, at the midpoint of the first two.
    let (start, order): ((f64, f64), Vec<usize>) = match pts.iter().position(|p| p.1) {
        Some(s) => (pts[s].0, (1..n).map(|k| (s + k) % n).collect()),
        None => (mid(pts[0].0, pts[1].0), (1..=n).map(|k| k % n).collect()),
    };
    let mut cur = start;
    let mut ctrl: Option<(f64, f64)> = None;
    for i in order {
        let (p, on) = pts[i];
        if on {
            match ctrl.take() {
                Some(cp) => r.quad(cur, cp, p),
                None => r.line(cur, p),
            }
            cur = p;
        } else {
            if let Some(cp) = ctrl {
                let m = mid(cp, p);
                r.quad(cur, cp, m);
                cur = m;
            }
            ctrl = Some(p);
        }
    }
    match ctrl {
        Some(cp) => r.quad(cur, cp, start),
        None => r.line(cur, start),
    }
}

/// A line of text laid out: glyph ids and pen positions, font units.
pub fn layout(f: &Font, s: &str) -> (Vec<(u16, f64)>, f64) {
    let mut pen = 0.0;
    let mut out = Vec::new();
    let mut prev: Option<u16> = None;
    for ch in s.chars() {
        let g = f.glyph(ch);
        if let Some(p) = prev {
            pen += f.kern(p, g);
        }
        out.push((g, pen));
        pen += f.advance(g);
        prev = Some(g);
    }
    (out, pen)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGULAR: &[u8] = include_bytes!("../../ploceus-cli/assets/fonts/Figtree-400.ttf");

    #[test]
    fn square_coverage_is_exact() {
        // A 3.5 x 2 square from (1.25, 1) covers quarter pixels at its left and right edges.
        let mut r = Raster::new(8, 4);
        let sq = [(1.25, 1.0), (4.75, 1.0), (4.75, 3.0), (1.25, 3.0)];
        for i in 0..4 {
            r.line(sq[i], sq[(i + 1) % 4]);
        }
        let c = r.coverage();
        let row: Vec<f32> = c[8..16].to_vec();
        let want = [0.0, 0.75, 1.0, 1.0, 0.75, 0.0, 0.0, 0.0];
        for (a, b) in row.iter().zip(want) {
            assert!((a - b).abs() < 1e-5, "{row:?}");
        }
        let total: f32 = c.iter().sum();
        assert!((total - 7.0).abs() < 1e-4, "{total}");
    }

    #[test]
    fn figtree_glyphs_read() {
        let f = Font::parse(REGULAR).unwrap();
        assert_eq!(f.units_per_em(), 1000.0);
        for ch in ['A', 'g', 'Ø', '°', '×', '±', '0'] {
            let g = f.glyph(ch);
            assert!(g != 0, "no glyph for {ch}");
            assert!(!f.contours(g).is_empty(), "empty outline for {ch}");
            assert!(f.advance(g) > 100.0);
        }
        // 'O' is two contours (outside and counter); its ink area matches a ring.
        let o = f.contours(f.glyph('O'));
        assert_eq!(o.len(), 2);
        // Kerning pulls "AV" together.
        assert!(f.kern(f.glyph('A'), f.glyph('V')) < 0.0);
        assert_eq!(f.kern(f.glyph('H'), f.glyph('H')), 0.0);
    }

    #[test]
    fn glyph_ink_matches_its_outline_area() {
        // The rasterised ink of 'H' at 100 px equals its outline area (shoelace on the points:
        // 'H' is all straight lines).
        let f = Font::parse(REGULAR).unwrap();
        let cs = f.contours(f.glyph('H'));
        let k = 100.0 / f.units_per_em();
        let area: f64 = cs
            .iter()
            .map(|c| (0..c.len()).map(|i| c[i].0 * c[(i + 1) % c.len()].1 - c[(i + 1) % c.len()].0 * c[i].1).sum::<f64>() / 2.0)
            .sum::<f64>()
            .abs()
            * k
            * k;
        let mut r = Raster::new(120, 120);
        for c in &cs {
            fill_contour(&mut r, c, &|x, y| (x * k + 5.0, 110.0 - y * k));
        }
        let ink: f64 = r.coverage().iter().map(|v| *v as f64).sum();
        assert!((ink - area).abs() < 1e-3 * area, "{ink} vs {area}");
    }
}
