# Specification — Visual settings, effects, colour and audio controls

Status: READY
Last reviewed: 2026-11-28

Scope: per-clip visual parameters (transform, crop, opacity, animation), the
closed effect and transition set, the colour assumptions shared by preview and
export, and per-clip audio parameters (gain, pan, fades, mute, ducking, noise
reduction). It does not govern the audio engine's block scheduling or device
handling ([audio-mixer spec](../../components/audio-mixer/spec.md)) or the
compositor's output paths ([renderer spec](../../components/renderer/spec.md)).

Owning documents: [effects-audio.md](../../../features/effects-audio.md) explains
the inspector surface and the measured behaviour.
Implementation: `crates/or_core/src/timeline.rs` (settings, animation, bounds),
`crates/or_core/src/application/timeline.rs` (duck and clip update),
`crates/or_render/src/lib.rs` (effect and transition application),
`crates/or_audio/src/lib.rs` (`NoiseGate`, gain and pan),
`crates/or_app_bridge/src/preview.rs` (streaming mixer gates).

## Purpose

A clip's look and sound are project state, not view state. A transform, a fade, a
duck level or a noise reduction must survive save and reopen, produce the same
result in the preview and in an export, and be reachable by an agent through the
CLI without a second code path.

## User-visible behaviour

- The inspector edits transform, crop, opacity, effects, transitions and audio in
  human units (%, °, px, dB, s) while the project keeps exact fixed-point values.
- A keyframed channel animates the clip; a channel without keyframes keeps its
  static value, so adding one keyframe never disturbs the others.
- Four motion presets and Stagger write ordinary keyframes; Copy/Paste animation
  moves keyframes between clips without touching the destination's static fields.
- A clip with any keyframe shows a diamond badge on its timeline block and reads
  as "animated" to assistive technology.
- Ducking lowers a music clip under a voice clip and leaves the result as
  ordinary, editable clip gain.
- The noise-reduction field changes how the mixer attenuates steady background
  noise, in both preview and export.

## Requirements

- **R1** Every visual and audio setting is canonical project state, validated at
  the command edge; a UI-only setting that changes appearance without a command
  is a defect.
- **R2** Values are exact and bounded:
  transform position ±100 000 milli-canvas (`MAX_TRANSFORM_POSITION_MILLI_CANVAS`),
  scale 1–100 000 milli (`MAX_TRANSFORM_SCALE_MILLI`), opacity 0–10 000 basis
  points, rotation −360 000–360 000 milli-degrees, gain −96 000–24 000
  millidecibels (`MIN_AUDIO_GAIN_MILLIDECIBELS`, `MAX_AUDIO_GAIN_MILLIDECIBELS`),
  pan −10 000–10 000 basis points, noise reduction 0–24 dB
  (`MAX_NOISE_REDUCTION_DECIBELS`). An out-of-bound value is rejected, not
  clamped by a widget.
- **R3** The effect and transition set is closed and typed: `Brightness`
  (−1000–1000 milli), `Contrast`, `Saturation` and `Vignette` (≤4000 milli),
  `GaussianBlur` (≤128 000 milli radius), `Exposure` (±4000 milli-stops),
  `Temperature`, `Tint` and `Vibrance` (±1000 milli), `Sharpen` (≤4000 milli
  amount, ≤32 000 milli radius), `Posterize` (2–64 levels), `HueRotate`
  (±360 000 milli-degrees), `MotionBlur` (≤64 000 milli distance,
  ±360 000 milli-degrees), `SpinBlur` (±180 000 milli-degrees), `ZoomBlur`
  (≤6000 basis points), `Glow` (≤128 000 milli radius, ≤10 000 basis points) and
  `Grain` (≤10 000 basis points, 1–16 hundredths coarseness), plus the ten
  transitions from `CrossDissolve` to `Glitch`. At most 16 effects per clip
  (`MAX_CLIP_EFFECTS`). An effect reference is never an arbitrary shader or
  script.
- **R3t** Shadow lifting MUST be a tone curve, not an offset and not an
  exposure multiplier. Black MUST stay black under a lift alone, a shadow MUST
  gain proportionally more than a midtone, and a highlight MUST be unchanged by a
  lift with no recovery. Highlight recovery MUST compress the top end without
  flattening it: two distinct near-white values MUST stay distinct, so a clamp is
  forbidden. Alpha MUST NOT be tone-mapped. Both amounts at zero MUST be the
  identity, because an effect that applies nothing is treated as absent.
**R3w** Clarity (local contrast) MUST amplify each pixel's difference from its own
  WIDE neighbourhood, not the picture's difference from mid grey and not a
  single-pixel edge. A flat field and a wide ramp MUST both be left alone, because
  neither has a local difference to raise; a one-pixel pattern MUST move MORE at a
  small radius than at a wide one, because that is what the radius controls. The
  movement MUST be bounded by `amount x the local difference`, the difference MUST
  be a LUMINANCE one carried as a single signed shift on R, G and B — three
  independent per-channel gains shift a coloured edge's hue — and alpha MUST NOT be
  touched. Zero amount MUST be the exact identity. Basis points divide by TEN
  thousand, and a lane MUST measure that: dividing by a thousand saturated every
  pixel and made two different kernels produce identical output.
- **R3q** An effect's own bounds MUST be declared once, as data, and every
  consumer MUST read them from there. `EffectReference::parameters` returns one
  `EffectParameterSpec { name, label, min, max, unit }` per value the effect
  carries, in the same order `parameter_values` returns those values;
  `is_valid` is the check of those specs and nothing else. The renderer MUST NOT
  keep a second copy of the bounds: a frame may not be rejected for a grade the
  project already accepted, and it may not accept one the project would refuse.
  The schema MUST be discoverable through `effects list --json`, so a caller can
  build a valid stack without guessing a bound and being refused at save time.
  The lane `every_effect_schema_covers_every_value_it_carries` cross-checks the
  schema against each effect's actual serialised shape, so a renamed field is a
  loud failure rather than a bound that silently stops applying.
- **R3d** Each effect MUST do what its name says, and the arithmetic must be the
  arithmetic that name implies:
  - `Exposure` is a MULTIPLIER of 2^stops, never an offset. An offset would move
    a shadow and a highlight by the same number of levels, which is brightness,
    and the two controls would be indistinguishable. It saturates rather than
    wrapping.
  - `Temperature` moves red and blue in opposite directions on the same pixel
    and `Tint` moves green against red-and-blue; a white-balance control that
    moves one channel is a brightness control with a different label.
  - `Vibrance` weights its change by how saturated a pixel already is, so a
    muted colour gains more than an already-vivid one and a pure grey cannot
    change at all. An implementation that scales every colour equally is
    `Saturation` under a second name.
  - `Vignette` is a distance falloff computed from BOTH axes: the centre is
    untouched, all four corners darken equally, and an edge midpoint darkens less
    than a corner. A formula that darkens by row or column alone fails one of the
    four corners.
  - `Posterize` chooses its step so the levels land on 0 and 255. A naive
    `value / step * step` never reaches 255 and crushes the top level of every
    posterised frame.
  - `HueRotate` is a rotation around the luma axis: a grey pixel cannot change,
    and a full turn returns the colour it started from.
  - `Sharpen` is an unsharp mask — the picture plus `amount` times its own
    high-pass — so a flat field is unchanged, the dark side of an edge darkens,
    the light side lightens, and it runs on premultiplied colour for the same
    reason the blur does.
- **R3a** A clip's compositing mode is a closed, typed set — `Normal`,
  `Multiply`, `Screen`, `Overlay`, `Add`, `Darken`, `Lighten`, `Difference`,
  `HardLight`, `SoftLight` — carried as `VisualSettings::blend`, defaulting to
  `Normal` and omitted from the file when it is. It decides how the layer
  composites over the picture already in the frame, so it is evaluated by the
  compositor, not by any per-clip effect: the layer must reach the compositor as
  RGBA with the backdrop bound, and the shortcuts that hand back a source frame
  untouched must refuse a layer that names a mode. A mode that falls back to
  `Normal` in preview or in export is a wrong result, not a degraded one.
- **R3b** A clip's mask is a closed typed shape — `Rectangle` or `Ellipse`,
  carried as `VisualSettings::mask: Option<Mask>` — with a centre and size in
  basis points **of the layer's own size**, a rotation, a feather and an
  inversion flag. Because the geometry is in the layer's space, a mask follows
  the picture through move, scale and rotation instead of staying pinned to the
  canvas. A mask that covers the whole layer with no feather, rotation or
  inversion is the identity and is stored as absent. A masked layer composites
  through the compositor: the shortcuts that hand back a source frame untouched
  must refuse it, exactly as they must refuse a blended layer. Bezier paths and
  matte tracking are separate work items, not variants of this one.
- **R3b.1** The mask is reachable from the picture as well as from the
  inspector. The viewer draws the shape where the compositor will cut it — over
  the clip's transformed box, so it follows a moved, scaled and rotated picture
  — and dragging it moves the centre, dragging a corner resizes it about that
  centre, and a handle above the top edge turns it. The pointer is converted
  back into layer coordinates through the same affine that drew the shape, so
  one gesture is one command, and every write states `updateMask`: the viewer
  never displayed a mask, so a value that left the flag false would be a command
  the bridge correctly refuses. Placing the mask is a MODE, not a preference: it
  is cleared whenever the selection changes, and it is refused rather than armed
  and inert when the selected clip has no mask.
- **R3b.2** The mask's **placement** animates: centre X, centre Y, width, height
  and rotation are five `KeyframeTrack` channels on `ClipAnimation`, keyed like
  the transform's and read at clip time by the same sampler. The shape and the
  inversion flag are NOT channels, because a keyframe holds one integer and a
  shape is not a number; an animation that described them would be a second
  mask. The channels move the mask the clip already has: they cannot create one,
  so a clip without a mask stays unmasked however many mask keyframes it
  carries, and the inspector offers no mask channel on such a clip. Every
  channel is `#[serde(default)]`, so a project written before this exists reads
  unchanged and no schema version changes. MASK-01..MASK-05 below bound the
  values, and a sampled value is clamped into its bound because an easing may
  overshoot its segment while `Mask::is_valid` refuses a shape the validator
  cannot accept. A mask that moves counts as geometry: the render shortcuts that
  hand back a source frame untouched, and the text scissor taken from the rest
  pose, both refuse it.
- **R3b.3** MASK-01 centre X and centre Y, 0–10 000 basis points (0 % is the
  layer's left/top edge, 10 000 its right/bottom). MASK-02 width and height,
  1–20 000 basis points, the same bound `Mask::MAX_SIZE_BASIS_POINTS` holds, so
  a mask may be wider than its layer and slide across it. MASK-03 rotation,
  −360 000–360 000 milli-degrees. MASK-04 a mask channel is inert on a clip with
  no mask and never manufactures one. MASK-05 the channels are named
  `mask_centre_x`, `mask_centre_y`, `mask_width`, `mask_height` and
  `mask_rotation` on the CLI's `--channel`, which is the wire name every other
  caller uses.
- **R3b.4** A clip's **corners** are four independent points, carried as
  `VisualSettings::corner_pin: Option<CornerPin>` — `top_left`, `top_right`,
  `bottom_right` and `bottom_left`, each an `(x, y)` in basis points of the
  layer's own width and height, and each allowed to sit anywhere within ten
  layer widths of the layer. The four are solved on the CPU into a homography
  that maps the clip's own `(0..1, 0..1)` square onto that quad, and the
  compositor applies it before the layer's transform, so a pin and a mask on one
  clip agree about which space they describe. This is not a transform: a
  transform moves a rectangle and leaves it a rectangle, and the whole point of
  a pin is that the four corners need not form one — it is how a flat picture
  sits on a screen that leans away from the camera. A pin whose corners fold or
  collapse has no projective transform to solve, so it is refused rather than
  stored: by the clip validator on load, by the bridge when written
  (`INVALID_CORNER_PIN`), by the viewer overlay (which stops publishing before
  the quad becomes invalid) and by the CLI. A pin that lands exactly on the
  frame is the identity and is stored as absent, so a file does not carry eight
  numbers that say "the frame as shot" in long form. An adjustment layer refuses
  a pin: it has no picture to warp. A pinned layer composites through the
  compositor — the shortcuts that hand back a source frame untouched refuse it,
  because a pinned layer is not a rectangle and the direct path returns the
  decoded frame.
- **R3b.5** The pin is reachable from the picture as well as from the inspector.
  The viewer draws the quad where the compositor will put it, over the clip's
  transformed box, and each corner has its own handle — dragging one moves only
  that corner, dragging the interior moves all four together. A corner outside
  the frame has its handle clamped inside the viewer so it stays reachable, and
  for that reason a corner drag is measured from where the corner already was
  rather than set to the pointer's absolute position: the two differ by exactly
  how far the handle was clamped, and the absolute form would snap the corner
  by that distance. One gesture is one command, every write states
  `updateCornerPin`, and a drag that never moved commits nothing. Placing the
  corners is a MODE, not a preference: it is cleared when the selection changes
  and refused rather than armed and inert when the selected clip has no pin.
- **R3c** A clip may name a colour that becomes transparent: `ChromaKey { red,
  green, blue, similarity_basis_points, smoothness_basis_points,
  spill_basis_points }`, carried as `VisualSettings::chroma_key`. The matte is
  computed in **chroma, not RGB**, so two pixels that differ only in brightness
  share a matte and an unevenly lit screen still keys; `similarity` is the
  matte's inner edge and `smoothness` widens it into a ramp. Spill suppression is
  a separate control because it answers a different question: the matte decides
  *where* a pixel exists, spill decides *what colour* a surviving pixel is. A key
  with no similarity and no smoothness removes nothing and is stored as absent.
  A keyed layer composites through the compositor; the shortcuts that return a
  source frame untouched refuse it, and preview and export read the same shader.
- **R3g** A **Reset** MUST remove every visual change the panel can make, not the
  subset it happened to know about when it was written: all twelve effect kinds,
  the whole stack (so a bypass mask cannot outlive its entries) and both
  transitions. A reset that writes neutral values for some kinds and leaves others
  alone is a control whose name is a promise it does not keep, and the only honest
  evidence is the saved project afterwards.
- **R3f** An effect's bypass is a property of the **effect**, not of its
  position. The mask is stored as one bit per stack index, so every operation
  that adds, removes or reorders an entry MUST carry the bits with their
  effects: a removal drops that entry's bit and shifts the bits above it down, a
  reorder swaps the two bits, and an in-place value change keeps the bit. A mask
  that drifts is worse than a lost setting, because setting the live effect at
  index 0 to zero while index 1 is bypassed leaves a bit naming no entry (which
  validation then refuses as an unexplained invalid operation) and, with three
  entries, silently switches off the *wrong* effect and reports success.
- **R3p** A glow MUST add the frame's bright part back onto itself, and a grain
  MUST be the same grain on every render.
  - A glow is not a blur: it **adds** light rather than redistributing it, which is
    why it cannot be one pass — the spread copy must be complete before the
    addition starts.
  - Its threshold is a **constant**, not a control: a threshold that can be moved
    down far enough stops being a glow. The knobs are the radius and the amount.
  - A glow MUST never darken a pixel, and a frame whose brightest pixel sits below
    the threshold MUST come out byte-identical.
  - A grain MUST be deterministic in the pixel position, never in the clock: preview
    and export of one moment must agree, and a golden frame must be comparable. It
    MUST be monochrome, and a coarser grain MUST share its value across larger
    cells.
- **R3o** A shaped blur MUST smear along its own geometry, and MUST differ from
  the isotropic blur on the same picture. Three kernels are required, and they are
  three because they answer three different questions:
  - a **directional streak** (`motion_blur`) averages along one line, centred on the
    pixel: the angle decides *orientation*, not travel, because one frame cannot
    know which way the subject was going;
  - a **spin** (`spin_blur`) rotates each pixel about the frame centre, so the
    smear direction at a pixel is tangent to that pixel's own radius and no single
    angle describes the frame; a half turn is the bound, because a fuller sweep
    would average most of the frame into itself;
  - a **zoom** (`zoom_blur`) draws each pixel toward and away from the centre
    along its own radius, so the angle is unchanged and only the radius moves.
    Zooming in and out smear the same radii, which is why one amount describes
    both.

  Each MUST be premultiplied before averaging, for the same reason the isotropic
  blur is: an average over straight-alpha colour pulls transparent neighbours in
  and darkens the smear. Each MUST be the identity at zero, and MUST NOT be a
  re-parameterised gaussian.
- **R3e** An effect stack MUST support switching one entry off without removing
  it. A bypass keeps the effect, its parameters and its position, because the
  point of a bypass is comparing the picture with and without it and then
  switching it back: deleting the entry would lose the values the comparison
  needs. The bypass is a mask over the stack, written whole, and a bit that names
  no entry MUST be refused — a stale bit would silently apply to whatever lands
  in that slot next. A stack whose every entry is bypassed draws exactly what no
  stack draws, so it may take any shortcut a clip with no effects takes; one live
  entry means the frame is processed.
- **R3h** Every effect and transition the renderer draws MUST be discoverable in
  one catalogue, and the catalogue MUST describe what a thing does rather than
  only what it is called. An entry carries an id, a label, a category, a target
  (`clip` or `transition`), a summary, the words a person would search for and the
  value it applies at; searching matches the label, the summary, the category and
  every tag, because a search that only matches labels is a filter. Two further
  rules make the catalogue honest. First, every entry MUST change the picture at
  its own default, so an entry cannot be a button that applies an identity — the
  lane that asserts this is what caught a reference picture on which `vibrance`
  had no effect. Second, an entry's preview MUST be drawn by the same effect path
  an exported frame takes, so a preview cannot promise something the export will
  not do. Applying an entry writes the catalogue's own default and MUST go through
  the same validation and the same command a typed value goes through: a browser
  pick and a hand-typed value may not diverge. The catalogue is data and matching
  policy in `or_core`, so the CLI, the app and a test ask the same question and get
  the same answer.
- **R3i** A saved look MUST carry the grade and never the layer. A preset holds
  the effect stack, its bypasses and the compositing mode; it MUST NOT hold the
  transform, crop, opacity, mask, chroma key, animation, transitions or audio,
  because those describe one clip in one place and a look that carried them would
  reframe every clip it landed on. Applying a preset MUST go through the same
  validation and the same command a typed value goes through, exactly as a
  catalogue pick does. The store lives at one path every surface agrees on
  (`~/.or/presets`, overridable for tests), writes atomically so a preset is
  always the old file or the new one, and refuses rather than repairs: a name that
  cannot be a file, a stack longer than a clip holds, a value outside the range a
  clip accepts, a schema version this build does not understand, and a bypass bit
  that names no entry are each refused with a message that says what to do. A
  preset this build cannot parse MUST be skipped by a listing rather than hiding
  the presets beside it.
- **R3am** An effect's values MUST be reachable by the NAME the catalogue
  publishes for them, not only by the position they occupy in a wire shape. One
  table already declares each effect's parameter names, labels, bounds and units
  (`EffectReference::parameters`), and a caller that has that table does not need
  to know that `Glitch` carries its band through the amount slot and its distance
  through the radius slot. Reading a value MUST answer by name, writing one MUST
  refuse a name the effect does not publish and a value outside the bound that
  name declares, and rebuilding an effect from named values MUST reproduce the
  effect it was read from exactly. The catalogue listing MUST publish, for each
  entry, every control in the SCHEMA's order under the SCHEMA's names together
  with the value that entry would write, on the bridge and in the CLI, because a
  surface that labelled the positional slots from the schema would draw two
  right-looking numbers under the wrong names — and both numbers are legal, so
  the mistake renders a different picture rather than failing. The window MUST
  read an entry's values by name where it has them, falling back to the slots
  only where it does not.
- **R3an** A pitch shift MUST be able to KEEP the recording's formants, and MUST
  NOT do so unless asked. A transposition moves two separable things: the pitch,
  which is the rate the vocal folds open and close, and the formants, which are the
  resonances above it and are what makes one person's vowel distinguishable from
  another's at the same note. A granular shifter moves both by the same ratio
  because it is one operation, and that is what a person reaching for a chipmunk
  voice WANTS — so the default MUST move the formants with the pitch. A shift that
  asks for the correction MUST instead keep the recording's spectral envelope where
  the recording put it, so the pitch moves and the voice still sounds like the same
  person, and the correction MUST NOT change the clip's level: a corrected line that
  jumps in the mix is a worse defect than the character change it replaced. The
  correction MUST NOT introduce delay, because the mix control blends dry with wet
  and a lagging wet path combs against the dry one, and it MUST degrade to no
  correction rather than to silence when its model fails — a model is an estimate,
  and an estimate that produces a non-finite sample is a clip that has gone missing.
  Because the two behaviours are different effects rather than two settings of one,
  the surface MUST say which is in force in words, and the flag MUST be omitted from
  the file when it is off, so a project saved by a build that predates it still
  parses and a shift nobody corrected writes the document it always wrote.
- **R3al** A saved look MUST record the terms it came under, and MUST NOT claim
  terms nobody stated. A look is not always the person's own work — a grade built
  on a bought LUT, a look a colourist suggested, a transition from a template
  pack — and the obligation attaches to the LOOK, so it MUST travel with the file
  rather than living in a conversation: the preset records a licence, an author,
  an origin and what the look was built from. The licence name MUST decide the
  four facts a shipping decision reads (whether a credit is owed, whether a paid
  video may use it, whether a derivative may be made, whether it is share-alike)
  through ONE vocabulary shared by the preset store, the asset library and the
  CLI, because a licence that means two things at two surfaces is not a licence.
  A name this build cannot interpret MUST be recorded with every permission
  CLOSED rather than assumed permissive, and MUST be kept as written so the person
  can look it up. A blank name MUST mean "nobody stated one" and MUST NOT be
  stored as "All rights reserved", which is a claim the person did not make:
  writing the default would make every look a person made look like somebody
  else's restriction. A preset with nothing recorded MUST write no provenance key
  at all, so a file this build saves still parses in a build that predates the
  field, and a file from that older build MUST read as a look that owes nothing.
  A provenance that names an author but no licence MUST be refused, because a
  shipping check that finds one without the other cannot answer. The credit line
  MUST name what the look was built from and its author when both are known, and
  MUST be ABSENT rather than blank when the licence demands a credit the preset
  cannot name — a blank line reads as a discharged obligation. Every surface MUST
  say so where a person acts: the save asks for the terms, the listing carries
  them, a row that owes a credit is MARKED in something other than colour alone,
  and the verb prints the credit it owes rather than a bare success. The same
  obligation attaches to a SAVED CUT: a transition pulled from a template pack
  carries terms, so a transition preset records them in the same shape, through
  the same vocabulary, and is listed and applied with them.
- **R3m** The library MUST remember what a person reaches for, and MUST stop
  offering what it can no longer do. Two lists, both the person's own:
  **favourites**, starred explicitly and never reordered, because a list that
  reorders itself is a list you cannot learn; and **recents**, recorded
  automatically, newest first, capped and unique — using the same effect twice
  moves it to the front rather than filling the list with duplicates. A use is
  recorded only **after** the apply succeeded, so a recent can never be a shortcut
  to a failure. Both lists persist across a restart at one path every surface
  agrees on (`~/.or/usage`, overridable so a test or a journey never writes the
  real history), written atomically. An id the catalogue no longer holds MUST be
  dropped on read rather than kept: a favourite for a withdrawn effect is a button
  that can only fail. A history file that cannot be read or parsed MUST behave as
  an empty history and MUST still be writable, because the alternative is a panel
  that cannot open until a file nobody knows about is deleted. A shortcut tile and
  the same effect's catalogue tile are two widgets, so they MUST carry distinct
  keys.
- **R3n** Motion blur MUST be a streak along one axis of one frame, and MUST say
  so rather than implying a shutter that integrates over time. The renderer is
  handed one decoded frame at a time, so a temporal accumulation would have to ask
  the decoder for frames the timeline may not contain; what an editor's "motion
  blur" control means is the smear a moving subject leaves across the frame it was
  captured in, and that is what this draws. The streak is **centred** on the
  subject — a shutter open for a fixed time smears an equal distance either side
  of where the subject was at the midpoint, and a one-frame streak cannot know
  which way the subject was going, so a direction control MUST NOT promise travel.
  The distance is authored in milli-pixels **of the composition**, so the same
  value looks the same at any proxy size, bounded at 64 px; the angle is
  milli-degrees clockwise from the right. A zero distance MUST be the identity at
  every angle, and a catalogue entry MUST carry a visible default, because an
  entry that applies nothing is a button that does nothing. The kernel averages
  **premultiplied** colour for the same reason the blur does.
- **R3j** A tone curve MUST be a shape, not an offset. A curve is stored as the
  points a person moved (`input:output`, 2 to 16 of them, increasing input) and
  interpolated with a **monotone** cubic: no segment may leave the interval its
  two endpoints define, because an interpolant that overshoots bands a gradient in
  the direction opposite to the one asked for. Four curves exist — master, red,
  green, blue — and **master runs first**, because shaping the picture and then
  correcting the cast is the order the work happens; reversing it would let a
  channel correction undo the shape. Curves run **after** the effect stack (whose
  exposure and temperature are themselves grades, and a curve is the last word on
  the shape) and **before** any transition blends (a transition joins two finished
  pictures, so a curve on the blend is a curve on the join rather than on either
  side). A curve set that changes nothing MUST be stored as absent, and MUST be
  recognised by sampling rather than by point count, so a three-point diagonal
  costs nothing. Every shortcut that skips the visual processor MUST be asked
  about the curves: a graded clip that takes a shortcut exports ungraded.
- **R3k** A lookup table MUST be a `.cube` the project owns and a clip MUST
  reference by name. The tables live in a folder beside the project file
  (`<project>.or-luts/`) rather than inside it, because a 65-point cube is
  megabytes of text and a project with forty graded clips holds one table, not
  forty copies; a name the folder does not hold MUST be refused where it is
  written, so a reference is never a grade that silently renders ungraded. Both
  1D ramps and 3D cubes are read, a 3D cube is sampled with trilinear
  interpolation, and a domain other than 0..1 is refused rather than
  reinterpreted — an HDR domain is a different operation, not a table this build
  can honour. **The table runs after the curves** (a curve shapes the picture,
  the table is the look applied to the shaped picture) and **before** any
  transition blends, and its strength mixes toward the table rather than toward a
  second table, so 50% is the same look applied less. **Every shortcut that skips
  the visual processor MUST be asked about the table the same way it is asked
  about curves**: the fourth time a per-layer decision was invisible to a
  shortcut, so a graded clip taking one exports ungraded while the panel names
  the table. A table at 0% is the identity and MUST keep the fast path.
- **R3l** Colour wheels MUST be three zones — shadows, midtones and
  highlights — each a two-axis colour offset plus a brightness offset, and the
  zone weights MUST sum to one at every luma so a highlight push cannot move a
  black pixel. The two axes are blue↔amber and green↔magenta; both axes at full
  travel MUST be a hue shift rather than a doubled brightness, because the pad is
  a circle and a person who drags to a corner expects a colour, not a brightness.
  A wholly transparent pixel MUST gain no colour: an offset applied to
  premultiplied RGB would invent colour where the alpha says there is none. A
  neutral set MUST be stored as absent. The wheels run **before** the curves and
  the lookup table, and every shortcut that skips the visual processor MUST be
  asked about them.

- **R3ad** A link group is a set of clips that MUST move together. The group id
  lives on the CLIPS, not in a table, so a clip is in at most one group and a
  copy of a clip is in none. Moving any member MUST move every member by the
  same delta, in ONE change and therefore one undo step: a linked move that
  landed as two changes would leave the picture moved and the sound not, which
  is the disagreement a link exists to prevent. A group that reaches a LOCKED
  track MUST refuse the whole move rather than carry the unlocked members and
  leave the rest. Unlinking MUST clear the WHOLE group, not only the clips
  named, because a clip left naming a group of one is a project the engine
  refuses to read. A file naming a group of one MUST be refused when it is
  READ rather than repaired silently, and a group id MUST NOT survive a split
  into two unrelated clips: a split keeps both halves in the group because the
  two halves of one cut are still one performance. A TRIM of one member MUST
  reach the others too, and it MUST land on the same edge TIME rather than the
  same delta: two members starting a frame apart would otherwise carry that
  frame forever. A ripple trim of a member MUST be refused with its own error
  code rather than approximated, because closing the gap would shift every later
  clip on every member's track — clips the person did not select. A group
  reaching a locked track MUST refuse the whole trim, and one undo MUST restore
  every member. Linking a clip that is ALREADY in a group MUST clear the group
  it leaves in the same change: a clip holds one id, so a re-link moves it, and
  a command that moved it alone would leave the abandoned members naming a group
  of one — a project refused when it is read, written by the command that wrote
  it. The strip MUST show WHICH clips move together, not only that each one is
  in some group: a group of two or more loaded members MUST draw one join
  spanning their union, across tracks, because the ordinary link is a picture
  and its sound on two different lanes; a group with a single member loaded MUST
  draw none, because that is paging rather than a pairing. There MUST NOT be a
  per-kind rule: two picture clips and two sound clips link as well as a pair,
  and a restriction the model cannot state would refuse a pairing the engine
  holds.

- **R3ai** An effect whose value IS its identity MUST NOT rewrite the frame, and the
  renderer MUST ask the effect whether its value is the identity rather than keeping a
  second table — a neutral grade measured 13.62 ms a frame at 1920x1080 against 0.21 ms
  for no stack. The identity is per kind (contrast and saturation are gains whose
  identity is 1_000 milli, not zero) and MUST be answered in one place. A fused run MAY
  draw several pointwise effects in one traversal, and MUST be byte-identical to one
  pass each. An out-of-range value MUST be REFUSED even when it would have drawn
  nothing: silently skipping it reports a frame as drawn that the project's rules reject.
- **R3an** Every pass that wraps a neighbourhood effect MUST be banded wherever the
  pixel arithmetic allows it, and the premultiply pair a blur-class effect wraps its
  passes in MUST be banded exactly as the passes are. `premultiply_in_place` returns
  immediately for an OPAQUE pixel, so a serial pair costs nothing on ordinary footage
  and everything on a frame with real partial alpha — which is every title, badge,
  overlay and motion scene. Measured at 1920×1080 on this host: a gaussian over an
  opaque ramp 8.99 ms, the same gaussian over a partial-alpha ramp 15.07 ms; after
  banding the pair, 10.94 ms. Banding MUST NOT change a byte, because each pixel is
  computed by the same expression whatever band holds it.
- **R3al** An adjustment layer whose grade is colour arithmetic MUST be drawn on the
  device, between two pooled targets, so its backdrop never leaves the GPU; a
  readback per boundary measured 21.39 ms a frame at 1920×1080 against 0.47 ms of
  actual grade work. The device drawing MUST be byte-identical to the CPU stack over
  the whole code-value domain, and identity MUST be structural: every scalar is
  derived in Rust by the expression the CPU pass uses, the shader only adds,
  multiplies, rounds half away from zero and clamps, and a value whose derivation is
  not bit-equal across the boundary (`2^stops`, the hue-rotation weights) MUST be
  computed on the Rust side. A boundary the shader cannot draw — a mask, a wheel, a
  curve, a lookup table, and any effect whose requirement has not yet argued for its
  own device pass — MUST send the WHOLE stack down the CPU path: drawing part of one
  grade on each side of the boundary is two definitions of one picture. This list is
  the COEFFICIENT shader's limit and not the device's: a blur, a glow, a clarity, a
  grain, a sharpen and the VHS look each have their own requirement and their own
  pass. Because the graded picture is already a texture, an export MUST
  convert it on the device and MAY pipeline, rather than refusing the frame.
- **R3ao** An effect's stored row MUST carry its controls as a keyed MAP whose keys
  are the schema's own control names, not as a per-kind struct, because a struct makes
  every added parameter a format change the frozen mirror has to follow. A control the
  row omits MUST read as that control's declared NEUTRAL value, and the neutral MUST be
  part of the parameter schema rather than a second table: contrast and saturation are
  gains whose identity is 1_000, posterize's identity is 64, and a hand-kept default
  would drift from the bound it belongs to. A control equal to its neutral MUST be
  omitted from the file, so a row says nothing twice and two rows of one kind MAY carry
  different key sets — the property a struct cannot express. A key this build has no
  rule for MUST be REFUSED by name, and MUST be reported as the work of a newer writer
  rather than as damage: a well-formed row naming a control that does not exist is what
  an older build meets after a newer one adds one. The pre-map spelling
  (`"value": {...}`) MUST still be read, because its keys are already the schema's names;
  a row carrying both spellings MUST be refused rather than let one win silently.

**R3ah** A command that names ONE field of a track MUST change only that field:
  the fader, the pan, the four switches, the bus and the send each default to what
  the track already has, never to a fresh value. Requiring a caller to repeat four
  values in order to change one is itself the reason a wrong value gets passed, and
  a value somebody set that a command never mentioned MUST NOT be discarded. This is
  the same rule the bus and send already had, and it MUST hold for every flag the
  verb accepts.

**R3ag** A transition a person chooses MUST be one they have seen arrive. The
  picker MUST draw the join through the renderer's own transition pass at a stated
  progress, never through an animation authored in the UI — a mock is a promise
  about a picture nobody rendered. The preview MUST be the INCOMING picture going
  through the join, because OR's transitions are a per-layer visibility pass with
  no second input, and the surface MUST NOT describe it as a two-clip blend.
  Progress MUST be in basis points, MUST reach 10 000 on the last frame (a preview
  whose final frame never reaches the whole picture ends every join on a frame the
  export never draws), and MUST be refused rather than clamped outside 0..=10 000.
  An unknown kind MUST be reported, never substituted. A frame that cannot be
  drawn MUST read as a sentence, not a blank tile. The animation MUST run ONE pass
  with a replay control: a loop repaints a docked panel forever and makes
  `pumpAndSettle` time out in every lane that draws the host. Switching the kind
  MUST discard the frames the previous kind drew. BOTH ends MUST be previewable,
  not only the arrival: a clip has two joins, and a row of three controls that
  shows a picture on one side and a list of names on the other teaches a person
  that the departure cannot be seen. The two previews are separate widgets keyed
  by their own end, because they show two different joins of the same clip and one
  shared preview would redraw whichever was chosen last.
- **R3aj** A join MUST be previewable over the CLIP'S OWN PICTURE, and MUST be
  examinable frame by frame. Three clauses, each because the alternative looks
  finished and is not:
  - The frame MUST come from the clip's own source instant (its `source_range`
    start through the clip's speed, reverse and freeze), so a clip trimmed to
    start at 00:12 previews the picture at 00:12. A preview built from a
    reference swatch answers "what does a wipe look like" and not "how does MY
    cut arrive", and a dissolve between two near-identical frames — the case a
    person most needs to see — is invisible in it.
  - The swatch MUST remain the answer ONLY for a clip with no picture at all (a
    title, a caption), where there is no footage to show. Media that cannot be
    decoded MUST be REFUSED and reported, never silently replaced by the swatch:
    a confident picture of footage the export cannot produce is worse than no
    picture. The returned size MUST be the picture's own aspect fitted inside the
    requested box, never the box itself, because stretching a portrait clip into
    a 16:9 swatch shows a join arriving over a frame the export never draws.
  - A drag on the scrubber MUST STOP the pass and hold the frame it lands on,
    and the readout MUST say the frame is held. A tick that moved the frame
    after the pointer left it would examine one frame and show another; and a
    readout claiming the join is still arriving while nothing moves sends a
    person looking for a broken animation. A SAVED preset MUST be previewable
    without being applied — looking and choosing are different acts — and such a
    preview MUST be keyed by the preset's identity rather than its kind, because
    two presets can share a kind and differ in length and curve.
- **R3af** A transition MUST carry an easing, and it MUST shape the progress
  BEFORE the kind draws, so one curve applies to every kind. The easing is
  `linear` (the default, written as NO key), `ease_in`, `ease_out` or
  `ease_in_out`, and every curve MUST leave both ENDS exact (`0` maps to `0`,
  `1` to `1`) because `TransitionArrival` is a contract with the renderer: a
  fade through black must still begin at black, and a curve that moved an
  endpoint would change what a cut starts from. An OUTGOING transition MUST draw
  the complement of the shaped fraction — otherwise an accelerating join at the
  end of a clip decelerates, which is the same curve read backwards. The
  arithmetic MUST live in one place on the domain type and both the preview and
  the export MUST reach it, because a store that kept the curve while the
  preview drew a straight line would pass every domain lane. A saved transition
  preset MUST keep the easing it was captured with: reproducing the kind and the
  length but not the curve applies a join nobody tuned. Direction stays the
  KIND's job — an easing says how fast, not which way — and a curve degree of
  freedom DOES NOT include an authored cubic.

- **R3ae** Deleting a member of a link group MUST unlink whoever is left, in the
  SAME change, so one undo puts the clip back AND re-forms the group. Without
  it the survivor names a group of one, which R3ad makes the file refuse to
  read — so the delete would fail as a storage error naming neither the link
  nor the clip (measured: `STORAGE_FAILURE: project document is invalid:
  project schema version 11 data is invalid`). A ripple delete of a member MUST
  do the same AND close the gap only on the deleted clip's OWN track: pulling
  the other members early would be a desync nobody asked for. Deleting a member
  MUST refuse when any affected track is locked, because the change writes all
  of them. The strip MUST show that a clip belongs to a group: the badge is the
  only place a person can see it without dragging the clip and watching.

- **R3ac** A transformed layer MUST cover a RECTANGLE, at any scale, rotation
  and offset. The three transform shaders (`video_blit`, `blend_layer`,
  `nv12_layer`) draw a two-triangle quad rather than one fullscreen triangle:
  that triangle's hypotenuse lies outside the viewport only at full size, so
  scaling its vertices pulls the diagonal inside the picture and cuts a wedge
  out of the layer. A layer's footprint MUST be asserted by pixel count as well
  as by rectangle, because a triangle and a rectangle can share a bounding box.
  `y_milli_canvas` MUST be POSITIVE DOWN — it is a screen measurement the
  shader negates into clip space — and every placement preset MUST follow it.
  A named placement MUST write the same four transform fields a person types,
  so a chip and a typed value cannot disagree about what X means.
- **R3ab** A saved transition MUST keep its kind as the engine's own wire name and
  its length as an exact rational, never a float: a preset stored as 0.333 s is
  round-tripped differently by the preview and the encoder, and a preset that
  applies a different length than it was saved with is worse than none. A kind
  this build cannot draw MUST be refused on the write path and DROPPED from the
  listing on the read path rather than reinterpreted as a cross dissolve. A saved
  transition MUST be listed with the kind's label and its length, because a chip
  reading only a name does not say what it will do. Applying a preset MUST write
  both the kind and the length it was saved at. Saving MUST read the clip's real
  transition and MUST refuse with a message naming the missing side. The
  transition store MUST NOT share a directory with the effect store.
- **R3ak** A saved transition MUST record WHICH of a clip's two cuts it was
  captured from, and applying it MUST write that cut. A clip's joins are its
  incoming and its outgoing edge; they are different transitions on different
  moments, and the store used to take the side when saving and then keep nowhere
  to put it, so a preset captured from the outgoing cut came back written onto
  the incoming one. The side MUST be the engine's own word — `in` / `out`, the
  same word the CLI's `--which` and the settings fields use — rather than a
  second vocabulary for one fact. A file written before the side existed MUST
  read as the INCOMING cut and an incoming preset MUST write no side key, so the
  reading matches what every earlier build did and a new file stays readable by
  the build before it. A listing MUST say which edge each preset belongs to,
  because two presets can be the same join saved for each side of a clip.

- **R3aa** Pixelate MUST replace each block with the AVERAGE of the pixels it
  covered, not with one corner pixel: a corner sample makes a block's colour
  depend on where the block grid happens to land, so a subject moving one pixel
  repaints every block, while the average moves by the fraction of the block that
  changed. The ALPHA channel MUST be averaged with the colour, because a matte
  pass that keeps sharp block edges on its matte has not pixelated the thing a
  compositor reads. A block of one pixel or less MUST be the identity — the
  smallest legal block is 1 000 milli-pixels and the schema MUST refuse anything
  smaller rather than render it — and the value MUST round-trip through the wire
  shape in the radius slot, which is where `from_wire_values` reads a size from.

- **R3z** A pitch shift MUST transpose a clip WITHOUT changing its length, so a
  resampler is not an implementation of this requirement. It MUST be non-destructive,
  keeping the recorded media and the ability to clear or disable it at any time. The
  shift MUST be bounded by the domain type to two octaves each way, and the mix MUST
  allow the shifted copy to sit under the original instead of replacing it. A shift of
  zero semitones and a mix of zero MUST both be stored as NO stage. A partial write MUST
  NOT reset a shift the caller did not name. The implementation MUST NOT introduce
  amplitude modulation at its own grain rate: a sustained tone through the shifter MUST
  keep a steady short-window level, because a granular shifter whose read heads overlap
  through the whole grain produces exactly that artefact below the shifted tone. Formants
  are NOT separated, so the surface MUST say that a large shift changes the character of
  a voice, and MUST NOT be described as a formant-preserving transposition.
- **R3ar** A shader a person writes MUST be checked against a published contract
  before it can reach a project, and the check MUST happen at the boundary rather
  than at pipeline creation. The language is WGSL, because the renderer already
  speaks it and a second language would be a second front end to keep honest. The
  source MUST parse and validate through wgpu's own WGSL front end (`naga`, reached
  as `wgpu::naga`), so a shader that would fail to compile is refused while it is
  being pasted rather than during a render. It MUST declare `fs_main` as a fragment
  entry point, and MUST NOT declare a non-uniform storage space, a binding outside
  `@group(0)`, a second texture, or anything other than a single-sampled 2D float
  texture and uniform buffers. The size bound is 64 KiB, refused before parsing. A
  refusal names one reason and carries a stable code. What is NOT claimed: a
  validated shader may still fail to COMPILE on a weaker adapter, and that is
  reported as a compile failure because pipeline creation returns an error rather
  than aborting; and `vs_main` is the renderer's own vertex stage, so a user shader
  supplies only the fragment half. The check is reachable by verb as
  `or effects check-shader --source PATH.wgsl`, so a refusal can be inspected
  without opening a project: an accepted shader answers exit 0 with its byte count
  and its bindings, a refused one answers exit 4 with the code and one sentence.
