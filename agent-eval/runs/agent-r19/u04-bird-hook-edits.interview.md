# u04-bird-hook-edits

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **Root fillet:** `fillet edges(plate, arm) 5` failed with E0520 on an edge between `plate.bottom` and `plate.round(1)`, which isn't in the visible root. `edges(plate.side(3), arm) 6` then also rounded the plate's long front edges. The quick reference says "`edges(a, b)` is where those two meet". My guess is that the equal-width parts' flush end faces had merged and counted as both. The docs should cover that case, and E0520 should say "this selection includes edges outside the joint; name the arm's side". Its advice, "just under 1 mm", pointed the wrong way.
- **Arm through the wall:** my stroke's round end stuck out 1.5 mm behind the plate. That was my error, but no warning came despite `mounted on wall`. It should say "`arm` goes 1.5 mm into the wall".
- **MILO on the underside:** I guessed `arm.side(5)`. The name line said "facing -z", but no warning said "text faces down".
- **Roll sunk into the shelf:** my error: I gave the shelf height as the cylinder's axis. W0520 caught it, but its fix was generic. It could say "raise `roll` 16 mm".
- **Screw recess too big to print:** my 12 mm choice. W0753 was clear.

2. **What showed them**
- Wall: the `y -52..1.5` range and the right view.
- Fillet: the "6 edges" line and the front view.
- Name: its feature line and the front view.
- Roll: the x=0 section.

3. **Other confusion**
- Strength checks were sometimes skipped with "build again and it goes on with this one", so I had to rebuild until they all ran.
- The lowest safety factor went from 3.06 to 8.05 in one edit. The plate got thicker, but the location of the reported peak also moved away from the screw. The digest should say when the judging method changes.
- N0604 suggested `print: +z` for layer strength without mentioning whether that would need support.
- The 8,000-character limit hid the hook's feature table, while the load lists stayed in full.

4. **What I couldn't do**
- I found no way to pick a stroke's face by a slanted direction: `side(+y)` was rejected on the tilted tip. I'd like `arm.side(nearest -y)`.
- I also didn't find a check for how tightly a push-in plug holds, so that fit is untested. I didn't search the docs for either one.

5. **Most useful change:** list each stroke's and polygon's numbered sides with their directions in the digest, or label them in a render. That would have prevented the misplaced name and the rejected `side(+y)`, and made the fillet selection easier.
