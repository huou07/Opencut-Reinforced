//! Following a picture through a clip, and writing where it went.
//!
//! The arithmetic lives in `or_track`, which knows nothing about files. This
//! module is the part that has a decoder in it, and it is deliberately thin: it
//! resolves the clip's media, hands `or_track` a source of frames, and writes the
//! two channels the walk measured onto the clip it came from.
//!
//! Two boundaries are load-bearing.
//!
//! * The result is ordinary keyframes on `x_milli_canvas` and `y_milli_canvas`,
//!   not a tracking document. A tracked clip is then indistinguishable from one
//!   somebody nudged by hand: it scrubs, it animates, it exports, and the
//!   existing animation panel edits it. A second store for "where the layer is"
//!   would be a second answer to that question, and the two would drift.
//! * The conversion from source pixels to canvas milli-units happens in
//!   `or_track::Picture`, from the clip's own size, crop and scale. It cannot be
//!   computed here from the canvas alone, because the renderer stretches a
//!   picture across the canvas instead of fitting it: the canvas size cancels,
//!   and only the picture's visible extent and drawn scale remain.

use super::project::*;
use or_core::{ClipContent, ClipSettings, MediaItem, Transform};
use or_track::{
    AnalysisError, AnalysisOptions, AnalysisResult, FrameSource, Picture, StabiliseOptions,
    analyse_stabilisation, analyse_translation, transform_with_channels,
};

/// What one walk measured, and what it did with it.
///
/// The numbers are here so the panel can say what happened without decoding the
/// keyframes again: "moved 42 px over 137 frames" is the sentence an operator
/// checks a track against, and a surface that only showed a keyframe count would
/// make a track that locked onto nothing and a track that followed a pan look
/// identical.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectClipTrackingView {
    pub succeeded: bool,
    pub error_code: String,
    pub message: String,
    /// How many keyframes each of the two channels ended up with.
    pub keyframes: u32,
    /// Where the picture had got to by the last frame, in SOURCE pixels.
    pub moved_pixels_x: f32,
    pub moved_pixels_y: f32,
    /// How many frames the walk actually measured. A gap (a frame the decoder
    /// would not produce) is not counted, so this can be fewer than the clip's
    /// own frame count.
    pub measured_frames: u32,
    pub source_width: u32,
    pub source_height: u32,
    /// The box-average factor the walk worked at. One is the source resolution.
    pub working_factor: u32,
    /// Frames the decoder could not deliver. The walk breaks its chain there
    /// rather than measuring across the hole.
    pub gaps: u32,
    /// Whether a stabilisation was asked for instead of a track.
    pub steady: bool,
}

/// What a walk needs from the clip before it can start.
struct TrackTarget {
    source: or_core::MediaSourceRef,
    /// Where the clip starts in the source: the walk's instants are offsets into
    /// the clip, and this is what turns one into a source instant.
    start: or_core::RationalTime,
    duration: or_core::RationalTime,
    picture: Picture,
    base: Transform,
}

