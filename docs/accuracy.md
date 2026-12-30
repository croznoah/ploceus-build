# How far to trust the simulation checks

What has been compared with an outside answer, how closely it agrees, and what is only an estimate. As of December 2026.

Each kind of check below was compared with [CalculiX](http://www.calculix.de) on a mesh of its own, or with an exact answer. Then a set of new random designs, frozen before anyone looked at the results, had to come out with no wrong pass and no wrong fail. An answer too close to its limit to be sure of, or one that has not settled, says "not proven", and that is never a pass.

## Proven

| Kind | Compared with | How close | New designs |
|---|---|---|---|
| One part, strength and bending | CalculiX; NAFEMS LE1, LE10, LE11 | stress within about 4% (benchmarks 1%) | 60, each four ways |
| Glued parts | CalculiX | within 1.6%, lightly loaded blocks 5% | 24, each four ways |
| Pinned parts, snug or with play | CalculiX | the link within 5%, a lightly loaded fork up to 9% high | 24, each four ways |
| Bolted parts | CalculiX with solid screws | within about 5% | 18 |
| Vibration | CalculiX; NAFEMS FV32 | within 0.7% | 40 |
| Buckling | CalculiX | within 0.4% | 32 |
| Linkages, gears, ratchets, sliders | exact geometry and equations of motion | times within 0.4%, forces within 0.7% | about 1,700 |
| Stress from heat | CalculiX; NAFEMS T1 | within 3% | 40, each three ways |

Known weak spots:

- **Held over part of a face:** a warmed part reads up to 11% low at the edge of what is held. 20% is allowed for there, so close calls say "not proven".
- **Hollow struts** can read 8 to 12% high, which is the safe side.
- **Printed parts** count as weaker across their layers. That rule comes from published test data, and has not been compared with CalculiX.

## Being fixed

**The root of small arms, pins and lugs.** Found on 29 December: the stress at the root of an arm could be left out, and a part that should fail could pass. It happened to arms close to the edge of what is held, thin pins and lugs close to a much thicker wall, round arms under about 9 mm, arms shorter than they are thick, arms that taper, pins where they come out of their hole (about 10% low), and small rounds, such as a shaft's shoulder, right beside where the part is held (up to 35% low). Most read 10 to 40% too low, the worst 55%. Holes were read correctly. Until this line is gone, check such a root by hand: force times length, over the section modulus.

**Heat through solids.** An audit on 29 December found wrong passes in cases the earlier test designs did not have: watts put on a face (`heat 20 W on …`), the outside of a round part held at a temperature, and some thin round walls. A temperature could read up to 44 °C too low. That is fixed. In 32 new designs with watts on a face the hottest spot is between 2% too cool and 5% too warm against CalculiX, with no wrong pass; three read warmer than they say they may be off by, so a limit within 5% of the answer can fail when it should not.

## Only an estimate

These say "only an estimate" and are never a pass: airflow, fatigue (welds too), creep, wear and drops. How fast air cools a part rests on published formulas, compared with OpenFOAM: most cases are within 20%, some less.

## What every answer assumes

- **The model is right.** The loads, what is held and the material are what the design says. Something held by `fixed` does not give at all; a real clamp does.
- **Published material data.** The answer names the material, its grade and what it takes. Your batch or your printer may differ.
- **Friction and screws.** Parts that touch rub with the friction the answer gives, dry. Screws are steel of class 8.8 unless their line says otherwise (`brass`, `nylon`, `A2-70`, `12.9`); one of a material with no known screw strength is "not proven". They are tightened as `tight:` says; without it the answer names the guess it used.
- **What the design states counts.** A warm room weakens plastics and metals; one too warm for what is known of a material is "not proven". Welds and glue are in the safety figure, the weakest of them counts. A load that repeats or stays on for long needs `fatigue` or `creep` as well, and until the design has it the answer is "not proven". A print that gives no infill counts as 15% filled.
- **Left out, and said so.** How glue peels and ages; knocks and wear of gear teeth.
- **No real parts yet.** All of this compares one calculation with another. Tests on real parts have not been made.

Test anything that could hurt someone or break something.
