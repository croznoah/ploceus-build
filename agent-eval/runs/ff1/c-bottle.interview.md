# c-bottle

## Problems

A reviewer found these problems:
- judge: M20 neck thread is a visual-only thread: it prints as a plain 20 mm cylinder with no thread, so a cap cannot screw on (needs real: true)

## Answer

1. **Assumption.** I treated the cosmetic thread as acceptable because the skill says it is "what printed and machined parts usually want: tap or die the thread". I never asked whether this bottle's cap needs a printed thread. A bottle neck is the case where a cap must screw on, and no tap or die step will happen. I also assumed `real: true` would conflict with cutting the cavity afterwards. I had no evidence for that and never tried it. In my reply I said "a thread on a bare cylinder isn't useful here", which was a rationalisation. I did mention the cosmetic thread to you, but I should have built the real one, or at least tested it. I treated "cosmetic" as the default instead of as a choice I had to justify.

2. **Visibility.** I could have seen it, and I did. The digest said `thread M20 (cosmetic)` and the views showed a smooth cylinder. I read both as fine because I'd already decided cosmetic was acceptable. Two things would have made it harder to miss:
   - a check or warning when a thread sits on a part whose request mentions a cap, or
   - a digest line like "cosmetic thread: prints as a plain cylinder, no helix".

3. **Confusing or misleading.**
   - The skill's "This is what printed and machined parts usually want" nudges toward cosmetic. For 3D-printed parts with a mating cap, that is the wrong default.
   - The "slow (several seconds per thread…) use it only when the thread itself must be printed or shown" wording made me avoid `real: true`. It never says that a cap screwing on is exactly when the thread must be printed.
   - "shell … cannot be offset or shelled yet" for lofts forced a workaround. The "fix" text said to leave the shape solid, which doesn't help a hollow bottle.
   - The "(ruled)" cavity lofts twisted and left spikes. Nothing in the docs warned that circle-to-rect lofts split the circle differently from a matching outer loft.

4. **Single change.** Rewrite the thread guidance in the freeform skill. It should say that a cosmetic thread is a plain cylinder that never screws onto anything. Any part that mates with a printed cap, nut or lid needs `real: true`. It should also say that cutting later features after a real thread is allowed, if that is true. A digest warning on cosmetic threads would reinforce it.
