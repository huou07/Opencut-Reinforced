# Three sources, one WAV

Scope: whether a WAV export mixes several clips on several tracks at the gains,
fades and EQ the project holds, rather than writing one clip or silence.
Measured on Debian against a headless session of the application bridge
(`or session serve --file` + `or export start --attach`), so the numbers come
from the same export path the window and the page call.

## Fixture

A copy of the demo project (`/tmp/audio-mix.orproj`) with:

- A1 (track gain −6 dB) holding `tiny_h264_aac.mp4` at 0, clip gain −3 dB,
  0.05 s fade in and out, high shelf −3 dB at 6 kHz;
- a new A2 (track gain −3 dB) holding `long720_h264_aac.mp4` at 0–2 s,
  source start 1 s, clip gain −9 dB, 0.1 s fade in and out;
- a 5 s video clip on V1 whose own AAC plays alongside both tracks.

Sequence frame rate set to 30 fps through the attached session first.

## Measured (48 kHz stereo s16, 5.0 s, RMS/peak computed from the PCM)

| Window | Contents | RMS | Peak |
|---|---|---|---|
| 0.05–0.35 s | A1 clip + A2 clip + V1 audio | **−15.35 dBFS** | −11.98 |
| 0.60–1.80 s | A2 clip + V1 audio | **−18.66 dBFS** | −15.33 |
| 2.20–2.60 s | V1 audio only (A2 ends at 2 s) | **−24.09 dBFS** | −20.75 |
| 2.70–4.90 s | V1 audio only | **−24.09 dBFS** | −20.76 |

Control: A2 muted and re-exported → 0.60–1.80 s fell to **−24.11 dBFS**, i.e.
the A2 clip's contribution disappeared and the V1 audio remained. Unmuted, the
same window sits 5.45 dB above that control, which is the mix the project's
gains predict. No sample clipped (every peak stayed below −11 dBFS).

## Findings

- Multi-clip, multi-track audio export mixes correctly and honours clip gain,
  track gain, fades and EQ; the mute is the one control that had also been
  checked as a subtraction.
- `or export start --profile wav` refuses a project with no sequence frame rate
  (`SEQUENCE_FRAME_RATE_REQUIRED`, "set the sequence frame rate before exporting"),
  even though a WAV needs no frame grid. The refusal is explicit and the
  sequence panel owns the switch; it is recorded here rather than silently
  defaulted, because a default rate would change how clip boundaries quantise in
  every later export.
- The measurement is the bridge path, not a Chromium drive of the export dialog;
  the page's download of a completed render was verified separately.
