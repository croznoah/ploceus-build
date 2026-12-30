//! Extrude a profile into an exact B-rep solid.
//!
//! Lines sweep to planes, arcs to cylinders, so the result is exact: no facets.
//! Faces are tagged `<feature>.<segment role>`, `<feature>.top`, `<feature>.bottom`.

use ploceus_geom::math::Math;
use crate::KernelError;
use crate::profile::{Profile, Seg};
use crate::topo::{Body, EdgeId, ShellId, Tag, VertexId};
use ploceus_geom::{Curve, Frame, PCurve, Surface, Vec2, Vec3, v2, v3};

pub struct ExtrudeNames<'a> {
    pub feature: &'a str,
    pub top: &'a str,
    pub bottom: &'a str,
}

impl<'a> ExtrudeNames<'a> {
    pub fn new(feature: &'a str) -> Self {
        ExtrudeNames {
            feature,
            top: "top",
            bottom: "bottom",
        }
    }
}

/// Extrude `profile` (in `frame`'s XY plane) along `frame.z` by `h` > 0.
pub fn extrude(
    frame: &Frame,
    profile: &Profile,
    h: f64,
    names: &ExtrudeNames,
) -> Result<Body, KernelError> {
    if !(h > ploceus_geom::tol::LINEAR) {
        return Err(KernelError::new(format!(
            "extrude height must be positive (got {h} mm)"
        ))
        .hint("the height (or depth) works out at 0 or less for these values: change the params that set it, or keep it above 0 with `max(..., 0.4)`"));
    }
    let profile = profile.clone().normalized();
    for (i, l) in std::iter::once(&profile.outer)
        .chain(&profile.holes)
        .enumerate()
    {
        l.check_closed(ploceus_geom::tol::LINEAR)
            .map_err(|m| KernelError::new(if i == 0 { m } else { format!("hole {i}: {m}") }))?;
    }
    let mut b = Body::default();
    let shell = b.add_shell();
    let bottom_surf = b.add_surface(Surface::Plane { frame: *frame });
    let top_frame = frame.offset(v3(0.0, 0.0, h));
    let top_surf = b.add_surface(Surface::Plane { frame: top_frame });

    let mut bottom_loops = Vec::new();
    let mut top_loops = Vec::new();
    for lp in std::iter::once(&profile.outer).chain(&profile.holes) {
        let ring = build_ring(&mut b, shell, frame, &lp.segs, h, names);
        // Bottom face sees the loop from below: reverse order and direction.
        bottom_loops.push(
            ring.iter()
                .rev()
                .map(|r| {
                    (
                        r.bottom,
                        !r.fwd,
                        pcurve_on_plane(&b.edges[r.bottom.ix()].curve, frame),
                    )
                })
                .collect::<Vec<_>>(),
        );
        top_loops.push(
            ring.iter()
                .map(|r| {
                    (
                        r.top,
                        r.fwd,
                        pcurve_on_plane(&b.edges[r.top.ix()].curve, &top_frame),
                    )
                })
                .collect(),
        );
    }
    b.add_face(
        shell,
        bottom_surf,
        false,
        Tag::new(names.feature, names.bottom),
        bottom_loops,
    );
    b.add_face(
        shell,
        top_surf,
        true,
        Tag::new(names.feature, names.top),
        top_loops,
    );
    Ok(b)
}

/// Per segment: its bottom and top edges and whether traversal runs along the edge.
struct RingSeg {
    bottom: EdgeId,
    top: EdgeId,
    fwd: bool,
}

