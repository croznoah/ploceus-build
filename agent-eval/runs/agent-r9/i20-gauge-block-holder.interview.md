# i20-gauge-block-holder

## Problems

A reviewer passed the design.

## Answer

The build had no errors or warnings, so these are mostly gaps the tools stayed silent about.

**1. Problems**
- **"Ground" can't be put on the drawing.** You asked for a ground top, but the sheet only shows Ra 0.8 and flatness 0.01. The drawings skill mentions "ground or reamed after" but gives no way to write it. It should offer that, or say plainly that it can't.
- **Hardness comes with the material.** All three tool steels in the table are "(60 HRC)", so the title block states a hardness you never asked for. `makeable` still passed and said "6 holes a drill makes", with nothing about tapping or drilling at 60 HRC. It should say "drill and tap before hardening, then grind".
- **Position tolerance is easy to misjudge.** I first wrote 0.02, which means ±0.01, and corrected it to 0.04. The skill does say the number is the band's width, so that was my slip. The digest could still add "= 80 ±0.02".

**2. Would a view have shown them?**
The drawing PNG showed the missing "ground" and the 60 HRC. The 3D render showed neither. The digest gave "o1" and "Tool steel O1 (60 HRC)", but no warning.

**3. Confusing or missing**
- "keeps 2.6 ml of water standing after a rinse (15 mm deep)" is odd for a plate whose holes all go through.
- The `ploceus-drawings` skill isn't in the topic list in my instructions. I found it by grep.
- The tap callout reads "4x Ø5 THRU (M6 TAP)". A shop would expect the thread first, such as "4x M6 - 6H THRU".
- Only `.weave` files are saved, so you have to regenerate the drawing you asked for.

**4. What I couldn't write**
I found no way to add a free note, a process on a face (ground, reamed) or a heat treatment to the drawing. I didn't search every doc for one.

**5. Most useful change**
Add drawing notes and processes, for example `finish plate.body.top Ra 0.8 ground` and `note plate "harden after tapping"`. That would have covered both things I had to ask you to tell the shop.
