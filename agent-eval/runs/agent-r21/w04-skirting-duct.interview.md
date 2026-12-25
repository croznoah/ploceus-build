# w04-skirting-duct

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Loop names (E0303, my only build error):** I wrote `for s in [-1, 1]` with `groove[s]`. Your instructions already show the right form, `for i, s in [-1, 1]`, so this was my slip. The fix only offers `for i in 1..5 … (i - 3) * 10`; for a list with negatives it should suggest `for i, s in [-1, 1]`.
   - **Joint too tight:** `design.weave` built with 0 warnings while the key had only 0.1 mm of play in places. W0755 (first-layer flare) appeared only once I built a second base beside it. Its message and fix were good. The digest could say: "`tab` and `socket` look like a joint between copies; fit not checked".
   - **Lid travel (W0570):** the same snap passes at 14 mm depth (N0300) but warns at 20 mm, because contact runs "past the 15 mm snap window". The fix should say first that a long snap can trigger this with nothing wrong. I tried changing `range`, which didn't help, and left the warning for deeper versions.

2. **Would a view have shown them?** For the joint, yes: a back view of two joined pieces, or a gap line for the piece against its own copy. No normal view of the single piece shows it. The digest already showed the other two.

3. **Confusing or missing**
   - N0604 suggests printing the lid on its end: "lying on its -x side (`print: -x`) the layers run along it". It doesn't mention that this means a 200 mm tall, thin print.
   - The wood screw search gives a "buy it" line but no matching hole. I chose `hole(d: 4, csk: 7.6)` myself.
   - My first screw position was a param that could put holes off the end of a short piece. I spotted that by reading, and hadn't run a sweep that might have caught it.

4. **What I couldn't do:** I didn't find a way to place a shifted copy of a finished part, so I made the second base with a Python text replace. I didn't search the docs for one, so it may exist. I also didn't find a check for the force needed to pull the lid off; `flex_strain` only covers the bending.

5. **Best single change:** a check that places a part against its own copy, such as `check joins(base, shift: {x: length})`, reporting overlap, clearance and first-layer flare. Anything modular needs this.
