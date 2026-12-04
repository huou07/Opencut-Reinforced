# A mixer that could not say which failure it was

Date: 2026-11-28
Host: Debian, i5-13500T
Crates: `or_app_bridge`, `apps/or_app`

## What was wrong

The previous round taught the viewer banner to read a code instead of the engine's
sentence, for a picture that would not decode. The audio path beside it had the
same shape and no such fix: every mixer failure was stored as a plain string at the
moment it happened —

```rust
fn set_audio_error(error: &Mutex<Option<String>>, message: &str) {
    let mut current = lock(error);
    if current.is_none() {
        *current = Some(message.to_owned());
    }
}
```

— and folded into the snapshot as that string. Eleven call sites wrote eleven
different sentences, most of them the decoder's:

```
"audio playback range overflowed"
"audio block time overflowed"
"the playback speed cannot be stretched"
"audio mixer produced an incomplete frame"
decode_error.to_string()          // "audio output failed: No such file or directory"
prime_error.to_string()
```

The snapshot had one code for all of it, `AUDIO_PLAYBACK_FAILED`, so even a reader
that looked at the code learnt nothing.

## What shipped

A failure is a record with a KIND:

```rust
struct AudioFailure { kind: AudioFailureKind, code: &'static str, detail: String }
enum AudioFailureKind { Source, Device, Internal }
```

Three kinds, because there are three different moves: relink the clip, choose
another output, or play on without sound. `set_audio_error` takes the record, the
snapshot takes its `code` and its `message()`, and the export path — which wants an
engine detail rather than a sentence — reads the same record's `detail`.

The code is matched, not stored: `start_owned` maps the opener's code onto one of
three `'static` names, so a caller cannot introduce a string no surface has a
sentence for.

## The four mutants

| mutant | result |
|---|---|
| the snapshot folds `detail` instead of `message()` | `the engine's detail must not be the sentence: decode failed` |
| the device sentence loses its next step | the separation lane RED |
| a source failure carries `AUDIO_PLAYBACK_FAILED` | sentence lane and snapshot lane RED — `left: "AUDIO_PLAYBACK_FAILED"` |
| the app's table returns the message for an audio code | `AUDIO_SOURCE_UNREADABLE must not repeat the mixer's own words` |

## What this is not

- Not a mixer fix. A clip whose audio will not decode still plays silently; the
  sentence now says which clip-shaped thing to do about it.
- Not exhaustive: the eleven call sites collapsed onto three kinds, so a failure
  that is genuinely neither (a budget exhausted mid-block, say) reads as
  `AUDIO_PLAYBACK_FAILED` with "playback continues without sound". That is the
  honest bucket, not a precise one.
- The device sentence tells a person to open Settings; the round did not verify
  that the Settings surface actually offers an output picker on every host.
- No lane drives a real sound card into failure. The `Source` and `Internal` paths
  are exercised through the record itself, and `Device` through its sentence; the
  device actually stopping is measured only by the earlier proof that the clock
  works at every speed.
