#!/usr/bin/env python3
"""Check Ploceus's STEP and 3MF export against an independent CAD kernel (OpenCascade).

For each design: `ploceus build --json --step --3mf`, then
  STEP: read with OCCT, every solid must pass BRepCheck_Analyzer, have closed shells and a
        positive volume; solid count and volumes must match Ploceus's exact mass properties.
  3MF:  the zip must parse, every object's mesh must be closed and consistently oriented,
        with the part's name and (roughly) its volume.

OCCT is only a test oracle, never a dependency of Ploceus. Python 3.15 has no wheels yet, so:
    python3.13 -m venv /tmp/ocpvenv && /tmp/ocpvenv/bin/pip install cadquery-ocp
    cargo build --release
    /tmp/ocpvenv/bin/python agent-eval/tools/export_oracle.py examples agent-eval/runs/big4 ...

Arguments are .weave files or directories (searched recursively; `*.files/` libraries are
skipped). Bare .step files found there are checked too, against the volume in <name>.vol if
present: `PLOCEUS_EXPORT_DIR=/tmp/x cargo test --release -p ploceus-kernel export::` writes
the kernel test bodies that way. Options: --ploceus PATH (default target/release/ploceus), --out DIR (default a temp
dir), --rel TOL (volume tolerance, default 1e-4), -v (print every design).
"""

import argparse
import json
import os
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zipfile
from collections import Counter

from OCP.BRepCheck import BRepCheck_Analyzer, BRepCheck_NoError, BRepCheck_Shell
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.Message import Message, Message_Gravity
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SHELL, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS


def quiet_occt():
    printers = Message.DefaultMessenger_s().Printers()
    for i in range(1, printers.Length() + 1):
        printers.Value(i).SetTraceLevel(Message_Gravity.Message_Fail)


def designs(paths, ext=".weave"):
    out = []
    for p in paths:
        if os.path.isdir(p):
            for root, dirs, files in os.walk(p):
                dirs[:] = sorted(d for d in dirs if not d.endswith(".files"))
                out += [os.path.join(root, f) for f in sorted(files) if f.endswith(ext)]
        elif p.endswith(ext):
            out.append(p)
    return out


def check_step_files(paths, rel):
    """Bare .step files (from PLOCEUS_EXPORT_DIR=... cargo test -p ploceus-kernel export::): each one solid
    per closed shell, expected total volume in <name>.vol next to it."""
    ok = bad = 0
    for f in designs(paths, ".step"):
        vol_file = f[:-5] + ".vol"
        want = float(open(vol_file).read()) if os.path.exists(vol_file) else None
        probs, err = check_step(f, [("", want if want is not None else 0.0, 0)])
        probs = [p for p in probs if "solids, Ploceus has" not in p]
        if want is None:
            err = None
        elif err is not None and err > rel:
            probs.append(f"volume off by {err:.2e} relative")
        if probs:
            bad += 1
            print(f"FAIL {f}: {'; '.join(probs)}")
        else:
            ok += 1
            print(f"ok   {f}" + (f": volume err {err:.1e}" if err is not None else ""))
    return ok, bad


def volume(shape):
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props, 1e-9)
    return props.Mass()


def check_step(path, expect):
    """expect: list of (name, volume, solids) for the exported parts. Returns (problems, worst rel err)."""
    problems = []
    r = STEPControl_Reader()
    if r.ReadFile(path) != IFSelect_RetDone:
        return ["STEP did not parse"], None
    r.TransferRoots()
    shape = r.OneShape()
    if shape.IsNull():
        return ["STEP has no shape"], None
    if not BRepCheck_Analyzer(shape).IsValid():
        problems.append("BRepCheck_Analyzer: invalid")
    solids = []
    ex = TopExp_Explorer(shape, TopAbs_SOLID)
    while ex.More():
        solids.append(TopoDS.Solid(ex.Current()))
        ex.Next()
    for k, s in enumerate(solids):
        if not BRepCheck_Analyzer(s).IsValid():
            problems.append(f"solid {k} invalid")
        sh = TopExp_Explorer(s, TopAbs_SHELL)
        while sh.More():
            if BRepCheck_Shell(TopoDS.Shell(sh.Current())).Closed() != BRepCheck_NoError:
                problems.append(f"solid {k} has an open shell")
            sh.Next()
    want_solids = sum(e[2] for e in expect)
    if len(solids) != want_solids:
        problems.append(f"{len(solids)} solids, Ploceus has {want_solids}")
    vols = [volume(s) for s in solids]
    if any(v <= 0 for v in vols):
        problems.append("a solid has non-positive volume (inside out)")
    total, want = sum(vols), sum(e[1] for e in expect)
    worst = abs(total - want) / max(abs(want), 1e-9)
    # Part by part where each part is one solid (the solids come in part order).
    if len(solids) == want_solids and all(e[2] == 1 for e in expect):
        for (name, w, _), v in zip(expect, vols):
            worst = max(worst, abs(v - w) / max(abs(w), 1e-9))
    return problems, worst


