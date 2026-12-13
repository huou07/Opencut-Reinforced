//! Preview transport and preparation commands.

use super::project::*;
use crate::api::effect_library::EffectPreviewView;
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

    /// One frame of a transition drawn over this clip's own picture.
    ///
    /// The picker used to draw every join over a reference swatch, which answers
    /// "what does a burn look like" rather than "how does MY cut arrive". The
    /// difference is not cosmetic: a dissolve over a hue sweep is legible, and a
    /// dissolve between two nearly identical frames looks like nothing happened
    /// at all — which is exactly what the person choosing needs to see before
    /// they commit to it.
    ///
    /// The frame is the clip's own source instant, so a clip trimmed to start at
    /// 00:12 previews the picture at 00:12. A clip whose media cannot be decoded
    /// REFUSES instead of falling back to the reference swatch: a confident
    /// picture of the wrong footage is worse than no picture.
    ///
    /// The returned size is the CLIP's aspect fitted inside the requested box,
    /// never the box itself. Stretching a portrait clip into a 16:9 swatch would
    /// show every join arriving over a picture the export will never draw.
    #[allow(clippy::too_many_arguments)]
    pub fn preview_clip_transition(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        clip_id: String,
        kind: String,
        progress_basis_points: u16,
        width: u32,
        height: u32,
    ) -> EffectPreviewView {
        let width = width.clamp(16, 512);
        let height = height.clamp(16, 512);
        transition_view_host(
            &self.host.shared_handle(),
            &project_id,
            &project_instance_id,
            expected_revision,
            &track_id,
            &clip_id,
            &kind,
            progress_basis_points,
            width,
            height,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn preview_clip_transition_frame(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        track_id: &str,
        clip_id: &str,
        kind: or_core::TransitionKind,
        progress_basis_points: u16,
        width: u32,
        height: u32,
    ) -> Result<(u32, u32, Vec<u8>), ProjectBridgeError> {
        transition_frame_host(
            &self.host.shared_handle(),
            project_id,
            project_instance_id,
            expected_revision,
            track_id,
            clip_id,
            kind,
            progress_basis_points,
            width,
            height,
        )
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

    /// One decoded frame of a clip, resampled to fit the swatch.
    ///
    /// Two decode layouts arrive depending on the media. Upright media can be
    /// scaled by the decoder itself, so NV12 at the target size costs one swscale
    /// pass. Rotated media cannot — its rotation is applied while packing rows —
    /// so it always comes back packed at full size and is box-averaged here. Both
    /// are handled in this function because a caller that had to know which one
    /// it received would be a caller free to forget.
    ///
    /// The target keeps the picture's own aspect inside the requested box, so a
    /// vertical clip is not stretched across a horizontal swatch.
    #[cfg(any(
        target_os = "macos",
        target_os = "linux",
        target_os = "windows",
        target_os = "android"
    ))]
    fn clip_preview_frame(
        &self,
        clip: &or_core::TimelineClipState,
        width: u32,
        height: u32,
    ) -> Result<FramePixels, ProjectBridgeError> {
        clip_frame_host(&self.host.shared_handle(), clip, width, height)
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
        carries_sound: snapshot.carries_sound,
        track_levels: snapshot.track_levels,
        bus_levels: snapshot.bus_levels,
        master_levels: snapshot.master_levels,
        loudness: snapshot.loudness,
        spectrum_db: snapshot.spectrum_db,
        spectrum_edges_hz: snapshot.spectrum_edges_hz,
    }
}

