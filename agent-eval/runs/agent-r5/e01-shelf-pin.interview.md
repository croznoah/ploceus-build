# e01-shelf-pin

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Stub on the peg:** this was my mistake. My flattening cut stopped at x=0, but the peg started at x=1. W0751 and W0754 reported the symptoms ("needs support under 218.9 mm²", "1.4 mm² of bed") and suggested printing on `-y`. Better: "a 0.4 mm bump at x 0..1 holds `rest.top` off the bed; extend `level`". The suggested fix also said "as written it does not build here", which is little help.
   - **Strength result jumped:** at the same 10 kg, the safety factor went from 4.03 to 0.796 after I removed that tiny stub. The first pass was misleading, and nothing said the beam-bending check had not been applied. It should say so, and state whether that check counts the leg's support. I couldn't tell.
   - **Load:** I then shortened the rest and also halved my assumed load to 5 kg. I gave you both results, but should have said plainly that I had lowered it.

2. **What showed it**
   - **Stub:** the front render showed it, as did the digest's height of 14.4 mm instead of 14. The `min_wall` failure gave its exact location.
   - **Strength jump:** no view showed it. A "changed since last build" line would have.

3. **Confusing or missing**
   - **Print advice conflicts:** N0604 suggests `print: -y`, while the 10 kg failure suggests `print: -x`. My reply said the layers run along the peg, but left out N0604's warning that the load path through the leg crosses them.
   - **Docs path:** `ploceus docs` lists `cli`, and the next words say "full topic references live at" a path. I tried `ploceus-cli/SKILL.md` and it doesn't exist. The separate topic list does omit it.
   - **Repetition:** the same notes were printed for all four identical pins.

4. **What I couldn't do:** I wanted to say "four copies on one print plate", but only did a quick search and found no way. I spaced four parts by hand and never checked how they export. I also didn't model the bookcase hole, so nothing tested the 5.0 mm fit.

5. **Most useful change:** make strength checks always report both the FEA and beam-bending results, or say why one was skipped. A tiny shape change shouldn't silently turn a fail into a pass.
