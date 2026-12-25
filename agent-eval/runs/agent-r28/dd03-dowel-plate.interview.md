# dd03-dowel-plate

## Problems

A reviewer passed the design.

## Answer

No error or warning stopped me: it built the first time, with one round of renders. These are small points.

**1. Problems**
- **Heat treatment:** I found no way to say "machine soft, then harden to 60 HRC, temper, lap the top". The material is only listed as "Tool steel O1 (60 HRC)", so the hardening steps are only in my reply. I didn't search all the docs for this. The materials doc should say how to state it, or that you can't.
- **Strength result:** "safety_factor(plate) is 27.8" is less useful than it looks. I spread 3000 N over the whole top, but real blows land at a hole's rim and are impacts. That was my choice of load. A note that yield safety doesn't cover impact or brittle chipping in 60 HRC steel would help.
- **Water:** the digest says the plate "keeps 2.9 ml of water standing after a rinse (8 mm deep)", but N0702 says 0.27 ml. The two lines don't explain the difference, and neither matters for a steel plate.

**2. Would a view have shown them?**
- The `y=0` section showed the relief and the 3 mm land clearly. In the small bottom view I couldn't make out the counterbore steps.
- No view shows a missing heat treatment. A digest line such as "heat treatment: none stated" for hardenable steels would.

**3. Other confusing things**
- The die holes are described as "screw heads on the -z side, screws pointing +z". They aren't screw holes: a plain `cbore` shouldn't imply a screw.
- N0760 says "10 holes a drill makes", but the plate has 6 holes. It may be counting the 4 counterbores, and should say so.
- N0702 spends its space on "17 basin(s)", mostly engraved digits.

**4. What I wanted but couldn't do**
- Add a heat treatment and a "leave this edge sharp" note to the drawing. I only wrote the sharp edge as a code comment. I didn't search the drawings doc for an edge note, so one may exist.
- I also didn't try a tapered relief, which is common on these plates. I chose a counterbore because it is simple to drill, not because the language refused.

**5. Most useful single change**
Add a process line for a part, such as `treat plate harden 60 HRC, temper 200 degC`, that prints on the drawing. It should also bring up notes on brittleness, distortion and which faces to finish afterwards.
