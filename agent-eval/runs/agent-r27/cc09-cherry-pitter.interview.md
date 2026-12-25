# cc09-cherry-pitter

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the messages should say**

- **Loop variable over a list of points.** `for i, c in cups { part pin[i] … at {x: c.x, y: c.y, …} }` gave "expected `)` to close the parenthesis, found `i`", pointing at `c.x`. `for c in cups: {x: c.x …}` inside a list worked. I guessed that the name was being replaced by text and wrote `cups[i].x`, which built. I never confirmed the cause. The message should say: "`c` is a point here; write `cups[i].x`", or the form should work.
- **Two `with` lines joined by `;` in an assembly loop.** This gave "`pin` is not a clause … did you mean `in` (tried: it builds)?". That suggestion is misleading. The later error, "put each feature or item on its own line", was the right one. The instructions say `;` works between features, but not that it fails in `assembly`.
- **Wrong lever angle.** This was my mistake: I used `asin` where the slot geometry needs `atan`. The build gave W0520, a 59 mm³ overlap of lever and cross bolt. It did not say that the head travelled 43.28 mm against 41 intended and entered the deck by 0.28 mm. The N0311 line I saw was cut off with "… [more: --detail N0311]", and I did not open it, so the travel may be in there.
- **Tray click.** W0570 correctly said the tray hit the ridge from 1.59 to 68.25 mm. It could add: "a catch must be free on both sides within 15 mm; relieve the underside". The assembly doc does state that rule.
- **Lever 0.03 mm from the head.** This appeared only as W0755, about elephant foot. A plain "`lever` and `head` are 0.03 mm apart and move against each other" would be clearer.
- **W0752 on the tray's edge groove.** It reported a 63.5 mm bridge, but the groove was open along its side, so it was really about a 3 mm overhang. The suggested roof "rises 31.8 mm" in a 14 mm tray. It should measure the short way and suggest a 45° slope.

**2. What would have shown them**

- **Angle:** the pressed pose did show it, in the line "posed lever=-37.36; moved with it: head=-43.28". The full build digest should print that travel.
- **Lever clearance:** a list of the smallest gaps between moving parts, over the whole motion, would have shown it. I added `gap` checks afterwards.
- **Syntax errors:** no view would help.

**3. Other confusing or missing things**

- `ploceus hardware M8 hex bolt` returned the fully threaded screw. I needed "Hex head bolt, part threaded", and found that name only through a failed search.
- "Stainless spring" has 374 sizes and no filter for rod, length or rate, so I looped over the list in the shell.
- The digest was "over the budget of 8000" characters, which hid useful notes such as N0311.
- I found no guidance on food contact when I searched the docs for "food".

**4. What I could not write, or found no way to write**

- A spring that shortens as the head moves, with its force counted. I drew plain sleeves and worked out the force by hand.
- Placed washers and lock nuts on a moving bolt that also count in the parts list. I drew them and listed them again as quoted text, so the two can disagree.
- I did not search every topic for these, so a way may exist.

**5. The one change that would help most**

Print a short, never-truncated motion summary in every build: each driven part's travel, and the smallest gap between moving parts with where it occurs. It would have shown both the lever angle error and the 0.03 mm clearance directly.
