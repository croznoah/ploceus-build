#!/usr/bin/env python3
"""Independent reference FEA for Ploceus's linear static solver (TODO 10.3).

No reference FEA package (CalculiX, Elmer, FreeFEM, scikit-fem, sfepy, FEniCS) is installed on
the development machine, so this is a separate, deliberately simple solver written from scratch
in Python + numpy only (no scipy), sharing no code with ploceus-sim:

- meshes: structured hexahedral grids mapped to each part (box, L, O-grid round a hole,
  cylindrical tube and C-hook), each hex split into six Kuhn tetrahedra, lifted to 10-node
  quadratic tets (straight sides);
- stiffness: 4-point Gauss rule (exact for T10 with straight sides), assembled as COO and
  solved by Jacobi-preconditioned conjugate gradients to a relative residual of 1e-10;
- loads: uniform traction (force over the tagged faces' area) or pressure, as consistent nodal
  loads on the 6-node boundary triangles; supports: every node on the tagged faces fixed;
- results at probe points: displacement interpolated with the T10 shape functions, von Mises
  stress evaluated at the point in each element containing it and averaged.

For every part it writes `crates/ploceus-sim/tests/reference/fea/<part>.surf`: the part's
boundary surface (the exact polyhedral geometry of the reference mesh, outward triangles, each
tagged 0 free, 1 fixed, 2 loaded, 3 under pressure), the material, the load, and each probe
with the reference value. The Rust test `crates/ploceus-sim/tests/fea_reference.rs` re-meshes
that surface with ploceus's own tetrahedral mesher, solves with ploceus's FEA and compares.

Run from the repository root:  python3 tools/fea_reference/reference.py [--fine]
It also checks itself against closed forms (cantilever with shear, Lame thick cylinder) and
prints a convergence table (two mesh levels) so the reference's own error is known.
"""

import math
import os
import sys
import time

import numpy as np

E_MOD = 2300.0  # MPa
NU = 0.35

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.path.join(ROOT, "crates", "ploceus-sim", "tests", "reference", "fea")

# --------------------------------------------------------------------------------- meshing

KUHN = [(0, 1, 2, 6), (0, 2, 3, 6), (0, 3, 7, 6), (0, 7, 4, 6), (0, 4, 5, 6), (0, 5, 1, 6)]


class Mesher:
    """Collects mapped structured hex patches into one conforming tetrahedral mesh."""

    def __init__(self):
        self.pts = []
        self.key = {}
        self.tets = []

    def node(self, p):
        k = tuple(np.round(np.asarray(p, float), 7))
        i = self.key.get(k)
        if i is None:
            i = len(self.pts)
            self.key[k] = i
            self.pts.append(np.asarray(p, float))
        return i

    def patch(self, X, mask=None):
        """X[i, j, k] = node position of a structured block (ni+1, nj+1, nk+1, 3)."""
        ni, nj, nk = X.shape[0] - 1, X.shape[1] - 1, X.shape[2] - 1
        # Nodes only where a hex uses them (a masked block leaves no loose nodes).
        ids = {}

        class Ids:
            def __getitem__(_, ijk):
                if ijk not in ids:
                    ids[ijk] = self.node(X[ijk])
                return ids[ijk]
        ids_ = Ids()
        for i in range(ni):
            for j in range(nj):
                for k in range(nk):
                    if mask is not None and not mask(i, j, k):
                        continue
                    v = [ids_[i, j, k], ids_[i + 1, j, k], ids_[i + 1, j + 1, k], ids_[i, j + 1, k],
                         ids_[i, j, k + 1], ids_[i + 1, j, k + 1], ids_[i + 1, j + 1, k + 1], ids_[i, j + 1, k + 1]]
                    for t in KUHN:
                        self.tets.append([v[a] for a in t])

    def finish(self):
        P = np.array(self.pts)
        T = np.array(self.tets, int)
        # Positive orientation.
        a, b, c, d = (P[T[:, i]] for i in range(4))
        vol = np.einsum("ij,ij->i", np.cross(b - a, c - a), d - a)
        flip = vol < 0
        T[flip, 1], T[flip, 2] = T[flip, 2].copy(), T[flip, 1].copy()
        assert np.all(np.abs(vol) > 1e-12), "degenerate tet"
        return P, T


