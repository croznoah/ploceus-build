#!/usr/bin/env python3
"""Draws the start page's picture (assets/home-art.svg): a gear, washers and screws
exploded over a plate. Colours are left as var(--name); `home.rs` fills them in per theme.

    python3 ui/tools/home_art.py > ui/assets/home-art.svg

The view is 2:1 dimetric: a point on the ground at radius r and angle a lands at
(r cos a, r sin a / 2), and height goes straight up.
"""
from math import cos, sin, pi, hypot

W, H = 660, 520
CX = 330  # the axis everything is stacked on
out = []
add = out.append


def f(v):
    return f"{v:.1f}".rstrip("0").rstrip(".")


def poly(pts, close=True):
    return "M" + "L".join(f"{f(x)} {f(y)}" for x, y in pts) + ("Z" if close else "")


def disc(x, y, r):
    """A circle on the ground, as a path."""
    return f"M{f(x - r)} {f(y)}a{f(r)} {f(r / 2)} 0 1 0 {f(2 * r)} 0a{f(r)} {f(r / 2)} 0 1 0 {f(-2 * r)} 0Z"


def wall(x, y, r, h):
    """The side of a cylinder whose top is at y."""
    return f"M{f(x - r)} {f(y)}a{f(r)} {f(r / 2)} 0 0 0 {f(2 * r)} 0v{f(h)}a{f(r)} {f(r / 2)} 0 0 1 {f(-2 * r)} 0Z"


def shape(d, fill, edge="edge", w=1.5, extra=""):
    line = f' stroke="var(--{edge})" stroke-width="{w}" stroke-linejoin="round"' if edge else ""
    add(f'<path d="{d}" fill="{fill}"{line}{extra}/>')


def line(x0, y0, x1, y1, extra=""):
    add(f'<path d="M{f(x0)} {f(y0)}L{f(x1)} {f(y1)}" stroke="var(--rule)" stroke-width="1.5"{extra}/>')


def dashed(x, y0, y1):
    line(x, y0, x, y1, ' stroke-dasharray="7 6"')


clips = 0


def bore(x, y, r, depth, inside, edge="edge", floor=None):
    """A round hole: its wall, and through it what is behind (`floor`) when it isn't deep."""
    global clips
    clips += 1
    add(f'<clipPath id="b{clips}"><path d="{disc(x, y, r)}"/></clipPath>')
    shape(disc(x, y, r), inside, None)
    if floor:
        add(f'<path d="{disc(x, y + depth, r)}" fill="{floor}" stroke="var(--{edge})" stroke-width="1.2" clip-path="url(#b{clips})"/>')
    shape(disc(x, y, r), "none", edge)


def ring(x, y, r, h, hole, depth, floor, metal="m", edge="edge"):
    shape(wall(x, y, r, h), f"url(#{metal}-side)", edge)
    shape(disc(x, y, r), f"url(#{metal}-top)", edge)
    bore(x, y, hole, depth, f"url(#{metal}-bore)", edge, floor)


def cross(x, y):
    line(x - 9, y, x + 9, y)
    line(x, y - 9, x, y + 9)


def plate_outline(cy, half, round_):
    """A rounded square on the ground, its corners pointing left, right, front and back."""
    pts = []
    c = (half - round_) * 2 ** 0.5
    for k in range(4):
        a = k * pi / 2
        for i in range(13):
            b = a - pi / 4 + i / 12 * pi / 2
            pts.append((CX + c * cos(a) + round_ * cos(b), cy + (c * sin(a) + round_ * sin(b)) / 2))
    return pts


def gear_outline(cy, teeth, root, tip):
    pts = []
    for k in range(teeth):
        a = (k + 0.5) * 2 * pi / teeth + pi / 2
        p = 2 * pi / teeth
        for r, d in ((root, -0.29), (tip - 3, -0.19), (tip, -0.15), (tip, 0.15), (tip - 3, 0.19), (root, 0.29)):
            pts.append((CX + r * cos(a + d * p), cy + r * sin(a + d * p) / 2))
    return pts


def mix(a, b, k):
    return "#" + "".join(f"{round(int(a[i:i+2], 16) * (1 - k) + int(b[i:i+2], 16) * k):02x}" for i in (1, 3, 5))


def lin(name, stops, x2=1, y2=0):
    s = "".join(f'<stop offset="{o}" stop-color="{c}"/>' for o, c in stops)
    add(f'<linearGradient id="{name}" x1="0" y1="0" x2="{x2}" y2="{y2}">{s}</linearGradient>')


