# aa08-swing-sign-weld

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Wall plate turned 90°.** I wrote `rounded_box(200, 275, …) along +x` expecting width to run up the wall, but it runs along y. The quick reference doesn't say where `w` and `d` go under `along`. It should say: "`along +x`: w runs along y, d along z." W0510 did show the mismatch, by giving the cut's range next to the part's.
- **Checks not run.** The skip line said only "not simulated: the build was stopped first". It should give the reason and a way out, e.g. "CPU limit reached; use fewer threads or one case". On all cores, a single weld check used up the CPU limit. On two cores (`taskset -c 0-1`), the whole design finished in 76 s of CPU time. I found that by guessing.
- **Anchor pull.** My first formula covered only sideways wind and gave 728 N instead of 1,091 N. That was my mistake. No tool result gave the pull on each bolt.
- **Fatigue.** I loaded the gusts from one side only. The result says "over all of it and none", so it doesn't cover wind that reverses. Full reversal would roughly halve the 3.4 margin, and I should have told you that. The docs should show how to write a reversing load.
- **Smaller errors.** A flush cap can't take a fillet weld (E0645), and a shackle pin the same diameter as its bow fails (E0520). Both messages were clear.

**2. What would have shown them**
- The front or right view shows the turned plate, and so does the digest's size line (`y -100..100, z -137.5..137.5`).
- No view or line showed the anchor pull. A "reaction at each hole of `plate.bolts`" line under `loads` would have.

**3. Confusing or missing**
- W0740 appeared ten times, once per part and load case. Once per part would do.
- Stopped builds still listed W0577 as a warning although the design accepts it.
- The digest calls the tube "machined" and "held 3 ways up". That makes no sense for bought tube cut to length.

**4. What I couldn't write**
- A wind load from speed and drag; I worked it out by hand.
- Steel tube as stock with a cut length.
- Resin anchors and shackles: the catalogue has "nothing for `anchor`" or `shackle`, so both are unplaced text lines.
- A check on anchors in brick, or on the sign slamming into the arm.

**5. The one change**
Report the pull and shear on each fixed hole for every load case, with a check such as `anchor_pull(plate.bolts) <= 1.5 kN`. On a wall bracket the anchors are probably the weakest link, and here they rest on my hand calculation. Next would be limiting solver threads by default.
