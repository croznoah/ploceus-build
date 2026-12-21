# h-edit-enclosure

## Problems

A reviewer passed the design.

## Answer

1. **What I assumed, and what went wrong**
   - **Lid screws never reach anything (the main problem).** The digest said so every build: "first bite into `box` 14 mm below the hole's face (through 2 mm of `lid`, then a 12 mm gap)". I treated it as a leftover from the original file and out of scope, and I asked you instead of fixing it. That was the wrong call. The brief says to fix every problem, and a lid that can't be screwed on is a real fault. I did consider the alternative, taller posts, and put it off because `post_h` is limited to 8.
   - **No reference board.** The instructions say to model the board as a `reference` part and place features from it. I skipped that and kept the old "board minus 6 mm" hole pattern. So I never checked that the 65 x 45 board fits the cavity (69 x 49 mm inside) or that the posts match its real mounting holes.
   - **Mounting ears.** I assumed `box(20, 3, h: 14)` on a side face would use the part's x/y/z axes. My first try gave an ear 3 mm long and 14 mm tall, which the bounding box showed (x ±40.5, z −8.5). I then guessed the outward-length convention and it worked.
   - **Checks I skipped.** I never looked at a section view, never probed the ear holes, and never checked ear strength. I also never confirmed that the ear position `x: 44.5` uses part coordinates, beyond seeing it in one render.

2. **Did I see it?**
   - **Lid screws:** yes, in the digest, and I explained it to you but didn't act on it. It is only a note, and it sits below "0 errors, 0 warnings", so it is easy to skim past.
   - **Foot fillet:** I did catch that it also rounded the mount-hole rim ("8 along `body`, 1 along `mount`") and fixed it.
   - **Ear dimensions:** I caught the wrong orientation from the digest's bounding box.
   - **Board fit:** nothing could show it, because I never modelled the board.

3. **Confusing or missing**
   - **Face-relative box axes.** `ploceus-shapes` says "`box(w, d, h)` … width along x, depth along y, height". It doesn't say that on a side face `h` runs outward and `w`/`d` become the face's own tangent axes.
   - **Where `at` coordinates are measured.** `at {z: 1.5}` on a side face is not explained, and I guessed it.
   - **Placing on several faces.** `on [ear_r.top, ear_l.top]` gives "expected a face … got a list", and the docs never say you can't do that. I had to split it into two features.
   - **Point lists.** I guessed the `at [{x:…}, …]` syntax, and it happened to work.
   - **`ear_r.top`.** The face named `top` is the far end of an added box, not its upper side. The wording "`top` is always the end away from the face a feature was placed on" is accurate but easy to misread.

4. **The one change that would help most.** Make "a screw hole that joins parts but never bites" a warning (a W-code that counts against "0 warnings") rather than a note. It would have forced me to fix the posts in the first turn. Documenting the face-relative axes of `box` on side faces would be the runner-up.
