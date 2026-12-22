//! STEP export (ISO 10303-21, AP214 "automotive_design"): exact B-rep solids for other CAD
//! tools.
//!
//! Each part becomes a product whose shape is an ADVANCED_BREP_SHAPE_REPRESENTATION of
//! MANIFOLD_SOLID_BREPs (BREP_WITH_VOIDS when a solid has sealed hollows). Faces keep their
//! exact analytic surfaces (PLANE, CYLINDRICAL_SURFACE, CONICAL_SURFACE, SPHERICAL_SURFACE,
//! TOROIDAL_SURFACE) and edges their exact LINEs and CIRCLEs. Curves STEP has no primitive
//! for (section curves where a cylinder or cone meets another surface) are written as cubic
//! B_SPLINE_CURVE_WITH_KNOTS fitted within `FIT_TOL`. No pcurves are written: readers build
//! them by projection, which is exact for the analytic surfaces.
//!
//! Several parts go in one file as an assembly: one root product with each part placed by an
//! identity transform (the bodies are already where they sit in the assembly).
//!
//! Orientation: STEP's natural surface normals agree with Ploceus's (planes along +z, the
//! others away from the axis, centre or tube), so a face's same_sense is its `sense`. Loops
//! are counter-clockwise about the outward normal for the outside, clockwise for holes, as in
//! STEP, and an edge's curve runs from its start to its end vertex.

use ploceus_geom::math::Math;
use crate::fit::{BSpline, fit_curve};
use crate::topo::{Body, CoedgeId, EdgeId, FaceId, VertexId};
use ploceus_geom::{Curve, Frame, Surface, Vec3};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{self, Write};

/// How far a fitted B-spline may stray from the exact curve (mm).
pub const FIT_TOL: f64 = 2e-6;

/// One part to export: its name, its body (already at its assembled position) and an
/// optional display colour (linear RGB in 0..1).
pub struct StepPart<'a> {
    pub name: &'a str,
    pub body: &'a Body,
    pub colour: Option<[f64; 3]>,
}

/// Write `parts` as one STEP file; with several parts, `design` names the assembly.
pub fn write_step(design: &str, parts: &[StepPart], out: &mut impl Write) -> io::Result<()> {
    out.write_all(step_string(design, parts).as_bytes())
}

