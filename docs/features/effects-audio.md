# Feature — Visual Settings, Effects, Colour and Audio Controls

Last reviewed: 2026-12-19

Scope: per-clip visual and audio parameters, the closed effect/transition set, and
the colour assumptions behind preview and export.

## Visual settings

Bounded fixed-point transform (position, scale, rotation, anchor), crop and
opacity, stored exactly in the project and applied in the wgpu layer pipeline.
GPU uniforms and textures stay runtime-only. The inspector edits these in human
units (%, °, px, dB, s) while retaining exact project values.

## Keyframes

Transform channels (position, scale, rotation) and opacity can be keyframed per
clip. A keyframe stores an offset from the clip start, an exact integer value in
the same fixed-point unit as the static field, and one of seven easings: linear,
cubic ease in, ease out and ease in-out, Overshoot (a spring-like pass beyond
the target), Bounce (four decaying hops that still land exactly on it) and
Constant (a step: the earlier value holds until the next keyframe, then jumps to
it).
Interpolated values may pass the target on Overshoot; opacity and scale are
clamped at render time. Before the first and after the last
keyframe the track holds the nearest value, and a channel with no keyframes keeps
the static field, so a project written before animation opens unchanged.

Keyframes are sampled in the shared frame loop from clip-relative time, so
preview and export animate identically and a seek lands on the same value. The
inspector adds a keyframe at the playhead from the values currently in the
fields; each chip can be edited in time, value and easing, or removed. The
project file omits an empty animation, and validation rejects unsorted
keyframes, offsets past the clip end, more than 64 keyframes per channel, and
values outside the clip limits.

Eight motion presets write ordinary keyframes through the same command. The
entrances are Fade in (opacity), Slide up (position), Zoom in (scale) and Pop (a
short scale bump); the exits beside them are Fade out, Zoom out and Slide down,
and each exit reads the clip's own length so its last keyframe lands on the
clip's end however long the clip is (a 0.4 s fade on a 12 s clip leaves 11.6 s
untouched). Pulse loop is neither an entrance nor an exit: it repeats a short
scale beat across the clip, splitting the clip into whole cycles so the last beat
lands on its end, and it drops to a coarser cycle rather than exceed the 64
keyframes a channel allows (a ten-minute clip keeps 31 beats). Beside the presets, **Repeat to end** and **Ping-pong to end** tile the
keyframes a clip already has until they reach its end: the repeat restarts the
pattern at each copy's end, and the ping-pong plays it backwards between copies
so two copies meet on one value. A repeated copy's restart cannot share an
instant with the previous copy's last keyframe, so it starts a millisecond later
rather than write an illegal duplicate; a copy cut by the clip's end holds its
last value to the end, and a pattern that would need more than 64 keyframes is
refused with a line under the buttons instead of being truncated.
A preset replaces the keyframes on the channels it animates and
leaves the rest alone, so it is a starting point that the chips can then be
edited or cleared; the project file stores keyframes, never a preset name. Applying a preset is one
undoable command, so a single undo removes the keyframes it wrote. Copy and Paste in the
same header move the channels that have keyframes onto another clip without
touching that clip's static fields. A clip with any keyframe shows a diamond in
the top-left corner of its timeline block, so an animated clip is visible
without selecting it, and its accessibility label says "animated".

Copy animation and Paste animation carry a clip's keyframes to another clip.
Paste replaces only the channels the copied animation has, so a slide can be
reused on a clip that already fades; the clipboard lives in the process and is
never written to the project file.

Each keyframed channel also draws a draggable graph beneath its chips. Pressing
a handle grabs it and dragging moves both time and value; pressing empty space
adds a point there, except at an instant that already has one, where it selects
the existing point. The curve is sampled with the engine's own easing functions,
so the drawn line and the rendered picture agree, and the selected point exposes
the seven easing chips and a Remove point action. The chips stay above the graph
so the compact panel still reaches every keyframe without scrolling.
Effect-parameter keyframes remain deferred.

A clip can also be retimed as a stepped speed ramp from the inspector's **Speed
ramp…** dialog beside Playback speed. The clip is split into four equal pieces,
each piece gets the rate its place on the ramp asks for (snapped to quarter
steps between 1/16× and 16×), and the pieces are moved back into one contiguous
run while staying ordinary editable clips. Every step is an ordinary command and
preview and export play the result through the existing per-clip rate path.

Stagger applies one of the entrances across a multi-clip selection, each clip
starting a little later than the one before, so a row of titles enters as a
cascade instead of together. The timeline's selection toolbar and the `A` key
open the same dialog (preset and 0–0.5 s offset); the action writes each clip as
one ordinary animation command, so every clip stays editable in the inspector
and one undo removes that clip's keyframes. Clips too short to hold their delay
plus a minimum 50 ms entrance are left unchanged and the confirmation says how
many were skipped, because a truncated entrance would pop in mid-clip.

Verified 2026-11-07 at `07d91f64` (timeline badge), `37f39a67` (presets) and `4cf49782` (manual keyframes) on all three hosts with the `keyframes` UI
scenario (`scripts/ui_scenarios/keyframes.json`): macOS M5, Debian through a
Weston headless session on the Intel UHD 770 (Mesa GL), and Windows 11 in an
interactive desktop session. The run selects a clip, reaches Animation, adds a
keyframe at the playhead, edits it to 50% and reads the chip back as
`0.00s · 50.0% · Linear`.

## Following the picture

A clip can be tracked: the app decodes the clip's own frames, measures how the
picture moves from one frame to the next, and writes that movement as ordinary
position keyframes. There is no tracking document and no separate state — a
tracked clip is an animated clip, edited and undone like any other. The inspector
offers it in the ANIMATION section as **Follow motion** (record the movement) and
**Steady the shot** (record the correction that removes the shake); both replace
the clip's position channels and leave the other nine channels alone.

