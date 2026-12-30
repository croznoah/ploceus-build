# How far to trust the simulation checks

What has been compared with an outside answer, how closely it agrees, and what is only an estimate. As of December 2026.

Each kind of check below was compared with [CalculiX](http://www.calculix.de) on a mesh of its own, or with an exact answer. Then a set of new random designs, frozen before anyone looked at the results, had to come out with no wrong pass and no wrong fail. An answer too close to its limit to be sure of, or one that has not settled, says "not proven", and that is never a pass.

## Proven

| Kind | Compared with | How close | New designs |
|---|---|---|---|
| One metal part, strength and bending | CalculiX; NAFEMS LE1, LE10, LE11; formulas by hand | stress within about 4% (benchmarks 1%); at a held end up to 28% high, the safe side | 60, each four ways, and 36 with sealed answers |
| Glued parts | CalculiX | within 1.6%, lightly loaded blocks 5% | 24, each four ways |
| Vibration | CalculiX; NAFEMS FV32 | within 0.7% | 40 |
| Buckling | CalculiX | within 0.4% | 32 |
| Linkages, gears, ratchets, sliders | exact geometry and equations of motion | times within 0.4%, forces within 0.7% | about 1,700 |
| Stress from heat | CalculiX; NAFEMS T1 | within 3% | 40, each three ways |

Known weak spots:

- **Held over part of a face:** a warmed part reads up to 11% low at the edge of what is held. 20% is allowed for there, so close calls say "not proven".
- **Hollow struts** can read 8 to 12% high, which is the safe side.
- **Printed parts** count as weaker across their layers. That rule comes from published test data, and has not been compared with CalculiX.
- **Strengths are averages**, or the least a standard guarantees for some steels and alloys. A weak batch or a poor print holds less: ask for a safety factor that leaves room for it.
- **Hollow prints** were held against [256 beams that others bent until they broke](https://arxiv.org/pdf/2612.14877), nine kinds in three plastics. Walls and infill came out on the safe side. PETG and ABS broke at about the load given here or later (4% under it at worst, 35% over at most). PLA broke 4 to 24% under it: those prints were weaker than the 50 MPa counted on here, which is about the average of printed PLA.

## Being fixed

Single printed, pinned and bolted parts matched CalculiX like the kinds above, but wrong passes were found afterwards. They count as proven again once a new set of designs, with answers written down first, comes out with none:

| Kind | Compared with | How close | New designs so far |
|---|---|---|---|
| One printed part | CalculiX | stress within about 4%; how strong a print is comes from published tests | some of the 60 |
| Pinned parts, snug or with play | CalculiX | the link within 5%, a lightly loaded fork up to 9% high | 24, each four ways |
| Bolted parts | CalculiX with solid screws | within about 5% | 18 |

**The root of small arms, pins and lugs.** Found on 29 December: the stress at the root of an arm could be left out, and a part that should fail could pass. It happened to arms close to the edge of what is held, thin pins and lugs close to a much thicker wall, round arms under about 9 mm, arms shorter than they are thick, arms that taper, pins where they come out of their hole (about 10% low), and small rounds, such as a shaft's shoulder, right beside where the part is held (up to 35% low). Most read 10 to 40% too low, the worst 55%. Holes were read correctly. Until this line is gone, check such a root by hand: force times length, over the section modulus.

**Heat through solids.** An audit on 29 December found wrong passes in cases the earlier test designs did not have: watts put on a face (`heat 20 W on …`), the outside of a round part held at a temperature, and some thin round walls. A temperature could read up to 44 °C too low. That is fixed. In 32 new designs with watts on a face the hottest spot is between 2% too cool and 5% too warm against CalculiX, with no wrong pass; three read warmer than they say they may be off by, so a limit within 5% of the answer can fail when it should not.

## Only an estimate

These say "only an estimate" and are never a pass: airflow and the warming of air, fatigue (welds too), creep, wear and drops. How fast air cools a part rests on published formulas, compared with OpenFOAM: most cases are within 20%, some less.

## What every answer assumes

- **The model is right.** The loads, what is held and the material are what the design says. Something held by `fixed` does not give at all; a real clamp does.
- **Published material data.** The answer names the material, its grade and what it takes. Your batch or your printer may differ.
- **Friction and screws.** Parts that touch rub with the friction the answer gives, dry. Screws are steel of class 8.8 unless their line says otherwise (`brass`, `nylon`, `A2-70`, `12.9`); one of a material with no known screw strength is "not proven". They are tightened as `tight:` says; without it the answer names the guess it used.
- **What the design states counts.** A warm room weakens plastics and metals; one too warm for what is known of a material is "not proven". Welds and glue are in the safety figure, the weakest of them counts. A load that repeats or stays on for long needs `fatigue` or `creep` as well, and until the design has it the answer is "not proven". A print that gives no infill counts as 15% filled.
- **A pin in a hole of metal.** The skin right under a pin may give a little: it is shut in there and lies the better for it. So under the strip that is pressed, what pulls or shears counts, and how hard the strip is pressed: up to 2.5 times what the metal yields at where it is hardest, and 0.6 times that over the width of the pin (the second as EN 1993-1-8 has it for pins). In 72 published tests of bolts in steel plates that is at most three quarters of the load that first moved them for good. Plastics are judged by all of the stress, as is everything beside the strip.
- **Left out, and said so.** How glue peels and ages; knocks and wear of gear teeth.
- **No parts of our own tested.** Nearly all of this compares one calculation with another. Only two things were held against published lab tests: pins and bolts pressed on steel plates, and how metals bear repeated loads.

Test anything that could hurt someone or break something.