/// The whole STEP file as text.
pub fn step_string(design: &str, parts: &[StepPart]) -> String {
    let mut w = Writer::default();
    let ac = w.add("APPLICATION_CONTEXT('core data for automotive mechanical design processes')".into());
    w.add(format!("APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{ac})"));
    let pc = w.add(format!("PRODUCT_CONTEXT('',#{ac},'mechanical')"));
    let pdc = w.add(format!("PRODUCT_DEFINITION_CONTEXT('part definition',#{ac},'design')"));
    let lu = w.add("( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) )".into());
    let au = w.add("( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) )".into());
    let su = w.add("( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() )".into());
    let unc = w.add(format!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({}),#{lu},'distance_accuracy_value','confusion accuracy')",
        real(ploceus_geom::tol::LINEAR)
    ));
    let ctx = w.add(format!(
        "( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{unc})) \
         GLOBAL_UNIT_ASSIGNED_CONTEXT((#{lu},#{au},#{su})) \
         REPRESENTATION_CONTEXT('Context #1','3D Context with UNIT and UNCERTAINTY') )"
    ));
    w.ctx = ctx;

    let mut products = Vec::new();
    let mut part_reps = Vec::new();
    let mut styled = Vec::new();
    for part in parts {
        let (prod, pd) = w.product(part.name, pc, pdc);
        products.push(prod);
        let origin = w.axis(&Frame::WORLD);
        let solids = w.body(part.body);
        if let Some(c) = part.colour {
            for &s in &solids {
                styled.push(w.colour(s, c));
            }
        }
        let items = std::iter::once(origin).chain(solids).map(|i| format!("#{i}")).collect::<Vec<_>>().join(",");
        let rep = w.add(format!("ADVANCED_BREP_SHAPE_REPRESENTATION({},({items}),#{ctx})", text(part.name)));
        let pds = w.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));
        w.add(format!("SHAPE_DEFINITION_REPRESENTATION(#{pds},#{rep})"));
        part_reps.push((pd, rep, origin, part.name));
    }
    if parts.len() > 1 {
        // The assembly: a root product holding each part with an identity placement.
        let (prod, root_pd) = w.product(design, pc, pdc);
        products.push(prod);
        let root_axis = w.axis(&Frame::WORLD);
        let root_rep = w.add(format!("SHAPE_REPRESENTATION({},(#{root_axis}),#{ctx})", text(design)));
        let root_pds = w.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{root_pd})"));
        w.add(format!("SHAPE_DEFINITION_REPRESENTATION(#{root_pds},#{root_rep})"));
        for (k, &(pd, rep, origin, name)) in part_reps.iter().enumerate() {
            let nauo = w.add(format!(
                "NEXT_ASSEMBLY_USAGE_OCCURRENCE('{}',{},'',#{root_pd},#{pd},$)",
                k + 1,
                text(name)
            ));
            let pds = w.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{nauo})"));
            let idt = w.add(format!("ITEM_DEFINED_TRANSFORMATION('','',#{origin},#{root_axis})"));
            let rr = w.add(format!(
                "( REPRESENTATION_RELATIONSHIP('','',#{rep},#{root_rep}) \
                 REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{idt}) SHAPE_REPRESENTATION_RELATIONSHIP() )"
            ));
            w.add(format!("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{rr},#{pds})"));
        }
    }
    let list = products.iter().map(|p| format!("#{p}")).collect::<Vec<_>>().join(",");
    w.add(format!("PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,({list}))"));
    if !styled.is_empty() {
        let list = styled.iter().map(|p| format!("#{p}")).collect::<Vec<_>>().join(",");
        w.add(format!("MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',({list}),#{ctx})"));
    }

    let name = if parts.len() == 1 { parts[0].name } else { design };
    let mut s = String::new();
    s += "ISO-10303-21;\nHEADER;\n";
    s += "FILE_DESCRIPTION(('Ploceus model'),'2;1');\n";
    let _ = writeln!(s, "FILE_NAME({},'{}',(''),(''),'Ploceus','Ploceus','');", text(name), timestamp());
    s += "FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));\nENDSEC;\nDATA;\n";
    for (i, l) in w.lines.iter().enumerate() {
        let _ = writeln!(s, "#{} = {};", i + 1, l);
    }
    s += "ENDSEC;\nEND-ISO-10303-21;\n";
    s
}

#[derive(Default)]
struct Writer {
    lines: Vec<String>,
    ctx: usize,
}

/// Per-body entity caches: surfaces, edges and vertices are shared between faces.
#[derive(Default)]
struct BodyIds {
    surfaces: HashMap<usize, usize>,
    edges: HashMap<EdgeId, usize>,
    vertices: HashMap<VertexId, usize>,
}

impl Writer {
    fn add(&mut self, s: String) -> usize {
        self.lines.push(s);
        self.lines.len()
    }

    fn product(&mut self, name: &str, pc: usize, pdc: usize) -> (usize, usize) {
        let n = text(name);
        let prod = self.add(format!("PRODUCT({n},{n},'',(#{pc}))"));
        let pdf = self.add(format!("PRODUCT_DEFINITION_FORMATION('','',#{prod})"));
        let pd = self.add(format!("PRODUCT_DEFINITION('design','',#{pdf},#{pdc})"));
        (prod, pd)
    }

    fn point(&mut self, p: Vec3) -> usize {
        self.add(format!("CARTESIAN_POINT('',({},{},{}))", real(p.x), real(p.y), real(p.z)))
    }
    fn direction(&mut self, d: Vec3) -> usize {
        let d = d.normalized();
        self.add(format!("DIRECTION('',({},{},{}))", real(d.x), real(d.y), real(d.z)))
    }
    fn axis(&mut self, f: &Frame) -> usize {
        let (p, z, x) = (self.point(f.origin), self.direction(f.z), self.direction(f.x));
        self.add(format!("AXIS2_PLACEMENT_3D('',#{p},#{z},#{x})"))
    }

