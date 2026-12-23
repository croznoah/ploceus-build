#!/usr/bin/env python3
"""STEP files in the styles of the CAD programs agents get parts from, for Ploceus's importer.

Vendor files cannot be downloaded here, so each fixture is written the way that exporter
writes its files (headers, schema names, entity spelling and spacing, how it wraps curves,
places parts and gives colours), around a solid whose volume has a closed form:

  solidworks_block_inch   AP214 'SwSTEP 2.0' header, spaced entities, inches through a
                          CONVERSION_BASED_UNIT, a plate with a through hole, STYLED_ITEM colour
  solidworks_rational     AP203 CONFIG_CONTROL_DESIGN, a cylinder whose side faces and edges are
                          complex rational B-spline entities (B_SPLINE_*_WITH_KNOTS +
                          RATIONAL_B_SPLINE_*)
  fusion_extrusion_cm     Autodesk Translation Framework header, centimetres, a spline outline
                          extruded as a SURFACE_OF_LINEAR_EXTRUSION
  fusion_surface_model    a closed body exported as a SHELL_BASED_SURFACE_MODEL of OPEN_SHELLs
  fusion_open_surface     an open surface only: refused
  onshape_assembly_m      AP242 header, metres, a nested assembly: NEXT_ASSEMBLY_USAGE_OCCURRENCE,
                          CONTEXT_DEPENDENT_SHAPE_REPRESENTATION, placements
  freecad_void            Open CASCADE processor header, BREP_WITH_VOIDS with an
                          ORIENTED_CLOSED_SHELL, colours on faces
  freecad_dome            SURFACE_OF_REVOLUTION side, a spherical cap over its pole bounded by a
                          SEAM_CURVE, SURFACE_CURVE/SEAM_CURVE/PCURVE wrappers, a degenerate pole edge
  sphere_cut              a ball cut by a plane (more than half a ball, over a pole)
  offset_faces            OFFSET_SURFACE of a plane, a cylinder and a planar B-spline
  degree9_cylinder        rational B-splines of degree 9 (a circle raised in degree)
  degree9_prism           a non-rational degree-9 B-spline side
  unsupported_surface     a face on a CURVE_BOUNDED_SURFACE: refused, naming the entity
  heal_box                a sloppy file: a face with a wrong sense flag, a face turned inward,
                          an edge written twice with its vertices 2e-4 mm apart, a vertex 4e-4 mm
                          off its edges
  inside_out              every face pointing inward
  ball_boss               a peg with a ball on it, the ball's face going over both poles of
                          its sphere (its axis is across the peg)
  ball_boss_flag          the same with a small ball cap instead, its orientation flag wrong
  far_cone                a frustum whose cone is given from the other side of its apex
  listed_twice            two parts whose solids are listed again for an aspect of their shape,
                          and one product of two named solids
  bead_and_groove         a peg with a bead and a groove, each exactly half a tube round it and
                          with no seam edges: the outer and the inner half have the same edges
  windows_first           a round wall on a closed spline with two windows, neither boundary
                          marked as the outer one and a window listed first
  ball_in_groove          a ball lying in a groove, touching it along an arc both share
  corner_on_peg           a peg with a block's corner touching it along the peg's own seam
  pointed_spline          a quarter cone whose side is a spline face that narrows to a point
  slanted_extrusion       an extruded side whose outline itself runs along the extrusion

For each NAME it writes NAME.step and NAME.vol (and NAME.heal: words each expected healing
line contains; NAME.bounds; NAME.solids; NAME.parts: each solid's name; NAME.colour; NAME.refuse) into the folder given
(default crates/ploceus-kernel/tests/dialects).

    python3 agent-eval/tools/step_dialect_fixtures.py
"""

import math
import os
import sys


def r(x):
    """A STEP real: always with a decimal point."""
    if x == 0:
        return "0."
    s = repr(float(x))
    if "e" in s or "E" in s:
        m, e = s.lower().split("e")
        if "." not in m:
            m += "."
        return m + "E" + ("%+03d" % int(e)).replace("+", "+")
    if "." not in s:
        s += "."
    if s.endswith(".0"):
        s = s[:-1]
    return s


