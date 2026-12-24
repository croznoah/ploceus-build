# i05-tv-bracket

## Problems

A reviewer passed the design.

## Answer

1. Problems, one by one:
- **`assembly_safety` never answered.** All four checks on 7 bolted parts were skipped: "did not finish within its budget (14.0 s…)". The advice was `fine: true` for "up to 20 s". I didn't try it; I replaced the checks with hand-worked couples per part. So the joints were never solved together. The docs should say how many parts or contacts it can handle, and show how to pass a joint's load on by hand.
- **`safety_factor(strap[2]) >= 4` with no case took the worst case.** I meant the resting load. The message did say "in case pulled", but the quick reference doesn't say that leaving out `case:` means all cases.
- **FEA ran out of time across checks.** "build again and it goes on from there" was true, but I rebuilt several times. One rebuild made no progress: "the machine was busy". A line such as "3 solves left, about 2 builds" would help.
- **`rotate 30` gave E0106.** That was my guess; the fix line suggested `spin 90` and it worked. The quick reference doesn't mention `spin`.
- **W0755's first fix was wrong for the splice.** It offered a chamfer or a wider gap. The later message said a chamfer "does not clear it (checked on a copy)".

2. The digest showed most of it: the skip lines, the FAIL lines and W0685 for the short screws. The `x=100` section showed the arm and screws clearly. No view showed the end-tipping risk; I worked that out by hand. `tip_angle` exists, but I didn't try it.

3. Other confusing things:
- W0740 says "nothing holds it in the model" about a tray that is screwed to an arm. It should say the screws are ignored outside `assembly_safety`.
- `assembly_order()` passed with "4 x M5 through `splice.holes` into `soundbar`". The real screws go from the tray into nuts in the splice, so that text looks wrong.
- "assumes solid" is stated clearly, but it is easy to miss that 6 walls and 50% infill fails my pull case. I only found that with a separate build.

4. I wanted to put one load on the soundbar and have it carried through tray, arms, screws and straps to the TV. I also wanted a check for a long object tipping off its support when pressed at one end. There may be a way to do that which I didn't find.

5. Make `assembly_safety` finish on a small bolted bracket, perhaps with a fast mode that treats screws as simple links and reports the force in each. That would have replaced my hand-worked loads, which are the least proven part of this design.
