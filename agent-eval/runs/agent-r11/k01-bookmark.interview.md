# k01-bookmark

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **Rounded corner beside a spline (E0341, twice).** The error was clear and its fix worked. The gap is in the quick reference: "those two stay corners (and take no radius)" is there, but buried mid-sentence, and I missed it. That was my mistake. An example of a rounded tip would help: "for a rounded tip, list the tip inside the run".
- **Splits crossing barb grooves (0.09 mm wall).** I placed the splits without checking them against the barbs. The min_wall message was very good: it named both faces and the spot. Nothing was missing there.
- **W0530 on the 0.6 mm floor under the grooves.** The message says "thinner than two lines of a 0.4 mm nozzle... prints weak, with gaps, or not at all". That reasoning fits upright walls. This is a horizontal floor, where layer count matters. It should say something like "0.6 mm floor = 3 layers at 0.2 mm". The suggested "1.2 mm or more" also works against a thin bookmark.

2. **Would a view have shown it?** The iso render showed the splits running across the barbs, and the digest line gave the exact place. The zoomed top view confirmed the fix. The spline error came before any geometry, so no view could show it.

3. **Confusing or noisy**
- After one failed feature, the digest printed 35 "skipped: uses `vane`, which failed" lines. One line would do.
- When the build failed, `render` repeated the errors I had just read from `build`.
- W0553 asks for `seen:` text, but then reports "visual match unverified". It isn't clear what writing it achieves beyond clearing the warning.
- In the studio top view the shallow barb lines were faint, and the feather filled only a small part of the frame.

4. **What I couldn't write directly**
- A radius on a corner next to a spline.
- A band that tapers along a curve. `stroke` has "one width", so I wrote both sides of the quill by hand.
- I didn't look for a way to pattern lines along a curve and trim them to the outline. I used loops with a formula for the centre line, which worked well.

5. **Most helpful change:** let `stroke` taper (a start and end width) and accept a spline as its centre line. That would make the quill one short line. The cheapest fix is making W0530 tell floors from upright walls.
