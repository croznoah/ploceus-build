# h07-split-shelf

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should say**
- **Whole-joint strength was never solved.** `assembly_safety` stopped at 8 s and advised `fine: true` "for a run of up to 20 s". With that added, the build was killed at 86-88 s of CPU time, and the next call's renders were lost too. It should warn about the CPU limit and suggest a cheaper route, such as a documented recipe for passing bolt forces between parts. I worked those out by hand, so they don't update when a `param` changes.
- **The strength fix hint sent me the wrong way.** It said "about 1.1× deeper in the direction it bends", but going from an 18 to a 20 mm plate dropped the margin from 2.89 to 2.36 because the peak moved to the joint corner. An earlier note had dismissed 32 MPa at that corner as "a spike at a sharp inside corner". It should list the two or three weakest places and say how far mesh changes can move the result.
- **Indexing is inconsistent.** The digest prints `bolt_h.bore[2]`, but a load rejects that and needs `bolt_h[2].bore`. E0304 should give that exact spelling.
- **W0640 was a false follow-on.** It said nothing held the parts, when my `fixed` line had only failed because `screws` failed. It should say so, as W0685 did.
- **Two faces in one `load` gave only "unexpected `,`".** It should say "one face per load; write two lines".

**2. Would a view have shown it?**
A stress-coloured render with the top peaks marked would have shown the joint corner early. I don't know if one exists. The section views showed the shape there, not the stress. The detailed N0600 note did mention the corner, but deep in a long line.

**3. Other confusing points**
- N0200 said the M5 screws "go into nothing in the design", while N0201 said they went into captive nuts.
- The parts list counted the M5 nuts twice when I also wrote a nut line.
- "the loads add up to 112.299 N" sums loads across separately held parts, which looks wrong for 8 kg.

**4. What I couldn't write or do**
- Get a bolted joint's forces carried from one part to the other within the time limit.
- I also wanted one load spread over two parts' faces, and `render` reusing the last build. I didn't search the docs for either.

**5. Most useful single change**
Make `assembly_safety` finish on a simple two-part, two-bolt joint, if necessary with a fast approximate bolt model that is labelled as such.
