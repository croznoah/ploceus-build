# ee02-broom-end-cap

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Screw heads stood proud.** I cut the countersink as a separate `cone` over a plain cylinder hole, and `hardware` seated the screws at the outer surface. Nothing warned me. N0200 only said "first bite into `stick` 4.321 mm below the hole's face". It should say: "head stands proud of `cap`; use `hole(d:, csk:)`".
- **Loop hole needed support.** W0753 offered only "turn the part so the hole stands upright, or make it 10 mm or less". It should also suggest a teardrop, or 45° sides with a short flat top, which is what cleared it.
- **`arc(...)` in a polygon.** I guessed this syntax without reading the outlines doc first. E0323 said "expected a length, got a list", which doesn't say what `arc` accepts or how to draw an arc in an outline.
- **`through wall` without a face.** E0540's fix was clear ("give `depth:` or use plain `through`"). But it added "may only come from `cap.hang` failing", which looks wrong, since my line had no `on` face. I fixed both together, so I didn't test that.
- **Safety factor 2.71 with one side screw.** The fixes were more depth, a shorter span, a rib or printing on its side. None mentioned the lopsided hold. A second screw opposite, along with a reworked loop, brought it to 22.6. The stick inside the socket would also resist tilting, and my load case left that out.

**2. What would have shown them**
- **Screw heads:** the `--section x=0` right view and the plain right view both showed them. No digest line did.
- **Loop hole:** N0604 already reported it in the first build. I shrank the hole to 16 mm, which wasn't enough.
- **Lopsided hold:** the digest gave the peak's position, by the screw. A stress or deflected-shape picture might have made the cause plainer.

**3. Also confusing**
- The quick reference shows `through wall` only on a face, but doesn't say it needs one.
- It lists `csk:` without saying that a hand-cut cone won't seat a screw.

**4. What I couldn't write**
- A true arc inside `polygon`, at least the way I tried it. I used rounded corners instead.
- A one-word support-free sideways hole, such as `hole(d: 16, teardrop: true)`. I didn't search the docs for one, so it may exist.

**5. Most helpful single change**
Add a documented teardrop option for level holes, and have W0753 name it. That would have replaced my hand-built outline and avoided the failed `arc` attempt.
