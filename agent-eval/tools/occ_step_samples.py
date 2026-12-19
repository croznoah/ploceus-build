#!/usr/bin/env python3
"""Write STEP files with OpenCascade, as test inputs for Panda's STEP import.

OpenCascade is a test oracle only, never a dependency of Panda. Each sample is written as
<name>.step with OCCT's own volume in <name>.vol (mm³); samples Panda should refuse get a
<name>.refuse file instead, holding a word the error message must contain.
`crates/panda-kernel/tests/step_import.rs` reads them back and compares.

    <python with OCP> agent-eval/tools/occ_step_samples.py crates/panda-kernel/tests/occ
"""

import math
import os
import sys

from OCP.BRep import BRep_Builder
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
from OCP.BRepBuilderAPI import (BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeWire,
                                BRepBuilderAPI_Transform)
from OCP.BRepFilletAPI import BRepFilletAPI_MakeChamfer, BRepFilletAPI_MakeFillet
from OCP.BRepGProp import BRepGProp
from OCP.BRepOffsetAPI import BRepOffsetAPI_ThruSections
from OCP.BRepPrimAPI import (BRepPrimAPI_MakeBox, BRepPrimAPI_MakeCone, BRepPrimAPI_MakeCylinder, BRepPrimAPI_MakePrism,
                             BRepPrimAPI_MakeRevol, BRepPrimAPI_MakeSphere, BRepPrimAPI_MakeTorus)
from OCP.GC import GC_MakeCircle, GC_MakeEllipse
from OCP.Geom import Geom_BSplineCurve
from OCP.GeomAPI import GeomAPI_PointsToBSpline
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.Interface import Interface_Static
from OCP.STEPCAFControl import STEPCAFControl_Writer
from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
from OCP.OCP.collections import Array1_gp_Pnt as TColgp_Array1OfPnt
from OCP.TCollection import TCollection_ExtendedString
from OCP.TDocStd import TDocStd_Document
from OCP.TopAbs import TopAbs_EDGE
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS, TopoDS_Compound
from OCP.XCAFDoc import XCAFDoc_DocumentTool
from OCP.gp import gp_Ax1, gp_Ax2, gp_Circ, gp_Dir, gp_Elips, gp_Pnt, gp_Trsf, gp_Vec
from OCP.TopLoc import TopLoc_Location


def volume(shape):
    p = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, p)
    return p.Mass()


def write(shape, path, unit="MM"):
    Interface_Static.SetCVal_s("write.step.unit", unit)
    Interface_Static.SetCVal_s("write.step.schema", "AP214IS")
    w = STEPControl_Writer()
    w.Transfer(shape, STEPControl_AsIs)
    assert w.Write(path) == IFSelect_RetDone, path
    Interface_Static.SetCVal_s("write.step.unit", "MM")


def bspline(pts):
    arr = TColgp_Array1OfPnt(1, len(pts))
    for i, p in enumerate(pts):
        arr.SetValue(i + 1, gp_Pnt(*p))
    return GeomAPI_PointsToBSpline(arr).Curve()


def wire(*edges):
    w = BRepBuilderAPI_MakeWire()
    for e in edges:
        w.Add(e)
    return w.Wire()


def edge(a, b):
    return BRepBuilderAPI_MakeEdge(gp_Pnt(*a), gp_Pnt(*b)).Edge()


