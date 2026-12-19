# n-snap-cover

## Problems

A reviewer found these problems:
- judge: The cover can't be removed by hand: the release windows are only 9 x 2 mm and the hook sits about 1.5 mm inside, so a fingertip can't reach it, contrary to the designer's claim; it would need a tool or at best a fingernail; The catch's top face is flat, so the cover won't release by pulling, and it sits flush with the case with no lip or notch to lift it by; The board is not held in place and can 

## Answer

1. **Assumptions behind each problem**
   - **Release windows.** I copied the skill's example: "a fingertip pushes the hook back through the window to open it". I didn't check it against my own numbers. The window is 9 × 2 mm, the wall is 2 mm, and the hook sits about 1.5 mm inside it. A fingertip is roughly 10 mm wide, so it can't push the hook back. I did not weigh a larger opening or a tab on the arm. I repeated the example's claim as if it were mine.
   - **Flat holding face, no lift edge.** I used `snap_hook` at its defaults. The skill says `release: 90` "holds until the arm is pulled back by hand", and I didn't think through what that means for opening. I also never asked how a hand grips a cover that sits flush with the case. I never considered a lip, notch or overhang to lift it by.
   - **Board not held.** I assumed the board simply sits in the cavity. I put it as a reference part resting on the floor, and the build said "touches `case`" there, so I took that as a good fit. I never asked what stops it sliding or rattling. The cavity is 42 × 33 mm for a 40 × 25 mm board, so it has about 8 mm of slop in y. I made it wider on purpose for the hooks and added no posts, ribs or pads to locate the board. The cover doesn't press on it either. The reply's "fits" wording hid that.

2. **Did I see them?** No. The renders showed a closed box, and nothing in them suggests whether a finger can reach the window. The digest said the cover "comes off `case` up past a catch 0.5 mm deep", which sounded like a pass. A check along these lines would have shown me:
   - A finger-access check for release features.
   - A "reference part can shift by X mm" note in the gaps line.
   - A section view with a finger-sized probe.

3. **Confusing or missing**
   - The skill example says "a fingertip pushes the hook back through the window to open it". That is presented as fact, but the window is only 2 mm tall, so the sentence invites copying.
   - `release:` is described only as "holds until the arm is pulled back by hand". It never says that a cover with no pull-off angle can't be lifted off.
   - The digest's "snaps: … comes off up past a catch" reads as an approval, but it doesn't say how the user starts the motion.
   - The gaps note reports "touches" for the board and doesn't mention that it is loose.

4. **Single most helpful change.** Make the snap-fit docs and digest cover the whole use cycle. The digest would report what the user grips or presses to release the catch (opening size against a fingertip, or a lift edge on the cover). It would also report whether a reference part is constrained in x, y and z, and warn when it can move more than a stated amount.
