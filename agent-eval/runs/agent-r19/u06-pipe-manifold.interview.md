# u06-pipe-manifold

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **W0762 / `makeable` (cost the most):** it said "no straight cutter reaches `gallery.bore` from any side". The gallery is a straight drilled hole, open at the inlet. The check passed with no outlets or one, and failed with four. My guess is that the crossing holes stop it being recognised as a drilled hole. The suggested fix, "open it to one side, split the part there, or leave it to a T-slot cutter", was wrong here. It should recognise crossed bores, or say "bore broken up by crossing holes; check that a drill can enter from -x". I accepted the warning and replaced the failing check with `setups <= 3`.
- **Screws drawn floating:** with `mounts` cut `along -z` from a point at the ear's top, the screws were drawn about 10 mm above their seats. The note still said "thread 6 mm into `plate`". Placing the holes `on ear_1.top` fixed it. I don't know the cause, but the note and picture should agree, or a warning should say no seat was found.
- **`rail.side(+y)` (E0514):** this failed on a polygon with two +y faces. The hint `rail.side(5)` was right, but the message should say that polygon sides are numbered and list them with their directions.
- **My syntax guesses:** I wrote `require water = 1 MPa @user` and `turn 90`. The `turn` message pointed straight to `spin`. The `require` one only said "unexpected `=`"; it could say "`require` takes a comparison; use `param` for a value".

**2. What would have shown them**
- The front view showed the floating screws; no digest line did.
- The y=0 section showed the gallery open from the inlet, contradicting W0762.

**3. Confusing or missing**
- `safety_factor` was "skip" on one build and passed on the next, because the solver ran out of time.
- The tightening case reported 58.3 MPa, but the long note gave FEA's own peak as 189 MPa, "a spike at a sharp inside corner". That belongs in the short line, because it affects how far to trust the 4.29.
- The minimum wall ignores thread depth, since threads are only tap-drill holes.
- My searches of the topic docs found no pipe-thread guidance. The hardware search gave the hole syntax, but not port depths or sealing-face sizes. I used those from memory.

**4. What I couldn't do**
- I saw no documented way to give a hole a drill point, so blind holes are flat-bottomed. I didn't search every topic.
- I also saw no port feature combining thread, depth, lead-in and sealing face.

**5. Best single change**
Make the machining check handle crossing drilled holes. That is the basic shape of any manifold, and a false failure pushes people to drop the check or spoil a good design.
