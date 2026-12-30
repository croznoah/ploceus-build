# Road to production ready

Updated 2026-12-27: the outside check now comes first. First written 2026-12-26 after a second independent audit. I checked its claims against the code, our saved results and the published benchmarks before changing anything here.

**The approach:** make every verdict honest first, fix the shared cause of the wrong answers, then release one simulation type at a time. Each type is checked against something outside Ploceus.

## Where we are

A random tester made 96 designs, then turned, scaled and reloaded each one. The answers should have stayed consistent.

| Kind | Clean |
|---|---|
| Single and glued parts | 70 of 72 |
| Bolted | 10 of 12 |
| Pinned | 7 of 12 |

Two of the nine faults are honest "not proven" answers. The other seven are inconsistent numbers.

**What those seven did to the verdicts:** I found no design approved that should have failed. Three pinned designs **failed** that look like they should pass. That matters because a false failure sends the agent off to redesign a good part. Every limit was fixed at an easy value though, so this doesn't show that wrong approvals can't happen.

## To do

**The order since 2026-12-27:** compare every type of solid part with CalculiX first, and fix what that shows to be wrong. A pin that agreed with itself however it was turned still had stresses 45% off CalculiX, so agreeing with itself is no longer the goal, only a check.
1. The pin friction fix lands, tested against CalculiX on four pins.
2. All solid types against CalculiX on our own mesh. This tests the solver, loads and joints.
3. The same on CalculiX's own finer mesh, with solid bolts. This tests the mesh.
4. Check off single parts, then glued, pinned and bolted.

Where a proven open source project has a standard way to calculate something, use that same method instead of one of our own. Most of them are GPL and Ploceus is MIT, so take the formulas and write the code ourselves.

If single and glued parts aren't checked off within a few days, rethink the plan. After one failed fix on the same fault, ask for outside help instead of trying again.

### 1. Make every verdict honest
- [x] An answer that hasn't settled is "not proven". Before, its error estimate was tripled and it could still pass.
- [x] A **fail** has to be proven too. Before, only a pass was checked against its possible error.
- [x] Fix the agent's finish check. It counted "not proven" as clean.
- [ ] Refuse any answer whose contact forces still change from one mesh to the next. (That they balance the load is checked already, and false ones cancel out.)
- [x] Add tests that "not proven", "not run" and "estimate" never count as a pass in the command line, the app or the agent.
- [x] Measure how many answers become "not proven", so the rule stays useful. (7 of 744.)

**Done when:** the known faults give a right answer or "not proven", never a wrong pass or fail.
**Cluster:** rerun all 96 designs after each rule change.

### 2. Fix contact on round surfaces
The likely main cause is that contact directions come from the flat sides of the mesh instead of the true round surface. I've already run all four combinations on four faulty pinned designs:

| Strength of the link | Pushed version | Exact directions | Rounder holes | Both |
|---|---|---|---|---|
| 1001, drawn / turned | 3.06 / 2.46 | 3.29 / 3.40 | 3.23 / 3.26 | **3.46 / 3.52** |
| 1004, drawn / turned | 1.44 / 1.60 | 1.63 / 1.60 | 1.58 / not proven | **1.61 / 1.64** |
| 1006, drawn / turned | 2.11 / 0.77 | 2.19 / 1.32 | 2.15 / 2.09 | **2.20 / 2.23** |
| 1002, twice as large | 0.005 or not proven | 0.007 | 3.34 | **3.40** (3.42 at normal size) |

Only both together hold everywhere. This is still an experiment, and consistent isn't the same as correct.
- [x] Put both changes into the kernel.
- [x] Make contact tolerances and stiffness scale with the part. Several were fixed in millimetres.
- [ ] See whether contact areas and pairing, which also use flat triangles, still matter after that.

**Done when:** contact **pressure**, not just total force, is within 2% on Hertz, press fit and flat block cases, and turning or scaling changes nothing beyond the stated error.
**Cluster:** one job per design and variant. No big runs until the small set is clean.

### 3. Tidy the tests
Picking tests by name and tier already exists, so this is small. No rewrite.
- [ ] Split the few giant tests so each part can rerun alone. (The slowest on 2026-12-30: a sunk bolt and a screw in a plain hole, each two bolted designs one after the other, over 25 minutes; ribs on a thin part and a welded frame 17 each.)
- [x] Add topic names (`scripts/check topic joints`): joints, stress, buckling, heat, motion, printing.
- [x] Run last time's failures first (on the cluster).
- [ ] Keep every fault we've found as its own small test. (Done for the ones found since 2026-12-27.)
- [ ] Three curvy parts come back from a STEP file up to 0.005% off in volume or area (`tote`, `fairing`, `holder` in the old agent designs). The loop over all designs found them once it was fast enough to finish.

**Cluster:** topic groups while fixing, the full suite before every push.