    fn colour(&mut self, item: usize, c: [f64; 3]) -> usize {
        let rgb = self.add(format!("COLOUR_RGB('',{},{},{})", real(c[0]), real(c[1]), real(c[2])));
        let fasc = self.add(format!("FILL_AREA_STYLE_COLOUR('',#{rgb})"));
        let fas = self.add(format!("FILL_AREA_STYLE('',(#{fasc}))"));
        let ssfa = self.add(format!("SURFACE_STYLE_FILL_AREA(#{fas})"));
        let sss = self.add(format!("SURFACE_SIDE_STYLE('',(#{ssfa}))"));
        let ssu = self.add(format!("SURFACE_STYLE_USAGE(.BOTH.,#{sss})"));
        let psa = self.add(format!("PRESENTATION_STYLE_ASSIGNMENT((#{ssu}))"));
        self.add(format!("STYLED_ITEM('color',(#{psa}),#{item})"))
    }

    /// The body's solids: one per outer shell, with the voids inside it.
    fn body(&mut self, b: &Body) -> Vec<usize> {
        let vols = crate::mass::shell_volumes(b);
        let bounds: Vec<Option<(Vec3, Vec3)>> = (0..b.shells.len()).map(|s| shell_bounds(b, s)).collect();
        let outers: Vec<usize> = (0..b.shells.len()).filter(|&s| vols[s] > 0.0).collect();
        let mut voids_of: HashMap<usize, Vec<usize>> = HashMap::new();
        for s in (0..b.shells.len()).filter(|&s| vols[s] <= 0.0 && !b.shells[s].faces.is_empty()) {
            // The smallest solid whose box holds the void's box.
            let inside = |o: usize| match (bounds[o], bounds[s]) {
                (Some((olo, ohi)), Some((lo, hi))) => (0..3).all(|k| olo[k] <= lo[k] + 1e-6 && ohi[k] >= hi[k] - 1e-6),
                _ => true,
            };
            let host = outers.iter().copied().filter(|&o| inside(o)).min_by(|&a, &c| vols[a].total_cmp(&vols[c]));
            if let Some(h) = host.or(outers.first().copied()) {
                voids_of.entry(h).or_default().push(s);
            }
        }
        let mut ids = BodyIds::default();
        let mut solids = Vec::new();
        for &o in &outers {
            let shell = self.shell(b, o, false, &mut ids);
            let voids = voids_of.get(&o).cloned().unwrap_or_default();
            if voids.is_empty() {
                solids.push(self.add(format!("MANIFOLD_SOLID_BREP('',#{shell})")));
            } else {
                // A void is written as a closed shell facing away from the hollow, used reversed.
                let vs: Vec<String> = voids
                    .iter()
                    .map(|&v| {
                        let cs = self.shell(b, v, true, &mut ids);
                        format!("#{}", self.add(format!("ORIENTED_CLOSED_SHELL('',*,#{cs},.F.)")))
                    })
                    .collect();
                solids.push(self.add(format!("BREP_WITH_VOIDS('',#{shell},({}))", vs.join(","))));
            }
        }
        solids
    }

    fn shell(&mut self, b: &Body, s: usize, flip: bool, ids: &mut BodyIds) -> usize {
        let faces: Vec<String> = b.shells[s]
            .faces
            .iter()
            .filter_map(|&f| self.face(b, f, flip, ids).map(|id| format!("#{id}")))
            .collect();
        self.add(format!("CLOSED_SHELL('',({}))", faces.join(",")))
    }

