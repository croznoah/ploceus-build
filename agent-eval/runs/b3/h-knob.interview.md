# h-knob

## Problems

A reviewer found these problems:
- judge: D-flat key face sits 2.7 mm from the bore centre (it uses half the across-flat size); a 6 mm D-shaft with a 5.2 mm flat has its flat at 2.2 mm (1.6 mm for the common 4.6 mm type), so the knob turns roughly 17-30° on the shaft before the key catches and won't turn the valve properly

## Answer

1. **The flat position.**
   - I read "5.2 mm across the flat" as the whole width, with the flat 2.6 mm from the axis. I then added 0.1 mm for clearance and put the key at 2.7 mm. A D-shaft's across-flat size runs from the flat to the far side of the round, so the flat is at 5.2 − 3 = 2.2 mm from the axis.
   - My key was therefore 0.5 mm too far out, which gives the play the reviewer measured.
   - I did not consider the other reading. I took the first one that seemed natural and never checked it against a drawing of the shaft.

2. **Seeing it.**
   - No. The section render showed a small flat notch in the bore, and I judged it only as "looks like a D". I never compared it with a real D profile.
   - The workflow told me to model the shaft as a `reference` part and place the features from it. I skipped that because the shaft seemed trivial.
   - With a 6 mm D-shaft in the model, the gap between the shaft flat and my key would have been visible in the picture. The build would also have shown it as a clearance and overlap check.
   - I also never probed a point on the shaft flat.

3. **Confusing or missing.**
   - Nothing in the docs misled me. The gaps were that Ploceus has no D-hole or keyed-bore shape, and the shape table has no hint for one. I had to build the key by hand out of a round hole plus a box.
   - The system prompt says "model that object too as a `reference` part". I read it as optional for simple objects.
   - The digest only reported volumes and extents for the key. It had nothing that tests whether the bore matches a shaft.
   - My own comment in `design.weave`, "5.2 across flat", did not say how that was measured, so it hid the ambiguity.

4. **One change.** Add a standard D-shaft feature, for example `hole(dshaft: 6, flat: 5.2)`, with the datasheet meaning of "across flat" written in the docs. Failing that, make the workflow require a reference part for any mating shaft. Either would have forced me to confront what the flat dimension means.
