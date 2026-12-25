# dd12-wood-vice

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Half nut wrapping 180° (my design error):** the failed `gap(half_nut, screw, pose: "rod=90")` found it. W0520 and W0570 gave only generic fixes ("move one, or make room"). For a split nut, they should say the sides at the parting line don't clear, and give the wrap angle or drop that does.
- **Tr20x4 thread:** the thread docs cover only ISO 60° threads. The digest said the two cosmetic threads "screw together only after the hole is tapped", yet W0520 and W0570 still reported them as a collision. I drew a plain 16 mm bore and accepted both warnings. The docs should show trapezoidal threads and half nuts, and mated cosmetic threads should not count as overlap.
- **Welded frame not solved:** the first skip said "did not finish within its budget", the next "about 142,095 small pieces to solve, at most 60,000". Neither named the parts or features using up the pieces. I solved stand-ins in `scratch/`, so the file has no weld check. The front stand-in had 6 mm welds, and I didn't re-solve it after changing them to 8 mm.
- **Pins and ring drawn outside their holes:** the hardware notes said only "in a d8 hole right through", with no warning. They should give the drawn position and warn when a part lies outside its hole.
- **`param jaw_w = 7 inch in 150..260`:** the range was read as inches ("3810 mm..6604 mm"). The error should say that the bounds take the value's unit.
- **Several `with` lines joined by `;` in a one-line `for`:** this gave "`guide_bar2` is not a clause". It should say "put each joint on its own line".
- **Loop variable `p` and a feature named `p`:** this gave "expected a feature name, found `[`". It should say the name is already the loop variable.

**2. What would have shown them**
- The `y=25` section at `rod=90` shows whether the nut clears. The default views show only the built pose.
- The default front and right views showed the stray pins. No digest line did.
- Only my simplified weld model showed the 12 mm plate yielding (0.8). The plate checked alone, held at its bar holes, passed at 2.98. A note that holding the holes hides the bending from welded bars would help.

**3. Other confusing or missing things**
- `assembly_order` failed with "finds no way out past the rest" for ten parts. It didn't say whether the nut and screw overlap was the cause. I removed the check and told you assembly order was unchecked.
- A `stop_pin` at two points gave "place it at one point", although other features take lists.
- Unit errors such as "mm^-1·t·s^-2·rad^-1" were hard to act on. The cause was `acos` returning an angle.
- W0731 warns about a cross pin that is meant to pass through a shaft.

**4. What I wanted but couldn't do**
- Draw a real trapezoidal thread and a nut that engages it.
- Tie jaw travel to screw turns only while the nut is engaged. I didn't find a way in the docs I read.
- Run a weld check on the real assembly with the small holes left out. The docs list `ignore:` for single-part checks, and I didn't try it on the assembly.

**5. The single most useful change**
Make `assembly_safety` and `weld_safety` simplify small holes and threads by themselves, and list what they left out. The check that found the weakest part could then stay in the design file.