    fn face(&mut self, b: &Body, f: FaceId, flip: bool, ids: &mut BodyIds) -> Option<usize> {
        let face = &b.faces[f.ix()];
        if face.loops.is_empty() {
            // A whole closed surface (a torus ring, a ball): STEP needs it bounded by seams.
            let surface = b.surfaces[face.surface.ix()].clone();
            let bounds = self.seam_bounds(&surface, face.sense != flip)?;
            let surf = self.surface(&surface);
            return Some(self.add(format!("ADVANCED_FACE('',(#{bounds}),#{surf},{})", logical(face.sense != flip))));
        }
        let sid = face.surface.ix();
        let surf = match ids.surfaces.get(&sid) {
            Some(&id) => id,
            None => {
                let id = self.surface(&b.surfaces[sid]);
                ids.surfaces.insert(sid, id);
                id
            }
        };
        let mut bounds = Vec::new();
        for coedges in face.loops.iter().flat_map(|&l| split_loop(b, &b.loops[l.ix()].coedges)) {
            let mut oes = Vec::new();
            for c in coedges {
                let ce = &b.coedges[c.ix()];
                let ec = self.edge(b, ce.edge, ids);
                oes.push(self.add(format!("ORIENTED_EDGE('',*,*,#{ec},{})", logical(ce.forward != flip))));
            }
            if flip {
                oes.reverse();
            }
            let list = oes.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(",");
            let el = self.add(format!("EDGE_LOOP('',({list}))"));
            bounds.push(self.add(format!("FACE_BOUND('',#{el},.T.)")));
        }
        let list = bounds.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(",");
        Some(self.add(format!("ADVANCED_FACE('',({list}),#{surf},{})", logical(face.sense != flip))))
    }

    /// The boundary of a whole torus or sphere face: its seams, round the edge of its (u, v)
    /// rectangle (counter-clockwise when `sense`, else the other way). None for others.
    fn seam_bounds(&mut self, s: &Surface, sense: bool) -> Option<usize> {
        // The circle in the surface's (x, z) half-plane at u = 0, through parameter v.
        let meridian = |f: &Frame, centre: Vec3| Frame { origin: centre, x: f.x, y: f.z, z: -f.y };
        let mut uses: Vec<(usize, bool)> = match *s {
            Surface::Torus { frame, major, minor } => {
                let p = self.point(frame.origin + frame.x * (major + minor));
                let v = self.add(format!("VERTEX_POINT('',#{p})"));
                let ax = self.axis(&frame);
                let c = self.add(format!("CIRCLE('',#{ax},{})", real(major + minor)));
                let along_u = self.add(format!("EDGE_CURVE('',#{v},#{v},#{c},.T.)"));
                let ax = self.axis(&meridian(&frame, frame.origin + frame.x * major));
                let c = self.add(format!("CIRCLE('',#{ax},{})", real(minor)));
                let along_v = self.add(format!("EDGE_CURVE('',#{v},#{v},#{c},.T.)"));
                vec![(along_u, true), (along_v, true), (along_u, false), (along_v, false)]
            }
            Surface::Sphere { frame, radius } => {
                let p = self.point(frame.origin - frame.z * radius);
                let south = self.add(format!("VERTEX_POINT('',#{p})"));
                let p = self.point(frame.origin + frame.z * radius);
                let north = self.add(format!("VERTEX_POINT('',#{p})"));
                let ax = self.axis(&meridian(&frame, frame.origin));
                let c = self.add(format!("CIRCLE('',#{ax},{})", real(radius)));
                let seam = self.add(format!("EDGE_CURVE('',#{south},#{north},#{c},.T.)"));
                vec![(seam, true), (seam, false)]
            }
            Surface::Plane { .. } | Surface::Cylinder { .. } | Surface::Cone { .. } | Surface::Spline(_) => return None,
        };
        if !sense {
            uses.reverse();
            for u in &mut uses {
                u.1 = !u.1;
            }
        }
        let oes: Vec<String> =
            uses.iter().map(|&(e, fwd)| format!("#{}", self.add(format!("ORIENTED_EDGE('',*,*,#{e},{})", logical(fwd))))).collect();
        let el = self.add(format!("EDGE_LOOP('',({}))", oes.join(",")));
        Some(self.add(format!("FACE_BOUND('',#{el},.T.)")))
    }

