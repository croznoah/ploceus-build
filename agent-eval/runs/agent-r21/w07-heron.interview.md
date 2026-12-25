# w07-heron

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the messages should say**
- **Print side in a `for` loop.** I wrote `print: if s > 0 then -y else +y` for mirrored halves and got E0108, "`print: if` is not a side". The list of allowed values was clear, but nothing said how to do mirrored halves. `print: auto` then put half1 on its -x side with "0 mm² on the bed", while half2 got the right side. Auto should never choose a side with no bed contact when a large flat face exists.
- **Face names after `intersect`.** `print: split.bottom` failed with "has no flat face `split.bottom`". The fix gave generic examples. It should list the part's real flat faces, here `split.opening`. I only found that name in an unrelated overhang warning.
- **Loft too tight (E0520).** It compares the tightest bend with the largest outline anywhere: "(radius 15.966 mm) than the outlines reach from it (16.000 mm)". The 16 mm outline was at the start of the path, not at the bend. My first fix also slimmed the wrong axis. The message should say which outline and axis set the limit, or check locally.
- **Outline direction.** I guessed how `ellipsoid(w, d, h:) along [0.8, 0, 0.6]` maps w and d, and the wings came out turned 90°. I found no rule for this in the docs I read.
- **W0751 on the socket roof.** It said "held at one end only, so it is no bridge". I read it as spanning two side walls and accepted the warning. I didn't test that, so either the message or my acceptance is wrong. An `accept` for half2 was refused as matching nothing, although its N0604 note also said it needs support.

**2. What would have shown them**
- The studio top view showed the turned wings at once.
- N0604 showed the bad print side, but as a note among many. It deserved a warning.
- A picture of each part in its print pose, with overhangs coloured, would have settled the bridge question. I didn't look for one.
- The neck needed a drawing of the path with its outlines. The failed loft was simply missing from the render.

**3. Other confusing or missing things**
- "FEA did not run" on both body halves. The message was honest, but the advice to build "a plain stand-in" is a lot of work. I used a hand formula for the neck instead. The screwed joint was never checked, and I should have said so in my reply.
- I found no wind load, so I wrote the drag formula myself and counted silhouette pixels for the area.
- I found no check for tipping with pegs. My 50 km/h figure for the loose bird was a hand estimate.
- "(not tried in time, so build it to check)" was followed by "(built and checked: the shorter bridges hold)" in the same fix.
- `single_solid` failures caused by the failed neck were listed like separate faults.

**4. What I wanted to write**
- `print:` with a condition, or a "split this part in two along y=0" command that makes both halves, print sides and screw holes.
- A plain `if` around features. I used `for k in 1..1 if i == 1 { … }` as a workaround.
- `wind 120 km/h toward +y`, with area and centre taken from the model.

**5. The one change**
Add a `split` command for a finished part, giving two halves that lie on the cut face, with optional screws or pins. It would have removed the print-side, face-name and `if` workarounds together.