impl ProjectHostHandle {
    /// Measures how the picture inside a clip moves, and writes it as keyframes.
    ///
    /// `stabilise` picks the other half of the same measurement: a track holds
    /// the camera's own motion, a stabilisation holds the correction that undoes
    /// it. They are the same walk over the same channels, so asking for one is
    /// asking for the other with a subtraction, and a panel offering only the
    /// first would leave an operator reading a shake they still had to subtract
    /// by hand.
    ///
    /// The clip's existing `x_milli_canvas` and `y_milli_canvas` keyframes are
    /// REPLACED. Merging a measured path into a hand-made one would leave two
    /// kinds of keyframe on one channel with nothing to say which came from
    /// where, and pressing the button twice would double the first press.
    // One argument per thing the caller names, which is the bridge surface
    // itself: the panel hands a session, a clip and two choices, and folding
    // them into a struct here would only move the same fields one line down.
    #[allow(clippy::too_many_arguments)]
    pub fn track_timeline_clip(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        clip_id: String,
        stabilise: bool,
        stride_frames: u32,
    ) -> ProjectClipTrackingView {
        match self.track_timeline_clip_inner(
            &project_id,
            &project_instance_id,
            expected_revision,
            &track_id,
            &clip_id,
            stabilise,
            stride_frames,
        ) {
            Ok(view) => view,
            Err(error) => ProjectClipTrackingView {
                succeeded: false,
                error_code: error.code,
                message: error.message,
                keyframes: 0,
                moved_pixels_x: 0.0,
                moved_pixels_y: 0.0,
                measured_frames: 0,
                source_width: 0,
                source_height: 0,
                working_factor: 0,
                gaps: 0,
                steady: stabilise,
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn track_timeline_clip_inner(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        track_id: &str,
        clip_id: &str,
        stabilise: bool,
        stride_frames: u32,
    ) -> Result<ProjectClipTrackingView, ProjectBridgeError> {
        track_clip_host(
            &self.host.shared_handle(),
            project_id,
            project_instance_id,
            expected_revision,
            track_id,
            clip_id,
            stabilise,
            stride_frames,
        )
    }

    /// The clip's own picture, resolved to the file it decodes from.
    fn track_target(
        &self,
        clip: &or_core::TimelineClipState,
    ) -> Result<TrackTarget, ProjectBridgeError> {
        track_target_host(&self.host.shared_handle(), clip)
    }

    /// Where a clip's picture decodes from, and when it starts.
    ///
    /// A narrow door onto [`Self::track_target`] for the surfaces that need a
    /// frame but not a walk — the transition picker draws its join over this
    /// clip's own footage instead of a reference swatch. Returning the three
    /// facts rather than the target keeps `TrackTarget` private: a caller that
    /// could reach its `Picture` would be a caller free to redo the tracker's
    /// own conversion.
    #[cfg(any(
        target_os = "macos",
        target_os = "linux",
        target_os = "windows",
        target_os = "android"
    ))]
    pub(crate) fn clip_picture_source(
        &self,
        clip: &or_core::TimelineClipState,
    ) -> Result<(or_core::MediaSourceRef, or_core::RationalTime, (u32, u32)), ProjectBridgeError>
    {
        clip_picture_source_host(&self.host.shared_handle(), clip)
    }

    /// The sequence's frame rate, which is what the walk samples at.
    fn track_frame_rate(&self) -> Result<or_core::RationalRate, ProjectBridgeError> {
        let settings = self.timeline_sequence_settings()?;
        let rate = settings
            .sequence_frame_rate
            .ok_or_else(|| ProjectBridgeError {
                code: "NO_SEQUENCE_RATE".to_owned(),
                message: "This sequence has no frame rate to sample at.".to_owned(),
            })?;
        or_core::RationalRate::new(rate.numerator, rate.denominator).map_err(|error| {
            ProjectBridgeError {
                code: "NO_SEQUENCE_RATE".to_owned(),
                message: error.to_string(),
            }
        })
    }

    /// One media item, by id, through the same query the media panel uses.
    fn media_item(&self, media_id: &or_core::MediaId) -> Result<MediaItem, ProjectBridgeError> {
        super::project::media_item_host(&self.host.shared_handle(), *media_id)
    }
}

/// A clip's picture target, from whichever host holds it.
pub(crate) fn track_target_host(
    host: &or_ipc::SharedProjectHost,
    clip: &or_core::TimelineClipState,
) -> Result<TrackTarget, ProjectBridgeError> {
    let ClipContent::Media {
        media_id,
        source_range,
        ..
    } = &clip.content
    else {
        return Err(ProjectBridgeError {
            code: "NOT_A_MEDIA_CLIP".to_owned(),
            message: "Only a media clip has a picture to follow.".to_owned(),
        });
    };
    let item = super::project::media_item_host(host, *media_id)?;
    let (width, height) = media_picture_size(&item).ok_or_else(|| ProjectBridgeError {
        code: "NO_VIDEO_STREAM".to_owned(),
        message: "This clip's media has no picture to follow.".to_owned(),
    })?;
    let (transform, crop) = match &clip.settings {
        ClipSettings::Visual(visual) => (visual.transform, visual.crop),
        ClipSettings::Audio(_) => (Transform::IDENTITY, or_core::Crop::NONE),
    };
    Ok(TrackTarget {
        source: item.source().clone(),
        start: source_range.start(),
        duration: clip.timeline_duration,
        picture: Picture::of(width, height, transform, crop),
        base: transform,
    })
}

