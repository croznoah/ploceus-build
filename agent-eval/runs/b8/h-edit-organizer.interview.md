# h-edit-organizer

## Problems

A reviewer found these problems:
- judge: the two vertical outside corners at the front of the main body, above the ledge, are not rounded, even though request 4 asked for all outside edges

## Answer

1. **What I assumed.** My first fillet over all the body's and ledge's vertical edges left a notch at the front of the body, and I misread why. I decided the body's two front vertical edges sat at the ledge junction and were hidden. I then restricted the fillet to `body.side(+y).edges(along: z)`, the back corners only. That was wrong: the ledge is only 40 mm tall and the body is 90 mm tall. Above z = 40 those two front edges are real, exposed outside corners. I did not consider the alternative of filleting only the part of those edges above the ledge. I picked the selection that made the error go away and did not ask what it left out.

2. **Did I see it?** Not properly. The digest said `fillet 3 on 4 edges (2 along body, 2 along ledge)`, which should have told me a body-edge pair was missing. The final iso render shows a sharp vertical edge at the step. I looked at the picture, saw rounded corners elsewhere, and wrote "step where the ledge meets the block left sharp". That described only the step and wrongly implied nothing else was missed. I never listed every convex outside edge and ticked each one off. I also wrote "nearly all", which was less than I had actually checked.

3. **What was confusing.**
   - The docs say to "build blocks sharp, then round the joined part's outside edges". They don't say that a flush block only partly covers an edge, so only the exposed length of that edge is a real outside edge. Selecting part of an edge isn't explained.
   - Face names on the ledge are counter-intuitive. `ledge.top` faces -y and the real top is `ledge.side(+z)`. The error `toward points straight out of the face` and the suggestion `did you mean ledge.side(-z)?` were only partly helpful.
   - The fillet error `ledge.side(+z) is only 0.06 mm wide there` didn't point at the real cause, the junction edge.
   - The failure message for the first bottom fillet was `edges cross without a shared vertex`, and it gave no hint that unequal radii caused it.

4. **The one change that would most help.** A selector for the outside edges of the finished part, such as `fillet organizer.outside_edges 1.5`, or a digest line listing convex edges that are still sharp after the fillets. Either would have exposed the missed corners.