add(f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}" fill="none">')
add("<title>A gear, washers and screws exploded over a plate</title><!-- Drawn by tools/home_art.py -->")
add("<defs>")
lin("m-top", [(0, "var(--top0)"), (1, "var(--top1)")], 1, 1)
lin("m-side", [(0, "var(--side1)"), (0.28, "var(--side0)"), (0.6, "var(--side2)"), (1, "var(--side1)")])
lin("m-bore", [(0, "var(--side2)"), (1, "var(--side0)")])
lin("g-top", [(0, "#ffda4d"), (1, "#fdc012")], 1, 1)
lin("g-side", [(0, "#f0a800"), (0.3, "#ffd23a"), (0.65, "#e59a00"), (1, "#f5b310")])
lin("g-bore", [(0, "#cf8200"), (1, "#f6b31a")])
lin("p-side", [(0, "var(--side0)"), (0.5, "var(--side1)"), (0.52, "var(--side2)"), (1, "var(--side1)")])
add('<radialGradient id="fade"><stop offset=".35" stop-color="#fff"/><stop offset="1" stop-color="#000"/></radialGradient>')
add(f'<mask id="ground" maskUnits="userSpaceOnUse" x="0" y="0" width="{W}" height="{H}"><ellipse cx="{CX}" cy="330" rx="330" ry="190" fill="url(#fade)"/></mask>')
add('<filter id="soft" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="13"/></filter>')
add("</defs>")

# The ground: a grid that fades out.
CELL = 47
d = ""
for k in range(-14, 15):
    x = CX + k * CELL
    d += f"M{f(x - 400)} {f(330 - 200)}L{f(x + 400)} {f(330 + 200)}M{f(x + 400)} {f(330 - 200)}L{f(x - 400)} {f(330 + 200)}"
add(f'<g mask="url(#ground)"><path d="{d}" stroke="var(--grid)" stroke-width="1.2"/></g>')

# The plate, and the shadows under it and under the gear.
PY, T = 312, 15
top = plate_outline(PY, 148, 17)
add(f'<path d="{poly([(x, y + T + 14) for x, y in top])}" fill="var(--shade)" opacity=".5" filter="url(#soft)"/>')
right = max(range(len(top)), key=lambda i: top[i][0])
left = min(range(len(top)), key=lambda i: top[i][0])
front = top[right:left + 1]
shape(poly(front + [(x, y + T) for x, y in reversed(front)]), "url(#p-side)")
shape(poly(top), "url(#m-top)")
add(f'<ellipse cx="{CX}" cy="{PY - 4}" rx="86" ry="42" fill="var(--shade)" opacity=".75" filter="url(#soft)"/>')
R = 165
for x, y in ((CX - R, PY), (CX + R, PY), (CX, PY + R / 2)):
    bore(x, y, 13, 6, "url(#m-bore)", floor="var(--top1)")
ring(CX, PY - 11, 60, 11, 31, 11, "var(--top1)")

# What the dashed lines run through is drawn over them.
dashed(CX, 342, 498)
dashed(CX, 34, 130)
for x in (CX - R, CX + R):
    dashed(x, 92, 360)

# The gear.
GY, GT, TEETH = 186, 34, 20
g = gear_outline(GY, TEETH, 110, 130)
quads = []
for i, a in enumerate(g):
    b = g[(i + 1) % len(g)]
    # Its outward normal on the ground (the outline runs clockwise on screen).
    nx, ny = (b[1] - a[1]) * 2, -(b[0] - a[0])
    if ny <= 0.01:
        continue
    n = hypot(nx, ny)
    lit = max(0.0, min(1.0, 0.5 - 0.5 * (nx / n)))  # light from the left
    quads.append(((a[1] + b[1]) / 2, a, b, mix("#d98c00", "#ffc824", lit)))
for _, a, b, c in sorted(quads, key=lambda q: q[0]):
    shape(poly([a, b, (b[0], b[1] + GT), (a[0], a[1] + GT)]), c, "gold", 1.2)
shape(poly(g), "url(#g-top)", "gold")
for k in range(6):
    a = pi / 6 + k * pi / 3
    bore(CX + 73 * cos(a), GY + 73 * sin(a) / 2, 20, 30, "url(#g-bore)", "gold")
ring(CX, GY - 8, 42, 8, 23, 12, "#e39a05", "g", "gold")

# The washer above it, and the screws.
ring(CX, 63, 53, 20, 25, 16, "var(--top1)")
for x in (CX - R, CX + R):
    y = 149
    shape(wall(x, y + 8, 8, 23), "url(#m-side)")
    shape(wall(x, y, 19, 11), "url(#m-side)")
    shape(disc(x, y, 19), "url(#m-top)")
    hexa = [(x + 10.5 * cos(k * pi / 3), y + 5.4 * sin(k * pi / 3)) for k in range(6)]
    shape(poly(hexa), "var(--socket)", None)

# Drafting marks: centre crosses, and two dimensions.
cross(CX, 17)
cross(CX + 157, 77)
cross(CX - 253, 214)
x = CX + 232
line(x - 32, 192, x + 18, 217)
line(x - 32, PY + 1, x + 18, PY + 26)
line(x, 209, x, PY + 16)
for y, s in ((209, 1), (PY + 16, -1)):
    add(f'<path d="M{f(x - 6)} {f(y + 12 * s)}L{x} {y}L{f(x + 6)} {f(y + 12 * s)}" stroke="var(--rule)" stroke-width="1.5" stroke-linejoin="round"/>')
ax, ay, bx, by = CX - 206, PY + T, CX, PY + T + 103
for x, y in ((ax, ay), (bx, by)):
    line(x - 12, y + 6, x - 54, y + 27)
line(ax - 40, ay + 20, bx - 40, by + 20)
add("</svg>")
print("\n".join(out))