pub(super) fn preview_bridge_error(error: PreviewError) -> ProjectBridgeError {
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
            carries_sound: true,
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
    fn the_state_view_carries_whether_the_programme_makes_any_sound() {
        // The export gate refuses a sound-only delivery of nothing (EXPORT_NO_AUDIO), and that
        // refusal arrives AFTER a person has picked a destination. `carries_sound` exists so the
        // dialog can say it while the choice is still open.
        //
        // The field must reach the VIEW, not just the snapshot: a fact recorded where nothing
        // reads it is the failure this project keeps finding.
        let mut quiet = snapshot_with(false);
        quiet.carries_sound = false;
        assert!(!preview_state_view(quiet).carries_sound);
        let mut loud = snapshot_with(false);
        loud.carries_sound = true;
        assert!(preview_state_view(loud).carries_sound);
    }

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

/// One picture at its own size, ready for a renderer pass.
#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
struct FramePixels {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

/// The largest box with the source's aspect that fits inside `width` x `height`.
///
/// Even on both axes because NV12 consumers require it and a swatch is not worth
/// a second code path; clamped to two so a very thin source still produces a
/// drawable picture rather than an empty one.
#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
fn fit_inside(source_width: u32, source_height: u32, width: u32, height: u32) -> (u32, u32) {
    if source_width == 0 || source_height == 0 {
        return (width.max(2) / 2 * 2, height.max(2) / 2 * 2);
    }
    let even = |value: f64| ((value.round() as u32).clamp(2, 4096) / 2) * 2;
    let scale = (f64::from(width) / f64::from(source_width))
        .min(f64::from(height) / f64::from(source_height));
    (
        even(f64::from(source_width) * scale),
        even(f64::from(source_height) * scale),
    )
}

#[cfg(all(
    test,
    any(
        target_os = "macos",
        target_os = "linux",
        target_os = "windows",
        target_os = "android"
    )
))]
mod clip_transition_preview_tests {
    use super::fit_inside;
    use crate::api::project::ProjectHostHandle;
    use crate::api::views::RationalRateView;
    use crate::preview::PreviewRuntime;
    use or_core::ProjectFileSession;
    use or_ipc::LiveProjectHost;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    /// A colour the reference swatch cannot accidentally contain.
    ///
    /// The swatch's top half is a hue sweep, so "not the swatch" cannot be proved
    /// by a hue. This is a muted teal that sits off the sweep's saturation, and
    /// the lane checks the drawn frame against it directly.
    const CLIP_COLOUR: [u8; 3] = [40, 90, 200];

    /// A scratch folder no other lane holds, removed on the way out.
    ///
    /// The hand-built name this replaces was `temp_dir()/or-clip-preview-<name>-
    /// <pid>-<nanos>`: two lanes opening the same label in parallel threads could
    /// read the same nanosecond and then share one folder, and each cleaned it up
    /// under the other. `or_scratch` adds a process-wide counter and removes the
    /// folder even when a lane panics, so the four `remove_dir_all` calls these
    /// lanes carried are gone with it.
    fn temporary(name: &str) -> or_scratch::Scratch {
        or_scratch::Scratch::new(&format!("clip-preview-{name}"))
    }

    fn host(directory: &Path) -> ProjectHostHandle {
        ProjectHostHandle {
            host: LiveProjectHost::in_process_with_runtimes(
                ProjectFileSession::create_new(directory.join("preview.orproj"), "A")
                    .expect("a new project"),
                None,
                None,
                None,
            ),
            project_path: directory.join("preview.orproj"),
            media_artifact_service: None,
            transcription_service: None,
            preview_runtime: Arc::new(PreviewRuntime::new()),
            #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
            web_surface: std::sync::Mutex::new(crate::api::web_surface::WebSurfaceSlot::stopped()),
        }
    }

