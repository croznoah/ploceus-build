# cc06-puffin

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should say**
   - **Neck rounding (E0904).** It worked with an ellipsoid head and failed once I made the head a sphere. The fix said "round these edges in separate fillets, or leave one of them sharp", but every edge named was between the same two faces, so I couldn't see how to separate them. I dropped the rounding. The message should say which head or neck shapes do work.
   - **Toe rounding (E0904).** The first fix suggested `edges(face, feature)`. I tried `edges(foot[i].top, foot[i])`, and the next error suggested the same form again. What worked was building and rounding the feet before adding the body. The message should say that. The second error also offered `fillet outside 1.2`, which I didn't try.
   - **Wing tips (W0750).** The fix was a post from the bed, which would spoil a figure. "Or start the tip inside the body" would have been better, and is what I did.

2. **What showed the problems**
   - The digest showed all three: the two errors and the W0750 warning. The studio render showed that the first cheeks stuck out like headphones, which no message mentioned.
   - White patches in a dark body are hard to see in the studio render. A line such as "raised areas have the same colour as the body" would help.

3. **Confusing or missing**
   - `inspire "bird figurine"` returned two phone stands. It should say it has no match.
   - The sculpt page says "join one, round the join, then add the next", but doesn't warn that rounding a sphere onto a loft can fail.
   - It limits wrapping to "a cylinder, cone or ball". I took that to exclude ellipsoids, so I changed the head to a sphere without testing. That change came just before the neck failure.

4. **What I wanted but couldn't do**
   - Colour the cheeks and belly white within one part. I found no way to do this in the pages I read, but I didn't search for one.
   - Round the neck onto the sphere.
   - I also wanted a mouth line along the beak. I left it out without trying, so that isn't a proven limit.

5. **Most helpful single change**
   - Colour per feature, such as `cheeks = add … color "white"`, shown in renders and exported to 3MF. If rounding is easier to improve, make E0904 suggest a fix that has been built and checked, including reordering features.