- **R3aq** The un-premultiply that closes a clarity blur MUST NOT be a pass of its
  own. Contrast compares a pixel's luminance with a blurred average, and every pixel
  of the blurred copy is read exactly once by the band that owns it, so the band
  divides its own average back out of premultiplied form first — one traversal fewer
  and the same arithmetic on the same value. The band slices are disjoint, so no
  pixel is divided twice and none is skipped; a layout that overlapped or missed a row
  would divide twice or not at all, which darkens an edge instead of failing, so the
  split MUST stay invariant. Measured by alternating both shapes in ONE process at
  1920×1080 over a partial-alpha frame: 16.37 ms against 16.77 ms, byte-identical.
- **R3ap** A blended layer's backdrop MUST be copied only over the region it reads.
  A render pass cannot sample its own attachment, so the accumulated picture is copied
  into a scratch target first; the blended shader runs inside the layer's scissor and
  reads the backdrop only at the fragment it covers, so a copy bounded by that scissor
  is byte-identical to a full one. The copy MUST use `LoadOp::Load`: clearing is a
  whole-target operation and would write the background into the pixels the scissor
  protects. A layer with no scissor genuinely covers the frame and keeps the full copy.
  Measured at 1920×1080: a blended title carrying the ink scissor the bridge computes
  went from 13.05 ms to 10.71 ms, while the unscissored row did not move. This is NOT
  layer fusing — nothing merges two layers' shaders — and it does not remove the extra
  pass, which is structural.
- **R3au** Adjacent adjustment boundaries whose effects are all pointwise MUST be drawn
  in one device pass, and the result MUST be byte-identical to drawing each boundary in
  turn. A boundary the shader cannot draw, or a run whose union exceeds the shader's
  capacity, MUST stop the run rather than drop an effect; a boundary whose own effects are
  all at their identity MUST be foldable into a run and MUST change nothing. Two LAYERS are
  never merged, because a render pass cannot sample its own attachment.
- **R3ac** A transition MUST evaluate its per-FRAME constants once, outside the pixel
  loop, and MUST NOT use a fused multiply-add for its per-channel blend. Transitions stay
  on the host because a transition blends two pictures rather than one, and a frame that
  arrives for compositing is host pixels. Measured at 1920×1080 on the Debian host:
  hoisting `target * (1 - progress)` took a fade-to-black from 12.643 ms to 12.341 ms, and
  writing the blend as `mul_add` took it to 21.78 ms, because the fused operation disables
  the loop's auto-vectorisation. The fused form is required where two implementations must
  agree (R3ay, R3aa) and forbidden here, where there is only one implementation and the
  vector unit is worth more than the rounding.
- **R3ad** The decision to keep transitions on the host MUST rest on a measurement of EVERY
  kind the enum publishes, not of the ones a lane happened to list. All eleven were measured
  at 1920×1080 on the Debian host, and the spread is the argument: wipe 1.33, barn door 1.29,
  iris 2.45, glitch 2.46, push-left 2.54, diagonal wipe 2.98, cross dissolve 4.13, radial wipe
  5.53, light leak 7.09, whip pan 9.96, fade-through-black 12.57 ms. A device round trip
  costs 4.91 ms of FLOOR before any arithmetic (`OR_CLIP_STACK roundtrip_floor=4.914ms`), so
  seven of the eleven are cheaper than the floor itself — putting them on the device would be
  a loss before the first pixel was touched — and the four that exceed it (fade, whip pan,
  light leak, radial wipe) exceed it by less than the blur family's own margin while needing
  two textures instead of one. A lane MUST enumerate the enum rather than a hand-written list,
  because the list this requirement replaces said "eight kinds" while the enum published
  eleven.
- **R3ab** The VHS look MAY be drawn on the device as ONE pass, and MUST draw
  byte-identical bytes when it is. Every address in it MUST be an integer: the red channel
  is read at `min(column + shift, width - 1)`, blue at `max(column - shift, 0)`, and green
  and alpha are never displaced. The scanline darkening MUST alternate by ROW PARITY, so
  the two row factors MUST be computed on the host and passed in rather than evaluated in
  the shader — a shader that derives its own factor is a second derivation of the same
  number. A shift wider than the frame MUST clamp to the edge rather than wrapping.
- **R3aa** Sharpen MAY be drawn on the device, and MUST draw byte-identical bytes when
  it is. It is a FOUR-pass effect and the passes MUST run in the host's order:
  `premultiply_banded` → two blur legs → the mask → `un_premultiply_banded`. All four
  arithmetic steps MUST be named operations rather than expressions a driver may
  rearrange: the premultiply is `(channel * alpha + 127) / 255` in integers, the
  un-premultiply is `(channel * 255 + alpha / 2) / alpha`, and the mask is
  `fma(gain, sharp - soft, sharp)` against `f32::mul_add` — the addend is the ORIGINAL,
  not the blur, because an unsharp mask adds its difference back to what it started from.
  The blur legs MUST be told the input is already premultiplied (so it is not
  premultiplied twice, which squares alpha) and MUST keep their average premultiplied
  (unlike clarity, whose band divides it out), because the host's sharpen never
  un-premultiplies between the blur and the mask.
- **R3az** Film grain MAY be drawn on the device as ONE pass, and MUST draw
  byte-identical bytes when it is. Its arithmetic is almost entirely integer — the cell's
  value is a wrapping-multiply hash of `(row, column)` — so the hash MUST be written with
  the same constants and the same shift widths on both sides, and the one `f32` step MUST
  be `fma` in the shader and `mul_add` on the host. The strength MUST be scaled once on
  each side by the same expression. A cell's grain MUST be a pure function of the cell, so
  two frames of one project draw the same grain and an export is repeatable.
- **R3ay** Glow MAY be drawn on the device as three passes — isolate the bright part,
  two blur legs, add it back — and MUST draw byte-identical bytes when it is. Two things
  it needs that clarity does not. The threshold is passed in ALREADY COMPUTED, so the two
  sides never derive `GLOW_THRESHOLD_BASIS_POINTS / 10000` differently. And the luminance
  sum MUST be replaced by an explicit `fma` on each side wherever a driver could otherwise
  choose whether to contract: `(v - 128) * gain + 128` fused is 1.4999972 where the
  unfused form is exactly 1.5, one code value apart after rounding, and a device that
  contracts while the host does not is a real defect this project shipped and later
  found. Naming the fused operation on both sides makes them equal by construction.
- **R3ax** Clarity MAY be drawn on the device by the same argument, and MUST draw
  byte-identical bytes when it is. Clarity is a blur plus a per-pixel LUMINANCE
  difference against that blur, so it needs three textures rather than two: the picture,
  the average, and the result. The average MUST arrive still PREMULTIPLIED and the
  division back out MUST happen in the contrast pass with the host's own integer
  expression, because that is where the host does it — a separate un-premultiply pass
  would be the extra traversal the host path already removed. Every value the fragment
  rounds MUST then be clamped to `0..=255`, where `floor(x + 0.5)` and Rust's
  `round` coincide. The one assumption this rests on MUST be stated: that the luminance
  sum `a*x + b*y + c*z` is evaluated the same way on the device as on the host, which is
  measured rather than assumed.
- **R3aw** The pointwise runs on either side of that blur MUST also be drawn on the
  device, in the ORDER the CPU applies them, when every effect before and after the blur
  is pointwise. A stack is applied in order, so a blur computed from the ungraded picture
  is a different effect: the order is the claim, not a detail. A boundary whose blur
  radius is neutral MUST fold its two runs into ONE pass rather than drawing an empty
  blur between them. The plan's pass count MUST be assertable so a lane can tell a drawn
  order from a correct coincidence.
  (The two-blur refusal this requirement first stated is superseded by R3ba: a plan is a
  LIST of steps, so two neighbourhood effects are two stages.)
- **R3ba** A boundary plan MUST be a LIST of steps in the order the host applies them,
  so a boundary holding more than one neighbourhood effect is still drawable. Each step
  is either a run of per-pixel effects, drawn in ONE pass, or one neighbourhood stage,
  drawn by the passes its own requirement already pins. Adjacent pointwise runs MUST fold
  into one step, and a stage whose radius scaled to zero MUST fold its neighbours into
  one run rather than drawing an empty pass. The composition MUST be drawn in the host's
  ORDER, because a stage computed from the ungraded picture is a different effect, and
  the lane MUST assert both halves: the bytes are the host's, and the device drew them.
  A plan costing more than `MAX_PLAN_PASSES` (twelve passes), holding more than
  `MAX_PLAN_STEPS` (eight) steps, or a run longer than `MAX_GRADE_EFFECTS` (sixteen)
  MUST take the host route for the whole stack — a bound, never a silently dropped
  effect. The pass bound is the one that matters, because passes are what the frame
  pays: two four-pass stages with a run on each side is ten and is drawn, while four
  stages is sixteen and is not.
- **R3bb** A test that draws through the shared render device MUST hold the binary's
  render lock for as long as it draws. The application renders under a `Mutex`
  (`PreviewRuntime::render_lock`), so a suite whose lanes composite, poll and map
  readbacks at once exercises a submission shape the product never has: on this host it
  made twelve GPU lanes disagree with their CPU reference at random assertions and
  intermittently crashed the binary outright, and `cargo test --workspace` exited 101
  having counted no failures at all. The device and the guard MUST be returned together
  by one helper, because a rule stated in a comment was met by one test file out of
  eleven; a lane that must prove something about a device it could not create uses the
  unlocked form instead. A lane that binds the guard to `_` drops it and restores the
  race, so the binding is named at every call site.
- **R3av** A box blur MAY be drawn on the device where the picture is already a
  texture, and MUST draw byte-identical bytes when it is. The arithmetic it has to
  reproduce is integer throughout — a running sum of PREMULTIPLIED bytes, divided by
  the clamped window width with half-away-from-zero rounding — so the device gathers
  the window directly and its sum is the same sum. A boundary qualifies when its
  whole effect is ONE live gaussian blur over an otherwise neutral grade with no mask
  and full opacity; anything else takes the host route for the whole stack, never one
  boundary at a time. The radius MUST be scaled into the surface by the same
  expression the host uses, and a zero radius MUST draw nothing at all. A lane that
  only compared bytes would pass while every frame took the host route, so the device
  pass MUST be counted and the lane MUST read the count.