def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def add(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def mul(a, k):
    return (a[0] * k, a[1] * k, a[2] * k)


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def norm(a):
    l = math.sqrt(a[0] ** 2 + a[1] ** 2 + a[2] ** 2)
    return (a[0] / l, a[1] / l, a[2] / l)


class Step:
    """Instances in one exporter's spelling."""

    def __init__(self, style):
        # style: 'sw' (SolidWorks: spaced, 'NONE' names), 'occ' (Open CASCADE / FreeCAD),
        # 'adsk' (Fusion: compact), 'ons' (Onshape: compact, named)
        self.style = style
        self.lines = []
        self.n = 0
        self.cache = {}

    @property
    def nm(self):
        return {"sw": "'NONE'", "occ": "''", "adsk": "''", "ons": "''"}[self.style]

    def add(self, name, *args):
        self.n += 1
        a = ",".join(args)
        if self.style == "sw":
            a = ", ".join(args)
            line = "#%d = %s ( %s ) ;" % (self.n, name, a)
        elif self.style == "occ":
            line = "#%d = %s(%s);" % (self.n, name, a)
        else:
            line = "#%d=%s(%s);" % (self.n, name, a)
        self.lines.append(line)
        return "#%d" % self.n

    def complex(self, parts):
        """A complex instance: [(name, [args])...], in the alphabetical order STEP wants."""
        self.n += 1
        sep = " " if self.style == "sw" else ""
        body = (" " if self.style in ("sw", "occ") else "").join(
            "%s%s(%s%s%s)" % (n, sep, sep, (", " if self.style == "sw" else ",").join(a), sep) for n, a in parts
        )
        self.lines.append("#%d = ( %s );" % (self.n, body) if self.style in ("sw", "occ") else "#%d=(%s);" % (self.n, body))
        return "#%d" % self.n

    def lst(self, xs):
        return "(" + ",".join(xs) + ")"

    # ---- geometry ----

    def pt(self, p):
        k = ("pt", p)
        if k not in self.cache:
            self.cache[k] = self.add("CARTESIAN_POINT", self.nm, "(" + ",".join(r(x) for x in p) + ")")
        return self.cache[k]

    def pt2(self, u, v):
        return self.add("CARTESIAN_POINT", self.nm, "(%s,%s)" % (r(u), r(v)))

    def dir(self, d):
        return self.add("DIRECTION", self.nm, "(" + ",".join(r(x) for x in d) + ")")

    def axis(self, o, z=(0, 0, 1), x=(1, 0, 0)):
        return self.add("AXIS2_PLACEMENT_3D", self.nm, self.pt(o), self.dir(z), self.dir(x))

    def line(self, p, q):
        d = norm(sub(q, p))
        return self.add("LINE", self.nm, self.pt(p), self.add("VECTOR", self.nm, self.dir(d), r(1.0)))

    def circle(self, c, rad, z=(0, 0, 1), x=(1, 0, 0)):
        return self.add("CIRCLE", self.nm, self.axis(c, z, x), r(rad))

    def vertex(self, p):
        k = ("v", p)
        if k not in self.cache:
            self.cache[k] = self.add("VERTEX_POINT", self.nm, self.pt(p))
        return self.cache[k]

    def edge(self, v1, v2, curve, same=True):
        return self.add("EDGE_CURVE", self.nm, v1, v2, curve, ".T." if same else ".F.")

    def oe(self, ec, fwd):
        return self.add("ORIENTED_EDGE", self.nm, "*", "*", ec, ".T." if fwd else ".F.")

    def loop(self, uses):
        return self.add("EDGE_LOOP", self.nm, self.lst([self.oe(e, f) for e, f in uses]))

    def face(self, surf, loops, sense=True):
        """loops: [(uses, outer, orientation)]"""
        bs = []
        for uses, outer, orient in loops:
            l = self.loop(uses)
            bs.append(self.add("FACE_OUTER_BOUND" if outer else "FACE_BOUND", self.nm, l, ".T." if orient else ".F."))
        return self.add("ADVANCED_FACE", self.nm, self.lst(bs), surf, ".T." if sense else ".F.")

    def plane(self, o, z, x):
        return self.add("PLANE", self.nm, self.axis(o, z, x))

    def pcurve_wrap(self, kind, c3, surfs):
        """A 3D curve wrapped as OpenCascade writes it: SURFACE_CURVE or SEAM_CURVE with a
        PCURVE (a 2D line in a DEFINITIONAL_REPRESENTATION) on each surface."""
        pcs = []
        for s in surfs:
            ctx = self.complex([("GEOMETRIC_REPRESENTATION_CONTEXT", ["2"]), ("PARAMETRIC_REPRESENTATION_CONTEXT", []), ("REPRESENTATION_CONTEXT", ["'2D SPACE'", "''"])])
            l2 = self.add("LINE", self.nm, self.pt2(0, 0), self.add("VECTOR", self.nm, self.add("DIRECTION", self.nm, "(1.,0.)"), r(1.0)))
            dr = self.add("DEFINITIONAL_REPRESENTATION", self.nm, self.lst([l2]), ctx)
            pcs.append(self.add("PCURVE", self.nm, s, dr))
        return self.add(kind, self.nm, c3, self.lst(pcs), ".PCURVE_S1.")

    def bspline_curve(self, deg, poles, mults, knots, weights=None, complex_form=False):
        ps = self.lst([self.pt(p) for p in poles])
        ms = "(" + ",".join(str(m) for m in mults) + ")"
        ks = "(" + ",".join(r(k) for k in knots) + ")"
        if weights is None and not complex_form:
            return self.add("B_SPLINE_CURVE_WITH_KNOTS", self.nm, str(deg), ps, ".UNSPECIFIED.", ".F.", ".F.", ms, ks, ".UNSPECIFIED.")
        parts = [
            ("BOUNDED_CURVE", []),
            ("B_SPLINE_CURVE", [str(deg), ps, ".UNSPECIFIED.", ".F.", ".F."]),
            ("B_SPLINE_CURVE_WITH_KNOTS", [ms, ks, ".UNSPECIFIED."]),
            ("CURVE", []),
            ("GEOMETRIC_REPRESENTATION_ITEM", []),
        ]
        if weights is not None:
            parts.append(("RATIONAL_B_SPLINE_CURVE", ["(" + ",".join(r(w) for w in weights) + ")"]))
        parts.append(("REPRESENTATION_ITEM", [self.nm]))
        return self.complex(parts)

    def bspline_surface(self, du, dv, rows, mu, mv, ku, kv, weights=None):
        ps = self.lst([self.lst([self.pt(p) for p in row]) for row in rows])
        f = lambda xs, g: "(" + ",".join(g(x) for x in xs) + ")"
        if weights is None:
            return self.add("B_SPLINE_SURFACE_WITH_KNOTS", self.nm, str(du), str(dv), ps, ".UNSPECIFIED.", ".F.", ".F.", ".F.", f(mu, str), f(mv, str), f(ku, r), f(kv, r), ".UNSPECIFIED.")
        return self.complex([
            ("BOUNDED_SURFACE", []),
            ("B_SPLINE_SURFACE", [str(du), str(dv), ps, ".UNSPECIFIED.", ".F.", ".F.", ".F."]),
            ("B_SPLINE_SURFACE_WITH_KNOTS", [f(mu, str), f(mv, str), f(ku, r), f(kv, r), ".UNSPECIFIED."]),
            ("GEOMETRIC_REPRESENTATION_ITEM", []),
            ("RATIONAL_B_SPLINE_SURFACE", ["(" + ",".join(f(row, r) for row in weights) + ")"]),
            ("REPRESENTATION_ITEM", [self.nm]),
            ("SURFACE", []),
        ])

    # ---- contexts ----

    def units(self, length="mm"):
        s = self.style
        if length == "mm":
            lu = self.complex([("LENGTH_UNIT", []), ("NAMED_UNIT", ["*"]), ("SI_UNIT", [".MILLI.", ".METRE."])])
        elif length == "cm":
            lu = self.complex([("LENGTH_UNIT", []), ("NAMED_UNIT", ["*"]), ("SI_UNIT", [".CENTI.", ".METRE."])])
        elif length == "m":
            lu = self.complex([("LENGTH_UNIT", []), ("NAMED_UNIT", ["*"]), ("SI_UNIT", ["$", ".METRE."])])
        elif length == "in":
            mm = self.complex([("LENGTH_UNIT", []), ("NAMED_UNIT", ["*"]), ("SI_UNIT", [".MILLI.", ".METRE."])])
            mwu = self.add("LENGTH_MEASURE_WITH_UNIT", "LENGTH_MEASURE(25.4)", mm)
            dims = self.add("DIMENSIONAL_EXPONENTS", r(1), r(0), r(0), r(0), r(0), r(0), r(0))
            lu = self.complex([("CONVERSION_BASED_UNIT", ["'INCH'", mwu]), ("LENGTH_UNIT", []), ("NAMED_UNIT", [dims])])
        rad = self.complex([("NAMED_UNIT", ["*"]), ("PLANE_ANGLE_UNIT", []), ("SI_UNIT", ["$", ".RADIAN."])])
        sr = self.complex([("NAMED_UNIT", ["*"]), ("SI_UNIT", ["$", ".STERADIAN."]), ("SOLID_ANGLE_UNIT", [])])
        unc = self.add("UNCERTAINTY_MEASURE_WITH_UNIT", "LENGTH_MEASURE(1.E-05)", lu, "'distance_accuracy_value'", "'confusion accuracy'")
        return self.complex([
            ("GEOMETRIC_REPRESENTATION_CONTEXT", ["3"]),
            ("GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT", [self.lst([unc])]),
            ("GLOBAL_UNIT_ASSIGNED_CONTEXT", [self.lst([lu, rad, sr])]),
            ("REPRESENTATION_CONTEXT", ["'Context #1'", "'3D Context with UNIT and UNCERTAINTY'"]),
        ])

    def product(self, name, app, ap203=False):
        pc = self.add("MECHANICAL_CONTEXT" if ap203 else "PRODUCT_CONTEXT", "'NONE'" if ap203 else "''", app, "'mechanical'")
        p = self.add("PRODUCT", "'%s'" % name, "'%s'" % name, "''", self.lst([pc]))
        if ap203:
            pdf = self.add("PRODUCT_DEFINITION_FORMATION_WITH_SPECIFIED_SOURCE", "'ANY'", "''", p, ".NOT_KNOWN.")
            pdc = self.add("DESIGN_CONTEXT", "'detailed design'", app, "'design'")
        else:
            pdf = self.add("PRODUCT_DEFINITION_FORMATION", "''", "''", p)
            pdc = self.add("PRODUCT_DEFINITION_CONTEXT", "'part definition'", app, "'design'")
        pd = self.add("PRODUCT_DEFINITION", "'design'", "''", pdf, pdc)
        pds = self.add("PRODUCT_DEFINITION_SHAPE", "''", "''", pd)
        return pd, pds

    def colour(self, item, rgb, over_riding=False):
        c = self.add("COLOUR_RGB", "''", r(rgb[0]), r(rgb[1]), r(rgb[2]))
        fasc = self.add("FILL_AREA_STYLE_COLOUR", "''", c)
        fas = self.add("FILL_AREA_STYLE", "''", self.lst([fasc]))
        ssfa = self.add("SURFACE_STYLE_FILL_AREA", fas)
        sss = self.add("SURFACE_SIDE_STYLE", "''", self.lst([ssfa]))
        ssu = self.add("SURFACE_STYLE_USAGE", ".BOTH.", sss)
        # A curve style too, as exporters write: its colour is not the part's.
        black = self.add("DRAUGHTING_PRE_DEFINED_COLOUR", "'black'")
        cs = self.add("CURVE_STYLE", "''", self.add("DRAUGHTING_PRE_DEFINED_CURVE_FONT", "'continuous'"), "POSITIVE_LENGTH_MEASURE(0.1)", black)
        psa = self.add("PRESENTATION_STYLE_ASSIGNMENT", self.lst([cs, ssu]))
        return self.add("STYLED_ITEM", "'color'", self.lst([psa]), item)

    def text(self, header):
        return "ISO-10303-21;\nHEADER;\n" + header + "ENDSEC;\nDATA;\n" + "\n".join(self.lines) + "\nENDSEC;\nEND-ISO-10303-21;\n"


HEADERS = {
    "sw214": "FILE_DESCRIPTION (( 'STEP AP214' ),\n    '1' );\nFILE_NAME ('%s.STEP',\n    '2024-03-11T10:22:31',\n    ( '' ),\n    ( '' ),\n    'SwSTEP 2.0',\n    'SolidWorks 2023',\n    '' );\nFILE_SCHEMA (( 'AUTOMOTIVE_DESIGN' ));\n",
    "sw203": "FILE_DESCRIPTION (( 'STEP AP203' ),\n    '1' );\nFILE_NAME ('%s.STEP',\n    '2024-03-11T10:25:02',\n    ( '' ),\n    ( '' ),\n    'SwSTEP 2.0',\n    'SolidWorks 2023',\n    '' );\nFILE_SCHEMA (( 'CONFIG_CONTROL_DESIGN' ));\n",
    "adsk": "FILE_DESCRIPTION(('ST-DEVELOPER v20'),'2;1');\nFILE_NAME('%s','2024-05-02T09:14:55',('Author'),(''),'ST-DEVELOPER v20','Autodesk Translation Framework v12.10.0.0','');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN {1 0 10303 214 3 1 1 1}'));\n",
    "ons": "FILE_DESCRIPTION(('Onshape converted STEP file','CAx-IF Rec.Pracs.---Representation and Presentation of Product Manufacturing Information (PMI)---4.0---2014-10-13'),'2;1');\nFILE_NAME('%s.step','2024-06-20T15:01:44',('Onshape'),('Onshape'),'Onshape STEP translator','Onshape','');\nFILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF { 1 0 10303 442 1 1 4 }'));\n",
    "occ": "FILE_DESCRIPTION(('FreeCAD Model'),'2;1');\nFILE_NAME('%s','2024-02-02T12:00:00',('Author'),(\n    ''),'Open CASCADE STEP processor 7.6','FreeCAD','Unknown');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));\n",
}


def app_context(s, ap="214"):
    if ap == "203":
        a = s.add("APPLICATION_CONTEXT", "'configuration controlled 3d designs of mechanical parts and assemblies'")
        s.add("APPLICATION_PROTOCOL_DEFINITION", "'international standard'", "'config_control_design'", "1994", a)
    elif ap == "242":
        a = s.add("APPLICATION_CONTEXT", "'managed model based 3d engineering'")
        s.add("APPLICATION_PROTOCOL_DEFINITION", "'international standard'", "'ap242_managed_model_based_3d_engineering'", "2014", a)
    else:
        a = s.add("APPLICATION_CONTEXT", "'core data for automotive mechanical design processes'")
        s.add("APPLICATION_PROTOCOL_DEFINITION", "'international standard'", "'automotive_design'", "2000", a)
    return a


# ---------------------------------------------------------------------------------------
# Solids


def prism(s, outer, h, holes=(), z0=0.0, wrap=False, sides=None, top=None, sense_flags=None):
    """A prism over a profile (counter-clockwise from above): outer is a list of segments
    ('line', P, Q) or ('bez', [poles]) (the side an extrusion) or one ('circle', c, r); holes are
    circles (c, r). Returns the faces. `sides`/`top` may give surfaces in place of the plain ones
    (functions of the default arguments)."""
    zt = z0 + h
    faces = []
    bottom_uses, top_uses = [], []
    surfs_for_wrap = {}

    def P(p, z):
        return (p[0], p[1], z)

    if outer[0][0] == "circle":
        _, c, rad = outer[0]
        pb, pt_ = P((c[0] + rad, c[1]), z0), P((c[0] + rad, c[1]), zt)
        vb, vt = s.vertex(pb), s.vertex(pt_)
        cyl = s.add("CYLINDRICAL_SURFACE", s.nm, s.axis(P(c, z0)), r(rad))
        pb_pl = s.plane(P(c, z0), (0, 0, 1), (1, 0, 0))
        pt_pl = s.plane(P(c, zt), (0, 0, 1), (1, 0, 0))
        cb = s.circle(P(c, z0), rad)
        ct = s.circle(P(c, zt), rad)
        sl = s.line(pb, pt_)
        if wrap:
            cb = s.pcurve_wrap("SURFACE_CURVE", cb, [pb_pl, cyl])
            ct = s.pcurve_wrap("SURFACE_CURVE", ct, [pt_pl, cyl])
            sl = s.pcurve_wrap("SEAM_CURVE", sl, [cyl, cyl])
        eb, et, es = s.edge(vb, vb, cb), s.edge(vt, vt, ct), s.edge(vb, vt, sl)
        faces.append(s.face(cyl, [([(eb, True), (es, True), (et, False), (es, False)], True, True)]))
        bottom_uses, top_uses = [(eb, False)], [(et, True)]
        bottom_pl, top_pl = pb_pl, pt_pl
        bottom_sense = False
    else:
        pts = []
        for seg in outer:
            pts.append(seg[1] if seg[0] == "line" else seg[1][0])
        vb = [s.vertex(P(p, z0)) for p in pts]
        vt = [s.vertex(P(p, zt)) for p in pts]
        n = len(outer)
        verts_edges = [s.edge(vb[k], vt[k], s.line(P(pts[k], z0), P(pts[k], zt))) for k in range(n)]
        for k, seg in enumerate(outer):
            q = pts[(k + 1) % n]
            if seg[0] == "line":
                eb = s.edge(vb[k], vb[(k + 1) % n], s.line(P(pts[k], z0), P(q, z0)))
                et = s.edge(vt[k], vt[(k + 1) % n], s.line(P(pts[k], zt), P(q, zt)))
                d = norm(sub(P(q, 0), P(pts[k], 0)))
                out = cross(d, (0, 0, 1))
                surf = s.plane(P(pts[k], z0), out, d)
            else:
                poles = seg[1]
                deg = len(poles) - 1
                mults, knots = [deg + 1, deg + 1], [0.0, 1.0]
                eb = s.edge(vb[k], vb[(k + 1) % n], s.bspline_curve(deg, [P(p, z0) for p in poles], mults, knots))
                et = s.edge(vt[k], vt[(k + 1) % n], s.bspline_curve(deg, [P(p, zt) for p in poles], mults, knots))
                if seg[2] == "extrusion":
                    rise = seg[3] if len(seg) > 3 else 0.0
                    base = s.bspline_curve(deg, [P(p, z0 + rise * p[0]) for p in poles], mults, knots)
                    surf = s.add("SURFACE_OF_LINEAR_EXTRUSION", s.nm, base, s.add("VECTOR", s.nm, s.dir((0, 0, 1)), r(h)))
                else:
                    surf = s.bspline_surface(deg, 1, [[P(p, z0), P(p, zt)] for p in poles], [deg + 1, deg + 1], [2, 2], [0.0, 1.0], [0.0, 1.0])
            if sides and k in sides:
                surf = sides[k](s)
            sense = True if not sense_flags else sense_flags.get(k, True)
            faces.append(s.face(surf, [([(eb, True), (verts_edges[(k + 1) % n], True), (et, False), (verts_edges[k], False)], True, True)], sense))
            bottom_uses.append((eb, False))
            top_uses.append((et, True))
        bottom_uses.reverse()
        bottom_pl = s.plane(P(pts[0], z0), (0, 0, -1), (1, 0, 0))
        top_pl = s.plane(P(pts[0], zt), (0, 0, 1), (1, 0, 0))
        bottom_sense = True
    bottom_loops = [(bottom_uses, True, True)]
    top_loops = [(top_uses, True, True)]
    for k, (c, rad) in enumerate(holes):
        pb, pt_ = P((c[0] + rad, c[1]), z0), P((c[0] + rad, c[1]), zt)
        vb_, vt_ = s.vertex(pb), s.vertex(pt_)
        cyl = s.add("CYLINDRICAL_SURFACE", s.nm, s.axis(P(c, z0)), r(rad))
        if sides and ("hole", k) in sides:
            cyl = sides[("hole", k)](s)
        cb, ct, sl = s.circle(P(c, z0), rad), s.circle(P(c, zt), rad), s.line(pb, pt_)
        if wrap:
            cb = s.pcurve_wrap("SURFACE_CURVE", cb, [bottom_pl, cyl])
            ct = s.pcurve_wrap("SURFACE_CURVE", ct, [top_pl, cyl])
            sl = s.pcurve_wrap("SEAM_CURVE", sl, [cyl, cyl])
        eb, et, es = s.edge(vb_, vb_, cb), s.edge(vt_, vt_, ct), s.edge(vb_, vt_, sl)
        faces.append(s.face(cyl, [([(es, True), (et, True), (es, False), (eb, False)], True, True)], False))
        bottom_loops.append(([(eb, True)], False, True))
        top_loops.append(([(et, False)], False, True))
    if top:
        top_pl = top(s)
    faces.append(s.face(bottom_pl, bottom_loops, bottom_sense) if bottom_sense else s.face(bottom_pl, bottom_loops, False))
    faces.append(s.face(top_pl, top_loops, True))
    return faces


def box_faces(s, lo, hi, flip=False):
    """An axis-aligned box as a polyhedron (or turned inside out)."""
    (x0, y0, z0), (x1, y1, z1) = lo, hi
    outer = [("line", (x0, y0), (x1, y0)), ("line", (x1, y0), (x1, y1)), ("line", (x1, y1), (x0, y1)), ("line", (x0, y1), (x0, y0))]
    return prism(s, outer, z1 - z0, z0=z0)


def brep_shape(s, ctx, items, kind="ADVANCED_BREP_SHAPE_REPRESENTATION"):
    ax = s.axis((0, 0, 0))
    return s.add(kind, "''", s.lst([ax] + items), ctx)


def single_part(style, header_key, ap, name, length, build, colour=None, kind="ADVANCED_BREP_SHAPE_REPRESENTATION"):
    s = Step(style)
    app = app_context(s, ap)
    pd, pds = s.product(name, app, ap203=(ap == "203"))
    ctx = s.units(length)
    items = build(s)
    rep = brep_shape(s, ctx, items, kind)
    s.add("SHAPE_DEFINITION_REPRESENTATION", pds, rep)
    if colour:
        si = s.colour(items[0], colour)
        s.add("MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION", "''", s.lst([si]), ctx)
    return s.text(HEADERS[header_key] % name)


# ---- rational circles ----


def arc_quarter(c, rad, a0, z):
    """A 90-degree arc as a rational quadratic Bezier: poles and weights."""
    w = math.sqrt(0.5)
    p0 = (c[0] + rad * math.cos(a0), c[1] + rad * math.sin(a0), z)
    p2 = (c[0] + rad * math.cos(a0 + math.pi / 2), c[1] + rad * math.sin(a0 + math.pi / 2), z)
    k = rad / math.cos(math.pi / 4)
    p1 = (c[0] + k * math.cos(a0 + math.pi / 4), c[1] + k * math.sin(a0 + math.pi / 4), z)
    return [p0, p1, p2], [1.0, w, 1.0]


def elevate(poles, weights, to):
    """A rational Bezier raised to degree `to` (exact, in homogeneous coordinates)."""
    hw = [(p[0] * w, p[1] * w, p[2] * w, w) for p, w in zip(poles, weights)]
    while len(hw) - 1 < to:
        n = len(hw) - 1
        out = [hw[0]]
        for i in range(1, n + 1):
            a = i / (n + 1)
            out.append(tuple(a * hw[i - 1][d] + (1 - a) * hw[i][d] for d in range(4)))
        out.append(hw[n])
        hw = out
    return [(h[0] / h[3], h[1] / h[3], h[2] / h[3]) for h in hw], [h[3] for h in hw]


def half_circle(c, rad, a0, z, deg):
    """A half circle (two quarters) as one rational B-spline of degree `deg`: poles, weights,
    multiplicities and knots."""
    p1, w1 = elevate(*arc_quarter(c, rad, a0, z), deg)
    p2, w2 = elevate(*arc_quarter(c, rad, a0 + math.pi / 2, z), deg)
    return p1 + p2[1:], w1 + w2[1:], [deg + 1, deg, deg + 1], [0.0, 0.5, 1.0]


def spline_cylinder(s, c, rad, h, deg):
    """A cylinder whose side is two rational B-spline half faces of degree `deg` round it,
    with rational B-spline edges."""
    va, vb = s.vertex((c[0] + rad, c[1], 0.0)), s.vertex((c[0] - rad, c[1], 0.0))
    ta, tb = s.vertex((c[0] + rad, c[1], h)), s.vertex((c[0] - rad, c[1], h))
    ln_a = s.edge(va, ta, s.line((c[0] + rad, c[1], 0.0), (c[0] + rad, c[1], h)))
    ln_b = s.edge(vb, tb, s.line((c[0] - rad, c[1], 0.0), (c[0] - rad, c[1], h)))
    faces, bots, tops = [], [], []
    for a0, (v0, v1, t0, t1, l0, l1) in [(0.0, (va, vb, ta, tb, ln_a, ln_b)), (math.pi, (vb, va, tb, ta, ln_b, ln_a))]:
        pb, wb, m, k = half_circle(c, rad, a0, 0.0, deg)
        pt_, wt, _, _ = half_circle(c, rad, a0, h, deg)
        eb = s.edge(v0, v1, s.bspline_curve(deg, pb, m, k, wb))
        et = s.edge(t0, t1, s.bspline_curve(deg, pt_, m, k, wt))
        surf = s.bspline_surface(deg, 1, [[p, q] for p, q in zip(pb, pt_)], m, [2, 2], k, [0.0, 1.0], [[w, w] for w in wb])
        faces.append(s.face(surf, [([(eb, True), (l1, True), (et, False), (l0, False)], True, True)]))
        bots.append(eb)
        tops.append(et)
    # Bottom written on a plane facing up, the face against it (sense .F.).
    faces.append(s.face(s.plane((c[0], c[1], 0.0), (0, 0, 1), (1, 0, 0)), [([(bots[1], False), (bots[0], False)], True, True)], False))
    faces.append(s.face(s.plane((c[0], c[1], h), (0, 0, 1), (1, 0, 0)), [([(tops[0], True), (tops[1], True)], True, True)]))
    return faces


def msb(s, faces):
    return s.add("MANIFOLD_SOLID_BREP", s.nm, s.add("CLOSED_SHELL", s.nm, s.lst(faces)))


# ---------------------------------------------------------------------------------------
# The fixtures

OUT = {}


def fixture(name, text, vol=None, **extra):
    OUT[name] = (text, vol, extra)


def main():
    # SolidWorks, AP214, inches: a 2 x 1 x 0.5 inch plate with a 1/4 inch hole, coloured.
    def plate(s):
        outer = [("line", (0, 0), (2, 0)), ("line", (2, 0), (2, 1)), ("line", (2, 1), (0, 1)), ("line", (0, 1), (0, 0))]
        return [msb(s, prism(s, outer, 0.5, holes=[((1.0, 0.5), 0.125)]))]

    fixture("solidworks_block_inch", single_part("sw", "sw214", "214", "block", "in", plate, colour=(0.792, 0.820, 0.933)),
            (2 * 1 * 0.5 - math.pi * 0.125 ** 2 * 0.5) * 25.4 ** 3, colour="0.792 0.82 0.933", bounds="0 0 0 50.8 25.4 12.7")

    # SolidWorks, AP203: a cylinder with complex rational B-spline faces and edges.
    fixture("solidworks_rational", single_part("sw", "sw203", "203", "can", "mm", lambda s: [msb(s, spline_cylinder(s, (0.0, 0.0), 10.0, 20.0, 2))]),
            math.pi * 100 * 20, bounds="-10 -10 0 10 10 20")

    # Fusion 360, centimetres: a spline outline extruded (SURFACE_OF_LINEAR_EXTRUSION). The
    # spline's poles are evenly spaced in x and average y = 1 cm, so the outline is 3 x 1 cm.
    def extrusion(s):
        outer = [("line", (0, 0), (3, 0)), ("line", (3, 0), (3, 1)), ("bez", [(3, 1), (2, 1.4), (1, 0.6), (0, 1)], "extrusion"), ("line", (0, 1), (0, 0))]
        return [msb(s, prism(s, outer, 1.2))]

    fixture("fusion_extrusion_cm", single_part("adsk", "adsk", "214", "Body1", "cm", extrusion), 3600.0)

    # Fusion 360: a closed body written as a surface model of open shells.
    def surface_model(s):
        faces = box_faces(s, (0, 0, 0), (12, 8, 5))
        return [s.add("SHELL_BASED_SURFACE_MODEL", s.nm, s.lst([s.add("OPEN_SHELL", s.nm, s.lst(faces))]))]

    fixture("fusion_surface_model", single_part("adsk", "adsk", "214", "Body2", "mm", surface_model, kind="MANIFOLD_SURFACE_SHAPE_REPRESENTATION"),
            480.0, heal="surface model")

    def open_surface(s):
        faces = box_faces(s, (0, 0, 0), (12, 8, 5))[:-1]
        return [s.add("SHELL_BASED_SURFACE_MODEL", s.nm, s.lst([s.add("OPEN_SHELL", s.nm, s.lst(faces))]))]

    fixture("fusion_open_surface", single_part("adsk", "adsk", "214", "Surface1", "mm", open_surface, kind="MANIFOLD_SURFACE_SHAPE_REPRESENTATION"),
            refuse="only surfaces")

    # Onshape, AP242, metres: an assembly of two placed blocks and a sub-assembly holding a pin.
    fixture("onshape_assembly_m", onshape_assembly(), 2 * 0.010 * 0.006 * 0.004 * 1e9 + math.pi * 1.5 ** 2 * 12, solids="3", parts="Block|Block|Pin", bounds="-21.5 -1.5 0 30 15 14")

    # FreeCAD (Open CASCADE): a 30 mm cube with a 10 mm cubic void, faces coloured.
    def void(s):
        outer = s.add("CLOSED_SHELL", s.nm, s.lst(box_faces(s, (0, 0, 0), (30, 30, 30))))
        inner = s.add("CLOSED_SHELL", s.nm, s.lst(box_faces(s, (10, 10, 10), (20, 20, 20))))
        oriented = s.add("ORIENTED_CLOSED_SHELL", s.nm, "*", inner, ".F.")
        return [s.add("BREP_WITH_VOIDS", s.nm, outer, s.lst([oriented]))]

    def void_doc():
        s = Step("occ")
        app = app_context(s)
        pd, pds = s.product("Cube001", app)
        ctx = s.units("mm")
        items = void(s)
        rep = brep_shape(s, ctx, items)
        s.add("SHAPE_DEFINITION_REPRESENTATION", pds, rep)
        # Colours on faces of the outer shell, as Open CASCADE writes them.
        shell = [l for l in s.lines if "CLOSED_SHELL(''" in l][0]
        face_ids = shell.split("(", 2)[2].rstrip(");").split(",")
        sis = [s.colour(f.strip(), (0.8, 0.2, 0.2)) for f in face_ids[:4]]
        s.add("MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION", "''", s.lst(sis), ctx)
        return s.text(HEADERS["occ"] % "Cube001")

    fixture("freecad_void", void_doc(), 27000.0 - 1000.0, colour="0.8 0.2 0.2")

    # FreeCAD: a round-ended cylinder: a turned side (SURFACE_OF_REVOLUTION of a line), a hemispherical cap
    # over its pole bounded by a seam, and a degenerate edge at the pole.
    fixture("freecad_dome", single_part("occ", "occ", "214", "Revolution", "mm", dome), math.pi * 25 * 10 + 2 / 3 * math.pi * 125, heal="split|no length")

    # A ball of radius 10 cut by the plane z = -6: more than half a ball, over a pole.
    fixture("sphere_cut", single_part("sw", "sw214", "214", "ball", "mm", sphere_cut), math.pi * (4000 / 3 - 16 * 26 / 3), heal="split")

    # Offset surfaces.
    def offsets(s):
        outer = [("line", (0, 0), (20, 0)), ("line", (20, 0), (20, 20)), ("line", (20, 20), (0, 20)), ("line", (0, 20), (0, 0))]

        def offset_top(s):
            base = s.plane((0, 0, 8), (0, 0, 1), (1, 0, 0))
            return s.add("OFFSET_SURFACE", s.nm, base, r(2.0), ".F.")

        def offset_hole(s):
            base = s.add("CYLINDRICAL_SURFACE", s.nm, s.axis((10, 10, 0)), r(3.0))
            return s.add("OFFSET_SURFACE", s.nm, base, r(1.0), ".F.")

        def offset_side(s):
            # A bilinear B-spline patch on y = 1, normal -y, offset by 1 to y = 0.
            rows = [[(-5, 1, -5), (-5, 1, 15)], [(25, 1, -5), (25, 1, 15)]]
            base = s.bspline_surface(1, 1, rows, [2, 2], [2, 2], [0.0, 1.0], [0.0, 1.0])
            return s.add("OFFSET_SURFACE", s.nm, base, r(1.0), ".F.")

        return [msb(s, prism(s, outer, 10.0, holes=[((10, 10), 4.0)], sides={0: offset_side, ("hole", 0): offset_hole}, top=offset_top))]

    fixture("offset_faces", single_part("occ", "occ", "214", "offsets", "mm", offsets), 20 * 20 * 10 - math.pi * 16 * 10, heal="offset")

    # Degree 9: a rational cylinder (exactly a circle raised in degree) and a polynomial side.
    fixture("degree9_cylinder", single_part("ons", "ons", "242", "can9", "mm", lambda s: [msb(s, spline_cylinder(s, (0.0, 0.0), 8.0, 15.0, 9))]),
            math.pi * 64 * 15, heal="refitted")

    def prism9(s):
        ys = [10, 13, 7, 12, 8, 11, 9, 12, 8, 10]
        m = sum(ys) / len(ys)
        ys = [y - m + 10 for y in ys]
        poles = [(30 - 30 * i / 9, ys[i]) for i in range(10)]
        outer = [("line", (0, 0), (30, 0)), ("line", (30, 0), (30, ys[0])), ("bez", poles, "spline"), ("line", (0, ys[-1]), (0, 0))]
        return [msb(s, prism(s, outer, 6.0))]

    # The side's area: 30 x the mean of the poles' heights (a Bezier with evenly spaced x).
    fixture("degree9_prism", single_part("ons", "ons", "242", "prism9", "mm", prism9), 30 * 10 * 6.0, heal="refitted")

    # An entity Ploceus does not read (a face on a CURVE_BOUNDED_SURFACE): refused by name.
    def unsupported(s):
        outer = [("line", (0, 0), (10, 0)), ("line", (10, 0), (10, 10)), ("line", (10, 10), (0, 10)), ("line", (0, 10), (0, 0))]
        return [msb(s, prism(s, outer, 4.0, top=lambda s: s.add("CURVE_BOUNDED_SURFACE", s.nm, s.plane((0, 0, 4), (0, 0, 1), (1, 0, 0)), "()", ".F.")))]

    fixture("unsupported_surface", single_part("sw", "sw214", "214", "odd", "mm", unsupported), refuse="CURVE_BOUNDED_SURFACE")

    # Healing.
    fixture("heal_box", heal_box(), 20 * 10 * 5, heal="joined|turned over|boundar|tolerance")
    fixture("inside_out", inside_out(), 12 * 8 * 5, heal="inside out")

    # Which side of its boundary a spherical face is on, and cones given past their apex.
    R, rc, L = 15.875, 6.0, 30.0
    d = math.sqrt(R * R - rc * rc)
    cap = math.pi * (R - d) ** 2 * (2 * R + d) / 3
    peg = math.pi * rc * rc * L
    fixture("ball_boss", single_part("sw", "sw214", "214", "knob", "mm", lambda s: ball_on_peg(s, R, rc, L, True)), peg + 4 / 3 * math.pi * R ** 3 - cap,
            heal="split into", bounds="0 -15.875 -15.875 %r 15.875 15.875" % (L + d + R))
    fixture("ball_boss_flag", single_part("sw", "sw214", "214", "knob", "mm", lambda s: ball_on_peg(s, R, rc, L, False)), peg + cap, heal="wound against")
    fixture("far_cone", single_part("occ", "occ", "214", "funnel", "mm", far_cone), math.pi * 8.0 / 3 * (3 * 3 + 3 * 7 + 7 * 7))
    fixture("listed_twice", listed_twice(), 10 * 6 * 4 + math.pi * 1.5 ** 2 * 12 + 2 * 3 * 5 + 5 * 3 * 2, solids="4", parts="Plate|Pin|Lid|Base")

    # Round faces with no seam, surfaces that touch, and surfaces given from an odd place.
    half = math.pi * 1.5 ** 2 / 2
    tube = lambda side: 2 * math.pi * (6 + side * 4 * 1.5 / (3 * math.pi)) * half
    fixture("bead_and_groove", single_part("ons", "ons", "242", "peg", "mm", bead_and_groove), math.pi * 36 * 12 + tube(1) - tube(-1), heal="without a seam edge")
    fixture("windows_first", single_part("occ", "occ", "214", "drum", "mm", windows_first), math.radians(300) / 2 * 100 * 8 - 2 * math.radians(30) / 2 * (100 - 49) * 4)
    fixture("ball_in_groove", single_part("ons", "ons", "242", "race", "mm", ball_in_groove), math.pi * 36 * 12 - tube(-1) + 4 / 3 * math.pi * 1.5 ** 3, heal="only touch there|without a seam edge")
    fixture("corner_on_peg", single_part("occ", "occ", "214", "touching", "mm", corner_on_peg), math.pi * 9 * 5 + 12 * 5, heal="only touch there")
    fixture("pointed_spline", single_part("ons", "ons", "242", "wedge", "mm", pointed_spline), math.pi * 6 ** 2 * 9 / 12)
    slanted = [("line", (0, 0), (3, 0)), ("line", (3, 0), (3, 1)), ("bez", [(3, 1), (2, 1.4), (1, 0.6), (0, 1)], "extrusion", 4.0), ("line", (0, 1), (0, 0))]
    fixture("slanted_extrusion", single_part("adsk", "adsk", "214", "Body3", "mm", lambda s: [msb(s, prism(s, slanted, 6.0))]), 18.0)

    out = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "../../crates/ploceus-kernel/tests/dialects")
    os.makedirs(out, exist_ok=True)
    for name, (text, vol, extra) in OUT.items():
        with open(os.path.join(out, name + ".step"), "w") as f:
            f.write(text)
        if vol is not None:
            with open(os.path.join(out, name + ".vol"), "w") as f:
                f.write(repr(vol) + "\n")
        for k, v in extra.items():
            with open(os.path.join(out, name + "." + k), "w") as f:
                f.write(v + "\n")
    print("wrote %d fixtures to %s" % (len(OUT), out))


