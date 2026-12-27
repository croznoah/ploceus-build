# Road to production ready

Written 2026-12-26 from three sources: your ideas, an independent review, and my own research and experiments.

**The approach:** stop fixing wrong answers one at a time. Fix the shared cause, make the kernel refuse any answer it can't back up, then check off one simulation type at a time against something outside Ploceus.

## Where we are

A random tester made 96 designs, then turned, scaled and reloaded each one. The answers should have stayed consistent.

| Kind | Clean |
|---|---|
| Single and glued parts | 70 of 72 |
| Bolted | 10 of 12 |
| Pinned | 7 of 12 |

Two of the nine faults are honest "not proven" answers. The other seven are inconsistent answers.

**Likely main cause for pins:** contact directions come from the flat sides of the mesh, not the true round surface. I tried exact directions plus rounder holes on four faulty pinned designs:

| Design | Pushed version | With both changes |
|---|---|---|
| 1001, as drawn / turned | 3.06 / 2.46 | 3.46 / 3.52 |
| 1004, as drawn / turned | 1.44 / 1.60 | 1.61 / 1.64 |
| 1006, as drawn / turned | 2.11 / 0.77 to 0.99 | 2.20 / 2.23 |
| 1002, twice as large | 0.005 | 3.40 |

This is an experiment, not in the code yet. Consistent isn't the same as correct, so step 4 checks it from outside.

## Your three ideas

- **Port a proven solver: no. Compare against them: yes.** Our element maths already agrees with CalculiX on the same mesh. The faults are in contact, meshing and the "proven" rule, which a port wouldn't fix.
- **Split up the tests: yes** (step 3).
- **One simulation type at a time: yes,** after steps 1 and 2, because every strength check shares them.

## To do, in order

### 1. Fix contact on round surfaces
- [ ] Put exact contact directions and rounder holes into the kernel.
- [ ] Make contact tolerances scale with the part. Several are fixed in millimetres today.
- [ ] Find out whether the same change helps the two faulty bolted designs.
- [ ] Refuse any answer where the contact forces don't balance the load.

**Done when:** textbook contact cases (Hertz, press fit, flat block) are within 2%, and turning or scaling a part changes nothing beyond its stated error.
**Cluster:** one job per design and variant, so 28 trials run side by side.

### 2. Make "proven" mean proven
Today the error estimate is mostly how much the last finer mesh changed the answer. One design claimed to be proven while its turned copy gave less than half the strength.
- [ ] Judge the error from three or more meshes, with a safety factor (the standard Grid Convergence Index method).
- [ ] Solve again on a separate, turned mesh. If the two disagree, say "not proven".
- [ ] Count leftover contact error in the estimate.

**Done when:** the 96 designs, plus fresh ones, give no wrong "proven" answers.
**Cluster:** rerun all 96 after each change. The second solve could roughly double solve time, so measure that here too.

### 3. Split up the tests
- [ ] One thing per test, each able to rerun alone.
- [ ] Topic groups: joints, point loads, buckling, heat, motion, printing.
- [ ] Last run's failures go first.

**Done when:** a fix can be checked with its own group. The full suite still runs before every push.
**Cluster:** groups while fixing, the full suite before a push. Can run alongside steps 1 and 2.

### 4. Check off pinned and bolted parts
- [ ] Judge the area right under a bolt head and around its thread by bolt formulas, not by mesh stress.
- [ ] Compare with CalculiX on **its own finer mesh**, with bolts modelled as solids. Today's comparison shares our mesh, so it can't catch mesh faults.
- [ ] Run 300 new designs of each kind.

**Done when:** 30 pinned and 30 bolted designs are within 5% of CalculiX, the 300 of each give no wrong "proven" answers, and at most 5% are "not proven".
**Cluster:** CalculiX has to be built there first. Then one job per design.

### 5. Check off the other types
Each needs an outside check, and a random run where one makes sense.

| Type | Outside check | Done when |
|---|---|---|
| Single and glued parts | NAFEMS LE1, LE10, LE11 | stress within 2%, plus 300 clean designs of each kind |
| Buckling and vibration | NAFEMS FV52, column formulas | within 1%, plus an allowance for parts that aren't perfectly straight |
| Motion | IFToMM problems, Project Chrono | positions within 0.1% |
| Heat through solids | NAFEMS T1, T3, T4 | within 1% |

**Cluster:** motion and heat share little code with contact, so they can run alongside steps 1 to 4.

### 6. Last check with the real app
- [ ] Fresh audits of the checks and docs.
- [ ] A last round of complex designs through the real agent.
- [ ] Every answer states the material grade, bolt class, tightness and friction it assumed.

**Done when:** two complex rounds in a row give no wrong answers from the build. That is production ready.
**Cluster:** solves the checks. The agents themselves run here.

## How we use the compute cluster

Measured on 2026-12-26:

| | |
|---|---|
| Full test suite | 2,192 tests, about 9 job-hours; the longest took 40 minutes |
| One pinned design with its variants | about 36 minutes |
| One bolted design with its variants | about 50 minutes |

300 pinned and 300 bolted designs fit in one night. The second solve in step 2 could double that.

**The routine:**
1. Try a fix here on one or two designs.
2. Send it to the cluster with every known fault and that type's test group.
3. If clean, run new designs overnight that were never used while fixing.
4. If those are clean, run the full suite, push, and check the type off.

**Rule:** many small jobs rather than a few big ones, since they start sooner.

**Why 300:** no failures in 300 random designs means, with 95% confidence, a failure rate under about 1% for designs like those. The 12 of each kind so far show far less.

## Your decisions

- [ ] **Airflow, fatigue, creep and wear:** I suggest calling these "estimate" in the result text for now. The airflow model ignores friction in the air, and the wear model says it can be off about three times either way. The alternative is checking airflow against OpenFOAM before we call this production ready, which adds a large piece of work.
- [ ] **One real-world test:** pull a pinned part and a bolted bracket until they start to give. It's the only check that doesn't rely on another program.

## Not now

New language features, new simulation types, speed work, and porting a solver.

## Sources

- Round contact surfaces: [Abaqus manual](https://ceae-server.colorado.edu/v2016/books/usb/pt09ch38s01aus181.html)
- Error from several meshes: [NASA](https://www.grc.nasa.gov/www/wind/valid/tutorial/spatconv.html)
- Contact benchmarks: [NAFEMS R0094](https://www.nafems.org/publications/resource_center/r0094/) (the full problem set is paid)
- Strength benchmark LE10: [Abaqus manual](https://ceae-server.colorado.edu/v2016/books/bmk/ch04s02anf10.html)
- Motion: [IFToMM library](https://www.iftomm-multibody.org/benchmark/browse/), [Project Chrono validation](https://projectchrono.org/validation)
- 300 designs: [rule of three](https://en.wikipedia.org/wiki/Rule_of_three_(statistics))

Target values for the other NAFEMS problems still need to be confirmed from a free source.
