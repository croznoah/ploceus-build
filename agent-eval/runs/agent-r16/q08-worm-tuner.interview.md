# q08-worm-tuner

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should say**
- **Worm phase:** the doc example has `spin 3.06` with no formula. I left spin out, and W0710 gave 8.93. After I changed the pressure angle and chamfer, it asked for another -1.07. Docs should give the formula, or `gear` should set the phase itself.
- **Back-driving:** "the wheel can back-drive the worm" appears on a *passing* check, with no friction value or mention of collar friction. I calculated about 0.07 by hand. It should say "back-drives if friction is below X; dry PETG is about Y".
- **Wheel strength:** FEA was skipped: "would need about 194,405 tetrahedra… a larger radius there". The small facets are on the gear's own flanks, so that advice didn't help. I replaced the check with a hand formula using a form factor from memory, so the wheel has no FEA result. It should offer a gear tooth check.
- **Loose cover (W0541):** the screws were in `hardware` lines, but it still said the cover "comes loose from `worm`". I cleared it with `fixed`, which declares the cover held rather than proving it.
- **Assembly order:** the first failure said only "finds no way out past the rest". The real cause was probably the clashing teeth, so it should point to W0710. The passing order puts the post in after the housing, but its screw goes in from below, behind the cover. I wrote my own order for the user.

2. **What would have shown them**
- The digest showed the tooth clash and the 0.8 mm roof over the worm. A section through the worm axis also shows the roof.
- No line gave screw depth in the wood. It is only about 4.5 mm, and I should have told you.
- No single line said which parts had no strength result.

3. **Other confusing points**
- `render` with two `--part` options drew only the wheel, with no warning.
- For the M3 screw: "length not checked (`post.tap` is the hole it threads into…)". The through hole was in another part, and I didn't work out how to name both.
- "The loads add up to 49.192 N" sums unrelated loads on three separate parts.

4. **What I couldn't do**
- Get button torque and self-locking from the string load. I found no worm example for `drive_torque`, though I didn't try it.
- Pass the string load through post, wheel, worm and housing. I put it on each part by hand, and the housing got no strength check.

5. **Most helpful single change**
A `check gear_strength(worm.thread, wheel.g, torque: …)` that reports tooth stress, long-term creep, input torque and the friction needed to hold.
