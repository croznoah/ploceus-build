# Two pull tests against the kernel

Everything so far compares the kernel with theory or with itself. These two tests compare it with real parts:
one held by screws, one by a loose pin. They are sized for hanging weights, not a test machine.

Measure how far things move and when they stay bent, not only when they break. Make **three of each**: one piece
alone can't show whether a difference is the kernel or that piece.

## What you need

- Weights to about 40 kg, a strong bag or bucket, and a scale. 10 N is about 1.02 kg.
- A dial gauge or calipers that read 0.05 mm or better, and feeler gauges from 0.03 mm.
- A torque driver that does 3 N·m.
- A bench vise. Keep feet and hands clear of the weights, wear eye protection, and hang them close to the floor.

## Test 1: a bracket on two screws (`bracket.weave`)

**Make**
- A 25 mm length of 2 × 2 × 1/8 inch angle, aluminium **6061-T6** (not 6063, which is weaker).
- Two 5.5 mm holes in one leg, 12 mm apart, 36 mm up from the outside of the other leg.
- A block of 6061, 25 × 25 × 51 mm, with two M5 threads to match. The angle's inside faces away from it.
- Two M5 × 16 steel cap screws, dry, tightened to 3 N·m (about 3000 N each).
- A small mark or notch across the arm, 44 mm out from the block, to hang the weight at.

**Do**: grip the block in the vise with the arm level. Hang each weight for a minute, read it, take it off, and read again.

| Hung | Drop at the notch | Gap under the foot of the leg | After taking it off |
|---|---|---|---|
| 5.1 kg (50 N) | about 0.24 mm | | back to where it was |
| 10.2 kg (100 N) | about 0.48 mm | 0.034 mm | back to where it was |
| 20.4 kg (200 N) | about 0.95 mm | 0.072 mm | back to where it was |
| 26 kg (257 N) | about 1.2 mm | | it starts to stay bent |
| 39 kg (385 N) | more than in step | | clearly bent |

- The drop is of the bracket alone, held flat. The joint adds some, so expect a little more, not less.
- The gap is where the leg lifts off the block, at its lower edge.
- It should bend at the inside corner of the angle, not at the screws.

## Test 2: a loose pin (`pin.weave`)

**Make**
- A fork with two 8 mm cheeks, 44 mm apart, and a link 6 mm thick, all drilled 4.1 mm. Aluminium is fine.
- A plain **4 mm mild steel rod**, 64 mm long, that slides in by hand.

**First find out how strong your rod is.** Shop rod is sold as mild steel, but may be anything from 235 to 400 MPa.
Clamp a spare piece in the vise and hang weights 50 mm out from the jaws until it first stays bent:
strength in MPa = newtons × 50 / 6.28. (29.5 N, or 3 kg, means 235 MPa.) Do it three times.

**Do**: hold the fork by its back, hang the weights from the link centred between the cheeks. After each weight, pull the
pin and roll it on something flat, such as glass, to see whether it is still straight.

| Hung | The pin |
|---|---|
| 10.2 kg (100 N) | straight; 146 MPa beside the middle |
| 16 kg (161 N) for a 235 MPa rod | starts to stay bent |
| 27 kg (270 N) for a 235 MPa rod | clearly bent |

For another strength, multiply the last two rows by it over 235.

## Write down

For each piece and weight: the weight, drop, gap, what stayed after taking it off, and anything odd (a screw that turned, a
hole that is off). Also the thickness of the angle and the rod to 0.02 mm: a strip that is 3% thinner is 9% less stiff.

## What would count as wrong

- The drop off by more than 15%, once the real thickness is put in.
- A bracket that stays bent under 23 kg, or shows nothing at 39 kg.
- A pin that first stays bent more than 20% away from what your own rod's strength gives.
- Bending or breaking anywhere other than where it says.
