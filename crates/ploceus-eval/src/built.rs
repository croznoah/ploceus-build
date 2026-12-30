//! Tests of the crates below that need a whole design built.
#![allow(unused_imports)]

mod infill {
    use crate::infill::*;
    use ploceus_geom::{Frame, Vec2, Vec3, v2, v3};
    use ploceus_geom::math::Math;
    use ploceus_kernel::{Body, Mesh, MeshParams};
    use ploceus_lang::Span;
    use crate::bvh::Bvh;
    use ploceus_kernel::{BoolOp, boolean, mass_props};
    use ploceus_sim::infill::Core;
    use crate::loads::{LoadCase, LoadKind};

    #[test]
    fn a_core_by_itself_has_the_shape_it_is_exported_with() {
        let m = crate::evaluate("part a material PLA {\n  body = box(30, 24, h: 16)\n  core = cut gyroid(cell: 10, wall: 1, skin: 2)\n}\n");
        let pm = &m.parts[0];
        let w = walls(pm, 200_000).unwrap();
        assert!(w.triangles.len() > 1000 && w.triangles.len() == w.tri_face.len());
        assert!(w.triangles.iter().flatten().all(|i| (*i as usize) < w.positions.len()));
        // What they go round is what the core takes away, and all of it is under the skin.
        let void = core_of(pm).unwrap().void_volume;
        assert!((mesh_volume(&w).abs() - void).abs() < 0.05 * void, "{} {void}", mesh_volume(&w));
        assert!(w.positions.iter().all(|p| p.x.abs() < 13.3 && p.y.abs() < 10.3 && p.z > 1.7 && p.z < 14.3));
        assert!(is_core(pm, "core") && !is_core(pm, "body"));
    }
}

mod material {
    use crate::material::*;
    use ploceus_geom::{Frame, Vec2, Vec3, v2, v3};
    use ploceus_geom::math::Math;
    use ploceus_kernel::{Body, Mesh, MeshParams};
    use ploceus_lang::Span;
    use crate::bvh::Bvh;
    use ploceus_kernel::{BoolOp, boolean, mass_props};
    use ploceus_sim::infill::Core;
    use crate::loads::{LoadCase, LoadKind};

    #[test]
    fn names_and_a_pla_cube() {
        assert_eq!(lookup("petg").unwrap().name, "PETG");
        assert_eq!(lookup("Aluminum").unwrap().name, "Aluminium 6061-T6");
        assert_eq!(lookup("PLA+").unwrap().name, "PLA");
        assert!(lookup("unobtainium").is_none());
        let m = crate::evaluate("part cube material PLA {\n  b = box(10, 10, h: 10)\n}\n");
        let (g, name) = mass_of(&m.parts[0]).unwrap();
        assert!((g - 1.24).abs() < 1e-9, "{g}");
        assert_eq!(name, "PLA");
        let m = crate::evaluate("part cube reference {\n  b = box(10, 10, h: 10)\n}\n");
        assert_eq!(mass_of(&m.parts[0]).unwrap().1, ASSUMED);
        let m = crate::evaluate("part cube {\n  b = box(10, 10, h: 10)\n}\n");
        assert!(mass_of(&m.parts[0]).is_none());
        assert!(m.diags.iter().any(|d| d.code == "E0622" && d.message == "`cube` has no material"), "{:?}", m.diags);
        let m = crate::evaluate("part cube material unobtainium {\n  b = box(10, 10, h: 10)\n}\n");
        assert!(mass_of(&m.parts[0]).is_none());
    }
}

mod motion {
    use crate::motion::*;
    use ploceus_geom::{Frame, Vec2, Vec3, v2, v3};
    use ploceus_geom::math::Math;
    use ploceus_kernel::{Body, Mesh, MeshParams};
    use ploceus_lang::Span;
    use crate::bvh::Bvh;
    use ploceus_kernel::{BoolOp, boolean, mass_props};
    use ploceus_sim::infill::Core;
    use crate::loads::{LoadCase, LoadKind};

    fn rotated(v: Vec3, axis: Vec3, by: f64) -> Vec3 {
        use ploceus_geom::math::Math;
        v * by.dcos() + axis.cross(v) * by.dsin() + axis * (axis.dot(v) * (1.0 - by.dcos()))
    }