def lin(a, b, n, grade=1.0):
    s = np.linspace(0.0, 1.0, n + 1)
    if grade != 1.0:
        s = (grade ** (s * n) - 1.0) / (grade ** n - 1.0)
    return a + (b - a) * s


def block(xs, ys, zs):
    X = np.zeros((len(xs), len(ys), len(zs), 3))
    X[..., 0] = np.asarray(xs)[:, None, None]
    X[..., 1] = np.asarray(ys)[None, :, None]
    X[..., 2] = np.asarray(zs)[None, None, :]
    return X


def cyl(rs, ths, zs, cx=0.0, cy=0.0):
    X = np.zeros((len(rs), len(ths), len(zs), 3))
    R = np.asarray(rs)[:, None, None]
    TH = np.asarray(ths)[None, :, None]
    X[..., 0] = cx + R * np.cos(TH)
    X[..., 1] = cy + R * np.sin(TH)
    X[..., 2] = np.asarray(zs)[None, None, :]
    return X


# --------------------------------------------------------------------------------- the parts
# Each returns (points, tets, tag(face centroid, outward normal) -> 0..3, load, probes).
# load: ("force", (fx, fy, fz)) spread over tag 2 as a uniform traction, or ("pressure", p) on tag 3.


def bracket(f):
    """Cantilever 60 x 12 x 6, fixed at x = 0, 20 N down over its end face."""
    m = Mesher()
    m.patch(block(lin(0, 60, 20 * f), lin(0, 12, 4 * f), lin(0, 6, 2 * f)))
    P, T = m.finish()
    tag = lambda c, n: 1 if c[0] < 1e-6 else (2 if c[0] > 60 - 1e-6 else 0)
    probes = [("tip_uz", "uz", (60, 6, 3)), ("mid_top_vm", "vm", (30, 6, 6)), ("quarter_bottom_vm", "vm", (15, 6, 0))]
    return P, T, tag, ("force", (0.0, 0.0, -20.0)), probes


def l_bracket(f):
    """An L in x-z: foot x 0..40, z 0..6; upright x 0..6, z 0..40; 15 wide. Fixed at the top
    of the upright, 15 N down on the end of the foot."""
    h = 3.0 / f
    xs = np.linspace(0, 40, int(round(40 / h)) + 1) if f == 0 else np.unique(np.concatenate([np.arange(0, 6 + 1e-9, h), np.linspace(6, 40, int(math.ceil(34 / h)) + 1)]))
    zs = xs.copy()
    m = Mesher()
    X = block(xs, lin(0, 15, 3 * f), zs)
    m.patch(X, mask=lambda i, j, k: xs[i] < 6 - 1e-9 or zs[k] < 6 - 1e-9)
    P, T = m.finish()
    tag = lambda c, n: 1 if c[2] > 40 - 1e-6 else (2 if c[0] > 40 - 1e-6 else 0)
    probes = [("foot_end_uz", "uz", (40, 7.5, 3)), ("foot_end_ux", "ux", (40, 7.5, 3)),
              ("upright_back_vm", "vm", (0, 7.5, 25)), ("foot_top_vm", "vm", (23, 7.5, 6))]
    return P, T, tag, ("force", (0.0, 0.0, -15.0)), probes


