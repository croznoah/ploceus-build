# d05-vase

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the message or doc should have said**
   - **Shell on the wavy loft (E0520):** it said "the walls (2.4 mm) are thicker than half of a wall of the part somewhere". The part was still solid, so that was misleading. The suggested fix, "make the walls thinner", also couldn't help, since it said the smaller sizes it tried failed too. It should say: "The offset of this wavy, twisted side folds at the lip. Cut a second loft with smaller outlines instead." The freeform doc says `shell` works on lofts, with a limit on tight curves, but doesn't show this way out.
   - **Rim fillet at some settings (E0520):** "edge 8 is used by 1 coedges" is kernel language. It should say which radius fits. I filtered the output to the error lines, so I may have missed a fix printed below it.
   - **`accept W0577 water.fill` (W0591):** it said this "matches no warning", then listed W0577 as reported. It should say "write `accept W0577 water`".
   - **My own mistake:** I guessed `shell … floor:`. The shell doc has the right form (`with body.bottom: 5`), and I hadn't read it.

2. **Would a view or digest line have shown it?**
   - The digest showed the shell failure clearly (`walls shell FAILED`), and the section view showed a solid vase.
   - The fillet failures only appeared when I built other parameter values. A digest line testing each `param` at both ends of its range would have shown them.

3. **Other confusing things**
   - `min_wall` passed at "56.661 mm" on the failed, solid vase. Checks that depend on a failed feature should say "not judged".
   - W0577 called the water "locked together" with the vase. That makes no sense for a liquid.
   - `tip_angle` uses solid mass (246 g), while the material note says about 157 g printed. The check line should state which it used.
   - The digest still said "1 look to judge" after I had filled in `seen:`.

4. **What I couldn't write**
   - A real liquid: I used polypropylene as a stand-in for water. I'd like `fill vase to 125`, counted in `tip_angle`.
   - I didn't find a way to define one wavy outline and reuse it with a different radius and angle. I generated 16 long, near-identical lines with a Python script, which makes the file hard to edit. I didn't search the docs specifically for this.

5. **Most useful single change:** a worked example of a hollow, twisted, wavy vase, using a reusable outline function. It would have avoided the shell failure and most of the repetition.

**One correction to my earlier report:** the 150 mm height build gave one warning that I didn't look into or mention. It had no errors and its checks passed.
