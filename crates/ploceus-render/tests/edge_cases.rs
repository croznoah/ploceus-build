//! Frames at the edges of what a sheet sends: nothing in them, sizes that do not divide by the
//! supersampling, triangles off screen or at negative depth, and two surfaces a hair apart far
//! from the viewer. The CPU must draw them sanely, and the GPU (when there is one) the same.

use ploceus_render::{Frame, Line, Tri, cpu};

const BG: [f32; 3] = [0.9, 0.91, 0.92];

fn base(w: usize, h: usize, ss: usize) -> Frame {
    Frame { w, h, ss, background: BG, ..Default::default() }
}

fn quad(x0: f64, y0: f64, x1: f64, y1: f64, d: f64, c: [f32; 3]) -> Vec<Tri> {
    let p = |x: f64, y: f64| [x, y, d];
    vec![
        Tri::flat([p(x0, y0), p(x1, y0), p(x1, y1)], [p(x0, y0), p(x1, y0), p(x1, y1)], c),
        Tri::flat([p(x0, y0), p(x1, y1), p(x0, y1)], [p(x0, y0), p(x1, y1), p(x0, y1)], c),
    ]
}

fn frames() -> Vec<Frame> {
    let mut v = vec![base(64, 48, 2), base(301, 157, 3)];
    // Off screen on every side, plus one straddling the corner.
    let mut f = base(200, 120, 2);
    f.solid.extend(quad(-500.0, 10.0, -100.0, 50.0, 1.0, [1.0, 0.0, 0.0]));
    f.solid.extend(quad(300.0, 10.0, 900.0, 50.0, 1.0, [1.0, 0.0, 0.0]));
    f.solid.extend(quad(10.0, -90.0, 50.0, -10.0, 1.0, [1.0, 0.0, 0.0]));
    f.solid.extend(quad(10.0, 200.0, 50.0, 260.0, 1.0, [1.0, 0.0, 0.0]));
    f.solid.extend(quad(-20.0, -20.0, 40.0, 40.0, 1.0, [0.1, 0.6, 0.2]));
    v.push(f);
    // Negative depths, and two surfaces 0.01 apart about 1000 units away.
    let mut f = base(200, 120, 2);
    f.solid.extend(quad(0.0, 0.0, 100.0, 120.0, -50.0, [0.2, 0.2, 0.9]));
    f.solid.extend(quad(0.0, 0.0, 100.0, 120.0, -40.0, [0.9, 0.2, 0.2]));
    f.solid.extend(quad(100.0, 0.0, 200.0, 120.0, 1000.0, [0.2, 0.8, 0.2]));
    f.solid.extend(quad(100.0, 0.0, 200.0, 120.0, 1000.01, [0.8, 0.8, 0.2]));
    f.solid_lines.push(Line { a: [-50.0, 60.0, -60.0], b: [260.0, 60.0, -60.0], color: [0.0, 0.0, 0.0], thick: 2.0, bias: 0.1 });
    v.push(f);
    v
}

#[test]
fn cpu_draws_edge_frames() {
    let fs = frames();
    // Empty frames are the background, at the size rounded down by ss.
    for f in &fs[..2] {
        let r = cpu::render(f);
        assert_eq!((r.w, r.h), (f.w / f.ss, f.h / f.ss));
        assert!(r.rgb.iter().all(|c| (0..3).all(|k| (c[k] - BG[k]).abs() < 1e-5)), "{:?}", r.rgb[0]);
    }
    let r = cpu::render(&fs[2]);
    let at = |r: &ploceus_render::Rendered, x: usize, y: usize| r.rgb[y * r.w + x];
    assert_eq!(at(&r, 5, 5), [0.1, 0.6, 0.2], "the corner quad shows");
    assert!(r.rgb.iter().all(|c| *c != [1.0, 0.0, 0.0]), "off-screen quads draw nothing");
    let r = cpu::render(&fs[3]);
    assert_eq!(at(&r, 20, 10), [0.2, 0.2, 0.9], "the nearer (more negative) depth wins");
    assert_eq!(at(&r, 80, 10), [0.2, 0.8, 0.2], "0.01 apart at 1000 still sorts");
    assert!(at(&r, 20, 30)[0] < 0.11 && at(&r, 20, 29)[0] < 0.11, "the line in front shows, 2 drawn pixels thick across two rows");
    assert_eq!(at(&r, 20, 31), [0.2, 0.2, 0.9], "and no thicker");
}

#[test]
fn gpu_matches_cpu_on_edge_frames() {
    #[cfg(feature = "gpu")]
    {
        let Some(g) = ploceus_render::gpu::shared() else {
            eprintln!("no GPU adapter here: skipped");
            return;
        };
        let fs = frames();
        let out = g.render_all(&fs).expect("GPU render");
        for (f, r) in fs.iter().zip(&out) {
            let c = cpu::render(f);
            assert_eq!((r.w, r.h), (c.w, c.h));
            let mut far = 0;
            for (i, (a, b)) in c.rgb.iter().zip(&r.rgb).enumerate() {
                if (0..3).any(|k| (a[k] - b[k]).abs() > 0.1) {
                    if far < 8 {
                        eprintln!("({}, {}): cpu {a:?} gpu {b:?}", i % c.w, i / c.w);
                    }
                    far += 1;
                }
            }
            assert!((far as f64) < 0.01 * c.rgb.len() as f64, "{} x {}: {far} pixels differ", f.w, f.h);
        }
    }
}
