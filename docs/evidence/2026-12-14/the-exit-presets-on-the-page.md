# The exit presets written from the browser

Date: 2026-12-14. Host: the Debian development host. Head: `d1b576a0` plus the
uncommitted preset work this receipt ships with. Project: `/home/huou07/or-demo/demo.orproj`
(demo, 5 s clip on `V1`).

The inspector gained three exits beside its four entrances — Fade out, Zoom out,
Slide down — and each reads the clip's own length, so its last keyframe lands on
the clip's end instead of a fixed offset. The page is the same widget tree, so
the claim that matters is that a browser click writes those keyframes.

```
page: /  → select the 5 s clip on V1 → scroll the inspector to ANIMATION
aria-label "Fade out" at (1718, 667) → click
GET /api/session   revision 21 → 22
POST /api/save     {"project_revision":22,"status":"saved"}
demo.orproj        "opacity_basis_points": {"keyframes":[
                      {"at":{"numerator":43,"denominator":10},"value":10000,"easing":"linear"},
                      {"at":{"numerator":5,"denominator":1},"value":0,"easing":"ease_in"}]}
```

4.3 s and 5.0 s are the clip's last 0.7 s: the span the panel allows on any clip,
placed against the clip's end rather than its start. `history.undo` and a save
returned the demo to no animated clips (revision 23).

Limits. The animation section lives below the inspector's scroll; the probe had to
wheel the inspector column before the chips entered the semantics tree, so a
probe that only reads the first screen reports the section as missing. This host
had Simple mode on while probing, and Simple mode hides the inspector's advanced
sections by design; the run above is with it off (the preference was restored
afterwards). The page's own inspector never showed the keyframe chips in this
probe because the panel scrolled them out of reach after the click; the stored
file and the revision are the evidence, and the widget lane
(`test/widget_test.dart`, "an exit preset lands on the clip's own end") asserts the
chips themselves.