    fn hinge(axis: Vec3, point: Vec3) -> Joint {
        let (part, kind) = ("a".to_string(), JointKind::Hinge);
        Joint { part, kind, axis, point, range: (0.0, 360.0), label: None, carries: Vec::new(), follows: None, parent: None, lead: 0.0, cam: None, coupling: None, endless: false, stops: None, roller: None, tilt: None, cone: None, span: Span::default() }
    }

    /// Where the kernel cannot tell what two parts share, that is no "nothing": it is measured. A
    /// snug pin in its hole shares nothing by that either, and a screw drawn plain only its ring.
    #[test]
    fn what_the_kernel_cannot_tell_is_measured() {
        let body = |src: &str| crate::evaluate(&format!("part a material steel {{ {src} }}\n")).parts[0].body.clone().unwrap();
        let plate = body("b = box(40, 30, h: 10)\n hole = cut cylinder(d: 8, h: 10) at {x: 0, y: 0, z: 0}");
        let (snug, wide, long) = (body("b = cylinder(d: 8, h: 10)"), body("b = cylinder(d: 9, h: 10)"), body("b = box(4, 4, h: 10)"));
        let ask = |x: &Body, by: Vec3| {
            let (x, plate) = (Solid::new(x), Solid::new(&plate));
            let at = Frame { origin: by, ..Frame::WORLD };
            let pairs = Pairs::new(&[0.0], Swept { solid: &x, name: "x" }, &|_| at, Swept { solid: &plate, name: "plate" }, &|_| Frame::WORLD);
            assert!(!pairs.met[0][0] || pairs.first(0, &at, &Frame::WORLD, |_, _| Err::<Option<()>, ()>(())).is_err());
            pairs.met[0][0].then(|| pairs.measured(0, &at, &Frame::WORLD)).flatten()
        };
        assert!(ask(&snug, Vec3::ZERO).is_none());
        let ring = ask(&wide, Vec3::ZERO).unwrap();
        assert!(ring.ring && (ring.volume - 133.5).abs() < 15.0, "{}", ring.volume);
        let hit = ask(&long, v3(12.0, 3.0, 2.0)).unwrap();
        assert!(!hit.ring && (hit.volume - 128.0).abs() < 3.0, "{}", hit.volume);
        assert!(hit.lo.distance(v3(10.0, 1.0, 2.0)) < 0.5 && hit.hi.distance(v3(14.0, 5.0, 10.0)) < 0.5, "{:?} {:?}", hit.lo, hit.hi);
    }

