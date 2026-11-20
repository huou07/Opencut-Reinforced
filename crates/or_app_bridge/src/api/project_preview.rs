//! Preview transport and preparation commands.

use super::project::*;
use crate::api::views::target_core;
use crate::preview::{PreviewError, PreviewPreparationAction, PreviewSnapshot};
use or_core::{RationalRate, RationalTime};

impl ProjectHostHandle {
    pub fn preview_state(&self) -> Result<ProjectPreviewStateView, ProjectBridgeError> {
        self.preview_runtime
            .status(&self.host)
            .map(preview_state_view)
            .map_err(preview_bridge_error)
    }

    /// What the master would have to do to land on a delivery target.
    ///
    /// The measurement is the one the Levels panel already shows, read from the
    /// SAME meter: a correction computed from a second measurement would be a
    /// recommendation about a mix nobody is listening to. `None` when nothing has
    /// passed the loudness gate, because a programme with no audible content has
    /// no distance from a target and "already on target" would be a lie.
    pub fn preview_loudness_correction(
        &self,
        target: Option<LoudnessTargetView>,
    ) -> Result<Option<ProjectLoudnessCorrectionView>, ProjectBridgeError> {
        let target = target.unwrap_or(LoudnessTargetView::Broadcast);
        let snapshot = self
            .preview_runtime
            .status(&self.host)
            .map_err(preview_bridge_error)?;
        let measured = snapshot
            .loudness
            .and_then(|loudness| loudness.integrated_lufs);
        let Some(measured) = measured else {
            return Ok(None);
        };
        // The CURRENT master, read from the project rather than remembered here:
        // the correction is an absolute gain, and a copy of the current value in
        // this layer is a copy that can be out of date.
        let settings = self.timeline_sequence_settings()?;
        Ok(or_core::correction_for(
            measured,
            target_core(target),
            settings.master_gain_millidecibels,
            settings.master_ceiling_millidecibels,
        )
        .map(|correction| ProjectLoudnessCorrectionView {
            target,
            measured_lufs: measured,
            distance_lu: correction.distance_lu,
            gain_millidecibels: correction.gain_millidecibels,
            clamped: correction.clamped,
            limiter_engaged: correction.limiter_engaged,
            actionable: correction.is_actionable(),
            summary: or_core::correction_summary(correction, target_core(target)),
        }))
    }

    pub fn preview_seek(
        &self,
        position: RationalTimeView,
    ) -> Result<ProjectPreviewStateView, ProjectBridgeError> {
        let position =
            RationalTime::new(position.numerator, position.denominator).map_err(|error| {
                ProjectBridgeError {
                    code: "INVALID_PREVIEW_TIME".to_owned(),
                    message: error.to_string(),
                }
            })?;
        self.preview_runtime
            .seek(&self.host, position)
            .map(preview_state_view)
            .map_err(preview_bridge_error)
    }

    /// Forgets every track's held level, so a meter a person already acted on
    /// stops reporting the moment they fixed.
    pub fn preview_reset_meters(&self) -> Result<ProjectPreviewStateView, ProjectBridgeError> {
        self.preview_runtime
            .reset_meters()
            .map(preview_state_view)
            .map_err(preview_bridge_error)
    }

    pub fn preview_play(&self) -> Result<ProjectPreviewStateView, ProjectBridgeError> {
        self.preview_runtime
            .play(&self.host)
            .map(preview_state_view)
            .map_err(preview_bridge_error)
    }

    pub fn preview_pause(&self) -> Result<ProjectPreviewStateView, ProjectBridgeError> {
        self.preview_runtime
            .pause(&self.host)
            .map(preview_state_view)
            .map_err(preview_bridge_error)
    }

    pub fn preview_step(
        &self,
        direction: PreviewFrameStepView,
    ) -> Result<ProjectPreviewStateView, ProjectBridgeError> {
        self.preview_runtime
            .step(
                &self.host,
                match direction {
                    PreviewFrameStepView::Previous => or_runtime::PreviewFrameStep::Previous,
                    PreviewFrameStepView::Next => or_runtime::PreviewFrameStep::Next,
                },
            )
            .map(preview_state_view)
            .map_err(preview_bridge_error)
    }

    pub fn preview_tick(&self) -> Result<ProjectPreviewStateView, ProjectBridgeError> {
        self.preview_runtime
            .tick(&self.host)
            .map(preview_state_view)
            .map_err(preview_bridge_error)
    }

