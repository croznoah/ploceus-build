# ee10-greenhouse-vent-wax

## Problems

A reviewer passed the design.

## Answer

The design built cleanly in the end. These are the places where I lost time or had to work around something.

**1. Problems, and what the message or doc should say**
- **Units:** `E0319 cannot use '-' on a volume and a length` came from my mixing `mm` params with bare numbers in a force formula. It didn't say which term was which. It should print each side's unit, for example "left: mm³, right: mm". I removed `mm` from every param, which also lost the unit checking.
- **Face names:** `pusher.seat.floor` gave "has no face `floor` left in the finished part (cut away, or it ran out of the part)". That was misleading, because the face was there under the name `.opening`. The suggested fix was right, but calling the "closed end" an "opening" is confusing. `.floor` should work on any blind cut.
- **Transmission angle:** the mechanism note said "it binds there and needs far more input effort". It assumed the window drives the loop, but in reality the wax pushes at the knee. The note should say "if driven from `window`".
- **Spool support:** the W0751 fix said "tried: it builds but does not clear this". It would have helped more to show a groove shape that does clear it.

**2. Would a view or digest line have shown it?**
- The front view showed the thin strip my cut left on the sill bracket. W0769 and W0584 also caught that area.
- Nothing in the digest showed that 12 J is too little to lift the window. I found that by hand calculation. A line giving "work needed / work available" would have shown it.

**3. Other confusing or missing things**
- Searching for a spring by size alone gave "not a size the catalogue has", then a list of near sizes without their rates. I had to loop over the sizes to compare them.
- The digest was cut to 8,000 characters. One `--detail N0202` call, filtered with grep, printed nothing, and I didn't look into why.

**4. What I couldn't write, or found no way to write**
- Loads on the mechanism in its open pose. I turned the wind forces back into the closed pose by hand, which is easy to get wrong.
- A spring that stretches between two pins and adds its force to the linkage. I drew it as two sliding halves.
- "Solve these two dimensions so that 60 mm of stroke gives 400 mm". I did that in Python and pasted in the numbers. I didn't try `optimize` for it, or `drive_torque` for the forces, so part of this may already be possible.

**5. The single most useful change**
Let a linkage take real forces (a spring, a weight, an actuator with force and stroke) and a load case take a `pose:`. The build could then report the actuator force over the travel and load each part correctly in that pose. That would have replaced most of my outside maths.