def ball_on_peg(s, R, rc, L, big):
    """A peg along x with a sphere across its end: most of a ball beyond it (its poles are on
    z, so both are inside the face), or the small cap, written with its flag the wrong way."""
    d = math.sqrt(R * R - rc * rc)
    x, z = (1, 0, 0), (0, 0, 1)
    v0, v1 = s.vertex((0.0, 0.0, rc)), s.vertex((L, 0.0, rc))
    e0, e1 = s.edge(v0, v0, s.circle((0, 0, 0), rc, x, z)), s.edge(v1, v1, s.circle((L, 0, 0), rc, x, z))
    es = s.edge(v0, v1, s.line((0.0, 0.0, rc), (L, 0.0, rc)))
    sph = s.add("SPHERICAL_SURFACE", s.nm, s.axis((L + d if big else L - d, 0, 0)), r(R))
    return [msb(s, [
        s.face(s.add("CYLINDRICAL_SURFACE", s.nm, s.axis((0, 0, 0), x, z), r(rc)), [([(e0, True), (es, True), (e1, False), (es, False)], True, True)]),
        s.face(s.plane((0, 0, 0), (-1, 0, 0), z), [([(e0, False)], True, True)]),
        s.face(sph, [([(e1, True)], True, True)], sense=big),
    ])]