    /// Pushing a part off past its catch, the ways and steps taken in any order at once, finds what
    /// one step after another finds.
    #[test]
    fn a_push_is_as_step_by_step() {
        fn one_by_one(a: &Body, b: &Body, ba: (Vec3, Vec3), bb: (Vec3, Vec3)) -> Option<(Vec3, f64, Vec3, Vec3, Vec3)> {
            let mut best: Option<(Vec3, f64, Vec3, Vec3, Vec3)> = None;
            'way: for d in [Vec3::Z, -Vec3::Z, Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y] {
                let k = if d.x != 0.0 { 0 } else if d.y != 0.0 { 1 } else { 2 };
                let len = if d[k] > 0.0 { bb.1[k] - ba.0[k] } else { ba.1[k] - bb.0[k] } + 0.1;
                if len <= 0.0 {
                    continue;
                }
                let n = ((len / 0.5).ceil() as usize).clamp(1, 40);
                let (mut deepest, mut here) = (0.0, None);
                for i in 1..=n {
                    let offset = d * (len / n as f64 * i as f64);
                    let Ok(common) = boolean(&a.placed(&Frame { origin: offset, ..Frame::WORLD }), b, BoolOp::Intersect) else { continue };
                    if mass_props(&common).volume <= 1e-2 {
                        continue;
                    }
                    let (t, at, across) = catch_at(&common, d, PUSH_SNAP_DEPTH);
                    if t > deepest {
                        (deepest, here) = (t, Some((d, t, at, offset, across)));
                    }
                    if deepest > PUSH_SNAP_DEPTH {
                        continue 'way;
                    }
                }
                if here.is_some() && best.is_none_or(|b| deepest < b.1) {
                    best = here;
                }
            }
            best
        }
        let (mut snaps, mut locked) = (0, 0);
        // A ridge all round a plug in a groove round its hole: from one that snaps past to one that is locked.
        for ridge in [0.3, 0.6, 0.9, 1.4, 2.5] {
            let m = crate::evaluate(&format!(
                "part cup material PLA {{\n  body = cylinder(d: 30, h: 12)\n  hole = cut hole(d: 20.2, depth: 10) on body.top\n  groove = cut cylinder(d: {}, h: 2) at {{x: 0, y: 0, z: 5}}\n}}\npart plug material PLA {{\n  stem = cylinder(d: 20, h: 13) at {{x: 0, y: 0, z: 2.1}}\n  ridge = add cylinder(d: {}, h: 1.6) at {{x: 0, y: 0, z: 5.2}}\n}}\n",
                20.4 + 2.0 * ridge, 20.0 + 2.0 * ridge
            ));
            let [cup, plug] = ["cup", "plug"].map(|n| m.parts.iter().find(|p| p.name == n).and_then(|p| p.body.clone()).expect("builds"));
            for (a, b) in [(&cup, &plug), (&plug, &cup)] {
                let (ba, bb) = [a, b].map(|x| x.bounds().map(|x| (x.0, x.1)).unwrap()).into();
                let got = push_snap(a, b, ba, bb).map(|s| (s.d, s.depth, s.at, s.offset, s.across));
                assert_eq!(got, one_by_one(a, b, ba, bb), "ridge {ridge}");
                if got.is_some() { snaps += 1 } else { locked += 1 }
            }
        }
        assert!(snaps >= 4 && locked >= 2, "{snaps} {locked}");
    }

    /// A sweep asked part by part, and only at one step where every step is alike, must find what
    /// each side joined to one solid and asked at every step gives.
    #[test]
    fn part_by_part_is_as_joined() {
        let m = crate::evaluate(
            "design t \"\"\npart arm material PLA {\n  b = box(40, 8, 6) at {x: 20, y: 0, z: 0}\n  e = add cylinder(d: 12, h: 6) at {x: 0, y: 0, z: 0}\n}\n\
             part knob material PLA {\n  k = cylinder(d: 10, h: 12) at {x: 34, y: 0, z: 4}\n}\n\
             part post material PLA {\n  p = cylinder(d: 8, h: 30) at {x: 0, y: 34, z: -10}\n}\n\
             part wall material PLA {\n  w = box(6, 30, 30) at {x: -38, y: 4, z: -6}\n}\n\
             part shaft material PLA {\n  s = cylinder(d: 12.4, h: 30) at {x: 0, y: 0, z: -20}\n}\n",
        );
        let body = |n: &str| m.parts.iter().find(|p| p.name == n).and_then(|p| p.body.as_ref()).unwrap_or_else(|| panic!("{n}: {:?}", m.diags));
        let solids: Vec<Solid> = ["arm", "knob", "post", "wall", "shaft"].iter().map(|n| Solid::new(body(n))).collect();
        let [arm, knob, post, wall, shaft] = &solids[..] else { unreachable!() };
        let j = hinge(Vec3::Z, Vec3::ZERO);
        let vals: Vec<f64> = (0..73).map(|k| 5.0 * k as f64).collect();
        let turned = |v: f64| {
            let by = v.to_radians();
            Frame { x: rotated(Vec3::X, Vec3::Z, by), y: rotated(Vec3::Y, Vec3::Z, by), ..Frame::WORLD }
        };
        let still = |_: f64| Frame::WORLD;
        let (moving, frame, all) = (Solid::with(arm, &[knob]).unwrap(), Solid::with(post, &[wall]).unwrap(), Solid::with(post, &[wall, shaft]).unwrap());
        let mut found = Vec::new();
        for (a, b) in [(&moving, &frame), (&moving, &all), (arm, shaft), (knob, &frame), (&moving, wall)] {
            let (sa, sb) = (Swept { solid: a, name: "a" }, Swept { solid: b, name: "b" });
            let got = runs(&vals, &j, sa, &turned, sb, &still, true);
            let each: Vec<Option<(f64, Vec3, f64, Body)>> = vals.iter().map(|&v| overlap_moving(&a.joined().placed(&turned(v)), b.joined(), &j).unwrap()).collect();
            let mut k = 0;
            for r in &got {
                while each[k].is_none() {
                    k += 1;
                }
                assert_eq!(k, r.0, "where it starts");
                let hits: Vec<_> = each[k..].iter().map_while(|h| h.as_ref()).collect();
                assert_eq!(k + hits.len() - 1, r.1, "where it ends");
                let most = hits.iter().map(|h| h.0).fold(0.0, f64::max);
                assert!((most - r.2).abs() < 1e-6 * most, "{most} and {}", r.2);
                let thin = hits.iter().map(|h| h.2).fold(0.0, f64::max);
                assert!((thin - r.4).abs() < 1e-3 || thin == r.4, "{thin} and {}", r.4);
                k = r.1 + 1;
            }
            assert!(each[k..].iter().all(|h| h.is_none()), "nothing missed");
            found.push(got.len());
        }
        assert_eq!(found, [2, 1, 1, 2, 1], "one all the way round on the tight shaft, the others in passing");
    }
}