The measurement is a luma patch search on a 3 × 3 grid of patches across the
frame. Each patch votes for a shift, and the frame's shift is the consensus: a
patch over a blank wall has no opinion, and a grid that cannot agree says so
instead of guessing from whichever patch was loudest. Each frame is measured
against the frame before it and the shifts are accumulated, so a clip that pans
past the search radius is still followed to the end. A frame that cannot be read
breaks the chain rather than being measured across; the frame after it becomes a
fresh reference, and the count of such frames is reported.

Source pixels become canvas milli-units through what the layer actually draws —
its visible source extent after crop, times its scale — and never through the
canvas size. The renderer stretches a layer's picture across the canvas at
identity, so the canvas cancels out of that conversion; dividing by it would only
be right for a clip that happened to be canvas-sized, uncropped and at scale 1.
The two axes do not share a divisor, because a milli-unit is a thousandth of the
canvas in its own axis, and the vertical channel is negated in one place only:
`y_milli_canvas` grows upwards while a picture's rows grow downwards.

A walk yields at most 64 keyframes per channel, the same bound every animation
channel has. When it measures more frames than that it keeps the first, the last,
and the frames it was least sure of. A uniform sample would be the obvious answer
and the wrong one: it drops exactly the frames a person would want to fix by
hand.

A picture that does not move produces a flat channel and succeeds. "The
picture did not move" is an answer, and reporting it as an error would teach an
operator that the button is broken. A sequence with no frame rate is refused
rather than sampled at an invented rate, and only a video track is accepted,
because a text or caption clip has no picture to follow.

**Cost.** Measured at `d545d655` on the fixture `long720_h264_aac.mp4`
(1280 × 720, 24 fps, 144 frames, 6 s): 4.53 s for the whole clip at working factor
2, i.e. about 31 ms per frame. The walk asks the decoder for NV12 luma and never
for packed colour, which is both the honest request (the tracker reads luma and
nothing else) and the cheaper one: the same clip took 11.17 s when it decoded
RGBA and converted every frame. The patch is capped at 48 px, which cut a 1080p
frame from 705 ms to 118 ms with the same estimate to the pixel, and the search
abandons a candidate as soon as it cannot beat the runner-up, which is an exact
bound rather than a sampled search.

**Not claimed.** Translation only — no rotation, scale or perspective solve, no
matte or corner tracking, and no planar solve. A tracked clip is ordinary
keyframes, so a camera that turns or zooms is not compensated, and a clip that
changes scale keeps its scale.

## What an edit does to an animation

A keyframe, a transition and an audio fade are all measured from the clip start,
so an edit that re-cuts a clip carries them onto the pieces it produces instead of
copying them. Splitting a four-second fade at two seconds gives a first half that
fades from transparent to half opaque and a second half that continues from half
opaque to opaque — not two identical entrances. Trimming the head keeps the
motion attached to the picture it animates, so a slide-in still slides in on the
frame it slid in on. A piece that only holds one value of the curve keeps that
value as a single keyframe, so the clip keeps its diamond badge and does not fall
back to the static field, which would change the picture.

A transition and an audio fade belong to a clip edge. A piece owns the clip's real
entrance or exit only if it still has that edge; a cut invented inside the clip
moves that edge to the neighbouring piece, so only one half fades in. A
transition or fade longer than the piece that still owns it is shortened to the
piece rather than dropped, and it is never a reason to refuse the edit: before
this rule, splitting, trimming, speeding up or shortening an animated clip was
refused with a bare "operation arguments are invalid" once a keyframe reached past
the new end, which left an animated clip impossible to cut.

The rule covers split, trim at either edge, roll, slide, overwrite insert, a
speed change, a shorter title, and ducking's segmentation of a music clip. It is
specified as R6a in
[effects-audio/spec.md](../specs/features/effects-audio/spec.md) and pinned by
`crates/or_core/src/application/tests/recut.rs`, which samples the transform and
opacity the way preview and export do and asserts the picture is unchanged at
every instant of the edit. `scripts/ui_scenarios/animated-split.json` runs the
same claim through the real app: it adds a keyframe at 3 s, splits at 1 s, and
asserts both halves report their spans and still carry the animated badge.

## Effects and transitions

A closed, typed set with typed parameters and presets that fill the fields before
Apply. An effect reference is part of clip state; it is not an arbitrary shader or
a script. New effects require a typed parameter contract and render-path work.

### The five stylize looks

Pixelate, glitch, edge detect, sketch and VHS are one family: each takes the
picture and returns a picture, with no second input and no state between frames.
Two decisions hold the family together.

**A look is a function of the pixel, never of the clock.** The glitch displaces
horizontal bands, and each band's offset comes from a hash of the BAND INDEX, the
same way film grain derives its noise from the cell it covers. Nothing reads a
frame number or a random seed taken at draw time, so the preview and the export
draw the same frame for a project that never changed, and a still export draws
what a played one would. A glitch that moved with the clock would be a second,
invisible input the project file does not record.

**Each look answers a different question about the same picture.** Edge detect
keeps where the picture CHANGES — a Sobel gradient, which is close to
rotation-invariant, so a diagonal edge is drawn about as hard as a vertical one.
A pair of axis differences would be simpler and would draw a diagonal `sqrt(2)`
times as hard, which reads as an outline that thickens at the corners; the lane
measures 1.12 for Sobel against 1.414 for axis differences and refuses anything
at or above 1.25. The sketch is the same measurement read the other way, so its
pencil lines fall exactly where the detector's edges are. VHS moves the colour
channels against luma and leaves luma where it is: a whole-picture shift would be
a slide, and a "retro" look built out of one is a defect wearing a name.

