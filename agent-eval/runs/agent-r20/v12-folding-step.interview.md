# v12-folding-step

## Problems

A reviewer passed the design.

## Answer

**1. Problems and messages**
- **Lock fork in two pieces.** I caused this. The part line said "2 SEPARATE SOLIDS (not joined)", which was clear, but it had no warning in the problems list. It should be one, naming the cut that split the part.
- **`leaf` used as both a `let` and a feature name (E0205).** The message was clear, but it printed 12 errors for 4 lines of source. It should print one per line, "in 2 copies".
- **`body.side([s, 0, 0])` (E0312).** The message says what `side` takes, but not how to choose a face by sign inside a `for`. It should suggest `along [s, 0, 0]`, which worked. `W0520` and `W0570` then followed from the failed cuts, though they were marked as such.
- **Two-index parts, `part side_hinge[i, j]` (E0101).** The message says the form is "for a part made in a `for`", and mine was. It should say "one index only". The quick reference shows `for i in 1..3, j in 1..4` without that limit.
- **`W0570` on a lock.** Each joint is swept with the others where they were modelled, so a stool that unlocks in sequence always "runs into" itself. The fix text never mentions checks with `pose:`, which is what I used.
- **`accept W0570 side[1].body` matched nothing.** I saw no message about it in my filtered output of an unfinished build. If there is none, it should say "matches no warning; write `side[1]`".
- **`makeable` with `made: cut`.** It fails on any pocket. The sheet doc teaches router work only as "straight through", so I guessed `made: machined`. The doc should say that.

**2. What would have shown them**
- The digest showed the split fork, and a `--part fork[1]` render would have too.
- The front edge problem came from the strength check: "tips over in case edge". No standard view shows how far the step overhangs its supports. A digest line for that would help.
- The posed renders showed the folding well.

**3. Confusing or missing**
- "every simulation that finished is kept and the rest goes on from there": three identical builds in a row did not finish, and I couldn't see any progress. It should list what was kept.
- The 90 s of processor time ran out in 11 to 14 s on the clock. I dropped two load cases from the file to get it to finish.
- `W0740` stayed when `step` was checked but the load sat on `step_cap` glued to it, although both were solved together.

**4. What I could not do**
- Write a folding sequence (lift, swing, lower) and have it checked as one motion.
- Finish the sideways shove check.
- Have the hinges and their screws included in the strength check. I modelled the hinges as plain reference shapes and listed them as quoted text, so nothing checked them.

I also told the user to export flat DXF patterns without testing that for parts marked `machined`. The docs I read only describe DXF for sheet and cut parts.

**5. Most helpful single change**
Let the assembly state an ordered sequence of poses, and check collisions along it. Folding furniture, latches and locks all need this, and it would replace my three accepted warnings and most of my hand-written pose checks.
