# 2026-11-13 — a rebase that kept the wrong curve, and an IPC host with no ceiling

Last reviewed: 2026-11-13

Scope: the review pass that followed `0327ba9f`, on the local macOS host. This is
the receipt for `d15c55c0`, `365b2f89` and `5a4da25b`. The durable rules live in
[effects-audio/spec.md](../../specs/features/effects-audio/spec.md) (R6a) and
[ui-harness.md](../../operations/ui-harness.md); this page records what was
measured and what each change was for.

## Why this session exists

`0327ba9f` made every re-cut edit rebase a clip's animation instead of copying it
verbatim, and its doc claimed a piece "holds the same value the original track
held at every instant of the piece". A read-only BeautifulRust review of that
change found the claim false in two independent ways, and found two more defects
in the same function. It also found the local IPC host had no bound on how long a
connection could live and reported a failed save as a generic server state error.

## Defects found and fixed

### 1. A rebase bent every curve it cut through (`d15c55c0`)

Two mechanisms, both from re-anchoring:

- A partial segment kept the easing of the segment running through the cut and
  re-applied it over the shorter span. A cubic ease is not affine, so the second
  half of an ease re-normalised into its own segment is a different curve.
- A piece holding no interior keyframe collapsed the whole arc to a straight
  chord between two sampled endpoints.

Measured through the shipped CLI on a 4 s text clip with opacity `0@0 ease_in →
10000@4`:

| instant | before the trim | after `trim-clip --edge start --to 2/1` |
|---|---|---|
| t = 2.2 s | 1664 | 1259 |

and on a 2 s bounce clip split at 728 ms, the right half became a near-flat
`[0:9990, 1.272:10000]` where the original dipped to about 7656 — the bounce was
gone. Both are visible on the render path: the parity lane and every unit test up
to that point used `Linear` only, which is why nobody saw it.

The fix subdivides a link that touches a piece edge into straight pieces until it
tracks the original within one thousandth of the channel's travel. Whole segments
between two original keyframes are untouched and stay exact.

### 2. The same command could still produce settings its own validator rejects (`d15c55c0`)

`sample_at` interpolates through the easing, and `ease_out_back` overshoots: with
`0 → 10000` the curve peaks at **10877**. `recut` wrote that sampled number into a
`Keyframe`, and `ClipAnimation::is_valid_for_duration` requires opacity in
`0..=10_000`, so validation rejected the clip and the edit failed with
`INVALID_ARGUMENTS` — the exact defect `0327ba9f` set out to remove:

```
or timeline add-keyframe --channel opacity --at 0/1 --value 0 --easing ease_out_back
or timeline add-keyframe --channel opacity --at 2/1 --value 10000
or timeline trim-clip --clip C --edge start --to 1/1
→ {"error":{"code":"INVALID_ARGUMENTS","message":"operation arguments are invalid"}}  exit 3
```

Pins are now clamped into the channel's own range (opacity, position, scale,
rotation), which is what R7 already says the renderer does.

### 3. The keyframe bound dropped the last value the piece shows (`d15c55c0`)

The guard used `truncate(MAX_KEYFRAMES_PER_CHANNEL)`, which drops from the tail:
on a channel already holding 64 keyframes, a full-length trim lost the closing pin
and every later point silently — exit 0, no warning, a different last frame. The
end pins now always survive and the interior is thinned evenly. Verified with a
64-keyframe channel trimmed to 62 s: the kept channel stays within the bound and
still ends on the value the clip painted there.

### 4. Every piece cloned a `String` it then overwrote (`d15c55c0`)

`TimelineClipState::recut` cloned `settings` and the whole state (including
`ClipContent::Text`'s `String`), and all 15 call sites immediately overrode
`content` in a struct-update. `overwrite_insert` does this per overlapping clip on
a track that may hold 100 000 clips. `recut` now takes the piece's content, which
every caller already computed.

### 5. A connection with no deadline and no ceiling (`365b2f89`)

The accept loop spawned a thread per connection with no read timeout anywhere in
`or_ipc`, and the read happened *before* the token check, so any local process
could park threads forever. The handshake now has a 30 s read and write deadline
and at most 64 connections are served at once. The deadline covers the request
frame only — a motion render that takes a minute still completes.

### 6. A bad frame looked like a dead server (`365b2f89`)

A frame that arrived but was not UTF-8 or not JSON closed the socket with **no
response**. `IpcProtocolError::InvalidFrame` is what the client reports for
end-of-stream, so "you sent bad JSON" and "the server died" were the same event.
Both cases now answer with `InvalidFrame` / `InvalidRequest`, echoing the request
id when the envelope carries one.

### 7. A failed save named the server, not the cause (`365b2f89`)

`DestinationExists` and `StorageFailure` both mapped to `ServerStateError`, and
`IpcResponseResult::Error` carries only the code, so a full disk, a read-only
directory and an existing destination all reached the user as "local IPC server
state rejected the request". They map one-to-one now and the CLI says what to do:

- `StorageFailure` → "the project could not be written: check free space and the
  directory's write permission"
- `DestinationExists` → "a file already exists at the destination; choose another
  path or remove it"

### 8. The committed journey depended on an uncommitted server (`5a4da25b`)

`scripts/ui_scenarios/voiceover-local.json` is committed and the gate counts it as
evidence, but `docs/reference/quality.md` said its fake speech server was
"throwaway [and] not committed". On this host nothing was listening, so step 19
timed out waiting for `Connected` — a missing precondition that reads as a dialog
defect.

`scripts/fake_local_tts.py` is now committed. Building it exposed one thing worth
recording: its first version read only `Content-Length`, and **Dart writes the
JSON request body chunked with no `Content-Length`**, so the stand-in saw an empty
body and answered `404 Voice not found`. The server log line `POST
/v1/audio/speech voice=None` looked exactly like a client that forgot the voice
id; the real cause was the reader. With chunked bodies handled, the journey passes
all 25 steps.

## What this round did not change

- The reversed-audio question. Still open, still owner-decision only; the
  revision was a link-depth fix in
  [reversed-audio-decision-request.md](reversed-audio-decision-request.md).
- No tolerance was invented. The subdivision threshold is one thousandth of the
  channel's travel because the sampler already expresses time inside a segment as
  whole permille (`permille_between`), so a smaller value difference is below the
  resolution the animation itself is described at.
