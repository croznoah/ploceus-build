//! Headless preview: a small CPU rasterizer. Shaded faces from the display mesh, exact B-rep
//! edges drawn on top, parts laid out side by side. Writes a PNG with no dependencies.
//! (The interactive wgpu renderer is a separate milestone; this is the agent's quick look.)

use panda_geom::{Vec3, v3};
use panda_kernel::{Body, MeshParams, tessellate};

const PALETTE: [[f32; 3]; 5] = [[0.36, 0.55, 0.80], [0.85, 0.55, 0.30], [0.45, 0.72, 0.45], [0.75, 0.45, 0.70], [0.65, 0.65, 0.65]];

pub fn render(parts: &[(&str, &Body)], width: usize, height: usize, top: bool) -> Vec<u8> {
    let ss = 2; // supersampling
    let (w, h) = (width * ss, height * ss);
    // Camera: orthographic, looking down from the front-right.
    let view_dir = if top { v3(-0.25, 0.35, -1.0) } else { v3(-1.0, 1.4, -1.0) }.normalized(); // direction the camera looks
    let right = v3(0.0, 0.0, 1.0).cross(-view_dir).normalized();
    let up = (-view_dir).cross(right).normalized();
    let light = v3(0.4, -0.5, 0.9).normalized();

    // Lay parts out along x with a gap.
    let mut offsets = Vec::new();
    let mut x = 0.0;
    for (_, b) in parts {
        let (lo, hi) = b.bounds().unwrap_or_default();
        offsets.push(v3(x - lo.x, -(lo.y + hi.y) / 2.0, -lo.z));
        x += (hi.x - lo.x) + 0.15 * (hi.x - lo.x).max(10.0);
    }
    let project = |p: Vec3| (p.dot(right), p.dot(up), p.dot(view_dir));
    // Fit to the image.
    let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
    for ((_, b), off) in parts.iter().zip(&offsets) {
        for v in &b.vertices {
            let (sx, sy, _) = project(v.point + *off);
            lo = (lo.0.min(sx), lo.1.min(sy));
            hi = (hi.0.max(sx), hi.1.max(sy));
        }
        for e in &b.edges {
            let (a, c) = e.curve.bounds(e.t0, e.t1);
            for p in [a, c, v3(a.x, c.y, a.z), v3(c.x, a.y, c.z)] {
                let (sx, sy, _) = project(p + *off);
                lo = (lo.0.min(sx), lo.1.min(sy));
                hi = (hi.0.max(sx), hi.1.max(sy));
            }
        }
    }
    let scale = 0.88 * (w as f64 / (hi.0 - lo.0)).min(h as f64 / (hi.1 - lo.1));
    let cx = (lo.0 + hi.0) / 2.0;
    let cy = (lo.1 + hi.1) / 2.0;
    let to_px = |p: Vec3| {
        let (sx, sy, d) = project(p);
        ((sx - cx) * scale + w as f64 / 2.0, h as f64 / 2.0 - (sy - cy) * scale, d)
    };

    let mut color = vec![[0.97f32, 0.97, 0.96]; w * h];
    let mut depth = vec![f64::INFINITY; w * h];
    for (k, ((_, b), off)) in parts.iter().zip(&offsets).enumerate() {
        let base = PALETTE[k % PALETTE.len()];
        let mesh = tessellate(b, &MeshParams { chord_tol: 0.02, max_angle: 0.15 });
        for t in &mesh.triangles {
            let [a, bb, c] = t.map(|i| mesh.positions[i as usize] + *off);
            let n = (bb - a).cross(c - a).normalized();
            if n.dot(view_dir) >= 0.0 {
                continue; // back face
            }
            let shade = (0.35 + 0.65 * n.dot(light).max(0.0) + 0.15 * (-n.dot(view_dir))).min(1.1) as f32;
            let col = base.map(|x| (x * shade).min(1.0));
            fill_triangle(&mut color, &mut depth, w, h, to_px(a), to_px(bb), to_px(c), col);
        }
        // Exact edges, slightly in front so they win against their own faces.
        let ink = [0.12f32, 0.13, 0.16];
        let bias = 0.004 * (hi.0 - lo.0).max(hi.1 - lo.1);
        for e in &b.edges {
            let n = e.curve.segments_for(e.t1 - e.t0, 0.02, 0.08);
            let mut prev = to_px(e.curve.eval(e.t0) + *off);
            for j in 1..=n {
                let p = to_px(e.curve.eval(e.t0 + (e.t1 - e.t0) * j as f64 / n as f64) + *off);
                draw_line(&mut color, &depth, w, h, prev, p, bias, ink, ss as f64 * 1.2);
                prev = p;
            }
        }
    }
    // Downsample.
    let mut rgb = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let mut acc = [0.0f32; 3];
            for dy in 0..ss {
                for dx in 0..ss {
                    let c = color[(y * ss + dy) * w + x * ss + dx];
                    for i in 0..3 {
                        acc[i] += c[i];
                    }
                }
            }
            for a in acc {
                rgb.push(((a / (ss * ss) as f32).clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
    }
    rgb
}

#[allow(clippy::too_many_arguments)]
fn fill_triangle(color: &mut [[f32; 3]], depth: &mut [f64], w: usize, h: usize, a: (f64, f64, f64), b: (f64, f64, f64), c: (f64, f64, f64), col: [f32; 3]) {
    let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    if area.abs() < 1e-12 {
        return;
    }
    let x0 = a.0.min(b.0).min(c.0).floor().max(0.0) as usize;
    let x1 = (a.0.max(b.0).max(c.0).ceil() as usize).min(w.saturating_sub(1));
    let y0 = a.1.min(b.1).min(c.1).floor().max(0.0) as usize;
    let y1 = (a.1.max(b.1).max(c.1).ceil() as usize).min(h.saturating_sub(1));
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let w0 = ((b.0 - px) * (c.1 - py) - (b.1 - py) * (c.0 - px)) / area;
            let w1 = ((c.0 - px) * (a.1 - py) - (c.1 - py) * (a.0 - px)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-9 || w1 < -1e-9 || w2 < -1e-9 {
                continue;
            }
            let d = w0 * a.2 + w1 * b.2 + w2 * c.2;
            let i = y * w + x;
            if d < depth[i] {
                depth[i] = d;
                color[i] = col;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_line(color: &mut [[f32; 3]], depth: &[f64], w: usize, h: usize, a: (f64, f64, f64), b: (f64, f64, f64), bias: f64, ink: [f32; 3], thick: f64) {
    let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let steps = (len * 2.0).ceil().max(1.0) as usize;
    let r = (thick / 2.0).ceil() as i64;
    for s in 0..=steps {
        let t = s as f64 / steps as f64;
        let (x, y, d) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t);
        for dy in -r..=r {
            for dx in -r..=r {
                if ((dx * dx + dy * dy) as f64).sqrt() > thick / 2.0 {
                    continue;
                }
                let (px, py) = (x as i64 + dx, y as i64 + dy);
                if px < 0 || py < 0 || px >= w as i64 || py >= h as i64 {
                    continue;
                }
                let i = py as usize * w + px as usize;
                if d - bias <= depth[i] {
                    color[i] = ink;
                }
            }
        }
    }
}

/// Minimal PNG (RGB8, stored deflate blocks).
pub fn png(rgb: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut raw = Vec::with_capacity((width * 3 + 1) * height);
    for y in 0..height {
        raw.push(0);
        raw.extend_from_slice(&rgb[y * width * 3..(y + 1) * width * 3]);
    }
    let mut z = vec![0x78, 0x01];
    let chunks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, c) in chunks.iter().enumerate() {
        z.push(u8::from(i + 1 == chunks.len()));
        let n = c.len() as u16;
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&(!n).to_le_bytes());
        z.extend_from_slice(c);
    }
    let (mut s1, mut s2) = (1u32, 0u32);
    for &b in &raw {
        s1 = (s1 + b as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    z.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(height as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = 0xffff_ffffu32;
    for &b in &out[start..] {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    out.extend_from_slice(&(!crc).to_be_bytes());
}