def samples():
    out = {}
    # A plate with a hole and a counterbore: planes and cylinders.
    plate = BRepPrimAPI_MakeBox(40.0, 30.0, 8.0).Shape()
    hole = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(20, 15, -1), gp_Dir(0, 0, 1)), 4.0, 10.0).Shape()
    cb = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(20, 15, 5), gp_Dir(0, 0, 1)), 7.0, 5.0).Shape()
    out["plate_hole"] = BRepAlgoAPI_Cut(BRepAlgoAPI_Cut(plate, hole).Shape(), cb).Shape()
    # A box with every edge rounded: cylinders, and spheres at the corners.
    box = BRepPrimAPI_MakeBox(30.0, 20.0, 10.0).Shape()
    f = BRepFilletAPI_MakeFillet(box)
    ex = TopExp_Explorer(box, TopAbs_EDGE)
    while ex.More():
        f.Add(2.0, TopoDS.Edge(ex.Current()))
        ex.Next()
    out["rounded_box"] = f.Shape()
    # A box with chamfered edges and a cross hole off-axis (a cylinder cut by planes).
    box2 = BRepPrimAPI_MakeBox(gp_Pnt(-10, -10, 0), 20.0, 20.0, 15.0).Shape()
    c = BRepFilletAPI_MakeChamfer(box2)
    ex = TopExp_Explorer(box2, TopAbs_EDGE)
    while ex.More():
        c.Add(1.5, TopoDS.Edge(ex.Current()))
        ex.Next()
    cross = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(-20, 2, 7), gp_Dir(1, 0, 0)), 3.0, 40.0).Shape()
    out["chamfer_cross"] = BRepAlgoAPI_Cut(c.Shape(), cross).Shape()
    # A frustum on a cylinder with a torus groove: cones and tori.
    cyl = BRepPrimAPI_MakeCylinder(10.0, 20.0).Shape()
    cone = BRepPrimAPI_MakeCone(gp_Ax2(gp_Pnt(0, 0, 20), gp_Dir(0, 0, 1)), 10.0, 5.0, 8.0).Shape()
    groove = BRepPrimAPI_MakeTorus(gp_Ax2(gp_Pnt(0, 0, 10), gp_Dir(0, 0, 1)), 10.0, 1.5).Shape()
    out["turned"] = BRepAlgoAPI_Cut(BRepAlgoAPI_Fuse(cyl, cone).Shape(), groove).Shape()
    # A whole torus (seams in both directions) and a whole ball (a seam from pole to pole).
    out["ring"] = BRepPrimAPI_MakeTorus(gp_Ax2(gp_Pnt(5, 0, 0), gp_Dir(0, 1, 0)), 12.0, 3.0).Shape()
    out["ball"] = BRepPrimAPI_MakeSphere(gp_Pnt(1, 2, 3), 7.0).Shape()
    # A loft from a circle to an ellipse: B-spline surfaces.
    c1 = wire(BRepBuilderAPI_MakeEdge(gp_Circ(gp_Ax2(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1)), 10.0)).Edge())
    c2 = wire(BRepBuilderAPI_MakeEdge(gp_Elips(gp_Ax2(gp_Pnt(0, 0, 25), gp_Dir(0, 0, 1)), 14.0, 6.0)).Edge())
    ts = BRepOffsetAPI_ThruSections(True, False)
    ts.AddWire(c1)
    ts.AddWire(c2)
    out["loft"] = ts.Shape()
    # A smooth loft through three sections (a square, a circle, a smaller square).
    sq = lambda z, a: wire(edge((-a, -a, z), (a, -a, z)), edge((a, -a, z), (a, a, z)), edge((a, a, z), (-a, a, z)), edge((-a, a, z), (-a, -a, z)))
    ts2 = BRepOffsetAPI_ThruSections(True, False)
    ts2.AddWire(sq(0, 10))
    ts2.AddWire(sq(15, 7))
    ts2.AddWire(sq(30, 9))
    out["vase"] = ts2.Shape()
    # A spline outline extruded (SURFACE_OF_LINEAR_EXTRUSION) and turned
    # (SURFACE_OF_REVOLUTION).
    sp = bspline([(0, 0, 0), (10, 6, 0), (20, 2, 0), (30, 8, 0)])
    prof = wire(BRepBuilderAPI_MakeEdge(sp).Edge(), edge((30, 8, 0), (30, -10, 0)), edge((30, -10, 0), (0, -10, 0)), edge((0, -10, 0), (0, 0, 0)))
    out["extruded_spline"] = BRepPrimAPI_MakePrism(BRepBuilderAPI_MakeFace(prof).Face(), gp_Vec(0, 0, 12)).Shape()
    sp2 = bspline([(6, 0, 0), (9, 0, 8), (5, 0, 16), (7, 0, 24)])
    prof2 = wire(edge((0, 0, 0), (6, 0, 0)), BRepBuilderAPI_MakeEdge(sp2).Edge(), edge((7, 0, 24), (0, 0, 24)), edge((0, 0, 24), (0, 0, 0)))
    out["turned_spline"] = BRepPrimAPI_MakeRevol(BRepBuilderAPI_MakeFace(prof2).Face(), gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1)), 2 * math.pi).Shape()
    # A plate cut obliquely by a cylinder: elliptical edges.
    slab = BRepPrimAPI_MakeBox(gp_Pnt(-15, -15, 0), 30.0, 30.0, 5.0).Shape()
    tilt = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(0, -10, -5), gp_Dir(0, 1, 1)), 4.0, 30.0).Shape()
    out["oblique_hole"] = BRepAlgoAPI_Cut(slab, tilt).Shape()
    return out


