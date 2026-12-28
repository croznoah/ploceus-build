//! Regression tests for real-world STEP import cases discovered against external corpora.

use ploceus_geom::{Curve, Frame, Surface, v3};
use ploceus_kernel::step_read::read_step;
use std::f64::consts::{PI, TAU};

#[test]
fn spindle_torus_projects_and_has_pcurves() {
    // Spindle torus: major (8.25) < minor (54.8737), point on the inner ring where rho = 10.
    let torus = Surface::Torus { frame: Frame::WORLD, major: 8.25, minor: 54.873718663856 };
    let z = -51.75; // (10 + 8.25)^2 + 51.75^2 == 54.873718663856^2
    let p_in = v3(0.0, -10.0, z);
    let uv = torus.project(p_in);
    assert!(torus.eval(uv.x, uv.y).distance(p_in) < 1e-6, "torus proj err: {}", torus.eval(uv.x, uv.y).distance(p_in));

    let lat = Curve::Circle { frame: Frame::WORLD.offset(v3(0.0, 0.0, z)), radius: 10.0 };
    let pc = ploceus_kernel::intersect::pcurve_for(&lat, &torus, 0.0, uv).expect("torus lat pcurve");
    for k in 0..=8 {
        let t = k as f64 * TAU / 8.0;
        let q = pc.eval(t);
        assert!(torus.eval(q.x, q.y).distance(lat.eval(t)) < 1e-6, "torus lat t={t}");
    }
}

/// A cone face past its cone's apex, where STEP's cones go on and Ploceus's stop: set up again
/// from that side, so points and edges on it have parameters. (`project` itself never answers
/// with the far side: cutting relies on a cone ending at its point.)
#[test]
fn cone_given_past_its_apex_reads_from_its_own_side() {
    let text = include_str!("dialects/far_cone.step");
    assert!(text.contains("CONICAL_SURFACE"));
    let imp = read_step(text).unwrap();
    assert!(imp.healed.is_empty(), "{:?}", imp.healed);
    let b = &imp.body;
    let f = b.faces.iter().find(|f| matches!(b.surfaces[f.surface.ix()], Surface::Cone { .. })).expect("a cone face");
    let cone = &b.surfaces[f.surface.ix()];
    let Surface::Cone { radius, half_angle, .. } = *cone else { unreachable!() };
    assert!(radius > 0.0 && (half_angle - 0.5f64.atan()).abs() < 1e-12);
    for k in 0..8 {
        let a = k as f64 * TAU / 8.0;
        for (r, z) in [(3.0, 0.0), (5.0, 4.0), (7.0, 8.0)] {
            let p = v3(r * a.cos(), r * a.sin(), z);
            let uv = cone.project(p);
            assert!(cone.eval(uv.x, uv.y).distance(p) < 1e-9, "{p:?}");
        }
    }
}

/// A ball on a peg whose face goes over both poles of its sphere reads as most of a ball, not
/// as the small cap on the other side of its boundary; the small cap with its flag the wrong
/// way still heals to the cap.
#[test]
fn spherical_faces_keep_the_side_the_file_gives() {
    let vol = |t: &str| ploceus_kernel::mass_props(&read_step(t).unwrap().body).volume;
    let (ball, cap) = (vol(include_str!("dialects/ball_boss.step")), vol(include_str!("dialects/ball_boss_flag.step")));
    let whole = 4.0 / 3.0 * PI * 15.875f64.powi(3);
    let peg = PI * 36.0 * 30.0;
    // Together the ball beyond its boundary and the cap within it are one whole ball.
    assert!((ball + cap - 2.0 * peg - whole).abs() < 1e-6 * whole, "{ball} {cap}");
}

