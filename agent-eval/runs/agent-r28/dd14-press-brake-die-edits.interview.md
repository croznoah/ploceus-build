# dd14-press-brake-die-edits

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Groove face name.** `load … on beam.groove.top` gave E0641, "`beam.groove` has no face `top`". The faces it listed were `opening` and four sides, with no `floor`. Re-placing the cut `on bar.bottom` gave me `floor`. The message should say: "a cut placed with `at` has no floor; cut it `on bar.bottom` and use `groove.floor`".
- **Knock-on skips.** That one bad load line made the beam checks skip with "load case `bend` does not both load and hold `beam`". It should say "skipped because of E0641 on line 126".
- **Indexing a part with a param.** `gap(punch, die[v_fit])` gave "unknown name `die`… did you mean `die2`". The skip line gave a different reason: "one copy is measured by width, depth…". Neither said a param index isn't accepted there. I looped over all three dies instead, so two of every three gap checks are trivial.
- **`include` without `use`.** The error and its fix were clear. The mistake was mine, since the instructions already say it.
- **Springs 4 mm too low.** My die groove cut away the base under the springs. My lift formula used the old height, and its check still passed at 173 N. The correct figure was 157 N.
- **Clamp screw drawn sunk.** Hardware placed at the tapped hole put the head inside the clamp. The digest only said "length not checked". It should also say "the head is inside `clamp`".

**2. What would have shown them**
- **Springs:** N0303 did show it: "`spring1`, let go where it is modelled, does not stay: it moves 4 mm". It is only a note. For a part drawn as touching, I would make it a warning.
- **Clamp screw:** the zoomed section at x=0 showed it.
- **Face name:** no view shows it. A list of face names per feature in the digest would.

**3. Other confusing or missing things**
- W0525 assumed that a face that `rests` is against "a wall or a table". Mine was a press pad covering only part of the face, so I had to accept the warning.
- The lift check printed the weight side in "mm³" although it was newtons, and showed 7.85e-6 as "0.000008".
- `ploceus hardware 2.5x25 din 2098 spring` found nothing and suggested wood screws. I had to script a search by rod size and length.
- Two `structural:` notes for the pad mentioned the beam's bad load line, which was confusing.

**4. What I couldn't write, or found no way to write**
- A bought spring drawn at its fitted length, with its force checked. I used a tube and hand-entered the rate, free length and shortest length.
- A sheet that bends as the punch comes down. I built bent sheets in scratch files.
- A part that lifts and then slides out. I tested the die removal in a scratch copy, already raised. A small carrier part might have done it, but I didn't try.
- An off-centre ram load through the whole assembly. I didn't try this, so it is a gap in my testing as well.

**5. The single change that would help most**
Make bought springs real parts between two faces: `spring between base.die_groove.floor and beam.bar.bottom`. The build would then work out fitted length, force and shortest length over the travel. That would have prevented the 4 mm mistake and replaced my hand-written checks.
