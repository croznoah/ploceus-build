# f03-knob

## Problems

A reviewer passed the design.

## Answer

One correction first: **I gave you the wrong twist figure.** The two 60 N loads add up to about 0.84 N·m, not the 1.2 I reported or the "about 1.5" in the file comment. Scaled to 1.5 N·m, the safety factor would be about 8, still above 2.

**1. Problems**
- **Twist load:** the `loads` block listed both forces but no total. It should say "net torque about the support: 0.84 N·m around z".
- **Fillets (E0520):** I left only about 0.5 mm between grip and rim. The message said "use a smaller fillet", then that smaller ones fail too. It should say "only 0.5 mm of room here: move or shrink the grip".
- **D-hole direction:** on a bottom face the flat landed at -y. The docs do say "the face's +y side" and to read the digest, but I wrote the line before reading that. They should add "on a bottom face this is world -y, and `spin` runs the other way seen from above".
- **Overlap (W0520):** it said "may only come from `knob.blend` failing", but the overlap was real. It should compare against the failed feature's location first.
- **Pointer groove:** my first cut went 6 mm deep into the base, with no message.

**2. What would have shown them**
- **Hole direction:** the digest's `y -1.7..3.1` for the bore showed it, as did W0520. The reversed `spin` only appeared when I tested 90 and 37 degrees.
- **Groove:** the x=0 section showed it.
- **Twist:** nothing showed the total.

**3. Other confusing points**
- `ploceus inspire knob` printed only the general usage text, without saying that the output file was missing.
- The print note suggested `print: -x` for layer strength, without weighing the supports or finish that would cost.
- "the quick one could not answer" gives no reason.
- The bottom view of a dark part made the hole hard to see.

**4. What I couldn't do**
- I found no check for whether a friction-fit knob stays on its shaft, though I didn't search the docs thoroughly for one.
- I didn't find a simple way to write "a 1.5 N·m twist by fingers on this grip". The docs say `torque` works on "a round face or flat end", so I used two forces and got the sum wrong.

**5. Most useful single change**
Print the net force and net torque about the support for each load case. That would have caught the one error that reached the user.