#[test]
fn quasi_uniform_surface_and_plane_normal_preserved() {
    // A 10x10x5 box whose faces are written as QUASI_UNIFORM_SURFACEs (degree 1x1).
    let mut out = String::from("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n");
    let mut n = 0usize;
    let mut add = |s: String| {
        n += 1;
        out.push_str(&format!("#{n}={s};\n"));
        n
    };
    let coords: [(f64, f64, f64); 8] = [
        (0., 0., 0.), (10., 0., 0.), (10., 10., 0.), (0., 10., 0.),
        (0., 0., 5.), (10., 0., 5.), (10., 10., 5.), (0., 10., 5.),
    ];
    let ps: Vec<usize> = coords.iter().map(|&(x, y, z)| add(format!("CARTESIAN_POINT('',({x:?},{y:?},{z:?}))"))).collect();
    let vs: Vec<usize> = ps.iter().map(|&p| add(format!("VERTEX_POINT('',#{p})"))).collect();
    let mut edges = std::collections::HashMap::new();
    let mut get_edge = |a: usize, b: usize, add: &mut dyn FnMut(String) -> usize| -> (usize, bool) {
        if let Some(&e) = edges.get(&(a, b)) {
            return (e, true);
        }
        if let Some(&e) = edges.get(&(b, a)) {
            return (e, false);
        }
        let (pa, pb) = (coords[a], coords[b]);
        let (dx, dy, dz) = (pb.0 - pa.0, pb.1 - pa.1, pb.2 - pa.2);
        let len = (dx * dx + dy * dy + dz * dz).sqrt();
        let d = add(format!("DIRECTION('',({:?},{:?},{:?}))", dx / len, dy / len, dz / len));
        let vec = add(format!("VECTOR('',#{d},1.)"));
        let ln = add(format!("LINE('',#{},#{vec})", ps[a]));
        let ec = add(format!("EDGE_CURVE('',#{},#{},#{ln},.T.)", vs[a], vs[b]));
        edges.insert((a, b), ec);
        (ec, true)
    };
    let faces_spec = [
        ([0, 3, 2, 1], (0, 3, 1, 2)),
        ([4, 5, 6, 7], (4, 5, 7, 6)),
        ([0, 1, 5, 4], (0, 1, 3, 5)),
        ([1, 2, 6, 5], (1, 2, 5, 6)),
        ([2, 3, 7, 6], (2, 3, 6, 7)),
        ([3, 0, 4, 7], (3, 0, 7, 4)),
    ];
    let mut fids = Vec::new();
    for (cyc, _) in faces_spec {
        let mut oes = Vec::new();
        for k in 0..4 {
            let (e, f) = get_edge(cyc[k], cyc[(k + 1) % 4], &mut add);
            oes.push(format!("#{}", add(format!("ORIENTED_EDGE('',*,*,#{e},{})", if f { ".T." } else { ".F." }))));
        }
        let lp = add(format!("EDGE_LOOP('',({}))", oes.join(",")));
        let bd = add(format!("FACE_OUTER_BOUND('',#{lp},.T.)"));
        let [a, b, c, d] = cyc;
        let surf = add(format!(
            "QUASI_UNIFORM_SURFACE('',1,1,((#{},#{}),(#{},#{})),.PLANE_SURF.,.F.,.F.,.U.)",
            ps[a], ps[d], ps[b], ps[c]
        ));
        fids.push(format!("#{}", add(format!("ADVANCED_FACE('',(#{bd}),#{surf},.T.)"))));
    }
    let sh = add(format!("CLOSED_SHELL('',({}))", fids.join(",")));
    add(format!("MANIFOLD_SOLID_BREP('',#{sh})"));
    out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");

    let imp = read_step(&out).expect("reads QUASI_UNIFORM_SURFACE box");
    let v = ploceus_kernel::mass_props(&imp.body).volume;
    assert!((v - 500.0).abs() < 1e-6, "volume {v}, want 500");
    assert!(imp.body.surfaces.iter().all(|s| matches!(s, Surface::Plane { .. })), "recognized as exact planes");
    assert!(ploceus_kernel::check(&imp.body).is_valid());
}