def plate_hole(f):
    """Plate 80 x 40 x 4 with a 12 mm hole in the middle; fixed at x = 0, pulled with 400 N at
    x = 80. The middle 40 x 40 square is an O-grid round the hole."""
    r, cx, cy = 6.0, 40.0, 20.0
    # The hole's facets (nt per side) stay the same at every level, so only the mesh refines.
    nt, nr, nz, nside = 12, 3 * f, f, 2 * f
    zs = lin(0, 4, nz)
    m = Mesher()
    # Corners of the square, counter-clockwise from (60, 0): sides bottom-right... in order so
    # that each side's parameter runs counter-clockwise round the hole.
    corners = [(60, 0), (60, 40), (20, 40), (20, 0)]
    angs = [math.atan2(y - cy, x - cx) for x, y in corners]
    for k in range(4):
        (x0, y0), (x1, y1) = corners[k], corners[(k + 1) % 4]
        a0, a1 = angs[k], angs[(k + 1) % 4]
        if a1 < a0:
            a1 += 2 * math.pi
        X = np.zeros((nt + 1, nr + 1, nz + 1, 3))
        for i in range(nt + 1):
            s = i / nt
            a = a0 + (a1 - a0) * s
            inner = np.array([cx + r * math.cos(a), cy + r * math.sin(a)])
            outer = np.array([x0 + (x1 - x0) * s, y0 + (y1 - y0) * s])
            for j, t in enumerate(lin(0.0, 1.0, nr, 1.25)):
                p = inner + (outer - inner) * t
                X[i, j, :, 0], X[i, j, :, 1], X[i, j, :, 2] = p[0], p[1], zs
        m.patch(X)
    # Side blocks: the right one's y runs up like its O-grid side (k = 0), the left one's down
    # like its side (k = 2), so the split of every shared face matches.
    m.patch(block(lin(60, 80, nside), lin(0, 40, nt), zs))
    m.patch(block(lin(20, 0, nside), lin(40, 0, nt), zs))
    P, T = m.finish()
    tag = lambda c, n: 1 if c[0] < 1e-6 else (2 if c[0] > 80 - 1e-6 else 0)
    probes = [("end_ux", "ux", (80, 20, 2)), ("hole_edge_vm", "vm", (40, 26, 2)), ("far_vm", "vm", (10, 20, 2)), ("beside_hole_vm", "vm", (40, 33, 2))]
    return P, T, tag, ("force", (400.0, 0.0, 0.0)), probes


def tube(f):
    """Tube r 10..14, 60 long, 1 MPa inside, fixed at z = 0 (open ends)."""
    nth = 48
    m = Mesher()
    ths = np.linspace(0, 2 * math.pi, nth + 1)
    m.patch(cyl(lin(10, 14, f), ths, lin(0, 60, 10 * f)))
    P, T = m.finish()

    def tag(c, n):
        if c[2] < 1e-6:
            return 1
        rr = math.hypot(c[0], c[1])
        if rr < 10.5 and abs(n[2]) < 0.5:
            return 3
        return 0
    probes = [("outer_ur", "ux", (14, 0, 40)), ("inner_vm", "vm", (10, 0, 40)), ("outer_vm", "vm", (0, 14, 40))]
    return P, T, tag, ("pressure", 1.0), probes


def hook(f):
    """A C-hook: half ring r 15..23, 8 thick, from -90 to 90 degrees; fixed at its lower end,
    10 N closing it (along -y) on its upper end."""
    nth = 48
    m = Mesher()
    m.patch(cyl(lin(15, 23, 2 * f), np.linspace(-math.pi / 2, math.pi / 2, nth + 1), lin(0, 8, 2 * f)))
    P, T = m.finish()

    def tag(c, n):
        if abs(c[0]) < 1e-6 and c[1] < 0:
            return 1
        if abs(c[0]) < 1e-6 and c[1] > 0:
            return 2
        return 0
    probes = [("tip_uy", "uy", (0, 19, 4)), ("tip_ux", "ux", (0, 19, 4)), ("inner_vm", "vm", (15, 0, 4)), ("outer_vm", "vm", (23, 0, 4))]
    return P, T, tag, ("force", (0.0, -10.0, 0.0)), probes


PARTS = [("bracket", bracket), ("l_bracket", l_bracket), ("plate_hole", plate_hole), ("tube", tube), ("hook", hook)]

# --------------------------------------------------------------------------------- FEA (T10)

EDGES = [(0, 1), (1, 2), (0, 2), (0, 3), (1, 3), (2, 3)]
FACES = [(1, 2, 3), (0, 3, 2), (0, 1, 3), (0, 2, 1)]  # opposite vertex 0, 1, 2, 3 (outward for + tets)


def quadratic(P, T):
    key = {}
    pts = list(P)
    T10 = np.zeros((len(T), 10), int)
    T10[:, :4] = T
    for e, t in enumerate(T):
        for m, (a, b) in enumerate(EDGES):
            k = (min(t[a], t[b]), max(t[a], t[b]))
            i = key.get(k)
            if i is None:
                i = len(pts)
                key[k] = i
                pts.append(0.5 * (P[t[a]] + P[t[b]]))
            T10[e, 4 + m] = i
    return np.array(pts), T10, key