mod swept {
    use crate::swept::*;
    use ploceus_geom::{Frame, Vec2, Vec3, v2, v3};
    use ploceus_geom::math::Math;
    use ploceus_kernel::{Body, Mesh, MeshParams};
    use ploceus_lang::Span;
    use crate::bvh::Bvh;
    use ploceus_kernel::{BoolOp, boolean, mass_props};
    use ploceus_sim::infill::Core;
    use crate::loads::{LoadCase, LoadKind};

    fn rotated(v: Vec3, axis: Vec3, by: f64) -> Vec3 {
        use ploceus_geom::math::Math;
        v * by.dcos() + axis.cross(v) * by.dsin() + axis * (axis.dot(v) * (1.0 - by.dcos()))
    }

    /// Looking at a motion as a whole must find what looking at each of its poses finds.
    #[test]
    fn whole_motions_give_what_each_pose_gives() {
        let m = crate::evaluate(
            "design t \"\"\npart wheel material PLA {\n  g = gear(teeth: 14, module: 2, h: 8)\n  bore = cut hole(d: 6) on g.top through\n}\n\
             part pin material PLA {\n  b = cylinder(d: 5.8, h: 30)\n}\npart plate material PLA {\n  b = box(60, 40, 6)\n  h = cut hole(d: 12) on b.top at {x: 10, y: 5} through\n}\n\
             part bolt material PLA {\n  b = hex_bolt(M8, 25)\n}\npart ball material PLA {\n  b = sphere(d: 14)\n}\n",
        );
        let trees: Vec<Bvh> = m.parts.iter().filter_map(|p| p.body.as_ref()).map(|b| Bvh::new(ploceus_kernel::tessellate(b, &MeshParams { chord_tol: 0.05, max_angle: 0.3 }))).collect();
        assert!(trees.len() >= 4, "{:?}", m.diags);
        let mut seed = 11u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let (mut some, mut none) = (0, 0);
        for round in 0..400 {
            let (a, b) = (&trees[(next() * trees.len() as f64) as usize], &trees[(next() * trees.len() as f64) as usize]);
            let mut any = |by: f64| v3((next() - 0.5) * by, (next() - 0.5) * by, (next() - 0.5) * by);
            // About a slanted line or z, turning, climbing, sliding, or wandering; both may move.
            let axis = if round % 3 == 0 { any(1.0).normalized() } else { Vec3::Z };
            let (at, off, way) = (any(20.0), any(if round % 2 == 0 { 70.0 } else { 20.0 }), any(40.0));
            let whole = any(1.0);
            let turned = |f: &Frame, by: f64| Frame { origin: at + rotated(f.origin - at, axis, by), x: rotated(f.x, axis, by), y: rotated(f.y, axis, by), z: rotated(f.z, axis, by) };
            let start = Frame { origin: off, ..Frame::WORLD };
            let pose = |k: usize| {
                let t = k as f64 / 23.0;
                let mut f = match round % 5 {
                    0 | 1 => turned(&start, 6.0 * t),
                    2 => { let mut f = turned(&start, 9.0 * t); f.origin += axis * (12.0 * t); f }
                    3 => Frame { origin: off + way * t, ..start },
                    _ => { let mut f = turned(&start, 3.0 * t); f.origin += way * (t * t); f }
                };
                let mut still = Frame::WORLD;
                if round % 4 == 3 {
                    // Both carried along by something else.
                    (f.origin, still.origin) = (f.origin + whole * k as f64, still.origin + whole * k as f64);
                }
                (f, still)
            };
            let found = meets(a, b, 24, pose);
            for (k, &found) in found.iter().enumerate() {
                let (pa, pb) = pose(k);
                assert_eq!(found, crate::checks::meshes_may_overlap_posed(a, &pa, b, &pb), "round {round}, pose {k}");
                if found { some += 1 } else { none += 1 }
            }
        }
        assert!(some > 1000 && none > 1000, "{some} {none}");
    }
}