    /// A flat-coloured clip, so the drawn frame's colours are the assertion.
    fn painted_clip(directory: &Path, width: u32, height: u32) -> PathBuf {
        let path = directory.join("painted.mkv");
        let mut writer = or_media::FfmpegExportWriter::create_with_profile_and_quality(
            &path,
            or_media::FfmpegExportProfile::MatroskaFfv1PcmS16le,
            or_core::ExportQuality::Quality,
            width,
            height,
            24,
            1,
        )
        .expect("an encoder");
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel[0] = CLIP_COLOUR[0];
            pixel[1] = CLIP_COLOUR[1];
            pixel[2] = CLIP_COLOUR[2];
            pixel[3] = 255;
        }
        for frame in 0..2u64 {
            writer
                .write_video_frame(&rgba, width, height, frame)
                .expect("a frame");
        }
        writer.finish().expect("a finished file");
        path
    }

    struct Ids {
        project_id: String,
        project_instance_id: String,
        track_id: String,
        clip_id: String,
    }

    fn now(handle: &ProjectHostHandle) -> u64 {
        handle.summary().expect("a described project").revision
    }

    fn prepare(handle: &ProjectHostHandle, media: &Path) -> Ids {
        let view = handle.summary().expect("a described project");
        let (project_id, project_instance_id) =
            (view.project_id.clone(), view.project_instance_id.clone());
        let rate = handle.set_timeline_sequence_frame_rate(
            project_id.clone(),
            project_instance_id.clone(),
            now(handle),
            Some(RationalRateView {
                numerator: 24,
                denominator: 1,
            }),
        );
        assert!(rate.succeeded, "the rate must stick: {}", rate.message);
        let imported = handle.import_media(
            project_id.clone(),
            project_instance_id.clone(),
            now(handle),
            media.display().to_string(),
        );
        assert!(
            imported.succeeded,
            "the media must import: {}",
            imported.message
        );
        let media_id = handle
            .list_media_page(0, 10, None)
            .expect("the media page")
            .items[0]
            .media_id
            .clone();
        let added = handle.add_timeline_track(
            project_id.clone(),
            project_instance_id.clone(),
            now(handle),
            crate::api::views::TimelineTrackKindView::Video,
        );
        assert!(
            added.succeeded,
            "the track must be added: {}",
            added.message
        );
        let track_id = handle.list_timeline_tracks().expect("the track list").items[0]
            .track_id
            .clone();
        let inserted = handle.insert_timeline_clip(
            project_id.clone(),
            project_instance_id.clone(),
            now(handle),
            track_id.clone(),
            media_id,
            0,
            1,
            0,
            1,
            // One frame at 24 fps: the source is two frames long, so a longer
            // clip would ask the decoder for pictures the file does not have.
            1,
            24,
            None,
            None,
        );
        assert!(
            inserted.succeeded,
            "the clip must be inserted: {}",
            inserted.message
        );
        let clip_id = handle
            .list_timeline_clips(track_id.clone(), 0, 10)
            .expect("the clip page")
            .items[0]
            .clip_id
            .clone();
        Ids {
            project_id,
            project_instance_id,
            track_id,
            clip_id,
        }
    }

    /// The join is drawn over THIS clip, not over the reference swatch.
    ///
    /// Asserted through the PUBLIC call and on the PNG it returns, because the
    /// swatch and the clip differ in nothing else a lane can see: both are opaque
    /// pictures of the requested size. Encoding the same join over the reference
    /// picture and comparing the two files settles it without a PNG decoder —
    /// identical bytes would mean the picker drew the swatch.
    #[test]
    fn the_join_is_drawn_over_the_clips_own_picture() {
        let directory = temporary("own-footage");
        let handle = host(directory.path());
        let media = painted_clip(directory.path(), 96, 64);
        let ids = prepare(&handle, &media);
        let view = handle.preview_clip_transition(
            ids.project_id.clone(),
            ids.project_instance_id.clone(),
            now(&handle),
            ids.track_id.clone(),
            ids.clip_id.clone(),
            "cross_dissolve".to_owned(),
            10_000,
            192,
            108,
        );
        assert!(
            view.ok,
            "the preview must draw: {} {}",
            view.code, view.message
        );
        assert!(!view.png.is_empty(), "a drawn preview carries a picture");
        // The same join, at the same size, over the swatch the picker used to
        // draw — the picture this lane exists to make sure is NOT the answer.
        let (w, h) = (view.width, view.height);
        let swatch =
            or_render::transition_preview(or_core::TransitionKind::CrossDissolve, 10_000, w, h)
                .expect("the reference swatch draws");
        let swatch_png = or_render::encode_png(w, h, &swatch).expect("a swatch png");
        assert_ne!(
            view.png, swatch_png,
            "the preview drew the reference swatch instead of the clip's footage"
        );

        // And the colours really are the clip's own, read from the frame the
        // public call decodes.
        let (_, _, _, clip) = handle
            .find_visual_clip(
                &ids.project_id,
                &ids.project_instance_id,
                now(&handle),
                &ids.track_id,
                &ids.clip_id,
            )
            .expect("the clip");
        let frame = handle
            .clip_preview_frame(&clip, 192, 108)
            .expect("a decoded frame");
        // 96x64 is 3:2, so inside a 16:9 box it is the box's HEIGHT that binds:
        // 108 pixels tall and 162 wide, an odd size the box cannot produce itself.
        assert_eq!(
            (frame.width, frame.height),
            (162, 108),
            "a 96x64 source in a 192x108 box is limited by the box's height"
        );
        for pixel in frame.pixels.as_chunks::<4>().0 {
            for (channel, wanted) in pixel[..3].iter().zip(CLIP_COLOUR) {
                assert!(
                    (i16::from(*channel) - i16::from(wanted)).abs() <= 16,
                    "the preview drew {pixel:?}, which is not the clip's own colour {CLIP_COLOUR:?}"
                );
            }
            assert_eq!(pixel[3], 255, "a preview frame is opaque");
        }
    }

    /// A portrait clip is fitted inside the swatch, not stretched across it.
    #[test]
    fn a_vertical_clip_is_fitted_inside_the_box_rather_than_stretched() {
        assert_eq!(
            fit_inside(1080, 1920, 192, 108),
            (60, 108),
            "a 9:16 clip in a 16:9 box keeps its own aspect"
        );
        assert_eq!(
            fit_inside(320, 240, 192, 108),
            (144, 108),
            "a 4:3 clip is limited by the box's height"
        );
        assert_eq!(
            fit_inside(1920, 1080, 192, 108),
            (192, 108),
            "a 16:9 clip fills the box exactly"
        );
    }

    /// A clip whose media is gone refuses instead of drawing the swatch.
    ///
    /// The fallback would be the comfortable answer and the wrong one: a person
    /// choosing a join would be shown a confident picture of footage that is not
    /// on their timeline.
    #[test]
    fn a_clip_with_no_readable_media_is_refused() {
        let directory = temporary("missing-media");
        let handle = host(directory.path());
        let media = painted_clip(directory.path(), 96, 64);
        let ids = prepare(&handle, &media);
        std::fs::remove_file(&media).expect("the media goes away");
        let view = handle.preview_clip_transition(
            ids.project_id.clone(),
            ids.project_instance_id.clone(),
            now(&handle),
            ids.track_id.clone(),
            ids.clip_id.clone(),
            "cross_dissolve".to_owned(),
            5_000,
            192,
            108,
        );
        assert!(!view.ok, "a clip with no picture cannot be previewed");
        assert_eq!(view.code, "MEDIA_UNREADABLE");
        assert!(view.png.is_empty(), "a refused preview draws nothing");
    }

    /// An unknown join name is refused rather than defaulted to a dissolve.
    #[test]
    fn an_unknown_join_is_refused() {
        let directory = temporary("unknown-kind");
        let handle = host(directory.path());
        let media = painted_clip(directory.path(), 96, 64);
        let ids = prepare(&handle, &media);
        let view = handle.preview_clip_transition(
            ids.project_id.clone(),
            ids.project_instance_id.clone(),
            now(&handle),
            ids.track_id.clone(),
            ids.clip_id.clone(),
            "nope".to_owned(),
            5_000,
            192,
            108,
        );
        assert!(!view.ok);
        assert_eq!(view.code, "TRANSITION_NOT_FOUND");
    }
}

