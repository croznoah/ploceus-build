# d07-monitor-cam

## Problems

A reviewer passed the design.

## Answer

The last two builds were clean, but these got in the way before that.

**1. Problems and messages**
- **E0201, "`a` is defined twice":** I used `let a` in two parts, expecting each to be local. It should add: "a `let` inside a part is visible in the whole file". I didn't see that rule in what I read, though my doc output was cut. The same build also reported the leg touching the monitor, probably a knock-on.
- **W0521, camera screw:** it said to add "a post or boss". The real mistake was that I had drilled the hole from the top, so the screw pointed down. It should ask: "is the hole cut from the wrong side?"
- **W0526, "`lug_r` stops 0.52 mm short of `body`":** the next features joined them. It should judge the finished part, or say "joined later by `neck_r`".
- **N0593, soft overlap:** the leg pad was entirely inside the leg (2310.75 mm³, its full volume), yet this was only a note. That should be a warning.
- **`fillet outside`:** small rounds stopped the strength checks on two parts. The skip message was useful, but the fillet docs could warn about this. Chamfering the saddle fixed it.

**2. What would have shown it**
- The x=0 section shows the pad and leg positions, and the `screws:` notes showed the wrong screw direction.
- No view would have explained the `let` scope or the skipped checks.

**3. Confusing or missing**
- Both variants still say "2 not run" without saying which checks or why. I should have told you that. They built, but not every check ran on them.
- The digest cut off some details, including the end of W0584 and the assembly order.
- "Nothing stops it at 25°": the tilt `range` is only what I declared. My reply gave 25° and 35° without saying there are no physical stops.
- I guessed `--zoom` values, and 5 was far too close.

**4. What I couldn't do**
- I found no direct check for "does the whole mount stay on the monitor with the camera tilted?" I estimated tipping by hand and should have said so. `moves` might cover part of it, but I didn't try it.
- I wanted part-local names, and a local frame for drawing the sloped leg. I wrote out the sines and cosines by hand. There may be a neater way in docs I didn't read.

**5. Most useful single change**
- Make `let` inside a part local to that part. If it stays global, say so in the quick reference and in E0201.
