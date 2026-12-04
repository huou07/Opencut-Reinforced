# A lane about ordering was failing on a timing budget

Revision: `18ba1b57` failed on Windows; fixed in `b7510cfb`. macOS (Apple M5),
Debian (i5-13500T) and Windows (Core 5 120U).

## What happened

The Windows host failed `single_producer_and_callback_transfer_ordered_frames_across_threads`
in `crates/or_audio/src/lib.rs`, at a revision whose commit had not touched `or_audio`
at all:

```
thread 'tests::single_producer_and_callback_transfer_ordered_frames_across_threads'
panicked at crates\or_audio\src\lib.rs:1169:13:
producer and callback did not transfer every frame
```

The lane fed 4 096 frames from a producer thread into a 64-frame buffer while the
consumer rendered blocks of 128 samples, then required that every frame arrived, in
order, exactly once. It looked for that within **ten thousand polls**:

```rust
for attempt in 0..10_000 {
    consumer.render_into(&mut output, &token).unwrap();
    ...
    if attempt % 16 == 0 { std::thread::yield_now(); }
}
```

`render_into` returns immediately when the producer has not been scheduled yet. So the
loop's budget measures **how fast the consumer can spin**, not whether the producer is
working. On an idle machine ten thousand empty renders take long enough that the
producer finishes; on a busy one the consumer exhausted its count first and the lane
reported "did not transfer every frame" about a producer that was simply waiting for a
slice.

## The fix

A deadline instead of a poll count: `Instant::now() + Duration::from_secs(10)`. Ten
seconds is far past any plausible schedule and still fails fast on a real defect.

The property under test is unchanged: the frames must arrive in order and exactly once.
Proven by making the consumer skip a frame (`expected += 2.0`), which fails with the
same message the Windows host produced — so the lane still catches the defect it
exists for, and the deadline only removed the budget that was failing for an unrelated
reason.

## What this is worth remembering for

A poll count in a test that waits on another thread is a timing budget in disguise.
It is stable on the machine it was written on because that machine schedules the
producer quickly, and it fails on a slower or busier host for a reason unrelated to
the assertion's own words. The tell was that the message named a data-transfer defect
while the commit had not touched the code path — which is why a cross-host gate run
after every slice is worth its time even when the slice looks local.

This is the second entry in this mission of a lane that could not fail or could not
pass for the reason it claimed; the first was the PNG-sequence cleanup lane in
`png-sequence-export.md`, which asserted a directory was absent for a reason unrelated
to what it claimed.