/// Where a clip's picture decodes from, and when it starts, from any host.
#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
pub(crate) fn clip_picture_source_host(
    host: &or_ipc::SharedProjectHost,
    clip: &or_core::TimelineClipState,
) -> Result<(or_core::MediaSourceRef, or_core::RationalTime, (u32, u32)), ProjectBridgeError> {
    let target = track_target_host(host, clip)?;
    Ok((
        target.source,
        target.start,
        (target.picture.source_width, target.picture.source_height),
    ))
}

/// The picture's own size, from the media's video stream.
fn media_picture_size(item: &MediaItem) -> Option<(u32, u32)> {
    item.metadata().streams().iter().find_map(|stream| {
        if let or_core::MediaStreamMetadata::Video(video) = stream {
            Some((video.width(), video.height()))
        } else {
            None
        }
    })
}

/// A count as the u32 the view carries.
///
/// Saturating rather than truncating: these counts are bounded by the clip's own
/// frame count and the 64-keyframe channel ceiling, so a value that did not fit
/// would mean the walk had gone wrong in a way worth seeing as a large number.
fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
fn walk(
    target: &TrackTarget,
    options: AnalysisOptions,
    stabilise: bool,
) -> Result<AnalysisResult, ProjectBridgeError> {
    let mut frames = DecodedFrames::open(
        &target.source,
        target.start,
        (target.picture.source_width, target.picture.source_height),
    )?;
    let result = if stabilise {
        analyse_stabilisation(
            &mut frames,
            target.duration,
            target.picture,
            options,
            StabiliseOptions::default(),
        )
    } else {
        analyse_translation(&mut frames, target.duration, target.picture, options)
    };
    result.map_err(tracking_error)
}

#[cfg(not(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
)))]
fn walk(
    _target: &TrackTarget,
    _options: AnalysisOptions,
    _stabilise: bool,
) -> Result<AnalysisResult, ProjectBridgeError> {
    Err(ProjectBridgeError {
        code: "TRACKING_UNAVAILABLE".to_owned(),
        message: "Following a picture needs a video decoder, which this platform does not have."
            .to_owned(),
    })
}

/// Turns an analysis failure into the code the panel shows.
///
/// A clip that does not move is not a failure: it produces a flat channel, and
/// reporting it as an error would teach an operator that the button is broken.
fn tracking_error(error: AnalysisError) -> ProjectBridgeError {
    match error {
        AnalysisError::TooFewFrames => ProjectBridgeError {
            code: "CLIP_TOO_SHORT".to_owned(),
            message: "This clip is too short to measure: it needs at least two frames.".to_owned(),
        },
        AnalysisError::FrameRate => ProjectBridgeError {
            code: "NO_SEQUENCE_RATE".to_owned(),
            message: "This sequence has no frame rate to sample at.".to_owned(),
        },
        AnalysisError::Source(message) => ProjectBridgeError {
            code: "MEDIA_UNREADABLE".to_owned(),
            message,
        },
        AnalysisError::Estimate(error) => ProjectBridgeError {
            code: "TRACKING_FAILED".to_owned(),
            message: error.to_string(),
        },
        AnalysisError::Stabilise(error) => ProjectBridgeError {
            code: "TRACKING_FAILED".to_owned(),
            message: error.to_string(),
        },
    }
}

#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
struct DecodedFrames {
    session: or_media::VideoDecodeSession,
    cancellation: or_runtime::CancellationToken,
    start: or_core::RationalTime,
}

