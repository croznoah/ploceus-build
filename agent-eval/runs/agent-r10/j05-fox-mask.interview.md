# j05-fox-mask

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Band slot, `rot`:** I guessed a coordinate that doesn't exist. E0302 listed the valid ones, but not how to turn a shape on a round face. It could say "to turn a rect, swap its width and height".
   - **Band slot, face gone:** E0515 said "`core.side` no longer exists", but not which face to use instead. It should say "the wall's inner face is now `inside.side`".
   - **Knife edges:** my first outline was projected straight onto the cylinder, leaving a 0.02 mm rim. W0530 caught it, but added "may only come from `mask.band` failing". That was wrong, because the outline caused it.
   - **Rounding:** three attempts were refused, so the outer rim stayed sharp. For `edges(snout, skin)`, the error named a corner at x = 56, though the snout ends at x = 30. For the rim, the chamfer error said "a fillet runs on across here", but a fillet on those edges had just been refused at another spot. I didn't try the suggested separate fillets.
   - **Strength:** the full mask couldn't be solved. The stand-in was first skipped with "at most 624", but a half version with the same 10 N per side then came out at 0.668. Such a loose bound shouldn't be printed.

2. **What would have shown them**
   - The `min_wall` line showed the knife edge.
   - The front and right views showed that I had placed the reference head too low, which was my mistake.
   - No render showed the weak brow. Only the solved stand-in did, and a stress picture in the digest would help.

3. **Confusing or missing**
   - W0553 goes away once `seen:` is filled in. I wrote that text in the same edit, before rendering that version, so it proves little. The digest does say "visual match unverified".
   - The quick reference lists `ploceus inspire` without its arguments. My call only printed the usage line, and I didn't retry.
   - The advice to use "a plain stand-in" has no worked example for a curved shell.

4. **What I couldn't do**
   - Round the whole rim of a wrapped shell in one line.
   - Blend the snout into the skin.
   - Solve the real mask for strength.
   - I also wanted white cheeks and a black nose within one part, but I didn't check whether the language allows that.

5. **Most useful single change:** make `fillet` work along the whole rim of a wrapped, curved skin. Anything worn on the body needs it, and here the user has to sand the edge instead.
