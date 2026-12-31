# How far to trust the simulation checks

What has been compared with an outside answer, how closely it agrees, and what is only an estimate. As of December 2026.

Each kind of check below was compared with [CalculiX](http://www.calculix.de) on a mesh of its own, or with an exact answer. Then a set of new random designs, frozen before anyone looked at the results, had to come out with no wrong pass and no wrong fail. An answer too close to its limit to be sure of, or one that has not settled, says "not proven", and that is never a pass.

## Proven

| Kind | Compared with | How close | New designs |
|---|---|---|---|
| One metal part, strength and bending | CalculiX; NAFEMS LE1, LE10, LE11; formulas by hand | stress within about 4% (benchmarks 1%); at a held end up to 6% high for solid sections and 25% for thin tubes, the safe side, but up to 11% low there on a wide plate pushed at one spot | 60, each four ways, and 36 with sealed answers |
| Pinned parts, snug or with play | CalculiX; statics by hand | the link within 5%, a lightly loaded fork up to 9% high | 24, each four ways, and 12 with sealed answers |
| One printed part, solid or hollow | CalculiX; statics by hand | stress within about 4%; thin parts up to 21% high where they are held, the safe side | some of the 60, and 34 with sealed answers |
| Bolted parts | CalculiX with solid screws; formulas by hand | within about 5%; a hollow part joined to a plate 30% high, the safe side | 18, and 11 with sealed answers |
| Glued parts | CalculiX | within 1.6%, lightly loaded blocks 5% | 24, each four ways |
| Vibration | CalculiX; NAFEMS FV32 | within 0.7% | 40 |
| Buckling | CalculiX | within 0.4% | 32 |
| Buckling of squat rubber, squeezed by over 3% first | Biot's exact theory; CalculiX | up to 6% low against the theory, within about 6% of CalculiX | 5 |
| Linkages, gears, ratchets, sliders | exact geometry and equations of motion | times within 0.4%, forces within 0.7% | about 1,700 |
| Heat through solids, hottest spot | CalculiX; NAFEMS T2, T3, T4; series by hand | from 1.3% of the rise over the room too cool to 9% too warm, most within 2% | 45 with sealed answers |
| Stress from heat | CalculiX; NAFEMS T1 | within 3% | 40, each three ways |

Known weak spots:

- **Held over part of a face:** a warmed part reads up to 11% low at the edge of what is held. 20% is allowed for there, so close calls say "not proven".
- **A pin a degree crooked in its hole** often gets "not proven", as how it presses does not settle. None passed that should fail.
- **Thin and hollow parts right where they are held or joined** read up to about 30% high, the safe side: such a part can fail though it would hold.
- **Thick hollow prints:** how much the infill itself carries was never measured by anyone we found. None was tested that should pass.
- **Hollow struts** can read 8 to 12% high, which is the safe side.
- **Printed parts** count as weaker across their layers. That rule comes from published test data, and has not been compared with CalculiX.
- **Strengths are averages** of what others measured ([printed plastics](material-sources.md#printed-plastics-how-strong-they-are)), or the least a standard guarantees for some steels and alloys. A weak batch or a poor print holds less: ask for a safety factor that leaves room for it.
- **Hollow prints** were held against [256 beams that others bent until they broke](https://arxiv.org/pdf/2612.14877), nine kinds in three plastics. Walls and infill came out on the safe side. PETG and ABS broke at about the load given here or later (4% under it at worst, 35% over at most). PLA broke 4 to 24% under it: those prints were weaker than the 50 MPa counted on here, which is about the average of printed PLA.

## Only an estimate

These say "only an estimate" and are never a pass: airflow and the warming of air, fatigue (welds too), creep, wear and drops. How fast air cools a part rests on published formulas, compared with OpenFOAM: most cases are within 20%, some less.

## What every answer assumes

- **The model is right.** The loads, what is held and the material are what the design says. Something held by `fixed` does not give at all; a real clamp does.
- **Published material data.** The answer names the material, its grade and what it takes. Your batch or your printer may differ.
- **Screws, inserts and bolts in hollow prints.** What a thread bites is the wall round its hole, and that hangs in the skins and the infill. Against a maker's pull tests of an M6 insert in PLA (SPIROL, 1 to 11 walls at 15% infill, and 2 walls at 15 to 95%), Ploceus says 0.3 to 0.7 of what was measured: safe, and strictest for many walls. Taken for solid, as it was before, it was up to 3.6 times too high.
- **Friction and screws.** Parts that touch rub with the friction the answer gives, dry. Screws are steel of class 8.8 unless their line says otherwise (`brass`, `nylon`, `A2-70`, `12.9`); one of a material with no known screw strength is "not proven". They are tightened as `tight:` says; without it the answer names the guess it used.
- **What the design states counts.** A warm room weakens plastics and metals; one too warm for what is known of a material is "not proven". Welds and glue are in the safety figure, the weakest of them counts. A face that `rests` on something only pushes back: where anything in the assembly is `fixed` it takes nothing sideways, and where all of it only rests, just the face the loads press on grips. A load case that holds nothing gets no answer. A load that repeats or stays on for long needs `fatigue` or `creep` as well, and until the design has it the answer is "not proven". A print that gives no infill counts as 15% filled.
- **A pin in a hole of metal.** The skin right under a pin may give a little: it is shut in there and lies the better for it. So under the strip that is pressed, what pulls or shears counts, and how hard the strip is pressed: up to 2.5 times what the metal yields at where it is hardest, and 0.6 times that over the width of the pin (the second as EN 1993-1-8 has it for pins). A pin that leans lies on the edge of its hole; that edge gives, so the push counts as spread over as much of the hole as is in balance with it, under the same two limits. These are the limits for a pin that has to come out again. In 61 published tests of one bolt in a steel plate (ETH Zurich, four grades) they are reached at half to three quarters of the load that first moved the plate for good, so a bolt that stays where it is may take more than is said here. At half that load Ploceus is within 8% of the same rule worked out by hand. Plastics are judged by all of the stress, as is everything beside the strip.
- **Welds.** A fillet holds two parts along its bead only. Where they touch farther than two leg lengths from any bead (1.2 where the bead is on one side only; a tube welded all round, or a beam along the outside of both flanges, stays one piece), they just press on each other there. (Unless what stands there is solid with a bead on both sides and about as high as those are apart: it cannot tip or bend open.) Each run of bead answers for the force and the bending that go through it, by EN 1993-1-8 or EN 1999-1-1; bending that opens a bead at its root counts. Across an unstiffened flange or the side of a box only the stretch over the web or wall behind counts for what pulls, by EN 1993-1-8, 4.10, where the solve shows the load gathering there. A place two welded parts touch (or nearly: 0.3 mm) with no bead there is not held at all. Narrower joints and butt welds are taken as one piece, a round part in its hole within two leg lengths of its bead. A long weld is looked at stretch by stretch as well, each twelve times as long as the thinner part is thick (40 mm at least), with a quarter let off for what gathers at the ends of a joint: a load on 40 mm of a metre of rail read ten times too well shared by all of it. How long such a stretch is, is our own choice: the codes leave it to the designer. How welded parts ring goes by the beads too, and reads some 10 to 15% under a perfectly clamped edge. On 25 brackets of steel plate pushed down until their weld broke ([Kwan and Grondin 2008](https://doi.org/10.7939/R3Z31NS42), tests of 1972 and 1985), the weld held 1.5 to 3.2 times what `weld_safety` tells without the code's 1.25: it goes by the first stretch of bead to give, and by the least filler a steel is welded with. On 30 welds pulled straight across their line (Ng and others 2002, Gomez and others 2008, in the same report) it held 1.15 to 2.7 times that. Sixteen lapped joints of steel plates welded across the pull, along it and at 45 degrees ([Ng and others 2002](https://ualberta.scholaris.ca/items/4ffde785-8d7c-47a7-9960-2ef54c122dd5), [Deng and others 2003](https://ualberta.scholaris.ca/items/2ca21646-9c2a-4983-af73-d7e7e51360b3)) held 2.1 to 3.9 times that, where the code's hand formula, which leaves out that a lap pulls a little beside its bead, has 1.6 to 3.1.
- **Glue.** A data sheet's strength is the mean over a lap of 12.5 mm, so glue is judged by its stress over that much of it, where that is most, and never over more. In twelve published laps (epoxies on steel and aluminium, 12.5 to 100 mm long) that is 0.5 to 1.1 of the load they held: least where the glue is on both sides of a strap, most in the longest lap of a brittle one. Tough glues hold more than that on long laps.
- **Left out, and said so.** How glue peels and ages; knocks and wear of gear teeth.
- **No parts of our own tested.** Nearly all of this compares one calculation with another. Only four things were held against published lab tests: pins and bolts pressed on steel plates, glued laps, how metals bear repeated loads, and hollow printed beams.

Test anything that could hurt someone or break something.
