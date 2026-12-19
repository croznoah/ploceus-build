# n-vibe-junk

## Problems

A reviewer found these problems:
- judge: AirPods pocket (66x50x30) leaves ~2.5 mm around the case, whose top sits ~8 mm below the rim with no finger notch; it can't be lifted out without tipping the organizer; Sticky-note pocket is 56 mm deep with ~2 mm side clearance around a 76 mm pad; the pad sits far below the rim and can't be reached or peeled easily

## Answer

1. **Assumptions behind each problem.**
   - **AirPods pocket:** I treated "a pocket slightly bigger than the object" as enough. I never walked through taking the case out. I set depth to 30 mm for a ~22 mm case without asking where its top would sit relative to the rim, so it ended up about 8 mm down. I did not consider a finger notch or a shallower pocket. The tight, near-vertical fit was chosen for neatness, not for use.
   - **Sticky-note pocket:** I made it nearly full height (`ht - 4`) because I assumed deeper meant more capacity, and I didn't think about a pad being used one sheet at a time. A 76 mm pad is only about 10 to 20 mm thick, so it sits far below the rim. I did not consider a shallower pocket, a scoop or a slot in the wall. The ~2 mm side clearance came from a "snug fit" assumption and I didn't weigh it against reaching in.

2. **Did I see it?** No. The renders showed boxes in a block, and I judged them only for layout and the walls. The digest listed the pocket sizes, but nothing put the object's height against the rim. A `reference` part for the AirPods case and a pad would have shown the case top below the rim and the pad deep in the pocket. I skipped that step, even though the instructions say to model held objects. I wrote the "untested" note off as optional.

3. **Confusing or missing.**
   - The prompt says "hands need room … 20 mm or more to pinch something out", but nothing turns that into a check. I read it as a general rule and did not apply it per pocket.
   - The digest's "hollows with nothing modelled in them" note only prompts me to compare sizes. It says nothing about reachability or lift-out.
   - I passed `check volume(org.notes) >= 250 ml`, which is meaningless for the purpose and still printed `pass`. That gave false comfort.
   - Nothing measures how far an object sits below the rim.

4. **Single change.** Add a built-in check for objects in pockets, such as `check reachable(case, in: pocket)` or `check lift_out(case)`. It would report how far the object's top sits below the rim and how much side clearance a hand has. It would warn when the top is more than about half the object's height below the rim and no notch or opening gives access. The check would need the object modelled as a `reference` part, so the docs should also say that a design which holds something is not finished until it has one.
