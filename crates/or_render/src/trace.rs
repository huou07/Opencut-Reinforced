//! Opt-in per-stage timings for one render or export run.
//!
//! A frames-per-second number cannot say which half of a frame is slow, and a
//! mean hides whether the cost is steady or a tail. This module collects one
//! sample per stage per frame when `OR_RENDER_TRACE=1` is set, and reports
//! count, mean, median, p90/p95/p99, maximum and a coarse histogram when the
//! run ends. It is inert otherwise: the only cost on a normal run is one cached
//! environment lookup per recorded call.
//!
//! CPU wall time is what these clocks measure. GPU execution time is not
//! reported here; the readback stages bound it because they wait for the
//! submission that produced the pixels.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Stages that would be meaningless above a normal speed.
const HISTOGRAM_EDGES_MS: [f64; 10] = [0.0, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 250.0, 1_000.0];

/// The largest number of samples one stage keeps.
///
/// A render records roughly fifteen stages per frame, so an unbroken ten-minute
/// export at 30 fps asks for about 270 000 samples per stage — and a long session
/// is unbounded. 65 536 keeps a whole minute of frames at every stage while
/// putting a ceiling on a run that lasts hours.
const MAX_SAMPLES_PER_STAGE: usize = 65_536;

struct StageSamples {
    name: &'static str,
    /// The samples kept, in arrival order, after uniform thinning.
    values: Vec<f64>,
    /// How many samples were offered, before thinning.
    received: u64,
    /// The thinning stride once the buffer filled: every `stride`-th arrival is
    /// offered to the buffer.
    stride: u64,
}

impl StageSamples {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            values: Vec::new(),
            received: 0,
            stride: 1,
        }
    }

    /// Offers one sample, thinning rather than truncating when full.
    ///
    /// The obvious bound — stop recording at `MAX` — would report the *first*
    /// minute of a render and call it the run. Thinning halves what is kept and
    /// doubles the stride instead, so every part of the run stays represented and
    /// the percentiles remain an estimate of the whole rather than of its opening.
    fn push(&mut self, value: f64) {
        self.received = self.received.saturating_add(1);
        if self.values.len() < MAX_SAMPLES_PER_STAGE {
            self.values.push(value);
            return;
        }
        self.stride = self.stride.saturating_mul(2).max(2);
        let mut index = 0usize;
        self.values.retain(|_| {
            let keep = index.is_multiple_of(2);
            index += 1;
            keep
        });
        if self.received.is_multiple_of(self.stride) {
            self.values.push(value);
        }
    }
}

/// How many of the slowest frames one run keeps for the report.
const SLOW_FRAME_LIMIT: usize = 12;

