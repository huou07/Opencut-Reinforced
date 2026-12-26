//! Behaviour of the process-wide sequential export queue.
//!
//! These lanes exercise the coordinator directly with real worker threads and
//! Rust closures, so ordering, cancellation, snapshot capture and the race
//! between reorder/cancel and the waiting-to-running transition are observed
//! where production observes them.

use or_core::{
    EXPORT_QUEUE_MAX_CONCURRENT, ExportQueueCoordinator, ExportQueueError, ExportQueueFailure,
    ExportQueueRequest, ExportQueueStatus, JobContext,
};
use std::{
    collections::HashSet,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

fn wait_until(mut condition: impl FnMut() -> bool, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn request(
    project: &str,
    profile: &str,
    output: &str,
    total: u64,
    run: impl FnOnce(&JobContext) -> Result<(), ExportQueueFailure> + Send + 'static,
) -> ExportQueueRequest {
    ExportQueueRequest {
        project_id: format!("project-{project}"),
        project_instance_id: format!("instance-{project}"),
        project_name: format!("Project {project}"),
        sequence_name: "Main timeline".to_owned(),
        project_revision: 1,
        profile: profile.to_owned(),
        quality: "quality".to_owned(),
        resolution: "1920x1080".to_owned(),
        fps: "30/1".to_owned(),
        output_path: output.to_owned(),
        total_frames: total,
        initial_detail: None,
        codec: "h264".to_owned(),
        video_quality: "quality".to_owned(),
        width: 1920,
        height: 1080,
        fps_numerator: 30,
        fps_denominator: 1,
        bit_depth: 8,
        audio_codec: "aac".to_owned(),
        audio_bitrate_bps: 192_000,
        audio_sample_rate: 48_000,
        audio_bit_depth: "16".to_owned(),
        audio_channels: 2,
        prores_profile: String::new(),
        run: Box::new(run),
    }
}

struct Gate {
    released: Mutex<bool>,
    cv: Condvar,
}

impl Gate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            released: Mutex::new(false),
            cv: Condvar::new(),
        })
    }

    fn wait(&self, job: &JobContext) {
        let mut released = self.released.lock().unwrap();
        while !*released {
            if job.is_cancelled() {
                return;
            }
            let (guard, _) = self
                .cv
                .wait_timeout(released, Duration::from_millis(10))
                .unwrap();
            released = guard;
        }
    }

    fn release(&self) {
        *self.released.lock().unwrap() = true;
        self.cv.notify_all();
    }
}

#[test]
fn global_queue_serialises_three_projects_and_profiles_fifo() {
    let queue = ExportQueueCoordinator::new(64, 32);
    assert_eq!(EXPORT_QUEUE_MAX_CONCURRENT, 1);
    let active = Arc::new(AtomicUsize::new(0));
    let max_active = Arc::new(AtomicUsize::new(0));
    let completion = Arc::new(Mutex::new(Vec::<String>::new()));
    let mut ids = Vec::new();
    let specs = [
        ("A", "mp4_h264_aac", "a.mp4"),
        ("A", "webm_vp9_opus", "a.webm"),
        ("B", "mp4_h264_aac", "b.mp4"),
    ];
    for (index, (project, profile, output)) in specs.into_iter().enumerate() {
        let active = Arc::clone(&active);
        let max_active = Arc::clone(&max_active);
        let completion = Arc::clone(&completion);
        let label = format!("job{index}");
        let item = queue
            .enqueue(request(project, profile, output, 10, move |job| {
                let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                max_active.fetch_max(now, Ordering::SeqCst);
                assert!(
                    now <= 1,
                    "the global export queue ran {now} jobs at the same time"
                );
                job.report_progress(5, 10);
                thread::sleep(Duration::from_millis(25));
                completion.lock().unwrap().push(label);
                active.fetch_sub(1, Ordering::SeqCst);
                Ok(())
            }))
            .expect("queue accepts a job");
        ids.push(item.job_id);
    }
    wait_until(
        || queue.snapshot().history.len() == 3,
        "all three exports to finish",
    );
    assert_eq!(max_active.load(Ordering::SeqCst), 1);
    assert_eq!(
        *completion.lock().unwrap(),
        vec!["job0".to_owned(), "job1".to_owned(), "job2".to_owned()]
    );
    let snapshot = queue.snapshot();
    assert!(snapshot.running.is_none());
    assert!(snapshot.waiting.is_empty());
    assert!(
        snapshot
            .history
            .iter()
            .all(|item| item.status == ExportQueueStatus::Succeeded)
    );
    for id in ids {
        assert!(snapshot.history.iter().any(|item| item.job_id == id));
    }
}

