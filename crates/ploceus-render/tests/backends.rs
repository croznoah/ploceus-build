//! The CPU backend against closed forms, and the GPU backend against the CPU one (when this
//! machine has an adapter; without one the GPU half is skipped and says so).

use ploceus_render::{Backend, Clip, Frame, GridLine, Line, Shadow, Tri, cpu};

const BG: [f32; 3] = [0.97, 0.97, 0.96];

fn tri(px: [[f64; 3]; 3], color: [f32; 3]) -> Tri {
    Tri::flat(px, px, color)
}

/// Two squares (two triangles each) at different depths, overlapping.
fn squares(w: f64) -> Vec<Tri> {
    let sq = |x0: f64, y0: f64, s: f64, d: f64, c: [f32; 3]| {
        vec![tri([[x0, y0, d], [x0 + s, y0, d], [x0 + s, y0 + s, d]], c), tri([[x0, y0, d], [x0 + s, y0 + s, d], [x0, y0 + s, d]], c)]
    };
    let mut v = sq(0.2 * w, 0.2 * w, 0.4 * w, 10.0, [0.8, 0.2, 0.2]);
    v.extend(sq(0.4 * w, 0.4 * w, 0.4 * w, 5.0, [0.2, 0.2, 0.8]));
    v
}

fn base(w: usize, h: usize) -> Frame {
    Frame { w, h, ss: 2, background: BG, ..Default::default() }
}

#[test]
fn nearer_surface_wins_and_downsample_averages() {
    let mut f = base(200, 200);
    f.solid = squares(200.0);
    let r = cpu::render(&f);
    assert_eq!((r.w, r.h), (100, 100));
    // (35, 35) is only red; (55, 55) is red behind blue: blue (nearer) wins; corner is background.
    assert_eq!(r.rgb[35 * 100 + 35], [0.8, 0.2, 0.2]);
    assert_eq!(r.rgb[55 * 100 + 55], [0.2, 0.2, 0.8]);
    assert_eq!(r.rgb[5 * 100 + 5], BG);
    // A square starting at x = 41 supersampled: out pixel 20 covers columns 40 (background)
    // and 41 (red), so the 2x2 box mixes half and half.
    let mut f = base(200, 200);
    f.solid = vec![tri([[41.0, 41.0, 1.0], [120.0, 41.0, 1.0], [120.0, 120.0, 1.0]], [0.8, 0.2, 0.2]), tri([[41.0, 41.0, 1.0], [120.0, 120.0, 1.0], [41.0, 120.0, 1.0]], [0.8, 0.2, 0.2])];
    let r = cpu::render(&f);
    let edge = r.rgb[30 * 100 + 20];
    assert!((edge[0] - (0.8 + BG[0]) / 2.0).abs() < 1e-5, "{edge:?}");
}

#[test]
fn section_cut_removes_half_and_ghosts_blend_by_alpha() {
    let mut f = base(200, 200);
    f.solid = squares(200.0);
    // World = pixels here: cut away x > 100.
    f.clip = Some(Clip { axis: 0, at: 100.0, above: true });
    let r = cpu::render(&f);
    assert_eq!(r.rgb[35 * 100 + 35], [0.8, 0.2, 0.2]);
    assert_eq!(r.rgb[70 * 100 + 70], BG, "the blue square's far corner is cut away");

    let mut f = base(200, 200);
    f.solid = squares(200.0)[..2].to_vec();
    f.ghost = vec![tri([[0.0, 0.0, 1.0], [200.0, 0.0, 1.0], [0.0, 200.0, 1.0]], [0.6, 0.6, 0.6])];
    f.ghost_alpha = 0.3;
    let r = cpu::render(&f);
    let want = [0, 1, 2].map(|k| [0.8f32, 0.2, 0.2][k] * 0.7 + 0.6 * 0.3);
    let got = r.rgb[30 * 100 + 30];
    assert!((0..3).all(|k| (got[k] - want[k]).abs() < 1e-5), "{got:?} vs {want:?}");
}

#[test]
fn shadow_blur_keeps_its_mass() {
    let (w, h) = (300, 300);
    let mut mask = vec![0.0f32; w * h];
    for y in 120..180 {
        for x in 120..180 {
            mask[y * w + x] = 1.0;
        }
    }
    let before: f32 = mask.iter().sum();
    cpu::blur3(&mut mask, w, h, 10);
    let after: f32 = mask.iter().sum();
    assert!((before - after).abs() / before < 1e-4, "{before} -> {after}");
    // Softened: the centre stays full, the edge is about half, well outside is clear.
    assert!(mask[150 * w + 150] > 0.99);
    assert!((mask[150 * w + 120] - 0.5).abs() < 0.08, "{}", mask[150 * w + 120]);
    assert_eq!(mask[150 * w + 60], 0.0);
}

