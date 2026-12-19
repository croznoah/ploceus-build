# n-vibe-cat-stand

## Problems

A reviewer found these problems:
- judge: The charging channel meets the slot at the floor, but the phone rests flat on that floor, so no plug can reach its bottom port; the claim that it can charge while standing is false; The ears sit at the front edge in front of the phone and hide the bottom corners of the screen (z 45 to 61); Edges are all sharp and the tail is a straight stub, so it looks more like a plain box than a cute cat

## Answer

1. **What I assumed**
   - **Charging channel:** I assumed a 14 × 10 mm opening in the back wall that meets the slot would let a cable reach the phone's port. I never modelled the plug or the port. The channel opens behind the phone, at the slot's back wall, while the port is on the phone's bottom face, which rests flat on the floor. I did not consider the alternatives: a hole through the floor, or a raised rest that lifts the phone off the floor. My claim that it can charge while standing was unverified.
   - **Ears:** I put them at the front edge, thinking only "the phone is behind them". I did not think about the viewing direction. The screen faces −y, so the ears at x ±32 stand in front of the screen's bottom corners, because the phone is 78 mm wide. Moving them to the outer corners (x about ±45), outside the phone's width, was an obvious alternative I didn't try.
   - **Look:** the fillet failed and I dropped it. I never tried other ways to get a softer shape, such as polygon outlines, a loft or a sweep for the tail. I used a straight stub because it was cheap. My reply said it "reads as a simple loaf", which was too generous.

2. **Did I see it?**
   - The front view plainly showed the ears overlapping the phone ghost, and I didn't question it.
   - The section view showed the channel entering the slot behind the phone, and I didn't ask where the port is.
   - The prompt told me to judge each view against the "cute" requirement. I didn't write that requirement down or compare against it.
   - A reference USB plug placed at the phone's port would have shown the problem immediately. A visibility check on the ears would have shown the other.

3. **What was confusing**
   - The fillet error said "E0520 no outside edge could be rounded", with a W0524 about "curved side faces" and a fix pointing at `draft 5` and lofts. It didn't say that rounded-box bottom edges are the unsupported part. It also gave no partial result, so I lost all rounding.
   - My first cable cut used `through wall` and went out the front wall into the nose area. The digest showed a y range of −30.25..30, but nothing flagged it, and I only noticed from the numbers.
   - The first build said the phone "does not stay… moves 8 mm". I changed the geometry and the note disappeared, but I never confirmed the cause.
   - "Usable" and "cute" were left to my own checks, with nothing at build time to prompt a use walkthrough.

4. **Single change:** add a standard cable-plug reference part, for example `std.usb_c_plug`, that you place at the phone's port. The build would then warn when the plug can't reach the port or collides with the stand, the way W0520 already does for reference parts. That would have caught the charging problem. A matching check that a feature doesn't block a face of a reference part, such as `check clear(ears, view_of: phone.screen)`, would have caught the ears.