mod guide {
    use crate::guide::*;
    use ploceus_geom::{Frame, Vec2, Vec3, v2, v3};
    use ploceus_geom::math::Math;
    use ploceus_kernel::{Body, Mesh, MeshParams};
    use ploceus_lang::Span;
    use crate::bvh::Bvh;
    use ploceus_kernel::{BoolOp, boolean, mass_props};
    use ploceus_sim::infill::Core;
    use crate::loads::{LoadCase, LoadKind};

    /// Nuts drawn as reference parts, and bought by a line too, go in once: the bought ones, the
    /// way the drawn ones do.
    #[test]
    fn drawn_nuts_are_the_bought_ones() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/pcb_enclosure.weave");
        let m = crate::evaluate_in(&std::fs::read_to_string(&path).unwrap(), path.parent());
        let g = guide(&m, 3000.0);
        let all: Vec<Item> = g.stages.iter().flat_map(|s| s.pieces.iter().map(|p| p.item)).collect();
        assert!(!all.iter().any(|i| matches!(i, Item::Part(p) if m.parts[*p].name.starts_with("nuts"))));
        let last = g.stages.last().unwrap();
        assert!(last.text.starts_with("Put the four M3 nuts in the box from the front and the back."), "{}", last.text);
        assert_eq!(all.iter().filter(|i| matches!(i, Item::Bought(l, _) if m.hardware[*l].kind == "nut")).count(), 4);
    }

    /// A bolt waits for all it goes through, loose holes too; its washers and nut go on it in turn.
    #[test]
    fn a_bolt_goes_in_after_what_it_holds() {
        let src = "part fork material al6061 made: machined {\n  base = box(40, 40, h: 8)\n  l = add box(6, 30, h: 30) on base.top at {x: -12, y: 0}\n  r = add box(6, 30, h: 30) on base.top at {x: 12, y: 0}\n  hole = cut hole(M8 clearance) at {x: -15, y: 0, z: 25} along +x through\n}\npart arm material al6061 {\n  eye = box(17, 24, h: 60) at {x: 0, y: 0, z: 13}\n  hole = cut hole(M8 clearance) at {x: -8.5, y: 0, z: 25} along +x through\n}\nhardware M8x50 hex bolt x1 at fork.hole nut: lock washer: both\n";
        let m = crate::evaluate_in(src, None);
        let g = guide(&m, 3000.0);
        assert_eq!(g.stages.len(), 2, "{g:?}");
        assert_eq!(g.stages[0].pieces.len(), 1, "{}", g.stages[0].text);
        let last = &g.stages[1];
        let order: Vec<&str> = last.pieces.iter().filter_map(|p| if let Item::Bought(l, _) = p.item { Some(m.hardware[l].kind.as_str()) } else { None }).collect();
        assert_eq!(order, ["washer", "screw", "washer", "nut"], "{}", last.text);
        assert!(last.pieces.windows(2).all(|w| w[0].turn < w[1].turn), "{:?}", last.pieces);
    }

    /// What goes in on both sides goes in as two moves, each seen from its own side; what goes in
    /// from one side stays one move.
    #[test]
    fn each_side_is_seen_from_its_own() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/assembly_unicorn.weave");
        let m = crate::evaluate_in(&std::fs::read_to_string(&path).unwrap(), path.parent());
        let g = guide(&m, 3000.0);
        for s in &g.stages {
            assert!(s.pieces.windows(2).all(|w| w[0].turn <= w[1].turn) && s.pieces.last().unwrap().turn + 1 == s.views.len(), "{}", s.label);
            for p in &s.pieces {
                assert!(p.from.dot(s.views[p.turn]) > -0.2, "{} goes in from behind: {p:?}", s.label);
            }
        }
        let caps = g.stages.iter().find(|s| s.label == "Hip caps").unwrap();
        assert_eq!((caps.pieces.len(), caps.views.len()), (4, 2));
        assert!(caps.views[0].y * caps.views[1].y < 0.0, "{:?}", caps.views);
        assert_eq!(g.stages.iter().find(|s| s.label == "Gear caps").unwrap().views.len(), 1);
    }
}

