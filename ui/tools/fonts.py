import sys
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
src, out = sys.argv[1], sys.argv[2]
fonts = {
  "Figtree": (f"{src}/@fontsource-variable/figtree/files/figtree-latin-wght-normal.woff2", [400,500,560,600,650,700]),
  "JetBrainsMono": (f"{src}/@fontsource-variable/jetbrains-mono/files/jetbrains-mono-latin-wght-normal.woff2", [400,500,600]),
}
for name,(path,weights) in fonts.items():
    for w in weights:
        f = TTFont(path)
        inst = instantiateVariableFont(f, {"wght": w}, updateFontNames=False)
        inst.flavor = None
        inst.save(f"{out}/{name}-{w}.ttf")
        print(name, w)
