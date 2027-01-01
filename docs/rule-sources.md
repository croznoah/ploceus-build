# Where the rules for welds, screws, shaking and flat patterns come from

The numbers in `crates/ploceus-sim/src/welds.rs` (sections A and B), `damping` and `riding` in
`crates/ploceus-eval/src/studies.rs` (C) and `crates/ploceus-eval/src/making` (D), with the pages they were read
from. Collected in December 2026.

What was chosen where sources leave room:
- 3003 is judged as 3103, the nearest alloy Eurocode 9 lists. 6061 to 6082 are judged as MIG welded with 5356.
- 1018 is judged as S235, as welding undoes its cold drawing. 1045, 4140 and any steel stronger than 540 MPa are judged
  as S460: common filler is no stronger.
- A weld is taken as unlooked-after with low consequence (1.15 on its fatigue strength). The 1.25 of the static rules is in the answer.
- A steel weld under the same load each time stops tiring at five million times; aluminium is taken to go on.
- A butt weld counts as the class of one welded from one side: 36, or 71 when it is checked.
- Damping where no plastic was found: 2% for plastics and composites, 5% for rubber, 1% for the rest.
- The rides are ASTM D4169's high truck level, ISTA's air-ride truck, and NASA's qualification level for a launch.

How each value was read:
- **[R]** I read the document's own text or page image.
- **[W]** The page was opened, but the value came through the fetch tool's extraction (a small model). I did not see the raw page. Spot-check before relying on one.
- **[C]** My own calculation or conversion, not printed in the source.
- **nf** Not found on anything I could open.

Several sources are not the official publication: the EN 1993/1991 files are copies on third-party sites, AISC 360 was read only through lecture notes and articles (aisc.org refuses automated reading), and EN 1999-1-1 was read through a Ukrainian adoption (web text with OCR errors), a Gitter paper and a European Aluminium guide.

## A. Weld static strength

### A1. Steel, EN 1993-1-8:2005 [R]
https://www.phd.eng.br/wp-content/uploads/2015/12/en.1993.1.8.2005-1.pdf (printed page numbers)