### 4. Build the outside reference
The random tester shows that answers are consistent, not that they're right. It also allows a 10% difference, enough to hide a verdict that flips.
- [x] CalculiX on the cluster with **its own finer mesh**, for single and glued parts. The shape is built again from its sizes, so it catches mesh faults too.
- [x] The same for pinned parts.
- [x] And for bolted parts, with bolts modelled as solids.
- [x] Compare verdicts as well as numbers, with limits set close to the answer. (Single and glued: 67 designs with limits 5, 10 and 20% away from CalculiX's answer. Of 334 answers none is wrong and 19 are "not proven", 13 of them where the part is 5% past its limit. Left out: 14 designs that buckle first and three prints, which are judged by direction.)
- [ ] Try stiffer contact in CalculiX too, so its own settings aren't mistaken for the truth.

**Cluster:** one small job per design.

### 5. Check off one type at a time

| Order | Type | Outside check | Done when |
|---|---|---|---|
| 1 | Single parts | our separate reference solver, NAFEMS LE1, LE10, LE11, CalculiX | within 2% on the exact stress each benchmark asks for |
| 2 | Glued parts | joint formulas and CalculiX | within 5% |
| 3 | Pinned | step 2's contact cases and CalculiX | within 5% |
| 4 | Bolted | solid bolts in CalculiX, bolt formulas under the head and at the thread | within 5% |
| Alongside | Vibration | NAFEMS FV32, and FV52 between two widths of its held line (a solid held along a bare line has no exact answer) | within 1% |
| Alongside | Buckling | column formulas, plus an allowance for parts that aren't perfectly straight | within 1% on the ideal case |
| Alongside | Motion | IFToMM problems, Project Chrono | positions within 0.1% |
| Alongside | Heat through solids | NAFEMS T2, T3, T4 | within 1% |
| Alongside | Stress from heat | NAFEMS T1 | within 2% |

**The last step for every type is a set it has never seen (2026-12-29).** Single, pinned and bolted parts and heat through solids were opened again: the rule for which stresses count let some failing parts pass, and comparing with CalculiX through that same rule could not show it. To be checked off again, a type needs, in this order:

1. The known designs and those with answers by hand, on one version with nothing left to fix.
2. That version frozen, then new designs it has never been run on, with shapes picked by someone other than whoever wrote the fix. Their right answers are written down first: by hand where a formula exists, by CalculiX otherwise, with limits close to them.
3. No wrong pass. If there is one, it is fixed, that set counts as seen, and a new one is made.

**Single parts are checked off (2026-12-28).** 60 new random designs, each also turned, doubled in size and at twice the load: 240 solves, no wrong answers, 13 of 528 "not proven", all close to a limit. Where CalculiX on its own mesh read more than about 5% apart, a finer mesh of its own brought it to within about 4%.

**Single metal parts are checked off again (2026-12-30).** A sealed exam: 36 parts nobody had run, their shapes picked and their right answers written down by hand by someone who had no part in the kernel, with limits close to them, half of them over. Not one that should fail passes. 33 are right, 2 say "not proven" and 1 is failed too strictly. Before it, 132 known single and glued parts gave the same 274 answers on that version as on the one before. (Single prints were not in this exam: they are still open.)

**Pinned parts are checked off again (2026-12-30).** The same exam had 12: pins, shafts and lugs, snug and with play, straight and tilting. All 12 right. A lug on a pin a degree crooked says "not proven" at light loads and fails at heavier ones; no load was found at which it wrongly passes.

**Heat through solids is checked off again (2026-12-30).** A sealed exam: 45 designs nobody had run, with watts on flat and round faces, bores, pads and a ball, and faces held at one or two temperatures, their hottest spots worked out beforehand by series, by finite elements on the cross-section or by CalculiX on three meshes, to 0.1% of the rise. Six limits each, 2 to 10% either side: of 270 no wrong pass and no wrong fail; 44 say "not proven", most of them 2% off. The hottest spot is between 1.3% of the rise too cool and 8.8% too warm, 33 of 45 within 2%.
- [ ] Nine of the 45 are warmer than they say they may be off by (2 to 9% of the rise, all on the safe side): a spoked wheel, a ball on a stem, a tapered plug, a split collar, plastic parts warmed on a small face.

**Glued parts are checked off (2026-12-28).** 24 new random designs the same four ways: 96 solves, no wrong answers, 3 of 144 "not proven" (one strut within 1% of its limit). All 24 agree with CalculiX on its own mesh: rods and arms within 1.6%, the lightly loaded end blocks within 5%.

How it began for single parts: five parts already match the separate solver to within 0.30% on movement and 1.80% on stress. The two single parts that looked faulty are settled. Upright 1012 now gives 4.77 or 4.85 when turned (it was 4.24 or 4.85). Lever 1010 is right to change with its size: plastic is judged over a depth of 2 mm, which is less of a larger part.

The outside mesh found one fault so far: beside a bore, a depth of plastic could read up to 18% too high by where the mesh had a point. It is fixed and has its own test.

The published benchmarks are in our tests now (`nafems::`, `nafems_heat::`, `nafems_modal::`): LE1, LE10 and LE11 within 1%, T1 within 1.6%, T2, T3 and T4 within 0.2%, FV32 within 0.05%. LE11 showed another fault: where two round faces meet at a slight angle, the edge between them stayed on flat facets, which made a false peak. Also fixed.

FV52 showed a third: where only a stretch of a flat face is held or loaded (`within`), the elements didn't end where the stretch did, so a coarse mesh held only part of a narrow strip. Fixed. The random designs now include straps held and loaded over part of a face.

What a glued part carries right beside a glued edge used to scatter by 10 to 20% round the edge, in our reading and in CalculiX's. It is now read from each element's own stress and averaged with its neighbours along the edge. On one strut, four outside meshes used to give 45.7 to 51.1 MPa and now give 49.5 to 50.2.

The first 60 unseen single parts (12 each of arms, levers, rockers, uprights and straps held over part of a face) showed two more faults, both fixed with their own tests:
- Near the free end of a held edge the stress climbs steeply, and how close to the end it was read depended on the mesh. That made straps pushed sideways read 13 to 17% high.
- A printed part was judged where its stress is highest, using its strength in that direction. A slightly lower stress across the layers can be nearer its limit. One strap gave 2.45 or 3.0 depending on how it was turned; it now gives 2.95 and 2.92.

Those 60 led to fixes, so they no longer count as unseen. A second 60 showed two more, also fixed:
- Beside a sharp corner, what was read just outside the stretch that is left out depended on where the mesh had a point. One rocker read 8.7% low and one upright 12% high; they are now 3.2% and 0.1% from CalculiX.
- With almost no memory free, the solver took another way that made another mesh, and an answer moved by a few percent. What needs less than 1 GB no longer asks what the rest of the computer has left. Larger ones still can.

All 240 solves of the second set agree when turned, doubled or scaled, and 10 of 528 answers are "not proven". A third set is frozen (60 single, 24 glued, 24 pinned or bolted) and is the real test.

Hollow struts read 8 to 20% above CalculiX beside a glued edge and did not settle. Read a little way off the edge and carried on to it, as welded joints are, they do. A much finer slice of such a joint has them 8 to 12% high still, on the safe side.

Twelve pinned designs with a snug pin are held against CalculiX on a mesh of its own: movement within 0.5%, stress within 6.4% on the coarse mesh and 3.9% on the finer one. Twelve unseen designs with a loose pin: the links, which decide the verdict, are within 5% (1 to 5% low), the pins within 6%. The forks carry far less, and there CalculiX's own figure moves by 7% either way from mesh to mesh (91.5, 95.4 and 83.2 MPa on three of them, where Ploceus has 87.4); on its finest mesh two of them read 5 and 9% high. The 96 unseen solves with snug and loose pins had no wrong verdict, and 3% were "not proven". **Pinned parts are checked off.**

Six known bolted designs are held against CalculiX with solid screws, heads and all. That found four faults: too much left out beside a hole, how wide a head presses, which turns of a thread take the pull, and heads without any stiffness of their own. With those fixed, a lifted bracket is within 1 to 5% on four of the five and 8% high on the fifth. Twelve unseen ones are running.

Vibration: six ways of ringing of each of 59 unseen single parts are within 0.6% of CalculiX, and of 30 more made since, within 0.8%, the slowest within 0.4%. The deciding set, 40 more with fresh seeds, slender ones and printed ones among them: all six ways of each within 0.7%. A thin tube with a lid was the one kind left out: its one layer of elements did not close, and it gave no answer; it is solved as a solid then, within 0.1%. Buckling agrees where a part really does buckle. At a sharp corner the stress has no end, so the corner alone wrinkled, sooner on every finer mesh; the stress there is now held to what counts for strength. Where CalculiX's figure is lower, it is that corner: on 12 unseen straps the two agree to a tenth of a percent in 11 of 25 cases, and in the other 14 only 1 to 19 points out of tens of thousands move in CalculiX's answer, all at the corner where the strap is held. Asked for forty ways, the worst of those has none in which the strap itself moves below 12 times its load (CalculiX's lowest is 4.8, ours 15.6).

Stress from heat, 52 unseen single parts held by a face or a bore and warmed from 23 to 60 °C, each on a mesh made elsewhere and solved by CalculiX: how far they move is within 0.2% (straps held over part of a face within 1.2%). Stress was within 4%, but up to 13% low on those straps: two meshes finer all over happened to agree, and it was called certain. It is now refined where it is judged, as strength is: within 3%, those straps up to 7% low (CalculiX's own figure there still falls 1% on a finer mesh). Those straps were still called certain to 3%, and one passed a limit of 134.9 MPa where CalculiX has 139.9. Meshes of up to half a million elements read much the same, so it is no matter of going finer; at the edge of a held stretch of a face the figure is now said to be good to 7%, and that strap is not proven. Shaking refined the same old way: far slower than it rings a part is loaded as by its own weight, and against that it read from 4% low to 11% high. It too is refined where it is judged now, and the twelve cases that were widest are within 2%.

Solid blocks in still air came out too cool, on the unsafe side: 12 unseen metal blocks (20 to 120 mm, making heat, 15 to 50 K over the room) were 4 to 16% less warm than Yovanovich's formula for whole bodies says. Each face was cooled as an open plate by itself, and the top of a block stands in the air its sides have warmed: about 2 W/m²K there, where Ploceus had 7 to 10. The air's flow round eight blocks and plates, worked out in OpenFOAM, shows it, and agrees with that formula within 2 to 7% on the three compared. Sides now go by Churchill and Chu, the bottom by Radziemska and Lewandowski, and the top by a fit to that flow. 24 new blocks then are within 7% of the formula (−7 to +5%), but for one 11% too warm. Long low bars are the ones up to 7% too cool. Boxes with parts inside are below.

Finned heat sinks came out too cool as well. Seventeen (4 to 9 fins, 12 to 50 mm high, 3 to 14 mm apart, 40 to 150 mm long, 20 to 60 K over the room) had their air's flow worked out in OpenFOAM. The twelve with fins up on a level base were 12 to 36% less warm in Ploceus than there, the five upright ones 5 to 13%. Air that has to come in from the ends was driven as if it rose all the way, the floor between the fins was cooled as well as the fins, and a wide gap better than the wall by itself. Now it comes in a quarter of the length and is driven only as far as it rises, and a wide gap is as Churchill and Chu's wall. Twelve of them, half of which showed the way, are 9% too cool to 5% too warm; five new ones, solved only after the rule was chosen, 8% too cool to 3% too warm. The low long ones are the coolest.

Parts in closed boxes came out too warm: eight bare metal blocks and plates hung in boxes with cold walls (60 to 160 mm, 20 to 50 K over the walls) were 21 to 124% warmer over the walls in Ploceus than their air's flow in OpenFOAM says. Every surface inside had the same 4 W/m²K, however warm or large. Each now goes by how it lies and how much warmer or colder than the shut-in air it is, and they are 9 to 25% too warm, on the safe side: the air low in the box, where the part is, is colder than its mean, which is what Ploceus goes by. What radiates, as boards and paint do, is nearer. 

Boxes with vents: four, with slots low and high in two sides and walls that let next to no heat through, against OpenFOAM. The air through them is within 13% (0.14 to 0.33 m³/h), and as warm as it should be, less what the walls still let through. The part inside was 18 to 71% too warm over the room, as the space between it and the box was taken for a narrow gap between two warm walls; now 6 to 31%, on the safe side: it stands in the cool air that comes in low, where Ploceus has the mean of the box. 

Boxes with a fan blowing in: six, 40 and 30 mm fans, the part in the jet or out of it, against OpenFOAM (k-omega SST). Every surface inside was given 20 W/m²K, and the part came out 9 to 33% too cool, on the unsafe side. It is now a flat plate in air at a speed between the fan's and the box's mean: from 1% too cool to 30% too warm. The heat through a box's walls (films of 4 W/m²K inside and 8 outside) needed no change: in two vented boxes of 2.5 mm plastic, given the same outside film in OpenFOAM, 0.74 and 1.23 W pass where it has 0.76 and 1.40, the air rises 7.6 and 12.4 K against 7.9 and 11.1, and the part inside is 11 to 13% too warm. A fan that blows out: five boxes, the slot high or low, the part near it or far. The part was 67 to 102% too warm in the first three, as only the mean speed over the box was counted; the air that comes in at the slot is a jet too. The speed now goes by the push the air comes in with, through the fan or through the other openings: 9 to 30% too warm in four, and about 13% in the fifth once corrected by hand for a flow Ploceus has half as high again as was set in OpenFOAM. (OpenFOAM's own heat still swings by up to 9% there.) Not compared: several fans, parts behind others. An outside reader (Fable) has gone through all of the still-air, box and fan rules, with runs of its own. Found, and too cool unless said otherwise, worst first; the first is repeated here and fixed, the rest are still to be checked and fixed:
- Slanted and round surfaces: each step of the grid is cooled as a surface of its own few millimetres. A leaning plate is up to 49% too cool, a lying rod 31%, a ball 35%. Older than today's rules, and called certain. Fixed: how far the air goes along such a surface, and how steeply, is now taken from the part's own surface, all of it. By the textbook's rules plates leaning by 30 to 60° should be 32 to 36 K over the room and are 31 to 33 (17 to 22 before); the rod 25.5 and is 26.5; the ball 27.7 and is 30.8. A plate leaning by 30° is still about 8% too cool, for its narrow edges.
- Level gaps: two plates one over the other 34%, fins that hang down 16%, level fins on an upright base 40%. Fixed: repeated here with OpenFOAM at gaps of 4 to 30 mm; the air in a level gap takes 0.6 W/(m² K) at 4 mm, 1.1 at 8 and 2.7 at 16, whichever part the other side is of. Two plates are now 5% too cool on average with the upper one, which stands in the lower one's warm air, some 10%; three sinks with hanging fins 5 to 8%, level fins 6 mm apart 10%. The seventeen sinks compared before are as they were. Level fins 4, 10 and 16 mm apart, solved after the rule was set: 9 to 14% too cool, 33 to 41% before. (In a box, a gap between two parts is still taken for none.)
- Close fins in a fan's box: cooled by more than the air that fits between them can carry. Fixed: a gap takes no more than the air's push drives through it, in and out by the fins' open tips too; and what stands straight behind an opening is met by the air at the speed it comes in with, not the mean over the box. Four sinks worked out with OpenFOAM at 25 K over the room (gaps of 5, 2 and 1 mm in the stream, 2 mm under it) were 35, 25, 13 and 13 K here and are 29, 35, 38 and 28. The six boxes with a plain part and a fan blowing in, 1% too cool to 30% too warm before, are 6% too cool to 14% too warm; those with a fan blowing out are as they were.
- Cooling down in a sealed box: the films stay as they were with the heat on. Fixed: they go by how warm it is by then. A 3 W block in a plastic box takes 105 minutes down to 25 °C, not 83; two lumps worked out by hand, with steady runs for what passes between them, take 108. To 40 °C: 47 minutes, by hand 48.
- Fins 12 to 50 mm apart in a vented box: 20.5 K over its air, where the same sink in the open has 28.6. Fixed: 27.3; a box's own walls are told from fins by their being on nearly all sides. The twelve boxes compared before are as they were.
- Open trays, found on the way: the air in a hollow that is warm all round hardly moves, and was taken to go past its inside freely, so trays were 21 to 39% too cool. Fixed: no more gets out of a hollow than from a flat top (or underside) of its mouth's size, spread over its inside. Seven trays, 25 to 120 mm wide and 15 to 80 deep, OpenFOAM through time where the air is restless: now 9% too cool to 13% too warm, the widest the warmest. The other boxes and sinks compared before are as they were. An eighth, 12 mm deep, is right. Three trays upside down: what they catch lets by 0.42 to 0.44 of what a bare underside does, and with that they are 4 to 5% too cool (39 to 40% before).
- A fan against rising air: none. A part in a box takes 6% less from a fan that blows down than from one at the side (OpenFOAM, 1.5 m³/h), and here is as much warmer; but so weak a fan's part is 11 to 12% too cool either way. A tabletop: none. On 20 mm of wood a block is at 78 °C, hung free at 81.
- Only suspected before: A part behind a screen in a fan's box is cooled no worse for it (16.8 W/(m² K), 15.6 without the screen), so that is none. (Rounds that end unsettled: they do not. Twelve boxes settle in 7 rounds of the 12 there are; were one not to, it is said now.)

The deciding bolted set, 12 unseen designs each as drawn, turned and at double load, 36 of 36 in: no wrong verdict, one "not proven". As drawn the lifted bracket is within 3% of CalculiX with solid screws on all twelve, and within 3% on seven of the eight compared at double load. The eighth, 8210, reads 245 MPa against 222: fails in both, but 10% apart, and a finer mesh or stiffer friction in CalculiX leaves its figure where it was (221.7 and 222.1). So ours was wrong there, on the safe side. Our bracket slid until a screw met its hole; CalculiX's held, and does at a third more load. Nothing held a screw's head back from turning about itself, so it went round with the bracket and gripped it less. A shank now has its stiffness against twisting (G J / L), until its thread turns in its hole. CalculiX's screws are bonded there and never do, which for one screw alone holds a quarter too much. 8210 now reads 226. The set is being solved again with that, as drawn and at double load, before bolted is checked off.

Bolted parts are checked off. Six more unseen designs, as drawn and at double load, against CalculiX with solid screws: ten of the twelve solves within 4.1%, and 8301 5.0% low as drawn and 5.2% high at double load; no verdict is wrong. On the build with friction solved the new way, that also asks whether a bracket slides, these and 20 solves of the set before were run again: all give the same verdict as before, none is "not proven", and no stress moved by more than 1 MPa. So did all 36 pinned ones, within 1%.

Ratchets (`one_way`), 180 unseen ones with 8 to 20 teeth, every way round, against a pawl dropped on its wheel by another geometry library: which way it runs free, how many teeth hold it and how far the pawl lifts agree in all but two, whose holding faces stand within a few degrees of the 70° from which a face counts as steep. Every one that passes is held there too; the push's distance from the pivot agrees to a few percent in most, and Ploceus gives the least favourable tooth.

Joints moved step by step (`sequence`), 2,400 unseen mechanisms of arms, slides and posts against another geometry library: no wrong verdict but for a corner that brushes by 0.003 mm. Half of them have parts 0.3 to 1 mm thick, which used to pass each other between two looks 1 mm apart; that is put right, for a joint's range too. Joints through their whole range (`cycle`), 1,240 unseen ones: no collision missed. Ten very thin catches near where the part is drawn count as snaps, by the rule for snap fits; `cycle` passed those without a word and now says what it snaps past.

A second audit of the cooling rules found seven faults, each checked against the air's flow worked out in full, and all but the last are put right. A part alone was given four rounds to settle and often had not (fins and holes 7 to 31% too cool): a sink with fins 80 high is now 34.6 K over the room (34), was 29.7. Ribs and grooves on a wall: 61 °C (63), was 37. Square holes through a block: 42 (43), was 33. A tray under a lid: 43 to 45 at any gap (44), was 38 to 53. A block in an open box: 95 (97), was 272. A fan on too small a hole blows 2.9 m³/h (2.8 by hand), was 4. And still air adds to a fan's only where that blows up: 38 K (40), was 35. 17 finned sinks are now 6% too cool to 19% too warm, by the median 5% too warm. With its walls 30 and 10 mm off that block is 75 and 93 K over the room (77 and 89), was 313 and 403. Level fins in a sealed box: 46 K (44). Left: level fins 20 deep on a wall some 15% too cool; a tray in a sealed box 7% too cool.

Heat that parts radiate at each other: 84 random pairs of blocks against rays followed until they are taken up, and six blocks in sealed boxes against the textbook's formula. Every pair of surfaces was counted as two wide plates that see only each other. That is right for dull parts, but shiny ones (emissivity 0.3 to 0.6) passed up to 63% too much from block to block, and blocks in shiny boxes up to 79% too little. What a surface throws back now goes where it looks: to the room, to the other part, or to its own part again (a grey enclosure's balance, as OpenFOAM's view factors do). All pairs are within 10%, 1% low on average, and the boxes within 4%. Left: two polished plates (0.05) 10 mm apart, 22% too much.

Heat through solids, 48 unseen single parts held at 100 °C by a face or a bore in a room of 20 °C, cooled at the same rate in both programs: parts with flat sides agreed with CalculiX, round ones read up to 4 °C too cool and were called certain. Heat is solved on small cells, and a round surface made of their steps has up to a half more area to cool by, on every finer grid too. Each side now cools by the share of the true surface it stands for. The mean over a part is within 0.4 °C, of 2 to 80 °C between its warmest and coldest. Checked with a set cooling rate only: how fast still air really cools a part rests on published formulas.

Heat through solids, a second set (it was to decide it, but all of them were held by a face or bore and none had heat put on a face): 32 more with fresh seeds, the same way. The mean over a part is within 0.45 °C of CalculiX, its coldest spot within 1.3 °C, of 2 to 80 °C between warmest and coldest. The worst are the tips of lugs that get their heat through a thin round wall: on small cells such a wall carries a little more or less than it does, and two sizes of cell may agree by luck, so one part was said to be good to 0.1 °C and was 0.5 °C out. No temperature is said to be better now than 2% of how far it is from the room's, which holds for all 80.

32 more unseen ones, given limits as close as 0.3 °C to CalculiX's answer: no wrong verdict, but one tip was 1.7 °C too cool where 1.6 was claimed. Its thin ring said nearly the same with three and with five cells across it, by luck, and settles on CalculiX's figure only with ten and more. There are now at least eight cells to the thinnest wall before two sizes that agree count. The coldest spot of all 64 parts is then within 0.8 °C, half of what is claimed. 32 more, never used for any of this, decided it: coldest spots within 0.6 °C, means within 0.25 °C, no wrong verdict at limits 0.3 °C from the answer. Heat through solids is checked off. (Straps are not among them: `heat … on` takes a whole face, not a stretch of one.)

Heat through solids is open again. An audit of 2026-12-29 put watts on faces and held round ones, which no set before had done. Watts on a face were spread 1.5 mm deep, not put in at the face (a plate read 88.7 °C for 94.9). A round face held at a temperature held every open face in the box round it too, bores and all (31 °C for 75). Thin round walls between two parts were said to be good to 2% and were 10% low. All three passed limits they should have failed. Fixed. On 32 unseen parts with watts on faces the hottest spot is 1.8% too cool to 4.6% too warm against CalculiX. No limit was passed that should not be; three parts read warmer than they say they may be off by, so it stays open for those. On the frozen version (2026-12-30) the same 32 say the same: no limit passed that should not be, the same three too warm by more than they say. (Compared with the same fixed cooling on both sides; plastics as solid.) Next: a set it has never seen, answers first.

Stress from heat, the deciding set: 40 fresh single parts warmed to 60 °C, each given limits by CalculiX's own answer. At a limit 3% too low none passed. With 10% to spare 34 passed and 6 were "not proven", with 25% to spare 39 passed. All six are straps held over only a stretch of a face: the stress at the edge of that stretch reads up to 13% low, on finer meshes too, so 20% is allowed for there (7% before), also where another spot reads a little higher. How much softer plastic gets as it warms is taken from our own table in both programs, so the set says nothing of that.

40 more, warmed to 40 to 90 °C, with ordinary limits, each as drawn, turned and twice as large, decided it: no wrong verdict against CalculiX, and 9 of 240 answers "not proven" (three straps). All but the straps are within 3%. Straps held over a stretch of a face read up to 7% low, 11% against a mesh twice as fine, inside the 20% allowed for. What the wall carries at such an edge does have a value, and meshes come up to it from below: a warmed slab is 12% under with elements a fifth of its thickness, 9 with a tenth, 6 with a twentieth, 4 with a fortieth. Fable proposed to read the wall 0.4 and 1.0 of its thickness off the edge instead, as welds are judged for fatigue. That holds still to 1%, but reads up to 27% lower here and up to 33% in strength checks, so it was not taken. NAFEMS T1 is within 1.6%. Stress from heat is checked off.

What only friction holds: an arm on one screw, pushed round with twice what friction can give, passed seven times over. A sliding point was always held by a little more than friction gives, and that grows with how far it slides. A part that slides off is now said to come loose. An audit by Fable then found a block of 50 N, pushed with 40, that still passed, because the part beside it was pressed on by 10 kN and the two were taken as settled together; each joint settles for itself now. How safe an assembly is also covers that it does not slide apart: it is solved again with as many times the loads as the check asks for.

Sliding until a shank meets its hole never settled at 1.5 times the loads: friction was solved as a spring of friction over slip, which held more than friction gives, and the limit on each round's step sent it round in circles. Three guesses of mine did not help. Fable found the cause and wrote each round as a step of the semismooth Newton method (Hüeber, Stadler and Wohlmuth, SIAM J. Sci. Comput. 30, 2008). By hand the arm on one screw holds 101 N; pushed with 75 it is now said to hold up to 99 and to slide at 107.

Once the shank does meet its hole, two of 32 bolted designs still went round in circles at 1.5 times their loads: they meet, turn, let go. Which way they press on each other was read off the side of the hole, which also moves along as the part turns. It is read off the hole's middle now, as a round shank in a round hole has it.

How sure a slide is: it was taken from the stress, which at a sharp edge settles on no mesh. A block that slides at 1.33 times its load, asked for 1.5, once passed, and was then "not proven". What friction holds is known to 5% on the rough mesh it is looked for on, and is judged by that alone: at 1.40 times it fails, at 1.45 and 1.53 it is "not proven", at 1.60 it passes. All four agree with the hand figure.

Two smaller faults showed on the way. Closing a gap of 0.2 mm takes ten million times the force of what lies on the part, and beside that small steps of the load were rounded away: a block that fell on its base ended 150 N out of balance. And one solve in six ended on a round that had gone only part of the way, where nothing balances yet; an arm lifted with 25 N was 0.6 N out and got no answer. A solve now ends on a round that goes all the way, unless seven in a row did not.

Pinned joints were checked off with the old friction, so their 36 deciding designs were solved again with the new: every verdict is the same and no stress moved by more than 2 MPa.

Bending far, 12 unseen thin strips pushed until they go a sixth to two fifths of their length, plain, with a hole, with a wide end and with a bent end, in five materials: how far they go is within 0.4% of CalculiX with large movement. One never finished: two faces meant to be one were 0.0002 mm out of line, by rounding, and the elements beside so low a step kept the solver from getting anywhere. Steps under a thousandth of a mm are now closed before meshing. How far the material is stretched: at the place Ploceus names, 1% apart at a hole once CalculiX's mesh is fine enough, and 3 to 14% above CalculiX on one coarser mesh at the others. At the sharp inside corner of a bent end CalculiX reads up to two thirds more, but there it has no end to come to; what counts at corners is the same rule as for strength.

Motion: how long a motor takes, and whether a part stays where it is put, were worked out for the driven part alone. The rest of a linkage or a gear train was left out: a steel rocker took no longer than a plastic one, and of 40 unseen four-bar linkages 16 were judged wrongly on staying put. All that moves now counts, at every position. Against the same 40 worked out from their sizes alone (scipy): times within 0.5%, and all of them stay, or come to rest within a degree of where they should. Two more faults showed on the way: a movement whose range starts more than about half a turn from where the parts are drawn was refused, and a parallelogram could fold over where its bars are in line. Trains of gears, racks, cams and bars riding on others, 40 more unseen: times within 0.3%, and every one rests where it should. That took two more fixes. A cam's outline counted whatever only touched its follower's side, or sat elsewhere on the same shaft, and a joint nothing stops was said to hit a stop at 360° when what it drives does not come round with it. Not compared yet: the IFToMM problems, screws with momentum, and drops.

Fresh sets after those fixes, 40 linkages and 32 trains: times within 0.4%, and none wrong on staying put.

Collisions over a linkage's cycle: a part marked `fixed` was left out, so a bar could go straight through its own frame unseen, and the rest were only looked at every 6 or 12 degrees, so a graze went by. Fixed parts count now, and between two looks it looks again wherever two parts move further than there is between them. Bars passing a post by 1 mm down to 0.1 mm, or running that deep into it: 11 of 40 wrong before, none after, and none of 32 fresh ones. How near two parts come is told to 0.02 mm where it was up to 0.6 mm out. One joint at a time was right all along.

Four-bar linkages driven through their range (`cycle`), 960 unseen ones against the exact formula and another geometry library: the rocker's swing is right to 0.13 degrees, and the verdict to a graze of 0.05 mm. Two faults found and mended first. A range that begins where the links do not reach was passed without anything having been moved; it fails now, and says how far they get. And a slim post could slip between the points a long bar was looked at by (6 mm apart on a 70 mm bar): a rocker went 1.3 mm into one and was said to pass it. Edges are measured from end to end now, which costs the busiest example about a third more time and 352 saved designs 7% together (a few that move twice as much).

Slider-cranks the same way, 750 unseen ones, half of them off centre: the slider's travel is right to 0.005 mm. One fault found and mended first: a slider was never compared with the part it slides on, so it could run into a post on its own frame. It is now, for what goes deeper than the two are drawn into each other. What is marked `soft` gives way there too, as in the other motion checks. Checked on 352 saved moving designs: three say something new (a jack's stop sleeve 0.2 mm into its bar, a latch's lid 0.18 mm into its box, a windmill's saw 1.7 mm into its trestle), all three truly in the way as drawn.

Forces in linkages (`drive_torque`), 310 unseen four-bars and slider-cranks pushed at a random place and way, against plane statics by hand: the torque to hold them is within 0.7%, the most a joint carries within 0.1%.

The deciding motion set, all with fresh seeds on one build that was not touched in between: 500 linkages and 350 joints driven through their range, 500 mechanisms moved step by step, 60 ratchets, 80 bars that miss or meet a post by a hair, 150 linkages held under load, 40 linkages and 14 gear trains moved by a motor or let go. No wrong verdict. Times are within 0.4%, and how near two parts pass within 0.001 mm.

A separate audit of that newest collision code then found what those sets did not hold: an arm running close over a plate slipped through a slim post between two looks, a stop within 6 mm of a hinge in a loop was not seen, and what turns back between two looks was taken for still. 200 fresh linkages with long arms close over a plate show how much it mattered: 7 of 125 collisions were passed before, none after, and none of 74 free ones is stopped. The other sets, made again with fresh seeds (150 linkages, 150 sliders, 120 joints, 39 near misses), have no wrong verdict, and 352 saved designs say what they said. Where soft parts have to give way, or two parts are drawn into each other where they slide, the answer now says so and by how much.

A metal thread resists being turned with a friction of 0.12 now, whatever the parts it clamps are made of. It had theirs, 0.3, where tables have 0.13 to 0.18 for dry zinc plated steel and less for smooth or oiled: too much hold for a part that can swing about one screw.

Buckling, the deciding set: 32 unseen slender parts (plates, tubes, cranks, frames, crossed plates, stepped and holed bars, deep strips). All 30 that CalculiX has answered are within 0.4%; one is still solving. Care with CalculiX here: it misses factors below about 0.5, so it is given a hundredth of the load. One design was at fault itself: two boxes meant to touch were 0.0002 mm apart, so one hung in the air. That took minutes and a million elements to say nothing; a piece joined to nothing and not held is now named at once.

A strength far from its limit is proven even where two spots take turns at being the worst from mesh to mesh, as long as ten times the highest stress anywhere, spikes too, still keeps the limit. A shelf 800 times stronger than asked was "not proven" before.

Shaking near and past what a part rings at (from half to six times it, 1 to 5% damping), 22 slender cantilevers moved at their base against the exact beam: how far they go is within 3%, the stress at the held end 2 to 13% higher than the beam's, which leaves out that a clamp keeps the bar from narrowing. The rides (`by: truck`, `air_ride`, `launch`), 15 more bars against the exact beam summed over all speeds: how far they go is within 2.5%, the stress 3 to 15% high for the same reason.

Bending far (`flex`, `flex_strain`): 18 thin strips bent by a force on their end, up to three times EI/L², against the exact elastica: how far they go is within 1.6%, the strain where they are held within 5% (the stubbiest, twenty times as long as thick, 6% low, as it is read a little way off the corner). Snap hooks with a rounded root of 0.3 to 2 mm: the strain there agrees with the strength check within about 4%. TPU as rubber, 8 strips bent far or pulled, against the elastica and the exact pulled bar of the same law: how far they go is within 2%, the strain from 5% low to 8% high (a clamp keeps the end from narrowing). Twelve shallow arches pushed at the peak until they give way: they tip sideways first, and against a beam followed as it turns ours give way 1 to 5% early (one that is thick for its length 12% early). One of the twelve ended the program: an element of its mesh had nothing in it. Such elements are left out when a part is bent far.

Press fits over temperature (`thermal_fit`) against the two rings solved exactly: 27 of 60 random fits were out, 3 of them passed with the hub or the shaft past yield. The hub was judged by the pull round its bore alone, without the pressure on it; the shaft was never judged, and a hole through it was ignored, which made the grip too strong; layers that part under the pull were not looked at; and metal in metal was given the friction of plastic (now 0.12, and the answer says so). After: 60 right, and 60 fresh ones right, half of the printed hubs lying on their side. A bigger hub was offered as a cure where it only grips harder.

Loose fits, 120 with the play set near the limit: shafts in holes and bars between walls along x, y or z all right. 8 of the first 15 bars turned at an angle were wrong, 6 of them passed: walls were only looked for along x, y and z, and where none was found 0.1 mm of play was made up. Walls are found whichever way they face now, all 120 are right, and two parts that only touch are "not proven" where they move and nothing says how much play they have.

Draining (`drain_time`, `water_left`) against the exact integral, 60 trays and cups on feet: 24 were more than 3% out, from 17% too short to twice too long, as a hole was as big as the grid cells it covered and the largest of equal holes seemed to run on alone. Holes are measured on a grid of their own now, and 108 of 120 basins, half of them fresh, are within 3% (3 more are 3.1% short, 9 hold all their water by surface tension). A colander of 400 holes: 0.67 s where it said 17, exactly 0.66. What surface tension holds back (7 mm over a 4 mm hole) is the most it can, so real parts may drain better.

Tightening alone, bolted sets four and five: where hardly more than the screws' own pull is on the bracket, ours settles 5 to 17% below CalculiX in 18 of 19 designs, at the bore under the head. It decided no verdict: the other case is worse each time and is within 5%. Ours falls as the mesh there gets finer, and CalculiX's meshes are as coarse as our first ones, so finer ones are being solved (8105, 8106). One screw in a round plate, solved apart as a slice down to 0.05 mm with the same friction, has 35.2 MPa there for an M8 and 37.3 for an M5; ours has 34.8 and 36.7. So ours is right there. CalculiX reads high there by its own friction, which lets a face creep before it holds, as set for these runs by about as much as the whole part moves: with that creep the slice has 39.3 MPa for 8105 instead of 33.4, and CalculiX has 38.1. With a tenth of the creep it was to come to about 34.7, and came to 34.8 (its heads pressing 5% more than asked). 8106 did not fall on a finer mesh as 8105 did (38.97, then 38.95), but with less creep it does: 34.5, where ours has 36.8 (its heads, too, press 5% more than asked). (Pulling the head from below instead of all through its height was tried and is wrong: 42.0 and 43.2.)

An assembly with two load cases of about a million elements was solved over again for each check, as both did not fit where results are kept. They are kept without the half that only the solve needed.

Welds (`weld_safety`) against a line-weld solver written apart from ours, by EN 1993-1-8 and EN 1999-1-1: 45 ribs and posts of S235, S355 and 6061 under loads from three sides at once, every bead within 1%. The soft metal beside an aluminium weld came out 2 to 24% too strong: the solve leaves out what is near a sharp corner, and the weld's own corner with it, so the stress was read well past the bead. It is judged by the section right past the bead as well now (N / A + M / W, as the code does), and so is what tires at the bead's edge. The base plate beside the weld is judged by the solve alone, and rightly: on nine plates that bend under a rib welded across them, softened aluminium is within 2% of the beam at the far end of the soft zone, and what tires at the bead 6 to 10% on the safe side. `weld_fatigue` against EN 1993-1-9 and EN 1999-1-3 worked out apart from ours: 36 more, from twenty thousand loads to two hundred million, all within 1.2%; the three that lie within 2% of their limit say "not proven".

Drops (`survives_drop`) take all of the energy into the 10 mm round a corner. No test or theory stands behind that figure, so it now reads as an estimate and is no pass.

Standing and tipping: a push was tried 16 ways round and measured to the corner that reaches furthest, not to the edge the part goes over. A narrow wall turned by 11 degrees was said to hold three times the push it does. Now every edge counts, at the distance it has. On 40 unseen shapes with slanted feet, pushed and on slopes from half to twice what theory gives, 19 of 480 answers were wrong before and none after, and none on 40 more.

Printed parts after many loads (fatigue) are still judged at the highest stress. That answer is only an estimate, but it needs the same fix.

**Every type also needs:** a run of new random designs, frozen before we look at the results, with no wrong verdicts and at most 5% "not proven".

**Which answers get a second solve on a turned mesh:** all of them in the tester. For users, only answers close to the limit or slow to settle, plus every contact answer until contact is checked off. Where meshes are refined evenly, use the standard Grid Convergence Index for the error. Where they aren't, it doesn't apply.

### After the exam

Since 2026-12-30 the kernel is frozen at the version with the finer grid of element sizes, until the exam is marked. Only a check that passes what should fail is fixed before that. One was, the same day: a pin with a lug close to its root passed at 1.25, and by hand it is 0.69. A root is now also judged by the force and the moment that go through its whole section, which are in balance with what pushes on it wherever that is. Known pins, links and single parts say what they said before, and the exam, still sealed, runs again on that version. Everything else waits here:
- [ ] Copper C110's repeated loads. At 1e7 to 1e8 it is as published (100 MPa at 2e7 for tensile 280, ours 104). Near 1e5 to 1e6 ours may be 10 to 20% too high: it bears 0.48 of its tensile strength at 1e6, where a brass and a bronze measured bear 0.40 and 0.44 (France et al. 1969), and annealed copper fell faster too (Nachtigall 1974). Measurements on cold-worked copper: https://opara.zih.tu-dresden.de/handle/123456789/2863, closed until 2027-01-04.
- [ ] **Strengths are averages (decided 2026-12-30).** Not the least a standard guarantees, and not what a weak batch holds. SolidWorks and the like use one book value for each material too, and leave the margin to the safety factor. S235 and S355 keep the yield in their names. After the exam: bring 6082, 4140 and Ti-6Al-4V up to a measured average, and what is above the average (430) down to it. The table mixes the two. S235, S355, 6082 and Ti-6Al-4V have the least the standard guarantees. Others have what is typical, above what is guaranteed: 316 (290 against 205 MPa), 430 (310 against 205; two mills' sheets measured 259 and 275, COBEM 2005-1419), 6061-T6 (276 against 241), 6063-T5 (145 against 110), 5052-H32 (193 against 152), 7075-T6 (503 against 462), 2024-T3 (345 against 290), titanium grade 2 (345 against 275), 17-4 PH H900 (1275 against 1172). A part that passes at 1.0 can yield in metal that meets its standard. (The exam's answers were written with the table as it is.)
- [ ] Stainless 430's repeated loads are on the safe side: 155 MPa at 1e7 pulled from a tenth (COBEM 2005-1419), about 0.6 of its strength to and fro by Goodman's line, and 323 of 519 MPa for a close grade (Mater. Trans. 65 (2024) 512); ours 0.35. Not measured by anyone we could read: titanium grade 2, Zamak 3, A380 (papers closed), bearing bronze, tool steels.
- [ ] A plate on a bolt fails too early. The plate with a bolt of 30 mm that first moved for good at 87 kN in the lab fails at 10 kN (0.73): on the finest mesh the hardest place is on its flat side, 0.7 mm from the hole, where the rule for pins does not count. Up to then it read 1.3.
- [ ] A lug on a crooked pin reads 0.49 with the finer grid and 0.37 without. It breaks either way. Up to 5 kN how hard they press on each other does not settle, and the check says "not proven"; at 6 kN it fails. By its stress at 5 kN it fails there too, so none of these passes.
- [ ] Suspicions of an audit about pins that nothing shows yet: a flat face a pin lies along taken for a round one; how hard a strip is pressed read as the mean of a patch (3 to 8% too little, up to 21% on long strips); a pin that rocks, pressed one way at one end and the other way at the other, whose pushes cancel in the sum; and a finer mesh that is not finer at the place that is judged.
- [ ] What the exam showed to be too strict, never too lenient: a hollow beam of 60 x 40 x 4 reads 70 MPa at its held end where the beam formula gives 52 (some of it is the rim of a rigid hold); a thin plate at its hold 191 against 167; and a plain tube in twist reads 84.9 against 84.3, but says it may be off by 50%. The tube is stressed alike all along, so its highest spot is somewhere else on every mesh, and that counts as not settled though the figure moves by 0.01%.
- [ ] Every open item below that changes an answer without having let a wrong one pass.

### 6. Release
- [x] Publish a list of the supported types. Anything else is labelled "estimate" and never counts towards "every check passes". (`docs/accuracy.md`.)
- [ ] Every answer states the material grade, bolt class, tightness and friction it assumed. (Parts together: done. Single parts name the grade and its yield strength.)
- [x] A check does not pass while it leaves out something the design states: warm rooms, welds, glue, repeated and long loads, what a screw is made of, what is screwed on, friction in a drive, gear teeth, and that a print is hollow (15% infill when none is given).
- [ ] Plies sliding over each other beside a held edge: a plywood arm went from 1.17 to 0.955 when the rule for held edges changed, and neither figure has been compared with anything outside.
- [ ] A repeated-load answer takes its doubt from the ordinary strength reading, which goes on moving at a sharp corner: a grooved shaft has its 0.79 to 0.3% and says it may be off by 92%.
- [ ] Hollow prints solve slower than solid ones, some several times: the stress just under a loaded skin creeps up as the mesh gets finer, and joints take more rounds. Their walls want elements of their own.
- [ ] How much infill takes before it tears. It is taken to lose strength as it loses stiffness, which no measurement backs yet (Bean, Lopez-Anido and Vel, 2025, doi 10.1007/s40964-025-01200-7, has them for gyroid).
- [ ] Fresh audits of the checks and docs.
- [x] What an audit found in those: the weakest glue and weld of a row, welds under repeated loads, limits of cold strength in a warm room, metals in the heat, screws of soft or unknown materials, long parts screwed on that turn slowly, and what rubs in worms, threads and slides pushed off their middle.
- [ ] A pin or bolt pressed on metal was judged by its highest elastic stress, over yield at 5 to 10 kN in the single-bolt plates of the ETH tests, which first moved for good at 63 to 164 kN. Under the pin it is now judged by the pressure limits of EN 1993-1-8 (3.13); what the hole pulls beside the pin stays judged as it is. A plate that moved at 87 kN now passes to about 18: safe, still strict, because the pressure bunches up at the edges of the hole. No rule yet for plastics, or for a pin on a flat face.
- [ ] Glue under a lap joint is judged by the peak at its ends (24 MPa where a data sheet's test gives 15 on average): too strict.
- [ ] Two parts and two screws can take over 25 minutes where their strength is asked, and so can a loose pin. (Asked only how far a joint opens, it stops once that no longer moves: 46 to 48 minutes on a cluster machine before, under 2 here.) Where it goes: how the parts buckle together, some 30 solves on every finer mesh. Two glued blocks of 34,000 elements take 260 steps for each, where one part takes 10 to 30.
- [x] Fatigue of a notched metal part said 0, "it breaks the first time", wherever the peak at the notch was over the metal's strength. Measured bars with such notches last a million loads. It now says how many times its loads the part bears that often.
- [x] Aluminium and magnesium had up to 43% too much fatigue strength at 1e5 to 1e7 loads, against MIL-HDBK-5J and NACA TN 2389 (2024 the most, 6061 5 to 20%). They follow the measured curves now. Titanium, 17-4 PH and low alloy steel were on the safe side of theirs.
- [x] Stainless 304 had up to 39% too much fatigue strength below a million loads, 316 up to 23%, cast A356 up to about 20% against the weakest castings. They follow measured bars now.
- [x] Brass C360 bears repeated loads as this kind of brass was measured to, or less (two studies). The doubt came from brasses without lead.
- [ ] Metals whose fatigue nobody has compared with measured curves yet: stainless 430, bearing bronze, copper, titanium grade 2, zinc, tool steels, die cast A380.
- [ ] A pin held at one end leans and presses hardest on the edge of its hole, and that edge decides: how hard it presses there is no proper limit for the plate. Safe, and strict. The lab held its bolts at both ends; that is being solved to compare like with like.
- [x] A pin a degree askew in its hole went round the same six answers for 300 rounds. What friction gives was renewed every round, and each renewal undid what the round had gained. It is kept now where it would, and every step ends. Judged on meshes made on the finer grid it fails, at 0.49 (loads of 10 kN; the straight pin 1.11).
- [ ] A small test of that pin: on a coarse mesh it settled before too, so it takes minutes to show.
- [x] A step of the loads that runs out of its 300 rounds still counts when the last round happened to be under 1% off, and one that gets no better for six rounds counts under 0.8%. Looked at in 3,700 steps of pins, bolts and loose parts: none ran out, 4% ended between 0.1 and 0.8%, far under the 5% that a finer mesh may move an answer. Left as it is.
- [ ] Where a loose part comes to rest along its pin in the first step hangs on a faint hold that is no friction, and differs from mesh to mesh (0.07 and 0.27 mm).
- [x] The sizes asked of the elements were kept on a grid as coarse as half the first elements (6 mm in a block of 80), and each is asked for within a cell all round: 0.4 mm at one spot filled 6 mm with it. The grid is split where smaller ones are asked for. Single parts: the same answers within 2%, arms with about half the elements.
- [ ] Fatigue at notches is too strict: bars loaded to where half of them broke (Braun et al. 2022, https://zenodo.org/records/6020696; steels of 235 to 380 MPa, notches 3 and 5 mm deep, radius 0.05 to 0.5 mm) read 0.36 to 0.61 at a million loads and 0.27 to 0.48 at a hundred thousand, where 1 would be right; a bar with no notch reads 0.91 and 0.72. The paper's text and data say the 8 mm bars were loaded to and fro, its table from nothing; to and fro is taken. We take the weakest steel of a grade, and the 0.2 mm a crack starts in, the shortest of what is measured. Safe as it is. Compare other metals before changing it.
- [ ] The fatigue colours on a hollow print read about a sixth less than the check, away from the worst place (which has the check's own figure).
- [ ] Compare with real measurements that others have published, since no one here can test parts: bolted plates first (ETH Zurich, 72 specimens, https://www.research-collection.ethz.ch/handle/20.500.11850/666865), then notched and shouldered metal parts, cooling in still air, and printed parts, where the most is unknown. What each test measured, and what it does not cover, is written down with the result. (Looked at and left out: a flat and a finned heat sink at 16.5 and 33 W, Abuşka 2024, https://dergipark.org.tr/en/download/article-file/4142085. The flat one is said to give 29 W/m²K to still air, about twice what air and glow can take from it, so much of the heat went out through its insulation. A dataset of T-bolts, https://data.mendeley.com/datasets/pvgrvxh243, only has how far off centre one bolt is pulled.)
  - [x] Hollow printed beams: 256 of them, 100 x 40 x 10 mm, bent over 80 mm until they broke, in PLA, PETG and ABS, 10 to 100% infill, 2, 4 or 6 walls (Chandra and others, 2026, https://arxiv.org/pdf/2612.14877, the figures of its Fig. 3; two prints of each, some values filled in between, and how the machine was calibrated is not said). Nine of them worked out here, for each plastic. Hollow against solid, all are stronger than Ploceus takes them to be, by 6 to 25%, so how it takes walls and infill is safe there. The loads themselves: PETG breaks between 4% under and 21% over the load Ploceus allows at safety 1, ABS 14 to 35% over. **PLA breaks 4 to 24% under it, the solid ones worst.** Their solid PLA held only 36 MPa in bending; Ploceus counts on 50, and other tests of printed PLA gave 43 and 55. The beams had honeycomb infill, not gyroid, and it was mostly the skin that broke, so what gyroid itself takes is still not measured.
  - [x] How strong printed PLA is at its weaker end. Eight brands sold in Europe, printed solid and pulled alike (2023, https://pmc.ncbi.nlm.nih.gov/articles/PMC10386515/): lying flat 39 to 48 MPa, on edge 46 to 58, across the layers 27 to 35. Two more sets: 52 to 65 (https://pmc.ncbi.nlm.nih.gov/articles/PMC8125355/) and 55 (https://pmc.ncbi.nlm.nih.gov/articles/PMC11243948/). Ploceus's 50 and 30 are about the average.
  - [x] PLA stays at 50 MPa along the layers and 30 across: that is the average of these sets.
  - [x] PETG and ABS the same way, printed solid and pulled along the layers. PETG: 54 (https://pmc.ncbi.nlm.nih.gov/articles/PMC13030066/), 46 to 52, 33 to 41 and 38 to 47 MPa (https://pmc.ncbi.nlm.nih.gov/articles/PMC11548261/), about 45 in the middle, which is what Ploceus counts on. ABS: 25 (https://pmc.ncbi.nlm.nih.gov/articles/PMC11511427/), 25 (https://pmc.ncbi.nlm.nih.gov/articles/PMC10384234/), 25 to 30 by how its lines lie (https://pmc.ncbi.nlm.nih.gov/articles/PMC6514744/), 29 (https://pmc.ncbi.nlm.nih.gov/articles/PMC8152243/) and 28.5 over many printers (told in https://pmc.ncbi.nlm.nih.gov/articles/PMC9145829/). Ploceus counts on 40, a data sheet's figure, which is about 40% too high.
  - [ ] After the exam: ABS down to its average, about 28 MPa along the layers (across them still to look up), and see whether ASA, nylon and polycarbonate have data-sheet figures too.
- [ ] Rounds of complex designs through the real agent, with no wrong answers from the build two rounds in a row.

**Production ready is per type.** The first release can be single parts, with the rest added as they're checked off. Clean agent rounds are the last gate, not the proof: the proof is steps 4 and 5.

## How we use the compute cluster

300 pinned and 300 bolted designs are about 430 job-hours, which fits in one night.

**The routine:**
1. Try a fix locally on one or two designs.
2. Send it to the cluster with every known fault and that type's test group.
3. If clean, compare 60 new designs with CalculiX.
4. If those are clean, run 300 new designs overnight.
5. Run the full suite, push, and check the type off.

**What the numbers can claim:** no wrong answers in 60 designs means, with 95% confidence, under about 5% wrong for designs like those. In 300 it's under about 1%. That only counts designs compared with an outside reference, so 60 comparisons don't vouch for the other 240.

## Your decisions

- [ ] **Airflow, fatigue, creep and wear as "estimate" for now.** Both audits and I recommend it.

## Not now

Porting a solver, rewriting the test framework, new language features, new simulation types, and speed work.

## Sources

- Benchmarks: [LE1](https://ceae-server.colorado.edu/v2016/books/bmk/ch04s02anf01.html) (92.7 MPa), [LE10](https://ceae-server.colorado.edu/v2016/books/bmk/ch04s02anf10.html) (5.38 MPa in one direction, not the peak), [LE11](https://ceae-server.colorado.edu/v2016/books/bmk/ch04s02anf11.html) (105 MPa), [T1](https://ceae-server.colorado.edu/v2016/books/bmk/ch04s03anf12.html) (50 MPa), [T2](https://ceae-server.colorado.edu/v2016/books/bmk/ch04s03anf13.html), [T3](https://ceae-server.colorado.edu/v2016/books/bmk/ch04s03anf14.html) (36.6 °C), [T4](https://ceae-server.colorado.edu/v2016/books/bmk/ch04s03anf15.html) (18.3 °C), [FV52](https://ceae-server.colorado.edu/v2016/books/bmk/ch04s04anf25.html)
- Contact: [Hertz](https://ceae-server.colorado.edu/v2016/books/bmk/ch01s01ach11.html), [round contact surfaces](https://ceae-server.colorado.edu/v2016/books/usb/pt09ch38s01aus181.html)
- Error from several meshes: [NASA](https://www.grc.nasa.gov/www/wind/valid/tutorial/spatconv.html)
- Motion: [IFToMM library](https://www.iftomm-multibody.org/benchmark/browse/), [Project Chrono validation](https://projectchrono.org/validation)
- What 60 or 300 clean designs prove: [rule of three](https://en.wikipedia.org/wiki/Rule_of_three_(statistics))
- Our separate reference solver: [results](tools/fea_reference/RESULTS.md)
