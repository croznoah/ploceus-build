# cc03-brass-knob-turned

## Problems

A reviewer passed the design.

## Answer

There were no build errors, and the only warning was W0553. The problems were in what the tools left unsaid.

**1. Problems**
- **Blind tapped hole:** the part of the shapes doc I read gives `hole(M3 tap, depth: 6)`, with no separate drill depth, so I added a second plain 3.3 mm hole. The drawing then said "M4 TAP DRILL Ø3.3 x 12.5 DEEP", and the 10 mm thread depth was lost without a warning. It should say "M4 x 10 deep, drill Ø3.3 x 12.5 deep".
- **Wall around the thread:** `min_wall` gave 2.85 mm, measured to the tap drill. To the full M4 diameter it is 2.5 mm. I passed on 2.85 without saying so. The check should give both.
- **Load area:** `body.top` was only the 7.4 mm² flat in the middle of the dome. The sideways peak stress was at that patch, so the safety factor of 17.8 says little about the neck. A note should say "peak is at the load patch".

**2. What would have shown them**
- The drawing PNG showed the lost thread depth; the digest did not mention it.
- The digest already had the 7.4 mm² and the peak's position, but did not connect them.
- My first head shape looked too conical. The studio side view showed that.

**3. Confusing or missing**
- "held 4 ways up, cut from +y, -y, -x, +x" describes milling, for a part meant for a lathe.
- W0553 can be cleared with any `seen:` text. I wrote mine in the same command that made the final renders, before seeing them. They did match, but the check didn't establish that.
- The studio render showed the brass part in blue.
- `sweep` printed "pass" and a volume, without saying which checks ran.

**4. What I could not write, as far as I found**
- `made: turned`, with lathe checks. The docs' own turned shaft uses `made: machined`.
- A thread depth and a drill depth in one hole. I didn't search all the docs, so this may exist.
- A check on thread pull-out in the brass. I didn't look for one specifically.

**5. The one change**
Give tapped holes both depths, for example `hole(M4 tap, depth: 10, drill: 12.5)`, and carry them through to the digest, `min_wall`, the screw engagement note and the drawing.