def elastic(e, nu):
    lam = e * nu / ((1 + nu) * (1 - 2 * nu))
    mu = e / (2 * (1 + nu))
    D = np.zeros((6, 6))
    D[:3, :3] = lam
    D[np.arange(3), np.arange(3)] += 2 * mu
    D[3:, 3:] = np.eye(3) * mu
    return D


def bary_grads(X):
    """X: (E, 4, 3) corners -> gradients of the barycentric coordinates (E, 4, 3), volumes."""
    J = np.stack([X[:, 1] - X[:, 0], X[:, 2] - X[:, 0], X[:, 3] - X[:, 0]], axis=2)  # columns
    vol = np.linalg.det(J) / 6.0
    Ji = np.linalg.inv(J)  # rows: grads of L1, L2, L3
    g = np.zeros((len(X), 4, 3))
    g[:, 1:] = Ji
    g[:, 0] = -Ji.sum(axis=1)
    return g, vol


def shape_grads(g, L):
    """g (E,4,3), L (4,) barycentric -> dN (E,10,3)."""
    dN = np.zeros((g.shape[0], 10, 3))
    for i in range(4):
        dN[:, i] = (4 * L[i] - 1) * g[:, i]
    for m, (a, b) in enumerate(EDGES):
        dN[:, 4 + m] = 4 * (L[b] * g[:, a] + L[a] * g[:, b])
    return dN


def bmat(dN):
    E = dN.shape[0]
    B = np.zeros((E, 6, 30))
    for n in range(10):
        x, y, z = dN[:, n, 0], dN[:, n, 1], dN[:, n, 2]
        c = 3 * n
        B[:, 0, c] = x
        B[:, 1, c + 1] = y
        B[:, 2, c + 2] = z
        B[:, 3, c] = y
        B[:, 3, c + 1] = x
        B[:, 4, c + 1] = z
        B[:, 4, c + 2] = y
        B[:, 5, c] = z
        B[:, 5, c + 2] = x
    return B


QA, QB = 0.5854101966249685, 0.1381966011250105
QUAD = [np.array([QA, QB, QB, QB]), np.array([QB, QA, QB, QB]), np.array([QB, QB, QA, QB]), np.array([QB, QB, QB, QA])]


