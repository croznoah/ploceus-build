# n07-owl-bookend

## Problems

A reviewer passed the design.

## Answer

**1. Problems and the messages behind them**

- **Strength checks never ran.** The skip said "build again and it goes on from there (what is solved is kept), or put `fine: true` on this check". I rebuilt twice more and got the same skip word for word. With `fine: true`, the build hit the 90 s CPU limit twice. It should say whether any progress was saved, how much CPU the solve needs, and "this shape is too detailed: solve a simplified copy". I worked that out myself; the copy solved in about 4 s per part.
- **Where `fine: true` goes.** The message says "put `fine: true` on this check". I wrote it after `>= 2` and got "unexpected `fine` after this item". It should show `safety_factor(cute, fine: true) >= 2`.
- **False bed warnings.** The toes' mesh dipped about 0.02 mm below the flat base. The digest then said "stands 147.1 mm tall on 0.2 mm² of bed", called the 8000 mm² plate an island in mid-air, and suggested printing on another side. It should say "`toes` reaches 0.02 mm below the base", or ignore dips that small. The N0604 note still said "0 mm² on the bed" after the warnings cleared.
- **Load on the wrong face.** `flat.side(+x)` picked a 61 mm² sliver on one owl, while the mirrored name on the other gave 12,172 mm². Only the area in the loads list gave it away. A warning for a load on a tiny face would help.
- **Floating highlights and pupils.** W0511 caught these, but gave no distance. "0.5 mm short of the pupil floor" would have been enough to fix it.

**2. What would have shown them**

- The loads list showed the wrong face, and W0511 showed the loose pieces.
- No render I made showed the toe dip. I found it by reading the STL. A "lowest point: feature, z" line would have shown it.

**3. Other confusing things**

- When a render ran out of time, I got "nothing new to show" or "image not found", with no clear reason. I had piped the output through `tail`, which may have hidden it.
- `ploceus inspire owl` only returned a usage line, because it also needs an output file. I didn't retry it.
- The placement skill lists what `tilt` works for and leaves out ellipsoids, though the instructions say `tilt` "leans a feature". It worked on them.
- The part's `color` can't come from a list. The error was clear, but the loop documentation I had didn't mention it.

**4. What I couldn't write**

- `or` in an `if`: I nested two `if`s instead.
- A mirrored copy of a whole part: I didn't find a way, though I didn't search for one. I wrote both bookends out from a Python script.
- I didn't find a way to leave decoration out of the strength solve.

**5. The one change**

Let the strength solve skip small decorative features automatically, or through a line such as `ignore for strength: fluff, toes`, and keep its progress between builds. That would have turned both skipped checks into real results.