mod sim_fea {
    use crate::sim::fea::*;
    use ploceus_geom::{Frame, Vec2, Vec3, v2, v3};
    use ploceus_geom::math::Math;
    use ploceus_kernel::{Body, Mesh, MeshParams};
    use ploceus_lang::Span;
    use crate::bvh::Bvh;
    use ploceus_kernel::{BoolOp, boolean, mass_props};
    use ploceus_sim::infill::Core;
    use crate::loads::{LoadCase, LoadKind};

    /// A long thin tube was given to the solvers as ten flats, a sixth of its wall off the round.
    #[test]
    fn a_thin_tube_is_given_as_round_as_its_wall_needs() {
        let m = crate::evaluate("part a material steel { r = tube(od: 8.8, id: 6.2, h: 416) }\n");
        let body = m.parts[0].body.as_ref().unwrap();
        let volume = ploceus_kernel::mass::mass_props(body).volume.abs();
        let mesh = faceted(body, MeshParams { chord_tol: 0.2, max_angle: 0.8 }, volume, 3.0, &[]);
        // (Bent onto the round it is all there; until then flats leave out a little.)
        let round = |t: &&[u32; 3]| t.iter().any(|&i| (mesh.positions[i as usize].z - mesh.positions[t[0] as usize].z).abs() > 1e-6);
        let outer = mesh.triangles.iter().filter(round).map(|t| { let c = t.iter().fold(ploceus_geom::Vec3::ZERO, |a, &i| a + mesh.positions[i as usize]) * (1.0 / 3.0); (c.x * c.x + c.y * c.y).sqrt() }).filter(|r| *r > 3.7).fold(f64::MAX, f64::min);
        assert!(4.4 - outer < 0.11 * 1.3, "{} in from the round", 4.4 - outer);
    }

    /// What was solved is held against the design: a load that got lost on the way, a twist too (which
    /// adds nothing to the push), a mesh of something else and forces out of balance are each told.
    #[test]
    fn a_solve_of_something_else_is_no_answer() {
        let m = crate::evaluate("part shaft material steel { s = cylinder(d: 20, h: 60) at {x: 80, y: 30, z: 0} }\nfixed shaft.s.bottom\ntorque 60 N*m on shaft.s.top around +z\nload 100 N on shaft.s.top height 40 mm toward +x\ngravity\n");
        let case = &m.loads[0];
        let r = field(&m, "shaft", &case.name).unwrap();
        let volume = m.parts[0].mass_props().unwrap().volume;
        let said = |case: &LoadCase, volume: f64, r: &ploceus_sim::fea::FeaResult| sound("shaft", case, r, volume, true).err().unwrap_or_default();
        assert_eq!(said(case, volume, &r), "");
        assert!(said(case, 1.1 * volume, &r).contains("mm³ of the part's"));
        for (lost, why) in [(LoadKind::Force, "push on it there"), (LoadKind::Torque, "turned there")] {
            let mut other = case.clone();
            other.loads.retain(|l| l.kind != lost);
            assert!(said(&other, volume, &r).contains(why), "{lost:?}: {}", said(&other, volume, &r));
        }
        let mut held = r.clone();
        held.reactions[0].force[0] += 0.01 * held.applied_size;
        assert!(said(case, volume, &held).contains("pushes back with"));
    }
}

