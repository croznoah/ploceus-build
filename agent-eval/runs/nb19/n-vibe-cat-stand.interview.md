# n-vibe-cat-stand

## Problems

A reviewer found these problems:
- judge: The cable hole goes straight out the flat underside with no groove, so the cable would be squashed under the stand and you can't charge while it's in use; The 45 mm deep slot hides the bottom 45 mm of a phone about 160 mm tall, more than a quarter of the screen; The ears on the front corners stand in front of the screen and cover its lower outer corners up to 76 mm

## Answer

1. **What I assumed**
   - **Cable hole:** I treated "a hole through the base" as a cable path. I never asked what happens at the bottom, where the stand sits flat on a surface. The brief said the path must stay open when the object sits where it is used, and I didn't apply that. A groove or a rear exit would have worked, and I didn't consider either. My phone was a plain box with no charge port, so the build's plug-and-cable reach check never ran.
   - **Slot depth:** I picked 45 mm so the phone would be held firmly and the stand would stay stable. I never compared that with how much of the screen it hides. A shallower slot with a lip would have been the alternative, and I didn't weigh it. The digest even showed the phone's bottom at z 15, 45 mm below the rim, and I reported that as a feature.
   - **Ears:** I reasoned that the phone leans back, so ears at the front corners would sit below the screen. I didn't compare the ears' x range (24 to 48) with the phone's (±39), or their height (76 mm) with the phone's lower edge. I put the ears there to make a cat face and never considered ears at the back or the sides.

2. **Did I see them?**
   - **Ears:** Yes, I should have. The front view shows the gray phone ghost overlapping the ear cones. I took them to be part of the cat's look and didn't judge them as blocking the screen.
   - **Slot depth:** Only partly. The right view shows the phone starting inside the body. I didn't ask how much screen that hides.
   - **Cable hole:** No. I never looked at the bottom view. A bottom view in the default set, or a charge port on the phone, would have exposed it.

3. **What was confusing or missing**
   - Nothing told me how much of the phone is visible, or whether any part of my design hides the screen. The checks cover tipping, walls and fit, but not what the user can see.
   - The first `tip_angle` failure said "centre of mass is outside its footprint". That was caused by my tail sticking out sideways. The message didn't point at the tail, and I only found the cause by redesigning it.
   - The cute brief had no counterweight. The brief told me to make shapes read as a cat, and nothing told me to test them against usability.

4. **One change that would help most:** a ready-made phone reference part in `ploceus-parts`, with a screen face and a charge port at the bottom. The build would then run the cable-reach check, and it could report the visible screen area, flagging any of my geometry that covers the screen.
