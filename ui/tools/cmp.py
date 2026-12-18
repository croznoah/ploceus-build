# usage: cmp.py old.png new.png x0 y0 x1 y1 out.png  (coords in CSS px of the old shot)
import sys
from PIL import Image
old = Image.open(sys.argv[1]).convert("RGB")
new = Image.open(sys.argv[2]).convert("RGB")
x0, y0, x1, y1 = map(int, sys.argv[3:7])
s = new.width / old.width
a = old.crop((x0, y0, x1, y1))
b = new.crop((int(x0 * s), int(y0 * s), int(x1 * s), int(y1 * s))).resize(a.size, Image.LANCZOS)
k = max(1, int(900 / a.width))
a = a.resize((a.width * k, a.height * k), Image.NEAREST); b = b.resize(a.size, Image.NEAREST)
out = Image.new("RGB", (a.width, a.height * 2 + 6), (255, 0, 0))
out.paste(a, (0, 0)); out.paste(b, (0, a.height + 6))
out.save(sys.argv[7])