    pub fn preview_set_speed(
        &self,
        speed: f64,
    ) -> Result<ProjectPreviewStateView, ProjectBridgeError> {
        let rate = match speed {
            0.25 => RationalRate::new(1, 4),
            0.5 => RationalRate::new(1, 2),
            0.75 => RationalRate::new(3, 4),
            1.0 => RationalRate::new(1, 1),
            1.5 => RationalRate::new(3, 2),
            2.0 => RationalRate::new(2, 1),
            _ => {
                return Err(ProjectBridgeError {
                    code: "INVALID_PREVIEW_SPEED".to_owned(),
                    message: "preview speed must be 0.25, 0.5, 0.75, 1, 1.5 or 2".to_owned(),
                });
            }
        }
        .map_err(|error| ProjectBridgeError {
            code: "INVALID_PREVIEW_SPEED".to_owned(),
            message: error.to_string(),
        })?;
        self.preview_runtime
            .set_speed(&self.host, rate)
            .map(preview_state_view)
            .map_err(preview_bridge_error)
    }

    pub fn preview_prepare(
        &self,
        action: PreviewPreparationActionView,
        position: Option<RationalTimeView>,
    ) -> Result<ProjectPreviewPreparationView, ProjectBridgeError> {
        let action = match action {
            PreviewPreparationActionView::Seek => {
                let position = position.ok_or_else(|| ProjectBridgeError {
                    code: "INVALID_PREVIEW_TIME".to_owned(),
                    message: "Seek requires a preview position.".to_owned(),
                })?;
                PreviewPreparationAction::Seek(
                    RationalTime::new(position.numerator, position.denominator).map_err(
                        |error| ProjectBridgeError {
                            code: "INVALID_PREVIEW_TIME".to_owned(),
                            message: error.to_string(),
                        },
                    )?,
                )
            }
            PreviewPreparationActionView::Play => PreviewPreparationAction::Play,
            PreviewPreparationActionView::StepPrevious => {
                PreviewPreparationAction::Step(or_runtime::PreviewFrameStep::Previous)
            }
            PreviewPreparationActionView::StepNext => {
                PreviewPreparationAction::Step(or_runtime::PreviewFrameStep::Next)
            }
            PreviewPreparationActionView::Tick => PreviewPreparationAction::Tick,
        };
        self.preview_runtime
            .prepare(&self.host, action)
            .map(|prepared| ProjectPreviewPreparationView {
                request_id: prepared.request_id,
                sources: prepared.sources,
                state: preview_state_view(prepared.snapshot),
            })
            .map_err(preview_bridge_error)
    }

    pub fn preview_complete_prepared(
        &self,
        request_id: u64,
    ) -> Result<ProjectPreviewStateView, ProjectBridgeError> {
        self.preview_runtime
            .complete_prepared(&self.host, request_id)
            .map(preview_state_view)
            .map_err(preview_bridge_error)
    }

    pub fn preview_abort_prepared(&self, request_id: u64) -> Result<(), ProjectBridgeError> {
        self.preview_runtime
            .abort_prepared(request_id)
            .map_err(preview_bridge_error)
    }
}

fn preview_state_view(snapshot: PreviewSnapshot) -> ProjectPreviewStateView {
    ProjectPreviewStateView {
        position: rational_time_view(snapshot.playback.position),
        presented_time: snapshot.playback.presented_time.map(rational_time_view),
        sequence_frame_rate: snapshot.playback.frame_rate.map(rational_rate_view),
        content_end: snapshot.playback.content_end.map(rational_time_view),
        playing: snapshot.playback.playing,
        generation: snapshot.playback.generation,
        frame_sequence: snapshot.playback.frame_sequence,
        width: snapshot.width,
        height: snapshot.height,
        error_code: snapshot.error_code,
        error_message: snapshot.error_message,
        scopes: snapshot.scopes,
        track_levels: snapshot.track_levels,
        bus_levels: snapshot.bus_levels,
        master_levels: snapshot.master_levels,
        loudness: snapshot.loudness,
        spectrum_db: snapshot.spectrum_db,
        spectrum_edges_hz: snapshot.spectrum_edges_hz,
    }
}

fn preview_bridge_error(error: PreviewError) -> ProjectBridgeError {
    ProjectBridgeError {
        code: error.code,
        message: error.message,
    }
}

#[cfg(test)]
mod loudness_correction_tests {
    use crate::api::views::{LoudnessTargetView, target_core};