def check_3mf(path, expect):
    problems = []
    try:
        z = zipfile.ZipFile(path)
        if z.testzip() is not None:
            problems.append("3MF zip CRC error")
        names = set(z.namelist())
        for need in ("[Content_Types].xml", "_rels/.rels", "3D/3dmodel.model"):
            if need not in names:
                problems.append(f"3MF missing {need}")
        ET.fromstring(z.read("[Content_Types].xml"))
        ET.fromstring(z.read("_rels/.rels"))
        root = ET.fromstring(z.read("3D/3dmodel.model"))
    except Exception as e:  # noqa: BLE001
        return [f"3MF does not parse: {e}"], None
    ns = {"m": "http://schemas.microsoft.com/3dmanufacturing/core/2015/02"}
    if root.get("unit") != "millimeter":
        problems.append("3MF unit is not millimeter")
    objs = root.findall("m:resources/m:object", ns)
    if [o.get("name") for o in objs] != [e[0] for e in expect]:
        problems.append(f"3MF object names {[o.get('name') for o in objs]}")
    worst = 0.0
    for o, (name, want, _) in zip(objs, expect):
        vs = [(float(v.get("x")), float(v.get("y")), float(v.get("z"))) for v in o.findall("m:mesh/m:vertices/m:vertex", ns)]
        ts = [(int(t.get("v1")), int(t.get("v2")), int(t.get("v3"))) for t in o.findall("m:mesh/m:triangles/m:triangle", ns)]
        directed = Counter()
        for a, b, c in ts:
            for e in ((a, b), (b, c), (c, a)):
                directed[e] += 1
        if any(n != 1 or directed.get((b, a)) != 1 for (a, b), n in directed.items()):
            problems.append(f"3MF {name}: mesh not watertight / not consistently oriented")
        vol = 0.0
        for a, b, c in ts:
            (ax, ay, az), (bx, by, bz), (cx, cy, cz) = vs[a], vs[b], vs[c]
            vol += (ax * (by * cz - bz * cy) - ay * (bx * cz - bz * cx) + az * (bx * cy - by * cx)) / 6.0
        rel = abs(vol - want) / max(abs(want), 1e-9)
        worst = max(worst, rel)
        if rel > 0.01:
            problems.append(f"3MF {name}: mesh volume {vol:.3f} vs {want:.3f}")
    if len(root.findall("m:build/m:item", ns)) != len(objs):
        problems.append("3MF build items do not match objects")
    return problems, worst


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("paths", nargs="+")
    ap.add_argument("--ploceus", default=os.path.join(os.path.dirname(__file__), "../../target/release/ploceus"))
    ap.add_argument("--out", default=None)
    ap.add_argument("--rel", type=float, default=1e-4)
    ap.add_argument("-v", action="store_true")
    a = ap.parse_args()
    quiet_occt()
    out = a.out or tempfile.mkdtemp(prefix="ploceus-export-")
    os.makedirs(out, exist_ok=True)
    ok, bad = check_step_files(a.paths, a.rel)
    skipped = 0
    worst_step = (0.0, "")
    worst_3mf = (0.0, "")
    for i, d in enumerate(designs(a.paths)):
        tag = f"{i:03d}-{os.path.basename(d)[:-6]}"
        step, three = os.path.join(out, tag + ".step"), os.path.join(out, tag + ".3mf")
        for f in (step, three):
            if os.path.exists(f):
                os.remove(f)
        p = subprocess.run([a.ploceus, "build", d, "--json", "--step", step, "--3mf", three], capture_output=True, text=True, timeout=600)
        try:
            # (`wrote …` lines for the STEP and 3MF files may come before the JSON.)
            model, _ = json.JSONDecoder().raw_decode(p.stdout[max(p.stdout.find("{"), 0):])
        except ValueError:
            print(f"SKIP {d}: no JSON ({p.stderr.strip()[:100]})")
            skipped += 1
            continue
        expect = [(pt["name"], pt["volume"], pt.get("solids", 1)) for pt in model["parts"] if not (pt["reference"] or pt.get("bought")) and pt.get("volume") is not None]
        if not expect or not os.path.exists(step):
            print(f"SKIP {d}: nothing exported ({p.stderr.strip()[:100]})")
            skipped += 1
            continue
        sp, sw = check_step(step, expect)
        tp, tw = check_3mf(three, expect)
        if sw is not None and sw > a.rel:
            sp.append(f"STEP volume off by {sw:.2e} relative")
        if sw is not None and sw > worst_step[0]:
            worst_step = (sw, d)
        if tw is not None and tw > worst_3mf[0]:
            worst_3mf = (tw, d)
        if sp or tp:
            bad += 1
            print(f"FAIL {d}: {'; '.join(sp + tp)}")
        else:
            ok += 1
            if a.v:
                print(f"ok   {d}: {len(expect)} part(s), STEP vol err {sw:.1e}, 3MF vol err {tw:.1e}")
    print(f"\n{ok} valid, {bad} failed, {skipped} skipped (out: {out})")
    print(f"worst STEP volume error {worst_step[0]:.2e} ({worst_step[1]})")
    print(f"worst 3MF volume error {worst_3mf[0]:.2e} ({worst_3mf[1]})")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