def far_cone(s):
    """Radius 3 at the bottom and 7 at z = 8, its cone set up at z = -16 where the same cone,
    past its apex at z = -6, has radius 5 again (its own axis pointing down)."""
    p0, p1 = (3.0, 0.0, 0.0), (7.0, 0.0, 8.0)
    v0, v1 = s.vertex(p0), s.vertex(p1)
    e0, e1 = s.edge(v0, v0, s.circle((0, 0, 0), 3.0)), s.edge(v1, v1, s.circle((0, 0, 8), 7.0))
    es = s.edge(v0, v1, s.line(p0, p1))
    cone = s.add("CONICAL_SURFACE", s.nm, s.axis((0, 0, -16), (0, 0, -1), (1, 0, 0)), r(5.0), r(math.atan(0.5)))
    return [msb(s, [
        s.face(cone, [([(e0, True), (es, True), (e1, False), (es, False)], True, True)]),
        s.face(s.plane((0, 0, 0), (0, 0, -1), (1, 0, 0)), [([(e0, False)], True, True)]),
        s.face(s.plane((0, 0, 8), (0, 0, 1), (1, 0, 0)), [([(e1, True)], True, True)]),
    ])]


def disc(s, z, up, uses):
    return s.face(s.plane((0, 0, z), (0, 0, 1 if up else -1), (1, 0, 0)), [(uses, True, True)])


