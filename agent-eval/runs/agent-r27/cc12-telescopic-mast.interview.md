# cc12-telescopic-mast

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the tools said**
- **Missing head-bolt hole in stage 3 (my mistake).** W0584 said "no room for the lock nut… `head` is in its way" and W0581 said "use a 7 mm screw, or make the hole in `stage3` deeper". Both were symptoms. Better: "`stage3` has no hole on the axis of `head.pin`; the bolt hits its wall at y = -12.5".
- **Cable cut missed the well (my mistake).** I put `spin 45` on a box placed off-centre, expecting it to turn about the mast. The quick reference does say "about its own axis". The build only hinted at the error, through 41.9 ml of standing water and an odd extent in W0751. A note that `foot.cable` does not open into `foot.well` would help.
- **Foot strength was unsteady.** In the `main` case it went from 3.2 to 1.85 with the same loads, after I had changed only the cable cut. The peak was at a held screw hole, and the note says "peak stress may still change". That belongs in the PASS/FAIL line. I blamed the diagonal gust in my progress message, but `main` had dropped as well.
- **The final foot figure mixes two changes.** I enlarged the foot and added `rests` together, so I can't say how much of the rise from 2.41 to 8.35 came from each. A note on what `rests` contributes would help.

**2. What would have shown them**
- A section at x=0 through the head would have shown the missing hole, and one through the foot along the cable would have shown the bad cut. I took neither before fixing them.
- The default four views were no use here: the 1.9 m guys shrank the mast to a thin line. Framing the made parts would fix that.

**3. Other confusing points**
- W0529 says a nut "cannot sit flat there" where the hole merely crosses the tube bore. The hardware note showed the nut seated on the outer pad. It also flagged `clamp2` but not the similar `clamp1`.
- W0763's fix for a bought tube was "70 mm wide or more", which makes no sense for extrusion.
- W0763 named only `stage1`, so I guessed that the other tubes needed accepting too and got W0591.
- `--detail all` was so long that the shell cut off its start, including the check results.

**4. What I could not write**
- `weighs (inst_g / 1000) kg` was refused with E0108. The `inst_g` param therefore changes the load sums but not the instrument's modelled weight.
- I found no way to load the whole guyed mast as one structure, with wind along the tubes and wires that only pull. I may have missed one, as I didn't read the sims topic. I used hand formulas and put estimated forces on each part.

**5. The single most useful change**
Make bolt checks name every part on the bolt's axis that has no hole. That was the most serious error here, and the messages pointed to the wrong fix.
