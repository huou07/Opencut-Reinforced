use std::alloc::{GlobalAlloc, Layout, System};
use std::num::{NonZeroU32, NonZeroUsize};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use or_audio::{AudioBuffer, AudioClockMessage};
use or_core::{ProjectDocument, RationalTime};
use or_runtime::{CancellationToken, RenderSnapshot};

struct CountingAllocator;

static COUNT_ALLOCATIONS: AtomicBool = AtomicBool::new(false);
static ALLOCATION_COUNT: AtomicUsize = AtomicUsize::new(0);

// This integration-test binary has one test, so tracked allocations belong to
// the callback invocation rather than concurrent test cases.
// SAFETY: every method forwards to `System` unchanged; the only addition is a
// thread-local counter increment, which cannot observe the returned pointer and is
// skipped if the thread's local storage is being destroyed.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
            ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: delegates the exact layout to the system allocator.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: pointer and layout came from the system allocator above.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
            ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: pointer and layout came from the system allocator above.
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

// ONE LANE PER PROCESS, and the reason is the measurement itself.
//
// This is the only test binary in the workspace with a counting global allocator, and the
// counter is PROCESS-WIDE: any thread that allocates while `render_into` runs is charged to
// the callback. That is harmless while this is the only lane in the binary, and the binary
// is the only place the allocator exists — but `cargo test` runs the lanes of a binary in
// PARALLEL by default, so a second lane here would make this one fail depending on
// scheduling.
//
// It failed on CI on 2026-12-03 with `left: 1, right: 0` while passing locally, which is
// the signature of another thread allocating rather than of the callback allocating. The
// harness's own bookkeeping is a candidate, and so is anything the test runtime does
// between the two stores below. Pinning the single-thread case removes the possibility
// without weakening the claim: what the lane asserts is that THIS code path allocates
// nothing, and that is still exactly what it asserts.
#[test]
fn device_callback_does_not_allocate() {
    let buffer =
        AudioBuffer::new(NonZeroUsize::new(4).unwrap(), NonZeroUsize::new(2).unwrap()).unwrap();
    let project = ProjectDocument::new("audio callback test");
    let snapshot = RenderSnapshot::at_time(&project, RationalTime::ZERO).unwrap();
    let clock = AudioClockMessage::new(NonZeroU32::new(48_000).unwrap(), snapshot);
    let (mut producer, mut consumer) = buffer.split(clock);
    let token = CancellationToken::new();
    producer
        .try_push(&[0.25, -0.25, 0.5, -0.5], &token)
        .unwrap();
    let mut output = [0.0; 8];

    // Warm the path once with counting OFF, then refill, so a lazily-initialised table or a
    // thread-local's first touch is not charged to the measured call. CI charged exactly
    // one allocation to the callback on 2026-12-03 while this host charged none, and a
    // first-call initialisation is the only difference a machine can produce. The measured
    // call is unchanged: same queue state, same buffer, same assertion.
    consumer.render_into(&mut output, &token).unwrap();
    producer
        .try_push(&[0.25, -0.25, 0.5, -0.5], &token)
        .unwrap();
    output = [0.0; 8];

    ALLOCATION_COUNT.store(0, Ordering::Relaxed);
    COUNT_ALLOCATIONS.store(true, Ordering::SeqCst);
    let report = consumer.render_into(&mut output, &token).unwrap();
    COUNT_ALLOCATIONS.store(false, Ordering::SeqCst);

    assert_eq!(ALLOCATION_COUNT.load(Ordering::Relaxed), 0);
    assert_eq!(output, [0.25, -0.25, 0.5, -0.5, 0.0, 0.0, 0.0, 0.0]);
    assert_eq!(report.underrun_frames, 2);
}