#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
impl DecodedFrames {
    fn open(
        source: &or_core::MediaSourceRef,
        start: or_core::RationalTime,
        size: (u32, u32),
    ) -> Result<Self, ProjectBridgeError> {
        let budgets = or_runtime::RuntimeBudgets::new(
            or_runtime::BudgetLimits::new(1, 64 * 1024 * 1024).expect("nonzero render budget"),
            or_runtime::BudgetLimits::new(1, 16 * 1024 * 1024).expect("nonzero audio budget"),
            // The same shape the preview gives its decoders: enough slack for
            // the session's own previous/next pair plus the frame it hands out,
            // at 1080p packed, without a ceiling that a long clip could reach.
            or_runtime::BudgetLimits::new(16, 256 * 1024 * 1024).expect("nonzero decode budget"),
        );
        let decoder = or_media::SoftwareMediaDecoder::new(source, budgets).map_err(|_| {
            ProjectBridgeError {
                code: "MEDIA_UNREADABLE".to_owned(),
                message: "This clip's media could not be opened.".to_owned(),
            }
        })?;
        let cancellation = or_runtime::CancellationToken::new();
        // NV12 at the source size, not RGBA. The walk reads luma and nothing
        // else, so asking for packed colour would pay a swscale conversion per
        // frame to fill in bytes nobody looks at — and on a host without an
        // accelerated path it also prints a warning per frame. The size asked
        // for is the picture's own, so no resampling happens here either: the
        // walk picks one working factor from the first plane it sees.
        let session = decoder
            .open_video_session_with_output(
                or_media::DecodeOutput::Nv12 {
                    width: size.0,
                    height: size.1,
                },
                &cancellation,
            )
            .map_err(|_| ProjectBridgeError {
                code: "MEDIA_UNREADABLE".to_owned(),
                message: "This clip's media has no video to decode.".to_owned(),
            })?;
        Ok(Self {
            session,
            cancellation,
            start,
        })
    }
}

#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
impl FrameSource for DecodedFrames {
    fn frame_at(
        &mut self,
        at: or_core::RationalTime,
    ) -> Result<Option<(or_core::RationalTime, or_track::OwnedPlane)>, String> {
        // A clip-time instant asked for as a source instant. A speed ramp or a
        // reversed or frozen clip is NOT folded in yet: the walk reads a plain
        // forward play-through, and pretending otherwise would measure a
        // different clip than the one on the timeline.
        let source_time = self
            .start
            .checked_add(at)
            .map_err(|_| "The clip's source time is out of range.".to_owned())?;
        let frame = self
            .session
            .frame_at(source_time, &self.cancellation)
            .map_err(|error| error.to_string())?;
        let Some(frame) = frame else {
            return Ok(None);
        };
        let descriptor = frame.descriptor();
        let plane = plane_of(frame.bytes(), descriptor.width(), descriptor.height())?;
        Ok(Some((at, plane)))
    }
}