| Rule | Value | Where |
|---|---|---|
| Throat a | height of the largest triangle inside fusion faces and weld surface; a >= 3 mm | 4.5.2(1)-(2) p.42 |
| Effective length | overall length - 2a (no reduction if full size to the ends) | 4.5.1(1) p.42 |
| Least effective length to carry load | max(30 mm, 6a) | 4.5.1(2) p.42 |
| Directional method | sqrt(s_perp^2 + 3(t_perp^2 + t_par^2)) <= fu/(bw*gM2) AND s_perp <= 0.9 fu/gM2; stress along the weld axis ignored; fu of the weaker part | 4.5.3.2(6) eq 4.1 p.43 |
| Simplified method | force per length <= a*fvw,d, fvw,d = (fu/sqrt3)/(bw*gM2) | 4.5.3.3 eq 4.2-4.4 p.44 |
| bw | S235 0.8; S275 0.85; S355 0.9; S420 1.0; S460 1.0 | Table 4.1 p.44 |
| gM2 | 1.25 recommended (National Annex may change it) | Table 2.1 note p.18 |
| Full-penetration butt | strength of the weaker part, if weld metal yield and tensile >= parent | 4.7.1 p.45 |
| Partial-penetration butt | as a deep-penetration fillet; throat <= penetration achieved | 4.7.2 p.45 |
| Plate across a thin box wall | works over 2.5 wall thicknesses past each side wall, less where the plate is the thicker; gives the effective width 10/(b/t) of table 7.13 (0.85 for a lug of 90 on a box of 100 x 4) | table 7.13 |
| Plate across the middle of a square tube's face | 10 / (b0/t0) x (t0/t1) of its width holds, taken where there is a side wall both ways and none under the plate | table 7.13 |
| Flange or free wall bent in its own plane | over a stretch that reaches its free end, `m + n^2 = 1` of what it takes all plastic; elastic where it tires | plastic bending of a rectangle |
| Wall of a tube pushed sideways by itself | what bends it at its foot counts, past 0.54 of its pull, which is how a tube held at its foot bends as it narrows (shell theory, Poisson's ratio 0.3); a fillet on its one side is bent open by it, 6 m / a2 | 4.12 |
| Round tube on a round tube, fillet | all of the length counts, all of the force as shear (no gain for being pulled across); 12 welds broken and 256 models: Tousignant and Packer, https://dalspace.library.dal.ca/handle/10222/80528 (abstract read) | - |
| Butt weld of a wall that leans | bent by the wall's own thickness, `6 m / t^2`, not by the slanted cut it fills, which is 1/cos larger each way (45 degrees: 0.61 for 0.59 by hand) | bending of a plate |
| Weld beside bolts | holds all that goes through the two: solved with the bolts and without, the worse counts, as nothing says they are preloaded so as not to slip | 2.4 (3), 3.9.3 (from memory, not looked up) |
| Load at the end of a long bar | the stretch there holds `1 + 6 e/l` times its mean, at most 4; plastic hinge by hand 47 mm, here 40 (bar 40 high, load on its last 30) | own [C] |
| T-butt with fillets on top | counts as full penetration if total throat >= t and unwelded gap <= min(t/5, 3 mm) | 4.7.3 p.45 |

### A2. Stainless, EN 1993-1-4:2006 [R]
https://www.phd.eng.br/wp-content/uploads/2015/12/en.1993.1.4.2006.pdf
- bw = 1.0 for all nominal strength classes unless tests justify lower: 6.3(1), pdf p.25.
- gM0 = 1.1, gM1 = 1.1, gM2 = 1.25 (recommended): 5.1 note.

### A3. AISC 360 (secondary sources)
Sources:
- (a) CVEN 446 Module 15, Design of Welds (reproduces the 14th ed. tables), http://beasonbrackin.com/civil/steel/content/CVEN%20446%20Module%2015.pdf [R]
- (b) Mustansiriyah Univ. Lecture 24, https://uomustansiriyah.edu.iq/media/lectures/5/5_2020_07_06!09_44_32_PM.pdf pp.8-9 [R]
- (c) Steel Tube Institute, https://steeltubeinstitute.org/wp-content/uploads/2020/09/HSS_Article_DesignFilletWelds_RectangularHSS_0615_060120.pdf [R]
- (d) https://calcsteel.com/blog/fillet-weld-strength [W]

| Rule | Value | Source |
|---|---|---|
| Fillet weld metal | 0.60 F_EXX; phi = 0.75, Omega = 2.00 | Table J2.5, (a) pdf p.2 |
| E70 | 0.60 x 70 = 42 ksi on a throat of 0.707 x leg | (b) |
| Full-penetration groove | base metal controls | Table J2.5, (a) pdf p.2 |
| Partial-pen groove, tension normal | weld 0.60 F_EXX with phi 0.80, Omega 1.88; base Fu with phi 0.75, Omega 2.00 | Table J2.5, (a) pdf p.2 |
| Directional increase | x (1.00 + 0.50 sin^1.5 theta); theta 0 = along the weld, 90 = across; factor 1.00/1.18/1.30/1.40/1.50 at 0/30/45/60/90 deg | J2.4(a) eq J2-5, (c); factors (d) |
| Largest leg along an edge | t < 1/4 in: t; t >= 1/4 in: t - 1/16 in (metric: t >= 6 mm: t - 2 mm) | (a) p.7; metric (d) |
| Least length | 4 x leg, else effective leg = length/4 | (a) p.9, (b) |
| Intermittent | each piece >= max(4 x leg, 1.5 in) | (b) |
| Longest at full effective length | length/leg <= 100 | (b) |

Least fillet leg, Table J2.4, by the **thinner** part joined, single pass, (a) p.8:

| Thinner part | Least leg |
|---|---|
| to 1/4 in (6 mm) | 1/8 in (3 mm) |
| over 1/4 to 1/2 in (6-13) | 3/16 in (5) |
| over 1/2 to 3/4 in (13-19) | 1/4 in (6) |
| over 3/4 in (19) | 5/16 in (8) |

### A4. Aluminium

**Softened zone (HAZ), N/mm2.** fo/fu parent; fo/fu in HAZ; rho_o/rho_u.
- G = Gitter, Selection of structural alloys, https://www.is-argebau.de/Dokumente/42310430.pdf, Table A.1 p.18 (sheet), A.3 p.20 (extrusion) [R]
- D = Ukrainian adoption of EN 1999-1-1, Table 3.2a https://dnaop.com/html/60238_6.html, Table 3.2b https://dnaop.com/html/60238_7.html [W, OCR]

| Alloy, form | Parent | HAZ | rho_o / rho_u | Src |
|---|---|---|---|---|
| 6061-T6/T651 sheet <=12.5 mm | 240/290 | 115/175 | 0.48/0.60 | D |
| 6061-T6 extr. <=20 | 240/260 | 115/175 | 0.48/0.67 | D |
| 6061-T4 extr. | 110/180 | 95/150 | 0.86/0.83 | D |
| 6082-T6/T651 sheet <=6 | 260/310 | 125/185 | 0.48/0.60 | G |
| 6082-T6/T651 sheet 6-12.5 | 255/300 | 125/185 | 0.49/0.62 | G |
| 6082-T6 extr. <=5 | 250/290 | 125/185 | 0.50/0.64 | G |
| 6082-T6 extr. 5-15 | 260/310 | 125/185 | 0.48/0.60 | G |
| 6063-T5 extr. <=3 | 130/175 | 60/100 | 0.46/0.57 | D |
| 6063-T5 extr. 3-25 | 110/160 | 60/100 | 0.55/0.63 | D |
| 6063-T6 extr. <=25 | 160/195 | 65/110 | 0.41/0.56 | D |
| 6060-T6 extr. | 140/170 | 60/100 | 0.43/0.59 | G |
| 5052 H12 / H22, H32 | 160 / 130, fu 210 | 80/170 | 0.50 / 0.62; 0.81 | D |
| 5052 H14 / H24, H34 | 180 / 150, fu 230 | 80/170 | 0.44 / 0.53; 0.74 | D |
| 5083 O, H111 extr. | 110/270 | same | 1/1 | G |
| 5083 H12 / H22, H32 | 250 / 215, fu 305 | 155/275 | 0.62 / 0.72; 0.90 | D |
| 5754 H14 / H24, H34 | 190 / 160, fu 240 | 100/190 | 0.53 / 0.63; 0.79 | D |
| 3103 H14 / H24 | 120 / 110, fu 140 | 44/90 | 0.37 / 0.40; 0.64 | D |
| 7020-T6 extr. <=15 | 290/350 | 205/280 | 0.71/0.80 | D |
| 3003 | nf (not listed; 3103 is the nearest listed) | | | |
| 7075, 2024 | nf: not listed in EN 1999-1-1 | | | G p.11 |

- Values are for MIG, t <= 15 mm. TIG: same up to 6 mm for 3xxx/5xxx; x0.8 for 6xxx/7xxx. Thicker: a further x0.8 (6xxx/7xxx) or x0.9 (3xxx/5xxx). Temper O: no reduction. (G Table A.1 footnote 2)
- US check value, welded 6061-T6: Ftu 24 ksi; Fty 15 ksi (t < 0.375 in with 4043/5554/5654, or any t with 5183/5356/5556), 11 ksi (t > 0.375 in with 4043/5554/5654). ADM 2015 Errata 9 pp.VI-61/62, https://www.aluminum.org/sites/default/files/2021-10/ADM2015Errata%239.pdf [R]

**HAZ width b_haz**, each way from the weld, EN 1999-1-1 6.1.6.3, https://dnaop.com/html/60238_14.html [W]

| t, mm | MIG | TIG |
|---|---|---|
| 0-6 | 20 mm | 30 mm |
| 6-12 | 30 mm | nf |
| 12-25 | 35 mm | nf |
| over 25 | 40 mm | nf |

- For interpass <= 60 C, 6xxx, 7xxx and work-hardened 5xxx, in-line butts and T fillets. Hotter (60-120 C) widens it by a factor: formula nf. If the number of heat paths n is not 3: x 3/n.
- The 30 mm at t = 10 mm agrees with the worked example in the European Aluminium guide p.60 [R].
- US practice: 1 in; Lincoln guide p.16 says 1 in is not uncommon in thin material [R].

**Weld metal strength fw, N/mm2**, EN 1999-1-1 Table 8.8, https://dnaop.com/html/60238_31.html [W]; 6082 and 6005A with 5356 confirmed [R] in the European Aluminium guide pp.61, 68

| Filler | 3103 | 5052 | 5083 | 5454 | 6060 | 6005A | 6061 | 6082 | 7020 |
|---|---|---|---|---|---|---|---|---|---|
| 5356 | - | 170 | 240 | 220 | 160 | 180 | 190 | 210 | 260 |
| 4043A | 95 | - | - | - | 150 | 160 | 170 | 190 | 210 |

- Notes: 6063 and 5005 use the 6060 column; 5754 uses 5454; 3004 uses 6082. Fillers 5056A/5556A/5183 count as 5356; 4047A/3103 count as 4043A. Two different alloys: take the lower.
- gMw = 1.25, Table 8.1, https://dnaop.com/html/60238_26.html [W].

**Formulas**, European Aluminium, Introduction to Eurocode 9 with worked examples, pp.47-48 [R], https://european-aluminium.eu/wp-content/uploads/2022/08/design-of-aluminium-structure-introduction-to-eurocode-9-with-worked-examples-1.pdf
- Butt: s_perp <= fw/gMw; t <= 0.6 fw/gMw; together sqrt(s_perp^2 + 3t^2) <= fw/gMw.
- Fillet: sqrt(s_perp^2 + 3(t_perp^2 + t_par^2)) <= fw/gMw, eq 8.33 [W, https://sdcverifier.com/benchmarks/eurocode-9-welds-verified-benchmark-hand-calcs-vs-sdc-verifier/].
- Fillet length >= 8a; <= 100a at full effect when the stress along it is uneven. The HAZ must be checked separately, at the fusion boundary and at the toe section.

**Arc weldability**, Lincoln Electric Aluminum GMAW Welding Guide [R], https://ch-delivery.lincolnelectric.com/api/public/content/3353e67959b74173b336498aface1f3f?v=d5d4eabf
- 2xxx: many not arc weldable; exceptions 2219, 2014, 2519, 2008, 2036 (p.18). 2024 is not among the exceptions.
- 7xxx: most not arc weldable; exceptions 7005, 7003, 7039 (p.21). 7075 is not among the exceptions.
- The guide does not name 2024 or 7075 outright.
- 6xxx: always with filler (4043 or 5356), else they almost always crack. 3xxx: 4043 or 5356. 5052: 5356 (or 4043). 5083: 5183/5556.

### A5. Other metals

| Metal | Rule | Source |
|---|---|---|
| 4140 | preheat 200-250 C to 13 mm; 250-300 to 25 mm; 300-315 above; CE 0.75-0.85 | https://materialwelding.com/how-to-weld-aisi-4140-steel/ [W] (a blog, weak source) |
| 1045 | preheat 150-250 C; CE about 0.6 | same [W] |
| C-Mn steel | CE(IIW) < 0.4: not susceptible to hydrogen cracking with low-hydrogen processes | https://www.twi-global.com/technical-knowledge/faqs/faq-what-precautions-do-i-need-to-take-to-avoid-hydrogen-cracking-when-welding-c-mn-steels [W] |
| Tool steel (Uddeholm Arne only) | preheat 225 +/-25 C; interpass at most 150 C above preheat; cool 20-40 C/h for 2 h; then temper or anneal | https://uddeholm.com/app/uploads/sites/239/2024/06/Uddeholm-Arne-Welding-recommendations-.pdf [R]; H13, A2, D2 nf |
| Cast iron | arc preheat: grey pearlitic 300-330 C, grey ferritic 300, ductile ferritic RT-150, ductile pearlitic 200-330; white iron normally unweldable | TWI Job Knowledge 25, https://www.twi-global.com/technical-knowledge/job-knowledge/weldability-of-materials-cast-irons-025 [W] |
| C360 brass | arc, oxyacetylene, spot and seam not suggested; braze or solder | https://www.azom.com/article.aspx?ArticleID=6391 [W] |
| Galvanised | remove zinc 1-4 in (25-100 mm) each side, both faces; ventilate | AGA, https://galvanizeit.org/uploads/publications/Welding_and_Hot-Dip_Galvanizing.pdf [R] |

## B. Weld fatigue

### B1. Steel, EN 1993-1-9:2005 [R]
https://www.phd.eng.br/wp-content/uploads/2015/12/en.1993.1.9.2005-1.pdf (printed pages)

- Curve (7.1, pp.14-15): dS^3 N = dSc^3 x 2e6 to 5e6 cycles. Constant-amplitude limit dSd = 0.737 dSc at 5e6. Varying loads: slope 5 from 5e6 to 1e8. Cut-off dSl = 0.549 dSd at 1e8 (= 0.405 dSc [C]).
- Shear: slope 5 to 1e8, cut-off 0.457 dTc.
- gMf (Table 3.1 p.11): damage tolerant 1.00 / 1.15; safe life 1.15 / 1.35 (low / high consequence).

| Detail | Category at 2e6, N/mm2 | Table |
|---|---|---|
| Transverse butt, ground flush, NDT | 112 | 8.3 p.22 |
| same, cap <= 10 % of width, flat position, NDT | 90 | 8.3 |
| same, cap <= 20 %, NDT | 80 | 8.3 |
| Butt from one side, no backing: penetration **not** checked | 36 | 8.3 p.23 |
| Butt from one side, full penetration checked by NDT | 71 | 8.3 p.23 |
| Butt on a backing strip: its fillets end >= 10 mm from the plate edge / nearer, or poor fit | 71 / 50 | 8.3 p.23 |
| Butt between different thicknesses, no taper, centrelines aligned | 71 | 8.3 p.23 |
| Thickness effect, transverse butt, t > 25 mm | x (25/t)^0.2 | 8.3 |
| Longitudinal: automatic no stops / with stops / manual / intermittent | 125 / 112 / 100 / 80 | 8.2 p.21 |
| Transverse attachment, toe (not load-carrying) | 80 (l <= 50 mm), 71 (50-80) | 8.4 p.24 |
| Longitudinal attachment by length | 80 (<= 50), 71 (<= 80), 63 (<= 100), 56 (> 100) | 8.4 p.24 |
| Gusset welded to the edge of a plate or flange, no round at its end | 40 | 8.4 p.24 |
| Load-carrying cruciform/tee, toe | 80 (< 50), 71 (50-80), 63 (80-100), 56 (100-120); past 120: 56 for plates up to 20 thick, 50 (to 200 long, or to 30 thick), 45 (to 300 long, or to 50 thick), 40 | 8.5 p.25 |
| Load-carrying fillet or partial-pen **root**, stress on throat | 36; shear along the weld 80, m = 5 | 8.5 p.25 |
| Fillet lap joint, overlapping plates | 45 | 8.5 p.25 |

Without NDT the plate butt category that applies is 36 (one side). Two-sided plate butts are only listed with NDT. Rolled sections welded both sides, no cope hole: 63, no NDT stated (p.22).

### B2. Aluminium [R]
Al Zamzami & Susmel, Int. J. Fatigue 101 (2017), Table 7 (pdf p.40), https://eprints.whiterose.ac.uk/id/eprint/106901/1/Al_Fatigue_Review_Paper.pdf

| Detail | EN 1999-1-3 | slope | IIW FAT (slope 3) |
|---|---|---|---|
| Butt, ground | 55 | 4.5 | 45 |
| Butt, as welded | 36 | 4.3 | 36 |
| Fillet toe, not load-carrying | 23 | 3.4 | 36 |
| Full-penetration cruciform | 36 | 3.4 | 32 |
| Load-carrying fillet cruciform/T | 25 | 3.4 | 36 |

Aluminium fillet root on throat stress, and longitudinal welds: nf.

## C. Forced vibration

### C1. Damping ratio zeta, % of critical (Q = 1/(2 zeta); loss factor eta = 2 zeta)

| Construction or material | zeta % | Source |
|---|---|---|
| Machined, solid or welded assembly | 1-2 | NASA SP-8050 quoted in Irvine p.2, http://www.vibrationdata.com/tutorials_alt/damping_aerospace.pdf [R] |
| Riveted or bolted | 3-10 | same |
| Laminated plastic (phenolic) | 4-10 | same |
| Vibration-isolated components | 10-20 | same |
| Circuit boards, avionics | 1.7-5.6 (Q 9-29) | same p.1 |
| Steel frame, same shape: welded / bolted | 1.5 / 3.9 average (1.2-2.2 / 2.2-5.3) | Irvine p.7, http://www.vibrationdata.com/tutorials_alt/bolted_joint_damping.pdf [R] |
| Welded steel or friction-bolted, strong shaking | 3-4 | NUREG/CR-6919 pp.4-5 (proposed values), http://www.vibrationdata.com/tutorials_alt/seismic_damping.pdf [R] |
| Bearing-bolted steel, strong shaking | 5-7 | same |
| Metals, material only | < 1 | Irvine Table 3 p.3, http://www.vibrationdata.com/tutorials_alt/damping.pdf [R] |
| Continuous metal structure / with joints | 2-4 / 3-7 | same |
| Rubber | about 5 | same |
| Natural rubber / neoprene / silicone / butyl | 5 / 25 / 30 / 75 [C from loss factor 0.1 / 0.5 / 0.6 / 1.5] | NPTEL Table 14.1, https://archive.nptel.ac.in/content/storage2/courses/112104040/lecture14/14_1a.htm [W] |
| Acrylic | 1-2 [C from eta 0.02-0.04] | Irvine Table 7 p.5 [R] |
| Oak / fir / plywood | 0.5 / 0.4 / 0.65 [C from eta] | same |
| Low-amplitude wind: steel bridge/tower welded / HSFG bolts / ordinary bolts; aluminium bridge; timber | 0.32 / 0.48 / 0.80; 0.32; 0.95-1.9 [C from log decrement 0.02 / 0.03 / 0.05; 0.02; 0.06-0.12] | EN 1991-1-4 Table F.2 p.145, https://structuraldynamics.ulb.be/DOS/en.1991.1.4.2005.pdf [R] |

ABS, nylon, polycarbonate, PLA, PETG: nf.

### C2. Miles' equation
- grms = sqrt((pi/2) fn Q PSD(fn)). Design load = 3 x grms.
- MSFC-STD-3676B eq 4 and 6, pp.42-43, https://standards.nasa.gov/sites/default/files/standards/MSFC/B/0/msfc-std-3676b.pdf [R]. Q = 10 often assumed for avionics components; Q = 25 (2 % damping) for panels without test data. Cycle shares for fatigue: 0.39 at 1 sigma, 0.47 at 2, 0.14 at 3.
- Limits, FEMCI Book pp.64-66, https://etd.gsfc.nasa.gov/wp-content/uploads/2025/04/FEMCI-The-Book.pdf [R]: single degree of freedom, flat input near fn; may under-predict for a shaped input; not to be run backwards.

### C3. Random test levels, g2/Hz
"Checked" = I integrated the listed points and got the stated grms.

**NASA GSFC-STD-7000B (GEVS)** Table 2.4-3 p.2.4-19 [R, checked], https://standards.nasa.gov/sites/default/files/standards/GSFC/B/0/gsfc-std-7000b_signature_cycle_04_28_2021_fixed_links.pdf

| Hz | Qualification | Acceptance | Minimum workmanship (Table 2.4-4) |
|---|---|---|---|
| 20 | 0.026 | 0.013 | 0.01 |
| 50-800 | 0.16 | 0.08 | 0.04 (80-500 Hz) |
| 2000 | 0.026 | 0.013 | 0.01 |
| grms | 14.1 | 10.0 | 6.8 |

Straight lines on log-log between points. Up to 22.7 kg; heavier: plateau x 22.7/W.

**ASTM D4169 truck** (2016), Lansmont rationale Table 2 p.6 [R, checked], http://www.lansmont.com/sites/default/files/wp-content/uploads/2016/06/ASTM-D4169-Truck-Profile-Update-Rationale-Rev.-3-9-22-16.pdf

| Hz | High | Medium | Low |
|---|---|---|---|
| 1 | 0.00072 | 0.00072 | 0.0004 |
| 3, 4 | 0.030 | 0.018 | 0.010 |
| 6, 12 | 0.0012 | 0.00072 | 0.00040 |
| 16, 25 | 0.0060 | 0.0036 | 0.0020 |
| 30 | 0.0012 | 0.00072 | 0.00040 |
| 40, 80 | 0.0060 | 0.0036 | 0.0020 |
| 100 | 0.00060 | 0.00036 | 0.00020 |
| 200 | 0.000030 | 0.000018 | 0.000010 |
| grms | 0.70 | 0.54 | 0.40 |
| minutes | 5 | 15 | 40 |

**ISTA 2C/3H air-ride truck** [R, checked], https://ista.org/docs/2011-2C3H_AirRideVibration.pdf: 1 Hz 0.0009; 2 Hz 0.009; 3 Hz 0.0072; 5 and 10 Hz 0.00036; 15 Hz 0.0018; 50 Hz 0.00108; 100 Hz 0.00018; 0.304 grms.

**MIL-STD-810D basic transportation**, NTS test report PR075783-02, https://www.eac.gov/sites/default/files/voting_system/files/TR-PR075783-02_Environmental_Testing_Report.pdf. The grms and 30 min per axis are printed [R]. **The points below are my readings off the plotted demand curves (pp.32-34), not printed numbers.** They integrate to the printed grms, but the standard itself was not read.

| Axis | Points read off the chart, Hz: g2/Hz | grms printed / from my points |
|---|---|---|
| Vertical | 10-40: 0.015; 500: 0.00015 | 1.04 / 1.04 |
| Transverse | 10: 0.00013; 20-30: 0.00065; 78: 0.00002; 79-120: 0.00019; 500: 0.00001 | 0.204 / 0.204 |
| Longitudinal | 10-20: 0.0065; 120: 0.0002; 121-200: 0.003; 240: 0.0015; 340: 0.00003; 500: 0.00015 | 0.741 / 0.740 |

### C4. Sine
- IEC 60068-2-6:2007 4.1.6 p.12: sweep 1 octave/min +/-10 % [R, free sample], https://cdn.standards.iteh.ai/samples/12766/f934b36191724c11afab910c07fc347a/IEC-60068-2-6-2007.pdf. **Amplitude levels nf**: the sample stops before clause 5.1.
- GEVS 2.4.3.1 (pdf pp.73-74): 4 octaves/min; qualification = 1.25 x flight limit; Q 10-20 assumed without test data. It says general sine levels cannot be given and must be set per mission.
- MIL-STD-810 sine levels: nf. So sine amplitude should be the user's input, not a preset.

## D. Flat patterns

### D1. Formulas
SendCutSend, https://sendcutsend.com/blog/guide-to-calculating-bend-allowance-and-bend-deduction/ [W], A = bend angle from flat:
- BA = A (pi/180)(R + K T)
- BD = 2 (R + T) tan(A/2) - BA; flat length = sum of outside lengths - BD

DIN 6935 as given in "Blech biegen" pp.2-3 [R; the standard itself was not read], https://ww3.cad.de/foren/ubb/uploads/Lenzcad/Blechbiegen.pdf:
- k = 0.65 + 0.5 log10(r/t); K (US) = k/2
- Opening angle b, flat length = a + b_leg - v
  - 90 to 165 deg: v = 2(r+t) tan((180-b)/2) - pi (180-b)/180 (r + t k/2)
  - 15 to 90 deg: v = 2(r+t) - pi (180-b)/180 (r + t k/2)
  - over 165 deg: v = about 0
- The limit r/t <= 5 with k = 1 above it: nf in this document. The formula itself reaches k = 1 at r/t = 5.01 [C].

### D2. SendCutSend values at 90 deg, inches [W]
https://sendcutsend.com/bending-calculator/ . t: K / bend deduction / inside radius / least flange

| 5052 | Mild steel | 304 |
|---|---|---|
| .040: .45/.062/.024/.286 | .030: .38/.0610/.045/.286 | .030: .36/.0785/.080/.294 |
| .063: .42/.096/.035/.303 | .048: .38/.0860/.045/.298 | .048: .36/.1045/.080/.307 |
| .080: .48/.116/.038/.313 | .059: .40/.1080/.063/.309 | .060: .34/.1185/.070/.314 |
| .090: .37/.142/.032/.326 | .074: .40/.1290/.063/.320 | .074: .36/.1370/.075/.324 |
| .100: .40/.191/.125/.463 | .104: .34/.1815/.063/.459 | .100: .36/.2230/.187/.732 |
| .125: .44/.216/.125/.476 | .119: .38/.1955/.063/.466 | .125: .38/.2400/.150/.740 |
| .187: .43/.356/.250/.798 | .135: .32/.2440/.100/.742 | .187: .35/.3285/.130/.784 |
| .250: .42/.442/.250/1.371 | .187: .36/.3225/.125/.781 | .250: .34/.4620/.225/1.381 |
| | .250: .36/.4215/.150/1.361 | |

Least flange is listed in the page's column "Min Formed Flange @ 90". K / deduction / radius for the rest:
- 4130: .050 .38/.0945/.050; .063 .41/.1065/.050; .125 .43/.2050/.090; .190 .37/.3240/.125; .250 .36/.4335/.170
- Brass: .040 .38/.074/.040; .063 .38/.105/.040; .125 .36/.205/.060; .187 .38/.324/.095; .250 .38/.424/.130
- Copper: .040 .34/.081/.052; .063 .36/.099/.024; .125 .34/.205/.050; .187 .36/.320/.118; .250 .33/.430/.140
- Galvanised: .030 .38/.0610/.045; .048 .38/.0860/.045; .059 .36/.1120/.063; .074 .40/.1290/.063
- Polycarbonate: .118 .33/.1950/.040; .177 .33/.2960/.085; .220 .33/.3670/.100
- Titanium Gr 2: .040 .38/.0790/.045

Checks [C] on 5052, mild steel, 304, 4130, brass and copper (40 rows):
- K and radius put through the BD formula reproduce the listed deduction within 2 % on 36 rows. The four that do not: brass .187 (-6.4 %), brass .250 (-4.1 %), 5052 .063 (+3.6 %), 4130 .050 (-3.1 %). The listed deduction, not K, is the number to use there.
- The DIN formula gives deductions 15 to 26 % too large on 5052 of .040 to .090 in, where r/t is 0.36 to 0.60, and between 6 % too small (304) and 16 % too large elsewhere. Use a shop's table when there is one.

### D3. Rule-of-thumb K
Xometry Table 1, https://www.xometry.com/resources/sheet/how-to-avoid-an-out-of-spec-angle-bend-in-sheet-metal/ [W]; soft aluminium / medium aluminium / hard steel

| Inside radius | Air bending | Bottoming | Coining |
|---|---|---|---|
| 0 to t | .33/.38/.40 | .42/.44/.46 | .38/.41/.44 |
| t to 3t | .40/.43/.45 | .46/.47/.48 | .44/.46/.47 |
| over 3t | .50 | .50 | .50 |

Protolabs: K 0.33 air, 0.42 bottoming for r < t, 0.5 at most; standard radius 0.030 in. https://www.protolabs.com/resources/design-tips/the-basics-of-bend-radii-in-sheet-metal/ [W]

### D4. Bend relief and features
| Rule | Value | Source |
|---|---|---|
| Relief width | >= t/2 | https://sendcutsend.com/faq/what-are-your-bend-relief-requirements/ [W]; Ponoko the same |
| Relief depth from bend line | >= t + r + 0.02 in (0.5 mm) | same |
| Corner gap between flanges | >= 0.015 in (0.4 mm) SendCutSend; 0.020 in Ponoko | same |
| Relief notch | 0.030 in wide | Protolabs, as above |
| Hole to bend | >= half the die width from the bend line (SendCutSend); >= 4t (Protolabs) | https://sendcutsend.com/guidelines/bending/ [W] |
| Die width, 5052 / mild / 304 | .472 in to about .09 in; .630, .984, 1.575 thicker (by row) | bending calculator [W] |
| Least flange, Ponoko | max(0.5 in, 4t) | https://help.ponoko.com/en/articles/5471244-how-to-design-for-metal-bending [W] |
| Channel base : flange | >= 2:1 metal, 3:1 polycarbonate | https://sendcutsend.com/wp-content/uploads/2025/11/5.8.pdf p.11 [R] |
| Largest bend | 130 deg; tolerance +/-1 deg to 24 in, +/-2 beyond | https://sendcutsend.com/guidelines/bending/ [W] |

Protocase least bend/radius, in (folder, p.3) [R], https://www.protocase.com/resources/Protocase-Bend-Radii-Bend-Sizes.pdf: CRS .036 .18/.04, .048 .265/.05, .060 .33/.05, .075 .415/.07; 304 .050 .25/.045, .063 .285/.05, .078 .351/.078; 5052 .040 .18/.04, .051 .255/.04, .064 .32/.04. K factors and deductions: nf.

### D5. DXF conventions
| Shop | Bend lines in the DXF | Layers | Units, scale |
|---|---|---|---|
| SendCutSend | One line at each bend centre. Dashed for DXF/DWG, never the Hidden line type or a hidden layer. Cut lines continuous. Angle and direction are chosen on the site. | Its pages disagree: checklist "all objects on the same layer"; Rhino guide two layers "Cut" and "Bend"; SolidWorks guide a layer named BEND | 1:1, inch or mm |
| Xometry | None: DXF is for flat cutting only; send STEP for a bent part | Merged into one, so no notes or title block | mm or inch; if unclear, longest side > 48.5 = mm, < 1 = inch |
| Ponoko | By colour (its example: cut blue and red, bend green), or send STEP | No named layers | nf |
| Protolabs | No flat DXF needed | - | - |
| Protocase | nf | nf | nf |

Sources [W]: https://sendcutsend.com/faq/why-arent-my-bend-lines-showing-up ; https://sendcutsend.com/guidelines/bending/ ; https://sendcutsend.com/blog/prepare-l-bracket-rhino3d/ ; https://sendcutsend.com/blog/how-to-map-bend-lines-into-layers-and-linetypes-in-solidworks/ ; https://sendcutsend.com/blog/preflighting-bent-sheet-metal-parts-in-qcad/ ; https://www.xometry.com/resources/sheet/preparing-dxf-files ; Ponoko and Protolabs as above.

A file that fits all of SendCutSend's pages (my inference): cut lines continuous on layer "Cut"; bend centre lines dashed on layer "Bend"; both visible, distinct colours, 1:1, no notes.

## E. Under pins, screw heads and threads
| Rule | Value | Where |
|---|---|---|
| Pin in its hole | pressure <= 2.5 fy, push over d t <= 0.6 fy | EN 1993-1-8, 3.13.2 and table 3.10 |
| Metal under a head or nut | mean pressure over a quarter of the ring <= 1.1 fy; the limits there are S235 490 MPa, S355 760, EN AW-7075 540, EN AW-6082 360, and 70% of those where nothing may be dented | VDI 2230:2015 table A9, as read in Bossard's design guide, 01-2025, p. 53 (secondary source) |
| Thread in metal | the teeth by what pulls them out; half a pitch behind them only what pulls counts, as the first turn gives until the others take their share | VDI 2230 has all turns at it at once; the half pitch is own |

## Not found
AISC 360 and DIN 6935 at first hand; b_haz for TIG over 6 mm; 3003 HAZ values; two-sided plate butt category without NDT; aluminium fillet-root and longitudinal classes; damping of ABS, nylon, PC, PLA; IEC 60068-2-6 and MIL-STD-810 sine levels; MIL-STD-810 PSD tables as printed; preheat for H13, A2, D2; Machinery's Handbook tables; Protocase K and DXF rules.
