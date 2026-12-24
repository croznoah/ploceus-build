# m11-water-wheel

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Nut trap, W0685:** "1 of 1 M3x25 socket screws have no nut trap on their axis in `spool.trap`". The section render showed the hex pocket on the screw's axis. I tried `M3 nut`, both directions and `spin 30`, and the warning stayed. I got rid of it by dropping `nut:` and adding a separate `hardware M3 lock nut` line. That means the build never confirmed that the screw reaches through the nut. I don't know the cause. It should give the screw's axis, the trap's axis and the reason they don't match.
- **Screw note, N0201:** it still says "bites into nothing in the design" with a lock nut modelled in the pocket. It should name the nut, or say how to link it.
- **Wheel strength skipped:** the whole wheel was skipped in three builds, with different reasons ("ran out of time placing the inside points", then "the machine was busy"). The first advised a larger radius or a chamfer. `fine: true` on a wheel-only file solved it in 5 s, so that should come first.
- **Face numbers:** I fixed the wrong stand faces because I miscounted `side(n)`. E0641 helped by saying where the face was. In the first build the wrong faces passed without comment. A list of side numbers with positions would help.
- **My own slips:** the stand A bore was too short, the bail path had a sharp corner, and the bucket ears were badly placed. The messages for these were clear.

**2. Would a view have shown it?**
- **Bore:** W0520 and W0570 caught it, and a `--section y=0` render should show it too.
- **Nut:** the `--section x=64` view showed the trap was right and the warning misleading.
- **Face numbers:** the loads list gave each fixed face's area and direction, but no position. No view I used labels the sides.

**3. Other confusing points**
- "flats[2] has no face `top`" doesn't list the faces it does have. Trying `floor` gave "where the cut comes out of the part, so there is no face there", although a flat was left there. It should name the face to use.
- The loads list repeated all 12 supports for each load case, which buried the useful lines.
- `fits_bed` passed the 272 mm stands on a 256 mm bed without saying they only fit diagonally.

**4. What I couldn't do**
- Put a pocket on a flat made by a `cut box`, using a face name I could find.
- Write one stand and place it twice, turned round. I found no way in what I read, so I wrote it out twice.
- Check the grip of spikes in soft ground, or whether the stream can lift the bucket. The flow figure I gave was a hand estimate.

**5. Most useful single change**
Make "not found" messages show what was found: the faces that exist with their positions, and for W0685 the two axes compared. That would have saved most of my retries on the nut trap.