#[test]
fn reorder_waiting_moves_j4_first_and_refuses_running_j1() {
    let queue = ExportQueueCoordinator::new(64, 32);
    let gate = Gate::new();
    let completion = Arc::new(Mutex::new(Vec::<String>::new()));
    let blocked_gate = Arc::clone(&gate);
    let j1_completion = Arc::clone(&completion);
    let j1 = queue
        .enqueue(request("A", "mp4_h264_aac", "j1.mp4", 10, move |job| {
            blocked_gate.wait(job);
            if job.is_cancelled() {
                return Err(ExportQueueFailure::cancelled("cancelled"));
            }
            j1_completion.lock().unwrap().push("J1".to_owned());
            Ok(())
        }))
        .expect("J1 enqueues")
        .job_id;
    wait_until(
        || queue.snapshot().running.as_ref().map(|item| item.job_id) == Some(j1),
        "J1 to start",
    );
    let mut waiting_ids = Vec::new();
    for name in ["J2", "J3", "J4"] {
        let completion = Arc::clone(&completion);
        let label = name.to_owned();
        let item = queue
            .enqueue(request(
                "A",
                "webm_vp9_opus",
                &format!("{name}.webm"),
                10,
                move |_| {
                    thread::sleep(Duration::from_millis(10));
                    completion.lock().unwrap().push(label);
                    Ok(())
                },
            ))
            .expect("waiting job enqueues");
        waiting_ids.push((name, item.job_id));
    }
    let j4 = waiting_ids[2].1;
    assert_eq!(
        queue
            .snapshot()
            .waiting
            .iter()
            .map(|item| item.job_id)
            .collect::<Vec<_>>(),
        waiting_ids.iter().map(|(_, id)| *id).collect::<Vec<_>>()
    );
    let snapshot = queue.reorder_waiting(j4, 0).expect("J4 moves to front");
    assert_eq!(
        snapshot
            .waiting
            .iter()
            .map(|item| item.job_id)
            .collect::<Vec<_>>(),
        vec![j4, waiting_ids[0].1, waiting_ids[1].1]
    );
    assert_eq!(snapshot.running.as_ref().unwrap().job_id, j1);
    assert_eq!(
        snapshot.running.as_ref().unwrap().status,
        ExportQueueStatus::Running
    );
    assert!(!snapshot.running.as_ref().unwrap().error_message.is_some());

    let refused = queue
        .reorder_waiting(j1, 0)
        .expect_err("a running job cannot be reordered");
    assert!(matches!(refused, ExportQueueError::JobRunning { .. }));
    assert_eq!(
        queue.snapshot().running.as_ref().unwrap().job_id,
        j1,
        "J1 keeps running after the refusal"
    );
    gate.release();
    wait_until(
        || queue.snapshot().history.len() == 4,
        "J1, J4, J2, J3 to finish",
    );
    assert_eq!(
        *completion.lock().unwrap(),
        vec![
            "J1".to_owned(),
            "J4".to_owned(),
            "J2".to_owned(),
            "J3".to_owned()
        ]
    );
}

