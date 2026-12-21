# u25-hex-bin-wall

## Problems

A reviewer found these problems:
- judge: The bin's weight makes it tip forward about its bottom edge, and only one snap clip (about 4.2 N to pull off, 45° release face, only about 18 mm above the pivot) holds it to the wall; the plain 3.3 mm pegs slip out of their loose holes at a tilt of about 3.6°, so a bin with a few hundred grams in it falls off the wall plate; The designer's reason (bins must slide on front to back) explains not usi

## Answer

1. **What I assumed:** I thought of the pegs as the part that carries the weight, loading them only straight down. I thought of the clip as only stopping the bin from sliding off forward. I never treated the bin as a lever that tips forward around its bottom back edge. A load of a few hundred grams sits about 30 mm out from the wall, and the clip sits only about 18 mm above the pivot. Against that, the 45° clip that comes off by hand is far too weak, and short, loose pegs (3.3 mm long in 8.5 mm holes) can't stop the tilt.

   I did consider other options: a dovetail rail on the plate, a keyhole you lift a bin into, and a 90° hook. I rejected them because of the front-to-back sliding, not for strength reasons. I chose `release: 45` because the docs offered it as the way to make a clip "come off by hand without tools". I didn't think about what keeps the bin on the wall once it's loaded.

   Better options were available: longer pegs that point slightly upward or have a lip on top, a 90° clip released through the bin, or a second clip high up on the back. Any of these would have held.

2. **Did I see it?** No. The renders and sections showed parts that fit and a clip that was latched. Nothing showed the bin under load. The snap note gave the pull-off force, but I didn't connect that to the weight's lever arm. The docs mention `load` and `fixed` lines ("write what pushes on it and what holds it… the build solves them"), and so does the build's "Not checked: … strength" note. I didn't use them. Writing `load 0.5 kg at bin_a.cavity` with the plate fixed would only have helped if the solver models parts separating at a contact, such as the bin peeling off at the clip. I don't know whether it does.

3. **What was confusing or missing:**
   - The snap docs frame `release:` around how easy the part is to take off ("To come off by hand without tools, use `release: 45` to `60`"). They don't warn that this release face also sets how much load the joint holds in use.
   - The pull-off force is given in newtons (in the snap-hooks note) but is never compared with the load the part will carry.
   - For loose pins in holes (pegs, hangers), nothing warns about short engagement or how far a peg can tilt before it slips out.
   - `check latched` takes only one part. With a plate that has more positions than bins, I couldn't use it ("give a part, or part.feature"), so I deleted the check.

4. **Single most useful change:** a check that the parts stay put under load, for example `check holds(bin_a, on: plate, load: 1 kg at bin_a.cavity)`. It would work out the tipping moment about the contact edge and compare it with the clip's pull-off force and the pegs' engagement. It should say something like "tips off at 0.12 kg: clip 4 N at 18 mm from pivot". Next best would be a docs line in the snap section saying that a 45–60° release is only for retention, never for a part that carries a load hanging out from the wall.
