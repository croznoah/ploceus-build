# i19-pump-bracket

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Gusset cut in the wrong place.** I wrote `cut polygon(...) on block.side(+x)` with y and z as world coordinates. It appears to have been placed from the face centre, leaving a notch instead of a slope. The quick reference says "`{x:, y:}` points are world coordinates, also as plain numbers", and I wrongly took that to cover outlines. It should say: "Outline points on a face count from the face centre; for world coordinates use `at {x: 0, y: 0, z: 0} along +x`."
- **The warning pointed at a symptom.** `W0760` said "2 sharp inside corners" and "round them". Following that would have kept the wrong shape. A note that the outline was shifted to the face centre would have helped.
- **Strength checks were skipped.** `safety_factor` and `deflection` came back `skip` on the first build after each shape change, with "build again and it goes on from there". That was clear, but it cost extra builds.

**2. Would a view have shown it?**
Yes, the right view showed the notch at once. The digest's `slope` line with its x, y, z range would have too, but the default digest shortened it to "7 more features built". The skips were plain in the digest.

**3. Other confusing or missing things**
- `shake_safety` assumes "ten million times" unless told otherwise. At 2800 rpm that is about 2.5 days. I set `lasts: 20000 h`, but the docs should give that conversion.
- The docs say a weight "rides along and slows it", but not that its height above the face is left out, or whether it is. My separate model with a solid 1.2 kg block gave 754 Hz, against 1,780 Hz for the load line.
- Wall bolts "go into nothing in the design (as screws into a wall should)", while the next note says "bites into nothing in the design". Together they read as both fine and wrong.

**4. What I could not write**
- I found no way to give a load's centre of mass, such as 1.2 kg at 35 mm above the shelf. I built the block model in `/tmp`, so that check is not in the saved design.
- I found no documented way to give the wall plate a stiffness in the shaking checks, so it is treated as rigid.
- My one docs search for washers found nothing useful. I worked out washer, nut and tool room by hand, and nuts and washers exist only in the hardware labels. I didn't search the hardware catalogue, so this may already be possible.

**5. The one change that would help most**
Let a weight carry its centre of mass, for example `load 1.2 kg on bracket.block.top at height 35 mm`, and use it in the strength and shaking checks. Tall pumps and motors on brackets are common, and the present figure can look much safer than it is.
