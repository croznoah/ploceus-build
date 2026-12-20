//! The CPU backend: the frame's passes in plain Rust. It is the reference the GPU backend is
//! compared with, and what draws when there is no GPU.

use crate::{Backend, Clip, Frame, Line, Outline, Rendered, Tri};

pub fn render(f: &Frame) -> Rendered {
    let (w, h, ss) = (f.w, f.h, f.ss.max(1));
    let mut color = vec![f.background; w * h];
    let mut depth = vec![f64::INFINITY; w * h];

    if let Some(s) = &f.shadow {
        let mut mask = vec![0.0f32; w * h];
        for t in &s.tris {
            fill_coverage(&mut mask, w, h, *t);
        }
        blur3(&mut mask, w, h, s.radius);
        for (c, a) in color.iter_mut().zip(&mask) {
            *c = f.background.map(|v| v * (1.0 - s.strength * a));
        }
    }
    for g in &f.grid {
        if g.vertical {
            let x = g.at.min(w.saturating_sub(1));
            for y in 0..h {
                color[y * w + x] = g.color;
            }
        } else {
            let y = g.at.min(h.saturating_sub(1));
            color[y * w..(y + 1) * w].fill(g.color);
        }
    }
    for t in &f.solid {
        fill_triangle(&mut color, &mut depth, w, h, t, f.clip.as_ref());
    }
    for l in &f.solid_lines {
        draw_line(&mut color, &depth, w, h, l);
    }
    if !f.ghost.is_empty() {
        let mut gcolor = vec![[0.0; 3]; w * h];
        let mut gdepth = vec![f64::INFINITY; w * h];
        for t in &f.ghost {
            fill_triangle(&mut gcolor, &mut gdepth, w, h, t, f.clip.as_ref());
        }
        let a = f.ghost_alpha;
        for i in 0..w * h {
            if gdepth[i] < depth[i] {
                color[i] = [0, 1, 2].map(|j| color[i][j] * (1.0 - a) + gcolor[i][j] * a);
            }
        }
        let front: Vec<f64> = depth.iter().zip(&gdepth).map(|(a, b)| a.min(*b)).collect();
        for l in &f.ghost_lines {
            draw_line(&mut color, &front, w, h, l);
        }
    }
    if let Some(o) = &f.outline {
        inner_contours(&mut color, &depth, w, h, ss, o);
    }
    if let Some(scale) = f.contact {
        contact(&mut color, &depth, w, h, ss, scale);
    }
    let (ow, oh) = (w / ss, h / ss);
    let mut rgb = vec![[0.0f32; 3]; ow * oh];
    for y in 0..oh {
        for x in 0..ow {
            let mut acc = [0.0f32; 3];
            for dy in 0..ss {
                for dx in 0..ss {
                    let c = color[(y * ss + dy) * w + x * ss + dx];
                    for i in 0..3 {
                        acc[i] += c[i] / (ss * ss) as f32;
                    }
                }
            }
            rgb[y * ow + x] = acc;
        }
    }
    Rendered { w: ow, h: oh, rgb, backend: Backend::Cpu }
}