mod sim_section {
    use crate::sim::section::*;
    use ploceus_geom::{Frame, Vec2, Vec3, v2, v3};
    use ploceus_geom::math::Math;
    use ploceus_kernel::{Body, Mesh, MeshParams};
    use ploceus_lang::Span;
    use crate::bvh::Bvh;
    use ploceus_kernel::{BoolOp, boolean, mass_props};
    use ploceus_sim::infill::Core;
    use crate::loads::{LoadCase, LoadKind};

    fn part_mesh(src: &str) -> Mesh {
        let m = crate::evaluate(src);
        ploceus_kernel::tessellate(m.parts[0].body.as_ref().unwrap(), &ploceus_kernel::MeshParams { chord_tol: 0.01, max_angle: 0.1 })
    }

    #[test]
    fn a_box_and_a_tube_cut_across() {
        // 30 wide (x), 12 deep (z), 60 long (y).
        let m = part_mesh("part a material PLA {\n  b = box(30, 60, h: 12)\n}\n");
        let s = slice(&m, v3(0.0, -30.0, 0.0), Vec3::Y, Vec3::Z, Vec3::X, 20.0, None);
        assert!((s.area - 360.0).abs() < 1e-6, "{}", s.area);
        // u = z: ∫z² = 30·12³/12 = 4320; v = x: 12·30³/12 = 27000.
        assert!((s.iuu - 4320.0).abs() < 1e-6, "{}", s.iuu);
        assert!((s.ivv - 27000.0).abs() < 1e-6, "{}", s.ivv);
        assert!(s.iuv.abs() < 1e-6);
        assert!((s.centroid.z - 6.0).abs() < 1e-9 && (s.centroid.y - (-10.0)).abs() < 1e-9);
        assert_eq!(s.pieces, 1);
        assert!((s.depth_along((1.0, 0.0)) - 12.0).abs() < 1e-9);
        // A tube: a ring, one piece with a hole; I = π(D⁴ − d⁴)/64.
        let m = part_mesh("part a material PLA {\n  b = tube(od: 20, id: 12, h: 50)\n}\n");
        let s = slice(&m, Vec3::ZERO, Vec3::Z, Vec3::X, Vec3::Y, 25.0, None);
        let want = std::f64::consts::PI * (20f64.powi(4) - 12f64.powi(4)) / 64.0;
        assert!((s.iuu - want).abs() < 0.005 * want, "{} vs {want}", s.iuu);
        assert!((s.area - std::f64::consts::PI * (100.0 - 36.0)).abs() < 0.005 * s.area);
        assert_eq!(s.pieces, 1);
    }

    #[test]
    fn a_sparse_box_and_rod_weigh_their_walls() {
        // 30 wide (x), 12 deep (z), 60 long (y), its layers along z: 0.9 mm at the sides, 0.8 on top.
        let core = Core::new(0.15, [0.0, 0.0, 1.0], 0.9, 0.8).unwrap();
        let k = 1.0 - core.stiff;
        let m = part_mesh("part a material PLA {\n  b = box(30, 60, h: 12)\n}\n");
        let s = slice(&m, v3(0.0, -30.0, 0.0), Vec3::Y, Vec3::Z, Vec3::X, 20.0, Some(&core));
        let (bi, hi) = (28.2, 10.4);
        assert!((s.area - (360.0 - k * bi * hi)).abs() < 1.0, "{}", s.area);
        assert!((s.iuu / (4320.0 - k * bi * hi.powi(3) / 12.0) - 1.0).abs() < 0.02, "{}", s.iuu);
        assert!((s.ivv / (27000.0 - k * hi * bi.powi(3) / 12.0) - 1.0).abs() < 0.02, "{}", s.ivv);
        assert!((s.full - 360.0).abs() < 1e-6 && (s.mass - (360.0 - 0.85 * bi * hi)).abs() < 1.0);
        let m = part_mesh("part a material PLA {\n  b = cylinder(d: 14, h: 50)\n}\n");
        let s = slice(&m, Vec3::ZERO, Vec3::Z, Vec3::X, Vec3::Y, 25.0, Some(&core));
        let want = std::f64::consts::PI / 64.0 * (14f64.powi(4) - k * 12.2f64.powi(4));
        assert!((s.iuu / want - 1.0).abs() < 0.02 && (s.ivv / want - 1.0).abs() < 0.02, "{} {} vs {want}", s.iuu, s.ivv);
        // Thinner than its two walls: solid.
        let m = part_mesh("part a material PLA {\n  b = box(30, 60, h: 1.5)\n}\n");
        let of = |c| slice(&m, v3(0.0, -30.0, 0.0), Vec3::Y, Vec3::Z, Vec3::X, 20.0, c);
        assert_eq!(of(Some(&core)).iuu, of(None).iuu);
    }

