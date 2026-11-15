# Owner decision required — what should reversing a clip do to its sound?

Status: **ANSWERED 2026-11-15 — option 3, with the disclosure dialog required.**
Implemented and verified; the shipped rule is recorded in
[effects-audio/spec.md](../../specs/features/effects-audio/spec.md) AC13 and
under Open decisions. This page is kept as the decision record.

Last reviewed: 2026-11-13

Scope: one product question, and the impact each answer has on preview, timeline,
undo/redo and export. The engineering analysis is in
[effects-audio/spec.md](../../specs/features/effects-audio/spec.md) under Open
decisions; this page is the decision request. Read that page for the code
references.

## The question

Today the UI offers "Play backwards" on every media clip, and the CLI's tool
description promises that `reversed` "flips direction for video and audio". The
video path honours it. The audio path does not: `AudioClip` carries no `reversed`
field, so both construction sites drop it. A clip reversed from the inspector
plays its picture backwards over sound that still runs forwards.

Whichever way this is answered, one of the two must change — the behaviour or the
promise — because the two disagree right now, and preview and export currently
disagree with the stated contract in the same way.

## The three answers, and what each one costs

| | Picture | Sound | What a user sees | Engineering |
|---|---|---|---|---|
| **1. Reverse together** | backwards | backwards, synchronised | A "reverse a moment" effect whose ambience also runs backwards | Highest: the mixer's forward position arithmetic gains a direction; the streaming path needs a reversed block walk; the cached path reverses chunk order; a compressed audio stream needs a backward decode walk, because seeking it once per block is not viable |
| **2. Picture only (today)** | backwards | forwards, unchanged | A reversed shot whose soundtrack silently disagrees | None — already shipped. Needs the capability text and the toggle's label to say "picture only" |
| **3. Picture only, sound off** (recommended) | backwards | silence | A reversed clip is silent, and the action says so first | Low: reuse the rule the mixer already applies at non-1× speeds |

## Recommendation: answer 3, and say so before the edit

Three reasons:

1. **It makes one rule instead of two exceptions.** The mixer already renders at
   1× only and silences a clip at any other rate (`crates/or_app_bridge/src/preview.rs`,
   "the mixer renders at 1x; a speed other than 1x is therefore silent"). Reverse,
   freeze and rate are currently three separate stories; answer 3 is one sentence:
   *the mixer only plays a media clip's audio forward at 1×.*
2. **It cannot mislead.** Answer 2 is defensible only if every place that offers
   the toggle says "picture only", and the CLI description changes with it. A user
   who reverses a clip and hears the same music is entitled to call that a bug; a
   user who reverses a clip and hears nothing has been told what would happen.
3. **It cannot regress the audio deadline.** Answer 1 puts a direction into the
   real-time mixer's position arithmetic and adds a decoder capability, against a
   10 ms callback budget. Answer 3 touches no arithmetic on that path.

The honest cost of answer 3 is that reversing a clip that has sound now removes
its sound, which is destructive-feeling if it is silent about itself. So the
recommendation is **answer 3 plus disclosure, applied in one change**:

- The inspector's toggle and the "Reverse Selected Clip" command are labelled
  "Play backwards (silent)" whenever the clip's media carries audio.
- Applying it shows the consequence before the command: "Reversing this clip
  removes its sound, because reversed audio is not mixed." with Cancel / Reverse.
- The CLI's `reversed` description becomes "flips the picture; a reversed clip
  plays silent" rather than "flips direction for video and audio".
- A clip whose media has no audio stream applies with no dialog at all, because
  there is nothing to disclose.

## Impact of each answer on the four surfaces a reversed clip is observed through

| Surface | Answer 1 | Answer 2 | Answer 3 |
|---|---|---|---|
| **Preview** | Picture and sound both run backwards; needs the mixer direction | Picture backwards, sound forwards; no preview change | Preview plays the clip silent; the preview program already builds the audio clip, so it drops it |
| **Export** | The cached and streaming paths must both reverse, and the two must still agree (R16). This is the expensive half: two code paths plus a decoder change | No change | Drop the audio clip from the export program, same as preview, so the two still agree by construction |
| **Timeline** | No state change beyond the flag that already round-trips | No change | No state change. If the dialog is cancelled nothing is written and the revision does not move |
| **Undo/redo** | One command as today | No change | One command as today; the disclosure dialog is presentation only and must not add a history entry |

In all three answers the *timeline state* is already correct and already
round-trips: `reversed` is ordinary clip content, undo works because it restores
state, and the source-range arithmetic for split, trim, slip and roll of a
reversed clip was fixed earlier and is asserted by the editing spec's AC2. So the
decision changes only what the two output paths do with the flag.

## What is blocked on the answer, and what is not

Blocked: the mixer's treatment of `reversed`, the capability and UI copy, and the
AC13 test that would pin the chosen behaviour. AC13 is deliberately untested
today, because writing one now would encode a guess as a contract.

**Not blocked, and not waiting on this:** the split/trim/slip/roll arithmetic for
reversed clips (already correct and tested through the visibility the timeline
gives), the flag's round trip through save/reopen, the preview/export parity
lanes for sound that runs forwards, and every other item on the mission. The
recommendation above deliberately needs no new mixer arithmetic, so if the owner
picks answer 3 the work is small and local; if the owner picks answer 1, the
decoder work is its own project and should be scheduled as one.

## How to answer

Reply with the number. If answer 3 is chosen, say whether the disclosure dialog
is required or whether the label alone is enough — that is the only sub-decision
left, and it changes how much UI the change carries.
