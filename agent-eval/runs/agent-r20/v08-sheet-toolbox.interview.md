# v08-sheet-toolbox

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the messages should have said**
- **False bend line (the worst one).** The exporter joined the left and right tab bend lines into one across the pan's floor. `makeable` still passed and N0760 said "bends it takes". The exporter should never join bend lines across material that isn't bent there. Failing that, it should warn: "bend line crosses the flat floor". My fix was a hack: moving one pair of tabs by 0.02 mm.
- **Pan strength.** `assembly_safety` was skipped as "too thin or finely curved", which rules it out for an ordinary sheet tray. `safety_factor(pan)` took the riveted tabs as loose and never said so. It should say: "tabs1 is not joined to long1; the rivets there are ignored".
- **FEA size.** Similar versions of the pan were estimated at about 340,000 pieces or solved with about 100,000, and I couldn't tell why. One build gave no result, then the next render solved the same check.
- **Bend relief.** The sheet topic gives no recipe for corner relief. My round hole left "a strip 0 mm wide". The message should suggest a square notch.
- **Fixed face.** `fixed grip.body.bottom` took an end face of the `along +x` stroke. The outlines topic may explain this; I only searched it.

**2. What would have shown them**
- **Bend line:** a render of the flat pattern. I found none, so I drew the DXF myself in Python, and even then only spotted the fault when I listed the line coordinates. The digest did hold a clue I missed: "10 bends", where the fixed pan has 12. Bend lengths and positions would have made it plain.
- **Fixed face:** the loads section did show it: "55.9 mm², 1 face, facing -x".

**3. Other confusing points**
- W0526 suggests modelling "what goes in it as a `reference` part". For a riveted lap joint, that is the wrong advice.
- "make `pan` about 1.33× deeper" doesn't help when the peak is at a rivet hole in 1 mm sheet.
- The sheet topic covers rivets in one bullet. It has no example of a riveted corner tab or a hem.
- I found no mention of the K-factor in the topics I searched, and had to work it out from the DXF.
- Identical uprights export as two files, with nothing to say "cut 2 of one".

**4. What I wanted but couldn't do**
- Declare a rivet as a joint within one folded part, so that strength checks use it.
- Use a true symmetry support. `rests` only pushes, so my quarter model wasn't a proper one, and it was too big to solve anyway.
- Ask for a tray with corner tabs, relief and hems in one line, for example as options on `folded_tray`.

**5. The one change that would help most**
Add a flat pattern view to `ploceus render`, with cut and bend lines in different colours and each bend numbered with its length, plus a check that every bend line matches a real bend. The flat pattern is what gets sent to the shop, and it was the output I could check least.
