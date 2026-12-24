# s09-periscope

## Problems

A reviewer passed the design.

## Answer

**1. Problems and messages**
- **Print side:** I wrote `print: (if q > 0 then "-z" else "+z")` and got E0101, "expected a side: +x, -x, +y, -y, +z or -z". It should add: "or a flat face, such as `plate.bottom`; no expressions here". That face form is what worked.
- **Outline chamfer:** E0514 said "`shell` has no face `side`" and listed eight faces. It should offer `edges(shell.top, shell)`. My instructions did have that form, so this was partly my slip.
- **Strength check:** the sideways-push FEA "did not finish within its budget". The message suggested `fine: true` or a slice of the part. I tried neither and deleted the check, so that strength is unproven.
- **Locked parts:** W0577 for the cap and tube said it "may only come from `lower.seam` failing". It was still there once the seam was fixed. It also talked mostly about printing the parts together. It should say: "if this snaps in, check the arm, then accept".
- **Bridging:** the W0752 fix proposed ribs across the eye opening, which would block the view. Sloped shoulders solved it, and the message should suggest them.

**2. What would have shown them**
- The digest showed all of these. The `min_wall` check also caught thin tube corners (1.175 mm) that I had missed.
- The small studio render made the upper opening look half closed. A zoomed back view settled it.

**3. Confusing or missing**
- N0301 called the neck "4.7 mm thick" and estimated "about 1%" strain. The fingers are 2.2 mm thick plus a 1 mm bead, and my FEA of one finger gave 0.376% at a slightly smaller bend. It seems to ignore the slits.
- My search for `flex_strain` in the assembly topic found nothing, though N0301 sends you there for snap fits.
- The default digest cut many notes short, so I needed several `--detail` calls.

**4. What I could not write**
- An `if` inside `print:` or as a part in `gap(...)`. The `gap` check was skipped with "give a part, or part.feature".
- I found no way to say "this part again, turned over", so I put sign factors through every outline. I didn't search the docs for one.
- I know of no line-of-sight check through mirrors. I worked out the view by hand.

**5. Most useful single change**
Add a way to place a turned or flipped copy of a whole part or group of features. It would have removed most of the sign arithmetic and the `print:` problem.