def solve(P, T, tag, load, e=E_MOD, nu=NU):
    X, T10, _ = quadratic(P, T)
    n = len(X)
    D = elastic(e, nu)
    g, vol = bary_grads(P[T])
    Ke = np.zeros((len(T), 30, 30))
    for L in QUAD:
        B = bmat(shape_grads(g, L))
        Ke += 0.25 * vol[:, None, None] * np.einsum("eki,kl,elj->eij", B, D, B)
    dof = (3 * T10[:, :, None] + np.arange(3)[None, None, :]).reshape(len(T), 30)
    rows = np.repeat(dof, 30, axis=1).ravel()
    cols = np.tile(dof, (1, 30)).ravel()
    vals = Ke.reshape(len(T), 900).ravel()
    N = 3 * n
    keys = rows.astype(np.int64) * N + cols
    uk, inv = np.unique(keys, return_inverse=True)
    vals = np.bincount(inv, weights=vals)
    r_, c_ = uk // N, uk % N
    # Boundary faces (corner triangles) with their T6 nodes.
    faces = {}
    for e_, t in enumerate(T):
        for fi, f in enumerate(FACES):
            k = tuple(sorted(t[list(f)]))
            faces[k] = None if k in faces else (e_, fi)
    bnd = [v for v in faces.values() if v is not None]
    F = np.zeros(N)
    fixed = np.zeros(N, bool)
    tris = []
    loaded = []
    for e_, fi in bnd:
        f = FACES[fi]
        a, b, c = (P[T[e_, i]] for i in f)
        nrm = np.cross(b - a, c - a)
        area = 0.5 * np.linalg.norm(nrm)
        nrm = nrm / (2 * area)
        cen = (a + b + c) / 3
        tg = tag(cen, nrm)
        tris.append((T[e_, f[0]], T[e_, f[1]], T[e_, f[2]], tg))
        mids = []
        for (i, j) in [(f[0], f[1]), (f[1], f[2]), (f[0], f[2])]:
            m = [4 + q for q, ed in enumerate(EDGES) if set(ed) == {i, j}][0]
            mids.append(T10[e_, m])
        nodes6 = [T10[e_, i] for i in f] + mids
        if tg == 1:
            for q in nodes6:
                fixed[3 * q:3 * q + 3] = True
        if tg in (2, 3):
            loaded.append((nodes6, area, nrm))
    if load[0] == "force":
        total = sum(a for _, a, _ in loaded)
        t = np.array(load[1]) / total
        for nodes6, area, _ in loaded:
            for q in nodes6[3:]:  # uniform traction on a T6: the mid nodes take a third each
                F[3 * q:3 * q + 3] += t * area / 3
    else:
        for nodes6, area, nrm in loaded:
            for q in nodes6[3:]:
                F[3 * q:3 * q + 3] += -load[1] * nrm * area / 3
    # Constrained CG (fixed dofs zero).
    free = ~fixed
    keep = free[r_] & free[c_]
    rr, cc, vv = r_[keep], c_[keep], vals[keep]
    diag = np.zeros(N)
    np.add.at(diag, rr[rr == cc], vv[rr == cc])
    diag[~free] = 1.0

    def mv(x):
        y = np.bincount(rr, weights=vv * x[cc], minlength=N)
        y[~free] = 0.0
        return y

    u = np.zeros(N)
    b = F * free
    r = b - mv(u)
    z = r / diag
    p = z.copy()
    rz = r @ z
    bn = np.linalg.norm(b)
    it = 0
    while np.linalg.norm(r) > 1e-10 * bn and it < 20000:
        Ap = mv(p)
        al = rz / (p @ Ap)
        u += al * p
        r -= al * Ap
        z = r / diag
        rz2 = r @ z
        p = z + (rz2 / rz) * p
        rz = rz2
        it += 1
    return dict(X=X, T10=T10, P=P, T=T, u=u.reshape(-1, 3), D=D, tris=tris, iters=it, dofs=int(free.sum()))


def locate(sol, p, tol=1e-7):
    """Elements containing p, with p's barycentric coordinates in each."""
    P, T = sol["P"], sol["T"]
    if "grads" not in sol:
        sol["grads"] = bary_grads(P[T])[0]
        sol["lo"] = P[T].min(axis=1)
        sol["hi"] = P[T].max(axis=1)
    p = np.asarray(p, float)
    cand = np.where(np.all(sol["lo"] - 1e-6 <= p, axis=1) & np.all(sol["hi"] + 1e-6 >= p, axis=1))[0]
    out = []
    for e in cand:
        g = sol["grads"][e]
        L = 1.0 + np.zeros(4)
        L[1:] = g[1:] @ (p - P[T[e, 0]])
        L[0] = 1.0 - L[1:].sum()
        if np.all(L >= -tol):
            out.append((e, L))
    assert out, f"probe {p} is outside the part"
    return out


def probe(sol, kind, p):
    hits = locate(sol, p)
    if kind in ("ux", "uy", "uz"):
        c = "xyz".index(kind[1])
        e, L = hits[0]
        Nv = np.array([L[i] * (2 * L[i] - 1) for i in range(4)] + [4 * L[a] * L[b] for a, b in EDGES])
        return float(Nv @ sol["u"][sol["T10"][e], c])
    vms = []
    for e, L in hits:
        g = sol["grads"][e][None]
        B = bmat(shape_grads(g, L))[0]
        s = sol["D"] @ (B @ sol["u"][sol["T10"][e]].ravel())
        vm = math.sqrt(0.5 * ((s[0] - s[1]) ** 2 + (s[1] - s[2]) ** 2 + (s[2] - s[0]) ** 2) + 3 * (s[3] ** 2 + s[4] ** 2 + s[5] ** 2))
        vms.append(vm)
    return float(np.mean(vms))


# --------------------------------------------------------------------------------- output


