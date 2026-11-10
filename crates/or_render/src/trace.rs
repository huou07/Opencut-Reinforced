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

struct StageSamples {
    name: &'static str,
    values: Vec<f64>,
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
            stages.push(StageSamples {
                name,
                values: Vec::new(),
            });
            stages.len() - 1
        }
    };
    stages[index].values.push(elapsed.as_secs_f64() * 1_000.0);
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
            stages.push(StageSamples {
                name,
                values: Vec::new(),
            });
            stages.len() - 1
        }
    };
    stages[index].values.push(value);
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
        println!(
            "OR_RENDER_TRACE stage={} n={count} mean_ms={:.3} median_ms={:.3} p90_ms={:.3} p95_ms={:.3} p99_ms={:.3} max_ms={:.3}",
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
