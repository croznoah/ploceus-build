# a09-tweezers

## Problems

A reviewer passed the design.

## Answer

**1. Problems and messages**
- **Bridge at the crossing (cost the most time).** W0751 and `printable` said "a flat underside sticking out 5.9 mm over nothing", but the face was held at both ends. My first span, 11.8 mm, really was over the 10 mm limit, but the message never said "bridge" or gave the limit. I only learned it from a separate test part. At 9.8 mm it still failed, until I cut the gap as a rotated box. I told you the ends had to be perfectly square, but that was a guess: one version with near-exact coordinates also failed. It should say: "held at both ends, span 9.8 mm, limit 10 mm; not counted as a bridge because…".
- **E0641 on `rear.side(-x)`.** It said "a later feature removed it", yet the tail face was still there as `side(18)`. It suggested `side(1)`, which it said itself "faces -y". It should name the face that points -x.
- **E0520 on the chamfer.** "could not decide whether a face is inside the other body" gave me no place or cause to act on.
- **E0904, chamfer across the grooves.** This was clear, but it could also suggest chamfering before cutting the grooves, which worked.

**2. Would a view or digest line have shown it?**
- The zoomed iso and front views showed the bridge held at both ends, contradicting the message. A bottom view colouring bridges, ledges and their anchors would have settled it.
- For E0641, a digest list of side numbers with directions would have helped.

**3. Other confusing things**
- W0526 warned about intended gaps. As I edited, it moved between features, so my `accept` lines went stale (W0591).
- N0101 called the sloped cut over the jaws a "hollow" that might hold "a card, a phone".
- `render` prints the whole digest again, which buried or truncated useful output.

**4. What I couldn't do**
- I found no way to pose the bent shape and check where the arms touch, so I worked out the stop, full opening and grip by hand and in Python.
- I also found no check for tip opening or grip force. `deflection` gave movement, not the distance between the jaws.
- I wanted to declare a gap as intentional between two regions of one part.

**5. Most helpful single change**
Make the bridge check explain itself: the span, the limit, which ends it found held, and why it rejected the bridge. For this kind of object, a bent-pose check with self-contact would come next.