/// The luma of a decoded frame, at the resolution the decoder produced.
///
/// Deliberately not downscaled here. The walk chooses one working factor from
/// the first frame it sees and reports that factor against the picture's real
/// size; scaling in this function as well would shrink the frame twice and make
/// the walk report the working resolution as if it were the source's.
///
/// Which layout arrived is decided by the buffer's length rather than by which
/// format was asked for: a session's output is fixed when it is opened, and
/// rotated media comes back packed even when NV12 was requested.
#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
fn plane_of(bytes: &[u8], width: u32, height: u32) -> Result<or_track::OwnedPlane, String> {
    let luma = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "The frame's size is out of range.".to_owned())?;
    let plane = if bytes.len() == luma {
        or_track::LumaPlane::new(width, height, bytes)
    } else if bytes.len() == luma + luma / 2 {
        // NV12 arrives as one buffer, luma first, so the leading `luma` bytes
        // are exactly the plane the tracker wants.
        or_track::LumaPlane::new(width, height, &bytes[..luma])
    } else {
        or_track::LumaPlane::from_rgba(bytes, width, height)
    }
    .ok_or_else(|| "A decoded frame did not have the size its descriptor promised.".to_owned())?;
    Ok(plane.to_owned())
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
mod tracking_tests {
    use super::ProjectClipTrackingView;
    use crate::api::project::ProjectHostHandle;
    use crate::api::views::RationalRateView;
    use crate::preview::PreviewRuntime;
    use or_core::ProjectFileSession;
    use or_ipc::LiveProjectHost;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    /// A host around a throwaway project, with no artifact service: the walk
    /// reads the media file directly, so a cache would only add a moving part.
    fn host(directory: &Path) -> ProjectHostHandle {
        ProjectHostHandle {
            host: LiveProjectHost::in_process_with_runtimes(
                ProjectFileSession::create_new(directory.join("tracking.orproj"), "A")
                    .expect("a new project"),
                None,
                None,
                None,
            ),
            project_path: directory.join("tracking.orproj"),
            media_artifact_service: None,
            transcription_service: None,
            preview_runtime: Arc::new(PreviewRuntime::new()),
            #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
            web_surface: std::sync::Mutex::new(crate::api::web_surface::WebSurfaceSlot::stopped()),
        }
    }

    /// A scratch folder no other lane holds, removed on the way out.
    ///
    /// Same reason as the transition lanes' helper: the name it replaces carried
    /// only a process id and a clock reading, so two lanes in parallel threads could
    /// share one folder, and a lane that failed left it behind. `or_scratch` names
    /// from a counter as well and cleans up on panic.
    fn temporary(name: &str) -> or_scratch::Scratch {
        or_scratch::Scratch::new(&format!("track-{name}"))
    }

    /// Writes a picture that pans `step` pixels a frame, and plays it back.
    ///
    /// The footage is generated rather than borrowed from the fixtures because
    /// the fixture this crate could otherwise reach is a still graphic: a tracker
    /// measured on it would be measured on the one input that cannot show whether
    /// following works. Encoded losslessly, so the file the walk decodes is the
    /// picture that went in.
    fn panning_clip(directory: &Path, step: u32, frames: u32) -> PathBuf {
        let (width, height) = (320u32, 240u32);
        let path = directory.join("pan.mkv");
        let field_width = width + frames * step + 64;
        let field_height = height + 64;
        let mut field = vec![0u8; (field_width * field_height) as usize];
        let mut state = 0x1234_5678u32;
        for value in field.iter_mut() {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *value = (state >> 24) as u8;
        }
        // A box blur, so the texture survives the codec instead of turning into
        // the noise a lossless encoder would still keep but a reader could not.
        let mut blurred = field.clone();
        for y in 1..(field_height - 1) {
            for x in 1..(field_width - 1) {
                let index = (y * field_width + x) as usize;
                let sum = u32::from(field[index - 1])
                    + u32::from(field[index + 1])
                    + u32::from(field[index - field_width as usize])
                    + u32::from(field[index + field_width as usize])
                    + u32::from(field[index]) * 4;
                blurred[index] = (sum / 8) as u8;
            }
        }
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
        for frame in 0..frames {
            let shift = frame * step;
            let mut rgba = vec![0u8; (width * height * 4) as usize];
            for y in 0..height {
                for x in 0..width {
                    let source = ((y + 32) * field_width + x + shift + 32) as usize;
                    let value = blurred[source];
                    let index = ((y * width + x) * 4) as usize;
                    rgba[index] = value;
                    rgba[index + 1] = value;
                    rgba[index + 2] = value;
                    rgba[index + 3] = 255;
                }
            }
            writer
                .write_video_frame(&rgba, width, height, u64::from(frame))
                .expect("a frame");
        }
        writer.finish().expect("a finished file");
        path
    }

    struct Identity {
        project_id: String,
        project_instance_id: String,
    }

