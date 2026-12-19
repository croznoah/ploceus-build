# n-enc-snap

## Problems

A reviewer found these problems:
- judge: Hooks have flat catches against the top edge of each window, so pulling up won't release the lid; each hook must be pushed in first; Hook tips sit about 1.9 mm deep inside 2 x 6.6 mm windows, too small and deep for a fingertip, so releasing them needs a pin or screwdriver, against the 'no tools' request; All four hooks must be held in at once while lifting; the lid sits flush with no notch to pry 

## Answer

**1. Assumptions behind each problem**

- **Flat catches, so pulling up won't release the lid.** I used `snap_hook` with its default 90° `release`. The skill says "90 holds until the arm is pulled back by hand; 45 to 60 pulls off". I read "holds" as a good thing and never weighed it against "come off without tools". I didn't consider setting `release: 45–60`, and I didn't tell you that a 90° hook needs each hook pressed in by hand.
- **Hooks too deep for a fingertip.** I copied the skill's example window (2 mm tall, `wall + 2` deep) and shrank the width only to clear the vents. I never compared it to a fingertip. The hook sits about 1.9 mm inside a 2 × 6.6 mm opening, which is more like a pin-sized opening. I wrote "a fingertip pushes the hook back" in a comment and again in my reply without checking it. The skill's own sentence made me trust it.
- **All four hooks held at once, and no pry notch.** I put hooks on both long walls without asking how a hand opens four at once. The lid sits flush at z = 31, with nothing to get a nail or fingers under. I did think about the use scenario in general, but I stopped at "the build says it snaps past 0.5 mm". I did not walk through the release step by step.

**2. Did I see it?**

No. The renders showed the windows as small slots, and the digest said "snaps past … 0.5 mm". Neither tells you whether a hand can operate it. Two things would have made it visible: a digest note stating the release angle ("holding face 90°: does not release by pulling"), and a window size compared with a fingertip.

**3. Confusing or missing**

- The skill says "a fingertip pushes the hook back through the window to open it". That is stated as fact with a 2 mm window in its example, and it's misleading.
- The `motion:` note says the lid "comes off" or "snaps past". It doesn't say whether it comes off by pulling alone.
- Nothing mentions a pry notch or finger recess for flush lids.
- The "no tools" goal had no matching check or warning.

**4. Single most helpful change**

Make the build report the release. For example: "snap release: needs all 4 hooks pressed in; window 2 × 6.6 mm is smaller than a fingertip (≈12 mm)". Or give `snap_hook` a default that pulls off by hand, with the hold-forever 90° version marked as a locking catch. Either would have turned my silent assumption into a visible warning.
