# k02-sink-plug

## Problems

A reviewer passed the design.

## Answer

One correction first: **the strength check holds the plug by the wrong face.** I told you the safety factor is 8, but `fixed plug.body.side(2)` is the small chamfer at the bottom, not the tapered seat. The peak stress is in the loop, so the result may barely change, but I haven't rerun it.

**1. Problems**
- **Wrong face held:** I wrote `side(+x)` on a revolved body. E0641 said "did you mean `plug.body.side(2)` (tried: it builds)?", and I took it without checking. It should list each face with its height range, area and outline segment, and say that "it builds" doesn't mean it's the face you meant.
- **Sweep refused:** E0520 said the 3.6 mm bend was tighter than the outline reaches, "(5.000 mm)". The 6 × 10 ellipse reaches only 3 mm in the plane of the bend, so the check seems to use the larger half-width whatever the direction. If so, it is too strict. If not, the message should explain why.
- **Thin wall at the loop's foot:** the failure named `soft_loop.start` and `soft_loop.end`, which meant little to me. "Two 2 mm fillets leave 2 mm of the 6 mm band" would have been clear.

**2. What would have shown them**
- **Wrong face:** the digest did show it: `fixed plug.body.side(2)` … `(276.6 mm², 1 face, facing -z)`. The taper is over 2,000 mm². I missed that. A render with held and loaded faces coloured by default would be harder to miss.
- **Overhangs:** the first digest reported them, but only as notes until I added `print: auto`.

**3. Other confusing points**
- The W0751 fix, "chamfer the edge under it at 45 degrees", doesn't suit the inside top of a loop. "Make the peak pointed" would.
- The W0752 rib fix admitted "but then the check fails here", so it wasn't usable as given.
- When the loop failed, `print: auto` still chose a side for the partial body (+z). That advice should be held back.

**4. What I couldn't do**
- Sweep the 6 × 10 oval loop round a tight peak. I used a flat outline with rounded edges instead.
- I didn't find a check for sealing, or for the force to push in or pull out a soft part. The digest gave only an overlap volume, but I didn't search the docs for one.

**5. Most helpful single change**
Let revolve faces take names from their outline segments, such as `body.seat`, and have the digest list them with height range and area. That would have prevented the wrong support face.
