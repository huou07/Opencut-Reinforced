# The window captured

Scope: whether the desktop editor running under Xvfb can be looked at and
driven, which the earlier missions had given up on after `X_GetImage` answered
`BadMatch`. Measured 2026-12-14 on display `:99` with the release bundle from
`219bd43d` and the Demo project open.

## It paints, and `xwd` reads it

`xwd -id 0x200003 -silent` dumps the 1280×720 window; the 32-bit BGRA payload
after the header, window name and colour map converts to a normal picture
(`desktop-window.png` beside this file) with the viewer, inspector text and the
timeline strip all present. So the window was never black — the `X_GetImage`
route is what fails. With `openbox` running, `xdotool windowactivate` succeeds
and pointer clicks change the frame: clicking the top bar's Export control at
`1240,48` dims the window and raises a centred sheet, whose centre brightness
rises from 21 to 63 while the edges drop — `desktop-export-sheet.png` is that
frame.

## What does not reach the app

Keyboard events sent with `xdotool key` (with or without `--window`) do not
reach the Flutter view here: `Escape` does not close the sheet and `Ctrl+E` does
not open it, while the same clicks do. Under a bare Xvfb with no window manager
the focus was `PointerRoot`; with `openbox` the window reports as active and
keyboard still does nothing, so synthetic key delivery is the gap, not the
window. Driving the desktop's shortcuts therefore still needs a real input
method; the *page* at `127.0.0.1:8737` remains the fully drivable surface
(`a-browser-that-edits.md`).