    fn vertex(&mut self, b: &Body, v: VertexId, ids: &mut BodyIds) -> usize {
        if let Some(&id) = ids.vertices.get(&v) {
            return id;
        }
        let p = self.point(b.vertices[v.ix()].point);
        let id = self.add(format!("VERTEX_POINT('',#{p})"));
        ids.vertices.insert(v, id);
        id
    }

    fn edge(&mut self, b: &Body, e: EdgeId, ids: &mut BodyIds) -> usize {
        if let Some(&id) = ids.edges.get(&e) {
            return id;
        }
        let edge = &b.edges[e.ix()];
        let (v0, v1) = (self.vertex(b, edge.start, ids), self.vertex(b, edge.end, ids));
        let (p0, p1) = (b.vertices[edge.start.ix()].point, b.vertices[edge.end.ix()].point);
        let curve = match &edge.curve {
            &Curve::Line { origin, dir } => {
                let p = self.point(origin + dir * edge.t0);
                let d = self.direction(dir);
                let vec = self.add(format!("VECTOR('',#{d},1.)"));
                self.add(format!("LINE('',#{p},#{vec})"))
            }
            &Curve::Circle { frame, radius } => {
                let ax = self.axis(&frame);
                self.add(format!("CIRCLE('',#{ax},{})", real(radius)))
            }
            // A spline written as it is, when the edge runs within its domain (an edge across
            // the seam of a closed spline is fitted like a section curve).
            Curve::Spline(sp) if { let (a, z) = sp.domain(); edge.t0 >= a - 1e-12 && edge.t1 <= z + 1e-12 } => self.nurbs_curve(sp),
            // No STEP primitive: a fitted cubic B-spline.
            Curve::Section(_) | Curve::Spline(_) => {
                let c = &edge.curve;
                let s = fit_curve(&|t| c.eval(t), edge.t0, edge.t1, p0, p1, FIT_TOL);
                self.bspline(&s)
            }
        };
        let id = self.add(format!("EDGE_CURVE('',#{v0},#{v1},#{curve},.T.)"));
        ids.edges.insert(e, id);
        id
    }

    fn bspline(&mut self, s: &BSpline) -> usize {
        let poles: Vec<String> = s.poles.iter().map(|&p| format!("#{}", self.point(p))).collect();
        let (ks, ms) = s.knots_with_multiplicities();
        let ms: Vec<String> = ms.iter().map(|m| m.to_string()).collect();
        let ks: Vec<String> = ks.iter().map(|&k| real(k)).collect();
        self.add(format!(
            "B_SPLINE_CURVE_WITH_KNOTS('',{},({}),.UNSPECIFIED.,.F.,.F.,({}),({}),.UNSPECIFIED.)",
            s.degree,
            poles.join(","),
            ms.join(","),
            ks.join(",")
        ))
    }

    /// Knots as STEP wants them: distinct values and how often each repeats.
    fn knot_lists(knots: &[f64]) -> (String, String) {
        let (mut ks, mut ms): (Vec<f64>, Vec<usize>) = (Vec::new(), Vec::new());
        for &k in knots {
            if ks.last() == Some(&k) {
                *ms.last_mut().unwrap() += 1;
            } else {
                ks.push(k);
                ms.push(1);
            }
        }
        (ms.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(","), ks.iter().map(|&k| real(k)).collect::<Vec<_>>().join(","))
    }