    /// The correction is arithmetic over a measurement, so the arithmetic is
    /// asserted on its own and the bridge is asserted to CALL it. A lane that only
    /// drove a host would need a playing programme to make a loudness meter read
    /// anything, which is a lane nobody can run on a build machine.
    #[test]
    fn a_measured_programme_gets_the_gain_that_reaches_its_target() {
        let correction =
            or_core::correction_for(-27.2, target_core(LoudnessTargetView::Broadcast), 0, None)
                .expect("a measured programme");
        assert_eq!(correction.gain_millidecibels, 4_200, "+4.2 dB");
        assert!(correction.is_actionable());
        let summary =
            or_core::correction_summary(correction, target_core(LoudnessTargetView::Broadcast));
        assert!(
            summary.contains("Broadcast") && summary.contains("+4.2 dB"),
            "the sentence names the target and the move: {summary}"
        );
    }

    #[test]
    fn the_two_targets_are_not_the_same_question() {
        let broadcast =
            or_core::correction_for(-20.0, target_core(LoudnessTargetView::Broadcast), 0, None)
                .expect("measured");
        let streaming =
            or_core::correction_for(-20.0, target_core(LoudnessTargetView::Streaming), 0, None)
                .expect("measured");
        assert_eq!(broadcast.gain_millidecibels, -3_000);
        assert_eq!(streaming.gain_millidecibels, 6_000);
    }

    #[test]
    fn a_programme_below_the_gate_has_no_correction_at_all() {
        assert!(
            or_core::correction_for(
                f32::NEG_INFINITY,
                target_core(LoudnessTargetView::Broadcast),
                0,
                None
            )
            .is_none(),
            "answering 0 dB would claim a silent programme is already finished"
        );
    }
}

#[cfg(test)]
mod scope_payload_tests {
    use crate::api::views::PreviewScopesView;

    /// What one snapshot's scope payload costs, so a decision about it is made
    /// with a number rather than a guess.
    ///
    /// The viewer ticks at 16 ms whether or not the Scopes tool is open, and
    /// every snapshot carries the whole payload, so the cost is paid at all
    /// times, not only while somebody is looking at a histogram.
    #[test]
    fn a_snapshot_carries_one_hundred_and_fifty_kilobytes_of_scopes() {
        let view = PreviewScopesView::from_scopes(&or_render::scopes::Scopes::empty());
        let values = view.luma.len()
            + view.red.len()
            + view.green.len()
            + view.blue.len()
            + view.waveform.len()
            + view.vectorscope.len();
        assert_eq!(values, 256 * 4 + 256 * 128 + 64 * 64);
        let bytes = values * std::mem::size_of::<u32>();
        assert_eq!(
            bytes, 151_552,
            "a snapshot's scopes are 151 552 bytes; a change to the payload size \
             changes what the viewer pays sixty times a second"
        );
    }
}

#[cfg(test)]
mod snapshot_cost_tests {
    use super::*;
    use std::time::Instant;

    fn snapshot_with(scopes: bool) -> PreviewSnapshot {
        let playback = or_runtime::PlaybackSnapshot {
            position: RationalTime::ZERO,
            presented_time: None,
            frame_rate: None,
            content_end: None,
            playing: false,
            generation: 1,
            frame_sequence: 1,
        };
        PreviewSnapshot {
            playback,
            width: 1920,
            height: 1080,
            error_code: None,
            error_message: None,
            scopes: scopes.then(|| {
                crate::api::views::PreviewScopesView::from_scopes(
                    &or_render::scopes::Scopes::empty(),
                )
            }),
            track_levels: Vec::new(),
            bus_levels: Vec::new(),
            master_levels: None,
            loudness: None,
            spectrum_db: Vec::new(),
            spectrum_edges_hz: Vec::new(),
        }
    }

    /// What building one snapshot costs, with and without scopes.
    ///
    /// This is the number that decides whether carrying the scopes on every tick
    /// matters. It prints rather than asserts a threshold: a wall-clock assertion
    /// on a shared machine is a flaky test, while the printed figure is evidence.
    #[test]
    fn building_a_snapshot_prints_its_cost_with_and_without_scopes() {
        let rounds = 2_000;
        for (label, scopes) in [("without scopes", false), ("with scopes", true)] {
            // Warm up, so the first allocation does not dominate the average.
            for _ in 0..50 {
                std::hint::black_box(preview_state_view(snapshot_with(scopes)));
            }
            let started = Instant::now();
            for _ in 0..rounds {
                std::hint::black_box(preview_state_view(snapshot_with(scopes)));
            }
            let per_call = started.elapsed().as_secs_f64() * 1e6 / f64::from(rounds);
            println!("PREVIEW_SNAPSHOT {label}: {per_call:.2} us per snapshot");
        }
    }
}