    #[test]
    fn two_separate_legs_are_two_pieces() {
        let m = part_mesh("part a material PLA {\n  b = box(40, 10, h: 5)\n  l = add box(5, 10, h: 20) on b.top at {x: -15}\n  r = add box(5, 10, h: 20) on b.top at {x: 15}\n}\n");
        let s = slice(&m, Vec3::ZERO, Vec3::Z, Vec3::X, Vec3::Y, 15.0, None);
        assert_eq!(s.pieces, 2);
        assert!((s.area - 100.0).abs() < 1e-6);
    }
}

mod welds {
    use crate::welds::*;
    use ploceus_geom::{Frame, Vec2, Vec3, v2, v3};
    use ploceus_geom::math::Math;
    use ploceus_kernel::{Body, Mesh, MeshParams};
    use ploceus_lang::Span;
    use crate::bvh::Bvh;
    use ploceus_kernel::{BoolOp, boolean, mass_props};
    use ploceus_sim::infill::Core;
    use crate::loads::{LoadCase, LoadKind};

    /// `N / A + M / W` in a bar's section, and in a tube's; what is in two pieces there has none.
    #[test]
    fn a_section_past_a_weld_is_stressed_as_a_beam() {
        let m = crate::evaluate(
            "part bar material al6061 { r = box(40, 12, h: 60) at {x: 0, y: 0, z: 12} }\npart tube material al6061 {\n  r = cylinder(d: 30, h: 60)\n  bore = cut cylinder(d: 24, h: 80) at {x: 0, y: 0, z: -10}\n}\npart fork material al6061 {\n  r = box(40, 12, h: 60)\n  slot = cut box(20, 20, h: 40) at {x: 0, y: 0, z: -5}\n}\n",
        );
        let body = |n: &str| m.parts.iter().find(|p| p.name == n).and_then(|p| p.body.as_ref()).unwrap();
        let near = |got: f64, want: f64| assert!((got - want).abs() < 0.015 * want, "{got} for {want}");
        // Pushed at its top, 54 over the section.
        let f = Vec3 { x: -438.0, y: 138.0, z: -2423.0 };
        let top = Vec3 { x: 0.0, y: 0.0, z: 72.0 };
        let (s, at) = in_section(body("bar"), Vec3 { x: 20.0, y: 6.0, z: 18.0 }, Vec3::Z, f, top.cross(f)).unwrap();
        near(s, 2423.0 / 480.0 + 138.0 * 54.0 / (40.0 * 144.0 / 6.0) + 438.0 * 54.0 / (12.0 * 1600.0 / 6.0));
        assert!((at.x + 20.0).abs() < 0.1 && (at.y - 6.0).abs() < 0.1, "{at:?}");
        let (r, b) = (15.0f64, 12.0f64);
        let top = Vec3 { x: 0.0, y: 0.0, z: 60.0 };
        let (s, _) = in_section(body("tube"), Vec3 { x: 15.0, y: 0.0, z: 5.0 }, Vec3::Z, f, top.cross(f)).unwrap();
        let area = std::f64::consts::PI * (r * r - b * b);
        near(s, 2423.0 / area + 438f64.dhypot(138.0) * 55.0 * r / (area * (r * r + b * b) / 4.0));
        assert!(in_section(body("fork"), Vec3 { x: 20.0, y: 0.0, z: 5.0 }, Vec3::Z, f, top.cross(f)).is_none());
    }
}
