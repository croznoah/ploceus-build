# k14-edit-existing

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the message should say**
   - **W0556 looked like a false alarm.** It said "nothing holds it there" and advised "model it (screw holes, pins…)". The bracket already had a screw hole, a `hardware` line and `fixed bracket.screw`. Adding `mounted on wall` and making the pipe `fixed` did not clear it, so I used `accept`. The two-pipe version never raised it, and I don't know why. It should count a screw into the wall as support, or say why it doesn't.
   - **The mixed-pipe build ran out of time.** Six checks were skipped with "the build stopped before it came to the loads". It should add "run build again; finished solves are cached". I guessed that, and it worked.
   - **The snap note contradicts its check.** N0600 says the lips' force "could not be worked out: `bracket.lips` does not move that way when it is pushed". Yet `flex_strain` passed, later giving 66 N. The note should just point to that result.

2. **Would a view or digest line have shown them?**
   - The section views confirmed the screw and clip shape, but no render would have shown these three.
   - The `skip` lines did show the timeout.

3. **Other confusing or missing things**
   - `ploceus hardware` gave the wood screw's sizes and "buy it" and "model it" lines, but no hole to cut. I chose `d: 5, csk: 9.6` myself.
   - The first `gap` check gave 0.132 mm where I had designed 0.15, and named `bracket.foot` instead of the bore. It did not explain the difference.

4. **What I couldn't do, or didn't find a way to do**
   - I saw no direct check for pushing a pipe into a clip, with push-in and pull-out force. I moved both lips the same way instead, which is only a stand-in for spreading them. I didn't try separate opposite loads.
   - I saw no check for a one-screw bracket turning on its screw. `fixed bracket.screw` holds the hole completely, so it hides that risk. I didn't search the docs for either check.

5. **Most useful single change**
   - Add a snap-fit check, for example `check snaps_in(pipe, bracket)`. It would report arm stretch, push-in force and pull-out force, since that is the main function of this part.