The glitch's band height is a fraction of the PICTURE, not of the composition, so
a look keeps its scale when the sequence changes shape. It was written wrong the
first time — the smallest band was the whole frame, which meant no fault could
ever be drawn — and the range is now 10 to 1 000 thousandths, with a lane that
fails when the entire picture shifts as one band. Pixelate's block size, by
contrast, is in composition milli-pixels, because a mosaic is a property of the
frame a person is looking at.

**Not claimed:** a pixelate that snaps to a fixed screen grid rather than the
composition's pixels, and any look that needs a second frame (temporal VHS
tracking, motion-blur accumulation) — that is its own row.

### A blur is banded to the machine, by measurement

`blur_band_count` splits a frame-wide blur into bands, one per worker, and the
cap was eight — a reasonable guess that nobody had measured. On this project's
20-core host it left more than half the cores idle: interleaving binaries built
at four caps moved an 8 px gaussian from a median 12.80 ms at eight to 8.78 at
twelve and sixteen, and clarity from 22.11 to 14.06, while **twenty was slower
than sixteen** (14.83): past saturation the bands contend for memory bandwidth.
The cap is now the measured sixteen, and the band-count lane iterates every
count the passes can choose rather than stopping at the old eight.

### The master's fader moves its own number

The master gain is a slider -24 to +12 dB over 72 divisions, and the engine stores
millidecibels. Its label used to read the field the ENGINE answered, so during a
drag — where `onChanged` fires per step and the write is async — the thumb moved
and the number under it did not. A lane that drags the control to the end of its
track caught it: `+12 000` millidecibels were written and the label said the old
value. The label and the thumb now live in one widget that owns the in-flight
value, and an external change ends the override.

### The prep around the blur is banded too

Clarity banded its two blur passes and its contrast pass, and left the two
per-pixel passes that bracket them — premultiply and un-premultiply — running on
one thread. At 1080p on a matte frame those cost 3.26 ms and 6.05 ms, more than
the banded blurs between them (8.8 ms) cost together. One `for_each_row_band`
helper now runs any per-pixel pass over disjoint row bands, and clarity's whole
row moved 15.27/16.22/17.98 → 13.56/13.45/12.55 ms across three interleaved
rounds, byte-identically.

### A pooled target is published after its submit, not before

The compositor reuses two render targets instead of allocating one per frame. When a
stack names a blend mode it needs a scratch target for the backdrop as well, so a
blended frame checks out up to three. Those targets used to be handed back to the pool
as soon as the command buffer that wrote them was finished recording — before it was
submitted. A second thread compositing at that moment could check out a texture this
one's command buffer still writes into, and the blend lost its backdrop.

It surfaced once on the Windows gate as `darken_and_lighten_pick_per_channel` returning
`[64, 192, 30, 255]` — the picture BEFORE the blend — where the formula says
`[128, 192, 200, 255]`. Twenty consecutive runs of that lane on that host passed, which
is the shape of a race: the frame it loses is roughly one in four thousand.

The fix is an ordering rule, and the lane is not a race. A racing lane was written,
measured, and deleted: it failed once in eight runs on the broken build, which is a lane
that would be green on what it names seven runs in eight. What shipped instead is an
exact counter — a thread-local flag set while a segment records, read by `return_target`
— so a lane can assert that no target was ever published mid-recording. That assertion
is deterministic in both directions.

### A transition bands across rows like everything else

The renderer bands the blur, the prep around it, the scope walk and the compositor.
Transitions were the one frame-wide pass still walking rows in a single thread, which
is why five of the nine cost more than 9 ms at 1920×1080 for work that is embarrassingly
parallel: a transition reads only its own rows and writes only its own pixels.

| kind | one thread | sixteen bands |
|---|---|---|
| whip pan | 41.70 ms | **6.30 ms** |
| radial wipe | 20.08 ms | **3.96 ms** |
| glitch | 5.77 ms | **1.31 ms** |

Sixteen is a measured saturation, not the core count — the same number the blur passes
arrived at for the same reason. Twenty and twenty-four bands were slower than sixteen
because a band's samples reach into the rows around it, so past saturation the threads
contend for the same cache lines.

The expression inside a band is unchanged, and for the radial wipe that is the point: a
precomputed-sine sector test would have been faster still and was measured to disagree
with `atan2` at the pixels where the ray passes exactly through a pixel centre. That is
a different picture, so the `atan2` stays and only the row split changed. The lane that
proves this is not a tolerance and not a sample: all six banded kinds are compared
against the same renderer forced to one band, byte for byte, on a frame whose height no
band count divides evenly.

### A transition computes its weights once, not per pixel

The whip pan draws its smear by averaging eight samples of the picture behind each
pixel, weighted so the near ones dominate. Those eight weights — and the eight
offsets they are sampled at — depend on the transition and the frame's width. They do
not depend on the pixel. The shipped loop asked for them anyway: `exp` inside the
innermost loop, sixteen million times for one 1920×1080 frame, 67.36 ms of a
transition that only needs 37.19.

They are now built once per frame. The arithmetic is unchanged, and that is the claim
worth making precisely — the lane compares the renderer against a written-out copy of
the loop it replaced, at three progresses, and requires the frames to be identical to
the last byte. A lane that called the renderer to check the renderer would agree with
any change to it.

The narrower-looking lane is the one that lies: "the weights strictly decrease" is
satisfied by a linear falloff, by a halved exponential and by a stretched one, and all
three render a visibly different picture. A property that many wrong values share
cannot carry a claim about which value ships.

### The fused run was fused in one dimension

