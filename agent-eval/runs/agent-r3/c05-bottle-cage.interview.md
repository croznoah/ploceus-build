# c05-bottle-cage

## Problems

A reviewer passed the design.

## Answer

1. **Problems and the messages around them**
- **Mixing `for` with plain points in `polygon`.** I wrote `polygon([60, low0], for i in …, spline(…))` wrapped in one extra bracket. The error was "expected a length, got a list", underlining the whole outline. It should say which item is wrong, and whether `spline(…)` is allowed inside the bracketed list form. I guessed it was not and dropped the spline, so I never confirmed the cause.
- **Intersecting the revolved arms with a many-point outline (`E0520`, twice).** The first message was a long list of "edge 47 is used by 1 coedges". The second suggested "a fillet of 1.25 instead of 1.2", but there was no fillet there. What worked was an outline with far fewer points, and the message could suggest that.
- **Strength checks skipped on the real part.** The message named "small facets" on `heads.side`, `window.end(+x)`, `lead.side`, and different ones each time. It suggested "a larger radius there", which is no use for a bolt head pocket. It should offer to ignore named features for the solve. I rebuilt simplified copies by hand, and the final design still has two checks that never ran.
- **`tips` fillet.** The message said no size fits near (1.94, 4.15, 69.47), a point well away from any arm surface. Limiting it to `arms.side(2)` worked.
- **My own mistakes.** The first `bore` ran the full spine height and cut into the arm grip. I also left the cup barely joined to the arm roots.

2. **What would have shown them**
- **Bore cutting the arms:** the feature table lists volume removed, but not which earlier features lost it. A line like "`bore` removes material from `arms`" would have shown it. I found it by rereading my code.
- **Weak cup joint:** only the simplified slam run showed it, with 104 MPa at (17.8, 35.3, 22). `min_wall` passed at 3 mm. A "narrow neck between `cup` and `arms`" warning would help.
- **Thin sliver hanging from each arm:** the four-view render showed it clearly, while `min_wall` still reported 3 mm and passed. That looks like a gap in the check.

3. **Other confusing things**
- The water note says "no drain: it holds it all" for a cup with a 44 mm hole. It does explain further on that the hole reaches the counter, but the headline misleads for something mounted on a bike.
- `W0518` said `cup` covers the opening of `mouth`. That was intended, and it went away once the arms were cut properly.
- The upper bolt gave "length not checked", because a slotted hole isn't recognised as a screw hole.
- The digest says "(1 accepted)", though I never wrote an `accept`. I assume it is the soft bottle overlap.

4. **What I couldn't do**
- Run a strength check on a simplified version of the same part.
- Say "push this arm out 3.3 mm and tell me the force". I had to apply a guessed 15 N and scale it.
- Check the pull-out force of a snap-in ridge. The 50 N figure is my hand calculation.
- Draw an outline directly on a curved wall, such as a band rising at 45° round a cylinder. I projected it from the side with cosines.

5. **Most helpful single change**

Let strength checks simplify the part automatically, for example `check safety_factor(cage, ignore: [heads, window, lead])`, with coarser facets on round walls. The strength checks found the two most important faults here, soft arms and a weak cup joint, but only after I built separate models by hand.
