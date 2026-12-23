# e08-coin-sorter

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**

- **Mirrored cuts.** With `cut polygon … along nv`, the outline's x runs the opposite way from `add polygon … along nv`. I found no mention of this in what I read of the placement doc (part of its output was truncated). W0510 did help: "it cuts x -208.5..1 … and the part is at x -5..212.5". It should add: "a cut's outline is seen from behind along its direction, so x is mirrored". My `grooves` cut had the same mistake and got no warning of its own.
- **`lands` stalls.** The message says "stops on … and never reaches", but not why: at rest, wedged, or out of simulated time. Some coins stopped partway along a 20–22° rail, and I still don't know if that was physics or the solver. It should give the reason, the final speed, the contact forces, and how round shapes are modelled.
- **Overlapping start.** I started larger coins at x = 17.5, where by my arithmetic they overlapped the funnel rib. My filter showed only the `lands` line, so I may have hidden an overlap warning. The `lands` line itself should say "starts 0.4 mm inside `funnel.rib`".
- **Units.** `y: cs` gave "expected a length, got a plain number", while `0.3*cs` was accepted. The fix line should say "write `1 mm*cs`".
- **Friction `.15`.** All those checks failed to parse, and I had filtered out the error text. Accept `.15`, or say "write 0.15".
- **Screws.** N0200 said the screws "go into nothing", though the section showed the holes lined up. Placing the hole `on body.bottom` fixed it. It should say which way it assumed the screw points.

**2. Would a view have shown it?**

- Mirrored cut: yes, the first iso render showed dividers sticking out through the plate.
- Screws: the section at x=3.6 showed the holes were fine, so the note was misleading.
- Coins slipping through or hanging: no still view showed this. Only `lands` did, and its contact points were very useful. A picture of the stopped pose or path would have saved many runs.

**3. Other confusing or missing things**

- "`gap(tray1, housing) is 0 mm (they touch)`" passed my `>= 0` check, which therefore proved nothing. That was a weak check on my part.
- The `lands` docs don't state the default friction, time limit or accuracy.
- Tray notes about "ml of water standing after a rinse" were noise here.

**4. What I couldn't write or do**

- Define a function or a local tilted frame. I repeated long `s*sn - n*cs` expressions everywhere. I saw no way to do either, but didn't search every doc.
- Run one `lands` check over several coins, start points and frictions. I scripted that in Python with temporary files.
- Give a coin a starting speed; I found no option for it.

**5. Most helpful single change**

Make `lands` explain itself: give the reason for stopping, warn about a bad start, save a picture of the path, and accept lists of starts and frictions. Most of my effort went into working out what its stalls meant. A local tilted frame would be second.
