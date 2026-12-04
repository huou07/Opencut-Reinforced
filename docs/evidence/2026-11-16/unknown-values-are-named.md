# A project that will not open says why

Date: 2026-11-16
Found while auditing the typed-effect-graph gap: the one thing a closed effect set
cannot survive is a project written by a build that has one more value than this
one, and nothing in OR could describe that.

## What the product did

A project naming an effect, track kind or font family this build has no variant for
answered:

```json
{ "error": { "category": "project_file", "code": "STORAGE_FAILURE",
  "message": "STORAGE_FAILURE: project document is invalid: project schema version 11 data is invalid" } }
```

The same sentence a truncated or hand-edited file produces, about a 3 MB document,
naming neither the value nor the position. The information existed: `serde_json`
had already produced `unknown variant \`brightness_v2\`, expected one of \`brightness\`,
… at line 1 column 2662`, and `decode_project` threw it away in
`map_err(|_| ProjectCodecError::InvalidV11Data)`.

This matters more here than it would elsewhere. OR stores the only copy of a
person's work in one JSON document; "data is invalid" is the message that makes
someone conclude their file is gone.

## The fix

`ProjectCodecError::UnknownNamedValue(String)` carries serde's own message, and
`unknown_name_from_v11` classifies **one** case into it:

```rust
fn unknown_name_from_v11(error: serde_json::Error) -> Self {
    let message = error.to_string();
    if message.contains("unknown variant") {
        return Self::UnknownNamedValue(message);
    }
    Self::InvalidV11Data
}
```

An unknown **variant** is what a newer writer leaves behind when a closed set grows
— a new effect, a new track kind, a new font — and it is the case a person can act
on by opening the file in a newer build. An unknown **field** stays a plain invalid
document on purpose: strictness about fields is a separate guarantee, a truncated
file produces the same message, and claiming "a newer version did this" there would
be a guess presented as a diagnosis.

The message now reads:

```
the project names something this build does not recognise (unknown variant
`brightness_v2`, expected one of `brightness`, `contrast`, …, at line 1 column
2662); it was probably written by a newer version of Opencut Reinforced
```

## Two defects in this fix, both caught by lanes

1. **The variant was named `UnknownEffectName`** and a lane caught it reporting a
   bad *track kind* under that name — `unknown variant \`motion\`, expected one of
   \`video\`, \`audio\`, \`text\`, \`caption\``. Renamed `UnknownNamedValue`. A
   diagnostic that names the wrong kind of thing is worse than a vague one, because
   it sends the person looking in the wrong place.
2. **The first classifier also accepted `unknown field`.** That made two existing
   lanes fail — `v6_text_model_round_trips…` and `v8_marker_codec…` — and they were
   right to: a field named `unexpected` is a damaged file, not a newer one. Narrowed
   to variants only.

## Tests

| Claim | Lane | Red by |
|---|---|---|
| a project naming an unknown value is refused *and told which* | `project_document::tests::a_project_naming_a_value_this_build_lacks_says_which_one` | `expected a named refusal, got Err(InvalidV11Data)` |
| an unknown track kind is named | `v6_text_model_round_trips_and_rejects_open_or_out_of_bounds_values` | now asserts the name rather than only the failure |
| an unknown font family is named | same lane | same |

Two existing lanes were **updated, not deleted**: they pinned `InvalidV11Data` for
an unknown track kind and an unknown font, which is now the worse behaviour. Each
still asserts that the project is refused; the message is asserted alongside it so
a later change cannot quietly make it opaque again.

## Limits

- Only the version-11 path is classified. Versions 1–10 keep their existing
  messages, because a file that old is more likely to be corrupt than written by a
  newer build.
- The other `map_err(|_| …)` sites in `decode_project` (the envelope, the format
  marker, the schema version) still discard serde's detail. They answer questions a
  person can resolve without it, so they are left as they are rather than changed
  for symmetry.