/// One clip's source frame, fitted inside a box, from whichever host holds it.
///
/// The window and the page both draw a join over the clip's own picture, so the
/// decode is one function: a page that grew its own frame path would drift from
/// the window the first time either changed.
#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
pub(crate) fn clip_frame_host(
    host: &or_ipc::SharedProjectHost,
    clip: &or_core::TimelineClipState,
    width: u32,
    height: u32,
) -> Result<FramePixels, ProjectBridgeError> {
        let (source, start, _) = super::project_tracking::clip_picture_source_host(host, clip)?;
        let budgets = or_runtime::RuntimeBudgets::new(
            or_runtime::BudgetLimits::new(1, 64 * 1024 * 1024).expect("nonzero render budget"),
            or_runtime::BudgetLimits::new(1, 16 * 1024 * 1024).expect("nonzero audio budget"),
            or_runtime::BudgetLimits::new(16, 256 * 1024 * 1024).expect("nonzero decode budget"),
        );
        let decoder = or_media::SoftwareMediaDecoder::new(&source, budgets).map_err(|_| {
            ProjectBridgeError {
                code: "MEDIA_UNREADABLE".to_owned(),
                message: "This clip's media could not be opened.".to_owned(),
            }
        })?;
        let cancellation = or_runtime::CancellationToken::new();
        let mut session = decoder
            .open_video_session_with_output(or_media::DecodeOutput::Rgba, &cancellation)
            .map_err(|_| ProjectBridgeError {
                code: "MEDIA_UNREADABLE".to_owned(),
                message: "This clip's media has no video to decode.".to_owned(),
            })?;
        let frame = session
            .frame_at(start, &cancellation)
            .map_err(|error| ProjectBridgeError {
                code: "MEDIA_UNREADABLE".to_owned(),
                message: error.to_string(),
            })?
            .ok_or_else(|| ProjectBridgeError {
                code: "CLIP_HAS_NO_FRAME".to_owned(),
                message: "This clip's source has no picture at its first frame.".to_owned(),
            })?;
        let descriptor = frame.descriptor();
        let (source_width, source_height) = (descriptor.width(), descriptor.height());
        let pixels = frame.bytes();
        let (target_width, target_height) = fit_inside(source_width, source_height, width, height);
        if (target_width, target_height) == (source_width, source_height) {
            return Ok(FramePixels {
                width: source_width,
                height: source_height,
                pixels: pixels.to_vec(),
            });
        }
        let resampled = or_render::resample_rgba(
            source_width,
            source_height,
            pixels,
            target_width,
            target_height,
        )
        .map_err(|error| ProjectBridgeError {
            code: "TRANSITION_PREVIEW_FAILED".to_owned(),
            message: error.to_string(),
        })?;
        Ok(FramePixels {
            width: target_width,
            height: target_height,
            pixels: resampled,
        })
}

