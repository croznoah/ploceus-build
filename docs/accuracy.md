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
| Heat through solids | CalculiX; NAFEMS T2, T3, T4 | within 0.8 °C, of up to 80 | 32 |
| Stress from heat | CalculiX; NAFEMS T1 | within 3% | 40, each three ways |

Known weak spots:

- **Held over part of a face:** a warmed part reads up to 11% low at the edge of what is held. 20% is allowed for there, so close calls say "not proven".
- **Hollow struts** can read 8 to 12% high, which is the safe side.
- **Printed parts** count as weaker across their layers. That rule comes from published test data, and has not been compared with CalculiX.

## Only an estimate

These say "only an estimate" and are never a pass: airflow, fatigue (welds too), creep, wear and drops. How fast air cools a part rests on published formulas, compared with OpenFOAM: most cases are within 20%, some less.

## What every answer assumes

- **The model is right.** The loads, what is held and the material are what the design says. Something held by `fixed` does not give at all; a real clamp does.
- **Published material data.** The answer names the material, its grade and what it takes. Your batch or your printer may differ.
- **Friction and screws.** Parts that touch rub with the friction the answer gives, dry. Screws are steel of class 8.8, tightened as `tight:` says; without it the answer names the guess it used.
- **No real parts yet.** All of this compares one calculation with another. Tests on real parts have not been made.

Test anything that could hurt someone or break something.
