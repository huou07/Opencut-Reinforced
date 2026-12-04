# The second place audio starts

Date: 2026-11-26
Host: Debian 13, Rust workspace at `a3ebd334` + this increment.

## The defect

`crates/or_app_bridge/src/preview.rs` refuses preview audio at any transport
speed other than 1×, because the mixer renders at 1× and anything else would
drift against the device clock:

```rust
if !start_audio || program.audio_clips.is_empty() || speed != RationalRate::ONE {
    (None, None)
}
```

That is `play_with_audio`. There is a SECOND path that can start the same mixer:
`complete_prepared`, which runs when a prepared frame has been bound and
registered, and starts audio *after the fact* if the transport is still playing:

```rust
playing && state.audio_playback.is_none() && state.audio_error.is_none()
```

It did not ask about speed at all. So a play at 2× took the direct route and was
correctly silent, and then the next prepared tick — the ordinary timer-driven
one — registered audio anyway, and the clip played at the wrong rate.

## How it was found

Reading the two sites while looking for something else: the direct path carries a
comment explaining the 1× rule, and the prepared path carries an equivalent-sized
comment explaining nothing of the kind. Two places making one decision is the
same shape as the publish defect in
`docs/evidence/2026-11-26/a-publish-that-outlasts-the-lock.md`, so the second one
was asked the same question.

## The lane, and what it measured

`crates/or_app_bridge/src/preview.rs::a_prepared_tick_at_a_non_unit_speed_does_not_start_audio`
— plays, sets the transport to 2×, ticks once, and asserts the prepared frame did
not register a mixer. Red before the fix:

```
test preview::desktop::android_preparation_tests::a_prepared_tick_at_a_non_unit_speed_does_not_start_audio ... FAILED
```

Green after. Removing the added `&& state.transport.speed() == RationalRate::ONE`
turns it red again, which is the only claim this page makes about the fix.

## The same shape in the UI

Reading the two speed menus while checking the rule above found it again: the
docked transport menu ends with "Audio plays at 1× only", and the full-screen
menu — the same six speeds, the same tooltip — ended with nothing. A person in
full screen chose 2× and learned the rule by hearing silence, and no lane
asserted the sentence in either menu.

Both menus now build their items from one `_speedMenuItems` function, so the two
cannot disagree, and `both speed menus offer the silent-audio note` drives it.
Replacing the shared constant with a different sentence turns the lane red.

## What this does NOT establish

- It does not add variable-speed audio: the mixer still renders at 1× only, and
  the menu still says so (R6).
- It is not a measurement of drift. The lane proves which gate was consulted, not
  how far the audio would have drifted had it run — that would need a real device
  and a stopwatch, and the rule that makes it unnecessary is the one being
  tested.
- The reported `play` path was already correct; this closes the other one.