def bead_and_groove(s):
    """A peg of radius 6, 12 high: a bead (radius 1.5) round it at z = 3.5, a groove at z = 8."""
    def ring(z):
        v = s.vertex((6.0, 0.0, z))
        return s.edge(v, v, s.circle((0, 0, z), 6.0))
    zs = [0.0, 2.0, 5.0, 6.5, 9.5, 12.0]
    es = [ring(z) for z in zs]
    cyl = lambda: s.add("CYLINDRICAL_SURFACE", s.nm, s.axis((0, 0, 0)), r(6.0))
    tor = lambda z: s.add("TOROIDAL_SURFACE", s.nm, s.axis((0, 0, z)), r(6.0), r(1.5))
    sides = [(cyl(), True), (tor(3.5), True), (cyl(), True), (tor(8.0), False), (cyl(), True)]
    faces = [s.face(surf, [([(es[k], True)], False, True), ([(es[k + 1], False)], False, True)], sense) for k, (surf, sense) in enumerate(sides)]
    return [msb(s, faces + [disc(s, 0.0, False, [(es[0], False)]), disc(s, 12.0, True, [(es[-1], True)])])]


def windows_first(s):
    """A drum of radius 10, 8 high, a sixth of it cut away opposite where its spline side starts,
    with a pocket to radius 7 near one end of the side and another past the start of the spline."""
    at = lambda rad, q, z: (rad * math.cos(q), rad * math.sin(q), z)
    w = math.sqrt(0.5)
    ring = [at(10.0 / (w if k % 2 else 1.0), k * math.pi / 4, 0.0)[:2] for k in range(8)]
    ring.append(ring[0])
    side = s.bspline_surface(2, 1, [[(x, y, 0.0), (x, y, 8.0)] for x, y in ring], [3, 2, 2, 2, 3], [2, 2], [0.0, 1.0, 2.0, 3.0, 4.0], [0.0, 1.0], [[w if k % 2 else 1.0] * 2 for k in range(9)])
    ln = lambda p, q: s.edge(s.vertex(p), s.vertex(q), s.line(p, q))
    arc = lambda rad, a, b, z: s.edge(s.vertex(at(rad, a, z)), s.vertex(at(rad, b, z)), s.circle((0, 0, z), rad))
    one = lambda uses: [(uses, True, True)]
    faces, windows = [], []
    for mid in (-130, 60):
        a, b = math.radians(mid - 15), math.radians(mid + 15)
        z0, z1 = 2.0, 6.0
        out0, out1, in0, in1 = arc(10.0, a, b, z0), arc(10.0, a, b, z1), arc(7.0, a, b, z0), arc(7.0, a, b, z1)
        up = {(rad, q): ln(at(rad, q, z0), at(rad, q, z1)) for rad in (7.0, 10.0) for q in (a, b)}
        go = {(q, z): ln(at(7.0, q, z), at(10.0, q, z)) for q in (a, b) for z in (z0, z1)}
        windows.append(([(up[10.0, a], True), (out1, True), (up[10.0, b], False), (out0, False)], False, True))
        faces += [
            s.face(s.add("CYLINDRICAL_SURFACE", s.nm, s.axis((0, 0, 0)), r(7.0)), one([(in0, True), (up[7.0, b], True), (in1, False), (up[7.0, a], False)])),
            s.face(s.plane((0, 0, z0), (0, 0, 1), (1, 0, 0)), one([(out0, True), (go[b, z0], False), (in0, False), (go[a, z0], True)])),
            s.face(s.plane((0, 0, z1), (0, 0, -1), (1, 0, 0)), one([(out1, False), (go[a, z1], False), (in1, True), (go[b, z1], True)])),
            s.face(s.plane((0, 0, 0), (-math.sin(a), math.cos(a), 0), (0, 0, 1)), one([(up[10.0, a], False), (go[a, z0], False), (up[7.0, a], True), (go[a, z1], True)])),
            s.face(s.plane((0, 0, 0), (math.sin(b), -math.cos(b), 0), (0, 0, 1)), one([(up[10.0, b], True), (go[b, z1], False), (up[7.0, b], False), (go[b, z0], True)])),
        ]
    a, b = math.radians(-150), math.radians(150)
    bot, top = arc(10.0, a, b, 0.0), arc(10.0, a, b, 8.0)
    pa, pb = ln(at(10.0, a, 0.0), at(10.0, a, 8.0)), ln(at(10.0, b, 0.0), at(10.0, b, 8.0))
    mid = ln((0.0, 0.0, 0.0), (0.0, 0.0, 8.0))
    rim = {(q, z): ln((0.0, 0.0, z), at(10.0, q, z)) for q in (a, b) for z in (0.0, 8.0)}
    faces += [
        s.face(side, windows + [([(bot, True), (pb, True), (top, False), (pa, False)], False, True)]),
        s.face(s.plane((0, 0, 8), (0, 0, 1), (1, 0, 0)), one([(top, True), (rim[b, 8.0], False), (rim[a, 8.0], True)])),
        s.face(s.plane((0, 0, 0), (0, 0, -1), (1, 0, 0)), one([(bot, False), (rim[a, 0.0], False), (rim[b, 0.0], True)])),
        s.face(s.plane((0, 0, 0), (math.sin(a), -math.cos(a), 0), (0, 0, 1)), one([(rim[a, 0.0], True), (pa, True), (rim[a, 8.0], False), (mid, False)])),
        s.face(s.plane((0, 0, 0), (-math.sin(b), math.cos(b), 0), (0, 0, 1)), one([(rim[b, 0.0], False), (mid, True), (rim[b, 8.0], True), (pb, False)])),
    ]
    return [msb(s, faces)]