/// Fill a triangle where it is nearer than what is there (pixel centres, edges inclusive),
/// skipping the part a section takes away.
pub fn fill_triangle(color: &mut [[f32; 3]], depth: &mut [f64], w: usize, h: usize, t: &Tri, clip: Option<&Clip>) {
    let [a, b, c] = t.px;
    let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if area.abs() < 1e-12 || w == 0 || h == 0 {
        return;
    }
    if let Some(s) = clip
        && t.world.iter().all(|p| s.removed(*p))
    {
        return;
    }
    let x0 = a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize;
    let x1 = (a[0].max(b[0]).max(c[0]).ceil().max(0.0) as usize).min(w - 1);
    let y0 = a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize;
    let y1 = (a[1].max(b[1]).max(c[1]).ceil().max(0.0) as usize).min(h - 1);
    for y in y0..=y1 {
        let py = y as f64 + 0.5;
        for x in x0..=x1 {
            let px = x as f64 + 0.5;
            let w0 = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area;
            let w1 = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-9 || w1 < -1e-9 || w2 < -1e-9 {
                continue;
            }
            if let Some(s) = clip {
                let p = [0, 1, 2].map(|k| t.world[0][k] * w0 + t.world[1][k] * w1 + t.world[2][k] * w2);
                if s.removed(p) {
                    continue;
                }
            }
            let d = w0 * a[2] + w1 * b[2] + w2 * c[2];
            let i = y * w + x;
            if d < depth[i] {
                depth[i] = d;
                let [c0, c1, c2] = t.colors;
                color[i] = if c0 == c1 && c1 == c2 {
                    c0
                } else {
                    let (w0, w1, w2) = (w0 as f32, w1 as f32, w2 as f32);
                    [0, 1, 2].map(|k| c0[k] * w0 + c1[k] * w1 + c2[k] * w2)
                };
            }
        }
    }
}

/// Mark the pixels a 2D triangle covers.
fn fill_coverage(mask: &mut [f32], w: usize, h: usize, t: [[f64; 2]; 3]) {
    let [a, b, c] = t;
    let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if area.abs() < 1e-12 || w == 0 || h == 0 {
        return;
    }
    let x0 = a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize;
    let x1 = (a[0].max(b[0]).max(c[0]).ceil().max(0.0) as usize).min(w - 1);
    let y0 = a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize;
    let y1 = (a[1].max(b[1]).max(c[1]).ceil().max(0.0) as usize).min(h - 1);
    for y in y0..=y1 {
        let py = y as f64 + 0.5;
        for x in x0..=x1 {
            let px = x as f64 + 0.5;
            let w0 = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area;
            let w1 = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area;
            if w0 >= -1e-9 && w1 >= -1e-9 && 1.0 - w0 - w1 >= -1e-9 {
                mask[y * w + x] = 1.0;
            }
        }
    }
}

/// Three box blurs of radius `r` along rows then columns (close to a Gaussian). The window
/// is clipped at the borders and always divided by its full width.
pub fn blur3(mask: &mut Vec<f32>, w: usize, h: usize, r: usize) {
    let mut tmp = vec![0.0; mask.len()];
    for _ in 0..3 {
        for (len, stride, lines, step) in [(w, 1, h, w), (h, w, w, 1)] {
            for line in 0..lines {
                let at = |i: usize| line * step + i * stride;
                let mut sum: f32 = (0..r.min(len)).map(|i| mask[at(i)]).sum();
                for i in 0..len {
                    if i + r < len {
                        sum += mask[at(i + r)];
                    }
                    if i > r {
                        sum -= mask[at(i - r - 1)];
                    }
                    tmp[at(i)] = sum / (2 * r + 1) as f32;
                }
            }
            std::mem::swap(mask, &mut tmp);
        }
    }
}

/// A thick line, stamped as discs along its length, where it is not behind the depth by more
/// than its bias.
pub fn draw_line(color: &mut [[f32; 3]], depth: &[f64], w: usize, h: usize, l: &Line) {
    let (a, b) = (l.a, l.b);
    let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
    let steps = (len * 2.0).ceil().max(1.0) as usize;
    let half = l.thick / 2.0;
    let r = half.ceil() as i64 + 1;
    for s in 0..=steps {
        let t = s as f64 / steps as f64;
        let (x, y, d) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t);
        for dy in -r..=r {
            for dx in -r..=r {
                // A pixel is covered when its centre is within half the thickness of the
                // line (as the GPU's quad covers it), not when its corner is.
                let (px, py) = (x.floor() as i64 + dx, y.floor() as i64 + dy);
                if ((px as f64 + 0.5 - x).powi(2) + (py as f64 + 0.5 - y).powi(2)).sqrt() > half {
                    continue;
                }
                if px < 0 || py < 0 || px >= w as i64 || py >= h as i64 {
                    continue;
                }
                let i = py as usize * w + px as usize;
                if d - l.bias <= depth[i] {
                    color[i] = l.color;
                }
            }
        }
    }
}