/// One frame of a join over a clip's own picture, from whichever host holds it.
#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
pub(crate) fn transition_frame_host(
    host: &or_ipc::SharedProjectHost,
    project_id: &str,
    project_instance_id: &str,
    expected_revision: u64,
    track_id: &str,
    clip_id: &str,
    kind: or_core::TransitionKind,
    progress_basis_points: u16,
    width: u32,
    height: u32,
) -> Result<(u32, u32, Vec<u8>), ProjectBridgeError> {
        let (_, _, _, clip) = find_visual_clip_host(
            host,

            project_id,
            project_instance_id,
            expected_revision,
            track_id,
            clip_id,
        )?;
        let frame = clip_frame_host(host, &clip, width, height)?;
        let pixels = or_render::transition_preview_from(
            frame.width,
            frame.height,
            &frame.pixels,
            kind,
            progress_basis_points,
        )
        .map_err(|error| ProjectBridgeError {
            code: "TRANSITION_PREVIEW_FAILED".to_owned(),
            message: error.to_string(),
        })?;
        Ok((frame.width, frame.height, pixels))
}

/// The answer a picker draws: a PNG, or the code it already knows how to say.
#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn transition_view_host(
    host: &or_ipc::SharedProjectHost,
    project_id: &str,
    project_instance_id: &str,
    expected_revision: u64,
    track_id: &str,
    clip_id: &str,
    kind_name: &str,
    progress_basis_points: u16,
    width: u32,
    height: u32,
) -> EffectPreviewView {
    let width = width.clamp(16, 512);
    let height = height.clamp(16, 512);
    let Some(kind) = or_core::TransitionKind::parse(kind_name) else {
        return EffectPreviewView::refused(
            width,
            height,
            "TRANSITION_NOT_FOUND",
            format!("no transition is named {kind_name}"),
        );
    };
    match transition_frame_host(
        host,
        project_id,
        project_instance_id,
        expected_revision,
        track_id,
        clip_id,
        kind,
        progress_basis_points,
        width,
        height,
    ) {
        Ok((frame_width, frame_height, pixels)) => EffectPreviewView::from_pixels(
            frame_width,
            frame_height,
            "TRANSITION_PREVIEW_FAILED",
            Ok(pixels),
        ),
        Err(error) => EffectPreviewView::refused(width, height, error.code, error.message),
    }
}