    fn identity(handle: &ProjectHostHandle) -> Identity {
        let view = handle.summary().expect("a described project");
        Identity {
            project_id: view.project_id,
            project_instance_id: view.project_instance_id,
        }
    }

    /// The revision as it stands right now.
    ///
    /// Read fresh before every dispatch: each edit bumps the revision, so a
    /// number captured once is stale by the second command and the project
    /// refuses it.
    fn now(handle: &ProjectHostHandle) -> u64 {
        handle.summary().expect("a described project").revision
    }

    /// One media clip on its own video track, and the ids that address it.
    fn clip_on_a_video_track(
        handle: &ProjectHostHandle,
        identity: &Identity,
        media: &Path,
        duration: (i64, u32),
    ) -> (String, String) {
        let imported = handle.import_media(
            identity.project_id.clone(),
            identity.project_instance_id.clone(),
            now(handle),
            media.display().to_string(),
        );
        assert!(
            imported.succeeded,
            "the media must import: {}",
            imported.message
        );
        let page = handle.list_media_page(0, 10, None).expect("the media page");
        let media_id = page.items[0].media_id.clone();

        let added = handle.add_timeline_track(
            identity.project_id.clone(),
            identity.project_instance_id.clone(),
            now(handle),
            crate::api::views::TimelineTrackKindView::Video,
        );
        assert!(
            added.succeeded,
            "the track must be added: {}",
            added.message
        );
        let tracks = handle.list_timeline_tracks().expect("the track list");
        let track_id = tracks.items[0].track_id.clone();

        let inserted = handle.insert_timeline_clip(
            identity.project_id.clone(),
            identity.project_instance_id.clone(),
            now(handle),
            track_id.clone(),
            media_id,
            0,
            1,
            0,
            1,
            duration.0,
            duration.1,
            None,
            None,
        );
        assert!(
            inserted.succeeded,
            "the clip must be inserted: {}",
            inserted.message
        );
        let clips = handle
            .list_timeline_clips(track_id.clone(), 0, 10)
            .expect("the clip page");
        let clip_id = clips.items[0].clip_id.clone();
        (track_id, clip_id)
    }

    fn track(
        handle: &ProjectHostHandle,
        identity: &Identity,
        track_id: &str,
        clip_id: &str,
    ) -> ProjectClipTrackingView {
        handle.track_timeline_clip(
            identity.project_id.clone(),
            identity.project_instance_id.clone(),
            now(handle),
            track_id.to_owned(),
            clip_id.to_owned(),
            false,
            1,
        )
    }

