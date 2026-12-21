# h-lego

## Problems

A reviewer passed the design.

## Answer

1. **Problems and what led to them**
   - **Zero-clearance fit.** I used the real LEGO figures (stud 4.8 mm, tube bore 4.8 mm) and said the tubes "grip the studs". Both are 4.8 mm, so on a printed brick the studs would not fit into the tubes. The system prompt says printed fits need 0.2–0.3 mm clearance, and I did not apply it or tell you about the conflict. I did not seriously consider the alternative.
   - **Fit never tested.** I did not model a second brick as a `reference` part, and I did not use `ploceus probe`. "Clamping fit" was an assumption, and my reply did say I had not checked it.
   - **Smaller choices.**
     - Material is ABS, which you did not ask for.
     - I left out the real brick's details: hollow studs and the ribs on the inside of the walls.
     - I did not mention these in my reply.

2. **Did I see them?** No. The digest and renders only showed that the geometry matched what I typed: the tube extents, the stud heights and the hollow underside. Nothing in them says whether two parts fit each other. A mating brick as a reference part, with a W0520 overlap warning or a clearance readout, would have made the problem visible.

3. **Confusing or missing**
   - The digest's `checked:` note says "Not checked: fit to anything not modelled". That is honest, but it makes a clean build look like a pass.
   - The skills say nothing about interlocking or press-fit parts, such as how to design stud and tube clearance.
   - The `--section` render cuts away half the model. The right view then looked like an offset block, which briefly confused me.

4. **Single most useful change:** add a built-in mate check between parts. For example, `check fits(stud, tube, clearance: 0.1..0.3)` could test that a mating part sits in a socket with a given gap, or the digest could report the minimum gap between two parts. That would have turned my unchecked "grips" claim into a failing check.