#[test]
fn cone_apex_and_flipped_oriented_edge_heal() {
    // A 4-sided pyramid-like solid whose top half is a cone reaching its apex, with one
    // oriented edge flag flipped on the base face.
    let mut out = String::from("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n");
    let mut n = 0usize;
    let mut add = |s: String| {
        n += 1;
        out.push_str(&format!("#{n}={s};\n"));
        n
    };
    let o = add("CARTESIAN_POINT('',(0.,0.,0.))".into());
    let z = add("DIRECTION('',(0.,0.,1.))".into());
    let x = add("DIRECTION('',(1.,0.,0.))".into());
    let ax0 = add(format!("AXIS2_PLACEMENT_3D('',#{o},#{z},#{x})"));
    let p_apex = add("CARTESIAN_POINT('',(0.,0.,10.))".into());
    let p_a = add("CARTESIAN_POINT('',(5.,0.,0.))".into());
    let p_b = add("CARTESIAN_POINT('',(-5.,0.,0.))".into());
    let v_apex = add(format!("VERTEX_POINT('',#{p_apex})"));
    let v_a = add(format!("VERTEX_POINT('',#{p_a})"));
    let v_b = add(format!("VERTEX_POINT('',#{p_b})"));
    let c_base = add(format!("CIRCLE('',#{ax0},5.)"));
    let e_ab = add(format!("EDGE_CURVE('',#{v_a},#{v_b},#{c_base},.T.)"));
    let e_ba = add(format!("EDGE_CURVE('',#{v_b},#{v_a},#{c_base},.T.)"));
    let ln = |add: &mut dyn FnMut(String) -> usize, from: (f64, f64, f64), to: (f64, f64, f64), pf: usize| {
        let (dx, dy, dz) = (to.0 - from.0, to.1 - from.1, to.2 - from.2);
        let l = (dx * dx + dy * dy + dz * dz).sqrt();
        let d = add(format!("DIRECTION('',({:?},{:?},{:?}))", dx / l, dy / l, dz / l));
        let v = add(format!("VECTOR('',#{d},1.)"));
        add(format!("LINE('',#{pf},#{v})"))
    };
    let l1 = ln(&mut add, (5., 0., 0.), (0., 0., 10.), p_a);
    let l2 = ln(&mut add, (-5., 0., 0.), (0., 0., 10.), p_b);
    let e_1 = add(format!("EDGE_CURVE('',#{v_a},#{v_apex},#{l1},.T.)"));
    let e_2 = add(format!("EDGE_CURVE('',#{v_b},#{v_apex},#{l2},.T.)"));
    let half_ang = (0.5f64).atan();
    let cone = add(format!("CONICAL_SURFACE('',#{ax0},5.,{})", -half_ang));
    let plane = add(format!("PLANE('',#{ax0})"));
    let oe = |add: &mut dyn FnMut(String) -> usize, e: usize, f: bool| add(format!("ORIENTED_EDGE('',*,*,#{e},{})", if f { ".T." } else { ".F." }));
    // Cone face 1: starts at base (a -> b -> apex -> a), testing apex rotation.
    let (o1, o2, o3) = (oe(&mut add, e_ab, true), oe(&mut add, e_2, true), oe(&mut add, e_1, false));
    let f1_l = add(format!("EDGE_LOOP('',(#{o1},#{o2},#{o3}))"));
    let f1_b = add(format!("FACE_OUTER_BOUND('',#{f1_l},.T.)"));
    let f1 = add(format!("ADVANCED_FACE('',(#{f1_b}),#{cone},.T.)"));
    // Cone face 2: b -> a -> apex -> b.
    let (o4, o5, o6) = (oe(&mut add, e_ba, true), oe(&mut add, e_1, true), oe(&mut add, e_2, false));
    let f2_l = add(format!("EDGE_LOOP('',(#{o4},#{o5},#{o6}))"));
    let f2_b = add(format!("FACE_OUTER_BOUND('',#{f2_l},.T.)"));
    let f2 = add(format!("ADVANCED_FACE('',(#{f2_b}),#{cone},.T.)"));
    // Base plane with one intentionally flipped oriented edge (e_ba marked .F. instead of .T.).
    let (o7, o8) = (oe(&mut add, e_ab, false), oe(&mut add, e_ba, true));
    let f3_l = add(format!("EDGE_LOOP('',(#{o7},#{o8}))"));
    let f3_b = add(format!("FACE_OUTER_BOUND('',#{f3_l},.T.)"));
    let f3 = add(format!("ADVANCED_FACE('',(#{f3_b}),#{plane},.F.)"));
    let sh = add(format!("CLOSED_SHELL('',(#{f1},#{f2},#{f3}))"));
    add(format!("MANIFOLD_SOLID_BREP('',#{sh})"));
    out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");

    let imp = read_step(&out).expect("reads cone apex with flipped edge");
    let want = PI * 25.0 * 10.0 / 3.0;
    let got = ploceus_kernel::mass_props(&imp.body).volume;
    assert!((got - want).abs() < 1e-4 * want, "volume {got}, want {want}");
    assert!(imp.healed.iter().any(|h| h.contains("turned round")), "healed={:?}", imp.healed);
    assert!(ploceus_kernel::check(&imp.body).is_valid());
}