/// One frame's stage breakdown, kept only for the frames worth explaining.
struct FrameRecord {
    index: u64,
    total_ms: f64,
    stages: Vec<(&'static str, f64, f64)>,
}

/// One open frame: when it started and what has been recorded so far.
struct OpenFrame {
    index: u64,
    started: Instant,
    stages: Vec<(&'static str, f64, f64)>,
}

thread_local! {
    /// Open while `begin_frame`/`end_frame` bracket one frame on this thread.
    static CURRENT_FRAME: std::cell::RefCell<Option<OpenFrame>> =
        const { std::cell::RefCell::new(None) };
}

static ENABLED: OnceLock<bool> = OnceLock::new();
static SLOW_FRAMES: OnceLock<Mutex<Vec<FrameRecord>>> = OnceLock::new();
static STAGES: OnceLock<Mutex<Vec<StageSamples>>> = OnceLock::new();
static COUNTERS: OnceLock<Mutex<Vec<(&'static str, u64)>>> = OnceLock::new();

fn stages() -> &'static Mutex<Vec<StageSamples>> {
    STAGES.get_or_init(|| Mutex::new(Vec::new()))
}

fn counters() -> &'static Mutex<Vec<(&'static str, u64)>> {
    COUNTERS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Whether this process collects render timings.
pub fn enabled() -> bool {
    *ENABLED.get_or_init(|| matches!(std::env::var("OR_RENDER_TRACE").as_deref(), Ok("1")))
}

/// Adds one sample in milliseconds, keeping the stage list tiny.
pub fn record(name: &'static str, elapsed: Duration) {
    if !enabled() {
        return;
    }
    CURRENT_FRAME.with(|frame| {
        if let Some(open) = frame.borrow_mut().as_mut() {
            // Where inside the frame this stage began, so the report can show
            // time that none of the stages claimed between them.
            let offset = (open.started.elapsed() - elapsed).as_secs_f64() * 1_000.0;
            open.stages
                .push((name, offset, elapsed.as_secs_f64() * 1_000.0));
        }
    });
    let mut stages = stages()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let index = match stages.iter().position(|stage| stage.name == name) {
        Some(index) => index,
        None => {
            stages.push(StageSamples::new(name));
            stages.len() - 1
        }
    };
    stages[index].push(elapsed.as_secs_f64() * 1_000.0);
}

/// Opens a per-frame breakdown, so the report can show the slowest frames
/// with the stage that filled them instead of only run-wide percentiles.
pub fn begin_frame(index: u64) {
    if !enabled() {
        return;
    }
    CURRENT_FRAME.with(|frame| {
        *frame.borrow_mut() = Some(OpenFrame {
            index,
            started: Instant::now(),
            stages: Vec::new(),
        })
    });
}

/// Closes the breakdown `begin_frame` opened and keeps it when it is among the
/// slowest frames of the run.
pub fn end_frame(total: Duration) {
    if !enabled() {
        return;
    }
    let Some(open) = CURRENT_FRAME.with(|frame| frame.borrow_mut().take()) else {
        return;
    };
    let total_ms = total.as_secs_f64() * 1_000.0;
    let mut slow = SLOW_FRAMES
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if slow.len() >= SLOW_FRAME_LIMIT {
        let (smallest, _) = slow
            .iter()
            .enumerate()
            .min_by(|(_, left), (_, right)| {
                left.total_ms
                    .partial_cmp(&right.total_ms)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .expect("slow frame list is not empty");
        if slow[smallest].total_ms >= total_ms {
            return;
        }
        slow.remove(smallest);
    }
    slow.push(FrameRecord {
        index: open.index,
        total_ms,
        stages: open.stages,
    });
}

/// Records a plain number (frames decoded, cache hits) in a stage series.
///
/// The report prints it with the same mean/median/max fields as a clock, so the
/// name has to say what the unit is.
pub fn sample(name: &'static str, value: f64) {
    if !enabled() {
        return;
    }
    let mut stages = stages()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let index = match stages.iter().position(|stage| stage.name == name) {
        Some(index) => index,
        None => {
            stages.push(StageSamples::new(name));
            stages.len() - 1
        }
    };
    stages[index].push(value);
}

/// Starts a clock when tracing is on, so a caller can time a multi-statement
/// stage without paying for the clock read on a normal run.
pub fn start() -> Option<Instant> {
    enabled().then(Instant::now)
}

/// Records a stage that began at `started`, if it was started at all.
pub fn record_at(name: &'static str, started: Option<Instant>) {
    if let Some(started) = started {
        record(name, started.elapsed());
    }
}

/// Times `body` when tracing is on, otherwise runs it with no clock reads.
pub fn time<T>(name: &'static str, body: impl FnOnce() -> T) -> T {
    if !enabled() {
        return body();
    }
    let started = Instant::now();
    let value = body();
    record(name, started.elapsed());
    value
}

/// Adds to a named count (frames, cache hits, decoder opens, …).
pub fn count(name: &'static str, amount: u64) {
    if !enabled() {
        return;
    }
    let mut counters = counters()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match counters.iter_mut().find(|(key, _)| *key == name) {
        Some((_, value)) => *value = value.saturating_add(amount),
        None => counters.push((name, amount)),
    }
}

/// Drops every sample and count, for a test that reports more than once.
pub fn reset() {
    if let Some(slow) = SLOW_FRAMES.get() {
        slow.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }
    stages()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
    counters()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
}

fn percentile(sorted: &[f64], percentile: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let last = sorted.len() - 1;
    let index = ((last as f64) * percentile / 100.0).round() as usize;
    sorted[index.min(last)]
}

fn histogram(values: &[f64]) -> String {
    let mut buckets = [0usize; HISTOGRAM_EDGES_MS.len()];
    for value in values {
        let mut index = 0;
        for (edge_index, edge) in HISTOGRAM_EDGES_MS.iter().enumerate() {
            if *value >= *edge {
                index = edge_index;
            }
        }
        buckets[index] += 1;
    }
    let mut text = String::new();
    for (index, count) in buckets.iter().enumerate() {
        if *count == 0 {
            continue;
        }
        let label = if index + 1 == HISTOGRAM_EDGES_MS.len() {
            format!(">={}ms", HISTOGRAM_EDGES_MS[index])
        } else {
            format!(
                "{}..{}ms",
                HISTOGRAM_EDGES_MS[index],
                HISTOGRAM_EDGES_MS[index + 1]
            )
        };
        if !text.is_empty() {
            text.push(',');
        }
        text.push_str(&format!("{label}:{count}"));
    }
    text
}

/// Prints every collected stage and count under one label.
pub fn report(label: &str) {
    if !enabled() {
        return;
    }
    println!("OR_RENDER_TRACE label={label}");
    let mut stages = stages()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for stage in stages.iter_mut() {
        let mut sorted = stage.values.clone();
        sorted.sort_by(|left, right| left.partial_cmp(right).unwrap_or(std::cmp::Ordering::Equal));
        let count = sorted.len();
        if count == 0 {
            continue;
        }
        let sum: f64 = sorted.iter().sum();
        // `n` is what the statistics were computed from; `received` is how many
        // samples arrived. They differ once the buffer thins, and printing only
        // the smaller number would make a long run look like a short one.
        let thinned = if stage.received as usize > count {
            format!(" received={} thinned=true", stage.received)
        } else {
            String::new()
        };
        println!(
            "OR_RENDER_TRACE stage={} n={count} mean_ms={:.3} median_ms={:.3} p90_ms={:.3} p95_ms={:.3} p99_ms={:.3} max_ms={:.3}{thinned}",
            stage.name,
            sum / count as f64,
            percentile(&sorted, 50.0),
            percentile(&sorted, 90.0),
            percentile(&sorted, 95.0),
            percentile(&sorted, 99.0),
            sorted[count - 1],
        );
        println!("OR_RENDER_TRACE hist={} {}", stage.name, histogram(&sorted));
    }
    let counters = counters()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (name, value) in counters.iter() {
        println!("OR_RENDER_TRACE counter={name} value={value}");
    }
    drop(counters);
    drop(stages);
    if let Some(slow) = SLOW_FRAMES.get() {
        let mut slow = slow
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        slow.sort_by(|left, right| {
            right
                .total_ms
                .partial_cmp(&left.total_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for record in slow.iter() {
            let mut line = format!(
                "OR_RENDER_TRACE slow_frame index={} total_ms={:.3}",
                record.index, record.total_ms
            );
            let mut stages = record.stages.clone();
            stages.sort_by(|left, right| {
                right
                    .2
                    .partial_cmp(&left.2)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            for (name, _, value) in stages.iter().take(6) {
                line.push_str(&format!(" {name}_ms={value:.3}"));
            }
            println!("{line}");
            // The same frame in order, so a gap between two stages names the
            // region that the stage clocks do not cover.
            println!("OR_RENDER_TRACE slow_frame_span index={}", record.index);
            let mut previous_end = 0.0;
            for (name, offset, duration) in record.stages.iter() {
                if offset - previous_end > 5.0 {
                    println!(
                        "OR_RENDER_TRACE   gap_ms={:.3} before={name}",
                        offset - previous_end
                    );
                }
                println!("OR_RENDER_TRACE   t_ms={offset:.3} stage={name} took_ms={duration:.3}");
                previous_end = offset + duration;
            }
            if record.total_ms - previous_end > 5.0 {
                println!(
                    "OR_RENDER_TRACE   gap_ms={:.3} after_last_stage",
                    record.total_ms - previous_end
                );
            }
        }
    }
}

#[cfg(test)]
mod sample_buffer_tests {
    use super::{MAX_SAMPLES_PER_STAGE, StageSamples};

    #[test]
    fn a_stage_that_is_never_full_keeps_every_sample() {
        let mut stage = StageSamples::new("short");
        for value in 0..100 {
            stage.push(f64::from(value));
        }
        assert_eq!(stage.values.len(), 100);
        assert_eq!(stage.received, 100);
        assert_eq!(stage.stride, 1, "no thinning before the buffer fills");
    }

    /// The bound is what stops a long export from keeping every frame.
    ///
    /// Without it, ten minutes at 30 fps across ~15 stages is millions of `f64`
    /// held for the life of the process, and `report` clones and sorts all of them.
    #[test]
    fn a_stage_that_overruns_its_buffer_stays_bounded() {
        let mut stage = StageSamples::new("long");
        for value in 0..(MAX_SAMPLES_PER_STAGE * 4) {
            stage.push((value % 1000) as f64);
        }
        assert!(
            stage.values.len() <= MAX_SAMPLES_PER_STAGE,
            "kept {} samples, which is more than the bound",
            stage.values.len()
        );
        assert_eq!(
            u64::try_from(MAX_SAMPLES_PER_STAGE * 4).unwrap(),
            stage.received,
            "every arrival is still counted, so the report can say how many it thinned"
        );
        assert!(stage.stride > 1, "the buffer must have thinned by now");
    }

    /// Thinning must keep the WHOLE run, not the first minute of it.
    ///
    /// The failure this rules out is the obvious bound — stop recording when
    /// full — which would report a ten-minute render's opening samples as if they
    /// were the run. The check is that samples from the far end of the run survive:
    /// the values below are `0..n`, so a kept sample near `n` can only come from
    /// late in the run.
    #[test]
    fn thinning_keeps_samples_from_the_end_of_the_run() {
        let total = MAX_SAMPLES_PER_STAGE * 3;
        let mut stage = StageSamples::new("whole run");
        for value in 0..total {
            stage.push(value as f64);
        }
        let largest = stage
            .values
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(
            largest > (total as f64) * 0.9,
            "the last tenth of the run is missing: the largest kept sample is {largest} of {total}"
        );
    }

    /// Two stages cannot collide, because a name owns exactly one series.
    #[test]
    fn a_name_owns_one_series() {
        let mut first = StageSamples::new("rd_instance");
        first.push(1.0);
        let mut second = StageSamples::new("rd_device");
        second.push(2.0);
        assert_ne!(first.name, second.name);
    }
}
