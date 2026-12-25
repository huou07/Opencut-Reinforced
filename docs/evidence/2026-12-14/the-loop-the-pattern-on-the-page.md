# Loop the pattern, from the browser

Date: 2026-12-14. Host: the Debian development host. Head: `bc74dfb1` plus the
uncommitted loop-the-pattern work. Project: `/home/huou07/or-demo/demo.orproj`
(5 s clip on `V1`).

The animation card now offers **Repeat to end** and **Ping-pong to end** beside
the presets: they tile the keyframes the clip already has until they reach the
clip's end. Measured on the page:

```
page: select the 5 s clip → ANIMATION card → "Fade in"
timeline.clips opacity  0/1 0 · 7/10 10000
"Repeat to end"  → revision +1
timeline.clips opacity  16 keyframes:
  0/1 0 · 7/10 10000 · 701/1000 0 · 1401/1000 10000 · … · 4901/1000 0 · 5/1 0
  timestamps strictly increasing, last on the clip's end
history.undo ×2 → no animation on the clip
/api/save        {"project_revision":32,"status":"saved"}
```

Two design points the run pins down. A repeated copy restarts on a different
value than the copy before it ended on, and the core refuses two keyframes on one
instant, so the restart is written 1 ms later (`0.7 → 0.701`); the seam is a real
cut, not an illegal duplicate. The copy the clip's end cuts mid-way holds its last
value to the end, so the motion stops where it reached instead of snapping back.

A touched-once pitfall: the page's animation card reads the animation from the
clip's own `settings.value.animation`, so a probe reads state with the same
`timeline.clips` query the page uses rather than a second source. A clip's first
page is enough here (one clip per track), and the page's own reader pages to the
end, which is why a limit of 200 must not be assumed to mean "everything".