#[test]
fn cyclic_entity_ref_returns_error_not_stack_overflow() {
    let s = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n\
#1=CARTESIAN_POINT('',(0.,0.,0.));\n\
#2=VERTEX_POINT('',#1);\n\
#3=SURFACE_CURVE('',#3,(#3),.PCURVE_S1.);\n\
#4=EDGE_CURVE('',#2,#2,#3,.T.);\n\
#5=ORIENTED_EDGE('',*,*,#4,.T.);\n\
#6=EDGE_LOOP('',(#5));\n\
#7=FACE_OUTER_BOUND('',#6,.T.);\n\
#8=OFFSET_SURFACE('',#8,1.,.F.);\n\
#9=ADVANCED_FACE('',(#7),#8,.T.);\n\
#10=CLOSED_SHELL('',(#9));\n\
#11=MANIFOLD_SOLID_BREP('',#{10});\n\
ENDSEC;\nEND-ISO-10303-21;\n".replace("#{10}", "#10");
    let err = read_step(&s).err().expect("cyclic STEP entities must fail cleanly");
    assert!(!err.message.is_empty());
}

#[test]
fn decode_step_escapes_and_non_unit_scale_refused() {
    // Product name with Part 21 escapes: doubled quote, ISO-8859-1 \X\C9 (É), \S\D (Ä), UTF-16BE \X2\03A9\X0\ (Ω).
    let mut out = String::from("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n");
    let mut n = 0usize;
    let mut add = |s: String| {
        n += 1;
        out.push_str(&format!("#{n}={s};\n"));
        n
    };
    let coords: [(f64, f64, f64); 8] = [
        (0., 0., 0.), (10., 0., 0.), (10., 10., 0.), (0., 10., 0.),
        (0., 0., 5.), (10., 0., 5.), (10., 10., 5.), (0., 10., 5.),
    ];
    let ps: Vec<usize> = coords.iter().map(|&(x, y, z)| add(format!("CARTESIAN_POINT('',({x:?},{y:?},{z:?}))"))).collect();
    let vs: Vec<usize> = ps.iter().map(|&p| add(format!("VERTEX_POINT('',#{p})"))).collect();
    let mut edges = std::collections::HashMap::new();
    let mut get_edge = |a: usize, b: usize, add: &mut dyn FnMut(String) -> usize| -> (usize, bool) {
        if let Some(&e) = edges.get(&(a, b)) {
            return (e, true);
        }
        if let Some(&e) = edges.get(&(b, a)) {
            return (e, false);
        }
        let (pa, pb) = (coords[a], coords[b]);
        let (dx, dy, dz) = (pb.0 - pa.0, pb.1 - pa.1, pb.2 - pa.2);
        let len = (dx * dx + dy * dy + dz * dz).sqrt();
        let d = add(format!("DIRECTION('',({:?},{:?},{:?}))", dx / len, dy / len, dz / len));
        let vec = add(format!("VECTOR('',#{d},1.)"));
        let ln = add(format!("LINE('',#{},#{vec})", ps[a]));
        let ec = add(format!("EDGE_CURVE('',#{},#{},#{ln},.T.)", vs[a], vs[b]));
        edges.insert((a, b), ec);
        (ec, true)
    };
    let faces = [
        ([0, 3, 2, 1], (0., 0., -1.), (1., 0., 0.)),
        ([4, 5, 6, 7], (0., 0., 1.), (1., 0., 0.)),
        ([0, 1, 5, 4], (0., -1., 0.), (1., 0., 0.)),
        ([1, 2, 6, 5], (1., 0., 0.), (0., 1., 0.)),
        ([2, 3, 7, 6], (0., 1., 0.), (-1., 0., 0.)),
        ([3, 0, 4, 7], (-1., 0., 0.), (0., -1., 0.)),
    ];
    let mut fids = Vec::new();
    for (cyc, norm, xdir) in faces {
        let mut oes = Vec::new();
        for k in 0..4 {
            let (e, f) = get_edge(cyc[k], cyc[(k + 1) % 4], &mut add);
            oes.push(format!("#{}", add(format!("ORIENTED_EDGE('',*,*,#{e},{})", if f { ".T." } else { ".F." }))));
        }
        let lp = add(format!("EDGE_LOOP('',({}))", oes.join(",")));
        let bd = add(format!("FACE_OUTER_BOUND('',#{lp},.T.)"));
        let dn = add(format!("DIRECTION('',({:?},{:?},{:?}))", norm.0, norm.1, norm.2));
        let dx = add(format!("DIRECTION('',({:?},{:?},{:?}))", xdir.0, xdir.1, xdir.2));
        let ax = add(format!("AXIS2_PLACEMENT_3D('',#{},#{dn},#{dx})", ps[cyc[0]]));
        let pl = add(format!("PLANE('',#{ax})"));
        fids.push(format!("#{}", add(format!("ADVANCED_FACE('',(#{bd}),#{pl},.T.)"))));
    }
    let sh = add(format!("CLOSED_SHELL('',({}))", fids.join(",")));
    let solid = add(format!("MANIFOLD_SOLID_BREP('',#{sh})"));
    let u_len = add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".into());
    let u_ang = add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))".into());
    let ctx = add(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#{u_len},#{u_ang}))REPRESENTATION_CONTEXT('',''))"));
    let origin = add("CARTESIAN_POINT('',(0.,0.,0.))".into());
    let ax_w = add(format!("AXIS2_PLACEMENT_3D('',#{origin},$,$)"));
    let rep_part = add(format!("ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{solid},#{ax_w}),#{ctx})"));
    let rep_asm = add(format!("SHAPE_REPRESENTATION('',(#{ax_w}),#{ctx})"));
    let prod = add("PRODUCT('A''B \\X\\C9 \\X2\\03A9\\X0\\','A''B','',())".into());
    let pdf = add(format!("PRODUCT_DEFINITION_FORMATION('','',#{prod})"));
    let pd = add(format!("PRODUCT_DEFINITION('','',#{pdf},$)"));
    let pds = add(format!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));
    add(format!("SHAPE_DEFINITION_REPRESENTATION(#{pds},#{rep_part})"));
    let prod_a = add("PRODUCT('ASM','ASM','',())".into());
    let pdf_a = add(format!("PRODUCT_DEFINITION_FORMATION('','',#{prod_a})"));
    let pd_a = add(format!("PRODUCT_DEFINITION('','',#{pdf_a},$)"));
    let pds_a = add(format!("PRODUCT_DEFINITION_SHAPE('','',#{pd_a})"));
    add(format!("SHAPE_DEFINITION_REPRESENTATION(#{pds_a},#{rep_asm})"));
    let nauo = add(format!("NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','1','',#{pd_a},#{pd},$)"));
    let pds_u = add(format!("PRODUCT_DEFINITION_SHAPE('','',#{nauo})"));
    let op = add(format!("CARTESIAN_TRANSFORMATION_OPERATOR_3D('','',$,$,#{origin},1.,$)"));
    let bad_op = add(format!("CARTESIAN_TRANSFORMATION_OPERATOR_3D('','',$,$,#{origin},2.,$)"));
    drop(add);
    let mut good = out.clone();
    let rr_g = n + 1;
    good.push_str(&format!("#{rr_g}=(REPRESENTATION_RELATIONSHIP('','',#{rep_part},#{rep_asm})REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{op})SHAPE_REPRESENTATION_RELATIONSHIP());\n"));
    good.push_str(&format!("#{}=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{rr_g},#{pds_u});\n", n + 2));
    good.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    let imp = read_step(&good).expect("reads product escapes and unit transformation");
    assert!(imp.names.iter().any(|nm| nm.contains("A'B") && nm.contains('É') && nm.contains('Ω')), "names={:?}", imp.names);

    // Non-unit scale 2. must refuse cleanly.
    let rr_b = n + 1;
    out.push_str(&format!("#{rr_b}=(REPRESENTATION_RELATIONSHIP('','',#{rep_part},#{rep_asm})REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{bad_op})SHAPE_REPRESENTATION_RELATIONSHIP());\n"));
    out.push_str(&format!("#{}=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{rr_b},#{pds_u});\n", n + 2));
    out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    let err = read_step(&out).err().expect("non-unit scale must be refused");
    assert!(err.message.contains("scale"), "err={}", err.message);
}

