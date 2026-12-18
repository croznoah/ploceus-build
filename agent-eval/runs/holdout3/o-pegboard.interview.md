# o-pegboard

## Problems

A reviewer found these problems:
- judge: Both pegs are plain straight cylinders with no upturned hook or latch; the shelf load tips the plate about its bottom edge and pulls the pegs straight out of the board, so the hook would not stay on the pegboard

## Answer

1. **What I assumed.** I treated two snug pegs through the holes as enough to hold the hook on. I didn't work out the load path. A shelf carrying scissors pulls the plate's top away from the board and turns the hook about its bottom edge. Straight pegs then slide out, because nothing locks them in the holes. I never considered a downturned peg tip, a latch or a bent hook, so I didn't weigh any alternative. The "walk through one use" step in the workflow was there, and I skipped the "what carries load and which way" part. I also called the part "hook" without it hooking onto anything.

2. **Did I see it.** No. The right view shows plain straight pegs, but I only checked their spacing and length. I never asked what stops them pulling out. Nothing in the digest could have shown it, since the `checked:` note says it doesn't test "whether it does its job". Two things would have made it visible: a `reference` pegboard part with 6 mm holes at 25 mm pitch, and a prompt to describe how the part stays attached.

3. **What was missing or misleading.**
   - The prompt covers fit, clearance, hands and stability ("that it stands or mounts stably"). It has nothing about retention, meaning what keeps a mounted part from coming off, or about pull-out and tipping loads.
   - The pegboard was something I should have modelled as a `reference` part. I judged my own sizes from memory, the very thing the prompt warns against, and the build raised no warning about it.
   - A clean "0 errors, 0 warnings" build plus the `checked:` line made the design look finished. The note does list what wasn't checked, but it's generic boilerplate.

4. **Single change.** Add a mount-retention step to the workflow checklist: "for anything that hangs or clips onto something, say which feature resists pull-out and tipping, and model the mating part as a `reference`." A pegboard example in the docs would help too, with pegs that have a bent or latched tip. That would have made me design the hook shape instead of straight pegs.