    /// The whole round trip, on footage the walk has never seen: a pan written
    /// into a file, decoded, followed, and written onto the clip as keyframes.
    ///
    /// The assertion that matters is not "keyframes appeared" — a flat channel
    /// would satisfy that — but that the LAST keyframe is where the picture
    /// actually got to. `19` frames at `6` pixels is `114` pixels of travel on a
    /// `320`-wide picture, which is `356` thousandths of the canvas; the walk
    /// rounds one whole pixel at a time, so the value is checked to within a few.
    ///
    /// The sign is negative because of how the file was built: the window this
    /// test crops walks RIGHT through the field, so the picture inside the frame
    /// slides LEFT and the channel that records the slide is negative. A clip
    /// whose content moves right would come out positive, which is what
    /// `crates/or_track/src/estimate.rs`'s own lane asserts directly.
    #[test]
    fn a_pan_written_into_a_file_comes_back_as_keyframes_on_the_clip() {
        let directory = temporary("round-trip");
        let handle = host(directory.path());
        let identity = identity(&handle);
        let rate = handle.set_timeline_sequence_frame_rate(
            identity.project_id.clone(),
            identity.project_instance_id.clone(),
            now(&handle),
            Some(RationalRateView {
                numerator: 24,
                denominator: 1,
            }),
        );
        assert!(rate.succeeded, "the rate must stick: {}", rate.message);

        let media = panning_clip(directory.path(), 6, 20);
        let (track_id, clip_id) = clip_on_a_video_track(&handle, &identity, &media, (19, 24));

        let view = track(&handle, &identity, &track_id, &clip_id);
        assert!(
            view.succeeded,
            "the walk must succeed: {} {}",
            view.error_code, view.message
        );
        assert_eq!(view.source_width, 320, "the picture's own width");
        assert_eq!(view.source_height, 240, "the picture's own height");
        assert_eq!(
            view.measured_frames, 20,
            "every frame of a 19/24 clip at 24 fps"
        );
        assert_eq!(view.gaps, 0, "a clean file has no holes");
        assert_eq!(
            view.keyframes, 20,
            "twenty samples fit under the 64-keyframe ceiling"
        );
        assert!(
            (view.moved_pixels_x + 114.0).abs() < 8.0,
            "nineteen frames of six pixels is 114 pixels of travel, got {}",
            view.moved_pixels_x
        );

        let animation = handle
            .get_timeline_clip_animation(
                identity.project_id.clone(),
                identity.project_instance_id.clone(),
                now(&handle),
                track_id.clone(),
                clip_id.clone(),
            )
            .expect("the animation the walk wrote");
        assert_eq!(
            animation.x_milli_canvas.len(),
            20,
            "one keyframe per measured frame, on the clip the walk came from"
        );
        let last = animation
            .x_milli_canvas
            .last()
            .expect("a last keyframe")
            .value;
        assert!(
            (-420..=-280).contains(&last),
            "114 of 320 pixels is 356 thousandths of the canvas, got {last}"
        );
        for keyframe in &animation.y_milli_canvas {
            assert!(
                keyframe.value.abs() < 40,
                "this pan does not move vertically, so the y channel must stay near zero, got {}",
                keyframe.value
            );
        }
        assert!(
            animation.opacity_basis_points.is_empty() && animation.scale_x_milli.is_empty(),
            "a translation measurement says nothing about opacity or scale, and must not write them"
        );
    }

    /// A project with no frame rate cannot be sampled, and says so.
    ///
    /// The alternative — assuming 30 fps — would produce keyframes at instants the
    /// sequence does not have, and the picture would drift against the timeline by
    /// a frame every second.
    #[test]
    fn a_sequence_with_no_frame_rate_is_refused_rather_than_guessed_at() {
        let directory = temporary("no-rate");
        let handle = host(directory.path());
        let identity = identity(&handle);
        let media = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../or_media/tests/fixtures/tiny_h264_aac.mp4");
        let (track_id, clip_id) = clip_on_a_video_track(&handle, &identity, &media, (1, 2));

        let view = track(&handle, &identity, &track_id, &clip_id);
        assert!(!view.succeeded, "a sequence with no rate cannot be sampled");
        assert_eq!(view.error_code, "NO_SEQUENCE_RATE");
        assert_eq!(view.keyframes, 0, "a refused walk writes nothing");
    }

    /// A text clip has no picture, and the refusal says which kind it is.
    ///
    /// A tracker that silently wrote a flat channel on a title would look like it
    /// had worked, and the operator would find out only when the title did not
    /// follow anything.
    #[test]
    fn a_text_clip_has_no_picture_to_follow() {
        let directory = temporary("text");
        let handle = host(directory.path());
        let identity = identity(&handle);
        let added = handle.add_timeline_track(
            identity.project_id.clone(),
            identity.project_instance_id.clone(),
            now(&handle),
            crate::api::views::TimelineTrackKindView::Text,
        );
        assert!(added.succeeded, "the text track must be added");
        let tracks = handle.list_timeline_tracks().expect("the track list");
        let track_id = tracks.items[0].track_id.clone();
        let inserted = handle.insert_timeline_text_clip(
            identity.project_id.clone(),
            identity.project_instance_id.clone(),
            now(&handle),
            track_id.clone(),
            crate::api::views::TimelineClipContentKindView::Text,
            0,
            1,
            2,
            1,
            "A title".to_owned(),
            crate::api::project::text_formatting_view(or_core::TextFormatting::default()),
        );
        assert!(
            inserted.succeeded,
            "the title must be inserted: {}",
            inserted.message
        );
        let clips = handle
            .list_timeline_clips(track_id.clone(), 0, 10)
            .expect("the clip page");
        let clip_id = clips.items[0].clip_id.clone();

        let view = handle.track_timeline_clip(
            identity.project_id.clone(),
            identity.project_instance_id.clone(),
            now(&handle),
            track_id,
            clip_id,
            false,
            1,
        );
        assert!(!view.succeeded, "a title has nothing to follow");
        assert_eq!(view.error_code, "NOT_A_MEDIA_CLIP");
    }
}

