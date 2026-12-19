# n-junk-phone-edit

## Problems

A reviewer found these problems:
- judge: The phone stands on a solid slot floor, so no charging plug can reach its bottom port: there is no recess under the phone, so it cannot charge while docked; The cable opening is a horizontal hole through the back wall at floor level and does not line up with where the plug goes into the phone; No check lines for the dock (plug fit, tipping); the build only confirms the phone does not overlap the t

## Answer

**1. What I assumed**

- **Solid floor, no recess under the phone.** I treated the 30 mm slot as a place to stand the phone and the cable hole as the charging provision. I wrote "the plug sits at the height where the cable hole is" without checking it. I never modelled the plug or the phone's port, so the claim rested on nothing. I did not seriously consider the alternative of a pocket under the phone with the cable coming up through the floor.
- **Cable opening misaligned.** I put the hole at z 40–50, which is the slot floor level. The phone's bottom port is on its bottom face, so the cable has to reach it from below. A horizontal hole at floor level cannot do that, because the phone sits on the floor. I saw the numbers but never tested the path.
- **No dock checks.** The system prompt told me to add `port` and `plugs_in` for charging. I skipped it. I told myself the phone was only a rough reference, and I was also trying to finish quickly. That was a shortcut, not a judgment call.

**2. Did I see it?**

No. The section view showed the hole opening into the slot above the floor, but I read it as "cable path exists". The digest said `tray touches phone over … z 40`. That is the phone resting on solid floor, and I should have read it as a warning. A `plugs_in(phone.usb)` check would have failed immediately and shown the problem.

**3. What was confusing or missing**

- The build output "0 errors, 0 warnings" reads like success. The reminder that fit is "not checked" is easy to skim past.
- The `h:` argument means different things depending on the face. `rounded_box(w, 36, h: h)` on a side face silently made a block of the wrong orientation. I only caught it from the extents.
- On a dock, `side(+y)` was rejected and the real face was `top`, the end away from where it was placed. The error said "did you mean `dock.side(+z)`?", which was the wrong suggestion for what I wanted.
- Fillets failed with "not built yet: the outline turns a sharp corner between curved side faces". It was unclear why adding a dock caused this.
- Nothing prompts you to model a phone's port when the request mentions charging.

**4. Single most helpful change**

When a design's request or description mentions charging, powering or plugging in, the build should require a modelled `port` on the held reference part. It should warn, like W0520, if no `plugs_in` check exists. Alternatively, a ready-made `std.phone` reference part with its bottom port would make the right workflow the easy one.