/// Screen-space contact shading. Opposed samples cancel the slope of flat surfaces, leaving
/// creases and recessed details. A pair reaching across a depth step much deeper than its
/// radius (a silhouette in front of a far surface) is not a crease: its weight fades to
/// nothing, or each silhouette would darken bands offset by each radius, ghost copies of its
/// outline. Such a step instead gets a thin line on its far side, right against the
/// silhouette, which keeps a flat top apart from a flat floor behind it.
pub fn contact(color: &mut [[f32; 3]], depth: &[f64], w: usize, h: usize, ss: usize, scale: f64) {
    // Rows are independent (depth is only read): split them over the cores.
    let shade_row = |y: usize, row: &mut [[f32; 3]]| {
        for (x, c) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let z = depth[i];
            if !z.is_finite() {
                continue;
            }
            let mut shade = 0.0;
            for r in [h / 100, h / 36, h / 16] {
                if x < r || y < r || x + r >= w || y + r >= h {
                    continue;
                }
                for delta in [r, r * w, r * (w + 1), r * (w - 1)] {
                    let a = depth[i - delta];
                    let b = depth[i + delta];
                    if a.is_finite() && b.is_finite() {
                        let reach = (z - a).max(z - b) * scale / r as f64;
                        let fade = (2.0 - reach).clamp(0.0, 1.0);
                        shade += ((2.0 * z - a - b) * scale / r as f64).clamp(0.0, 1.0) * fade;
                    }
                }
            }
            let mut line = 0.0f64;
            if x >= ss && y >= ss && x + ss < w && y + ss < h {
                for delta in [ss, ss * w, ss * (w + 1), ss * (w - 1)] {
                    for q in [depth[i - delta], depth[i + delta]] {
                        if q.is_finite() {
                            line = line.max(((z - q) * scale / (4 * ss) as f64 - 1.0).clamp(0.0, 1.0));
                        }
                    }
                }
            }
            *c = c.map(|v| v * (1.0 - 0.035 * shade as f32) * (1.0 - 0.22 * line as f32));
        }
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16);
    let band = h.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (k, chunk) in color.chunks_mut(band * w).enumerate() {
            let shade_row = &shade_row;
            sc.spawn(move || {
                for (j, row) in chunk.chunks_mut(w).enumerate() {
                    shade_row(k * band + j, row);
                }
            });
        }
    });
}

/// A depth step at `z` between its neighbours `a` and `b` (one each side, `ss` pixels away):
/// `a` much nearer (a surface in front) while `b` carries on as `z` does (the far surface), so
/// a steep but smooth surface (a sphere near its rim, where both sides slope alike) is not one.
pub fn step(z: f64, a: f64, b: f64, ss: usize, scale: f64) -> bool {
    if !(a.is_finite() && b.is_finite()) {
        return false;
    }
    let near = (z - a) * scale;
    let far = (b - z).abs() * scale;
    near > 2.0 * ss as f64 && far < 0.25 * near
}

/// Inner contours: a pixel of a surface right behind a step to a nearer one gets the line
/// colour. Pixels nothing covers, and the outer edge, are left: the fill is the outline.
pub fn inner_contours(color: &mut [[f32; 3]], depth: &[f64], w: usize, h: usize, ss: usize, o: &Outline) {
    if w <= 2 * ss || h <= 2 * ss {
        return;
    }
    let mut out = Vec::new();
    for y in ss..h - ss {
        for x in ss..w - ss {
            let i = y * w + x;
            let z = depth[i];
            if !z.is_finite() {
                continue;
            }
            let hit = [ss, ss * w, ss * (w + 1), ss * (w - 1)].iter().any(|&d| step(z, depth[i - d], depth[i + d], ss, o.scale) || step(z, depth[i + d], depth[i - d], ss, o.scale));
            if hit {
                out.push(i);
            }
        }
    }
    for i in out {
        color[i] = o.color;
    }
}