def pointed_spline(s):
    """A quarter of a cone, radius 6 and 9 high, its side a rational spline face whose far row
    of poles is all the tip."""
    w = math.sqrt(0.5)
    tip, mid, a, b = (0.0, 0.0, 9.0), (0.0, 0.0, 0.0), (6.0, 0.0, 0.0), (0.0, 6.0, 0.0)
    arc = [a, (6.0, 6.0, 0.0), b]
    side = s.bspline_surface(2, 1, [[p, tip] for p in arc], [3, 3], [2, 2], [0.0, 1.0], [0.0, 1.0], [[1.0] * 2, [w] * 2, [1.0] * 2])
    ln = lambda p, q: s.edge(s.vertex(p), s.vertex(q), s.line(p, q))
    rim = s.edge(s.vertex(a), s.vertex(b), s.circle(mid, 6.0))
    up, ma, mb, at, bt = ln(mid, tip), ln(mid, a), ln(mid, b), ln(a, tip), ln(b, tip)
    one = lambda uses: [(uses, True, True)]
    return [msb(s, [
        s.face(side, one([(rim, True), (bt, True), (at, False)])),
        s.face(s.plane(mid, (0, 0, -1), (1, 0, 0)), one([(mb, True), (rim, False), (ma, False)])),
        s.face(s.plane(mid, (0, -1, 0), (1, 0, 0)), one([(ma, True), (at, True), (up, False)])),
        s.face(s.plane(mid, (-1, 0, 0), (0, 0, 1)), one([(up, True), (bt, False), (mb, False)])),
    ])]


