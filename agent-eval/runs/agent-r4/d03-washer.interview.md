# d03-washer

## Problems

A reviewer passed the design.

## Answer

1. **Problems:** No errors or warnings, and it built first time. The one real ambiguity was in the request: whether 13.5 mm includes the flange. No message or doc caused that. One weakness was my own: I wrote `check height(spacer) == 13.5` instead of `== length`, so changing the parameter breaks the check. `width == 30` has the same flaw. A note could say: "check repeats the value of param `length`; write `== length`".

2. **Would a view have shown it?** The digest already showed the length split: "barrel cylinder d22 h11.5" and "z 0..13.5". The front view showed it too. Nothing pointed out the hard-coded checks.

3. **Confusing or misleading:**
   - "keeps 0.8 ml of water standing after a rinse (13.5 mm deep)" is misleading for an open through-hole. The volume matches the bore, so it seems to treat the table as a plug. It should say "only while standing flat on a surface", or leave out through-holes.
   - "M8 through `spacer.bore` x1 go into nothing in the design (as screws into a wall should)" is hard to read. Better: "No mating part is modelled for this M8 bolt; fine for a standalone part."
   - I asked for `--section y=0` and got four views. The right and top views added little.
   - The guidance says to test every part that carries weight, but doesn't say what to do for a spacer squeezed by a bolt with no stated load. I skipped the check and said so. Nothing in the output mentioned clamping or creep.

4. **What I couldn't do:** Nothing was blocked. I didn't look for a way to check bolt preload or creep, so I can't say whether one exists. I also opened none of the topic docs, so I can't judge them.

5. **Most useful single change:** Make the notes fit the part. For a simple standalone spacer, drop or reword the water and "go into nothing" notes, and add a short one on clamping load when a plastic part has a bolt through it.
