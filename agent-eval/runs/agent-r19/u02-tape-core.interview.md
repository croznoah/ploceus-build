# u02-tape-core

## Problems

A reviewer passed the design.

## Answer

1. **Problems, each with its message or doc**
   - **`rotate`:** I guessed `rotate 120*i` and `rotate 57`. E0106 answered well: "turned about the way it faces it is `spin 90`". The quick reference uses `spin` only for gears and in passing. It should have a line such as "`spin 57` after `at` turns a feature about its own axis; there is no `rotate`".
   - **`adapter.rib.side`:** a revolved polygon has no `side`, only `side(2)`, `side(3)`, `start` and `end`. E0641 listed them, but not which one is the outer face, or how to pick one of three copies. I guessed `rib.side(2)[2]` from the profile's point order, and from `spoke.side(-y)[1]` in a check line. The error could say "side(2): outer, faces -x on copy [2]".
   - **Skipped check:** after that error, `flex_strain` said "nothing loads `adapter`: add what pushes on it". I had written a load, but its face name had failed. It should say "its load failed, see E0641".

2. **Would a view or digest line have shown it?** No view I used labels faces or copy numbers. The final digest did confirm the choice: "toward +x" on `rib.side(2)[2]`, and a deflection at x -36.2. A line in the digest giving each copy's number and position would have shown it before I guessed. I didn't try `--highlight`, which might have helped.

3. **Other confusing points**
   - With errors present, `--look out.png` gave "nothing to render" on the first build, so the image request failed too. That was reasonable, but it used up a view.
   - `bore_in = chamfer bore.edges 0.8` worked, but I didn't look up whether `bore.edges` means both rims. The digest confirmed "2 edges".
   - `flange.top.edges` also chamfered the foot of the drum and ribs ("8 edges (1 along `flange`, 4 along `drum`, 3 along `rib`)"). I only wanted the outer rim. The instructions do warn that this form takes hole rims too, so that was my slip, and I didn't mention it in my reply.
   - The N0600 and safety factor lines are long and cut off with "[more: --detail all]".

4. **What I could not write directly:** I found no way to state the press fit itself: a rib squeezed into a cardboard core, and the torque it then holds. I pushed one rib in by 0.6 mm instead, and `soft` on the core only reports the overlap volume. So "the roll should not slip" is not proven. I didn't search the docs thoroughly for a press-fit check, so one may exist.

5. **Most useful single change:** a check for grip by interference, for example `check grip_torque(adapter, core) >= 1 N m`, with cardboard as a material. For a smaller change, have E0641 give each face's direction and copy number.