Five pointwise effects are drawn as one run so the frame is read and written once
instead of five times. That part worked. What did not: the run was single-threaded
while every per-pixel pass beside it had been banded for rounds. Fusing saved memory
traffic and no time, so five effects cost five threads' worth of nothing — 61.11 ms
at 1920×1080 against 8.76 banded.

The measurement that made the shape visible was the asymmetry between stacks. One
brightness alone cost 14.54 ms and had never entered the fused path at all, because
a run of one effect is left to its own pass. Routing that path through the same
banded run took it to 3.59 ms and removed the second implementation of "draw a
pointwise grade".

### The halves around the blur were the expensive part

A glow is four passes: isolate what is bright, spread it with the two box passes a
blur also runs, add it back. The two in the middle were already banded; the two on
the ends were not, and they were 33 of its 41 ms — the threshold walk 20.94 ms and
the combine 12.10 ms at 1920×1080, against 8.59 for the blur at the same radius
inside `process_visual_rgba`. Banding them took the glow to 17.59 ms.

The VHS pass had the same shape for a different reason: its displacement is
horizontal, so it reads only its own row, but its scanline pattern alternates by
row parity. It went 17.47 → 4.48 ms, and the band has to be told its own first row
or it darkens the wrong lines — the picture still looks like VHS while being a
different picture.

Both lanes drive the shipped pass at more than one band count and pin a hash the
serial pass produced before the split, because comparing two band counts alone
proves the split and not the arithmetic.

### A curve is a table, and a hash is not a map

Two effects on the same frame spent their time in the wrong place for the same
reason: both recomputed, once per pixel, something that does not vary per pixel.

Shadows/highlights runs a gamma and a soft knee over each channel code. It asked
the curve 6.2 million times for a frame that only has 256 possible answers —
52.96 ms at 1920×1080, of which 51.8 was `powf` arithmetic that a 256-entry table
does once. The grain hashed the cell a pixel sits in, and remembered the answer in
a `HashMap` keyed by the cell: at step 2 that was 59.20 ms against 21.12 for the
same hash evaluated where it was needed. A memoised pure function over a million
distinct keys is a hash table standing where an arithmetic expression belongs.

Both passes now band across rows too, like the blur and the scope walk beside
them. The lanes compare them against an **oracle over the whole domain** rather
than against another call of the same pass: the shadow lane gives the pass a frame
holding all 256 code values and asks for each one's own table entry back, and the
grain lane pins seven bit patterns captured from the shipped mixer. Two calls at
different band counts cannot see a read that is wrong, because both calls run the
same read — which is how the first version of these lanes passed on a mutant.

Measured at 1920×1080, medians of nine: grain 62.82 → 4.80 ms, shadows/highlights
52.24 → 1.42 ms, the frame itself untouched.

### A blur divides without dividing

A gaussian blur, a clarity pass and a sharpen all run the same two separable
running-sum passes, and every output pixel divides four sums by its window width.
On a horizontal line the interior has one constant width, so the compiler can turn
that into a multiply — but the ramps at both ends do not, and a vertical pass
carries a DIFFERENT width per column. At 1920x1080 with an 8 px radius that is 8.3
million hardware divisions per pass, and splitting the pass into its read and write
halves on this host showed why it mattered: reading cost 4.18 ms, writing 10.90 ms.

The divisor is now an `ExactDivision`: a reciprocal rounded up to `ceil(2^32 / d)`,
multiplied in 64 bits, then corrected by at most one in either direction. It is
EXACT, not approximate — that distinction is the whole point, because a blur that
rounds one pixel differently from the division it replaced is a picture that
changed for no reason. The same struct divides by the alpha in the premultiply pair
around every blur, which is the half of the cost that only appears when the frame
has transparency in it: an opaque export skips it entirely, so a matte lane is the
only kind that could have caught a wrong reciprocal there. Measured on the Debian
host (i5-13500T, Intel UHD 770): with `blur_cost` at 1920x1080 the 8 px gaussian
went from 12.29 to 10.58 ms at first measurement and settles to 14.90 → 12.83 ms
as a median of eight interleaved runs, while a lane that keeps the frame on ONE
band — where the pass is arithmetic rather than memory traffic — went 1.836 →
1.581 ms; three 144-frame 720p FFV1 exports of a blurred clip measured 16.29 /
15.95 / 16.01 ms per frame before and 15.42 / 15.45 / 16.11 after. Two lanes hold it
down — an exhaustive comparison against `/` over the whole domain the passes
produce plus 20 000 random 32-bit numerators, and a byte-exact blur of a frame whose
alpha is entirely partial. Four mutants were planted and all four went red.

### A join you can hold, and a join over your own picture

The picker draws a transition by running it through the renderer's own transition
pass, so what a person sees is what the export will do, not a UI animation that
promises something nobody rendered. Three additions since the first version, each
closing a gap the capability matrix named:

**A scrubber that stops the pass.** Watching a one-pass animation answers "what
does this join look like" and not "does my subject survive it". Dragging the
scrubber STOPS the controller and holds the frame it lands on; a tick that kept
running would move the frame out from under the pointer that is examining it. The
readout says `… through the join, held`, because a held frame and a played one
are the same still picture and a readout claiming the join was still arriving
would send a person looking for a broken animation.

**An eye beside each saved preset.** Tapping a preset chip loads its kind, length
and curve into the form — that is a choice. The eye beside it draws the preset's
join without writing anything, so two saved cuts can be compared before either is
chosen.

**A preview on both ends.** A clip has two joins, and only the arrival had a
picture. The departure row had the same three controls — kind, duration, pace — and
a list of names where the picture belonged, which teaches a person that leaving
cannot be seen. Both ends now draw their own join, over the same footage and
through the same pass, as two separate widgets keyed by their end: one shared
preview would redraw whichever was chosen last. The preview is keyed by the preset's SLUG, not its kind: two presets can
share a kind and differ only in length and curve, and a cache keyed by kind would
show the first one's frames under the second one's name.