#[test]
fn lines_hide_behind_surfaces_beyond_their_bias() {
    let mut f = base(200, 200);
    f.solid = squares(200.0);
    let ink = [0.1, 0.1, 0.1];
    // In front of the red square, then behind the blue one.
    f.solid_lines = vec![
        Line { a: [50.0, 60.0, 9.9], b: [70.0, 60.0, 9.9], color: ink, thick: 3.0, bias: 0.2 },
        Line { a: [100.0, 120.0, 9.0], b: [140.0, 120.0, 9.0], color: ink, thick: 3.0, bias: 0.2 },
    ];
    let r = cpu::render(&f);
    assert!(r.rgb[30 * 100 + 30][0] < 0.3, "visible line");
    assert_eq!(r.rgb[60 * 100 + 60], [0.2, 0.2, 0.8], "hidden line");
}

/// A frame with every pass in it.
fn everything(w: usize, h: usize) -> Frame {
    let mut f = base(w, h);
    let s = w as f64;
    f.solid = squares(s);
    // A fan of thin slanted triangles at varying depth (creases for the contact shading).
    for k in 0..12 {
        let x = 0.1 * s + k as f64 * 0.05 * s;
        f.solid.push(tri([[x, 0.75 * h as f64, 3.0 + k as f64], [x + 0.05 * s, 0.75 * h as f64, 3.5 + k as f64], [x + 0.025 * s, 0.95 * h as f64, 1.0]], [0.4, 0.7, 0.4]));
    }
    f.grid = (0..10).map(|k| GridLine { vertical: k % 2 == 0, at: k * w / 10, color: [0.86, 0.87, 0.89] }).collect();
    f.solid_lines = vec![Line { a: [0.2 * s, 0.2 * s, 10.0], b: [0.6 * s, 0.2 * s, 10.0], color: [0.1, 0.1, 0.1], thick: 2.4, bias: 0.3 }];
    f.ghost = vec![tri([[0.5 * s, 0.1 * s, 2.0], [0.95 * s, 0.1 * s, 2.0], [0.5 * s, 0.5 * s, 2.0]], [0.6, 0.63, 0.67])];
    f.ghost_alpha = 0.3;
    f.ghost_lines = vec![Line { a: [0.5 * s, 0.1 * s, 2.0], b: [0.95 * s, 0.1 * s, 2.0], color: [0.5, 0.53, 0.58], thick: 1.8, bias: 0.3 }];
    f.shadow = Some(Shadow { tris: vec![[[0.1 * s, 0.6 * s], [0.9 * s, 0.6 * s], [0.5 * s, 0.9 * s]]], radius: h / 36, strength: 0.22 });
    f.contact = Some(4.0);
    f.clip = Some(Clip { axis: 1, at: 0.15 * s, above: false });
    f
}

#[test]
fn gpu_matches_cpu() {
    if ploceus_render::gpu::shared().is_none() {
        eprintln!("no GPU adapter here: the GPU comparison is skipped (the CPU path draws)");
        return;
    }
    let g = ploceus_render::gpu::shared().unwrap();
    eprintln!("adapter: {}", g.describe());
    for (w, h) in [(400, 300), (1380, 948)] {
        let f = everything(w, h);
        let c = cpu::render(&f);
        let r = g.render_all(std::slice::from_ref(&f)).expect("GPU render");
        assert_eq!(r[0].backend, Backend::Gpu);
        assert_eq!((r[0].w, r[0].h), (c.w, c.h));
        let (mut sum, mut far) = (0.0f64, 0usize);
        for (a, b) in c.rgb.iter().zip(&r[0].rgb) {
            let d = (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0f32, f32::max);
            sum += d as f64;
            if d > 0.1 {
                far += 1;
            }
        }
        let mean = sum / c.rgb.len() as f64;
        let share = far as f64 / c.rgb.len() as f64;
        eprintln!("{w} x {h}: mean difference {mean:.5}, {:.3}% of pixels off by more than 0.1", share * 100.0);
        // Rasterisation at triangle borders and line caps differ by a pixel; nothing else may.
        assert!(mean < 0.004, "mean difference {mean}");
        assert!(share < 0.01, "{share}");
    }
}

#[test]
fn render_all_picks_a_backend_and_draws_several() {
    let frames: Vec<Frame> = (0..3).map(|_| everything(400, 300)).collect();
    let out = ploceus_render::render_all(&frames);
    assert_eq!(out.len(), 3);
    assert!(out.iter().all(|r| r.backend == ploceus_render::backend()));
    assert!(out.iter().all(|r| (r.w, r.h) == (200, 150)));
    eprintln!("backend {:?} adapter {:?}", ploceus_render::backend(), ploceus_render::adapter());
}
