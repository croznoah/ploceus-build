#!/usr/bin/env python3
"""Differential test of Ploceus's booleans against OpenCascade (OCCT), on the fuzz cases.

    cargo run --release -p ploceus-kernel --example fuzz_nightly -- --occ DIR --ops 3000 --seed 0x1234
    $PLOCEUS_OCC_PYTHON -I tools/occ_diff.py DIR [--fuzzy] [--timeout 20] [-v]

`fuzz_nightly --occ DIR` writes each boolean case's operands as STEP and Ploceus's union,
intersection and difference (volume and area, or `empty`, `refused: ...`, `failed: ...`) to
DIR/cases.tsv. This script reads the same STEP files with OCCT, runs BRepAlgoAPI Fuse, Common
and Cut, checks each result with BRepCheck_Analyzer, and compares volumes. OCCT is only a test
oracle, never a dependency of Ploceus; nothing is installed by this script.

Classes (per operation), most serious first:
  disagree       both built valid solids whose volumes differ past the resolution
                 (2 x area x 1e-4 mm + 1e-6 relative), and OCCT's results obey the volume
                 identities (union + intersection = a + b, difference = a - intersection):
                 Ploceus's obey them too (fuzz_nightly checks), so one side is wrong in a way
                 the identities cannot see. Exit status 1.
  occt-wrong     a disagreement where OCCT's own results break the identities, or (spline
                 cases) where OCCT on the analytic twins agrees with Ploceus: OCCT's spline
                 intersection is the one that is wrong.
  ploceus-only     Ploceus built it, OCCT failed or gave an invalid shape.
  occt-only      Ploceus refused, OCCT built a valid solid: a refusal another kernel can do
                 (with its volume, so the refusal's cost is visible).
  both-refuse    neither built it.
  agree          both built, volumes agree.
  empty-agree    both say the result is empty.
Writes DIR/occ_diff.tsv (one line per case and operation) and prints the counts by family and
class, then the disagreements.

The OCCT runtime: Python 3.15 has no OCP wheels. Any Python with `OCP` (cadquery-ocp) works:
set PLOCEUS_OCC_PYTHON to it. On the development laptop one is installed at
/home/me/Documents/panda-build/runtime/py/bin/python (cadquery-ocp-novtk 7.8, OCCT 7.8).
Elsewhere: `python3.13 -m venv /tmp/ocpvenv && /tmp/ocpvenv/bin/pip install cadquery-ocp`.
"""

import argparse
import os
import signal
import sys
from collections import Counter, defaultdict

from OCP.BRepAlgoAPI import BRepAlgoAPI_Common, BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.Message import Message, Message_Gravity
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer

MOVE = 1e-4  # as metamorph::MOVE: how far either kernel may leave a face


def quiet():
    for p in Message.DefaultMessenger_s().Printers():
        p.SetTraceLevel(Message_Gravity.Message_Fail)


def read(path):
    r = STEPControl_Reader()
    if r.ReadFile(path) != IFSelect_RetDone:
        raise RuntimeError("STEP not read")
    r.TransferRoots()
    return r.OneShape()


def props(shape):
    p = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, p, 1e-9)
    v = p.Mass()
    a = GProp_GProps()
    BRepGProp.SurfaceProperties_s(shape, a, 1e-9)
    return v, a.Mass()


def solids(shape):
    n, e = 0, TopExp_Explorer(shape, TopAbs_SOLID)
    while e.More():
        n += 1
        e.Next()
    return n


class Timeout(Exception):
    pass


def on_alarm(*_):
    raise Timeout()


def occt_op(a, b, op, fuzzy):
    cls = {"union": BRepAlgoAPI_Fuse, "intersect": BRepAlgoAPI_Common, "subtract": BRepAlgoAPI_Cut}[op]
    if fuzzy:
        # The (shape, shape) constructor builds at once; a fuzzy value must be set first.
        from OCP.TopTools import TopTools_ListOfShape  # not in every OCP build

        algo = cls()
        la, lb = TopTools_ListOfShape(), TopTools_ListOfShape()
        la.Append(a)
        lb.Append(b)
        algo.SetArguments(la)
        algo.SetTools(lb)
        algo.SetFuzzyValue(fuzzy)
        algo.Build()
    else:
        algo = cls(a, b)
    if not algo.IsDone() or (hasattr(algo, "HasErrors") and algo.HasErrors()):
        return ("failed", "not done")
    s = algo.Shape()
    if s is None or s.IsNull() or solids(s) == 0:
        return ("empty", None)
    if not BRepCheck_Analyzer(s).IsValid():
        return ("failed", "BRepCheck invalid")
    v, area = props(s)
    if v < 0:
        return ("failed", f"negative volume {v}")
    return ("solid", (v, area))


def ploceus_cell(c):
    if c == "empty":
        return ("empty", None)
    if c.startswith("refused"):
        return ("refused", c)
    if c.startswith("failed"):
        return ("failed", c)
    v, a = (float(x) for x in c.split())
    return ("solid", (v, a))


