# e-ports

## Problems

A reviewer found these problems:
- judge: The power-jack hole (y 16..24, z 5..13) is right in front of the corner board post (x 28.5..35.5, y 18.5..25.5, z 2..7), only 2.5 mm from the inside wall. A barrel jack's body or nut would hit the post, so it can't be fitted.

## Answer

1. **Assumption.** I picked y = 20 for the jack by looking only at the USB slot (y -5..5) and the outer wall edge. I never compared it with the posts inside. The posts sit at (±32, ±22), and I had those numbers in the digest from the first build. I also forgot the jack hole's z range (5..13) overlaps the posts' z range (2..7). I didn't consider the alternative of moving the jack to y = 0 or raising it above z 7. I treated the hole as a 2D cut in the wall and ignored the volume behind it. I also didn't model the jack as a `reference` part, although the instructions say to do that for anything that fits into the design. That would have shown the clash.

2. **Seen or not.** No. I never opened `look.png` in any turn, and I never ran a section view. The digest listed both positions, `posts … [x -35.5..35.5, y -25.5..25.5, z 2..7]` and `jack … [x 38..40, y 16..24, z 5..13]`, but I didn't compare them. A section at y = 20 would have shown the post right behind the hole. A reference jack with its nut would have given an overlap warning (W0520).

3. **Confusing or missing.**
   - Nothing was misleading. The `checked:` note does say what it doesn't cover: "Not checked: fit to anything not modelled…".
   - The digest says nothing about what sits behind a `through wall` cut. A cut can pass cleanly through the wall and still open straight onto a post.
   - I also guessed `hole(d: 8)` on a side face and the `at {y:…, z:…}` coordinates without loading the placement or shapes skills. It worked, but it was a guess.
   - My failed edits were my own fault. I hadn't re-read the file after it changed.

4. **Single change.** Add a digest note for each `through wall` cut that names the nearest internal feature behind it and its distance. For example: "jack opens toward posts, 2.5 mm clear, overlaps z 5..7". That would have caught this without me having to look at a render. The workflow could also require a view or section of each new feature before reporting it done.
