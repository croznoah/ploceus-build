# h-cableclip

## Problems

A reviewer passed the design.

## Answer

1. **What went wrong and what I assumed:**
   - **E0515, `block.bottom`.** The block grows downward from the plate, so I took "bottom" to mean the face that points down in the world. The docs do say "`top` is always the end away from the face a feature was placed on", but I only applied that to features growing upward. I didn't think about it at the time. The error message gave the right fix straight away.
   - **The reference part.** I guessed the syntax `reference part desk { … }` instead of loading `ploceus-params`. The build gave no error. It made a reference part literally named `part`, and the desk name was quietly dropped. I only noticed because the digest said `part part (reference)`. I then guessed `part desk reference`, which worked. I never confirmed it was the documented form.
   - **Not tested:** I didn't use `probe` or a section to test the snap fit. My claim about which cables would pass through the 3.6 mm slot comes from the numbers, not from a check.

2. **Did I see them?** The first error showed up as a build error. The second I saw in the digest, but only because the name looked odd. A part called `desk_ref` or similar would have hidden it completely. The renders showed both were fixed.

3. **What was confusing or missing:**
   - The system prompt says to model held objects "as a `reference` part" but never shows the syntax. Nothing points to which skill covers it, and the example doesn't include one.
   - The parser accepted malformed input without an error or warning.
   - For something growing down, `top` and `bottom` read backwards from the world. Flat sides are named by world direction ("flat sides are named by the world direction they face"), so the ends being named differently is easy to get wrong.
   - The `mouths` line in the digest was very long ("also opens through channels.bore[1], block.side(+y), …") and hard to scan. That's minor.

4. **The single most useful change:** reject unknown or misplaced keywords such as `reference part desk` with an error that shows the correct form. One line showing reference-part syntax in the system prompt's example would also help. A smaller change: accept world-facing names for the ends too, like `block.side(-z)`, so you don't have to work out which end is `top`.