#[test]
fn declared_uncertainty_honored_while_large_gap_refused() {
    let make_box = |gap: f64, unc_mm: Option<f64>| {
        let mut out = String::from("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n");
        let mut n = 0usize;
        let mut add = |s: String| {
            n += 1;
            out.push_str(&format!("#{n}={s};\n"));
            n
        };
        let coords: [(f64, f64, f64); 8] = [
            (0., 0., 0.), (10., 0., 0.), (10., 10., 0.), (0., 10., 0.),
            (0., 0., 5.), (10., 0., 5.), (10., 10., 5.), (0., 10., 5.),
        ];
        let ps: Vec<usize> = coords.iter().map(|&(x, y, z)| add(format!("CARTESIAN_POINT('',({x:?},{y:?},{z:?}))"))).collect();
        let vs: Vec<usize> = ps.iter().map(|&p| add(format!("VERTEX_POINT('',#{p})"))).collect();
        let mut edges = std::collections::HashMap::new();
        let mut get_edge = |a: usize, b: usize, add: &mut dyn FnMut(String) -> usize| -> (usize, bool) {
            if let Some(&e) = edges.get(&(a, b)) {
                return (e, true);
            }
            if let Some(&e) = edges.get(&(b, a)) {
                return (e, false);
            }
            let (pa, pb) = (coords[a], coords[b]);
            let (dx, dy, dz) = (pb.0 - pa.0, pb.1 - pa.1, pb.2 - pa.2);
            let len = (dx * dx + dy * dy + dz * dz).sqrt();
            // Shift the line origin slightly off-axis on edge (0, 1) / (1, 0) to create a `gap` mm mismatch.
            let p_start = if (a, b) == (0, 1) || (a, b) == (1, 0) {
                add(format!("CARTESIAN_POINT('',(0.,{gap:?},0.))"))
            } else {
                ps[a]
            };
            let d = add(format!("DIRECTION('',({:?},{:?},{:?}))", dx / len, dy / len, dz / len));
            let vec = add(format!("VECTOR('',#{d},1.)"));
            let ln = add(format!("LINE('',#{p_start},#{vec})"));
            let ec = add(format!("EDGE_CURVE('',#{},#{},#{ln},.T.)", vs[a], vs[b]));
            edges.insert((a, b), ec);
            (ec, true)
        };
        let faces = [
            ([0, 3, 2, 1], (0., 0., -1.), (1., 0., 0.)),
            ([4, 5, 6, 7], (0., 0., 1.), (1., 0., 0.)),
            ([0, 1, 5, 4], (0., -1., 0.), (1., 0., 0.)),
            ([1, 2, 6, 5], (1., 0., 0.), (0., 1., 0.)),
            ([2, 3, 7, 6], (0., 1., 0.), (-1., 0., 0.)),
            ([3, 0, 4, 7], (-1., 0., 0.), (0., -1., 0.)),
        ];
        let mut fids = Vec::new();
        for (cyc, norm, xdir) in faces {
            let mut oes = Vec::new();
            for k in 0..4 {
                let (e, f) = get_edge(cyc[k], cyc[(k + 1) % 4], &mut add);
                oes.push(format!("#{}", add(format!("ORIENTED_EDGE('',*,*,#{e},{})", if f { ".T." } else { ".F." }))));
            }
            let lp = add(format!("EDGE_LOOP('',({}))", oes.join(",")));
            let bd = add(format!("FACE_OUTER_BOUND('',#{lp},.T.)"));
            let dn = add(format!("DIRECTION('',({:?},{:?},{:?}))", norm.0, norm.1, norm.2));
            let dx = add(format!("DIRECTION('',({:?},{:?},{:?}))", xdir.0, xdir.1, xdir.2));
            let ax = add(format!("AXIS2_PLACEMENT_3D('',#{},#{dn},#{dx})", ps[cyc[0]]));
            let pl = add(format!("PLANE('',#{ax})"));
            fids.push(format!("#{}", add(format!("ADVANCED_FACE('',(#{bd}),#{pl},.T.)"))));
        }
        let sh = add(format!("CLOSED_SHELL('',({}))", fids.join(",")));
        let solid = add(format!("MANIFOLD_SOLID_BREP('',#{sh})"));
        let u_len = add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".into());
        let u_ang = add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))".into());
        let ctx = if let Some(u) = unc_mm {
            let um = add(format!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({u:?}),#{u_len},'DISTANCE_ACCURACY_VALUE','')"));
            add(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{um}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{u_len},#{u_ang}))REPRESENTATION_CONTEXT('',''))"))
        } else {
            add(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#{u_len},#{u_ang}))REPRESENTATION_CONTEXT('',''))"))
        };
        add(format!("ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{solid}),#{ctx})"));
        out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        out
    };

    // 0.07 mm gap fails without declared uncertainty, passes and reports healing with 0.1 mm uncertainty.
    assert!(read_step(&make_box(0.07, None)).is_err(), "0.07 mm gap without declared unc must fail");
    // 0.05 mm on a 10 mm edge hardly bends it: mended, and said.
    let imp = read_step(&make_box(0.05, None)).expect("0.05 mm gap on a 10 mm edge passes");
    assert!(imp.healed.iter().any(|h| h.contains("0.05")), "healed={:?}", imp.healed);
    let imp = read_step(&make_box(0.07, Some(0.1))).expect("0.07 mm gap within declared 0.1 mm unc passes");
    assert!(imp.healed.iter().any(|h| h.contains("0.07")), "healed={:?}", imp.healed);
    // 0.5 mm gap is refused even if the file declares 1.0 mm uncertainty (capped at 0.2 mm).
    assert!(read_step(&make_box(0.5, Some(1.0))).is_err(), "0.5 mm gap must still be refused");
}

#[test]
fn closed_ellipse_extrusion_is_periodic() {
    // An elliptical cylinder extruded along +Z (bounded by two planar caps with a split seam).
    let mut out = String::from("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n");
    let mut n = 0usize;
    let mut add = |s: String| {
        n += 1;
        out.push_str(&format!("#{n}={s};\n"));
        n
    };
    let o0 = add("CARTESIAN_POINT('',(0.,0.,0.))".into());
    let o1 = add("CARTESIAN_POINT('',(0.,0.,5.))".into());
    let z = add("DIRECTION('',(0.,0.,1.))".into());
    let zn = add("DIRECTION('',(0.,0.,-1.))".into());
    let x = add("DIRECTION('',(1.,0.,0.))".into());
    let ax0 = add(format!("AXIS2_PLACEMENT_3D('',#{o0},#{z},#{x})"));
    let ax0n = add(format!("AXIS2_PLACEMENT_3D('',#{o0},#{zn},#{x})"));
    let ax1 = add(format!("AXIS2_PLACEMENT_3D('',#{o1},#{z},#{x})"));
    let el0 = add(format!("ELLIPSE('',#{ax0},6.,4.)"));
    let el1 = add(format!("ELLIPSE('',#{ax1},6.,4.)"));
    let p0 = add("CARTESIAN_POINT('',(6.,0.,0.))".into());
    let p1 = add("CARTESIAN_POINT('',(6.,0.,5.))".into());
    let v0 = add(format!("VERTEX_POINT('',#{p0})"));
    let v1 = add(format!("VERTEX_POINT('',#{p1})"));
    let e0 = add(format!("EDGE_CURVE('',#{v0},#{v0},#{el0},.T.)"));
    let e1 = add(format!("EDGE_CURVE('',#{v1},#{v1},#{el1},.T.)"));
    let vec_z = add(format!("VECTOR('',#{z},1.)"));
    let ext = add(format!("SURFACE_OF_LINEAR_EXTRUSION('',#{el0},#{vec_z})"));
    let pl0 = add(format!("PLANE('',#{ax0n})"));
    let pl1 = add(format!("PLANE('',#{ax1})"));
    let oe = |add: &mut dyn FnMut(String) -> usize, e: usize, f: bool| add(format!("ORIENTED_EDGE('',*,*,#{e},{})", if f { ".T." } else { ".F." }));
    let o_bot = oe(&mut add, e0, false);
    let o_top = oe(&mut add, e1, true);
    let o_s0 = oe(&mut add, e0, true);
    let o_s1 = oe(&mut add, e1, false);
    let l_bot = add(format!("EDGE_LOOP('',(#{o_bot}))"));
    let l_top = add(format!("EDGE_LOOP('',(#{o_top}))"));
    let l_s0 = add(format!("EDGE_LOOP('',(#{o_s0}))"));
    let l_s1 = add(format!("EDGE_LOOP('',(#{o_s1}))"));
    let b_bot = add(format!("FACE_OUTER_BOUND('',#{l_bot},.T.)"));
    let b_top = add(format!("FACE_OUTER_BOUND('',#{l_top},.T.)"));
    let b_s0 = add(format!("FACE_BOUND('',#{l_s0},.T.)"));
    let b_s1 = add(format!("FACE_BOUND('',#{l_s1},.T.)"));
    let f_bot = add(format!("ADVANCED_FACE('',(#{b_bot}),#{pl0},.T.)"));
    let f_top = add(format!("ADVANCED_FACE('',(#{b_top}),#{pl1},.T.)"));
    let f_side = add(format!("ADVANCED_FACE('',(#{b_s0},#{b_s1}),#{ext},.T.)"));
    let sh = add(format!("CLOSED_SHELL('',(#{f_bot},#{f_top},#{f_side}))"));
    add(format!("MANIFOLD_SOLID_BREP('',#{sh})"));
    out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");

    let imp = read_step(&out).expect("reads closed elliptical extrusion with periodic spline seam");
    let want = PI * 6.0 * 4.0 * 5.0;
    let got = ploceus_kernel::mass_props(&imp.body).volume;
    assert!((got - want).abs() < 1e-2 * want, "volume {got}, want {want}");
    assert!(imp.body.surfaces.iter().any(|s| matches!(s, Surface::Spline(sp) if sp.closed_u)));
    assert!(ploceus_kernel::check(&imp.body).is_valid());
}

/// Some writers (SolidWorks) have the assembly first where a part is placed in it, and the part
/// second. Which is which is for the products to say: the parts go to the same places either way.
#[test]
fn an_assembly_named_before_its_part_places_it_the_same() {
    // The two representations, or the two items, the other way round.
    fn swap(text: &str, before: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(i) = rest.find(before) {
            let (head, tail) = rest.split_at(i + before.len());
            let end = tail.find(')').unwrap();
            let args: Vec<&str> = tail[..end].split(',').collect();
            out += &format!("{head}{},{},{},{}", args[0], args[1], args[3], args[2]);
            rest = &tail[end..];
        }
        out + rest
    }
    for text in [include_str!("dialects/onshape_assembly_m.step"), include_str!("occ/assembly.step")] {
        let text = &text.replace("( ", "(");
        // (Only where one places the other: two of the same shape have no order.)
        let other = swap(&swap(text, "(REPRESENTATION_RELATIONSHIP("), "ITEM_DEFINED_TRANSFORMATION(");
        assert_ne!(&other, text);
        let [a, b] = [text, &other].map(|t| read_step(t).unwrap());
        assert!(a.parts.len() > 1 && a.parts.len() == b.parts.len());
        for (a, b) in a.parts.iter().zip(&b.parts) {
            assert_eq!((&a.name, &a.within), (&b.name, &b.within));
            assert!(a.body.vertices.iter().zip(&b.body.vertices).all(|(p, q)| p.point.distance(q.point) < 1e-9), "{} is elsewhere", a.name);
        }
        // (And they are not all where they were drawn.)
        assert!(a.parts.iter().any(|p| p.body.vertices.iter().zip(&a.parts[0].body.vertices).any(|(p, q)| p.point.distance(q.point) > 1.0)));
    }
}