    /// An exact (possibly rational) spline curve.
    fn nurbs_curve(&mut self, c: &ploceus_geom::nurbs::SplineCurve) -> usize {
        let poles: Vec<String> = c.ctrl.iter().map(|&p| format!("#{}", self.point(p))).collect();
        let (ms, ks) = Self::knot_lists(&c.knots);
        let (deg, poles) = (c.degree, poles.join(","));
        if c.weights.is_empty() {
            return self.add(format!("B_SPLINE_CURVE_WITH_KNOTS('',{deg},({poles}),.UNSPECIFIED.,.F.,.F.,({ms}),({ks}),.UNSPECIFIED.)"));
        }
        let ws = c.weights.iter().map(|&w| real(w)).collect::<Vec<_>>().join(",");
        self.add(format!(
            "(BOUNDED_CURVE() B_SPLINE_CURVE({deg},({poles}),.UNSPECIFIED.,.F.,.F.) B_SPLINE_CURVE_WITH_KNOTS(({ms}),({ks}),.UNSPECIFIED.) CURVE() GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_CURVE(({ws})) REPRESENTATION_ITEM(''))"
        ))
    }

    /// An exact (possibly rational) spline surface: control points in rows of constant u.
    fn nurbs_surface(&mut self, sp: &ploceus_geom::nurbs::SplineSurface) -> usize {
        let rows: Vec<String> = (0..sp.nu)
            .map(|i| format!("({})", (0..sp.nv).map(|j| format!("#{}", self.point(sp.ctrl[i * sp.nv + j]))).collect::<Vec<_>>().join(",")))
            .collect();
        let (mu, ku) = Self::knot_lists(&sp.ku);
        let (mv, kv) = Self::knot_lists(&sp.kv);
        let (du, dv, rows) = (sp.du, sp.dv, rows.join(","));
        if sp.weights.is_empty() {
            return self.add(format!("B_SPLINE_SURFACE_WITH_KNOTS('',{du},{dv},({rows}),.UNSPECIFIED.,.F.,.F.,.F.,({mu}),({mv}),({ku}),({kv}),.UNSPECIFIED.)"));
        }
        let ws = (0..sp.nu)
            .map(|i| format!("({})", (0..sp.nv).map(|j| real(sp.weights[i * sp.nv + j])).collect::<Vec<_>>().join(",")))
            .collect::<Vec<_>>()
            .join(",");
        self.add(format!(
            "(BOUNDED_SURFACE() B_SPLINE_SURFACE({du},{dv},({rows}),.UNSPECIFIED.,.F.,.F.,.F.) B_SPLINE_SURFACE_WITH_KNOTS(({mu}),({mv}),({ku}),({kv}),.UNSPECIFIED.) GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_SURFACE(({ws})) REPRESENTATION_ITEM('') SURFACE())"
        ))
    }

    fn surface(&mut self, s: &Surface) -> usize {
        match *s {
            Surface::Spline(ref sp) => self.nurbs_surface(sp),
            Surface::Plane { frame } => {
                let ax = self.axis(&frame);
                self.add(format!("PLANE('',#{ax})"))
            }
            Surface::Cylinder { frame, radius } => {
                let ax = self.axis(&frame);
                self.add(format!("CYLINDRICAL_SURFACE('',#{ax},{})", real(radius)))
            }
            Surface::Cone { frame, radius, half_angle } => {
                if half_angle.abs() < 1e-12 {
                    let ax = self.axis(&frame);
                    return self.add(format!("CYLINDRICAL_SURFACE('',#{ax},{})", real(radius)));
                }
                // STEP wants 0 < semi_angle < 90 degrees and radius >= 0. Turning the axis
                // over negates the angle; moving the origin along the axis changes the radius.
                // Neither moves the surface or its outward (away from the axis) normal.
                let (mut frame, mut radius, mut angle) = (frame, radius, half_angle);
                if angle < 0.0 {
                    frame = frame.flipped();
                    angle = -angle;
                }
                if radius < 0.0 {
                    frame = frame.offset(Vec3 { x: 0.0, y: 0.0, z: -radius / angle.dtan() });
                    radius = 0.0;
                }
                let ax = self.axis(&frame);
                self.add(format!("CONICAL_SURFACE('',#{ax},{},{})", real(radius), real(angle)))
            }
            Surface::Sphere { frame, radius } => {
                let ax = self.axis(&frame);
                self.add(format!("SPHERICAL_SURFACE('',#{ax},{})", real(radius)))
            }
            Surface::Torus { frame, major, minor } => {
                let ax = self.axis(&frame);
                self.add(format!("TOROIDAL_SURFACE('',#{ax},{},{})", real(major), real(minor)))
            }
        }
    }
}