def ball_in_groove(s):
    """A peg of radius 6, 12 high, a half-round groove (radius 1.5) at z = 6 written in two
    halves, and a ball that fits it: ball and groove share the arc they touch along."""
    lo, hi = 4.5, 7.5
    v = {(x, z): s.vertex((x, 0.0, z)) for x in (6.0, -6.0) for z in (lo, hi)}
    rings = {z: (s.edge(v[6.0, z], v[-6.0, z], s.circle((0, 0, z), 6.0)), s.edge(v[-6.0, z], v[6.0, z], s.circle((0, 0, z), 6.0))) for z in (lo, hi)}
    near = s.edge(v[6.0, lo], v[6.0, hi], s.circle((6.0, 0, 6.0), 1.5, (0, 1, 0), (0, 0, -1)))
    far = s.edge(v[-6.0, lo], v[-6.0, hi], s.circle((-6.0, 0, 6.0), 1.5, (0, -1, 0), (0, 0, -1)))
    v0, v1 = s.vertex((6.0, 0.0, 0.0)), s.vertex((6.0, 0.0, 12.0))
    e0, e1 = s.edge(v0, v0, s.circle((0, 0, 0), 6.0)), s.edge(v1, v1, s.circle((0, 0, 12), 6.0))
    cyl = s.add("CYLINDRICAL_SURFACE", s.nm, s.axis((0, 0, 0)), r(6.0))
    tor = s.add("TOROIDAL_SURFACE", s.nm, s.axis((0, 0, 6)), r(6.0), r(1.5))
    (l0, l1), (h0, h1) = rings[lo], rings[hi]
    return [msb(s, [
        s.face(cyl, [([(e0, True)], False, True), ([(l1, False), (l0, False)], False, True)]),
        s.face(tor, [([(l0, True), (far, True), (h0, False), (near, False)], True, True)], False),
        s.face(tor, [([(l1, True), (near, True), (h1, False), (far, False)], True, True)], False),
        s.face(cyl, [([(h0, True), (h1, True)], False, True), ([(e1, False)], False, True)]),
        s.face(s.add("SPHERICAL_SURFACE", s.nm, s.axis((6.0, 0, 6.0)), r(1.5)), [([(near, True), (near, False)], False, True)]),
        disc(s, 0.0, False, [(e0, False)]), disc(s, 12.0, True, [(e1, True)]),
    ])]


def corner_on_peg(s):
    """A peg of radius 3 and a block whose corner edge is the peg's seam, in one shell."""
    made, plain = {}, s.edge
    def edge(v1, v2, curve, same=True):
        if v1 == v2:
            return plain(v1, v2, curve, same)
        if (v1, v2) not in made:
            made[v1, v2] = plain(v1, v2, curve, same)
        return made[v1, v2]
    s.edge = edge
    block = [(3.0, 0.0), (6.0, -2.0), (9.0, 0.0), (6.0, 2.0)]
    return [msb(s, prism(s, [("circle", (0.0, 0.0), 3.0)], 5.0) + prism(s, [("line", block[k], block[(k + 1) % 4]) for k in range(4)], 5.0))]


def listed_twice():
    s = Step("ons")
    app = app_context(s, "242")
    ctx = s.units("mm")

    def part(name, breps, again):
        pd, pds = s.product(name, app)
        s.add("SHAPE_DEFINITION_REPRESENTATION", pds, brep_shape(s, ctx, breps))
        if again:
            aspect = s.add("SHAPE_ASPECT", "''", "'solid'", pds, ".F.")
            prop = s.add("PROPERTY_DEFINITION", "'shape'", "''", aspect)
            rep = s.add("SHAPE_REPRESENTATION", "''", s.lst(breps), ctx)
            s.add("SHAPE_DEFINITION_REPRESENTATION", prop, rep)

    def named(faces, name):
        return s.add("MANIFOLD_SOLID_BREP", "'%s'" % name, s.add("CLOSED_SHELL", s.nm, s.lst(faces)))

    part("Plate", [msb(s, box_faces(s, (0, 0, 0), (10, 6, 4)))], True)
    part("Pin", [msb(s, prism(s, [("circle", (20.0, 0.0), 1.5)], 12.0))], True)
    part("Case", [named(box_faces(s, (30, 0, 0), (32, 3, 5)), "Lid"), named(box_faces(s, (40, 0, 0), (45, 3, 2)), "Base")], False)
    return s.text(HEADERS["ons"] % "Parts")


def dome(s):
    rad, h = 5.0, 10.0
    p0, p1, pole = (rad, 0.0, 0.0), (rad, 0.0, h), (0.0, 0.0, h + rad)
    v0, v1, vp = s.vertex(p0), s.vertex(p1), s.vertex(pole)
    bottom_pl = s.plane((0, 0, 0), (0, 0, -1), (1, 0, 0))
    profile = s.line(p0, p1)
    side = s.add("SURFACE_OF_REVOLUTION", s.nm, profile, s.add("AXIS1_PLACEMENT", s.nm, s.pt((0, 0, 0)), s.dir((0, 0, 1))))
    sph = s.add("SPHERICAL_SURFACE", s.nm, s.axis((0, 0, h)), r(rad))
    cb = s.pcurve_wrap("SURFACE_CURVE", s.circle((0, 0, 0), rad), [bottom_pl, side])
    ct = s.pcurve_wrap("SURFACE_CURVE", s.circle((0, 0, h), rad), [side, sph])
    seam_side = s.pcurve_wrap("SEAM_CURVE", s.line(p0, p1), [side, side])
    seam_sph = s.pcurve_wrap("SEAM_CURVE", s.circle((0, 0, h), rad, z=(0, -1, 0), x=(1, 0, 0)), [sph, sph])
    eb, et = s.edge(v0, v0, cb), s.edge(v1, v1, ct)
    es = s.edge(v0, v1, seam_side)
    em = s.edge(v1, vp, seam_sph)
    degen = s.edge(vp, vp, s.bspline_curve(1, [pole, pole], [2, 2], [0.0, 1.0]))
    faces = [
        s.face(side, [([(eb, True), (es, True), (et, False), (es, False)], True, True)]),
        s.face(sph, [([(et, True), (em, True), (degen, True), (em, False)], True, True)]),
        s.face(bottom_pl, [([(eb, False)], True, True)]),
    ]
    return [msb(s, faces)]


