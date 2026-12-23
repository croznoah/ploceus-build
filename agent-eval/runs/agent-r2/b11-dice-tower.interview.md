# b11-dice-tower

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should have said**
- **Dice stalling at the gate:** this took the most rebuilds. `lands` said where a die stopped ("`turret.shell` near (18.7, -29.5, 42.1)"), but not why. It should say something like "wedged: top corner under the arch shoulder, floor to roof 29 mm, die needs 31".
- **A pass that was too generous:** `lands` passed dice still sitting in the doorway, at y about -42, because their centres were just inside the tray's area. It should warn "passes, but still touching the ramp".
- **Baffle poking through the funnel:** E0598 was clear, but six E0520 errors followed it. They should be marked "probably caused by the first error". The advice to "move one shape by 0.01 mm" was misleading there.
- **`keep with turret`:** this gave E0576. The quick reference shows `with` but doesn't say the other part must have a joint.
- **Parapet notches cutting through the tower:** this was my mistake. The wall check caught it only through a thin sliver.

2. **What would have shown them**
- The x=0 section showed the ramp kink and the notches. The arch shoulder needed a section at x=18, and I looked at that too late.
- "10 holes or loops through" hinted at the notches. "Cut `par_ns` also goes through `shell`" would have been direct.
- A picture of the die where it stopped would have helped most.

3. **Confusing or missing**
- W0526 said `post` stops short "without touching it", although the post was joined through the deck and `single_solid` passed.
- W0570's "15 mm snap window from the modelled pose" makes a click at the far end of travel a warning.
- `--detail N0604` still ended in "and 29 more".
- I saw no statement of the drop simulation's default friction, how it treats bounce, or whether N0303 drops dice together. I told the user that it barely counts bounce and that three dice were dropped together. Both were my inferences from results and the `against:` text.

4. **What I couldn't find a way to do**
- Run many drop positions and angles in one check. I generated separate files instead.
- Limit a cut to one feature, or declare a click at both ends of a slide. There may be ways I missed, as I didn't search the docs for either.

5. **Best single change:** make `lands` try many starting poses, then report the pass rate, the cause of each jam and a picture of the worst one.
