# s07-psu-box

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the tool should have said**
- **Points from `corners()`:** `p.x` gave "a list has no `.x`", and `bpts[i]` gave "only a feature made several times can be indexed… got points moved". The docs show `cols[2][1]` and `{x:, y:}` points, but not what `corners()` returns or that moved points can't be indexed. The fix line should give the working form. I worked around it with sign lists.
- **W0582, wrong insert:** the foot screws were matched to `case.lid_ins` at the far end of the post, not `case.base_ins` 3 mm away. The fix was "use a screw 87 mm longer or more". It should pick the first insert the screw enters. I had to accept a false warning.
- **Build stopped at the CPU limit:** solving the lid's strength used the 85 s, so the heat checks never ran. The same lid with 5 mm ribs had solved in 464 ms. Heat should run first, and one solve should have a firm cap.
- **Shell strength skipped:** "FEA would need about 156,931 tetrahedra". Ignoring the vents only cut that to 147,998. It should name the features that cost most.
- **`nut:` (E0580):** the fix only suggested `base.traps`. It should also mention `nut: plain`.

**2. Would a view have shown it?**
- **W0582:** yes. A zoomed section through the foot showed the screw in the right insert.
- **Springy back panel:** no render or digest line showed it. Only my stand-in solve did.
- **The other problems:** no. They were messages or limits, not shapes.

**3. Other confusing points**
- The supply's screws were first reported as "thread 2.4 mm into `psu`". Once the base plate was added, they "go into nothing in the design".
- `air_rise` failures listed tiny screw-hole openings, not what to change.
- `render` produced no image when the simulations ran out of time, and I had hidden its output, so I saw only "image not found".

**4. What I couldn't do**
- Keep the strength checks in `design.weave`. They are only in scratch files, so later edits won't be tested for strength.
- Solve the final front panel with its rib, even as a stand-in.
- Check mains safety: distances to live parts, earthing or wire room. I found no check for these.
- Look up a panel meter or a fused inlet in the catalogue.

**5. Most useful single change**
Give each simulation its own time cap, run the cheap ones first, and let `render` skip them. For thin, slotted boxes, solve the walls as plates automatically, so strength checks can stay in the design.
