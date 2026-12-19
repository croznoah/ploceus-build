# n-vibe-cat-stand

## Problems

A reviewer found these problems:
- judge: No cable path: phone's bottom edge sits on a solid ledge (probe confirms material under it), so it can't be charged on the stand despite the claim that the open sides let a cable pass; Mostly solid wedge, about 730 g of PETG: far too heavy and wasteful for a phone stand; About 78 mm between the ears excludes large phones and most phones in cases; Cat look is weak: a plain wedge with block ears, pa

## Answer

Candid answers, mostly about my own mistakes.

**1. What I assumed**

- **Cable path.** I assumed "open sides" meant a cable could get through. I never modelled a plug or a port, and the phone's bottom edge sits on a solid ledge. The lip and the wedge's front face leave no gap for a connector. I did not seriously consider a charging notch or a cutout under the phone.
- **Weight.** I went with a solid wedge because it was the quickest way to get a leaning surface. The digest said 877 g and I only half-fixed it. I cut one window and then wrote "still heavy" in my reply instead of fixing it. I knew it was wasteful and did not push further.
- **Width between ears.** I fixed the phone at 75 mm and put the ear inner edges at ±39. I chose that figure myself without checking it against real phones. I wrote "a wider one will not fit" in my reply, but that is a usability failure, not a feature.
- **Cat look.** I treated it as a silhouette problem, not as a requirement I had to turn into shapes first. I knew the head would be hidden behind the phone and went ahead anyway. I used block ears, a flat-sided body and no face.

**2. Did I see them?**

- **Cat look, weight, and ear width:** I saw all three in the renders and digest. I rationalised them instead of acting.
- **Cable path:** no. Nothing showed it. A `port` on a reference phone, which gives a W0545 reachability check, would have exposed it. I did not add one.

**3. Confusing or missing**

- The prompt tells me to model a phone's connectors as ports. It did not make clear that a stand with no ports means no cable check at all. The build said "checked: … whether it does its job" is *not* checked, which was honest but easy to skim past.
- The polygon-with-`through` error: "point 5 of the polygon is the words `through`". Cuts in polygon form take `depth:`, but the skill says "For `cut`, give `depth:` or use `through`". The `through` keyword has to come after `along`, not inside the point list, and that wasn't obvious.
- The skills do not say that `cut polygon … along +x` starts at the `at` point and runs only `depth` long. My first window was sealed, and the digest only said "1 sealed hollow".

**4. One change**

Have the build flag a stand or holder whose reference object has no connectors or ports modelled. Even better, give the phone-holder case a ready-made `std.phone` reference with a USB-C port. A per-part weight warning (for example, "solid bulk: 730 g, consider hollowing") would also have forced the weight fix I skipped.