fn build_ring(
    b: &mut Body,
    shell: ShellId,
    f: &Frame,
    segs: &[Seg],
    h: f64,
    names: &ExtrudeNames,
) -> Vec<RingSeg> {
    let n = segs.len();
    let at = |p: Vec2, z: f64| f.to_world(v3(p.x, p.y, z));
    let vb: Vec<VertexId> = segs
        .iter()
        .map(|s| b.add_vertex(at(s.start(), 0.0)))
        .collect();
    let vt: Vec<VertexId> = segs
        .iter()
        .map(|s| b.add_vertex(at(s.start(), h)))
        .collect();
    // Vertical edges, one per segment start, running up.
    let vert: Vec<EdgeId> = (0..n)
        .map(|i| {
            b.add_edge(
                Curve::Line {
                    origin: at(segs[i].start(), 0.0),
                    dir: f.z,
                },
                0.0,
                h,
                vb[i],
                vt[i],
            )
        })
        .collect();

    let mut ring = Vec::with_capacity(n);
    for (i, s) in segs.iter().enumerate() {
        let j = (i + 1) % n;
        match s {
            Seg::Line { a, b: bb, role } => {
                let len = a.distance(*bb);
                let dir = f.dir_to_world(v3(bb.x - a.x, bb.y - a.y, 0.0)).normalized();
                let bottom = b.add_edge(
                    Curve::Line {
                        origin: at(*a, 0.0),
                        dir,
                    },
                    0.0,
                    len,
                    vb[i],
                    vb[j],
                );
                let top = b.add_edge(
                    Curve::Line {
                        origin: at(*a, h),
                        dir,
                    },
                    0.0,
                    len,
                    vt[i],
                    vt[j],
                );
                // Side plane: x along the segment, y up, z outward.
                let out = dir.cross(f.z);
                let plane = Frame {
                    origin: at(*a, 0.0),
                    x: dir,
                    y: f.z,
                    z: out,
                };
                let surf = b.add_surface(Surface::Plane { frame: plane });
                let line = |o: Vec2, d: Vec2| PCurve::Line { origin: o, dir: d };
                b.add_face(
                    shell,
                    surf,
                    true,
                    Tag::new(names.feature, role),
                    vec![vec![
                        (bottom, true, line(v2(0.0, 0.0), v2(1.0, 0.0))),
                        (vert[j], true, line(v2(len, 0.0), v2(0.0, 1.0))),
                        (top, false, line(v2(0.0, h), v2(1.0, 0.0))),
                        (vert[i], false, line(v2(0.0, 0.0), v2(0.0, 1.0))),
                    ]],
                );
                ring.push(RingSeg {
                    bottom,
                    top,
                    fwd: true,
                });
            }
            Seg::Arc {
                c,
                r,
                a0,
                sweep,
                role,
            } => {
                // Cylinder frame: axis f.z, x toward the arc's start, so the arc spans u in [0, sweep] (or [sweep, 0]).
                let start_dir = f.dir_to_world(v3(a0.dcos(), a0.dsin(), 0.0));
                let cyl = Frame {
                    origin: at(*c, 0.0),
                    x: start_dir,
                    y: f.z.cross(start_dir),
                    z: f.z,
                };
                let surf = b.add_surface(Surface::Cylinder {
                    frame: cyl,
                    radius: *r,
                });
                let (t0, t1) = if *sweep > 0.0 {
                    (0.0, *sweep)
                } else {
                    (*sweep, 0.0)
                };
                let fwd = *sweep > 0.0;
                // Edge start vertex is at t0: the segment start if counter-clockwise, its end otherwise.
                let (sb, eb) = if fwd { (vb[i], vb[j]) } else { (vb[j], vb[i]) };
                let (st, et) = if fwd { (vt[i], vt[j]) } else { (vt[j], vt[i]) };
                let circ = |z: f64| Curve::Circle {
                    frame: Frame {
                        origin: cyl.origin + f.z * z,
                        ..cyl
                    },
                    radius: *r,
                };
                let bottom = b.add_edge(circ(0.0), t0, t1, sb, eb);
                let top = b.add_edge(circ(h), t0, t1, st, et);
                let line = |o: Vec2, d: Vec2| PCurve::Line { origin: o, dir: d };
                b.add_face(
                    shell,
                    surf,
                    // Counter-clockwise arcs bulge outward (normal = natural); clockwise ones face the axis.
                    fwd,
                    Tag::new(names.feature, role),
                    vec![vec![
                        (bottom, fwd, line(v2(0.0, 0.0), v2(1.0, 0.0))),
                        (vert[j], true, line(v2(*sweep, 0.0), v2(0.0, 1.0))),
                        (top, !fwd, line(v2(0.0, h), v2(1.0, 0.0))),
                        (vert[i], false, line(v2(0.0, 0.0), v2(0.0, 1.0))),
                    ]],
                );
                ring.push(RingSeg { bottom, top, fwd });
            }
            Seg::Spline { curve, t0, t1, role } => {
                // A spline side: the outline's spline (u, its own parameter) moved up by v.
                let place = |z: f64| curve.transformed(|p| at(v2(p.x, p.y), z));
                let (c0, c1) = (place(0.0), place(h));
                let nu = curve.ctrl.len();
                let mut ctrl = Vec::with_capacity(2 * nu);
                let mut w = Vec::new();
                for i in 0..nu {
                    ctrl.push(c0.ctrl[i]);
                    ctrl.push(c1.ctrl[i]);
                    if !curve.weights.is_empty() {
                        w.push(curve.weights[i]);
                        w.push(curve.weights[i]);
                    }
                }
                let sp = ploceus_geom::SplineSurface::new(curve.degree, 1, curve.knots.clone(), vec![0.0, 0.0, h, h], nu, 2, ctrl, w, curve.closed, false, curve.tol);
                let surf = b.add_surface(Surface::Spline(std::sync::Arc::new(sp)));
                let bottom = b.add_edge(Curve::Spline(std::sync::Arc::new(c0)), *t0, *t1, vb[i], vb[j]);
                let top = b.add_edge(Curve::Spline(std::sync::Arc::new(c1)), *t0, *t1, vt[i], vt[j]);
                let line = |o: Vec2, d: Vec2| PCurve::Line { origin: o, dir: d };
                b.add_face(
                    shell,
                    surf,
                    true,
                    Tag::new(names.feature, role),
                    vec![vec![
                        (bottom, true, line(v2(0.0, 0.0), v2(1.0, 0.0))),
                        (vert[j], true, line(v2(*t1, 0.0), v2(0.0, 1.0))),
                        (top, false, line(v2(0.0, h), v2(1.0, 0.0))),
                        (vert[i], false, line(v2(*t0, 0.0), v2(0.0, 1.0))),
                    ]],
                );
                ring.push(RingSeg { bottom, top, fwd: true });
            }
        }
    }
    ring
}

/// Exact pcurve of a line or circle lying in a plane.
pub fn pcurve_on_plane(c: &Curve, plane: &Frame) -> PCurve {
    let p2 = |p: Vec3| {
        let l = plane.to_local(p);
        v2(l.x, l.y)
    };
    let d2 = |d: Vec3| {
        let l = plane.dir_to_local(d);
        v2(l.x, l.y)
    };
    match c {
        &Curve::Line { origin, dir } => PCurve::Line {
            origin: p2(origin),
            dir: d2(dir),
        },
        &Curve::Circle { frame, radius } => PCurve::Circle {
            center: p2(frame.origin),
            ax: d2(frame.x * radius),
            ay: d2(frame.y * radius),
        },
        Curve::Section(_) | Curve::Spline(_) => PCurve::OnSurface {
            curve: c.clone(),
            surf: ploceus_geom::Surface::Plane { frame: *plane },
            t_c: 0.0,
            uv_c: v2(0.0, 0.0),
            slope: 0.0,
            vslope: 0.0,
            track: None,
        },
    }
}
