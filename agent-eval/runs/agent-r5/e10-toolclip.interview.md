# e10-toolclip

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**

- **Unit on a load:** I wrote `load catch on clip.lip_r` with `catch = 1.7`, meaning mm. It became "force 1.7 N", shown only in the `loads` block. It should warn: "`catch` has no unit, read as 1.7 N; for a push distance write `catch * 1 mm`".
- **Displacement load:** the docs say of `load 1.25 mm on clip.lip` that "the build finds the force". Here it failed with "ask for it with `fine: true` on the check", which I already had. I had to guess a force and scale it. `fine: true` should apply to that solve too, or the message should say it doesn't.
- **Deflection at a point:** my point was not in the material, so the check used the peak elsewhere (2.11 mm) and said **pass**. At a valid point it was 1.13 mm, a fail. A bad point should skip or fail the check.
- **FEA stability:** the 1 kg case gave a safety factor of 28.6, then 11.3 after I thinned the arms and reduced the catch. The peak moved to the edge of a `fixed` patch, so I suspect mesh or support effects, but I didn't investigate and should have told you. The result should flag a peak at a support edge and say whether it has converged.
- **FEA budget:** the first runs failed on time or meshing. Advice such as "a larger radius there" didn't name the workaround I used: ignore the screw holes and fix patches of the back face.
- **`fillet edges(neck, ring)`:** I wanted the two upright inside corners, but it rounded 16 edges, including the rims. My selector was too broad. The digest did report the count; a hint for selecting only upright edges would help.

**2. What would have shown it**

- The top view showed the bad fillet at once, and "16 edges" in the digest also gave it away.
- The `loads` block showed the 1.7 N mistake.
- The long detail text showed the wrong deflection point, but the word "pass" hid it.
- A stress-coloured, deformed view would have helped with the FEA questions. I didn't look for one.

**3. Other confusing things**

- "`asin` takes a plain number, got a length" was correct, but the fix, "divide two lengths", didn't say that `rm` was unitless while `tip_x` had become a length.
- With `ignore:`, "`clip` does not build without `screws`" was misleading, because the real cause was that `asin` error.
- An intended press fit gives W0520. Its fix is to mark a part `soft`, so I marked the rigid handle soft, which is physically backwards.

**4. What I couldn't do**

- Simulate pushing the handle in and get the push force, pull-out force and arm strain. `snap_strain` is documented for `snap_hook`, not a C-clip.
- Check whether friction holds the broom. Both answers I gave you on these are hand estimates.

I also didn't find a way to declare an intended interference fit between two rigid parts.

**5. Most useful single change**

Add a snap-fit check for a round bar in a C-clip, such as `check snaps_in(handle, clip, from: -y)`, reporting push force, pull-out force, peak strain and friction hold. It would have replaced most of my guesswork.
