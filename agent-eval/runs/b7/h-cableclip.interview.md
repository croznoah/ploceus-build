# h-cableclip

## Problems

A reviewer passed the design.

## Answer

1. **Fit never checked.** I assumed a USB cable is about 4 mm across and sized the channel (5.2 mm) and mouth (3.8 mm) from memory. I knew the instructions say a fit counts as checked only when the object is a `reference` part. I skipped it because the cable is simple and a round-hole section looked obviously right, so I didn't weigh the alternative. I also didn't model the desk or tape. I never checked that a roughly 4 mm cable can pass a 3.8 mm mouth in rigid PETG. I also called the front view a "fit check" in my reply, which overstated it. It only showed the keyhole shape.

2. **Visibility.** The render and digest showed the geometry was as I wrote it. They couldn't show a fit problem, because no cable was in the model. A cable `reference` part would have made the mouth interference appear as a W0520 warning. The build's own `checked:` note said it did not check "fit to anything not modelled". I read that and still didn't act on it. I also looked at only one view and ran no probes.

3. **Confusing points.**
   - The `mouths` digest line was hard to read. It ended in a long "also opens through channels.bore[1], body.side(+y)…" list. It reported `−1,000 mm³` and `z 0..4.23` for a box I specified as 3.8×24×6, so I had to work out that it only counted material actually removed.
   - The placement doc says a bottom-face shape's y is flipped, which I didn't need but had to read around.
   - Nothing was wrong or misleading. What I lacked was a prompt to model things like cables, which the docs leave to me.

4. **Single change.** Make the build warn when a part's key dimension depends on an unmodelled object. For example, a snap-in or `cut` aimed at a round channel could ask "what goes in this?" A concrete example in the docs would also help: a cable or pin `reference` part used to test a clip, showing the W0520 interference it reports.