def classify(p, o):
    pk, ok = p[0], o[0]
    if pk == "solid" and ok == "solid":
        (pv, pa), (ov, oa) = p[1], o[1]
        res = 2 * max(pa, oa) * MOVE + 1e-6 * abs(pv)
        return "agree" if abs(pv - ov) <= res else "disagree"
    if pk == "solid" and ok == "empty":
        return "agree" if p[1][0] <= 2 * p[1][1] * MOVE else "disagree"
    if pk == "empty" and ok == "solid":
        return "agree" if o[1][0] <= 2 * o[1][1] * MOVE else "disagree"
    if pk == "empty" and ok == "empty":
        return "empty-agree"
    if pk in ("solid", "empty"):
        return "ploceus-only"
    if ok in ("solid", "empty"):
        return "occt-only"
    return "both-refuse"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dir")
    ap.add_argument("--fuzzy", type=float, default=0.0, help="OCCT fuzzy value (0: exact)")
    ap.add_argument("--timeout", type=int, default=20, help="seconds per OCCT boolean")
    ap.add_argument("-v", action="store_true")
    args = ap.parse_args()
    quiet()
    signal.signal(signal.SIGALRM, on_alarm)
    rows = [l.rstrip("\n").split("\t") for l in open(os.path.join(args.dir, "cases.tsv"))][1:]
    counts = defaultdict(Counter)
    notes = []
    out = ["case\top\tploceus\tocct\tclass"]
    for row in rows:
        case, name, va, vb = row[0], row[1], float(row[2]), float(row[3])
        fam = case.split()[0]
        try:
            a = read(os.path.join(args.dir, f"{name}-a.step"))
            b = read(os.path.join(args.dir, f"{name}-b.step"))
        except Exception as e:  # noqa: BLE001
            counts[fam]["step-unread"] += 1
            notes.append(f"{case}: OCCT cannot read the STEP: {e}")
            continue
        got, pan = {}, {}
        for k, op in enumerate(("union", "intersect", "subtract")):
            pan[op] = ploceus_cell(row[4 + k])
            signal.alarm(args.timeout)
            try:
                got[op] = occt_op(a, b, op, args.fuzzy)
            except Timeout:
                got[op] = ("failed", f"past {args.timeout} s")
            except Exception as e:  # noqa: BLE001
                got[op] = ("failed", str(e))
            finally:
                signal.alarm(0)
        # OCCT's own volume identities, to tell which side a disagreement is on (Ploceus's are
        # checked by fuzz_nightly on every case).
        occt_wrong = False
        # Spline cases: OCCT on the analytic twins too. Ploceus's spline results are checked
        # against its analytic ones, so where OCCT's analytic result agrees with Ploceus's and its
        # spline one does not, OCCT's spline path is the one that is wrong.
        twin = {}
        ta, tb = (os.path.join(args.dir, f"{name}-t{s}.step") for s in "ab")
        if os.path.exists(ta) and os.path.exists(tb):
            try:
                a2, b2 = read(ta), read(tb)
                for op in ("union", "intersect", "subtract"):
                    signal.alarm(args.timeout)
                    try:
                        twin[op] = occt_op(a2, b2, op, args.fuzzy)
                    finally:
                        signal.alarm(0)
            except Exception:  # noqa: BLE001
                twin = {}
        if all(got[o][0] in ("solid", "empty") for o in got):
            vol = lambda r: r[1][0] if r[0] == "solid" else 0.0
            u, i, d = vol(got["union"]), vol(got["intersect"]), vol(got["subtract"])
            tol = 1e-6 * (va + vb) + 1e-3
            if abs(u + i - va - vb) > tol or abs(d - (va - i)) > tol:
                occt_wrong = True
                notes.append(f"occt-identity {case}: OCCT union {u:.6f} + intersect {i:.6f} vs {va:.6f} + {vb:.6f}, subtract {d:.6f}")
                counts[fam]["occt-identity-broken"] += 1
        fmt = lambda r: f"{r[1][0]:.6f}" if r[0] == "solid" else (r[0] if r[1] is None else f"{r[0]}: {r[1]}")
        for op in ("union", "intersect", "subtract"):
            p, o = pan[op], got[op]
            cls = classify(p, o)
            if cls == "disagree" and (occt_wrong or (op in twin and classify(p, twin[op]) == "agree")):
                cls = "occt-wrong"
            counts[fam][cls] += 1
            out.append(f"{case}\t{op}\t{fmt(p)}\t{fmt(o)}\t{cls}")
            if cls in ("disagree", "ploceus-only", "occt-only", "occt-wrong") or args.v:
                notes.append(f"{cls:11} {case} {op}: ploceus {fmt(p)} / occt {fmt(o)}\n            ({row[7][:200]})")
    with open(os.path.join(args.dir, "occ_diff.tsv"), "w") as f:
        f.write("\n".join(out) + "\n")
    classes = ["agree", "empty-agree", "disagree", "occt-wrong", "ploceus-only", "occt-only", "both-refuse", "step-unread", "occt-identity-broken"]
    print(f"occ_diff: {len(rows)} cases, 3 operations each, OCCT fuzzy {args.fuzzy or 'off'}")
    print(f"{'family':10} " + " ".join(f"{c:>12}" for c in classes))
    total = Counter()
    for fam in sorted(counts):
        print(f"{fam:10} " + " ".join(f"{counts[fam][c]:>12}" for c in classes))
        total.update(counts[fam])
    print(f"{'all':10} " + " ".join(f"{total[c]:>12}" for c in classes))
    for n in notes:
        print(n)
    sys.exit(1 if total["disagree"] else 0)


if __name__ == "__main__":
    main()
