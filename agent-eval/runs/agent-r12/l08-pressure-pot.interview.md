# l08-pressure-pot

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should say**
- **Two `at`s on one line (E0106).** I wrote `at circle(n_bolts, d: bolt_circle) at {z: -flange_t - 1}`. The fix, "a pattern is moved with its `center:`", was clear, but the quick reference's `at circle(6, d: 40, start: 30)` never mentions `center:`. I didn't try it; I switched to `cut hole … on flange.top`.
- **Hardware count (E0107).** I wrote `x{n_bolts}`, as text allows `{…}`. The message said "hardware needs a count like `x4` after its words, before `{`". It should say "the count must be a plain number; it can't be computed", if that is the rule. I had to hard-code 12 and 24, and turn `n_bolts` from a `param` into a `let`.
- **Rim chamfer (my mistake).** `chamfer body.top.edges 1` also chamfered the 12 bolt holes, cutting into the bolt heads' seats. The quick reference says `edges(base.top, base) skips holes`, but I missed it. No warning came.
- **Pressure area.** I found no way to press only inside the seal, so it acts on the whole underside: 14.9 kN instead of about 11.4 kN. That errs on the safe side, but I should have told you in my reply and didn't.

**2. What would have shown it**
- The chamfer: yes. The digest said "13 edges (1 along `body`, 12 along `bolts`)", and the zoomed section at y=0 showed it. A warning that a chamfer reduces a bolt head's seat would be better.
- The pressure area: yes, the `loads` block gave "49,551 mm², 1 face".

**3. Confusing or missing**
- "M8 through `lid.bolts` x12 go into nothing in the design" stayed although the bolts pass through the pot's flange and a nut line exists. I didn't place the nuts `at` holes in the final file, which may be why.
- "hollows open to the top" describes a groove that opens downwards.
- "fine FEA: the quick one could not answer" and "peak stress may still change" leave it unclear how far to trust the number.
- `fixed lid.bolts` holds the hole walls rigid, which is optimistic for a bolted lid. I saw no warning of that in the part I read, so I added a hand formula for a lid free to tilt.
- The O-ring catalogue lists metric sizes only to 120x5, so 210x5 was not there as metric. I didn't check the AS568 list.

**4. What I wanted to write**
- Pressure inside a given diameter. `within` is documented with x, y, z ranges only.
- A hardware count tied to a parameter.
- Bolt preload, gasket seating and lid lift-off as checks. I saw none in the sections I read, but didn't search everything. I worked out preload by hand.

**5. The one change**
Add a bolted-pressure-joint case: pressure inside a seal diameter, bolts with preload, and checks for bolt load and gap at the seal. That is the core of this question, and I had to do much of it by hand.
