#!/usr/bin/env python3
"""Writes Keys.ttf: the Command sign, which none of the app's fonts has.

It is drawn here, as tall as Figtree's capitals and about as heavy as its medium weight.
"""
import math
import pathlib
import struct

UPM, CAPS, STROKE, SIDE = 1000, 700, 74, 60


def contours():
    # On a grid of 18: a square of 6, and a loop of radius 3 at each corner.
    unit = (CAPS - STROKE) / 18
    half = STROKE / 2
    at = lambda x, y: (SIDE + half + x * unit, half + y * unit)
    out = []
    for a, b in ((6, 0), (12, 0)):
        (x, y), (_, y2) = at(a, 3), at(a, 15)
        out.append([(x - half, y), (x - half, y2), (x + half, y2), (x + half, y)])
        (x, y), (x2, _) = at(3, a), at(15, a)
        out.append([(x, y - half), (x, y + half), (x2, y + half), (x2, y - half)])
    # Three quarters of a ring: all but the one that faces the square.
    for cx, cy, start in ((3, 3, 90), (15, 3, 180), (15, 15, 270), (3, 15, 0)):
        ox, oy = at(cx, cy)
        arc = lambda r: [(ox + r * math.cos(math.radians(start + k * 270 / 36)), oy + r * math.sin(math.radians(start + k * 270 / 36))) for k in range(37)]
        r = 3 * unit
        out.append((arc(r + half) + arc(r - half)[::-1])[::-1])
    return [[(round(x), round(y)) for x, y in c] for c in out]


def glyph(cs):
    pts = [p for c in cs for p in c]
    xs, ys = [p[0] for p in pts], [p[1] for p in pts]
    ends, n = [], -1
    for c in cs:
        n += len(c)
        ends.append(n)
    data = struct.pack(">hhhhh", len(cs), min(xs), min(ys), max(xs), max(ys))
    data += struct.pack(f">{len(ends)}HH", *ends, 0) + b"\x01" * len(pts)
    for axis in (xs, ys):
        data += b"".join(struct.pack(">h", b - a) for a, b in zip([0] + axis, axis))
    return data + b"\0" * (-len(data) % 4), (min(xs), min(ys), max(xs), max(ys)), len(pts)


def main():
    cs = contours()
    g, (x0, y0, x1, y1), n = glyph(cs)
    wide = x1 + SIDE
    up, down = 950, -250
    seg = struct.pack(">HHHHHHH2H H2H2h2H".replace(" ", ""), 4, 32, 0, 4, 4, 1, 0, 0x2318, 0xFFFF, 0, 0x2318, 0xFFFF, 1 - 0x2318, 1, 0, 0)
    text = "Ploceus Keys".encode("utf-16-be")
    names = [(1, text), (2, "Regular".encode("utf-16-be")), (4, text), (6, "PloceusKeys".encode("utf-16-be"))]
    off, recs, strings = 0, b"", b""
    for k, s in names:
        recs += struct.pack(">6H", 3, 1, 0x409, k, len(s), off)
        strings, off = strings + s, off + len(s)
    tables = {
        b"OS/2": struct.pack(">HhHHH11h10s4L4s3H3hHH", 4, wide, 500, 5, 0, *[0] * 11, b"\0" * 10, 0, 0, 0, 0, b"PLOC", 0x40, 0x2318, 0x2318, up, down, 0, up, -down) + struct.pack(">2LhhHHH", 1, 0, 500, CAPS, 0, 32, 0),
        b"cmap": struct.pack(">HHHHL", 0, 1, 3, 1, 12) + seg,
        b"glyf": g,
        b"head": struct.pack(">LLLLHHqqhhhhHHhhh", 0x10000, 0x10000, 0, 0x5F0F3CF5, 0, UPM, 0, 0, x0, y0, x1, y1, 0, 8, 2, 1, 0),
        b"hhea": struct.pack(">LhhhHhhhhhhhhhhhH", 0x10000, up, down, 0, wide, 0, 0, x1, 1, *[0] * 7, 2),
        b"hmtx": struct.pack(">HhHh", 500, 0, wide, x0),
        b"loca": struct.pack(">3L", 0, 0, len(g)),
        b"maxp": struct.pack(">L14H", 0x10000, 2, n, len(cs), *[0] * 2, 1, *[0] * 8),
        b"name": struct.pack(">3H", 0, len(names), 6 + len(recs)) + recs + strings,
        b"post": struct.pack(">LLhhLLLLL", 0x30000, 0, -100, 50, 0, 0, 0, 0, 0),
    }
    total = lambda b: sum(struct.unpack(f">{len(b) // 4}L", b)) & 0xFFFFFFFF
    head, body, at = b"", b"", 12 + 16 * len(tables)
    for tag, b in sorted(tables.items()):
        padded = b + b"\0" * (-len(b) % 4)
        head += tag + struct.pack(">LLL", total(padded), at + len(body), len(b))
        body += padded
    k = int(math.log2(len(tables)))
    font = struct.pack(">LHHHH", 0x10000, len(tables), 16 << k, k, 16 * (len(tables) - (1 << k))) + head + body
    mark = font.index(b"\x5f\x0f\x3c\xf5") - 4
    font = font[:mark] + struct.pack(">L", (0xB1B0AFBA - total(font)) & 0xFFFFFFFF) + font[mark + 4 :]
    pathlib.Path(__file__).with_name("Keys.ttf").write_bytes(font)


main()