- **R3as** A shader a project holds MUST be drawable over a picture, through the same
  pipeline the preview uses, and the contract it is checked against MUST refuse what the
  renderer cannot bind. Concretely: the checker runs the WGSL front end and validation,
  requires `fs_main`, allows exactly one `texture_2d<f32>` at `@binding(0)` and at most
  one uniform block at `@binding(1)`, and keeps every binding in `@group(0)` — a resource
  at any other number would be a resource the single pipeline layout never binds, so the
  shader would draw whatever the device left there. The renderer assembles the person's
  fragment stage with ITS OWN vertex stage into one module (the only place a user source
  is pasted anywhere, and only after it is checked), builds the pipeline once per source
  behind a cache keyed by that source, and reports a device refusal as the shader's own
  code rather than as a render stage. The cache MUST be keyed by the WHOLE source: two
  different shaders on one device drawing each other's picture is the defect a wrong key
  invites, and a lane draws two shaders in one session to hold it down.
- **R3bc** A shader that declares a uniform MUST be drawable with values from the CLI,
  not only from the renderer's own API. `or effects render-shader` therefore accepts a
  REPEATABLE `--parameter` carrying one number each, in declaration order, bounded by the
  renderer's own slot count (`MAX_USER_SHADER_PARAMETER_BYTES / 4`, sixteen), and refuses
  a value that is not a finite number or a count past the bound with a sentence naming
  `--parameter` rather than a device error. A uniform MUST be declared as a struct: the
  checker classifies a binding by its type, and a bare scalar is outside the contract
  because the buffer holds a block rather than one number. A verb that silently passes
  no parameters is the failure this requirement exists to prevent — every parameterised
  shader drew with zeros while the verb reported success.