#[test]
fn race_between_reorder_cancel_and_worker_transition_is_safe() {
    for round in 0..60 {
        let queue = Arc::new(ExportQueueCoordinator::new(16, 16));
        let mut ids = Vec::new();
        for index in 0..3 {
            let item = queue
                .enqueue(request(
                    &format!("race{round}"),
                    "mp4_h264_aac",
                    &format!("race-{round}-{index}.mp4"),
                    10,
                    move |_| {
                        thread::sleep(Duration::from_millis(1 + (index as u64)));
                        Ok(())
                    },
                ))
                .expect("race job enqueues");
            ids.push(item.job_id);
        }
        let reorder_queue = Arc::clone(&queue);
        let cancel_queue = Arc::clone(&queue);
        let reorder_ids = ids.clone();
        let cancel_ids = ids.clone();
        let (tx, rx) = mpsc::channel();
        let tx2 = tx.clone();
        let reorder_worker = thread::spawn(move || {
            for step in 0..40 {
                let id = reorder_ids[(step + round) % reorder_ids.len()];
                let _ = reorder_queue.reorder_waiting(id, step % 3);
                thread::sleep(Duration::from_micros(100));
            }
            let _ = tx.send(());
        });
        let cancel_worker = thread::spawn(move || {
            for step in 0..40 {
                let id = cancel_ids[(step * 2 + round) % cancel_ids.len()];
                let _ = cancel_queue.cancel(id);
                thread::sleep(Duration::from_micros(120));
            }
            let _ = tx2.send(());
        });
        rx.recv_timeout(Duration::from_secs(5))
            .expect("reorder thread finished");
        rx.recv_timeout(Duration::from_secs(5))
            .expect("cancel thread finished");
        reorder_worker.join().expect("no reorder panic");
        cancel_worker.join().expect("no cancel panic");
        wait_until(
            || queue.snapshot().active_count() == 0,
            "race round to drain",
        );
        let snapshot = queue.snapshot();
        assert!(snapshot.running.is_none());
        assert!(snapshot.waiting.is_empty());
        let history_ids: HashSet<_> = snapshot.history.iter().map(|item| item.job_id).collect();
        for id in ids {
            assert!(
                history_ids.contains(&id),
                "job {id} vanished in round {round}"
            );
        }
    }
}

#[test]
fn cancelling_a_waiting_job_leaves_the_running_job_and_runs_the_next() {
    let queue = ExportQueueCoordinator::new(64, 32);
    let gate = Gate::new();
    let completion = Arc::new(Mutex::new(Vec::<String>::new()));
    let gate1 = Arc::clone(&gate);
    let completion1 = Arc::clone(&completion);
    let j1 = queue
        .enqueue(request(
            "A",
            "mp4_h264_aac",
            "wait-j1.mp4",
            10,
            move |job| {
                gate1.wait(job);
                completion1.lock().unwrap().push("J1".to_owned());
                Ok(())
            },
        ))
        .expect("J1")
        .job_id;
    wait_until(
        || queue.snapshot().running.as_ref().map(|item| item.job_id) == Some(j1),
        "J1 running",
    );
    let j2 = queue
        .enqueue(request("A", "mp4_h264_aac", "wait-j2.mp4", 10, |_| Ok(())))
        .expect("J2")
        .job_id;
    let completion3 = Arc::clone(&completion);
    let j3 = queue
        .enqueue(request("A", "mp4_h264_aac", "wait-j3.mp4", 10, move |_| {
            completion3.lock().unwrap().push("J3".to_owned());
            Ok(())
        }))
        .expect("J3")
        .job_id;
    let snapshot = queue.cancel(j2).expect("waiting cancel");
    assert!(snapshot.waiting.iter().all(|item| item.job_id != j2));
    let cancelled = snapshot
        .history
        .iter()
        .find(|item| item.job_id == j2)
        .unwrap();
    assert_eq!(cancelled.status, ExportQueueStatus::Cancelled);
    assert_eq!(queue.snapshot().running.as_ref().unwrap().job_id, j1);
    gate.release();
    wait_until(
        || queue.snapshot().history.len() == 3,
        "J1 and J3 to finish",
    );
    assert_eq!(
        *completion.lock().unwrap(),
        vec!["J1".to_owned(), "J3".to_owned()]
    );
    assert!(
        queue
            .snapshot()
            .history
            .iter()
            .any(|item| item.job_id == j3 && item.status == ExportQueueStatus::Succeeded)
    );
}