**The clip's own footage.** The frame is now decoded from the clip's own source
instant — trimmed to start at 00:12, it previews the picture at 00:12 — and the
join is drawn over that. The old preview drew every join over a 16:9 reference
swatch, which answers "what does a burn look like" and not "how does MY cut
arrive"; a dissolve between two nearly identical frames, the case a person most
needs to check, is invisible in a swatch. The swatch survives for clips with no
picture at all (a title, a caption), where there is no footage to show — but media
that cannot be DECODED is refused (`MEDIA_UNREADABLE`) rather than replaced by
the swatch, because a confident picture of footage the export cannot produce is
worse than no picture.

**Cost.** The swatch is small (192 × 108), so the decoder is asked for NV12 at
that size and its own scaler does the fitting for free. Rotated media cannot take
that path — the decoder applies rotation while packing rows and can only do it at
full size — so those frames arrive packed and are box-averaged down by
`resample_rgba`. Box average, not nearest neighbour: a swatch is 192 px wide and
picking one pixel would let a fine grid vanish into whichever pixel the sample
landed on. The output is the picture's own aspect fitted inside the box, so a
portrait clip is letterboxed by the widget rather than stretched into a frame the
export never draws.

**Not claimed:** the OUTGOING clip's frame beside the incoming one. OR's
transitions are a per-layer visibility pass with no second input to blend, so the
join is drawn on the incoming picture alone.

### A saved cut comes back on the cut it was saved from

A clip has two joins: one on its way in and one on its way out. They are
different moments on different edges, so they are different transitions — a cue
that reads as a settle arriving reads as a cut leaving. "Save in as…" and
"Save out as…" captured the right one from the clip, and then the store had
nowhere to keep the side, so every preset came back applied to the incoming cut.
A person who saved "a whip pan out" got a whip pan in.

A preset now records its side, in the engine's own words — `in` and `out`, the
same words `--which` takes and the same ones the settings fields use, rather than
a second vocabulary for one fact. Applying a preset writes the fields of the edge
it belongs to: an outgoing preset writes `transition_out` with its own length and
its own curve, and leaves the incoming cut alone. Each chip carries its side, so
two presets that are the same join saved for opposite edges are told apart before
anything is applied.

**The old files.** A preset file written before the side existed has no `side`
key, and it reads as the INCOMING cut — not as a guess, but because the incoming
cut is what every build before this one applied those files to, so the reading
keeps the behaviour they were saved under. An incoming preset still writes no
`side` key, so a new file stays readable by the build before it; an outgoing one
writes `"side": "out"`, and an older build drops it (its parser denies unknown
fields) rather than applying it to the wrong edge.

**Not claimed:** a preset that holds BOTH edges. One chip applies one cut; a
two-sided preset would need a control that writes both, and there is none.

### A look remembers whose it is

A saved look is not always the person's own work. A grade built on a bought LUT,
a look a colourist suggested, a transition pulled from a template pack — each of
those carries a licence, and the licence attaches to the LOOK. The file used to
record the values and nothing about where they came from, so a look built on a
licensed LUT shipped with no credit and no warning, and the person had no way to
find out afterwards.

A preset now records four facts: the licence as its own author names it, who made
the thing the look came from, where it came from, and what the look was built
from in the words the person would use. The last one is what makes the line
readable — "Teal Orange, Sam Rivera" says nothing about why.

**The name decides the terms.** A person types `CC BY 4.0` and the engine derives
whether a credit is owed, whether a paid video may use it, whether a derivative
may be made and whether it is share-alike. One vocabulary, shared by the preset
store, the asset library and the CLI, because a licence that means two things at
two surfaces is not a licence. A name this build cannot interpret is recorded
with every permission CLOSED and kept as written: assuming the generous reading
of a licence nobody understands is the expensive mistake, and the person still
gets their own words back.

**A blank licence is not "All rights reserved".** The second is a claim and the
first is the absence of one. Writing the default would make every look a person
made look like somebody else's restriction, so a look with nothing recorded
writes no provenance key at all — which also keeps the file readable by an older
build, since its parser denies unknown fields.

**Where a person meets it.** The save dialog asks for the terms behind a "Where
did it come from?" control rather than four fields in the face of somebody who is
saving their own grade. A look that owes a credit carries a `copyright_outlined`
glyph in the list and the credit line in its tooltip — colour alone is not a
signal people reliably read. `or effects presets save --licence CC BY 4.0
--author … --source …` records the same facts, and the verb prints
`Credit owed: …` rather than a bare "Saved"; a look nobody licensed prints
nothing extra, because saying a credit is owed when it is not is its own wrong
answer.

**A saved cut too.** A transition pulled from a template pack is the other place a
licence most often comes due, and it is the same obligation, so a saved cut records
the same four facts in the same shape, through the same vocabulary. "Save in as…"
and "Save out as…" ask behind the same folded control; `or effects transitions save
--licence …` records the same facts; the listing prints `Credit owed: …` under a
row that owes one and nothing under a row that does not; and a credited chip in the
inspector carries the `copyright_outlined` glyph with the line in its tooltip, beside
the edge word that already tells incoming from outgoing.

**Not claimed:** nothing REFUSES a save that states no terms, because most looks
and most cuts are the person's own and a refusal would make the ordinary case an
obstacle. The licence table recognises the names this project's catalogue ships
under and treats everything else as closed; it does not read a licence deed and it
does not check that a typed name is real.

### A value has a name, not only a position

