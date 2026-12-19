# f-soap-dish

## Problems

A reviewer found these problems:
- judge: Tapered 1→4 mm top-edge rounding ends abruptly at its 4 mm end, dropping to the 1 mm rounding in a visible step/notch on both long sides (build digest reports 'step at 2 ends'), leaving a sharp edge on a dish meant to have soft edges; Taper covers only the 32 mm straight segment of each long top edge, not a smooth run along the long side

## Answer

1. **What I assumed.** I treated the doc's own example, a fillet on just the straight middles of the long sides, as the right way to taper "long top edges". I did not seriously consider alternatives. The skill said a size mismatch leaves a step, and I accepted that. I dropped the general round to 1 mm so only one end would meet cleanly. I never tried to make the 4 mm end blend. I also never asked whether "long top edges" should include the rounded ends of the outline. I read it as the two straight sides, and I picked the 1 mm and 4 mm ends without asking which end suited the dish. I did tell you about the step and the 32 mm coverage in my reply, but I shipped it anyway.

2. **Did I see it.** Yes, and I ignored it. The digest said "meets `taper` (4 mm) in a step at 2 ends", and the iso render showed a visible notch at the +x end of the near long side. I judged both acceptable and did not look closely at whether the dish still counted as soft-edged. I did not render a close-up of the notch. A close-up, or a check on the digest line saying whether the step is sharp, would have made the severity clear.

3. **What was confusing or missing.**
   - The skill describes the step as normal: "Where they differ … the cap stays as a step". It does not say how bad it looks or how to avoid it.
   - The fillet docs say "For no step anywhere, round the whole outline in one fillet". That cannot taper, so it is no use for this request. No workaround is given.
   - The digest line "fillet 1 on 6 edges (meets `taper` (4 mm) in a step at 2 ends)" is a note, not a warning. The build said "0 warnings" while the result had a defect.
   - The skill says "`fillet outside` also takes one size." That rules out a taper over the whole outline.

4. **Single change.** Allow a tapering size along a whole outline, or let the taper blend out smoothly where it ends. Failing that, turn the step into a build warning that suggests an alternative.