#[test]
fn cancelling_the_running_job_cleans_staging_records_cancelled_and_starts_next() {
    let queue = ExportQueueCoordinator::new(64, 32);
    let staging = std::env::temp_dir().join(format!(
        "or-queue-staging-cancel-{}.tmp",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&staging);
    let staging_for_job = staging.clone();
    let j1 = queue
        .enqueue(request(
            "A",
            "mp4_h264_aac",
            "cancel-j1.mp4",
            100,
            move |job| {
                std::fs::write(&staging_for_job, b"partial staging").unwrap();
                while !job.is_cancelled() {
                    thread::sleep(Duration::from_millis(5));
                }
                std::fs::remove_file(&staging_for_job).unwrap();
                Err(ExportQueueFailure::cancelled("export was cancelled"))
            },
        ))
        .expect("J1")
        .job_id;
    wait_until(
        || queue.snapshot().running.as_ref().map(|item| item.job_id) == Some(j1),
        "J1 running",
    );
    assert!(staging.is_file());
    let j2 = queue
        .enqueue(request("B", "webm_vp9_opus", "cancel-j2.webm", 10, |_| {
            Ok(())
        }))
        .expect("J2")
        .job_id;
    let snapshot = queue.cancel(j1).expect("cancel running");
    assert_eq!(snapshot.running.as_ref().unwrap().job_id, j1);
    wait_until(
        || queue.snapshot().history.len() == 2,
        "J1 cancelled and J2 completed",
    );
    assert!(!staging.exists(), "staging file must be cleaned on cancel");
    let snapshot = queue.snapshot();
    let item1 = snapshot
        .history
        .iter()
        .find(|item| item.job_id == j1)
        .unwrap();
    let item2 = snapshot
        .history
        .iter()
        .find(|item| item.job_id == j2)
        .unwrap();
    assert_eq!(item1.status, ExportQueueStatus::Cancelled);
    assert_eq!(item2.status, ExportQueueStatus::Succeeded);
}

#[test]
fn a_failed_job_is_recorded_and_the_next_job_still_runs() {
    let queue = ExportQueueCoordinator::new(64, 32);
    let j1 = queue
        .enqueue(request("A", "mp4_h264_aac", "fail-j1.mp4", 10, |_| {
            Err(ExportQueueFailure::failed(
                "EXPORT_ENCODE_FAILED",
                "simulated destination write failure",
            ))
        }))
        .expect("J1")
        .job_id;
    let j2 = queue
        .enqueue(request("B", "mp4_h264_aac", "fail-j2.mp4", 10, |job| {
            job.mark_committed();
            Ok(())
        }))
        .expect("J2")
        .job_id;
    wait_until(
        || queue.snapshot().history.len() == 2,
        "failure and next job",
    );
    let snapshot = queue.snapshot();
    let item1 = snapshot
        .history
        .iter()
        .find(|item| item.job_id == j1)
        .unwrap();
    let item2 = snapshot
        .history
        .iter()
        .find(|item| item.job_id == j2)
        .unwrap();
    assert_eq!(item1.status, ExportQueueStatus::Failed);
    assert_eq!(item1.error_code.as_deref(), Some("EXPORT_ENCODE_FAILED"));
    assert!(
        item1
            .error_message
            .as_deref()
            .unwrap()
            .contains("simulated")
    );
    assert_eq!(item2.status, ExportQueueStatus::Succeeded);
}

#[test]
fn snapshot_is_captured_at_enqueue_not_at_run_time() {
    let queue = ExportQueueCoordinator::new(64, 32);
    let gate = Gate::new();
    let gate0 = Arc::clone(&gate);
    let blocker = queue
        .enqueue(request(
            "blocker",
            "mp4_h264_aac",
            "isolation-blocker.mp4",
            10,
            move |job| {
                gate0.wait(job);
                Ok(())
            },
        ))
        .expect("blocker");
    wait_until(
        || queue.snapshot().running.as_ref().map(|item| item.job_id) == Some(blocker.job_id),
        "blocker running",
    );
    let output =
        std::env::temp_dir().join(format!("or-queue-isolation-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&output);
    // The project is at R1 when Export is pressed.
    let mut project_state = "R1-content".to_owned();
    let captured = project_state.clone();
    let output_for_job = output.clone();
    let mut metadata = request("A", "webm_vp9_opus", "isolation.webm", 10, move |_| {
        std::fs::write(&output_for_job, captured.as_bytes()).unwrap();
        Ok(())
    });
    metadata.project_revision = 1;
    let job = queue.enqueue(metadata).expect("isolated job");
    // The person keeps editing the project after pressing Export.
    project_state = "R2-content".to_owned();
    assert_eq!(project_state, "R2-content");
    gate.release();
    wait_until(
        || queue.snapshot().history.len() == 2,
        "isolated job completion",
    );
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "R1-content");
    let item = queue
        .snapshot()
        .history
        .into_iter()
        .find(|item| item.job_id == job.job_id)
        .unwrap();
    assert_eq!(item.project_revision, 1);
    assert_eq!(item.profile, "webm_vp9_opus");
    let _ = std::fs::remove_file(&output);
}

#[test]
fn duplicate_output_paths_are_refused_with_a_named_error() {
    let queue = ExportQueueCoordinator::new(64, 32);
    let gate = Gate::new();
    let gate1 = Arc::clone(&gate);
    let first = queue
        .enqueue(request(
            "A",
            "mp4_h264_aac",
            "same-output.mp4",
            10,
            move |job| {
                gate1.wait(job);
                Ok(())
            },
        ))
        .expect("first job");
    wait_until(
        || queue.snapshot().running.as_ref().map(|item| item.job_id) == Some(first.job_id),
        "first job running",
    );
    let error = queue
        .enqueue(request("B", "webm_vp9_opus", "same-output.mp4", 10, |_| {
            Ok(())
        }))
        .expect_err("duplicate destination is refused");
    assert_eq!(error.code(), "EXPORT_DESTINATION_IN_USE");
    match error {
        ExportQueueError::DuplicateOutputPath {
            existing_job_id,
            output_path,
            ..
        } => {
            assert_eq!(existing_job_id, first.job_id);
            assert_eq!(output_path, "same-output.mp4");
        }
        other => panic!("unexpected error: {other:?}"),
    }
    let waiting = queue
        .enqueue(request(
            "C",
            "mp4_h264_aac",
            "different.mp4",
            10,
            |_| Ok(()),
        ))
        .expect("different path waiting");
    let duplicate_waiting = queue
        .enqueue(request(
            "D",
            "mp4_h264_aac",
            "different.mp4",
            10,
            |_| Ok(()),
        ))
        .expect_err("duplicate waiting path is refused");
    assert!(matches!(
        duplicate_waiting,
        ExportQueueError::DuplicateOutputPath { existing_job_id, .. }
            if existing_job_id == waiting.job_id
    ));
    gate.release();
    wait_until(|| queue.snapshot().history.len() == 2, "both jobs finish");
}

#[test]
fn committed_job_is_not_flipped_to_cancelled() {
    let queue = ExportQueueCoordinator::new(64, 32);
    let gate = Gate::new();
    let gate1 = Arc::clone(&gate);
    let job = queue
        .enqueue(request(
            "A",
            "mp4_h264_aac",
            "committed.mp4",
            10,
            move |job| {
                gate1.wait(job);
                job.mark_committed();
                Ok(())
            },
        ))
        .expect("job")
        .job_id;
    wait_until(
        || queue.snapshot().running.as_ref().map(|item| item.job_id) == Some(job),
        "job running",
    );
    queue.cancel(job).expect("cancel accepted");
    gate.release();
    wait_until(|| queue.snapshot().history.len() == 1, "job finishes");
    assert_eq!(
        queue.snapshot().history[0].status,
        ExportQueueStatus::Succeeded,
        "a committed export must not flip to Cancelled"
    );
}