def assembly(path):
    """Two placed copies of a block and a pin: the parts carry their own placements."""
    doc = TDocStd_Document(TCollection_ExtendedString("XmlOcaf"))
    st = XCAFDoc_DocumentTool.ShapeTool_s(doc.Main())
    asm = st.NewShape()
    block = st.AddShape(BRepPrimAPI_MakeBox(10.0, 6.0, 4.0).Shape(), False)
    pin = st.AddShape(BRepPrimAPI_MakeCylinder(1.5, 12.0).Shape(), False)
    vol = 0.0
    for (dx, dy, dz, ang) in [(0, 0, 0, 0), (30, 5, 2, 90)]:
        t = gp_Trsf()
        t.SetRotation(gp_Ax1(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1)), math.radians(ang))
        m = gp_Trsf()
        m.SetTranslation(gp_Vec(dx, dy, dz))
        st.AddComponent(asm, block, TopLoc_Location(m.Multiplied(t)))
        vol += 240.0
    m = gp_Trsf()
    m.SetTranslation(gp_Vec(-20, 0, 0))
    st.AddComponent(asm, pin, TopLoc_Location(m))
    vol += math.pi * 1.5 ** 2 * 12.0
    st.UpdateAssemblies()
    w = STEPCAFControl_Writer()
    w.Transfer(doc, STEPControl_AsIs)
    assert w.Write(path) == IFSelect_RetDone
    # Expected bounds: block 1 at the origin; block 2 turned 90 degrees then moved to
    # (30, 5, 2): x 24..30, y 5..15, z 2..6; the pin at x -21.5..-18.5.
    return vol, (-21.5, -1.5, 0.0, 30.0, 15.0, 12.0)


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else "occ"
    os.makedirs(out, exist_ok=True)
    for name, shape in samples().items():
        path = os.path.join(out, name + ".step")
        write(shape, path)
        # OCCT lofts a circle to an ellipse with a degree-14 surface; Panda's splines stop
        # at degree 7.
        if name == "loft":
            with open(os.path.join(out, name + ".refuse"), "w") as f:
                f.write("degree 14\n")
            continue
        with open(os.path.join(out, name + ".vol"), "w") as f:
            f.write(repr(volume(shape)) + "\n")
    # The plate again, in inches.
    s = samples()["plate_hole"]
    write(s, os.path.join(out, "plate_inch.step"), unit="INCH")
    with open(os.path.join(out, "plate_inch.vol"), "w") as f:
        f.write(repr(volume(s)) + "\n")
    # A hemisphere: its face covers a pole, which Panda's faces cannot.
    dome = BRepPrimAPI_MakeSphere(gp_Pnt(0, 0, 0), 5.0, 0.0, math.pi / 2).Shape()
    write(dome, os.path.join(out, "dome.step"))
    with open(os.path.join(out, "dome.refuse"), "w") as f:
        f.write("pole\n")
    vol, bounds = assembly(os.path.join(out, "assembly.step"))
    with open(os.path.join(out, "assembly.vol"), "w") as f:
        f.write(repr(vol) + "\n")
    with open(os.path.join(out, "assembly.bounds"), "w") as f:
        f.write(" ".join(repr(b) for b in bounds) + "\n")


if __name__ == "__main__":
    main()