/// The sequence's frame rate, which is what the walk samples at.
#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
pub(crate) fn track_frame_rate_host(
    host: &or_ipc::SharedProjectHost,
) -> Result<or_core::RationalRate, ProjectBridgeError> {
    let described = host.describe().map_err(super::project::host_error)?;
    let result = super::project::query_host(
        host,
        or_core::QueryEnvelope::timeline_sequence_settings(
            described.summary.project_id,
            described.summary.project_instance_id,
        ),
    )?;
    let settings = result
        .timeline_sequence_settings
        .ok_or_else(super::project::unexpected_response_error)?;
    settings
        .sequence_frame_rate
        .ok_or_else(|| ProjectBridgeError {
            code: "NO_SEQUENCE_RATE".to_owned(),
            message: "This sequence has no frame rate to sample at.".to_owned(),
        })
}

/// Measures a clip's motion, and writes the stabilisation or follow as an edit.
///
/// The window and the page both run the one walk and leave the one command
/// behind, so a tracked clip is a project edit whichever surface asked for it.
#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn track_clip_host(
    host: &or_ipc::SharedProjectHost,
    project_id: &str,
    project_instance_id: &str,
    expected_revision: u64,
    track_id: &str,
    clip_id: &str,
    stabilise: bool,
    stride_frames: u32,
) -> Result<ProjectClipTrackingView, ProjectBridgeError> {
    let (project_id, project_instance_id, revision, clip) = super::project::find_visual_clip_host(
        host,
        project_id,
        project_instance_id,
        expected_revision,
        track_id,
        clip_id,
    )?;
    let target = track_target_host(host, &clip)?;
    let rate = track_frame_rate_host(host)?;
    let options = AnalysisOptions {
        stride_frames,
        frame_rate_numerator: rate.numerator(),
        frame_rate_denominator: rate.denominator(),
        ..AnalysisOptions::default()
    };
    let analysed = walk(&target, options, stabilise)?;
    let animation = transform_with_channels(
        target.base,
        &analysed.x_milli_canvas,
        &analysed.y_milli_canvas,
    );
    let ClipSettings::Visual(mut visual) = clip.settings.clone() else {
        return Err(unsupported_visual_settings());
    };
    visual.animation = animation;
    let result = super::project::dispatch_command_host(
        host,
        or_core::CommandEnvelope::update_timeline_clip(
            project_id,
            project_instance_id,
            revision,
            clip.clip_id,
            clip.timeline_duration,
            clip.content.clone(),
            ClipSettings::Visual(visual),
        ),
    );
    if !result.succeeded {
        return Err(ProjectBridgeError {
            code: result.error_code,
            message: result.message,
        });
    }
    Ok(ProjectClipTrackingView {
        succeeded: true,
        error_code: String::new(),
        message: String::new(),
        keyframes: count(analysed.x_milli_canvas.keyframes.len()),
        moved_pixels_x: analysed
            .measurements
            .last()
            .map_or(0.0, |measurement| measurement.dx_pixels),
        moved_pixels_y: analysed
            .measurements
            .last()
            .map_or(0.0, |measurement| measurement.dy_pixels),
        measured_frames: count(analysed.measurements.len()),
        source_width: analysed.source_width,
        source_height: analysed.source_height,
        working_factor: analysed.working_factor,
        gaps: count(analysed.gaps.len()),
        steady: stabilise,
    })
}
