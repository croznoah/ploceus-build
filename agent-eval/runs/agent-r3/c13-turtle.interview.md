# c13-turtle

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages or docs should have said**

- **Flipper outlines as fillets.** `fore_r` failed with "no ball fits near (-4.91, 50.20, 7.50)" and "= fix: use a smaller fillet". It should give the largest radius that fits and say the outline's tip is too tight. `hind_r` said "the blend surface needs too many cross-sections", which is kernel talk with no useful remedy.
- **Fillets reaching other features.** `tail.top.edges` picked up the corner where `belly` and `hind` meet, because the coplanar tops had merged. The message named the corner but not the simplest cure: round each limb before joining it to the body. For the neck, building and blending it first is what worked.
- **`fore` failed to join.** "boolean produced an invalid body: edge 200 is used by 1 coedges…" listed about 27 edges and gave no fix line. It should name the two features and the likely cause. I suspect `fore`'s top at z 7 lying level with the rim's bottom at z 7, but I never confirmed that.
- **Ellipse direction in a loft along a path.** My flippers came out on edge. The docs say an outline's x is the face's x "where the path leaves the face straight out", but not what happens when the path starts sideways. They should say which ellipse size is horizontal, with a flipper or arm example.
- **False "0 mm² on the bed".** Mesh points at the flipper tips dipped 0.035 mm below the flat base. The build then reported W0750, W0752 and W0754, with fixes such as "widen its foot". It should either tolerate that dip or say "mesh points 0.035 mm below the base at (-47, 26.5)".

**2. What would have shown them**

- The top and front studio views showed the turned flippers at once. A digest line such as "17 mm vertical, 9 mm horizontal at the start" would have caught it before rendering.
- No render I made showed the mesh dip. The clues were "0 mm² on the bed" and a print height of 35.8 mm against a part height of 35.61 mm. I had to read the STL with a script to find the cause.
- The fillet failures were already plain in the digest.

**3. Other confusing or missing things**

- W0526 says "stops 2 mm short of `plates`… without touching it" about features that later ones join. It seems to be judged at the moment the feature is added, and should be judged on the finished part.
- `render` printed the full build errors again after `build` had just shown them.
- The sculpt skill covers bending and textures, but has no recipe for a figure or an oval dome.
- `ploceus inspire turtle` printed nothing I could see. I also left out the output file its usage line requires, and got no error about that.
- `ploceus search "thread plug"` returned a phone stand and a ribbon stand, which had nothing to do with it.

**4. What I wanted to write but couldn't, or found no way to**

- An ellipsoid, or a scaled sphere. I wrote seven scaled spline outlines instead, twice.
- A named outline with a scale, such as `oval * 0.866`, or a function for the repeated loft.
- A groove of constant depth following a curved surface. I cut right through the dome and refilled it with a slightly smaller one, which worked but is a trick.
- A loft with a rounded end, for flippers and tails. I faked it with small final ellipses, so the tips are still slightly blunt.

I also generated the file from a Python script because of the repetition, so the saved source is wordier than it should be.

**5. The one change that would help most**

Add an ellipsoid and a round-ended tapered limb as basic shapes, with one worked animal example in the sculpt skill. That would have removed most of the long loft code, the failed flipper fillets and probably the orientation mistake.