def sphere_cut(s):
    R, zc = 10.0, -6.0
    rc = math.sqrt(R * R - zc * zc)
    p0, pole = (rc, 0.0, zc), (0.0, 0.0, R)
    v0, vp = s.vertex(p0), s.vertex(pole)
    sph = s.add("SPHERICAL_SURFACE", s.nm, s.axis((0, 0, 0)), r(R))
    pl = s.plane((0, 0, zc), (0, 0, -1), (1, 0, 0))
    ec = s.edge(v0, v0, s.circle((0, 0, zc), rc))
    # The seam meridian, from the cut up to the pole: a circle in the xz plane.
    em = s.edge(v0, vp, s.circle((0, 0, 0), R, z=(0, -1, 0), x=(1, 0, 0)))
    faces = [
        s.face(sph, [([(ec, True), (em, True), (em, False)], True, True)]),
        s.face(pl, [([(ec, False)], True, True)]),
    ]
    return [msb(s, faces)]


def onshape_assembly():
    s = Step("ons")
    app = app_context(s, "242")
    ctx = s.units("m")
    # Parts: a 10 x 6 x 4 mm block and a 3 x 12 mm pin, in metres.
    def part(name, faces_fn):
        pd, pds = s.product(name, app)
        ax = s.axis((0, 0, 0))
        sr = s.add("SHAPE_REPRESENTATION", "''", s.lst([ax]), ctx)
        brep = msb(s, faces_fn(s))
        absr = s.add("ADVANCED_BREP_SHAPE_REPRESENTATION", "''", s.lst([brep]), ctx)
        s.add("SHAPE_REPRESENTATION_RELATIONSHIP", "''", "''", sr, absr)
        s.add("SHAPE_DEFINITION_REPRESENTATION", pds, sr)
        return pd, sr, ax

    block = part("Block", lambda s: box_faces(s, (0, 0, 0), (0.010, 0.006, 0.004)))
    pin = part("Pin", lambda s: prism(s, [("circle", (0.0, 0.0), 0.0015)], 0.012))

    def assembly(name):
        pd, pds = s.product(name, app)
        ax = s.axis((0, 0, 0))
        return pd, pds, ax

    def place(parent, child, at, ang, idx):
        ppd, psr, pax = parent
        cpd, csr, cax = child
        nauo = s.add("NEXT_ASSEMBLY_USAGE_OCCURRENCE", "'%d'" % idx, "'%d'" % idx, "''", ppd, cpd, "$")
        ipds = s.add("PRODUCT_DEFINITION_SHAPE", "''", "''", nauo)
        a = math.radians(ang)
        target = s.axis(at, (0, 0, 1), (math.cos(a), math.sin(a), 0))
        idt = s.add("ITEM_DEFINED_TRANSFORMATION", "''", "''", cax, target)
        rr = s.complex([("REPRESENTATION_RELATIONSHIP", ["''", "''", csr, psr]), ("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION", [idt]), ("SHAPE_REPRESENTATION_RELATIONSHIP", [])])
        s.add("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION", rr, ipds)
        return target

    top_pd, top_pds, top_ax = assembly("Assembly 1")
    sub_pd, sub_pds, sub_ax = assembly("Pin holder")
    # The sub-assembly's representation holds the pin's placement; the top one the blocks'.
    sub_targets = [s.axis((0, 0, 0.002))]
    sub_sr = s.add("SHAPE_REPRESENTATION", "''", s.lst([sub_ax] + sub_targets), ctx)
    s.add("SHAPE_DEFINITION_REPRESENTATION", sub_pds, sub_sr)
    top_sr = s.add("SHAPE_REPRESENTATION", "''", s.lst([top_ax]), ctx)
    s.add("SHAPE_DEFINITION_REPRESENTATION", top_pds, top_sr)
    place((top_pd, top_sr, top_ax), block, (0, 0, 0), 0, 1)
    place((top_pd, top_sr, top_ax), block, (0.030, 0.005, 0.002), 90, 2)
    place((sub_pd, sub_sr, sub_ax), pin, (0, 0, 0.002), 0, 3)
    place((top_pd, top_sr, top_ax), (sub_pd, sub_sr, sub_ax), (-0.020, 0, 0), 0, 4)
    return s.text(HEADERS["ons"] % "Assembly 1")


def heal_box():
    """A 20 x 10 x 5 box from a sloppy exporter."""
    s = Step("adsk")
    app = app_context(s)
    pd, pds = s.product("sloppy", app)
    ctx = s.units("mm")
    X, Y, Z = 20.0, 10.0, 5.0
    P = [(0, 0, 0), (X, 0, 0), (X, Y, 0), (0, Y, 0), (0, 0, Z), (X, 0, Z), (X, Y, Z), (0, Y, Z)]
    # Vertex 6 is written 4e-4 mm off where its edges end.
    pts = list(P)
    pts[6] = (X + 4e-4, Y, Z)
    V = [s.vertex(p) for p in pts]
    E = {}

    def e(a, b):
        k = (min(a, b), max(a, b))
        if k not in E:
            E[k] = s.edge(V[k[0]], V[k[1]], s.line(P[k[0]], P[k[1]]))
        return E[k], a == k[0]

    def face(idx, normal, xdir, sense=True, bound=True, own=None):
        uses = []
        for k in range(len(idx)):
            a, b = idx[k], idx[(k + 1) % len(idx)]
            if own and (min(a, b), max(a, b)) == own:
                # Its own copy of this edge, with its own vertices 2e-4 mm away.
                lo, hi = min(a, b), max(a, b)
                qa, qb = add(P[lo], (0, 0, 2e-4)), add(P[hi], (0, 0, 2e-4))
                ec = s.edge(s.add("VERTEX_POINT", "''", s.add("CARTESIAN_POINT", "''", "(%s,%s,%s)" % tuple(r(x) for x in qa))),
                            s.add("VERTEX_POINT", "''", s.add("CARTESIAN_POINT", "''", "(%s,%s,%s)" % tuple(r(x) for x in qb))), s.line(qa, qb))
                uses.append((ec, a == lo))
            else:
                uses.append(e(a, b))
        if not bound:
            uses = [(u, not f) for u, f in reversed(uses)]
        return s.face(s.plane(P[idx[0]], normal, xdir), [(uses, True, True)], sense)

    faces = [
        face([0, 3, 2, 1], (0, 0, -1), (1, 0, 0)),
        face([4, 5, 6, 7], (0, 0, 1), (1, 0, 0), own=(4, 5)),
        # The orientation flag of this face is wrong (its boundary is right).
        face([0, 1, 5, 4], (0, -1, 0), (1, 0, 0), sense=False),
        face([1, 2, 6, 5], (1, 0, 0), (0, 1, 0)),
        # This face is written turned inward: its flag and its boundary both reversed.
        face([2, 3, 7, 6], (0, 1, 0), (-1, 0, 0), sense=False, bound=False),
        face([3, 0, 4, 7], (-1, 0, 0), (0, -1, 0)),
    ]
    rep = brep_shape(s, ctx, [msb(s, faces)])
    s.add("SHAPE_DEFINITION_REPRESENTATION", pds, rep)
    return s.text(HEADERS["adsk"] % "sloppy")


def inside_out():
    s = Step("adsk")
    app = app_context(s)
    pd, pds = s.product("inverted", app)
    ctx = s.units("mm")
    faces = box_faces(s, (0, 0, 0), (12, 8, 5))
    # Every face turned inward: its flag and its boundary reversed.
    lines = []
    for l in s.lines:
        if "ADVANCED_FACE(" in l:
            l = l[: l.rindex(".T.")] + ".F.);"
        if "FACE_OUTER_BOUND(" in l:
            l = l[: l.rindex(".T.")] + ".F.);"
        lines.append(l)
    s.lines = lines
    rep = brep_shape(s, ctx, [msb(s, faces)])
    s.add("SHAPE_DEFINITION_REPRESENTATION", pds, rep)
    return s.text(HEADERS["adsk"] % "inverted")


if __name__ == "__main__":
    main()