/// A loop that passes through one of its vertices twice at the same (u, v) (where two
/// equal cylinders cross, say) is really two loops touching there: split it, since readers
/// reject a wire that touches itself. Returning to a vertex at another (u, v) is a seam, not
/// a touch, and stays in the loop.
fn split_loop(b: &Body, coedges: &[CoedgeId]) -> Vec<Vec<CoedgeId>> {
    let Some(&first) = coedges.first() else { return vec![] };
    let uv_at = |c: CoedgeId, end: bool| {
        let (t0, t1) = b.coedge_range(c);
        b.coedges[c.ix()].pcurve.eval(if end { t1 } else { t0 })
    };
    let mut out = Vec::new();
    let mut path = Vec::new();
    let mut marks = vec![(b.coedge_start(first), uv_at(first, false))];
    for &c in coedges {
        path.push(c);
        let (v, uv) = (b.coedge_end(c), uv_at(c, true));
        match marks.iter().position(|&(mv, muv)| mv == v && muv.distance(uv) < 1e-6) {
            Some(i) => {
                out.push(path.split_off(i));
                marks.truncate(i + 1);
            }
            None => marks.push((v, uv)),
        }
    }
    if !path.is_empty() {
        out.push(path);
    }
    out
}

/// Bounding box of a shell's vertices and curve extremes (None for a shell with no edges).
fn shell_bounds(b: &Body, s: usize) -> Option<(Vec3, Vec3)> {
    let mut acc: Option<(Vec3, Vec3)> = None;
    for &f in &b.shells[s].faces {
        for &l in &b.faces[f.ix()].loops {
            for &c in &b.loops[l.ix()].coedges {
                let e = &b.edges[b.coedges[c.ix()].edge.ix()];
                let (lo, hi) = e.curve.bounds(e.t0, e.t1);
                acc = Some(match acc {
                    None => (lo, hi),
                    Some((a, h)) => (a.min(lo), h.max(hi)),
                });
            }
        }
    }
    acc
}

fn logical(b: bool) -> &'static str {
    if b { ".T." } else { ".F." }
}

/// A STEP REAL: always with a decimal point, exponent as E.
fn real(x: f64) -> String {
    let x = if x.abs() < 1e-300 { 0.0 } else { x };
    let s = format!("{x:?}");
    match s.split_once('e') {
        Some((m, e)) => {
            let m = if m.contains('.') { m.to_string() } else { format!("{m}.") };
            format!("{m}E{e}")
        }
        None if s.contains('.') => s,
        None => format!("{s}."),
    }
}

/// A STEP string literal: quotes doubled, backslashes escaped, non-ASCII as \X2\ hex.
fn text(s: &str) -> String {
    let mut out = String::from("'");
    for ch in s.chars() {
        match ch {
            '\'' => out += "''",
            '\\' => out += "\\\\",
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                out += "\\X2\\";
                for u in c.encode_utf16(&mut buf) {
                    let _ = write!(out, "{u:04X}");
                }
                out += "\\X0\\";
            }
        }
    }
    out.push('\'');
    out
}

/// The current UTC time as ISO 8601.
fn timestamp() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", rem / 3600, rem / 60 % 60, rem % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{boolean, BoolOp};

    fn count(s: &str, entity: &str) -> usize {
        s.lines().filter(|l| l.split_once(" = ").is_some_and(|(_, r)| r.starts_with(&format!("{entity}(")))).count()
    }

    #[test]
    fn reals_are_step_reals() {
        assert_eq!(real(1.0), "1.0");
        assert_eq!(real(-2.5), "-2.5");
        assert_eq!(real(1e-7), "1.E-7");
        assert_eq!(real(1.5e20), "1.5E20");
        assert_eq!(text("it's"), "'it''s'");
    }
}