- **R3at** A layer MUST be able to name a shader and be drawn with it. Concretely: a
  visual clip's settings carry an optional `ShaderReference { name, amount_basis_points,
  parameters }`; the NAME is the identity, in the project's own held-shader library,
  because `or_core` may not depend on a graphics stack and therefore cannot judge WGSL —
  so a name that resolves to nothing draws the layer unshaded rather than refusing the
  frame, and a shader that resolves and will not compile is reported, because a person
  editing a shader must see why their edit did not land. The parameters are integer
  THOUSANDTHS so two projects edited the same way encode the same bytes, and the renderer
  converts them once. `amount_basis_points` mixes the shader's answer over the picture's
  and the mix happens PREMULTIPLIED, because a straight-alpha lerp pulls the colour of a
  transparent neighbour into a visible pixel and leaves a dark fringe on every soft edge.
  A rebuild of a clip's visual settings that has no control for a shader's parameters
  MUST carry them through untouched, and choosing a different shader or losing the one a
  layer names MUST clear them, because parameters belong to the shader being named.
  A shader a layer still names MUST NOT be removable from the library. The window MUST
  let a person write, edit and remove a shader: the editor offers a starting source that
  defines `fs_main`, refuses to save without a name, and removals are only offered for a
  shader the project holds.
- **R4** A transition duration is positive and no longer than the clip; a
  transition that cannot fit is rejected by validation.
- **R3y** A one-control voice enhancement MUST exist on top of the existing clip
  chain, and MUST be non-destructive: it writes the gate, the voice-enhance stage, the
  EQ and the compressor, and MUST NOT touch gain, pan, fades or automation. Strength 0
  MUST CLEAR those four stages — a reset — while reporting that it adds no stage.
  Strength MUST move every stage in the same direction, never against another. The gate
  MUST be capped BELOW the engine's own limit at every strength, because a gate that
  closes between words eats the consonants, and the same restraint applies to the
  de-esser. Two presets MUST differ in direction rather than magnitude. A mains frequency
  the engine does not notch (anything but 50 or 60 Hz) MUST leave hum removal OFF rather
  than place a filter at an arbitrary frequency, where it would remove a band of the
  voice. The recipe MUST be a pure function of (preset, strength, mains) so a caller can
  show what it would do, and the summary it shows MUST name exactly the stages that will
  run. This is shipped DSP, **not** a learned model, and MUST NOT be described as
  denoising measured against SNR or intelligibility.

- **R3x-bis** A track feeding a bus MUST be able to send a SHARE of itself and
  keep the rest in the master, because "a little of this voice into the room"
  is not expressible by a routing switch and is how every room in use is fed.
  The share MUST be taken from the clip chain's OUTPUT, never by scaling the bus
  buffer afterwards: the chain is not linear (a gate, a compressor and a limiter
  all depend on the level they are fed), so a share applied later describes a
  path that never ran. A track naming a bus and storing no share MUST read as
  FULL, so every project written before sends existed sounds unchanged. A share
  without a bus MUST be refused, and a share above the whole MUST be refused —
  a value outside the range is an ask for something unsendable, not a request to
  clamp. An update that does not mention the share MUST keep it: a fader move
  that silently restored a send to full would change a mix with no message.

- **R3x-ter** A send MUST be able to be taken from BEFORE the track's fader, and a
  track MUST be able to say which of the two places its send leaves from. The
  difference is audible and is the reason a mixer has both: a POST-fader send
  follows the fader, so pulling the track down pulls the room down with it, while a
  PRE-fader send is a parallel TAP — the share leaves from the clip chain's own
  output, so the fader stops deciding how much reaches the bus, and the fader's
  signal still reaches the master in full. A tap MUST NOT be implemented by
  subtracting a dry share from the master: that is a split, and the two are
  identical at a full send, which is exactly the case a careless implementation is
  tested at. A post-fader send MUST remain the default, so every project written
  before this field sounds unchanged. A tap with no bus MUST be refused, and leaving
  a bus MUST clear the tap, because a tap is a place a send is taken from and a
  track with no send has nowhere to take one from. An update that does not mention
  the tap MUST keep it, and an update that moves the tap MUST NOT move the share —
  the two are separate decisions, and a surface that had to set both to change one
  would make the other an accidental value.

- **R3x** A NAMED audio bus MUST exist so several tracks can share one instance of a
  time effect. A track MUST be able to feed at most one bus, chosen on the track and
  not on the clip, and the bus's stages MUST run ONCE on the sum of what fed it —
  never once per clip, because two clips each carrying their own reverb sum two tails
  and produce a room nobody asked for. A bus MUST NOT carry a control that needs a
  timeline position (a fade, a gain curve, a pan curve): it has none, and a control
  that does nothing is worse than a missing one. The bus set MUST be written as one
  value so an undo cannot restore a bus without the tracks that point at it. Removing
  a bus a track still feeds MUST be refused as IN USE, and a track naming a bus the
  project does not hold MUST be refused as NOT FOUND — two different facts, because a
  person reading the wrong one looks in the wrong place. A dangling reference MUST be
  refused rather than quietly returned to the master. The addition MUST be compatible:
  a project with no buses MUST NOT write the key, so an older build opens it. The
  contract is testable: one feed and two identical feeds into one bus MUST differ by
  the ~4x a linear room produces from a doubled input, which a per-clip room cannot
  reach.
- **R3x-quater** A bus's room MUST be editable from the editor, not only from the CLI,
  because a control reachable only from a terminal is not a product control. Changing
  the room MUST replace ONLY the room: a bus's gate, EQ, compressor, echo and chorus
  and its fader and pan MUST survive, since a setter that rebuilt the stages from a room
  would erase them the first time somebody moved a decay slider. The size and damping
  the room already had MUST be kept for the same reason. An unknown bus id MUST be
  refused rather than answered with success, and a malformed one MUST be refused by name.
  The view MUST carry the room's numbers, not only a sentence, so the editor opens at the
  group's own values instead of resetting them on the first write, and a bus with NO room
  MUST offer no room control at all rather than one that would create a room unasked.
- **R3x-quinquies** A bus MUST be able to be muted and auditioned, because the
  work grouping saves is exactly the work a mute saves: pulling three tracks down
  one at a time and putting them back is what a person groups them to avoid. Both
  flags live on the BUS and not on the tracks it carries. A muted bus MUST NOT
  contribute to the mix whatever its stages say, and it MUST keep its stages and
  its feeds, so unmuting restores what was there rather than what a mute would
  have to re-synthesise — the same reason a track's mute keeps its clips. When any
  bus is soloed, a bus that is not soloed MUST be silent, and `muted` MUST win over
  `solo`; the rule mirrors track solo one level up, because a person mixing into
  groups asks the question about a group. The two flags MUST be written only when
  set, so an older build opens the file and a project that never muted a group
  carries no extra bytes. An update that names one field MUST keep the rest: a
  mute MUST NOT move a fader, a room, or a name, and changing a room MUST NOT
  unmute the group — the third place that rule has had to be written. The two
  flags MUST be settable and visible from the editor beside the group they act on,
  and the view MUST carry them as flags rather than as a word inside a summary a
  surface would have to parse back out. The contract is testable: see AC47.

- **R4a** The transition set is closed, typed and reachable: `CrossDissolve`,
  `FadeThroughBlack`, `FadeThroughWhite`, `Wipe`, `WipeDiagonal`, `IrisCircle`,
  `BarnDoor`, `WipeRadial`, `PushLeft`, `Glitch`, `WhipPan`, `LightLeak`,
  `FilmBurn` and `Morph`. Every kind MUST satisfy both ends of its own progress:
  at 10 000 basis points the picture is byte-identical to the source frame, and
  at 0 it is entirely what that kind DECLARES through
  `TransitionKind::arrival` — either an alpha cut (nothing of the layer is
  visible) or a target colour with alpha intact. A reveal that stops one step
  short leaves a permanent stripe at the frame edge; a fade mixed the other way
  round is a fade-in.
  - The declaration is the contract, in one place. The renderer and the test
    both read `arrival()`; the earlier version of the test carried its own list
    of "which kinds fade through a colour", which had to be extended by hand for
    every new kind and was exactly the kind of duplicated table that drifts.
  - Each kind MUST measure what its name claims, so fourteen names are not one
    transition under fourteen labels: a linear wipe ignores the row, a diagonal
    wipe reaches the near corner first, an iris opens from the centre out to the
    corner, a barn door parts in the middle, a radial wipe sweeps by angle, a
    whip pan smears along its travel direction rather than translating, a light
    leak adds warm light from two off-centre sources, a film burn destroys the
    frame from one side leaving scorch, and a morph displaces the picture inward
    while it dissolves.
  - `Morph` is named for what it does and no more: it is a travelling
    displacement plus a dissolve, **not** an optical-flow morph, because the
    renderer is handed one composited picture at a time and has no motion field
    to warp with. Calling it an optical-flow morph would overclaim.
  - `Glitch` MUST be deterministic in the progress: the same progress draws the
    same bytes, because a random displacement would make preview and export
    disagree on every frame.
  - The names a caller may write MUST come from one list. The CLI, the bridge
    and the inspector's picker all read `TransitionKind::wire_name`/`parse`/
    `ALL`; a picker that enumerates its own copy drifts, and a value it does not
    know is a runtime assertion rather than a rendering bug.
  - Picking a transition MUST write it: the update carries the kind and a
    duration together, and both fields are marked modified by the pick. A pick
    that changes the field but not its flag reads as applied on screen and
    leaves the project untouched.
- **R5** Animation is per channel: opacity, x, y, scale x, scale y, rotation.
  Each channel holds at most 64 keyframes (`MAX_KEYFRAMES_PER_CHANNEL`), strictly
  increasing in time, inside `0..=clip duration`, with values inside the channel's
  bound.
- **R5a** Motion tracking MUST be an ordinary animation, not a second kind of
  state: following a clip writes `x_milli_canvas` and `y_milli_canvas` keyframes
  through the same `timeline.clip.update` command an inspector edit uses, so a
  tracked clip dirties the project, bumps the revision and is undone by the same
  one press. It MUST replace those two channels and MUST NOT touch the other
  nine, because those are things the walk has no opinion about.
  - The walk reads the picture, not the proxy: frames come from the clip's own
    media through the clip's own source-time mapping
    (`source_range.start`, speed, reverse, freeze), so a trimmed, sped-up or
    reversed clip is followed where it actually plays.
  - The sample rate MUST be the sequence's frame rate. A sequence that declares
    none is REFUSED rather than sampled at an invented rate, and only a video
    track is accepted: a text or caption clip has no picture to follow.
  - A picture is measured against the frame before it and the shifts are
    accumulated. Measuring every frame against the first one is refused in
    design, not merely unwise: the shift then grows without bound, so a clip
    that pans past the search radius stops tracking halfway through, and the
    cost of the search would grow with the length of the clip rather than with
    how far one frame can move.
  - A frame that cannot be read MUST break the chain rather than be measured
    across: the frame after a gap becomes a fresh reference, and the gap is
    reported. Inventing continuity over a hole is worse than admitting it.
  - A picture that does not move MUST produce a flat channel and succeed. "The
    picture did not move" is an answer, not a failure; reporting it as an error
    would teach an operator that the control is broken.
  - Source pixels MUST be converted into canvas units through what the layer
    actually draws — its visible source extent after crop, times its scale —
    and never through the canvas size. The renderer stretches a layer's picture
    across the canvas at identity, so the canvas cancels out of that
    conversion, and a conversion that divided by the canvas would only be right
    for a clip that happened to be canvas-sized, uncropped and unscaled. The two
    axes do not share a divisor: a milli-unit is a thousandth of the canvas in
    its OWN axis.
  - The vertical channel MUST be negated at exactly one place, because
    `y_milli_canvas` grows upwards while a picture's rows grow downwards.
  - A walk MUST yield at most `MAX_KEYFRAMES_PER_CHANNEL` keyframes (R5). When
    it measures more frames than that it MUST drop the frames it was least sure
    of, keeping the first and the last, rather than sampling uniformly: a
    uniform sample drops exactly the frames a person would want to fix by hand.
  - Stabilising MUST write the correction that puts the picture back on the path
    the camera intended, and its direction MUST be proven by a steadier PATH —
    the corrected positions must have less frame-to-frame travel than the raw
    ones. Corrections are by construction the negative of the shake, so a lane
    that asserts smaller corrections, or less jitter in the corrections, asserts
    a tautology.

- **R5b** The stylize looks — glitch, edge detect, sketch and VHS — MUST be
  ordinary `EffectReference` variants, so each one reaches the project through
  the same `timeline.clip.update` an inspector edit uses, carries its schema in
  the one `parameters()` table, and appears in the effect library, the CLI's
  flag ladder and the inspector without a second write path.
  - A look that displaces pixels MUST be a function of the PIXEL and the effect's
    own numbers, never of a clock or a random seed taken at draw time. A glitch
    that moved between two draws would make the preview and the export disagree
    about a project that never changed.
  - The glitch MUST displace whole bands of uniform height, each band by its own
    amount, and the band height MUST be expressible smaller than the picture:
    a band control whose smallest value covers the whole frame offers one band
    and cannot draw a fault at all.
  - Edge detection MUST use a gradient whose magnitude is close to
    rotation-invariant — the Sobel operator, not a pair of axis differences. A
    pair of axis differences draws a diagonal edge `sqrt(2)` times as hard as a
    vertical one, which reads as an outline that thickens in the corners.
  - The sketch MUST be the same measurement read the other way, so its pencil
    lines fall where the detector's edges are rather than in different places.
  - VHS MUST move the colour channels against luma and leave luma itself where
    it is: a whole-picture shift is a slide, and it is what a defect looks like
    when a "retro" effect is built out of one.
  - Every one of these MUST report a neutral value through
    `changes_the_picture()` and MUST be removed from the stack rather than
    stored when the CLI is given that value.

- **R6** Keyframe time is an offset from the clip start, so trimming the head
  keeps keyframes attached to the picture they animate, and a seek samples the
  same value in preview and export.
- **R6a** Every edit that re-cuts a clip — split, trim, roll, slide, overwrite
  insert, speed change, a shorter title, and ducking's segmentation — **rebases**
  the animation, the transitions and the audio fades onto each piece it produces
  instead of copying them verbatim, and the edit is never refused because they no
  longer fit. A piece paints, at every instant it covers, the value the original
  clip painted at that same timeline instant; a cut through an eased ramp keeps
  ramping, and a piece that holds one value of a curve keeps that value as a
  single keyframe rather than falling back to the clip's static field. The two
  links that touch a piece edge can be partial segments, and an easing is
  anchored to its own segment's endpoints, so re-anchoring one over a shorter
  span bends it: such a link is subdivided into straight pieces, within the
  channel's 64-keyframe bound, until it tracks the original curve to within one
  thousandth of the channel's own travel — the same thousandth the sampler
  already quantizes time to. A pin sampled from an overshooting easing
  (`ease_out_back`, `ease_out_bounce`) is clamped into the channel's legal range,
  because a keyframe outside it makes the clip its own validator rejects; and a
  channel at the bound drops interior points rather than its closing pin, so the
  last frame a piece shows is never silently changed. A piece
  owns a transition or a fade only for the clip edge it still has: a cut invented
  inside a clip moves that edge to the neighbouring piece, and a transition or
  fade longer than the piece is shortened to it. Effects are static grades and
  stay on every piece. A caller that sends a *different* settings payload is
  making a deliberate settings edit and keeps the strict bounds of R2, R4 and R5;
  only a payload identical to the clip's own means "this is a timing edit".
- **R7** The seven easings are a closed set with stable wire names: `linear`,
  `ease_in`, `ease_out`, `ease_in_out`, `ease_out_back`, `ease_out_bounce`,
  `constant` (a hold that steps at the next keyframe).
  Interpolation may overshoot the target on `ease_out_back`; opacity and scale are
  clamped at render time.
- **R8** Before the first and after the last keyframe a channel holds the nearest
  value; an empty channel falls back to the clip's static value.
- **R9** A project with no animation serialises without the animation field, and a
  project written before keyframes existed opens unchanged.
- **R10** Applying a preset, Stagger on one clip, or a manual keyframe edit is one
  ordinary command and one undo step; Stagger writes each clip as its own
  animation command so one undo removes that clip's keyframes.
- **R11** Stagger refuses to truncate an entrance: a clip too short for its delay
  plus a 50 ms minimum entrance is left unchanged, and the confirmation states how
  many clips were skipped.
- **R12** The animation clipboard lives in the process only and is never written
  to the project; Paste replaces only the channels the copied animation has.
- **R13** Ducking splits the music clip at every overlapping voice boundary, sets
  the overlapping segments to the chosen level (default −12 dB, accepted range
  −96 000…−1000 millidecibels), and produces one revision, one history entry and
  one undo step however many segments it creates. A voice track may be an audio or
  a video track.
- **R14** Ducking refuses a voice clip that does not overlap the target, and
  leaves project state untouched.
- **R15** Noise reduction is canonical clip state that survives save, reopen,
  export and one undo step per change. The DSP is a peak-keyed expander with one
  gate per clip, applied at decode before gain, pan and fades, and the streaming
  mixer keeps gate state across blocks so a hiss tail is not re-opened per block.
  The gate map belongs to the export, not to a block: a mixer call that rebuilds
  it starts every clip at unity gain on a peak learned from its own first samples,
  which re-opens exactly the tail this rule protects.
- **R16** Preview and export apply the same settings through the same evaluation
  path: a difference between them is a defect, not a tolerance. Agreement is
  measured, not assumed: the effects that preview and export share are checked by
  unit tests that pin the exact pixels of a typed effect and by the compositor
  parity lane that compares the two output layouts. Two defects were found and
  fixed under this rule on 2026-11-13 — a blur that averaged straight-alpha colour
  and so dimmed a white glyph to 56 % of its luminance, and a type scale that
  ignored the render canvas and made a 4K project's preview draw titles at twice
  their exported size. Both are now pinned by tests that fail without the fix.
  An effect whose cost is measured separately from its correctness is a
  measurement gap, not a tolerance.
- **R16a** Every authored quantity that is a length is expressed in the
  composition's pixels, so it scales with the canvas: a blur radius of 4 px
  covers the same share of the frame at 320 wide as at 160 wide, because it is
  the same distance across the same picture. Applying a length unscaled to a
  canvas of another size is the type-scale defect of R16 in a second costume and
  is measured the same way — a 4 px radius left an 8 px ramp in both canvases
  before the fix, 2.5 % of the frame at 320 wide and 5.0 % at 160. A length that
  scales below one pixel still applies at one pixel, so a small canvas cannot
  silently drop an effect the project asked for. Colour grades are unitless
  multipliers and do not scale.
- **R17** Colour assumptions are fixed: SDR delivery is Rec.709 / sRGB with
  linear-light working space and premultiplied-alpha compositing; VP9 export
  converts bounded BGRA to YUV420P tagged BT.709 limited range. HDR is out of
  scope until a spec states otherwise.
- **R18** Audio DSP belongs to `or_audio`, never to a Flutter widget; a widget
  that shapes samples is a defect.

## Data model and invariants

- `VisualSettings { transform, crop, opacity, blend, animation, effects,
  transition_in, transition_out, audio }`; `AudioSettings { gain_millidecibels,
  pan_basis_points, fade_in, fade_out, noise_reduction_decibels }`.
- `blend` is `BlendMode`, whose variants map to a stable wire name and to the
  compositor's own code (`Normal` 0 … `SoftLight` 9). The bridge carries that
  code plus an `update_blend` flag, so a caller that only moves the picture never
  rewrites the mode.
- `chroma_key` is `Option<ChromaKey>`; absent means no key and is omitted from
  the file. The compositor's uniform carries the key colour already converted to
  the CbCr space the shader computes a pixel's chroma in, so the two numbers are
  directly comparable and one conversion cannot drift from the other.
- `mask` is `Option<Mask>`; `Mask` holds `shape: MaskShape`, centre and size in
  basis points (width and height 1–20 000, so a mask may be larger than the layer
  to slide across it), rotation within ±360 000 milli-degrees, feather 0–5 000
  and `inverted`. Absent means no mask and is omitted from the file. The
  compositor's uniform carries the shape code, so `0` (no mask) makes the shader
  return full coverage rather than branching around a missing bind group.
- A visual clip carries the audio of its own media; text and caption clips never
  contribute audio and keep the default settings.
- Fade times are non-negative and fit inside the clip.
- An empty animation is omitted from the file; a present animation is entirely
  inside its bounds.
- Effect references are ordered and typed; neutral values clear an effect rather
  than storing a no-op.

## Component responsibilities and contracts

- `or_core` owns the values, bounds and validation, and the duck command. It must
  not depend on the renderer or on FFmpeg.
- `or_render` applies transform, crop, opacity, blend, effects and transitions
  at composition time and samples animation through `ClipAnimation::sample`.
  A `Normal` stack draws straight into the target with hardware alpha blending;
  a stack holding any other mode accumulates in a pooled target and, before each
  blended layer, copies the accumulation so the shader can read it as the
  backdrop. That shader composites itself and the pass therefore runs with
  hardware blending off. An all-`Normal` stack pays nothing for this.
- `or_audio` owns gain, pan, fades and `NoiseGate`; `or_app_bridge` owns the
  streaming mixer that keeps gate state per clip across blocks.
- `or_cli` exposes `timeline set-clip-visual`, `set-clip-audio`,
  `set-clip-playback`, `add-keyframe`, `clear-animation` and `duck-clip`, all
  writing through `timeline.clip.update` so a CLI edit cannot produce state the UI
  rejects.

## Errors, cancellation and recovery

- Any rejected command leaves the clip, revision and history untouched.
- Ducking on a non-overlapping voice clip is refused with the reason and no
  partial split.
- A clip update that carries both picture and sound is one revision and one undo
  step; a view that omits the audio half leaves the clip's sound untouched.
- Keyframe validation failures name the channel and the violated bound rather
  than failing generically.

## Performance and resources

- Keyframe sampling is per frame per animated channel and must stay inside the
  compositor's frame budget; the frame loop samples from clip-relative time with
  no allocation per frame.
- Keyframe count per channel is capped (R5), so animation cost per clip is
  bounded.
- The noise gate runs per block in the mixer; on the cached export path it runs
  once over a decoded clip. Either way one gate instance covers the whole clip, so
  the per-block cost is a multiply per sample and not a re-learning of the peak.
  The mixer requirement is the audio deadline in
  [audio-mixer spec](../../components/audio-mixer/spec.md) R1, not a second budget
  invented here.
- No measured end-to-end animation cost is claimed: the recorded numbers cover the
  noise gate's audible effect, not its CPU cost under load. That gap is listed in
  the test mapping.

## Cross-platform behaviour

- The same settings and the same evaluation path apply on macOS, Linux and
  Windows; there is no per-platform effect or audio branch.
- Noise-gate behaviour was verified end to end on the local macOS host only;
  identical audibility on Debian and Windows is **UNVERIFIED**. Debian's audio
  device path itself is now verified (device, clock, callback deadline, bit-exact
  loopback signal) and a recovered-xrun false alarm was fixed as a result — see
  [linux README](../../../platforms/linux.md) — but that host has no
  transducer on its selected output route, so audibility stays unproven there for
  a reason unrelated to this component.
- Hardware effects are out of scope; a software fallback must produce the same
  result as any accelerated path, and none is claimed today.

## Acceptance criteria

- **AC1** A clip with transform, crop, opacity, an effect, a transition and audio
  settings round trips through save and reopen unchanged.
- **AC2** An out-of-bound value in any field is rejected by the command with no
  state change.
- **AC3** A keyframed channel samples identically in preview and export at the
  same clip-relative time, including after a head trim.
- **AC4** Every easing round trips its wire name, and a project without animation
  serialises without the animation field.
- **AC5** Validation rejects unsorted, out-of-range, past-the-end and
  over-64-keyframe tracks.
- **AC6** Applying a preset writes ordinary keyframes in one undoable command, and
  one undo removes them.
- **AC7** Stagger skips a clip too short for its entrance and reports the count.
- **AC8** Ducking a music clip under a voice clip yields one revision and one undo
  entry, and the result is ordinary clip gain.
- **AC9** Ducking under a video clip's own soundtrack behaves like an audio voice
  track.
- **AC10** A 3 s tone followed by 7 s of hiss with 18 dB reduction keeps the tone
  level and lowers the hiss by ≥15 dB in the exported file.
- **AC11** On the streaming (no audio cache) export path, the hiss after a burst
  stays gated across a block boundary: the tail through one gate map is at most a
  tenth of its open energy, and a map rebuilt per block is more than four times
  louder — the two runs in the same test differ only in the map's lifetime.
- **AC12** The cached and streaming export paths produce the same audio for the
  same project. `OR_EXPORT_AUDIO=streaming` exists so both are reachable from one
  binary: without it the streaming mixer could only be exercised by a project
  whose decoded audio exceeds the cache budget, which is why the gate defect above
  survived a release. Measured at `101d1f15` on a gated three-second project, the
  decoded audio hashes are identical.
- **AC17** A clip's mask hides exactly the part of the layer it names: a
  rectangle keeps its own side and reveals what is under the other; an ellipse
  narrows away from its centre row; an inversion cuts a hole with the same
  geometry; a feather turns the boundary into a gradient instead of a cut; a
  rotation turns the shape's edges; and the default mask changes no pixel. The
  exported file carries the same picture as the viewer, because both read the
  one compositor.
- **AC17b** The mask can be placed on the picture and the value that leaves the
  viewer is the value the compositor already draws: the drawn shape's corners
  ARE the shader's region under the same rotation, because both derive them from
  the one `Mask` in layer space rather than each computing a rectangle; a drag
  on the shape writes only mask fields (a clip at x 300 scale 800 still reads x
  300 scale 800 afterwards) and states `updateMask`; a drag that never moved
  commits nothing, so selecting a clip cannot become an undo entry; a disabled
  overlay ignores the pointer. `apps/or_app/test/viewer_mask_overlay_test.dart`
  names the geometry, the write and four gestures.
- **AC17c** The pin that is drawn is the pin that is composited: `homography()`
  carries each of the four corners onto its own point, so the quad the viewer
  outlines and the quadrilateral the vertex stage warps are the same four
  points; the identity pin is byte-for-byte the identity matrix and an unpinned
  layer takes exactly the arithmetic it took before, so adding the primitive
  costs a `Normal`, unpinned layer nothing. A drag on one corner moves that
  corner and no other; a drag on the interior moves all four by the same delta;
  a drag that would fold the quad commits nothing; a drag that never moved
  commits nothing; a disabled overlay ignores the pointer; a clip with no pin
  draws nothing at all.
  `apps/or_app/test/viewer_corner_pin_overlay_test.dart` names thirteen of
  these, and `crates/or_render/tests/corner_pin.rs` names the render side.
  The inspector's own path is driven too, because a section can render eight
  fields and never set the flag that writes them:
  `apps/or_app/test/widget_test.dart` "a corner typed into the inspector is a
  pin the file keeps" clicks `inspector-corner-pin-enable`, checks the fields
  seed from the frame (0 % and 100 %), types 25 and 75 into the two top X
  fields, applies, and reads `updateCornerPin: true` with
  `topLeft.xBasisPoints == 2500`, `topLeft.yBasisPoints == 0` and
  `topRight.xBasisPoints == 7500` off what was sent; then
  `inspector-corner-pin-none` clears it and the next Apply writes no corners.
- **AC18** A masked layer never takes a path that returns the source frame
  untouched, and the identity mask does not cost the fast path.
- **AC19** A chroma key removes its colour and keeps everything else: the keyed
  colour is transparent so the layer underneath shows; a distant colour survives
  with full opacity; a dark and a bright version of the key colour both key out
  (the matte is in chroma, not RGB); a wider similarity removes more; an inert
  key changes no pixel; and spill suppression reduces the keyed hue in what
  survives without making it transparent.
- **AC20** A keyed layer never takes a path that returns the source frame
  untouched, and a key that removes nothing does not cost the fast path.
- **AC15** A clip's blend mode is what the compositor draws: at full opacity the
  composed pixel is the mode's formula on the backdrop and the layer, within one
  8-bit step; a mode above a half-transparent layer mixes by that alpha; a mode
  in the middle of a stack reads the layers under it and does not disturb the ones
  above; and the RGBA and NV12 readbacks agree on that picture within 30 dB. A
  mode that behaves as `Normal` fails these, which is the failure that matters:
  the arithmetic is visible in the file, not just in the widget.
- **AC16** A layer that names a blend mode never takes a shortcut that returns a
  source frame untouched — not the covering-clip fast path and not the NV12
  layer path, whose shader has no backdrop binding. Preview and export both
  decode such a layer as RGBA and composite it.
- **AC14** A blur covers the same share of the frame at any render size: a 4 px
  radius on a 320-wide canvas and on a 160-wide canvas leaves ramps of the same
  length *relative to the frame*, and the half-size render uses the smaller
  kernel. At unity scale the radius is unchanged.
- **AC21** Every effect in the closed set draws what its name says, and the
  arithmetic is pinned by a golden frame rather than by inspection: exposure is a
  multiplier that saturates (a `+1 000` milli-stop doubles 32 to 64 and clamps
  128 at 255, and the same stop leaves 0 at 0); temperature lifts red and drops
  blue on the same grey by a quarter of the value and tint drops green while
  lifting red and blue; vibrance gains a nearly-grey pixel more chroma than an
  already-vivid one and cannot change a pure grey; a vignette at 2 000 milli
  leaves the centre pixel untouched, darkens all four corners equally and less at
  an edge midpoint than at a corner; four posterize levels land on 0, 85, 170 and
  255 with white staying white; a hue rotation of a full turn returns red to red
  and cannot change a grey; a sharpen leaves a flat interior alone and darkens the
  dark side of an edge while lightening the light side. An exported file confirms
  the two that are easy to get wrong end to end: `+1` stop on a flat 40 leaves 80
  in the decoded frame, and a full vignette leaves the centre pixel at its
  ungraded value while the corner reads 0.
- **AC13** A reversed clip plays its picture backwards and **silent**. The flag
  is picture-only: the mixer walks a decoded window forwards, so a soundtrack
  under a backwards picture would contradict the timeline. The clip
  keeps its content and its audio settings, so `reversed: false` restores the
  sound with no audible change, and undo/redo of the reverse command behaves
  like any other clip edit. Preview and export agree because both read one
  program, and there is no second place a reversed clip can still be heard:
  a media clip on an audio track is silenced by the same rule. The disclosure is
  part of the criterion — a reversing action on a clip whose media carries audio
  MUST state the consequence and confirm before it applies; a clip with no audio
  stream applies straight away. Cancelling writes nothing, so it moves neither
  the revision nor the history.

- **AC23** A write that names part of a clip's visual settings changes only
  that part. Moving, scaling or rotating through the viewer — a drag, a handle,
  or an arrow-key nudge — stores the position it names and leaves the mask, the
  blend mode, the chroma key, the curves, the wheels, the lookup table, the
  adjustment and every grade exactly as they were, including when the clip holds
  all of them at once. The same holds for Reset in the opposite direction: a
  reset clears everything the clip can hold, so no curve, wheel, table, mask,
  key, blend or effect survives it. The rule is enforced where the value is
  derived: `ProjectTimelineVisualSettings.copyWith` is the only way to derive one
  value from another, a source-scanning lane fails if a field is added to any
  value class without a parameter there, and the bridge's `update_blend`,
  `update_mask` and `update_chroma_key` flags carry the caller's opinion rather
  than being asserted by the app.
- **AC24** The same rule holds for a clip's audio. The volume slider states one
  number: moving it stores the gain it names and leaves the pan, the fades, the
  noise reduction, the EQ, the compressor, the echo, the gain and pan curves, the
  voice enhancement, the room, the doubled voices and the shift exactly as they
  were, in memory and in the saved file. The stages whose write is "stating them"
  — voice enhancement, reverb, chorus and pitch — are carried by the value the
  slider read, not asserted by the gateway, so a fader move states none of them.
  A stage the panel no longer shows is still removed, because the panel states
  all four.
- **AC25** The blur passes MUST be byte-identical to a direct sum over the same
  window at every radius and frame size, INCLUDING the sizes where a line is too
  short to have an interior — the form that walks a line in three stretches
  changes which index each position reads at, so the switch between the stretched
  and short-line paths is itself a boundary to test at `2r+1`, `2r+2`, `2r+3` and
  a comfortable width, for several radii. Measured after the change at
  1920x1080 on the M5: an 8 px gaussian 12.87 → 9.63 ms and clarity
  18.04 → 13.97 ms, from writing each row and sliding its window in the same
  traversal rather than in two.

- **AC26** A catalogue entry writes into the field whose label it names, in
  that label's unit. The entry carries the model's stored integers
  (`amount_milli`, `radius_milli`, `levels`) and each field reads back with its
  own factor — pixels ×1 000, a percentage of a milli amount ×10, a percentage of
  a basis-point amount ×100, a count as itself — so the mapper is the one place
  the two units meet and every arm must round-trip to the catalogue's own
  default. The blur and sharpen radii divided by 100 while their read-back
  multiplied by 1 000, so picking "Gaussian blur" from the library filled
  `Blur (px)` with `40` for a 4 px radius and applying it drew a 40 px blur; the
  five basis-point amounts had the same defect in the other direction, writing a
  number ten times the label so Apply refused the value as out of range rather
  than drawing it. An entry with no field of its own (a transition) writes
  nothing and says so, rather than filling whichever field came first.

- **AC27** Every effect a clip can be given, a track can be given, and through
  the same words. The track's CLI surface read four effect flags where the
  clip's read twenty, so a grade the inspector offered on a track had no way in
  from a terminal; the two readers now share one ladder
  (`apply_effect_flags`), which also gives the track `--bypass KIND`. Naming
  one effect never resets the effects beside it, a switch beside a grade does
  not reset the stack, and `--clear-effects` has the same position in the read
  order on both surfaces.

- **AC28** A pick from the effect library applies the entry the person picked,
  or nothing — never a different entry. The catalogue is re-read at the moment of
  the pick (its amount is the catalogue's own default), so the id can be absent
  from that answer; an id the answer does not carry is refused with a sentence
  naming it, a read that fails is refused with a sentence naming the failure, and
  the stack is left exactly as it was. A surface that resolves a catalogue id
  twice MUST NOT fall back to a neighbouring row, and MUST NOT throw on an empty
  answer. The dialog scrolls, so a notice line cannot push the library out of the
  window it is drawn in.

- **AC29** Naming one effect on a clip puts exactly that effect on the clip, for
  every effect the build can build. The walk that appends an unstated effect to
  a stack MUST read the same set of kinds that the writer can name; a table that
  stops one kind short MUST fail a lane rather than answer success and store
  nothing. A caller that names one kind MUST NOT disturb the effects it did not
  name, and a caller that changes one effect's value MUST replace that entry and
  keep its neighbours.

- **AC30** The app's own list of effect kinds is the engine's list, not a copy
  that may fall behind it. A catalogue id the inspector cannot map to a kind
  MUST NOT be the reason a pick writes nothing: `modifiedEffects` is the only
  thing that tells the bridge the caller named an effect, so a pick that marks
  nothing MUST fail a lane. The two directions — id to kind and kind to id — MUST
  agree, and the order MUST be the engine's wire order, because the enum's index
  IS the kind code the bridge numbers. A stack row MUST be labelled with a word
  and never with a kind code: "Effect 20" names a number nobody chose. A lane
  reads the engine's `wire_name` out of source, so the next kind added to the
  engine fails this criterion without anyone remembering to edit the copy.

- **AC31** A pass that splits a frame across threads MUST produce the same bytes
  as the same pass on one thread, for every band count it can choose. The
  comparison MUST be byte-exact and MUST cover a frame whose width is prime and
  taller than the band count, so a remainder band is always present; and the row
  pass MUST be checked on a band's ORIGIN rather than only on its size, because
  a smaller band that still covers every row exactly once is not a defect. A
  small frame MUST stay on one band rather than be handed to a thread that costs
  more than the work, and the fan-out MUST be capped so an export that already
  rasterises one worker per core is not oversubscribed.

- **AC53** A FUSED pointwise run MUST band across rows like the per-effect passes
  it replaces, and a single pointwise effect MUST be drawn by that same banded run
  rather than by a second serial call site: fusing existed to save memory traffic,
  so a five-effect stack cost five threads' worth of nothing and measured 61.11 ms
  at 1920×1080 against 8.76 banded, while ONE brightness alone — which never enters
  the fused path — cost 14.54 ms until it was routed through the same run (3.59 ms).
  A lane MUST pin a hash the serial pipeline produced for BOTH stacks, because the
  two take different code paths and a change to one is invisible to the other.

- **AC52** A per-pixel pass that reads only the pixel in front of it and writes only
  the pixel it owns MUST band across rows, even when the pass is not a blur: the
  glow's threshold walk (20.94 → 3.16 ms at 1920x1080) and its combine walk
  (12.10 → 3.08 ms) were the two serial halves of an effect whose banded blurs in
  the middle were never the expensive part, and the VHS displacement went 17.47 →
  3.08 ms. A pass whose pattern depends on the ROW INDEX MUST be told the index of
  its own first row, and a lane MUST prove that by driving the shipped function at
  more than one band count AND pinning a hash the serial pass produced before the
  split existed — a band that counted from zero draws a picture that still looks
  like VHS, or still has a scanline pattern, while being a different picture.

- **AC51** A value that is a pure function of a CHANNEL CODE, or of a CELL OF THE
  FRAME, MUST be computed once per frame or per cell and never once per pixel: the
  shadow/highlight curve is a 256-entry table filled from the identical expression
  (52.96 → 1.14 ms at 1920×1080, byte-identical), and the grain's cell value is a
  hash evaluated where it is used rather than memoised in a map keyed by the cell
  (59.20 → 21.12 ms at step 2, byte-identical). A lane MUST compare the shipped
  pass against an ORACLE OVER ITS WHOLE INPUT DOMAIN — every one of the 256 codes,
  or every cell of a frame — because two calls of the same pass at different band
  counts run the same read and cannot see a read that is wrong; and a mixer whose
  constants decide every grained frame MUST be pinned to values captured from the
  shipped code rather than recomputed beside it. A per-pixel pass MAY then band
  across rows, and its lane MUST drive the SHIPPED function at more than one band
  count rather than reimplementing the walk, because a reimplemented walk agrees
  with its own copy of the defect.

- **AC50** A pooled compositor target MUST NOT be returned to the pool while the
  thread that checked it out is still recording into it: another thread compositing at
  the same moment checks it out and is overwritten, which is a blended frame silently
  losing its backdrop — observed once on the Windows gate as
  `darken_and_lighten_pick_per_channel` returning the picture BEFORE the blend, and
  measured at roughly one frame in four thousand. Every target a segment checks out
  MUST be held until after that segment's submit. A lane MUST assert the ORDER rather
  than race for the defect, because a race that fires once in four thousand frames
  leaves a broken build green most runs — measured: eight runs of a racing lane caught
  it once. The recording mark the counter reads MUST be cleared by a guard rather than
  by a statement after the submit, so that a future error path inside a recording cannot
  leave a thread marked and turn the counter into an accusation of correct code; and a
  comment MUST say where the guard earns its keep instead of pretending a lane proves
  it, because no error path is reachable there today.
- **AC49** A transition that reads only its own rows and writes only its own pixels
  MUST be banded across rows, because it is a frame-wide serial pass in a renderer
  that bands every other one: measured at 1920×1080 on a single binary, the whip pan
  went from 41.70 ms in one thread to 6.30 ms with sixteen bands and the radial wipe
  from 20.08 to 3.96. The expression inside a band MUST NOT change to make it faster
  — the radial wipe keeps its `atan2` for exactly that reason, because a
  precomputed-sine sector test was measured to disagree with it at the pixels where
  the ray passes through a pixel centre, which is a different picture rather than a
  faster one. The band count MUST be a measured saturation (sixteen, the same number
  the blur passes landed on) rather than the core count, because past it the bands
  contend for the neighbours' pixels. A banded transition MUST be proven byte-identical
  to the serial one over EVERY kind the renderer bands, at more than one progress, on a
  frame above the banding threshold whose height no band count divides evenly.
- **AC48** A value that is a property of the FRAME — a transition's sample weights,
  its offsets, a sweep's sine and cosine — MUST be computed once per frame, never
  inside the loop that walks the pixels. A per-pixel `exp` for eight samples is
  sixteen million transcendentals for one 1920x1080 frame: the whip pan measured
  67.36 ms against 37.19 ms with its weights built once, and the choice is not
  "faster or slower" but whether a real-time transition is possible at all. The
  hoist MUST be proven byte-identical against the loop it replaced — written out in
  the lane, never shared with the renderer, because a lane that called the renderer
  to check the renderer would agree with any change to it — at more than one
  progress and on a frame whose trail reaches past both edges. A weight SEQUENCE a
  later edit could change (the exponential falloff) is not pinned by a lane that
  only asserts "decreasing": every strictly decreasing sequence satisfies that, and
  the mutant that keeps it decreasing and changes the picture passes.
- **AC46** A control that writes a value which travels to the engine asynchronously
  MUST show the value it is WRITING, not only the value that came back: a slider's
  `onChanged` fires per step while the write is in flight, so a label reading the
  engine's answered field stays behind its own thumb. The label and the thumb MUST
  live in one widget that owns the in-flight value, and an external change (an
  undo, a correction, a reopened panel) MUST end the override so the control can
  never drift from the project. Milli-unit conversions MUST be proven by driving
  the control, not by reading its arithmetic.
- **AC45** The per-pixel passes that WRAP a banded pass MUST themselves be
  banded when they are frame-wide over the same pixels, because a serial prep and
  a serial tail around a parallel middle cost more than the work between them:
  measured at 1920x1080 on a partial-alpha frame, premultiply 3.26 ms and
  un-premultiply 6.05 against 8.8 for the two blur passes together. A banded
  per-pixel pass MUST be byte-identical to the serial one, MUST be proven so over
  every band count the renderer can choose on a frame with real partial alpha,
  and MUST NOT lose rows when the band count exceeds the row count or divide a
  frame with no rows into empty bands.
- **AC44** A banded pass MUST be sized for the machine it is on, and that size
  MUST be a measured saturation rather than a round number: a cap chosen without
  measurement leaves cores idle, and a cap raised past saturation makes the pass
  SLOWER because the bands contend for memory bandwidth. The count MUST be
  measured by interleaving binaries built with different caps, and the band-count
  lane MUST cover every count the shipped passes can choose, because a boundary
  bug at the top of the range is invisible to a lane that stops short of it.
- **AC43** A neighbourhood effect's cost MUST be paid where the pixel is, not
  where a divisor is looked up. A running-sum pass that divides by a window width
  MUST compute the division exactly — a reciprocal multiply with its correction
  steps, a magic-number pair, or an exact table built once per pass — because an
  8 px blur at 1920x1080 performs that division 8.3 million times per pass and the
  hardware divide is the largest single line in it. "Exactly" is the operative
  word: an approximation that rounds one pixel differently from the division it
  replaced is a picture that changed for no reason, so the substitute MUST be
  proven equal to the division over the whole domain its callers produce, and over
  the wider 32-bit range a future caller could reach. The table MUST NOT be rebuilt
  per pixel or per row. A lane MUST compare the effect against a direct sum, and a
  lane MUST cover a frame whose alpha is entirely partial, because an opaque frame
  never enters the un-premultiply the correction is used by.

- **AC32** The app's table of transition kinds MUST be the engine's, in the engine's
  order: `TransitionKind::wire_name` is the authority, and the sequence is the
  contract because the bridge numbers the kinds 1..=14 by it, with `0` meaning "no
  transition". A kind the engine can draw MUST NOT be missing, reordered, or replaced
  by a neighbouring kind — applying "no transition" because a pick could not be
  resolved writes a join nobody chose and answers success. A lane MUST read
  `wire_name` out of the engine's source rather than restating it, and MUST compare
  the table's own ORDER, because looking a kind up by identity cannot see a table
  that is complete but out of order. The BRIDGE's two tables MUST likewise be
  derived from the engine's declaration rather than restated: every kind in
  `TransitionKind::ALL` MUST have a code inside `1..=ALL.len()`, MUST read back as the
  same kind, and MUST NOT share a number with another kind, because the number is
  stored in every saved clip; `0` MUST remain "no transition" and a number past the
  last kind MUST be refused rather than wrapped.
- **AC33** Following a picture writes the movement it measured as ordinary
  position keyframes on the clip, and a refusal is a refusal rather than a silent
  success. A walk over a file whose picture really moves MUST produce a channel
  whose last value is proportionally correct — a pan of 114 source pixels across
  a 320-pixel-wide picture is 356 canvas milli-units, whatever the canvas size.
  A sequence with no frame rate MUST fail with `NO_SEQUENCE_RATE`, a clip that
  carries no media MUST fail with `NOT_A_MEDIA_CLIP`, and the walk MUST NOT be
  reachable over `--attach`: the CLI cannot drive a decode through the IPC
  surface, which names a command, a query, an export, a motion render and a
  transcription and none of them is "measure this clip". A clip whose picture
  does not move MUST still succeed with a flat channel, and the channels the
  walk did not touch MUST be byte-for-byte the ones the clip had.
- **AC34** Stabilising MUST leave a steadier PATH, measured as less frame-to-frame
  travel in the corrected positions than in the raw ones. Asserting smaller
  corrections, or less jitter among the corrections, MUST NOT stand in for that:
  a correction is by construction the negative of the shake, so both of those
  hold for any stabiliser at all, including one that does nothing.

- **AC35** The four stylize looks MUST reach a clip from all three surfaces, each
  with the numbers it was given. Asserted through the SAVED project rather than
  the command's reply for the CLI, and through the settings the app hands the
  bridge for the inspector. Two facts must hold beyond "the value arrived":
  a diagonal edge MUST NOT be drawn 1.25 times as hard as a vertical one (Sobel
  measures 1.12 on the lane's fixture, a pair of axis differences 1.414), and
  naming one number of a two-number look MUST keep the other number the clip
  already carried.


- **AC36** A join preview MUST be drawn over the clip's own picture. Verified by
  `crates/or_app_bridge/src/api/project_preview.rs::clip_transition_preview_tests`: a flat
  teal clip previewed through the PUBLIC `preview_clip_transition` yields PNG bytes that
  are NOT the bytes the same join produces over the reference swatch
  (`assert_ne!(view.png, swatch_png)`), and the decoded frame's every pixel is within 16
  of the clip's own colour with alpha 255 — a swatch cannot pass, because its top half is
  a hue sweep and its bottom half a grid on a 118-grey field. A vertical clip MUST be
  fitted, not stretched (`fit_inside(1080, 1920, 192, 108) == (60, 108)`; a 96x64 source
  in a 192x108 box is `(162, 108)`, limited by the box's height because 3:2 is wider than
  16:9). Media that cannot be read MUST report `MEDIA_UNREADABLE` with an empty `png`,
  and an unknown join `TRANSITION_NOT_FOUND`. In the app,
  `apps/or_app/test/widget_test.dart::the join is drawn over the clip the picker is
  standing on` requires the gateway to be asked for THAT clip's footage
  (`clipTransitionPreviews` carries the clip's own track and clip ids). Proven red: the
  panel skipping the footage path (`Expected: non-empty / Actual: []`, "a media clip must
  be previewed over its own footage"); the bridge drawing the swatch at the clip's shape
  (the byte comparison above failed, plus the unreadable-media lane); the NV12 conversion
  using full range instead of limited (`luma 16 converted to [19, 19, 19, 255], which is
  not 0 in every channel`); and the resampler sampling one pixel instead of averaging
  (`a one-pixel checkerboard averaged to 0, which is a sample rather than an average`).

- **AC38** A link group MUST show which clips it holds, and relinking MUST NOT
  strand the clips it left. Verified in three places. In the engine,
  `crates/or_core/src/application/tests/linking.rs::linking_a_clip_that_is_already_in_a_group_does_not_strand_its_old_partner`
  links A to B, then links A to C, requires A to have MOVED to the new group,
  requires B to no longer carry the old one, and finally encodes and decodes the
  project — the read-side validation is what refuses a group of one, and it is
  the proof that the command did not write a project nobody can open (**proven
  red** against the unfixed command: `left: Some(LinkId(d639cebe-...)) right:
  Some(LinkId(d639cebe-...))`, 16 passed / 1 failed). In the strip,
  `apps/or_app/test/widget_test.dart::a group draws a bracket around the clips
  it holds` mounts one picture clip and one sound clip on different tracks
  sharing a link id and requires `timeline-link-join-<id>`, **proven red** when
  the walk skips every named group; `::an unlinked clip draws no bracket`
  requires no such key when two clips simply stand next to each other; and
  `::a group with one member loaded draws no bracket` requires none for a
  two-member group with a single member loaded, **proven red** when the
  `members.length < 2` guard is removed (`Found 1 widget with key
  [<'timeline-link-join-paged-group'>]`). The row's other clause — a per-kind
  link check — is refused rather than deferred: no rule the model can state
  exists to add.

- **AC42** A corrected octave puts a 721 Hz formant back at 721 Hz while the
  uncorrected control puts it at 1 444 Hz, the correction leaves the level within
  a few tenths of a decibel of the shifter's own, a corrector that has not heard a
  whole frame passes the signal through untouched, no input produces a non-finite
  sample or a silent block, the clip chain reaches both behaviours, the bridge view
  carries the flag and a later write about another stage keeps it, the CLI writes
  it and drops the key when it is switched off, and the window's mapping carries it
  in both directions with a note that states the effect in force.
- **AC41** An effect's values MUST be reachable by name, and the listing MUST
  publish them that way. Verified in four places. In the engine,
  `crates/or_core/src/timeline.rs::{every_effect_reads_back_the_values_it_publishes,
  a_parameter_outside_its_published_range_is_refused,
  a_glitch_keeps_its_distance_and_its_band_apart}` walk the catalogue and a
  hand-written variant of all twenty-three kinds, require the value read by name
  to equal the value the effect publishes, require the rebuild to be the
  identity, and require an unknown name and an out-of-range value to answer
  `None`. In the CLI,
  `crates/or_cli/tests/semantic_cli.rs::the_catalogue_publishes_its_values_under_their_own_names`
  reads `effects list --json` and requires the glitch's two controls in schema
  order with each value inside its own bound. In the bridge,
  `crates/or_app_bridge/src/api/effect_library.rs::{every_entry_publishes_its_values_under_their_own_names,
  a_two_value_entry_publishes_both_of_its_numbers_apart}` require one published
  value per named control, the schema's order, and the value the effect actually
  carries. In the window, `apps/or_app/test/inspector_effect_units_test.dart::{a
  glitch from the library writes its distance and its band apart, a motion blur
  writes the angle in degrees from the name it publishes}` pass the slots in
  SCHEMA order — so only an arm that reads by name fills the right field — and
  **proven red** with the name lookup replaced by the fallback (`Expected: '12' /
  Actual: '0.25'`). The engine's per-name table is **proven red** four ways: the
  glitch's two values transposed on rebuild (`left: Glitch { distance_milli: 400,
  band_milli: 12000 }`), the grain's transposed (`grain cannot rebuild
  amount_basis_points`), the bound check dropped (`left: Some(Glow { …
  amount_basis_points: 10001 }) / right: None`), and every name reading the first
  slot (`left: Some(1200) / right: Some(2000)`). The bridge's listing is
  **proven red** by publishing the first slot under every name (`sharpen
  publishes the value it would actually write: left: Some(1200) / right:
  Some(2000)`) and by publishing the label instead of the name (`left: "amount" /
  right: "amount_milli"`); the CLI's is **proven red** the same way
  (`glitch."band_milli" applies 6000 outside [10, 1000]`).

- **AC40** A saved look MUST answer for the terms it came under, on every surface
  that touches it. Verified in four places. In the engine,
  `crates/or_core/src/effect_preset.rs::{a_preset_remembers_the_licence_its_look_came_with,
  a_credit_a_preset_cannot_name_is_absent_rather_than_blank,
  a_preset_with_no_provenance_writes_no_key_and_one_with_it_does,
  a_licence_with_no_name_is_refused_rather_than_defaulted}` round-trip a CC-BY-4.0
  look and an unlicensed one, require the credit line to name the look and its
  author, require a blank provenance to write NO key and an older keyless file to
  read as owing nothing, and require an author-with-no-licence to be refused
  (**proven red four ways**: `from_visual` filling the default licence —
  `a look the person made carries no empty licence object: {…"provenance":…}`, the
  credit line collapsed to the licence name alone — `left: Some("a saved preset
  (CC BY 4.0)") right: Some("Teal Orange LUT by Sam Rivera (CC BY 4.0)")`, the
  `skip_serializing_if` dropped, and provenance validation disabled — `left:
  Ok(()) right: Err(InvalidProvenance)`). In the vocabulary,
  `crates/or_core/src/user_asset.rs::{a_licence_name_decides_the_permissions_and_never_assumes_the_generous_answer,
  a_blank_licence_is_empty_rather_than_reserved}` require an unknown name to close
  commercial use AND be kept as written (**proven red**: `_ => (false, true, true,
  false)` fails `!unknown.allows_commercial_use`), and a blank name NOT to read as
  the default (**proven red**: `return Self::default()` fails `left: "All rights
  reserved" right: ""`). In the bridge,
  `crates/or_app_bridge/src/api/effect_library.rs::preset_tests::a_saved_look_lists_the_licence_it_was_saved_with`
  requires the view to carry the licence, the credit flag and the printed line
  (**proven red**: the view's `attribution` taken from the licence name gives
  `left: "CC BY 4.0" right: "Teal Orange LUT by Sam Rivera (CC BY 4.0)"`). And on
  the two surfaces a person uses,
  `crates/or_cli/tests/semantic_cli.rs::a_saved_look_records_the_licence_it_came_under`
  saves through the VERB with `--licence/--author/--source`, requires the facts in
  the file and in the listing, and requires the plain-text answer to print
  `Credit owed: …` for a licensed look and no such line for an unlicensed one
  (**proven red twice**: the flags parsed and dropped — `left: String("") right:
  "CC BY 4.0"`, and the sentence always bare — "the verb must name the credit it
  owes: Saved Teal Orange 2 to …"); and
  `apps/or_app/test/widget_test.dart` holds both halves of the window — the save
  dialog asking for the terms only when unfolded and handing them to the gateway
  (**proven red**: the dialog collecting them and passing `const
  ProjectPresetLicence()` gives `Expected: 'CC BY 4.0' Actual: ''`), and a
  credited row MARKED in the list with a `copyright_outlined` glyph and a tooltip
  carrying the line (**proven red**: the marker removed finds 0 widgets, the
  tooltip reverted answers `Actual: 'Bought Teal — exposure'`).

- **AC47** A bus MUST silence the whole group it gathers, and the two flags MUST
  be settable without disturbing anything else. Verified in four places: the state
  (`crates/or_core/src/timeline.rs::{a_muted_bus_is_silent_even_when_it_holds_a_room,
  a_bus_mute_and_solo_are_written_only_when_they_are_set}`), the MIXER
  (`crates/or_app_bridge/src/preview.rs::a_muted_bus_contributes_nothing_and_unmuting_restores_it`
  drives the shipped `BusMixer` and measures the room's own tail: an unmuted bus
  leaves a tail, a muted one measures exactly zero, and unmuting reproduces the
  first measurement to within 1e-9), the verb
  (`crates/or_cli/tests/commands.rs::a_bus_can_be_muted_and_soloed_without_losing_its_room`
  asserts a mute keeps the fader and the room, that solo does not clear the mute,
  that re-setting the same value is not an edit, and that an unknown bus is
  refused), and the panel
  (`apps/or_app/test/track_bus_picker_test.dart::{muting a group sends both flags,
  and only mute changed, a group with no mute control where a track has no group}`).
  The switch MUST show the state it just wrote: a chip that sends the flags and
  stays unlit is a control that looks like it did nothing, so the panel folds the
  write back into its own copy of the group and a second press sends the opposite
  of what the chip shows
  (`apps/or_app/test/track_bus_picker_test.dart::the mute switch is lit between
  presses`). A room edit MUST NOT move the flags:
  `crates/or_app_bridge/src/api/timeline.rs::editing_a_room_leaves_the_mute_and_solo_alone`.
  **Proven red**: dropping the mixer's mute branch reports
  `a muted bus must contribute nothing, measured 0.00003067973855834146 against
  0.00003067973855834146` — the tail is still there, because a field the mixer
  never reads is a setting no person has.

- **AC39** A pre-fader send MUST NOT follow the track's fader, and a post-fader
  send MUST. Verified by measuring the same feed twice with the only change being
  where the tap is taken: `crates/or_app_bridge/src/preview.rs::a_pre_fader_send_does_not_follow_the_track_fader`
  reports the bus's own meter and the finished mix at unity and at −20 dB, and
  requires a post-fader drop of 20 dB, a pre-fader change under 0.1 dB, the same
  level from both taps at unity, and a master that still carries the fader's
  signal under a tap. The half-send pair is what separates a tap from a split:
  at a FULL send the dry remainder is zero, so the two are identical and the
  lane would pass a split. In the engine,
  `crates/or_core/src/timeline.rs::{a_send_remembers_where_it_was_taken_from, a_pre_fader_send_without_a_bus_is_refused}`
  pin the stored side in both directions and refuse a tap with no bus. Through
  the verb, `crates/or_cli/tests/semantic_cli.rs::a_track_remembers_where_its_send_is_taken_from`
  proves the tap and the share are separate decisions in both directions and that
  leaving the group clears the tap. In the window, `apps/or_app/test/track_bus_picker_test.dart::{the send says where it is taken from, and writing it tells the engine so, a track outside every group is not offered a tap}`
  prove the row says which place is in force, that the write claims the tap, that
  moving the tap leaves the level at 4000, and that no group means no tap offered.

- **AC37** A saved transition MUST come back on the cut it was captured from.
  Verified in three places, because the fact travels three surfaces. In the
  engine, `crates/or_core/src/transition_preset.rs::a_preset_remembers_which_cut_it_was_captured_from`
  saves one preset for each edge and reads each back as its own side (a field
  that always answered `Entering` would pass a one-sided check), and
  `::a_preset_file_without_a_side_reads_as_the_incoming_cut` decodes a hand-written
  file with no `side`, requires it to read as the incoming cut, requires an
  incoming preset to write NO `side` key, and requires an outgoing one to write
  `"side": "out"` — the wire words are `in` / `out`, the same ones the CLI's
  `--which` takes, not the variant spelling. In the bridge,
  `crates/or_app_bridge/src/api/effect_library.rs::tests::the_cut_a_preset_was_captured_from_survives_into_the_view`
  requires the VIEW (what a picker applies from) to carry `side == "out"` / `"in"`
  and a summary line ending `outgoing` / `incoming`. Through the CLI,
  `crates/or_cli/tests/semantic_cli.rs::a_transition_preset_is_saved_from_a_cut_and_comes_back_exact`
  saves from a clip whose INCOMING cut is a whip pan and asserts `side == "in"`,
  then sets an outgoing fade and saves that too, asserting `side == "out"` in the
  save reply, in `list` and in `get`. In the app,
  `apps/or_app/test/widget_test.dart::a preset saved from the outgoing cut lands on the
  outgoing cut` applies an outgoing preset and requires the settings handed to the
  bridge to carry `transitionOut` with that preset's length and curve while
  `transitionIn` stays `none`, then applies an incoming preset and requires it to
  write `transitionIn`; the chip's own `in` / `out` label is asserted before
  either. Proven red: the CLI `save` taking `TransitionSide::Entering` whatever
  `--which` said (`left: String("in") / right: "out"`), and the inspector applying
  every preset to the incoming cut (`Expected: fadeThroughBlack / Actual: none`).
- **AC55** An effect's row carries a keyed map of controls, and a row that omits one
  reads it at the schema's declared neutral; two rows of one kind may carry different
  key sets. In the engine,
  `crates/or_core/src/timeline.rs::{two_rows_of_one_kind_can_carry_different_controls, the_older_value_object_is_still_read, a_control_this_build_lacks_is_refused_by_name, every_published_kind_name_can_be_constructed}`
  pin the map, the pre-map spelling, the refusal by name, and that all 24 published
  names round-trip. `every_effect_schema_covers_every_value_it_carries` requires every
  control to be either written with its value or omitted while neutral, and the map's
  length to equal the count of non-neutral controls, so a row cannot say the same thing
  twice. In the file, `crates/or_core/src/project_document.rs::a_control_a_newer_writer_added_reads_as_a_newer_writer`
  proves a key no build published is reported as a newer writer's work rather than as
  damage — and that a control the kind does not accept is named rather than ignored.
  A version 13 file still opens and is rewritten as version 14, and the old `"value"`
  spelling is read without a migration.

- **R-ONE-WORD** A generated sound's label, summary and tags MUST be recorded once,
  in the catalogue, and the renderer MUST NOT repeat them. Measured 2026-12-08:
  `crates/or_audio/src/sfx.rs:73` carried all three strings for all seven effects,
  identical to `crates/or_core/src/asset_catalog.rs:336` and onward, so an edit to
  either copy left the library describing a sound the renderer no longer made.
  `SfxSpec` now carries `id`, `shape` and `duration_milliseconds` only, and one lane
  asserts the two lists are the same sounds in the same order.

## Test mapping

| Criterion | Check | Kind |
|---|---|---|
| AC1 | `crates/or_core/src/project_document.rs` visual/audio settings round-trip tests | unit |
| AC2 | `crates/or_core/src/timeline.rs::noise_reduction_is_optional_in_old_settings_and_bounded_when_present`, `::animation_validation_rejects_unsorted_out_of_range_and_oversized_tracks` | unit |
| AC3 | `crates/or_core/src/timeline.rs::linear_keyframes_interpolate_between_control_points`, `::keyframes_hold_the_nearest_value_outside_their_range`; `crates/or_render/tests/preview_export_parity.rs::a_keyframed_layer_changes_the_picture_over_time_and_both_layouts_follow_it` | unit + integration |
| R6a | `crates/or_app_bridge/src/preview.rs::an_exported_file_follows_its_opacity_animation` (decodes the written MP4 at three timestamps: mean luma 3.43 → 19.80 → 34.84); `crates/or_core/src/application/tests/recut.rs` (18 tests, including `::a_trim_through_an_eased_segment_keeps_the_curve_it_was_painting`, `::a_split_through_an_overshooting_easing_is_still_accepted`, `::a_full_channel_follows_its_own_rule_instead_of_dropping_its_last_value`,  `::a_split_does_not_change_the_picture_at_any_instant`, `::a_head_trim_does_not_change_the_picture_it_keeps`, `::a_tail_trim_does_not_change_the_picture_it_keeps`, `::a_slide_does_not_change_the_picture_of_the_neighbour_it_shortens`, `::a_speed_change_rereads_the_curve_over_the_span_the_clip_now_has`); `scripts/ui_scenarios/animated-split.json` | unit + journey |
| AC4 | `crates/or_core/src/timeline.rs::every_easing_round_trips_its_wire_name`, `::a_project_without_animation_serializes_without_the_field` | unit |
| AC5 | `crates/or_core/src/timeline.rs::animation_validation_rejects_unsorted_out_of_range_and_oversized_tracks` | unit |
| AC6 | `scripts/ui_scenarios/keyframes.json` (presets verified 2026-11-07 at `37f39a67`); `crates/or_core/src/application/tests` animation command tests | journey + unit |
| AC7 | `scripts/ui_scenarios/keyframes.json` stagger path | journey |
| AC32 | `apps/or_app/test/effect_kind_naming_test.dart::mainTransitions` (four lanes called from the file's `main`, because a group declared outside it and never invoked is a lane that looks like coverage and is not): the table's OWN order equals the engine's `TransitionKind::wire_name` arms read out of `crates/or_core/src/timeline.rs`, proven red by deleting the `glitch` row and by SWAPPING two rows — the swap survived a lookup-only version of the lane, which is why `transitionTableOrder` exists; the catalogue id round trips in both directions and `none` has no entry; every kind has a label that is not its wire name (`irisCircle` is `Iris`); and the enum getters read the table rather than a second copy | unit |
| AC32 (bridge) | `crates/or_app_bridge/src/api/project.rs::transition_kind_table_tests::every_transition_the_engine_can_draw_survives_both_bridge_tables` (walks `TransitionKind::ALL`, so the next kind needs no edit here; pins the range, the round trip, `0` as none and a number past the end as a refusal — proven red by numbering `Morph` 13, which collides with `FilmBurn`, and by deleting its `transition_from_view` arm, which COMPILES because of the `_ =>` refusal) and `::every_kind_is_numbered_once` (`Morph and FilmBurn are both numbered 13 (and 13)`) | unit |
| AC46 | `apps/or_app/test/meter_master_test.dart::dragging the gain writes decibels, not slider units` (drags the master gain to the end of its track and asserts `+12 000` millidecibels were written, the ceiling was untouched, AND the label reads `12.0 dB` — the label half is red when it reads the answered field instead of the dragged one) | widget |
| AC45 | `crates/or_render/src/lib.rs::a_banded_premultiply_pair_is_the_same_picture_as_a_serial_one` (one band against every band count the renderer can pick, on a matte frame), `::more_bands_than_rows_still_covers_every_pixel`, `::a_frame_with_no_rows_does_not_divide_into_empty_bands` (the lane that makes the `max(1)` guard load-bearing rather than decorative) | unit |
| AC44 | `crates/or_render/src/lib.rs::a_small_frame_blurs_on_one_band` (the expected band count is the shipped cap, so lowering or raising the cap without the lane fails), `::a_banded_blur_pass_is_the_same_picture_as_a_single_band` (iterates every band count the shipped passes can choose, up to the cap) | unit |
| AC43 | `crates/or_render/src/lib.rs::tests::the_reciprocal_division_is_the_division_it_replaced` (every divisor 1..=257 against every numerator a window sum can produce, then 20 000 random 32-bit numerators over nine divisors; **proven red** by deleting the downward correction — `tests::the_reciprocal_division_is_the_division_it_replaced` panicked — and by shifting the product 31 places instead of 32, which failed six lanes), `::tests::a_blur_of_a_partly_transparent_frame_is_unchanged` (a 64x48 frame with alpha 1..=254 blurred at radius 3 and compared byte for byte with `reference_blur`; **proven red** by building the alpha table from `alpha + 1`, which failed this lane and three others); `crates/or_render/tests/blur_cost.rs::where_a_blur_spends_its_time` reports the cost | unit + measurement |
| AC31 | `crates/or_render/src/lib.rs::tests::a_banded_blur_pass_is_the_same_picture_as_a_single_band` (257x61, radii 1/3/8, band counts 2..=8, byte-identical to one band for BOTH passes; proven red by giving a column band the wrong origin → `radius 1 with 2 column bands disagreed with one band`, and by starting a row band one row late), `::tests::a_small_frame_blurs_on_one_band` (a 320x180 frame stays inline; 1920x1080 fans out to the cap); `crates/or_render/tests/blur_cost.rs::where_a_blur_spends_its_time` reports the cost | unit + measurement |
| AC30 | `apps/or_app/test/effect_kind_naming_test.dart` (four lanes: every `wire_name` the engine's own match body declares maps to a kind, proven red by deleting the `pixelate` row → `the engine can send these effects and the inspector cannot mark them, so a pick from the library writes nothing: [pixelate]`; the two directions agree AND `id == wireNames[kind.index]`, so a complete-but-reordered table cannot mark the neighbour; every kind has a label that is not `Effect N`, with `effectKindLabel(99) == 'Effect 99'` for a code a newer build writes; a transition id names no effect); `apps/or_app/test/widget_test.dart` "a stack row names its effect instead of its kind code" (a clip whose stack carries blur and pixelate; the row reads `Pixelate` and never `Effect 20`, proven red by restoring the 12-arm label table → `Found 0 widgets with text "Pixelate"`) | unit |
| AC29 | `crates/or_app_bridge/src/api/project.rs::effect_kind_table_tests::every_kind_the_writer_knows_is_appended_when_a_caller_names_it` (loops `1..=LAST_EFFECT_KIND` so the next kind is covered without editing the lane; proven red with `kind 20 was named and the append loop produced []`), `crates/or_app_bridge/src/api/project_clip_settings.rs::visual_write_tests::a_caller_that_names_one_effect_ends_with_that_effect_on_the_clip` and `::a_caller_that_changes_one_effect_replaces_only_that_entry` (through `apply_visual_settings`, the function the command body runs; the second keeps a neighbour so "replace only the stated entry" is observable); `apps/or_app/integration_test/core_bridge_test.dart` (a block size applied through the gateway, read back, saved and reopened) | unit + integration |
| AC28 | `apps/or_app/test/track_effects_dialog_test.dart` (an id the second catalogue read drops is refused, and a write-first assertion shows the old `orElse: () => entries.first` code stored the wrong entry; a read that throws is refused with the error in the sentence; a pick that works writes the catalogue default and marks the stack as written; twelve effects plus a notice fit an 800×600 window, proven red by removing the scroll view — `A RenderFlex overflowed by 544 pixels on the bottom.`) | unit |
| AC27 | `crates/or_cli/tests/semantic_cli.rs::a_track_takes_every_effect_a_clip_takes_and_every_flag_keeps_the_others` (four effects no track flag could reach, a bypass beside a switch, and the clearing rule read on both surfaces; proven red against the four-flag ladder with `unknown option: --vignette`) | unit |
| AC26 | `apps/or_app/test/inspector_effect_units_test.dart` (every arm of `effectFieldText` held to its field's own read-back factor against the catalogue's real defaults, both defects proven red: the ÷100 radius arms and the ×10 basis-point arms); `apps/or_app/test/inspector_field_registry_test.dart` (every field the panel reads is registered) | unit |
| AC25 | `crates/or_render/src/lib.rs::tests::the_stretched_blur_matches_a_direct_sum_at_every_boundary` (five radii × four widths straddling the short-line switch, against a direct sum), `::the_sliding_window_blur_equals_a_direct_sum_over_the_same_window` (the original guard); `crates/or_render/tests/blur_cost.rs::where_a_blur_spends_its_time` (the measurement that names the number) | unit + measurement |
| AC24 | `apps/or_app/test/widget_test.dart` "the volume slider leaves the stage rack where it was" (a clip preloaded with an EQ, a compressor, a voice setting, a room, doubled voices and a shift; the fader moves and every stage survives, and the write states no EQ and no compressor); `apps/or_app/integration_test/core_bridge_test.dart` "Rust project bridge saves and reopens audio clip settings" (a room and a shift set, then a fader move, then the saved file reopened: all three are there) | unit + integration |
| AC23 | `apps/or_app/test/viewer_transform_overlay_test.dart::a move keeps a mask, a blend, a key and a grade`; `apps/or_app/test/visual_settings_copy_test.dart` (every field in `copyWith`, every clear flag read); `apps/or_app/test/widget_test.dart` "timeline selection supports Ctrl+D and zoom stays presentation-only" (Reset writes all eight `update*` flags, no mask, no key, blend `normal`); `apps/or_app/integration_test/core_bridge_test.dart` (a screen blend, an inverted ellipse, a key and a brightness grade cross a `withTransform` move); `crates/or_app_bridge/src/api/project_clip_settings.rs::visual_write_tests::{a_transform_only_update_keeps_the_mask_the_blend_and_the_key, a_stated_mask_a_blend_and_a_key_are_written, a_reset_clears_the_mask_the_blend_and_the_key} | unit + integration + journey |
| AC8 | `crates/or_core/src/application/tests/ducking.rs::ducking_splits_and_lowers_overlapping_segments_in_one_undo_entry`, `::ducking_refuses_a_voice_track_that_does_not_overlap` | unit |
| AC14 | `crates/or_render/src/lib.rs::tests::a_blur_covers_the_same_share_of_the_frame_at_two_render_sizes`, `::a_blur_at_unity_scale_is_the_unscaled_blur`, `::the_scaled_radius_rounds_up_so_a_blur_never_disappears` | unit |
| AC9 | `crates/or_core/src/application/tests/ducking.rs::a_video_track_voice_ducks_the_music_under_its_own_soundtrack` | unit |
| AC10 | `crates/or_audio/src/lib.rs::a_gate_keeps_a_sustained_tone_and_quiets_hiss_under_a_burst`, `::a_gate_holds_a_hiss_tail_down_for_seconds_after_a_burst`, `::a_gate_leaves_a_steady_tone_alone`; recorded export measurement in [effects-audio.md](../../../features/effects-audio.md) (−24.09 → −24.09 dBFS tone, −51.4 → −66.3 dBFS hiss) | unit + measured |
| AC11 | `crates/or_app_bridge/src/preview.rs::the_streaming_export_keeps_one_noise_gate_across_audio_blocks` (one map across 30 mixer calls against a fresh map per call, real decoded WAV) | unit |
| AC12 | `crates/or_app_bridge/src/preview.rs::the_export_pre_decodes_its_audio_unless_asked_otherwise`; `OR_EXPORT_AUDIO=streaming` with `export_project_benchmark` on a gated project, decoded audio hashes compared | unit + measurement |
| AC15 | `crates/or_render/tests/blend_modes.rs` (ten modes on real pixels: `::normal_replaces_the_picture_under_it`, `::multiply_darkens_by_the_layer_above`, `::screen_brightens_with_the_layer_above`, `::overlay_switches_on_the_backdrop`, `::add_clamps_at_white`, `::darken_and_lighten_pick_per_channel`, `::difference_is_the_absolute_gap`, `::a_half_opacity_layer_only_half_applies_its_mode`, `::a_blended_layer_reads_the_layers_under_it_in_order`, `::an_all_normal_stack_is_unchanged`); `crates/or_render/tests/preview_export_parity.rs::a_blended_layer_is_the_same_picture_in_both_output_layouts` | integration |
| AC16 | `crates/or_app_bridge/src/preview.rs::a_blended_layer_never_takes_the_direct_path`, `::a_normal_layer_still_takes_the_direct_path` | unit |
| AC19 | `crates/or_render/tests/chroma_key.rs` (six lanes: `::the_key_colour_goes_transparent`, `::a_distant_colour_survives`, `::brightness_does_not_protect_the_key_colour`, `::similarity_decides_how_much_keys_out`, `::an_inert_key_changes_nothing`, `::spill_suppression_desaturates_towards_the_key`) | integration |
| AC20 | `crates/or_app_bridge/src/preview.rs::a_keyed_layer_never_takes_the_direct_path` | unit |
| R3g | `scripts/ui_scenarios/effect-reset.json` — brightness and exposure applied, saved, read back (both present), Reset, saved, read back (`effects.0` absent, no brightness amount); proven red by restoring the four-kind identity, which leaves `{kind: exposure, value: {stops_milli: 1000}}` behind |
| R3f | `crates/or_cli/tests/semantic_cli.rs::zeroing_an_effect_below_a_bypassed_one_keeps_the_bypass_on_its_effect` (zeroing the live entry below a bypassed one is a legal edit and leaves bit 0 set) and `::removing_a_live_effect_does_not_switch_off_a_different_one` (three entries: the bypassed one keeps its bit after the entry below it is removed); both proven red against a mask-blind removal |
| R3k | `crates/or_core/src/lut.rs::a_three_dimensional_cube_is_interpolated_between_its_corners`, `::a_domain_other_than_zero_to_one_is_refused_rather_than_reinterpreted`, `::a_file_that_declares_both_sizes_is_ambiguous_and_refused`; `crates/or_core/src/lut_library.rs::a_missing_table_says_so_rather_than_rendering_ungraded`, `::a_broken_file_is_never_imported_so_it_can_never_be_loaded`, `::the_folder_sits_beside_the_project_and_is_named_after_it`; `crates/or_render/tests/lut.rs::a_lut_runs_after_the_effects_so_the_grade_is_the_last_word` (inversion does not commute with exposure: exposure-then-invert reads 55, invert-then-exposure reads 255 — proven red by moving the call before the effect loop), `::the_identity_table_is_the_same_frame_byte_for_byte`, `::a_cube_pushes_one_hue_without_touching_another`; `crates/or_app_bridge/src/preview.rs::a_looked_up_layer_never_takes_the_direct_path` (proven red by deleting both shortcut clauses: `a looked-up clip would skip the processor and draw the source`); `scripts/ui_scenarios/lut-look.json` (the saved project holds `lut.name = warm-film` and `lut.amount_basis_points = 10000`) | unit, golden, journey |
| R3j | `crates/or_core/src/tone_curve.rs::a_curve_never_overshoots_between_two_rising_points` (proven red by raising the tangent cap 3× → 30×: `level 95 dropped from 217 to 216`), `::an_identity_spelled_with_a_middle_point_is_still_identity`, `::a_curve_refuses_what_is_not_a_function`; `crates/or_render/tests/tone_curves.rs::the_master_curve_runs_before_the_per_channel_ones` (200 → 100 → 25 asserted exactly), `::curves_run_before_a_transition_blends_not_after` (proven red by moving the call after the loop), `::an_identity_curve_set_is_the_same_frame_byte_for_byte`, `::a_per_channel_curve_moves_only_its_own_channel`; `crates/or_app_bridge/src/preview.rs::a_graded_clip_is_processed_even_with_no_effects` (proven red against the old two-clause shortcut); `::a_graded_layer_never_takes_the_direct_path`; `crates/or_cli/tests/semantic_cli.rs::a_tone_curve_is_stored_as_the_shape_that_was_drawn`; `scripts/ui_scenarios/tone-curve.json` | unit, golden, CLI, journey |
| R3n | `crates/or_render/tests/effect_golden_frames.rs::a_streak_smears_along_its_own_axis_and_nowhere_else` (a horizontal streak lands on the pixels beside the subject and a vertical one leaves a single-row picture untouched, which is the claim that pins the axis; a zero distance is the identity at every angle — proven red by removing the half-length centring), `::a_streak_keeps_an_opaque_pixel_lit_beside_empty_space` (a straight-alpha average would drive the lit pixel's colour toward zero with its alpha); `crates/or_core/src/effect_catalog.rs::every_entry_changes_the_picture_at_its_own_default` (proven red by shipping the entry with a zero distance: `motion_blur would apply and do nothing`), `::every_effect_the_renderer_draws_is_in_the_catalog`; `crates/or_core/src/timeline.rs::every_effect_round_trips_through_its_wire_values` | unit, golden |
| R3m | `crates/or_core/src/effect_usage.rs` (ten tests: starring is order-preserving and reversible, a recent moves to the front and never appears twice, the recents are capped, an id the catalogue no longer holds is dropped, a duplicate in a hand-edited file is folded away, a favourite survives a write and a read, a broken file is an empty history that can still be written over, starring something the catalogue does not hold changes nothing, an implausible id never reaches the file, and the default path lives under the usage root); `apps/or_app/test/widget_test.dart` "the effect library remembers what a person stars and used" (proven red by disabling the shortcut groups: `Found 0 widgets with key [<'effect-browser-group-favourites'>]`); `scripts/ui_scenarios/effect-favourites.json` (stars temperature in the inspector, asserts no FAVOURITES group before the star and both the group and `effect-browser-favourite-entry-temperature` after it) | unit, widget, journey |
| R3i | `crates/or_core/src/effect_preset.rs::a_preset_carries_the_look_and_not_the_layer` (the target carries its own placement before the apply, so the claim is not vacuous), `::a_bypass_bit_that_names_no_entry_is_refused_rather_than_trimmed`, `::a_preset_from_a_newer_build_is_unreadable_rather_than_misread`, `::a_file_that_is_not_a_preset_is_skipped_and_the_others_still_list`; `crates/or_cli/tests/semantic_cli.rs::a_saved_preset_carries_the_grade_and_never_the_framing` (proven red by making `apply_to` write the saved transform); `scripts/ui_scenarios/effect-preset.json` (saved from a graded clip, the grade wiped and the clip moved, then applied: the file holds `effects.0.kind = vignette` and `transform.x_milli_canvas = -200`) | unit, CLI, journey |
| R3an | `crates/or_audio/src/lib.rs::formant_tests::{a_corrected_octave_keeps_the_formant_the_recording_had, a_correction_does_not_change_the_clip_level, a_correction_passes_the_signal_through_until_it_has_heard_a_frame, a_correction_never_leaves_a_clip_silent_or_infinite, a_corrected_shift_reaches_the_mix_through_the_clip_chain}`; `crates/or_app_bridge/src/api/project_clip_settings.rs::pitch_stage_tests::a_correction_travels_with_the_shift_it_was_asked_for`; `crates/or_cli/tests/commands.rs::a_pitch_shift_is_written_read_back_kept_and_cleared_through_the_verb`; `apps/or_app/test/audio_settings_mapping_test.dart::{a kept voice survives the round trip to the engine and back, an uncorrected shift stays uncorrected in both directions, a kept voice says so in the line a person reads}`; `apps/or_app/test/widget_test.dart::the pitch section reaches the clip with a signed shift and can be cleared`. **Proven red** eight ways: the corrector fed one model for both sides (the formant stayed at 2.00x), the coefficient interpolation left unbounded (non-finite samples), the level match dropped (4.09x louder), the readiness gate always open (an unready corrector touched a sample), the bridge dropping the flag, the CLI dropping the flag, the window writer dropping it and the window reader dropping it, and the inspector's switch made a no-op | unit, cli, widget |
| AC42 | The same lanes as R3an, split by surface: engine (five audio lanes over a synthesised vowel with a control), bridge (the write/keep/clear lane), CLI (the verb's write, the omitted key and the switch-off), window (three mapper lanes plus the inspector lane) | unit, cli, widget |
| R3am | `crates/or_core/src/timeline.rs::{every_effect_reads_back_the_values_it_publishes, a_parameter_outside_its_published_range_is_refused, a_glitch_keeps_its_distance_and_its_band_apart}`; `crates/or_app_bridge/src/api/effect_library.rs::{every_entry_publishes_its_values_under_their_own_names, a_two_value_entry_publishes_both_of_its_numbers_apart}`; `crates/or_cli/tests/semantic_cli.rs::the_catalogue_publishes_its_values_under_their_own_names`; `apps/or_app/test/inspector_effect_units_test.dart::{a glitch from the library writes its distance and its band apart, a motion blur writes the angle in degrees from the name it publishes}`. **Proven red** seven ways: the glitch transposed on rebuild, the grain transposed, the bound check dropped, every name reading the first slot, the listing's value taken from the first slot, the listing's name taken from the label, and the window's name lookup replaced by the fallback | unit, cli, widget |
| AC41 | The same lanes as R3am, split by surface: engine (three timeline lanes over the catalogue and all twenty-three kinds), bridge (two listing lanes), CLI (`the_catalogue_publishes_its_values_under_their_own_names`), window (the two mapper lanes, whose slots are passed in schema order so only a name-reading arm answers right) | unit, cli, widget |
| AC57 | The same lanes as R3at: the held-shader library is created, edited and removed through `shader.add|update|remove`, each one undo step, and a shader a layer still draws cannot be removed (`crates/or_core/src/application/tests/shader.rs`); a title that names a shader comes out of `load_program_from_session` carrying its SOURCE and its dials converted from thousandths exactly once, and a name that resolves to nothing leaves the layer unshaded and the programme loaded (`crates/or_app_bridge/src/preview.rs::sequence_layout_tests`); `or timeline shaders|add-shader|set-shader|remove-shader` walk the same library from the command line and refuse a source that is not UTF-8 (`crates/or_cli/tests/semantic_cli.rs`). `apps/or_app/test/shader_editor_test.dart::{a_new_shader_starts_from_a_source_that_draws_something, a_shader_with_no_name_cannot_be_saved, a_held_shader_can_be_removed_from_the_editor}` cover the window's editor. **Proven red** by making `fill_shader_sources` a no-op: `the laid-out title carries its shader` | unit, CLI, bridge, widget |
| AC59 | `crates/or_render/tests/clip_stack_cost.rs::a_clip_stack_on_the_device_is_measured_against_the_host` — a CLIP's own stack stays on the host, and the claim is a RANGE rather than a single run: at 1920×1080 with one 8 px gaussian (the effect the device is fastest at), over four consecutive runs, the host pass is **7.06–10.51 ms**, the device round trip **21.53–29.00 ms**, and the upload-plus-readback floor **6.32–14.08 ms** — a floor that on its own already reaches the whole host pass, before any effect is drawn. The lane is `#[ignore]`d as a measurement and prints its row, so a future slice has to beat it rather than re-argue ADR 0021. It is stated as a range because one run moved 30 % between invocations: a lane like this is evidence for a DIRECTION, and quoting one run would imply a precision it does not have | measurement |
| AC58 | Every GPU lane in `crates/or_render/tests` renders under ONE shared device AND the binary's render lock, because the application renders under a mutex and a suite that submits from twelve threads at once exercises a shape the product never has. `support::device()` returns the guard with the device so a new lane cannot forget it (`crates/or_render/tests/support/mod.rs`). **Proven red** by measuring the shape that was there: `cargo test -p or_render --test gpu_grade_identity` failed 0 to 3 of twelve lanes on different runs at different assertions (`luma differs from the reference`, `SIGSEGV` with `passed=1760 failed=0`), while `-- --test-threads=1` passed 12/12 five times, and six runs after the fix passed 12/12 every time | integration |
| AC56 | `crates/or_render/src/lib.rs::a_blurred_partial_alpha_frame_is_the_picture_the_serial_pair_draws` — a texture-free claim: the FINAL frame a banded pair draws over a partial-alpha ramp equals the frame the serial pair draws, byte for byte, with the two effects a blur-class stack actually contains (gaussian, clarity). **Proven red** by making `premultiply_banded` a no-op: `changed 18390 bytes of a partial-alpha blur`. The measurement rows `alpha_gaussian_8000` and `alpha_clarity_8000` in `crates/or_render/tests/blur_cost.rs` are the figure, not the gate | unit, measurement |
| R3an | `crates/or_render/src/lib.rs::a_blurred_partial_alpha_frame_is_the_picture_the_serial_pair_draws`, `crates/or_render/src/lib.rs::a_banded_premultiply_pair_is_the_same_picture_as_a_serial_one`, `crates/or_render/tests/blur_cost.rs` (the `alpha_*` rows) | unit, measurement |
| R3al | `crates/or_core/src/user_asset.rs::UserAssetLicence::from_name` with `::{a_licence_name_decides_the_permissions_and_never_assumes_the_generous_answer, a_blank_licence_is_empty_rather_than_reserved}` (one vocabulary for the preset store, the asset library and the CLI), `crates/or_core/src/effect_preset.rs::{a_preset_remembers_the_licence_its_look_came_with, a_credit_a_preset_cannot_name_is_absent_rather_than_blank, a_preset_with_no_provenance_writes_no_key_and_one_with_it_does, a_licence_with_no_name_is_refused_rather_than_defaulted}`, `crates/or_app_bridge/src/api/effect_library.rs::preset_tests::a_saved_look_lists_the_licence_it_was_saved_with`, `crates/or_cli/tests/semantic_cli.rs::a_saved_look_records_the_licence_it_came_under`, `apps/or_app/test/widget_test.dart` (the save dialog asks for the terms and hands them over; a credited row is marked). **Proven red eight ways**: an unknown licence assumed permissive, a blank one defaulted to "All rights reserved", `from_visual` filling the default licence, the credit line collapsed to the licence name, the omission key dropped, provenance validation disabled, the CLI flags parsed and dropped, the CLI sentence always bare, the dialog dropping what it collected, and the chip marker removed | unit, cli, widget |
| AC40 | The same lanes as R3al, split by surface: engine (four effect-preset lanes and three transition-preset lanes), vocabulary (two licence lanes), bridge (`a_saved_look_lists_the_licence_it_was_saved_with`, `a_saved_cut_lists_the_licence_it_was_saved_with`), CLI (`a_saved_look_records_the_licence_it_came_under`, `a_saved_cut_records_the_licence_it_came_under`), window (both save dialogs hand the terms over; both credited chips carry the glyph and the line). Each has its own proven-red result recorded in the criterion | unit, cli, widget |
| R3h | `crates/or_core/src/effect_catalog.rs::every_effect_the_renderer_draws_is_in_the_catalog`, `::every_transition_the_renderer_draws_is_in_the_catalog`, `::every_entry_changes_the_picture_at_its_own_default`, `::a_search_matches_tags_and_summaries_not_only_labels`; `crates/or_render/src/lib.rs::effect_preview_tests::every_catalog_entry_changes_its_own_preview`; `apps/or_app/test/widget_test.dart` "the effect library finds an effect by what it does, not only by its label"; `scripts/ui_scenarios/effect-library.json` (the saved project holds `effects.0.kind = temperature`, `amount_milli = 300`) | unit, widget, journey |
| R3p | `crates/or_render/tests/glow_and_grain.rs` (a glow lights beside the source and not the corner; a frame below the threshold is byte-identical; a glow never darkens; zero is the identity; **the grain is the same grain every time — proven red with an atomic counter: `the grain must not change between renders`**; grain is monochrome; a coarse grain shares its value across a cell); `scripts/ui_scenarios/glow-and-grain.json` (the saved project holds `glow` with `12 000` milli-pixels and `4 500` basis points, then `grain` with a size of 3) | unit, journey |
| R3w | `crates/or_render/tests/clarity.rs` (six lanes: a flat picture is left alone, an edge separates with bounded movement, a soft gradient is not a subject, zero is the identity and alpha survives, the radius decides what counts as local, a coloured edge keeps its hue). **Proven red twice**: the unit defect (`4320 vs 4320` — dividing by 1 000 instead of 10 000 saturated every pixel) and a per-channel gain replacing the luminance shift (`pixel 30 80 -> 116`). The per-channel mutant initially SURVIVED because every fixture was grey; the hue lane exists because of it | unit |
| R3t | `crates/or_render/tests/shadow_highlight.rs` (five lanes: black survives a lift, a shadow gains proportionally more than a midtone, recovery keeps two near-whites distinct, alpha is untouched, zero is the identity, and the lift is a curve rather than an exposure change). **Proven red four ways**: an offset lift failed with `black must stay black, not become grey: left 15, right 0`; a clamp failed with `a near-white value must be pulled down, got 255`; a multiplier and an alpha-tone-map each failed their own lane | unit |
| R3q | `crates/or_core/src/timeline.rs::every_effect_schema_covers_every_value_it_carries` (proven red by renaming `degrees_milli` to `degrees` in the schema: "hue_rotate's schema names degrees but its wire shape holds Object {\"degrees_milli\": Number(90000)}"), `::an_effect_accepts_its_schema_ends_and_refuses_past_them`; the renderer's duplicate bounds table was deleted, so `crates/or_render/src/lib.rs` reads `EffectReference::is_valid`; `or effects list --json` carries `parameters` | unit, CLI |
| R3o | `crates/or_render/tests/blur_variants.rs` (a spin keeps the radius and leaves the axis — the centroid's distance from the centre is within 2 px of the point's own radius, and the vertical spread is ≥ 4 rows; a zoom stays on the radius and reaches inward; the three kernels differ from each other **and** from the gaussian; zero is byte-identical; a symmetric sweep of a point on the vertical axis is left-right symmetric within 2 levels); `scripts/ui_scenarios/spin-zoom-blur.json` (the saved project holds `spin_blur` then `zoom_blur` with `30 000` milli-degrees and `2 000` basis points) | unit, journey |
| R3e | `crates/or_render/tests/effect_golden_frames.rs::a_bypassed_effect_keeps_its_place_and_its_parameters` (a fully bypassed stack equals no stack, bypassing the middle entry differs from bypassing the last, clearing the mask restores the graded frame exactly); `crates/or_app_bridge/src/preview.rs::a_fully_bypassed_stack_draws_the_source_and_clearing_it_restores_the_grade`, `::a_bypassed_entry_is_not_a_live_effect`; `scripts/ui_scenarios/effect-bypass.json` (the saved project keeps both effects and only the mask changed) | unit, journey |
| R3x-bis | `crates/or_app_bridge/src/preview.rs::a_partial_send_keeps_the_dry_signal_under_the_room` (a 50 ms burst through a 900 ms room: a half send puts half the tail's AMPLITUDE in the mix and leaves the body where it was, because the effect of a send is in the tail and not in the total energy), `crates/or_cli/tests/commands.rs::a_send_is_a_share_of_the_tracks_signal_and_defaults_to_all_of_it` (joining a group with no `--send` reads back `10_000`; a named `2500` survives a fader move; going back to the master leaves NO key), `apps/or_app/test/track_bus_picker_test.dart::a share of the track can go to the group` (the label a person reads is compared to the number Apply wrote, from a fixture that starts at a FULL send). **Proven red**: the wet factor forced to 1 (`a half send must put half the room in the mix, got 1`), and the slider writing `updateSend` without the share (the label assertion fails). Three earlier measurements of the mixer lane were WRONG and are recorded in `docs/evidence/2026-11-20/bus-sends.md`: total energy (a 30 % room returns most of what it is given), a burst that filled the block (so "the tail" was the signal), and tail ENERGY against a band meant for amplitude | unit, cli, widget |
| R3x | `crates/or_core/src/timeline.rs::audio_bus_tests` (a bus survives its stages, an empty set writes nothing, a bus reports whether it would change anything, a name is bounded, a bus carries only stages it can use), `crates/or_core/src/project_document.rs::audio_bus_codec_tests` (the room survives the FILE, the key is absent with no buses, a dangling reference is refused), `crates/or_app_bridge/src/preview.rs::two_tracks_on_one_bus_hear_one_room_instead_of_two`, `crates/or_cli/tests/commands.rs::a_bus_groups_tracks_and_refuses_to_vanish_while_one_still_feeds_it` + `::a_text_track_cannot_feed_an_audio_bus`, `apps/or_app/test/track_bus_picker_test.dart` (three lanes on the VALUE the picker hands back). **Proven red three ways**: no bus at all (`one feed must leave a tail`), validation without the existence check (`a track naming a bus that is not in the file must be refused`), and the Master chip without the write flag (`choosing Master must be a WRITE of null`) | unit, journey |
| R3x-ter | `crates/or_app_bridge/src/preview.rs::a_pre_fader_send_does_not_follow_the_track_fader` (the bus's own meter and the finished mix, at unity and −20 dB, on a DRY bus; the half-send pair is what separates a tap from a split, because at a full send the dry remainder is zero and the two are identical), `crates/or_core/src/timeline.rs::{a_send_remembers_where_it_was_taken_from, a_pre_fader_send_without_a_bus_is_refused}`, `crates/or_cli/tests/semantic_cli.rs::a_track_remembers_where_its_send_is_taken_from`, `apps/or_app/test/track_bus_picker_test.dart::{the send says where it is taken from, and writing it tells the engine so, a track outside every group is not offered a tap}`. **Proven red six times**: the tap taken AFTER `apply_track_mix` (`a pre-fader send must reach the bus at the same level whatever the fader does: -6.0206003 against -26.020601, a change of 20`), the pre-fader branch made a split (first survived at a full send, then failed on the half-send pair with `-6.0206003 against -6.0206003`), `if false && pre_fader` (same first assertion), the dialog dropping `updateSendPreFader` (`Found 0 widgets with text "Tap before the fader"`), the dialog also writing `updateSend` (`Expected: <4000> Actual: <0>`, `moving the tap must not move the level`), and the send block drawn outside every group (`a tap with no send is a setting with no signal`). On the verb, `unwrap_or(false)` for the tap (`moving the level must not turn a tap into a split`), the tap forced on (`a track that just joined a group sends after its fader`), and the bus guard dropped (`INVALID_ARGUMENTS` on `--bus none`, because the state became one the engine refuses) | unit, cli, widget |
| R3x-quater | `crates/or_app_bridge/src/api/timeline.rs::bus_room_tests` (four: the EQ, fader and pan survive a room change; size and damping are kept; an unknown group is `BUS_NOT_FOUND`; a malformed id is `INVALID_BUS_ID`), `apps/or_app/test/track_bus_picker_test.dart` (three: the sliders open where the group is, a group with no room offers no editor, a track in no group offers no editor). **Proven red twice**: seeding the room only on a chip press (`Expected: <3000> Actual: <2500>`), and offering the editor unconditionally (the no-room lane fails) | unit, widget |
| R3aa | `crates/or_render/tests/pixelate.rs` (four lanes: a block is the mean of what it covered, a one-pixel shift moves a block by one gradient step rather than repainting it, the alpha channel is averaged with the colour, one pixel is the identity and a sub-pixel block cannot be expressed), `crates/or_core/src/timeline.rs::every_effect_schema_covers_every_value_it_carries` and the wire round-trip lane (both extended to 20 variants), `crates/or_app_bridge/src/api/project.rs::every_kind_the_writer_knows_is_appended_by_the_loop` (kind 20), `apps/or_app/test/widget_test.dart::a pixelate block reaches the clip through the inspector`. **Proven red twice**: a corner sample instead of the mean (`the block's colour is the mean of what it covered`), and the alpha forced to 255 (`an absent block stays absent`) | unit, widget |
| R3ab | `crates/or_core/src/transition_preset.rs` (six lanes: a saved cut comes back with its kind and its own duration, an unknown kind is refused rather than reinterpreted and is not listed, a duration a clip cannot hold is refused at both ends with both boundaries accepted, the name rule is the effect store's, a second save replaces and delete reports what it did, the transition store is a different directory from the effect store), `crates/or_cli/tests/semantic_cli.rs::a_transition_preset_is_saved_from_a_cut_and_comes_back_exact`, `crates/or_app_bridge/src/api/effect_library.rs::preset_tests::{a_saved_transition_is_listed_with_a_line_a_menu_can_show, a_transition_this_build_cannot_apply_is_not_offered}`, `apps/or_app/test/widget_test.dart::{a saved transition comes back with its own length, not half a second; saving a transition names the cut it came from}`. **Proven red three times**: the kind check duplicated in `validate()` so the fallback was unreachable (an unappliable preset reached the menu), the applied length hardcoded to 0.5 (`Expected: a numeric value within <0.0001> of <0.3333> Actual: <0.5>`), and `Save out as…` sending `outgoing: false` (`Expected: true Actual: <false>`) | unit, widget |
| R3ad-trim | `crates/or_core/src/application/tests/linking.rs::{trimming_one_member_shortens_the_other_to_the_same_edge, undoing_a_linked_trim_restores_every_member_in_one_press, a_linked_trim_lands_on_the_edge_whatever_the_members_started_at, a_linked_trim_reaching_a_locked_track_is_refused_rather_than_half_applied, a_ripple_trim_of_a_linked_clip_is_refused_rather_than_moving_other_peoples_clips, an_unlinked_clip_still_trims_alone}`. **Proven red**: the `before.link` guard made to never fire (`the sound must be trimmed to the same end, not left running past it`; `a trim names an edge time, so every member must reach it, even one that started late`; 5 of 16 failed) | unit |
| R3ad | `crates/or_core/src/application/tests/linking.rs` (seven lanes: a link carries the picture and its sound, one undo restores both, an unlinked clip moves alone, a locked member refuses the whole move, unlinking clears the group and the next move carries nothing, a group of one is refused when the file is read, and unlinking one of a pair leaves the other valid), `crates/or_cli/tests/commands.rs::linking_two_clips_writes_one_group_across_both_tracks`, `crates/or_app_bridge/src/api/project.rs::clip_link_view_tests`, `apps/or_app/test/widget_test.dart::{linking two selected clips names both to the engine, unlinking a selection asks for the group to be cleared}`. **Proven red four times**: the linked-move branch deleted (`the sound must have travelled with the picture`, left `0/1` right `1/1`), unlinking only the named clips (`the clip left behind must not keep a group of one`), the app naming one selected clip (`Expected: ['link-a','link-b']`), and `--unlink` parsed but never sent | unit, cli, widget |
| R3ai | `crates/or_render/tests/pointwise_fusion.rs` — seven lanes: a fused run byte-identical to one pass each, a blur splitting the run, a bypass honoured in both paths, alpha preserved, a neutral stack returning its input AND costed below 6× the empty cost, and a below-schema pixelate still refused. **Proven red** by the `!= 0` polarity on contrast/saturation and by removing both identity skips (`86 250.0 us against 3983.7 us for no stack`) | render |
| R3ah | `crates/or_cli/tests/commands.rs::naming_one_field_of_a_track_leaves_the_others_where_they_were` sets a gain, a pan and a hidden-ness in three calls, writes `--bus` alone, and asserts all three survived. **Proven red** by restoring `unwrap_or(0)` for gain and pan (`a bus write must not move the fader`, `left: Null right: -6000`) | CLI |
| AC50 | `crates/or_render/tests/blend_modes.rs::a_blended_frame_publishes_its_targets_only_after_the_submit` — twenty blended stacks through the real device, asserting `RenderDevice::premature_target_returns()` is zero. **Proven red**: returning the targets before the submit reports `a pooled target must not be published while its thread is still recording into it`. The racing alternative was written, measured (`1` failure in `8` runs on the broken build) and deleted as a lane that would be green on what it names | integration |
| AC51 | `crates/or_render/src/lib.rs::tests::{the_shadow_highlight_table_is_the_curve_it_replaced, the_shadow_highlight_pass_reads_the_table_at_the_code_it_was_given, a_banded_shadow_highlight_pass_is_the_serial_pass, a_grain_cell_is_the_hash_it_has_always_been, a_banded_grain_writes_the_frame_the_serial_walk_wrote}` — the table against a written-out curve at eight settings over all 256 codes; the PASS given a frame holding every code value and asked for `table[code]` back at its own index; the shipped pass driven at 1, 2, 3, 5 and 8 bands plus the real band count; the grain mixer pinned to seven captured bit patterns; the shipped grain driven at the same five band counts. **Proven red**: the table's knee at 0.61 reports `lift 0 recover 2000 code 156 / left: 156 right: 155`; a table read at the wrong index reports `code 0 channel 0 must read its own table entry`; a grain band that forgets its first row reports `2 bands must draw the same frame`; a changed mixer constant reports `the grain at (3, 0) is the value every delivery was made with`. Two earlier versions of these lanes are recorded in the evidence page as passing on a mutant — one reimplemented the walk, the other compared the pass with itself | unit |
| AC52 | `crates/or_render/src/lib.rs::tests::{a_banded_glow_draws_the_frame_the_serial_glow_drew, a_banded_vhs_pass_draws_the_frame_the_serial_pass_drew}` — the shipped `glow_pixels` at 1, 2, 3, 5 and 8 bands at two radius/amount settings, each compared with a serial answer AND with the FNV-1a hash a serial glow produced before the split; the shipped `vhs_pixels` likewise, whose scanline pattern depends on row parity. **Proven red**: a band handed the wrong source rows reports `2 bands must draw the same frame`; the threshold weight multiplied by 0.98 reports `radius 2 amount 3000 must draw the frame the serial glow drew`; a VHS band that counts its rows from zero reports `2 bands must draw the same frame`. A 0.1 % change to the combine's amount SURVIVED the hash at 8-bit output, which is why the mutant that carries the claim is 2 % | unit |
| AC53 | `crates/or_render/src/lib.rs::tests::a_banded_pointwise_run_draws_the_frame_the_serial_run_drew` — the shipped `process_visual_rgba` at 1, 2, 3, 5 and 8 bands for a one-effect stack and a five-effect stack, each compared with a serial answer AND with the FNV-1a hash the serial pipeline produced before the run was banded (0x1D3628C131DCF482 and 0x341C3AE534E2689D). **Proven red**: a band that drops the last effect of the run reports `2 bands must draw the same frame`; brightness scaled to `255.0 / 950.0` reports `1 effect(s) must draw the frame the serial pipeline drew`. A 0.1 % change to the same offset SURVIVED, which 8-bit output quantises away | unit |
| AC54 | `crates/or_render/tests/gpu_grade_identity.rs` (nine lanes): `every_pointwise_kind_draws_the_same_bytes_as_the_cpu_pipeline` (all nine kinds over a 256×256 ramp holding every code value, against `process_visual_rgba_fully_graded`), `a_mixed_stack_draws_the_same_bytes_as_the_cpu_pipeline` (nine effects where each sees the previous one's result), `a_neutral_stack_changes_nothing`, `a_stack_the_shader_cannot_draw_falls_back_to_the_cpu` (a GLOW sends the WHOLE stack to the host rather than drawing part of it — the fixture was a blur until a blur became a boundary plan, at which point the lane still passed and its comment was a lie), `a_bypassed_effect_is_not_drawn`, `a_drawable_grade_really_is_drawn_on_the_device` (counts `RenderDevice::graded_adjustments`, so a compositor that silently always took the host route cannot pass), `an_export_of_a_drawable_grade_converts_on_the_device`, `an_export_of_an_undrawable_grade_still_takes_the_host_route` (also a glow now), `a_pending_export_pipelines_a_drawable_grade`; `crates/or_render/tests/adjustment_cost.rs::a_drawable_grade_stays_on_the_device_and_a_masked_one_does_not` (the measurement, 1920×1080 release). **Proven red**: the shader's `floor(x + 0.5)` replaced by WGSL's `round` (which rounds half to even where Rust rounds half away from zero) reports `Contrast { amount_milli: 1150 } differed in 3840 bytes, worst 1` and `a nine-effect stack differed in 145 bytes, worst 32`; forcing the host route reports `a drawable grade did not reach the device pass` | unit, gpu |
| R3ao | `crates/or_core/src/timeline.rs::{every_effect_schema_covers_every_value_it_carries, two_rows_of_one_kind_can_carry_different_controls, the_older_value_object_is_still_read, a_control_this_build_lacks_is_refused_by_name, every_published_kind_name_can_be_constructed}`; `crates/or_core/src/project_document.rs::a_control_a_newer_writer_added_reads_as_a_newer_writer`. **Proven red** four ways: `stored_parameters` not filtering a neutral control (the "writes a control it is neutral on, or omits one it is not" assertion); seeding the map from `spec.min` instead of `spec.neutral` (a brightness at its neutral controls changed the picture, and `MotionBlur { distance_milli: 8000, angle_milli_degrees: -360000 }` came back from its own wire shape); the project reader matching only `"unknown parameter"` (a newer control read as damage); and — the mutant that SURVIVED and is recorded rather than hidden — seeding from the effect's own values instead of the schema, which is green because `zero_of`'s placeholder table happens to agree with the schema | unit |
| AC55 | The same lanes as R3ao plus the format boundary: `crates/or_core/src/project_document.rs::{a_current_version_file_never_reports_itself_as_an_older_version, a_version_nine_envelope_is_read_and_rewritten_as_the_current_version, encoding_uses_the_v8_envelope_and_a_trailing_newline}` prove a version 13 file still opens and is rewritten as 14, and `crates/or_core/src/application/tests/plan.rs:182` proves a `"value"` object written by the previous build is read without migration | unit, CLI |
| AC49 | `crates/or_render/src/lib.rs::a_banded_transition_is_the_serial_transition` — all six banded kinds (whip pan, radial wipe, glitch, morph, light leak, film burn) at 2 500 / 5 000 / 7 500 basis points on an 853×541 frame, compared against the same renderer forced to ONE band. **Proven red once per kind**: dropping the last row of each band in any one arm reports `whip_pan`/`wipe_radial`/`glitch`/`morph`/`light_leak`/`film_burn` at 2 500 basis points `drew a different frame banded than serial` | unit |
| AC48 | `crates/or_render/src/lib.rs::a_hoisted_whip_pan_draws_the_frame_the_per_pixel_exp_drew` — compares the shipped renderer against `reference_whip_pan`, a written-out copy of the pre-hoist loop, at 1 000 / 5 000 / 9 000 basis points on a 37x11 gradient. **Proven red** three ways: the falloff halved (`/ 8.0`), the falloff stretched (`/ 2.5`), and a linear falloff (`1.0 - sample / 8.0`) — every one `at 1000 basis points the hoisted whip pan drew a different frame`. `a_whip_pans_weights_fall_off_and_sum_to_a_usable_divisor` pins the eight weights themselves (first above 0.99, strictly decreasing, the last still positive, a finite sum above one); the same falloff mutants SURVIVED it, which is why the byte-equality lane is the one that carries the claim | unit |
| R3ag | `crates/or_render/tests/transition_preview.rs` (four lanes: a dissolve arrives from nothing to everything with 0 / 0.5 / 1.0 opacity, a wipe reveals strictly more at 25 / 50 / 75 %, the buffer is the size asked for, a progress past the end is refused), `crates/or_app_bridge/src/api/effect_library.rs::tests::{a_transition_preview_encodes_and_an_unknown_kind_reports_itself, the_preview_draws_the_progress_it_was_given}`, `apps/or_app/test/transition_preview_test.dart` (five lanes: every step asked for including 10 000, a paused preview is one frame, a kind change discards the old frames, a failed frame is a sentence, no kind explains itself), `apps/or_app/test/widget_test.dart::effect and transition presets fill the inspector before applying` (extended to assert `transition-in-preview` is mounted). **Proven red six times**: the progress argument ignored (`a wipe must reveal more as it goes: 2304 then 2304` and `a dissolve at no progress…`), the bridge parsing a hard-coded `wipe` (`an unknown kind must not be drawn as something else`), `_progressFor` dividing by `steps` instead of `steps - 1` (the last frame never reaches 10 000), `_start` ignoring `paused` (`a paused preview is one frame, not a slow one`), the frame cache kept across a kind change, and the inspector's preview deleted | unit, widget | The departure side gained its own preview in the same round: `apps/or_app/test/widget_test.dart::effect and transition presets fill the inspector before applying` now also asserts `transition-out-preview` exists (**proven red**: `Found 0 widgets with key [<'transition-out-preview'>]`), scrolled to the row's last control rather than to the preview itself — a scroll that cannot find its target throws `Bad state: No element`, which reports the helper instead of the missing widget.
| R3aj | `crates/or_app_bridge/src/api/project_preview.rs::clip_transition_preview_tests` (four lanes, proven red for the footage path), `crates/or_render/tests/transition_preview_footage.rs` (seven lanes, proven red for the limited-range NV12 conversion and for averaging resample), `apps/or_app/test/transition_preview_test.dart::{a drag on the scrubber holds the frame it lands on, a held frame does not move when the pass would have ticked, a paused preview offers no scrubber to drag}`, `apps/or_app/test/widget_test.dart::{the join is drawn over the clip the picker is standing on, a saved transition can be looked at without being chosen}` | unit, widget |

| R3af | `crates/or_core/src/timeline.rs::transition_easing_tests` (seven lanes: both ends exact and clamped for every curve, every curve monotonic and arriving at 1, each curve's middle matching its name — including that a deliberate curve lags at BOTH ends, the outgoing complement, a bounded progress with a zero duration refused, a steady curve written as no key and an older file reading as steady, and every wire name round-tripping), `crates/or_core/src/transition_preset.rs::tests::a_preset_remembers_the_easing_it_was_saved_with`, `crates/or_app_bridge/src/preview.rs::transition_easing_tests` (three lanes: the drawn progress comes from the curve at both ends of a clip, a steady join draws the fraction elapsed, a join with no length is refused), `crates/or_cli/tests/semantic_cli.rs::a_transition_preset_is_saved_from_a_cut_and_comes_back_exact`, `crates/or_app_bridge/src/api/effect_library.rs::preset_tests::a_saved_transition_is_listed_with_a_line_a_menu_can_show`, `apps/or_app/test/widget_test.dart::{a saved transition comes back with its own length, not half a second; the pace of a transition reaches the clip, and can be left alone}`. **Proven red five times**: `EaseInOut` made identical to `Linear` — which SURVIVED all seven domain lanes at first because symmetry at the middle is true of a straight line too, so the lane now asserts the lag at a quarter and the lead at three quarters (`a deliberate join must still be behind a quarter through: 0.25 against 0.25`); the outgoing complement dropped (`left: 625 right: 9375`); the preset's stored curve discarded on read (`and reaches the clip`); the preview recomputing a straight line instead of asking the domain (`left: 2500 right: 625`); the panel choosing a curve without marking the transition written (`Expected: true Actual: <false>`) and applying a preset without its curve (`Expected: settling Actual: steady`) | unit, cli, widget |
| R3ae | `apps/or_app/test/widget_test.dart::a clip in a group says so on the strip` (proven red by hiding the badge), `crates/or_core/src/application/tests/linking.rs` (`deleting_one_of_a_pair_unlinks_the_other_in_the_same_change`, `a_ripple_delete_of_a_group_member_closes_the_gap_and_unlinks_the_rest`, `undoing_a_group_delete_puts_the_group_back_with_one_press`). **Proven red twice**: the delete left the strict path (`the change must say a group lost a member`), and the survivor kept its group (`the clip left behind must not keep a group of one`, left `Some(LinkId(4cc4426a-…))` right `None`) | unit |
| R3ac | `crates/or_render/tests/layer_footprint.rs` (three lanes on the real device: a scaled layer is a rectangle with the right pixel count, each half-layout covers exactly its half edge to edge, and a positive Y moves a layer down), `apps/or_app/test/widget_test.dart::a placement puts a picture where its name says it goes`. **Proven red twice**: restoring the fullscreen triangle (`a half-scale layer must sit in the middle half, not run to an edge`, left `(10, 39, 0, 29)` right `(10, 29, 10, 29)`), and flipping `cornerTopLeft`'s Y (`Expected: <-250> Actual: <250>`) | unit, widget |
| R3ar | `crates/or_render/src/shader.rs::tests` — seven lanes: an accepted shader reports its bindings in declaration order, a source that is not WGSL is refused with the line it failed on, a shader without `fs_main` is refused, a storage buffer is refused, two textures are refused, whitespace-only source is refused, and an oversized source is refused before it is parsed. **Proven red twice**: the texture count forced false (the two-picture lane accepted both bindings), and the size bound forced false (the oversized lane reported the parse failure instead of the bound). The verb lane is `crates/or_cli/tests/semantic_cli.rs::effects_check_shader_accepts_a_drawing_and_refuses_the_rest` | unit, cli |
| R3aq | `crates/or_render/src/lib.rs::a_fused_un_premultiply_divides_the_average_exactly_once` — the fused band's output equals a hand-computed contrast from a single un-premultiplied average (the reference is written in the lane, not copied from the band), and every band split the pipeline uses draws the same frame. **Proven red twice**: dropping the divide changed 46 127 bytes, dividing twice changed 34 126. The A/B figure (16.37 vs 16.77 ms, `differing=0`) is the measurement, not the gate | unit, measurement |
| R3at | `crates/or_core/src/application/tests/shader.rs::{a_created_shader_is_held_with_its_name_and_source, a_shader_refuses_a_name_or_source_it_cannot_hold, adding_editing_and_removing_a_shader_is_one_undo_step_each, a_shader_no_one_holds_cannot_be_edited_or_removed, a_shader_a_layer_still_draws_cannot_be_removed, a_duplicated_shader_id_is_refused_rather_than_overwritten}`; `crates/or_app_bridge/src/preview.rs::sequence_layout_tests::{a_layer_that_names_a_shader_is_laid_out_with_it, a_layer_naming_a_shader_the_project_lacks_still_loads}`; `crates/or_cli/tests/semantic_cli.rs::{timeline_shaders_are_added_listed_edited_and_removed, timeline_add_shader_refuses_a_source_it_cannot_read}`. **Proven red** by making `fill_shader_sources` a no-op, which left the laid-out title with no shader | unit + CLI + bridge , `apps/or_app/test/inspector_shader_roundtrip_test.dart` (a rebuild carries a shader's parameters through untouched; choosing another shader or losing the one a layer names clears them). **Proven red** by dropping the forward: `the panel holds parameters it never writes back` |
| R3as | `crates/or_render/src/shader.rs::{a_shader_that_draws_one_picture_is_accepted, a_shader_without_the_entry_point_the_renderer_calls_is_refused, a_shader_that_writes_memory_is_refused, a_shader_that_binds_two_pictures_is_refused, a_persons_fragment_stage_joins_the_renderers_vertex_stage, a_checked_shader_builds_a_pipeline_the_device_accepts, a_shader_with_parameters_gets_a_slot_for_them}`; `crates/or_render/tests/user_shader_render.rs::{a_shader_draws_the_picture_it_describes, an_identity_shader_returns_the_picture_unchanged, a_parameter_reaches_the_shader, a_shader_outside_the_contract_is_refused_by_the_draw, two_shaders_on_one_device_each_draw_their_own_picture}`. **Proven red** three ways: forcing the texture count false let a two-picture shader through; keying the pipeline cache on a constant made the identity shader draw the red one; and the contract's first version tested `AddressSpace != Handle`, which refused every uniform until the accepted-shader lane caught it | unit + GPU |
| R3ap | `crates/or_render/tests/blend_modes.rs::a_scissored_blended_layer_draws_only_inside_its_scissor` (inside the scissor the frame equals the unscissored composite byte for byte; outside it the base layer is untouched), `crates/or_render/tests/compose_stage_cost.rs` (`video_plus_scissored_blended_text`). **Proven red** by copying `width - 1` columns: `a scissored blend drew 4 pixels differently inside its scissor` | unit, gpu, measurement |
| R3ac | `crates/or_render/tests/blur_cost.rs::a_transition_costs_what_it_costs` (measures every kind the enum publishes at 1920x1080 and prints one line each — ELEVEN, after R3ad found the original list covered eight of them — so the next person who asks what a transition costs gets a number for the kind they mean rather than for the kinds somebody listed). The hoist and the rejection of `mul_add` are both recorded in the code beside the loop, with the measured numbers, so the slower form is not fixed back in | measurement |
| R3ad | `crates/or_render/tests/blur_cost.rs::a_transition_costs_what_it_costs` — measures every kind the enum publishes and prints one row each; `crates/or_render/tests/clip_stack_cost.rs` prints the round-trip floor the comparison rests on. The lane was extended to Glitch, WhipPan and LightLeak after reading the enum and finding the list covered eight of eleven | measurement |
| R3ab | `crates/or_render/tests/gpu_vhs_identity.rs` (four lanes over a 73×47 picture whose rows and columns both differ: the product's preset, the widest legal shift where every read clamps to an edge, scanlines alone at full strength, and a neutral VHS — each byte-for-byte against `process_visual_rgba`), `crates/or_render/tests/gpu_blur_compositor.rs::a_vhs_boundary_draws_the_same_composite_and_the_device_draws_it` (bytes AND `blurred_adjustments() >= 1`), `crates/or_render/tests/blur_cost.rs::a_vhs_boundary_is_cheaper_on_the_device_than_on_the_host` (16.49 ms device against 41.38 ms host at 1920×1080, 2.51×). **Proven red**: the row parity inverted (10 093 / 10 250 / 9 738 differing bytes, worst 153) and the red channel's edge clamp removed (3 358 and 138 bytes, worst 148) | unit, gpu, measurement |
| R3aa | `crates/or_render/tests/gpu_sharpen_identity.rs` (four lanes over an 89×59 picture with hard edges and real partial alpha: the product's radius 3 at 60 %, a full 150 % mask, a wide radius 30, and a neutral sharpen — each byte-for-byte against `process_visual_rgba`), `crates/or_render/tests/gpu_blur_compositor.rs::{a_sharpen_boundary_draws_the_same_composite_and_the_device_draws_it, a_sharpen_between_two_pointwise_runs_draws_the_hosts_picture}` (bytes AND `blurred_adjustments() >= 1`), `crates/or_render/tests/blur_cost.rs::a_sharpen_boundary_is_cheaper_on_the_device_than_on_the_host` (28.34 ms device against 83.60 ms host at 1920×1080, 2.95×). **Proven red**: the mask's addend changed from the original to the blur (541 and 670 differing bytes on the compositor lanes; 13 324 bytes on the identity lanes before it was fixed), and the closing un-premultiply dropped from the readback path (11 828 / 8 863 / 7 929 bytes, worst 225). **Recorded honestly**: dropping it from the COMPOSITOR path stayed green, because that lane's fixture is opaque and an opaque premultiply pair is the identity — the compositor fixture cannot see it, and a partial-alpha version of that lane fails for an unrelated reason (it compares a composite against a grade) | unit, gpu, measurement |
| R3az | `crates/or_render/tests/gpu_grain_identity.rs` (four lanes: fine grain at half strength, coarse grain where one hash covers many pixels, full strength on one-pixel cells where the addition most often lands on a half, and a neutral grain — each byte-for-byte against `process_visual_rgba` over a 91×67 frame with bands and fine structure), `crates/or_render/tests/gpu_blur_compositor.rs::a_grain_boundary_draws_the_same_composite_and_the_device_draws_it` (bytes AND `blurred_adjustments() >= 1`), `crates/or_render/tests/blur_cost.rs::a_grain_boundary_is_cheaper_on_the_device_than_on_the_host` (18.35 ms device against 56.89 ms host at 1920×1080). **Proven red**: one hash constant changed (`0x85EBCA6B` → `0x85EBCA6A`) gives 17 493 / 16 116 / 17 538 differing bytes, worst 127. Recorded honestly: replacing the shader's `fma` with `sample * strength + pixel` stayed GREEN, so on this host the explicit fused operation is defensive for grain rather than proven necessary — unlike the contrast curve, where the same sabotage is a real 208-byte failure | unit, gpu, measurement |
| R3ay | `crates/or_render/tests/gpu_glow_identity.rs` (four lanes: radius 8 at 40 per cent, full strength where every addition clamps, a radius wider than half the frame, and a glow over a picture entirely BELOW the threshold which must add nothing — each byte-for-byte against `process_visual_rgba` over a 79×53 frame spanning the threshold), `crates/or_render/tests/gpu_blur_compositor.rs::{a_glow_boundary_draws_the_same_composite_and_the_device_draws_it, a_glow_between_two_pointwise_runs_draws_the_hosts_picture}` (bytes AND `blurred_adjustments() >= 1`), `crates/or_render/tests/blur_cost.rs::a_glow_boundary_is_cheaper_on_the_device_than_on_the_host` (31.28 ms device against 58.03 ms host at 1920×1080). **Proven red**: `a_glow_between_two_pointwise_runs_draws_the_hosts_picture` failed at 208 bytes, worst 1, and that failure exposed a PRE-EXISTING defect — the contrast kind was contracted by the driver into an FMA while the host computed the unfused form, so `v = 13, gain = 1.1` gave 1.4999972 against 1.5. Both sides now name `fma`/`mul_add` explicitly | unit, gpu, measurement |
| R3ax | `crates/or_render/tests/gpu_clarity_identity.rs` (four lanes: radius 8 at half strength, full strength where every edge clamps, a radius wider than half the frame, and a neutral clarity — each byte-for-byte against `process_visual_rgba` over an 83×57 picture with flat regions and real partial alpha), `crates/or_render/tests/gpu_blur_compositor.rs::{a_clarity_boundary_draws_the_same_composite_and_the_device_draws_it, a_clarity_between_two_pointwise_runs_draws_the_hosts_picture}` (bytes AND `blurred_adjustments() >= 1`), `crates/or_render/tests/blur_cost.rs::a_clarity_boundary_is_cheaper_on_the_device_than_on_the_host` (37.33 ms device against 51.66 ms host at 1920×1080). **Proven red**: the un-premultiply of the average dropped (13 485 / 13 437 / 13 560 differing bytes, worst 60); a luminance weight moved by 0.0001 (15 / 25 / 3 bytes, worst 1); the rounding changed to WGSL's `round` (2 bytes, worst 1 — recorded honestly as a THIN margin, since half-to-even and half-away only differ at an exact .5); clarity drawn as a plain blur with no contrast pass (`changed 7809 bytes, worst by 228`) | unit, gpu, measurement |
| R3aw | `crates/or_render/tests/gpu_blur_compositor.rs::{a_blur_between_two_pointwise_runs_draws_the_hosts_picture, a_boundary_with_two_blurs_takes_the_host_route}` (the first asserts the composite byte for byte AND `RenderDevice::blurred_adjustments() >= 1`, so a host route cannot pass it silently), `crates/or_render/tests/blur_cost.rs::a_blur_stack_is_cheaper_on_the_device_than_on_the_host` (29.23 ms device against 69.62 ms host at 1920×1080). **Proven red**: the two runs applied in the wrong order — the blur computed from the ungraded picture — `a brightness-blur-contrast boundary changed 16434 bytes, worst by 13`. The first draft of the plan blurred before its before-run and failed this lane with `changed 1349 bytes, worst by 26` | unit, gpu, measurement |
| R3av | `crates/or_render/tests/gpu_blur_identity.rs` (four lanes: a radius of 8 at a 97×61 partial-alpha frame, a radius wider than half the frame so EVERY window is clamped, a one-pixel radius, and a neutral radius changing nothing — each byte-for-byte against `process_visual_rgba`), `crates/or_render/tests/gpu_blur_compositor.rs` (two lanes: a blur boundary in a real stack draws the same composite AND `RenderDevice::blurred_adjustments()` proves the device drew it; a MASKED boundary takes the host route and is still correct), `crates/or_render/tests/blur_cost.rs::a_blur_boundary_is_cheaper_on_the_device_than_on_the_host` (25.54 ms device against 61.73 ms host at 1920×1080). **Proven red four ways**: the rounding changed from `(sum + count / 2) / count` to `sum / count` (9 424 / 17 366 / 21 274 differing bytes, worst 23); the premultiply dropped from the horizontal leg (17 751 bytes, worst 255); the device route disabled for every boundary (`the blur boundary was drawn on the host; a lane that only compared bytes would pass either way`); the WGSL `pass` keyword, which the shader refused to compile | unit, gpu, measurement |
| R3ba | `crates/or_render/tests/gpu_blur_compositor.rs` (a boundary with TWO blurs is drawn on the device and draws the host's picture; a lift-sharpen-clarity-contrast boundary draws the host's picture through a four-step plan), `crates/or_render/tests/blur_cost.rs::a_two_neighbourhood_boundary_is_cheaper_on_the_device_than_on_the_host` (38.43 ms device against 109.62 ms host at 1920×1080, a 2.85× saving). **Proven red twice**: reversing the step order failed six lanes (the four single-stage ordering lanes, the two-blur lane and the four-step lane); dropping the trailing pointwise run failed five. | unit, gpu, measurement |
| R3au | `crates/or_render/tests/gpu_grade_identity.rs::{two_adjacent_boundaries_draw_one_pass_and_the_same_bytes, a_boundary_the_shader_cannot_draw_splits_the_run, an_identity_boundary_inside_a_run_is_free}` (byte-for-byte against the CPU pipeline applied once per boundary, with `RenderDevice::grade_passes()` proving the pass count), `crates/or_render/tests/adjustment_cost.rs::fused_boundaries_cost` (20.01 ms one pass against 21.60 ms two at 1920×1080). **Proven red** by forcing `run < 2`: `two adjacent boundaries took two device passes instead of one`; by dropping the union: `a fused run is not the grade the two boundaries ask for` | unit, gpu, measurement |
| R3bc | `crates/or_cli/tests/semantic_cli.rs::effects_render_shader_passes_its_parameters_to_the_shader` — a shader whose output is `texel.rgb * params.gain` is drawn twice through the verb, at a gain of 1.0 and at 0.25, and the two PNGs must DIFFER; the same value drawn twice must give the same bytes, so the fixture is proved stable before a difference can mean anything. **Proven red** by restoring the empty parameter slice the verb shipped with: `a gain of 1.0 and a gain of 0.25 drew the same bytes, so --parameter never reached the shader` | CLI |
| R3z | `crates/or_audio/src/lib.rs::pitch_shift_tests` (seven lanes: an octave up doubles the frequency and keeps the length, a fifth down moves the tone by a third, no shift and zero mix are bit-identical, a half mix leaves the original underneath, a steady tone picks up no grain-rate tremolo, the domain type bounds what the engine will attempt, a shift reaches the mix through the clip chain), `crates/or_cli/tests/commands.rs::a_pitch_shift_is_written_read_back_kept_and_cleared_through_the_verb`, `crates/or_app_bridge/src/api/project_clip_settings.rs::pitch_stage_tests` (two lanes: an asked-for shift lands and a reverb write keeps it, clearing and a zero shift both remove it), `apps/or_app/test/widget_test.dart` (the `PITCH` section reaches the clip with a signed shift and can be cleared). **Proven red four ways**: `PITCH_FADE_FRACTION` raised to 1.0 so both read heads overlap all cycle (`the quietest 5 ms window is 67% of the loudest`), the two value flags dropped from the CLI's parse array (the verb stored nothing while help advertised it), `view.pitch_present.then_some(candidate)` storing a zero shift (`left: Some(PitchShiftSettings { semitones_hundredths: 0, .. }) right: None`), and the panel not reading `_pitch` (`an engaged shift must reach the clip`) | unit, cli, journey |
| R3y | `crates/or_core/src/audio_enhance.rs` (seven lanes: zero strength clears rather than adds, a preset never touches gain/pan/fades/automation, the two presets lean different ways, strength moves every stage the same way, even full strength leaves the gate headroom, an un-notchable mains frequency turns hum removal off, the summary names the stages that will run), `crates/or_cli/tests/commands.rs::enhance_audio_sets_a_recipe_on_a_clip_and_a_zero_strength_clears_it`. **Proven red three ways**: `gain_millidecibels` added to the apply step (`left: (0, 2500, ...) right: (-640, 2500, ...)`), both presets made numerically identical (`a focused preset takes more room out: 35 against 35`), and the update payload cut to `settings` alone, which `deny_unknown_fields` refuses — the defect only the VERB found | unit, cli |
| R4a | `crates/or_render/tests/effect_golden_frames.rs::every_transition_is_whole_at_both_ends_of_its_progress` (all ten kinds), `::a_wipe_reveals_by_distance_and_a_diagonal_reaches_a_corner_first` (linear, diagonal, iris and barn door measure different things), `::a_glitch_off_frame_is_the_same_frame_every_time`; `scripts/ui_scenarios/transition-picker.json` (a pick reaches the saved project) | unit, journey |
| AC22 | `crates/or_core/src/colour_wheels.rs` (eleven lanes: neutral changes nothing, the weights sum to one everywhere, black belongs to the shadows and white to the highlights, a highlight wheel cannot move a black pixel, a shadow wheel cannot move a white pixel, amber lifts red and green and lowers blue, magenta lifts red and blue and lowers green, both axes at full travel are a hue shift, the luma slider is shared by three channels, an axis past full travel is refused, a setting round-trips and a sparse setting reads as neutral); `crates/or_render/tests/colour_wheels.rs` (eight lanes on real pixels: neutral is byte-identical, the highlight wheel leaves black alone, the shadow wheel leaves white alone, the midtone wheel moves the middle and hardly the ends, the luma slider brightens only its zone and cannot wrap past 255, no pixel holds colour above its alpha, a transparent pixel gains no colour, the same setting draws the same frame); `crates/or_app_bridge/src/preview.rs::a_wheel_graded_layer_never_takes_the_direct_path` (proven red by deleting the shortcut clause: `a graded clip would skip the processor and draw the source`); `scripts/ui_scenarios/colour-wheels.json` (a pointer gesture on the highlight pad, then the saved project holds `wheels.highlights.blue_amber = 5000` while the shadow wheel stays 0; proven red by stashing the bridge write path) | unit, golden, journey |
| AC21 | `crates/or_render/tests/effect_golden_frames.rs` (seven lanes, one per claim: `::exposure_is_a_multiplier_and_saturates_instead_of_wrapping`, `::temperature_warms_toward_amber_and_tint_toward_magenta`, `::vibrance_moves_a_muted_colour_more_than_an_already_vivid_one`, `::a_vignette_leaves_the_centre_alone_and_darkens_every_corner`, `::posterize_keeps_both_ends_of_the_scale`, `::a_hue_rotation_leaves_grey_grey_and_returns_red_after_a_full_turn`, `::sharpen_keeps_a_flat_area_flat_and_lifts_an_edge`); `scripts/ui_scenarios/colour-grading.json` (five effects reach the saved project through the inspector); an export measured with `--exposure 1000` (40 → 80) and `--vignette 4000` (centre 80, corner 0) | unit, integration, journey |
| AC17 | `crates/or_render/tests/masks.rs` (six lanes on real pixels: `::a_default_mask_hides_nothing`, `::a_rectangle_half_hides_the_other_half`, `::an_ellipse_is_round`, `::an_inverted_mask_cuts_a_hole`, `::a_feather_makes_the_edge_a_gradient`, `::a_rotated_rectangle_turns_its_edges`); `scripts/ui_scenarios/mask-shape.json` | integration + journey |
| AC17b | `crates/or_core/src/timeline.rs::{a_mask_channel_moves_the_shape_the_clip_already_has, mask_channels_cannot_give_an_unmasked_clip_a_mask, an_inert_mask_animation_leaves_the_mask_untouched, mask_validation_refuses_a_centre_outside_the_layer_and_a_size_of_zero, a_sampled_mask_rotation_never_leaves_the_range_the_validator_accepts}`; `crates/or_app_bridge/src/preview.rs::{a_mask_channel_opens_the_shape_over_the_clip, a_moving_mask_counts_as_geometry_but_a_fade_does_not}`; `crates/or_cli/tests/semantic_cli.rs::headless_mask_channels_are_keyframed_and_cleared_by_name`; `apps/or_app/test/clip_animation_mask_channels_test.dart` (four lanes: a clip with no mask offers no mask channel, a masked clip offers all five, adding a keyframe seeds it from the mask on the clip, mask keyframes on disk are shown and removable) | unit, cli, widget |
| AC17b | `apps/or_app/test/viewer_mask_overlay_test.dart`: the `maskMap` group (identity maps layer space onto the frame; a 500/1000 clip maps (0,0) to (160,90); v runs down so a mask near the top stays near the top; `unmap` inverts `point` under a scaled, moved and rotated clip), the `maskShapeUv` group (a full-layer mask covers 0..1, a half-width one spans half, a quarter turn swaps the long axis, a layer rotation turns the corners with the picture), the `withMask` group (writes the mask and states `updateMask`, and keeps the blend, key, grade, curve and LUT), and the `ViewerMaskOverlay gestures` group (`a drag on the shape commits exactly once`, `the mask leaves the transform overlay alone`, `a corner handle resizes instead of moving`, `a click with no movement commits nothing`, `a disabled overlay ignores the pointer`); `apps/or_app/test/viewer_transform_overlay_test.dart::a click with no movement commits nothing` holds the same rule on the transform box | widget |
| AC17c | `crates/or_core/src/timeline.rs::{the_identity_pin_changes_nothing_and_a_trapezoid_does, a_homography_carries_each_corner_onto_its_own_point, a_pin_with_a_collapsed_corner_is_refused_rather_than_drawn, a_stored_pin_is_validated_with_the_clip_that_carries_it}`; `crates/or_render/tests/corner_pin.rs::{an_identity_pin_leaves_the_picture_where_it_was, a_trapezoid_narrows_the_far_edge_and_keeps_the_near_one, one_moved_corner_slants_the_edge_it_belongs_to, a_pin_that_cannot_be_solved_falls_back_to_the_unpinned_picture}`; `crates/or_render/src/lib.rs::{the_pin_travels_in_the_two_trailing_rows_of_the_layer_uniform, a_layer_without_a_pin_carries_the_identity_homography}`; `crates/or_app_bridge/src/api/project_clip_settings.rs::{a_pin_makes_the_round_trip_through_the_view_the_panel_reads, a_folded_pin_is_refused_when_it_is_written, a_pin_that_lands_on_the_frame_is_stored_as_no_pin, an_adjustment_layer_refuses_a_pin_it_could_not_use}`, `crates/or_app_bridge/src/preview.rs::a_pinned_layer_never_takes_the_direct_path`; `crates/or_cli/tests/semantic_cli.rs::headless_corner_pins_are_written_refused_and_cleared`; `apps/or_app/test/viewer_corner_pin_overlay_test.dart` (thirteen lanes: the identity's corners, a pin outside the layer, a bowtie refused, three collinear corners refused, `withCorner`, the four handles drawn, one corner dragged alone, the interior moving all four, a folded drag committing nothing, a click committing nothing, a disabled overlay, a clip with no pin, and `withCornerPin` leaving the mask/key/grade/curve/blend alone); `apps/or_app/test/widget_test.dart::a corner typed into the inspector is a pin the file keeps` (the inspector's own path: enable, seed from the frame, type two corners, apply, read `updateCornerPin: true` and the two typed values, then clear and apply again) | unit, gpu, cli, widget |
| AC18 | `crates/or_app_bridge/src/preview.rs::a_masked_layer_never_takes_the_direct_path` | unit |
| AC13 | `crates/or_app_bridge/src/preview.rs::a_reversed_video_clip_drops_its_own_soundtrack_from_the_program` (a clip with sound loses it when reversed and gets it back when played forwards), `::a_reversed_audio_clip_is_silent`, `::undoing_a_reverse_restores_the_soundtrack`; `apps/or_app/test/widget_test.dart::reversing a clip with sound asks before it silences it` (dialog present, `reversedCalls` still 0 before it, cancel leaves the switch off), `::a clip with no sound reverses without asking`; `scripts/ui_scenarios/reverse-audio.json` | unit + widget + journey |
| R5a | `crates/or_track/src/estimate.rs::tests::{a_picture_smaller_than_the_canvas_moves_the_layer_further_than_it_measured, a_layer_scaled_down_moves_less_than_its_picture_travelled, the_transform_channel_is_the_shift_in_canvas_units_with_y_flipped}` (the conversion: a 960-wide picture moves the layer ten milli-units for ten pixels whatever the canvas, a half-scale layer moves five, and the vertical channel is flipped once); `crates/or_track/src/estimate.rs::grid_tests` (five lanes on the patch grid: a textured patch among blank ones says it cannot tell, the whole frame follows the shift every patch agreed on); `crates/or_track/src/analysis.rs::tests::{a_walk_that_sees_one_frame_cannot_describe_a_path, a_gap_is_reported_rather_than_bridged, an_unusable_frame_rate_is_refused_before_any_decoding, the_stride_is_honoured_and_reported_through_the_sample_times, a_pan_longer_than_the_search_radius_is_still_followed_all_the_way, a_still_shot_produces_a_flat_channel_that_says_the_layer_did_not_move, the_reference_frame_is_a_zero_on_the_channel_rather_than_the_first_shift, a_channel_never_writes_a_value_the_validator_would_refuse}`; `crates/or_track/src/luma.rs::downscale_tests::the_working_factor_leaves_a_patch_that_can_still_be_measured`; `crates/or_app_bridge/src/api/project_tracking.rs::tracking_tests::{a_pan_written_into_a_file_comes_back_as_keyframes_on_the_clip, a_sequence_with_no_frame_rate_is_refused_rather_than_guessed_at, a_text_clip_has_no_picture_to_follow}`; `crates/or_cli/tests/semantic_cli.rs::headless_follow_motion_writes_position_keyframes_to_the_file` (the saved file, not the reply); `apps/or_app/test/clip_tracking_panel_test.dart` (four lanes: the two buttons ask for different walks, a walk reports frames and travel, a refusal says why) | unit, integration, cli, widget |
| AC33 | `crates/or_app_bridge/src/api/project_tracking.rs::tracking_tests::a_pan_written_into_a_file_comes_back_as_keyframes_on_the_clip` (a generated 320x240 panning file, walked back out of the real decoder: twenty measurements, twenty keyframes, `moved_pixels_x` −108 against a 114-pixel pan and the last `x_milli_canvas` in −420..=−280; **proven red** by deleting the dispatch — `left: 0 right: 20`); `crates/or_cli/tests/semantic_cli.rs::{headless_follow_motion_writes_position_keyframes_to_the_file, headless_follow_motion_refuses_an_attached_project, headless_follow_motion_refuses_a_clip_with_no_picture}` | integration, cli |
| AC34 | `crates/or_track/src/analysis.rs::tests::{a_correction_is_a_track_that_holds_the_shot_still, a_panning_shot_moves_the_channel_the_way_the_picture_moved}` and `crates/or_track/src/stabilise.rs::tests::a_shake_is_pushed_back_towards_the_average`, which assert on the corrected PATH's travel rather than on the corrections. Two earlier forms of this lane were red for exactly the reason AC34 names — asserting `fought < drift` measured 12 tracked against 19.38 corrected, and asserting less jitter among the corrections measured 3 raw against 3.19 corrected; the passing form asserts `jitter(corrected) < jitter(walked) / 2.0` | unit || AC34 | `crates/or_track/src/analysis.rs::tests::{a_correction_is_a_track_that_holds_the_shot_still, a_panning_shot_moves_the_channel_the_way_the_picture_moved}` and `crates/or_track/src/stabilise.rs::tests::a_shake_is_pushed_back_towards_the_average`, which assert on the corrected PATH's travel rather than on the corrections. Two earlier forms of this lane were red for exactly the reason AC34 names — asserting `fought < drift` measured 12 tracked against 19.38 corrected, and asserting less jitter among the corrections measured 3 raw against 3.19 corrected; the passing form asserts `jitter(corrected) < jitter(walked) / 2.0` | unit |
| R5b | `crates/or_core/src/timeline.rs::{effect_schema::every_effect_schema_covers_every_value_it_carries, effect_schema::every_effect_round_trips_through_its_wire_values}` (24 kinds, and the four new ones round-trip through their own two slots); `crates/or_render/tests/stylize.rs` (nine lanes: bands displaced independently and drawn identically twice, a flat picture has no edges, an edge lands where it is, a sketch inverts the same edges, the tape look separates colour from luma and darkens alternate rows); `crates/or_core/src/effect_catalog.rs::tests::every_effect_the_renderer_draws_is_in_the_catalog`; `crates/or_app_bridge/src/api/project.rs::effect_kind_table_tests::{every_effect_kind_code_is_distinct_and_reaches_the_last_kind, every_kind_the_writer_knows_is_appended_when_a_caller_names_it}`; `crates/or_app_bridge/src/api/project_clip_settings.rs::visual_write_tests::{a_caller_that_names_one_effect_ends_with_that_effect_on_the_clip, a_caller_that_changes_one_effect_replaces_only_that_entry}` | unit, integration |
| AC35 | `crates/or_render/tests/stylize.rs::an_edge_detector_draws_a_diagonal_almost_as_hard_as_a_vertical` (**proven red**: replacing Sobel with axis differences measured `1.400` against a bound of 1.25), `crates/or_render/tests/stylize.rs::a_glitch_displaces_each_band_by_its_own_amount` (**proven red**: shifting the whole picture produced `[-1, -1, -1, -1]`); `crates/or_cli/tests/semantic_cli.rs::the_stylize_looks_reach_the_file_with_the_numbers_they_were_given` (the saved file, the two-number pairs kept when only one is named, and a zero distance removed rather than stored; **proven red** by not reading the value already on the clip); `apps/or_app/test/widget_test.dart::the_four_stylize_looks_reach_the_clip_through_the_inspector` (**proven red** on the band unit: `Expected: <125> Actual: <13>`); `apps/or_app/test/effect_kind_naming_test.dart::every effect the engine can send has a kind here` (reads `wire_name` out of the engine's source, and was red until the app's table learned the four kinds) | unit, cli, widget |
| R3ak | `crates/or_core/src/transition_preset.rs::tests::{a_preset_remembers_which_cut_it_was_captured_from, a_preset_file_without_a_side_reads_as_the_incoming_cut}` (both directions, because a field that always answered `Entering` would pass a one-sided check; and the old file that has no side reads as the incoming cut), `crates/or_app_bridge/src/api/effect_library.rs::tests::{the_cut_a_preset_was_captured_from_survives_into_the_view, a_saved_transition_is_listed_with_a_line_a_menu_can_show}` (the view a picker applies from carries the side, and the line names it), `crates/or_cli/tests/semantic_cli.rs::a_transition_preset_is_saved_from_a_cut_and_comes_back_exact` (**proven red**: `save` storing `TransitionSide::Entering` whatever `--which` said, `left: String("in") right: "out"`), `apps/or_app/test/widget_test.dart::a preset saved from the outgoing cut lands on the outgoing cut` (**proven red**: the inspector applying every preset to the incoming cut, `Expected: fadeThroughBlack Actual: none`) | unit, cli, widget |
| AC36 | `crates/or_app_bridge/src/api/project_preview.rs::clip_transition_preview_tests::the_join_is_drawn_over_the_clips_own_picture` (**proven red**: the cheater drew the swatch at the clip's shape, so the PNG comparison failed and the media refusal lane reported `a clip with no picture cannot be previewed`), `::a_vertical_clip_is_fitted_inside_the_box_rather_than_stretched`, `::a_clip_with_no_readable_media_is_refused` (`MEDIA_UNREADABLE`, empty png), `::an_unknown_join_is_refused` (`TRANSITION_NOT_FOUND`); `crates/or_render/tests/transition_preview_footage.rs` (seven lanes: the join runs over the pixels it was given, a wrong-size picture and a past-the-end progress are refused, NV12 converts through the documented limited-range coefficients on a FOUR-POINT curve 16→0 / 40→28 / 126→128 / 235→255 which rejects a full-range mapping — **proven red** by dropping the `- 16.0`, `luma 16 converted to [19, 19, 19, 255]` — a short NV12 buffer is refused, resampling AVERAGES — **proven red** by sampling one corner, `a one-pixel checkerboard averaged to 0, which is a sample rather than an average` — and a wrong-size buffer is refused); `apps/or_app/test/transition_preview_test.dart::{a drag on the scrubber holds the frame it lands on, a held frame does not move when the pass would have ticked, a paused preview offers no scrubber to drag}` (**proven red** by deleting `_controller.stop()`, which let a tick recompute the step: `Expected: '100% through the join, held' / Actual: '33% through the join, held'`); `apps/or_app/test/widget_test.dart::{the join is drawn over the clip the picker is standing on (**proven red**: `Expected: non-empty / Actual: []`), a saved transition can be looked at without being chosen (**proven red**: the tile drawn from the form's kind instead of the preset's, `the saved kind must be the one being drawn`)}` | unit, widget |
| AC39 | `crates/or_app_bridge/src/preview.rs::a_pre_fader_send_does_not_follow_the_track_fader` (**proven red**: the tap moved after the fader, and the pre-fader branch made a split — the second only after the lane was strengthened with the half-send pair), `crates/or_core/src/timeline.rs::{a_send_remembers_where_it_was_taken_from, a_pre_fader_send_without_a_bus_is_refused}`, `crates/or_cli/tests/semantic_cli.rs::a_track_remembers_where_its_send_is_taken_from` (**proven red**: `unwrap_or(false)` reset the tap on every write; the tap forced on; the bus guard dropped), `apps/or_app/test/track_bus_picker_test.dart::{the send says where it is taken from, and writing it tells the engine so, a track outside every group is not offered a tap}` (**proven red**: the write flag dropped, the tap also writing the level, and the block drawn with no bus) | unit, cli, widget |
| AC47 | `crates/or_core/src/timeline.rs::{a_muted_bus_is_silent_even_when_it_holds_a_room, a_bus_mute_and_solo_are_written_only_when_they_are_set}`, `crates/or_app_bridge/src/preview.rs::a_muted_bus_contributes_nothing_and_unmuting_restores_it` (**proven red**: the mute branch removed leaves the room's tail at 0.00003067973855834146), `crates/or_app_bridge/src/api/timeline.rs::editing_a_room_leaves_the_mute_and_solo_alone`, `crates/or_cli/tests/commands.rs::a_bus_can_be_muted_and_soloed_without_losing_its_room`, `apps/or_app/test/track_bus_picker_test.dart::{muting a group sends both flags, and only mute changed, the mute switch is lit between presses, a group with no mute control where a track has no group}` (**proven red**: the write not folded back into the dialog leaves the chip unlit — `Expected: true Actual: <false>`) | unit, cli, widget |
| AC37 | `crates/or_core/src/transition_preset.rs::tests::{a_preset_remembers_which_cut_it_was_captured_from, a_preset_file_without_a_side_reads_as_the_incoming_cut}`, `crates/or_app_bridge/src/api/effect_library.rs::tests::the_cut_a_preset_was_captured_from_survives_into_the_view`, `crates/or_cli/tests/semantic_cli.rs::a_transition_preset_is_saved_from_a_cut_and_comes_back_exact` (both edges through one clip; **proven red** on the side being dropped at save), `apps/or_app/test/widget_test.dart::a preset saved from the outgoing cut lands on the outgoing cut` (**proven red**: `Expected: fadeThroughBlack / Actual: none`) | unit, cli, widget |
| AC38 | `crates/or_core/src/application/tests/linking.rs::linking_a_clip_that_is_already_in_a_group_does_not_strand_its_old_partner` (**proven red**: the abandoned member kept the old group id and the file would not decode), `apps/or_app/test/widget_test.dart::{a group draws a bracket around the clips it holds, an unlinked clip draws no bracket, a group with one member loaded draws no bracket}` (**proven red** twice: the walk skipping every named group draws no join; removing the `members.length < 2` guard draws a bracket around a single loaded clip) | unit, widget |
| R-ONE-WORD | `crates/or_audio/src/sfx.rs::the_catalogue_and_this_renderer_name_the_same_sounds` — the rendered ids and the catalogue's sound-effect ids must be one list in one order; `::every_generated_sound_is_named_after_its_catalogue_entry` also asserts the catalogue carries a non-empty label, summary and tags for every rendered id. **Proven red** by renaming one rendered id: `assertion left == right failed … left: [… "or-sfx-chime-extra"] / right: [… "or-sfx-chime"]` | Rust unit |


Recorded test gaps: no CPU-cost measurement of keyframe sampling under load; no
Debian or Windows noise-gate run. The transition parity gap recorded here was
closed on 2026-11-14 by
`crates/or_render/tests/preview_export_parity.rs::a_transitioned_layer_is_the_same_picture_in_both_output_layouts`.

## Non-goals and rejected alternatives

- Effect-parameter keyframes, effect stacks beyond the closed set, HDR,
  hardware-accelerated effects, spectral denoising and per-stream selection are
  out of scope. Masks and adjustment layers used to be listed here and are not
  any more: both ship, and a non-goal that a shipped feature contradicts is a
  document disagreeing with the product. **Keyframed masks** stay out of scope
  for the reason R3b gives — they are a separate work item, not a parameter of
  this one.
- A graph editor for effect parameters was deferred; the closed set has no
  continuous parameter surface to graph yet.
- Storing a preset name instead of keyframes was rejected: the project stores
  what it renders, so a preset is only a way to write keyframes.
- Making noise reduction a waveform edit (a "clean audio" rendered file) was
  rejected for timeline clips: it is clip state, so it stays reversible and
  export and preview agree. The media-library clean-audio action still writes a
  new WAV for library-level use.

## Open decisions

- **Effect and transition parity check — partly closed 2026-11-13.** Preview and
  export share one evaluation path (R16), and that path is now pinned where the
  defects were: a typed-effect unit test fixes the exact pixels of brightness,
  contrast, saturation and blur; two more fix the two ways the blur went wrong
  (light conservation over transparent neighbours, and a transparent hole taking
  its neighbours' colour); and the compositor parity lane gained a size-scaled
  caption row so the two output layouts are compared at a non-unity render scale,
  not only at 1:1. What remains open is narrower than before: no test yet compares
  a *transition* (cross dissolve, fade through black, wipe) between the two
  outputs, and the per-effect tolerance table for a future effect whose preview and
  export legitimately differ is still a product decision rather than a recorded
  number. The 30 dB / 0.5 px floor from the renderer spec applies until one is
  written, and it is not lowered for a new effect. **Animation parity is closed
  (2026-11-13)**: `crates/or_render/tests/preview_export_parity.rs::a_keyframed_layer_changes_the_picture_over_time_and_both_layouts_follow_it`
  samples a keyframed layer at three times and asserts both that the two layouts
  agree within the 30 dB floor at each instant and that the picture follows the
  curve. Before it every parity lane compared two layouts of ONE still
  composition, so a path that ignored the animation and painted the rest pose
  would have passed all of them. **Transition parity is closed (2026-11-14)** by
  `crates/or_render/tests/preview_export_parity.rs::a_transitioned_layer_is_the_same_picture_in_both_output_layouts`,
  which runs all three kinds, entering and leaving, at 0 / 50 / 100 % progress
  through the same `process_visual_rgba` the app calls, and asserts the two output
  layouts agree at the 30 dB floor with the ink in the same place — plus that an
  entering wipe and an entering cross dissolve actually reveal more of the frame as
  they progress, which is the half a two-layout comparison cannot see. What remains
  open here is only the per-effect tolerance table.
- **Cost under load — partly closed 2026-11-13.** The noise gate was measured
  2026-11-12 on macOS, one-clip 3 s gated project through the mixer: mix mean
  0.004 ms at 18 dB against 0.003 ms at 0 dB, p99 0.006 against 0.005, zero
  overruns. The gate is a rounding error against the 10 ms deadline on this
  material. The spatial effects were measured on the same host through
  `crates/or_render/tests/compose_stage_cost.rs::visual_effect_stage_cost`, one
  1080p RGBA frame whose source is a real rasterised title: copy 0.4 ms,
  brightness 3.1, contrast 3.5, saturation 3.8, blur 27.6 ms (8 px, and flat to
  128 px because the pass count is radius-independent), full four-effect stack
  36.7 ms. So a blur is ~70x a colour grade and is the only effect that needs a
  budget of its own; the others sit inside the frame's decode cost. The blur was
  50.2 ms before its sliding-window rewrite in the same change. Debian and Windows
  stage rows are still unmeasured, so no cross-host claim is made.
- **Non-macOS audio runs.** Noise-gate behaviour is measured on one host; Windows
  is UNVERIFIED. Debian now has its device path verified and the loopback signal
  measured, but not the gate's audible effect, because that host cannot be
  listened to.
- **Effect stack semantics.** More than one instance of the same effect is
  permitted up to the bound, but the ordering rule between instances of different
  effects is fixed by the stored vector, not by an explicit product decision.
- **Reversed clips and audio — DECIDED 2026-11-15, option 3, implemented.**
  The owner answered the decision request
  ([evidence/2026-11-13/reversed-audio-decision-request.md](../../../evidence/2026-11-13/reversed-audio-decision-request.md))
  with option 3: reverse the picture, mute the clip's own sound, and disclose it
  before the edit. The disclosure dialog is required, not optional.

  **What the tree does now.** A reversed media clip is dropped from the preview
  program's `audio_clips` at both construction sites
  (`crates/or_app_bridge/src/preview.rs`, the video track's own soundtrack and
  the audio track's clip), so preview and export cannot disagree: they read one
  program. The picture still reverses through `mapped_source_time`. Nothing about
  the clip's content, `settings.audio` or source range changes, so playing
  forwards again restores the sound exactly, and undo/redo of the reverse command
  is ordinary clip history.

  **Why option 3 and not the other two.** It makes one rule out of three —
  *the mixer only ever plays a media clip's audio forwards* — which also covers
  the rate cases that were already silent. Option 2 (picture only, sound
  forwards) leaves a soundtrack that contradicts the picture and is
  indistinguishable from a bug; option 1 (synchronous reversal) needs a direction
  in the real-time mixer's position arithmetic and a backward decode walk, which
  is its own project and is recorded as the roadmap answer if reversed audio is
  ever requested as a feature.

  **The disclosure, in all four places the action can be invoked.** The
  inspector's switch, the timeline context menu, the command palette entry and
  the keyboard shortcut all route through `confirmReverseTimelineClip`
  (`apps/or_app/lib/screens/editor_timeline_dialogs.dart`) whenever the clip's
  media carries an audio stream. The label reads "Play backwards (silent)" in
  that case and plain "Play backwards" when there is nothing to disclose. The
  clip view carries `has_audio` (`crates/or_app_bridge/src/api/views.rs`,
  populated from the library's stream metadata in `api/project.rs`) so the UI
  answers the question without paging the library itself. Cancelling pops the
  dialog and writes nothing: no command, no revision, no history entry.

  **Illustrated behaviour**, for one 4 s clip whose audio is `A B C D` (one
  letter per second) and whose picture frames are `1 2 3 4`:

  | state | picture | audio |
  |---|---|---|
  | forward | `1 2 3 4` | `A B C D` |
  | reversed | `4 3 2 1` | silence |
  | reversed, then split at 2 s | `4 3` + `2 1` | silence + silence |
  | reversed, then played forwards again | `1 2 3 4` | `A B C D` restored |
  | frozen (video only) | `1 1 1 1` | audio untouched, as today |

  **What the capability text says now.** The MCP description of
  `timeline set-clip-playback` and the `or --help` tail both state that
  `reversed` flips the picture and that a reversed clip plays silent, that the
  clip keeps its audio, and that setting it back to false restores it. Before
  this change both promised "direction for video and audio" and the audio path
  silently ignored the flag.

  **Coverage.** Preview playback drops the clip (the program is the single
  source); streaming and cached export both read the same program, so parity is
  by construction rather than by two matching implementations; save/reopen keeps
  the flag as ordinary content
  (`a_reversed_media_clip_round_trips_and_stays_forward_by_default`); undo/redo
  is asserted directly (`undoing_a_reverse_restores_the_soundtrack`).