Every effect declares its controls once: a table of names, labels, bounds and
units, which the inspector draws, the CLI validates against and the renderer
honours. What was missing is a way to READ one of those values by the name that
table gives it. The values travelled as a positional wire shape, and for one kind
the two orders disagree — `Glitch` carries its band through the amount slot and
its distance through the radius slot, exactly the opposite of the order its schema
lists. A caller holding the schema and reading the slots therefore gave the
displacement the band's slot and the band the displacement's, and nothing failed:
both are legal numbers for where they landed, so the clip simply looked different.

A value is now reachable by name (`parameter_named`), writable by name
(`with_parameter`) and listable by name (`parameters_named`). Writing refuses a
name the effect does not publish and a value outside the bound that name declares,
and rebuilding an effect from its named values reproduces the effect it was read
from exactly — which is the property that makes the table trustworthy rather than
decorative.

**Where a person meets it.** The effect library has always listed what an effect
does; each entry now also lists the controls it would write, in the schema's
order, under the schema's names, with the value it would apply. `or effects list
--json` carries the same list, so an agent reads a value without knowing which slot
it landed in. In the inspector, a pick from the library fills the field the NAME
owns rather than the field the position happened to be, and the fallback to
positions only applies where an older caller supplies no names.

**Not claimed:** a value is still a struct field rather than a keyed map on disk.
Adding a parameter to a kind is a schema change, and the frozen
`DurableClipSettings` mirror must follow it; two entries of the same kind cannot
hold different parameter names. The table says what a value IS, not what it means
— an effect that named a value badly would still be badly named.

### A voice that keeps its shape when the pitch moves

Transposing a voice moves two things that a listener hears as separate. The pitch
is the rate the vocal folds open and close. The formants are the resonances of the
throat and mouth above them — the peaks that make one person's "ah" recognisable
next to another's at the same note. A granular shifter moves both by the same
ratio, because it is one operation: read the signal faster and everything in it
rises. That is not a defect, it is the effect. A raised chipmunk voice IS formants
moving, and a deepened trailer voice is the same thing downward, so the pitch
section keeps doing exactly that unless somebody asks otherwise.

Asking otherwise is now a switch. With `Keep voice` on, the correction estimates
the spectral envelope of the recording and of the shifted signal and filters by the
ratio between them, so the harmonics stay where the shift put them and the
resonances return to the frequencies the recording had:

| The shift | Formants | What it sounds like | Reach for it when |
|---|---|---|---|
| Any, `Keep voice` off | move with the pitch | a smaller or larger person | the change of character is the point |
| Any, `Keep voice` on | stay where recorded | the same person, higher or lower | a performance is transposed and has to stay recognisable |
| Two octaves, `Keep voice` on | corrected, near the model's limit | the same person, at the edge of useful | a line is doubled an octave up and must still sound like them |
| No shift | untouched, bit for bit | nothing | — |

Two properties make it usable rather than merely clever. It adds no delay, because
the mix control blends the shifted signal with the dry one and a wet path that
lagged would comb against the dry; an all-pole filter is causal, so the correction
costs no latency at all. And it does not change the clip's level, because the two
envelopes do not have the same total energy and a corrected line that jumped in the
mix would be a worse defect than the one being fixed. The correction is measured,
not assumed: on a synthesised vowel whose first formant sits at 721 Hz, an octave
up without the correction puts it at 1 444 Hz, and with the correction it comes
back to 721 Hz at the shifter's own level.

**Where a person meets it.** `Keep voice` sits under the pitch sliders, and the
sentence beneath it states which of the two effects is in force rather than
repeating one fixed warning. `or timeline set-clip-audio --pitch-keep-voice
true|false` writes the same flag, and a project that never asked writes no key for
it, so an older build still opens the file.

**Not claimed:** the correction is a model, and a model of a voice is an
approximation. A shift large enough to move a formant off a harmonic still beats
differently, a whisper has no pitch to move so there is nothing to correct, and the
first 32 ms of a corrected clip are the shifter's own output because the model has
not heard a whole frame yet. It corrects the envelope, not the fine structure.

## Agent surface

`or timeline set-clip-visual|set-clip-audio|set-clip-playback|add-keyframe|clear-animation|follow-motion|steady-shot` writes these
fields through `timeline.clip.update`, the same command the inspector uses, so a
CLI edit cannot produce state the UI rejects. The CLI names the model's units
(milli-canvas, milli-degrees, basis points, millidecibels) and takes transitions
as `KIND:NUM/DEN`; neutral effect values clear an effect, so `--glitch-distance 0`
removes the glitch rather than storing a no-op and `--pixelate 1000` does the same
for the mosaic. The stylize looks are `--pixelate`, `--glitch-distance` with
`--glitch-band`, `--edge-detect`, `--sketch`, and `--vhs-chroma` with
`--vhs-scanlines`, on both the clip and the track ladder; naming one number of a
two-number look keeps the other from the clip. `or timeline
set-canvas` sets the sequence shape, and `or timeline set-shutter --basis-points N`
sets how long each frame's shutter stays open. `follow-motion` and `steady-shot` open a
project host in process rather than going over `--attach`: the IPC surface names
a command, a query, an export, a motion render and a transcription, and none of
them is "measure this clip", so the verb decodes through the same pipeline the
app uses and refuses an attached project instead of quietly becoming a second
writer on the file.

## Colour

SDR delivery assumes Rec.709 / sRGB, linear-light working space, and
premultiplied-alpha compositing. VP9 export converts bounded BGRA to YUV420P
tagged BT.709 limited-range SDR. HDR remains deferred.

## Audio

Automatic ducking is not a project field yet. `timeline.clip.duck` computes the
edit in Rust: the music clip is split at every overlapping voice boundary and the
overlapping segments are set to the chosen duck level (−12 dB by default). It is
one revision, one history entry and one undo step even when it creates many
segments; the result is ordinary editable clip gain. The voice track may be an
audio track or a video track, because a video clip carries its own soundtrack:
the music dialog lists both kinds and labels them, so a talking-head take ducks
the bed the same way a placed narration clip does. The app uses the same command
from its music dialog, and the CLI exposes it as `timeline duck-clip`.

Clip gain and mute are canonical clip state; gain, pan, fades and later DSP belong
to the audio engine (`or_audio`), never to Flutter widgets. Desktop audio output
is available; Android audio output is explicitly unavailable.

### Groups, sends, and where a send is taken from

A track can feed one named group (a bus), which runs its room once on the sum of
everything that feeds it. A track in a group sends a SHARE of itself rather than
switching wholesale: `send_basis_points` is how much of the track goes through the
group, and the rest stays in the master, so a voice can go through a room and keep
its dry signal. Joining a group without naming a share means all of it, which is
what every project written before sends existed hears.

The share is taken from the clip chain's OUTPUT, never by scaling the bus buffer
afterwards. The chain is not linear — a gate, a compressor and a limiter all
depend on the level they are fed — so a share applied later would describe a path
that never ran.

A send also says **where** it is taken from, and that is a separate decision:

- **After the fader** (`send_is_pre_fader: false`, the default) is what a group
  usually wants. Pulling the track down pulls the room down with it, and the
  remaining share is what reaches the master.
- **Before the fader** is a parallel tap. The share leaves from the signal the
  clip chain produced, so the fader stops deciding how much reaches the room, and
  the fader's own output still reaches the master in full. That is the case a
  mixer has both taps for: a voice that must stay audible in a room while the
  front-of-house fader rides.

A tap is not a split. Subtracting a dry share from the master looks identical at a
full send — the dry remainder is zero — which is exactly the value a careless
implementation gets tested at, so the lane measures a half send as well.

Leaving a group clears the tap: a tap is a place a send is taken from, and a track
with no send has nowhere to take one from. The state validation refuses that pair,
so `set-track-state --bus none` cannot write a project the next read rejects.

The three surfaces write the same two fields: `or timeline set-track-state --bus
--send --send-pre-fader`, the mixer dialog's group chips, Send slider and tap
switch, and the bridge view's `send_is_pre_fader` / `update_send_pre_fader` pair.
Naming one of the two never moves the other.

**Not claimed:** a send level in dB, two sends from one track, bus-to-bus routing,
and a sidechain.

### A group you can mute

A named group can be muted, and it can be auditioned, because the work a mute
saves is the work grouping saves: pulling three tracks down one at a time and
putting them back is exactly what a person groups them to avoid.

Both flags live on the GROUP. A muted group contributes nothing to the mix
whatever its own stages say, and a group that is not soloed is silent while any
group is — the track-solo rule, one level up, because a person mixing into groups
asks the question about a group. `muted` wins over `solo`: soloing says what to
audition, muting says what must not be heard, and a control that let the second
unsay the first would be a control nobody could predict.

A muted group keeps everything it holds — its room, its fader, its feeds — so
unmuting restores what was there rather than what a mute would have to
re-synthesise. Measured through the shipped mixer on the room's own tail after a
short burst: an unmuted group leaves `0.0000306797`, a muted one measures exactly
`0.0`, and unmuting reproduces the first reading to within `1e-9`.

The feed of a muted group is DROPPED rather than processed and then zeroed.
Running a room on a group nobody can hear is work whose only effect is on state
the next unmuted block would inherit.

Three surfaces write the same two flags, and every one of them keeps what it does
not name: `or timeline set-bus --muted/--solo` leaves the fader, the pan and the
room alone, the mixer's two chips beside the group they act on send both flags so
one cannot clear the other, and changing a group's ROOM never unmutes it. The
flags are written only when set, so an older build opens the file and a project
that never muted a group carries nothing extra.

Both flags are stored in the project like any other group setting, so they
survive a reopen, an undo and a redo — a solo is part of what the file says the
mix is, not a view state the window happens to hold.

The mixer's switches move as they are pressed. A panel that read them from the list
the dialog opened with would send the right flags and draw the wrong state — the
chip would stay unlit after a press, and a second press would send the value it had
already sent. The dialog keeps its own copy of the group instead, so a second press
sends the opposite of what the switch shows.

**Not claimed:** a mute that fades rather than cuts, muting a track and its group
with one gesture, and a solo that names more than one group at a time.

### Reduce noise

`AudioSettings.noise_reduction_decibels` (0..=24, absent meaning 0) is canonical
clip state like gain, so a reduction survives save/reopen, exports, and one undo
step for a whole change. The inspector exposes a `Reduce noise (dB)` field and
No reduction / 6 / 12 / 18 dB chips; both write the same `timeline.clip.update`
command the field below it uses.

The DSP is a peak-keyed expander, not a spectral denoiser: `or_audio::NoiseGate`
tracks a peak that falls one decibel a second and an ≈2 ms level envelope, then pulls
material more than roughly 10 dB under that peak toward `-reduction_db` while
leaving sustained tones and music at their level. One gate belongs to one clip.
The streaming mixer keeps gates in a map across blocks so a hiss tail is not
re-opened at every audio block, and the export cache runs the same gate over a
whole decoded clip, so preview and export agree. A seek keeps that agreement:
playback inside a gated clip primes its gate from the clip's own earlier audio
(up to twenty seconds, the span the peak reference can still remember), so the
passage a person jumps into sounds the way the exported file does instead of
reopening at its own level — measured at a 38x (16 dB) difference before the
fix. A clip whose history cannot be decoded still plays, with a fresh gate. Measured end to end on the
exported MP4: a 3 s tone followed by 7 s of hiss exports the tone at the same
level (−24.09 dBFS before and after) and the hiss 15 dB lower (−51.4 → −66.3
dBFS), with the reducer set to 18 dB. The gate runs at decode, before
gain/pan/fades, so the level it sees is the source level.

A video clip carries the sound of its own media: `VisualSettings.audio` holds the
same `AudioSettings`, the program builds an audio clip for a video clip whose media
has an audio stream, and the inspector shows the audio fields beside the picture
fields. A visual update carries the audio half in the same command
(`ProjectTimelineVisualSettingsView.audio`), so moving picture and changing sound in
one Apply is one revision and one undo step; a view without audio leaves the clip's
sound untouched, which is what the transform overlay and the text inspector send.
Measured on a 640×360 H.264+AAC clip exported to MP4: the tone stays at −24.1 dB
and the hiss falls from −51.4 dB to −66.8 dB with 18 dB reduction. Text, caption
and audio-track behaviour is unchanged, and the media-library "clean audio" action
still writes a new cleaned WAV; the timeline action no longer needs it.

## Background removal and alpha matting (2026-12-19)

The existing chroma key remains a colour-distance effect for clean green/blue
screens. Background removal is a separate per-clip visual setting
(`background_removal`: model id, edge shift, feather) and is **model-assisted
alpha matting**, not a colour key, feathered mask or coarse segmentation mask.
OR installs a verified ONNX model through the existing model store
(`or_ai::matting_models`): `u2netp` (U-2-Net small, Apache-2.0 weights / MIT
rembg packaging, ~4.6 MB) and `isnet-general` (IS-Net/DIS general-use, Apache-2.0
weights / MIT rembg packaging, ~179 MB). The host machine runs inference through
the shared ONNX Runtime path (CPU now, two intra-op threads); the desktop app and
served web UI both control that host and refuse clearly when the model is not
installed. No client-side inference and no new model-management subsystem.

For each frame the segmentation model proposes the subject region; unknown edge
pixels are solved with local foreground/background colour sampling plus edge-aware
guided filtering into straight-alpha RGBA, including foreground colour
decontamination so a green fringe is not carried over the composite. Results are
cached in a bounded 160 MiB LRU keyed by source URI, a content fingerprint of the
decoded frame, frame size, model, edge settings and the installed model file's
size/mtime stamp: stills and held frames decode the same picture at every
timestamp and reuse one matte, relinking a file with different bytes misses the
cache, and reinstalling or replacing a model file invalidates both the cache and
its verification memo. Identical neighbour frames are skipped. When a video clip
has a different previous and next source frame, a coarse multi-block motion
estimate warps each neighbour's raw cutout into the current frame and blends its
alpha and edge colour only where the mapped source luma matches and the alpha
estimates agree; disoccluded content keeps the current frame's answer and static
frames are unchanged. Preview and export run the same `or_media::matting` path
(`crates/or_app_bridge/src/preview.rs`), so alpha compositing, transforms and
transitions agree deterministically regardless of seek order. Settings are
bounded in the project and round-trip through schema 19. Unit lanes cover the
motion-compensated refinement and input validation; the real OIIA green-screen
clip is measured with both models over light/dark/checker backgrounds, adjacent
frame stability and preview/export output (see the 2026-12-19 evidence receipt).
A missing installed model is a clear refusal (`MATTING_MODEL_MISSING`), never a
silent substitution or chroma-key fallback; `or matte install|remove --model`
manages the host model store and removing or replacing a file invalidates the
preview cache and verification memo through the installed-model stamp.

## Beat detection (2026-12-19)

`or_audio::beats` runs beat/tempo analysis in the core host. The default
`beat-this` detector uses Beat This! small0 (MIT code and weights; model manifest
`beat-this-small0`, ONNX export of the 10 MB model, Foscarin,
Schlüter and Widmer 2024), with 22.05 kHz mono features (1024-tap Hann STFT/441-hop,
128 Slaney mels, ln(1+1000x)), 1500-frame windows with 6-frame borders and
parabolic peak placement; outputs beat times with confidence, downbeats and
tempo. The optional `bananav` detector is the attributed port of BananaV
`bv_mixer::beats` low-end flux/peak/autocorrelation (GPL-3.0-or-later, notice
kept) and exists for comparison; on the requested track it measured 288 beats at
107.3 BPM with no downbeats against Beat This!'s 228 beats at 80.5 BPM with 57
downbeats, so Beat This! is the default. `or beats analyze --source ...` exposes
both; `or timeline detect-beats --media ...` adds ordinary markers on the host
(same command path in desktop and web UI, inspector BEATS card). Waveform and
spectral-flux inspection on the real "3 Strikes" track confirmed the Beat This!
grid: 228 beats (57 downbeats spaced ~2.98 s, four beats at 80.5 BPM, median
inter-beat interval 0.745 s, CV 5.8%), 2.27× the random spectral-flux level and
88% within 50 ms of a local flux peak; BananaV's 288 beats were irregular (IBI CV
38.3%) with no downbeats. Timeline marker editing and `timeline.snap` let clip
edges, trims and transitions align to those markers, and the shared playhead
scrub snaps to markers so cuts land on beats.

## Deferred

Effect-parameter keyframes, effect stacks beyond the closed set, masks, adjustment
layers, HDR, hardware-accelerated effects, spectral denoising (the current
reduction is a gate, not a noise-print removal), and per-stream selection when a
video file carries more than one audio stream.

## Related

- [editing.md](editing.md)
- [architecture/realtime-plane.md](../architecture/realtime-plane.md)
- [design/design-language.md](../design/design-language.md) — timeline colour restraint
- [../specs/features/effects-audio/spec.md](../specs/features/effects-audio/spec.md) — the normative contract this document describes
