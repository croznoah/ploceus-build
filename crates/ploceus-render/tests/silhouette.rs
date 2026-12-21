//! The silhouette's inner contours: a light line where one surface passes in front of another,
//! none on a smooth surface however steep, none on the outer edge; the same on the GPU.

use ploceus_render::{Backend, Frame, Outline, Tri, cpu};

const BG: [f32; 3] = [1.0, 1.0, 1.0];
const INK: [f32; 3] = [0.0, 0.0, 0.0];
const LINE: [f32; 3] = [0.75, 0.75, 0.75];

fn quad(x0: f64, y0: f64, x1: f64, y1: f64, d: f64) -> Vec<Tri> {
    let p = |x: f64, y: f64| [x, y, d];
    vec![Tri::flat([p(x0, y0), p(x1, y0), p(x1, y1)], [p(x0, y0), p(x1, y0), p(x1, y1)], INK), Tri::flat([p(x0, y0), p(x1, y1), p(x0, y1)], [p(x0, y0), p(x1, y1), p(x0, y1)], INK)]
}

/// A hemisphere facing the viewer, radius `r` pixels, depth in pixels (scale 1).
fn dome(cx: f64, cy: f64, r: f64) -> Vec<Tri> {
    let (nu, nv) = (48, 24);
    let pt = |i: usize, j: usize| {
        let th = std::f64::consts::TAU * i as f64 / nu as f64;
        let ph = std::f64::consts::FRAC_PI_2 * j as f64 / nv as f64;
        [cx + r * ph.sin() * th.cos(), cy + r * ph.sin() * th.sin(), 100.0 - r * ph.cos()]
    };
    let mut v = Vec::new();
    for i in 0..nu {
        for j in 0..nv {
            let (a, b, c, d) = (pt(i, j), pt(i + 1, j), pt(i + 1, j + 1), pt(i, j + 1));
            v.push(Tri::flat([a, b, c], [a, b, c], INK));
            v.push(Tri::flat([a, c, d], [a, c, d], INK));
        }
    }
    v
}

fn frame(solid: Vec<Tri>) -> Frame {
    Frame { w: 400, h: 300, ss: 2, background: BG, solid, outline: Some(Outline { scale: 1.0, color: LINE }), ..Default::default() }
}

fn grey(c: [f32; 3]) -> bool {
    c[0] > 0.2 && c[0] < 0.95
}

#[test]
fn a_shape_in_front_of_another_gets_a_line_inside_the_fill() {
    // A far square (depth 100) and a near one (depth 40) overlapping its right half.
    let mut solid = quad(40.0, 40.0, 240.0, 240.0, 100.0);
    solid.extend(quad(140.0, 100.0, 340.0, 200.0, 40.0));
    let r = cpu::render(&frame(solid.clone()));
    // Out pixels are half size. The near square's left edge (x 140 → 70) over the far one: a
    // light line on the far side, just left of it.
    let row = 75;
    let line: Vec<usize> = (0..r.w).filter(|&x| grey(r.rgb[row * r.w + x])).collect();
    assert!(!line.is_empty() && line.iter().all(|x| (66..=70).contains(x)), "{line:?}");
    // The rest of the overlap is solid ink, and so is the far square's own outer edge.
    assert_eq!(r.rgb[row * r.w + 100], INK);
    assert_eq!(r.rgb[row * r.w + 30], INK);
    assert_eq!(r.rgb[row * r.w + 10], BG);
    // Without the pass: ink only.
    let mut f = frame(solid);
    f.outline = None;
    let r = cpu::render(&f);
    assert!(!r.rgb.iter().any(|c| grey(*c) && c[0] < 0.9 && c[0] > 0.3 && (c[0] - 0.75).abs() < 0.01));
}

#[test]
fn a_smooth_dome_has_no_inner_line_up_to_its_rim() {
    let r = cpu::render(&frame(dome(200.0, 150.0, 100.0)));
    // Inside the rim (less 2 px for the edge's own anti-aliasing) everything is ink.
    let mut bad = 0;
    for y in 0..r.h {
        for x in 0..r.w {
            let d = (((x as f64 + 0.5) - 100.0).powi(2) + ((y as f64 + 0.5) - 75.0).powi(2)).sqrt();
            if d < 48.0 && r.rgb[y * r.w + x] != INK {
                bad += 1;
            }
        }
    }
    assert_eq!(bad, 0, "lines on a smooth surface");
}

#[test]
fn the_gpu_draws_the_same_contours() {
    let Some(g) = ploceus_render::gpu::shared() else {
        eprintln!("no GPU adapter here: the GPU comparison is skipped");
        return;
    };
    let mut solid = quad(40.0, 40.0, 240.0, 240.0, 100.0);
    solid.extend(quad(140.0, 100.0, 340.0, 200.0, 40.0));
    solid.extend(dome(300.0, 230.0, 60.0));
    let f = frame(solid);
    let c = cpu::render(&f);
    let r = g.render_all(std::slice::from_ref(&f)).expect("GPU render");
    assert_eq!(r[0].backend, Backend::Gpu);
    let far = c.rgb.iter().zip(&r[0].rgb).filter(|(a, b)| (0..3).any(|k| (a[k] - b[k]).abs() > 0.1)).count();
    assert!((far as f64) < 0.01 * c.rgb.len() as f64, "{far} pixels differ");
    let lines_cpu = c.rgb.iter().filter(|p| grey(**p)).count();
    let lines_gpu = r[0].rgb.iter().filter(|p| grey(**p)).count();
    assert!(lines_cpu > 50 && (lines_cpu as f64 - lines_gpu as f64).abs() < 0.2 * lines_cpu as f64, "cpu {lines_cpu}, gpu {lines_gpu}");
}