def write_surface(name, sol, load, probes, values, changes, note):
    P = sol["P"]
    used = sorted({i for t in sol["tris"] for i in t[:3]})
    remap = {old: k for k, old in enumerate(used)}
    lines = [f"# {name}: reference surface, load and probes written by tools/fea_reference/reference.py",
             f"# {note}",
             "# probe <name> <ux|uy|uz|vm> <x> <y> <z> <reference value> <% change from the coarser reference mesh>",
             f"material {E_MOD} {NU}"]
    if load[0] == "force":
        lines.append("load force 2 {} {} {}".format(*load[1]))
    else:
        lines.append(f"load pressure 3 {load[1]}")
    lines.append("support fixed 1")
    for (pn, kind, p), v, ch in zip(probes, values, changes):
        lines.append(f"probe {pn} {kind} {p[0]} {p[1]} {p[2]} {v:.6g} {ch:.3f}")
    for i in used:
        lines.append("v {:.9g} {:.9g} {:.9g}".format(*P[i]))
    for a, b, c, tg in sol["tris"]:
        lines.append(f"f {remap[a]} {remap[b]} {remap[c]} {tg}")
    with open(os.path.join(OUT, f"{name}.surf"), "w") as fh:
        fh.write("\n".join(lines) + "\n")


def closed_forms():
    """The solver against closed forms, so its own error is known."""
    # Cantilever 60 x 12 x 6 with 20 N: Euler-Bernoulli + Timoshenko shear.
    I = 12 * 6 ** 3 / 12
    G = E_MOD / (2 * (1 + NU))
    delta = 20 * 60 ** 3 / (3 * E_MOD * I) + 20 * 60 / (5 / 6 * G * 12 * 6)
    sigma = 20 * 30 * 3 / I
    # Lame, open thick cylinder 10..14 under 1 MPa: hoop at the bore, radial growth at the outside.
    a, b, p = 10.0, 14.0, 1.0
    hoop_in = p * (b * b + a * a) / (b * b - a * a)
    vm_in = math.sqrt(hoop_in ** 2 + p ** 2 + hoop_in * p)
    ur_out = p * a * a * b * (2.0) / (E_MOD * (b * b - a * a))  # plane stress: u(b) = 2 p a^2 b / (E (b^2 - a^2))
    return {"bracket": {"tip_uz": -delta, "mid_top_vm": sigma}, "tube": {"inner_vm": vm_in, "outer_ur": ur_out}}


def main():
    fine = "--fine" in sys.argv
    os.makedirs(OUT, exist_ok=True)
    cf = closed_forms()
    table = []
    for name, make in PARTS:
        levels = [2, 3] if fine else [1, 2]
        res = []
        for f in levels:
            t0 = time.time()
            P, T, tag, load, probes = make(f)
            sol = solve(P, T, tag, load)
            vals = [probe(sol, k, p) for _, k, p in probes]
            res.append((f, len(T), sol["dofs"], sol["iters"], time.time() - t0, vals, sol, load, probes))
            print(f"{name} level {f}: {len(T)} tets, {sol['dofs']} dofs, {sol['iters']} CG iterations, {time.time() - t0:.1f} s", flush=True)
        coarse, finest = res[0], res[-1]
        note = f"reference: {finest[1]} T10 tets, {finest[2]} dofs (coarser level {coarse[1]} tets differs by at most {max(abs(a - b) / max(abs(b), 1e-12) for a, b in zip(coarse[5], finest[5])) * 100:.2f}%)"
        changes = [abs(a - b) / max(abs(b), 1e-12) * 100 for a, b in zip(coarse[5], finest[5])]
        write_surface(name, finest[6], finest[7], finest[8], finest[5], changes, note)
        for (pn, kind, _), vc, vf in zip(finest[8], coarse[5], finest[5]):
            closed = cf.get(name, {}).get(pn)
            table.append((name, pn, kind, vc, vf, closed))
    print("\npart        probe              kind  coarse        fine          change   closed form")
    for name, pn, kind, vc, vf, closed in table:
        ch = abs(vc - vf) / max(abs(vf), 1e-12) * 100
        cs = f"{closed:.5g} ({(vf - closed) / closed * 100:+.2f}%)" if closed is not None else ""
        print(f"{name:11s} {pn:18s} {kind:4s}  {vc:12.6g}  {vf:12.6g}  {ch:6.2f}%  {cs}")


if __name__ == "__main__":
    main()
