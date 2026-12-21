# n-enc-fan

## Problems

A reviewer found these problems:
- judge: The shroud fully encloses the fan with 0.3 mm clearance and has no notch or wire hole, so the fan's cable cannot reach the board inside the box; The 4 M3 nuts for the fan screws are modelled but missing from the hardware list and bill of materials (only the 4 box nuts are listed)

## Answer

**1. What I assumed**

- **Fan cable.** I never worked out the cable path. Early on I listed fan, grille and screws as the job, and I did not run the "walk one use start to finish" step for power. The system prompt says "anything powered needs a way in for its cord". I read that as being about the enclosure's own power, not about a fan I was adding. Once the fan moved outside the box I only thought about screws, the guard and airflow. I never considered a cable notch in the shroud or a hole through the plate. A cable path was never on my list, so I did not weigh it against anything.
- **Nuts missing from the bill of materials.** I added the nuts as a `reference` part named `fan_nut_refs`. I assumed that the screw hardware line and the reference part covered the bill. I knew the digest lists reference parts under "not made here", and I wrote the screw line `hardware M3x18 countersunk x4 at guard.screws`. I did not notice that the box has its own `hardware M3 hex_nut` line and mine has none. I did not consider adding one. I treated the warning about thread length as the only nut issue.

**2. Did I see it in the renders or the digest?**

- **Cable.** No. The renders show a closed shroud, but nothing in the digest points at a missing cable path. The fan reference part has no `cable` or `wire` feature, so nothing prompted me to route one. A named `cable` feature on `std.fan_30x10`, or a note like "fan: powered, no cable opening modelled", would have made it visible.
- **Nuts.** I could have seen it. The bill of materials listed `4x M3 hex_nut (In the boss traps)`, with no fan nuts. The note `4x M3x18 countersunk … thread 2.4 mm into fan_nut_refs` did suggest nuts were involved. But no warning said "reference part with a hole and no hardware line", so I did not cross-check.

**3. What was confusing, misleading or missing**

- `std.fan_30x10` gives `holes` but no cable exit. The ploceus-parts table lists "`holes` (4, dia 3, on 24)" and nothing else.
- Reference parts such as `fan` and `fan_nut_refs` appear only under "not made here". No check ties a reference nut to a `hardware` line.
- W0582 ("in plastic a screw wants about twice its diameter") fires for screws that go into a steel nut. I got a warning I couldn't clear and had to explain it away.
- The `at fan.body.holes` error ("`at` takes coordinates or points, got face `body.holes`") was misleading. The docs say `at pi.holes` works for standard parts, but it failed here when the fan was in the same file. I worked around it with a `corners()` list.
- Names from the box file (`box_h`, `top_clear`) were not visible in `lid.weave`. The error ("unknown name") gave no hint that lets and params are per file.
- The W0570 motion check treats each moving part alone. It flagged the lid running into the fan sitting on it, and I could not declare them moving together. I had to drop the lid's slide check.

**4. The single most useful change**

Make powered standard parts carry a cable or connector feature. For the fan, a named `cable` feature with a size and direction would do it. Add a build warning when a reference part that has such a feature is enclosed with no opening cut at it, similar to W0520 for overlaps. The same mechanism would have caught my shroud, and it would have forced me to think about power and cable routing.
