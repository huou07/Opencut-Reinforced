//! Timeline clip settings: visual, audio, playback speed, reverse and freeze.

use super::project::*;
use or_core::{
    AudioSettings, BlendMode, ChromaKey, ClipContent, ClipSettings, CommandEnvelope,
    CompressorSettings, Corner, CornerPin, Crop, EchoSettings, EqSettings, Keyframe,
    KeyframeEasing, KeyframeTrack, Mask, MaskShape, Opacity, ProjectId, ProjectInstanceId,
    ProjectRevision, QueryEnvelope, RationalRate, RationalTime, TimelineClipState, TrackKind,
    Transform, VisualSettings,
};

impl ProjectHostHandle {
    pub fn get_timeline_clip_visual_settings(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        clip_id: String,
    ) -> Result<ProjectTimelineVisualSettingsView, ProjectBridgeError> {
        let (_, _, _, clip) = self.find_visual_clip(
            &project_id,
            &project_instance_id,
            expected_revision,
            &track_id,
            &clip_id,
        )?;
        let ClipSettings::Visual(settings) = clip.settings else {
            return Err(unsupported_visual_settings());
        };
        Ok(visual_settings_view(&settings))
    }

    pub fn update_timeline_clip_visual_settings(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        clip_id: String,
        settings: ProjectTimelineVisualSettingsView,
    ) -> ProjectActionResult {
        let (project_id, project_instance_id, revision, clip) = match self.find_visual_clip(
            &project_id,
            &project_instance_id,
            expected_revision,
            &track_id,
            &clip_id,
        ) {
            Ok(result) => result,
            Err(error) => return action_error(error),
        };
        let ClipSettings::Visual(mut visual) = clip.settings else {
            return action_error(unsupported_visual_settings());
        };
        let project_path = self.host.project_path();
        // The library is read through the same query the renderer uses, so the panel and
        // the picture cannot disagree about which names a project holds.
        let described = match self.host.describe() {
            Ok(described) => described,
            Err(error) => return action_error(host_error(error)),
        };
        let held: Vec<String> = match self.query(QueryEnvelope::project_shaders(
            described.summary.project_id,
            described.summary.project_instance_id,
        )) {
            Ok(result) => result
                .project_shaders
                .unwrap_or_default()
                .into_iter()
                .map(|shader| shader.name)
                .collect(),
            Err(error) => return action_error(error),
        };
        let held: Vec<&str> = held.iter().map(String::as_str).collect();
        if let Err(error) =
            apply_visual_settings(&mut visual, &settings, project_path.as_deref(), &held)
        {
            return action_error(error);
        }
        self.dispatch_command(CommandEnvelope::update_timeline_clip(
            project_id,
            project_instance_id,
            revision,
            clip.clip_id,
            clip.timeline_duration,
            clip.content,
            ClipSettings::Visual(visual),
        ))
    }

    pub fn get_timeline_clip_audio_settings(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        clip_id: String,
    ) -> Result<ProjectTimelineAudioSettingsView, ProjectBridgeError> {
        let (_, _, _, clip) = self.find_clip_with_audio(
            &project_id,
            &project_instance_id,
            expected_revision,
            &track_id,
            &clip_id,
        )?;
        let settings = match clip.settings {
            ClipSettings::Audio(settings) => settings,
            ClipSettings::Visual(settings) => settings.audio,
        };
        Ok(audio_settings_view(settings))
    }

    pub fn update_timeline_clip_audio_settings(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        clip_id: String,
        settings: ProjectTimelineAudioSettingsView,
    ) -> ProjectActionResult {
        let (project_id, project_instance_id, revision, clip) = match self.find_clip_with_audio(
            &project_id,
            &project_instance_id,
            expected_revision,
            &track_id,
            &clip_id,
        ) {
            Ok(result) => result,
            Err(error) => return action_error(error),
        };
        let fade_in = match time_from_view(settings.fade_in) {
            Ok(time) => time,
            Err(error) => return action_error(error),
        };
        let fade_out = match time_from_view(settings.fade_out) {
            Ok(time) => time,
            Err(error) => return action_error(error),
        };
        let existing_audio = match &clip.settings {
            ClipSettings::Audio(existing) => existing.clone(),
            ClipSettings::Visual(existing) => existing.audio.clone(),
        };
        let audio = AudioSettings {
            gain_millidecibels: settings.gain_millidecibels,
            pan_basis_points: settings.pan_basis_points,
            fade_in,
            fade_out,
            noise_reduction_decibels: settings.noise_reduction_decibels,
            ..audio_stages(&settings, existing_audio)
        };
        // A video clip keeps its audio settings beside its visual ones, so the
        // clip stays a single settings value and one command still means one
        // undo step.
        let updated = match clip.settings {
            ClipSettings::Audio(_) => ClipSettings::Audio(audio),
            ClipSettings::Visual(visual) => {
                ClipSettings::Visual(VisualSettings { audio, ..visual })
            }
        };
        self.dispatch_command(CommandEnvelope::update_timeline_clip(
            project_id,
            project_instance_id,
            revision,
            clip.clip_id,
            clip.timeline_duration,
            clip.content,
            updated,
        ))
    }

    pub fn update_timeline_clip_playback_rate(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        clip_id: String,
        rate: RationalRateView,
    ) -> ProjectActionResult {
        let (project_id, project_instance_id, revision, track_kind, clip) = match self
            .find_timeline_clip_state(
                &project_id,
                &project_instance_id,
                expected_revision,
                &track_id,
                &clip_id,
            ) {
            Ok(result) => result,
            Err(error) => return action_error(error),
        };
        if !matches!(track_kind, TrackKind::Video | TrackKind::Audio) {
            return action_error(ProjectBridgeError {
                code: "UNSUPPORTED_CLIP_CONTENT".to_owned(),
                message: "Playback speed is available for video and audio media clips.".to_owned(),
            });
        }
        let rate = match RationalRate::new(rate.numerator, rate.denominator) {
            Ok(rate) => rate,
            Err(error) => {
                return action_error(ProjectBridgeError {
                    code: "INVALID_PLAYBACK_RATE".to_owned(),
                    message: format!("The playback rate is invalid: {error}"),
                });
            }
        };
        let source_range = match &clip.content {
            ClipContent::Media { source_range, .. } => *source_range,
            ClipContent::Text { .. }
            | ClipContent::Caption { .. }
            | ClipContent::Compound { .. } => {
                return action_error(ProjectBridgeError {
                    code: "UNSUPPORTED_CLIP_CONTENT".to_owned(),
                    message: "Playback speed is available for video and audio media clips."
                        .to_owned(),
                });
            }
        };
        let timeline_duration = match RationalRate::new(rate.denominator(), rate.numerator())
            .and_then(|inverse_rate| inverse_rate.apply(source_range.duration()))
        {
            Ok(duration) => duration,
            Err(error) => {
                return action_error(ProjectBridgeError {
                    code: "INVALID_PLAYBACK_RATE".to_owned(),
                    message: format!("The playback rate cannot be represented exactly: {error}"),
                });
            }
        };
        let mut content = clip.content;
        if let ClipContent::Media { playback_rate, .. } = &mut content {
            *playback_rate = rate;
        }
        self.dispatch_command(CommandEnvelope::update_timeline_clip(
            project_id,
            project_instance_id,
            revision,
            clip.clip_id,
            timeline_duration,
            content,
            clip.settings,
        ))
    }

    /// Flip the direction a media clip plays without touching its duration.
    ///
    /// Reverse is not a rate: the clip still covers the same source span and the same
    /// timeline span, so only the direction changes and the caller keeps every other
    /// property of the clip.
    pub fn set_timeline_clip_reversed(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        clip_id: String,
        reversed: bool,
    ) -> ProjectActionResult {
        let (project_id, project_instance_id, revision, track_kind, clip) = match self
            .find_timeline_clip_state(
                &project_id,
                &project_instance_id,
                expected_revision,
                &track_id,
                &clip_id,
            ) {
            Ok(result) => result,
            Err(error) => return action_error(error),
        };
        if !matches!(track_kind, TrackKind::Video | TrackKind::Audio) {
            return action_error(ProjectBridgeError {
                code: "UNSUPPORTED_CLIP_CONTENT".to_owned(),
                message: "Reverse is available for video and audio media clips.".to_owned(),
            });
        }
        let mut content = clip.content;
        match &mut content {
            ClipContent::Media {
                reversed: current, ..
            } => *current = reversed,
            ClipContent::Text { .. }
            | ClipContent::Caption { .. }
            | ClipContent::Compound { .. } => {
                return action_error(ProjectBridgeError {
                    code: "UNSUPPORTED_CLIP_CONTENT".to_owned(),
                    message: "Reverse is available for video and audio media clips.".to_owned(),
                });
            }
        }
        self.dispatch_command(CommandEnvelope::update_timeline_clip(
            project_id,
            project_instance_id,
            revision,
            clip.clip_id,
            clip.timeline_duration,
            content,
            clip.settings,
        ))
    }

    /// Holds one frame for the clip's whole duration, or releases it.
    ///
    /// The source range is left untouched, so unfreezing restores the original
    /// footage instead of a shortened clip.
    pub fn set_timeline_clip_frozen(
        &self,
        project_id: String,
        project_instance_id: String,
        expected_revision: u64,
        track_id: String,
        clip_id: String,
        frozen: bool,
    ) -> ProjectActionResult {
        let (project_id, project_instance_id, revision, track_kind, clip) = match self
            .find_timeline_clip_state(
                &project_id,
                &project_instance_id,
                expected_revision,
                &track_id,
                &clip_id,
            ) {
            Ok(result) => result,
            Err(error) => return action_error(error),
        };
        if !matches!(track_kind, TrackKind::Video) {
            return action_error(ProjectBridgeError {
                code: "UNSUPPORTED_CLIP_CONTENT".to_owned(),
                message: "Freeze is available for video clips.".to_owned(),
            });
        }
        let mut content = clip.content;
        match &mut content {
            ClipContent::Media {
                frozen: current, ..
            } => *current = frozen,
            ClipContent::Text { .. }
            | ClipContent::Caption { .. }
            | ClipContent::Compound { .. } => {
                return action_error(ProjectBridgeError {
                    code: "UNSUPPORTED_CLIP_CONTENT".to_owned(),
                    message: "Freeze is available for video clips.".to_owned(),
                });
            }
        }
        self.dispatch_command(CommandEnvelope::update_timeline_clip(
            project_id,
            project_instance_id,
            revision,
            clip.clip_id,
            clip.timeline_duration,
            content,
            clip.settings,
        ))
    }

    pub(crate) fn find_visual_clip(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        track_id: &str,
        clip_id: &str,
    ) -> Result<
        (
            ProjectId,
            ProjectInstanceId,
            ProjectRevision,
            TimelineClipState,
        ),
        ProjectBridgeError,
    > {
        super::project::find_visual_clip_host(
            &self.host.shared_handle(),
            project_id,
            project_instance_id,
            expected_revision,
            track_id,
            clip_id,
        )
    }

    fn find_clip_with_audio(
        &self,
        project_id: &str,
        project_instance_id: &str,
        expected_revision: u64,
        track_id: &str,
        clip_id: &str,
    ) -> Result<
        (
            ProjectId,
            ProjectInstanceId,
            ProjectRevision,
            TimelineClipState,
        ),
        ProjectBridgeError,
    > {
        let (project_id, project_instance_id, revision, track_kind, clip) = self
            .find_timeline_clip_state(
                project_id,
                project_instance_id,
                expected_revision,
                track_id,
                clip_id,
            )?;
        if track_kind != TrackKind::Audio && track_kind != TrackKind::Video {
            return Err(unsupported_audio_settings());
        }
        Ok((project_id, project_instance_id, revision, clip))
    }
}

/// The clip's DSP stages, kept when the caller did not ask to change them.
///
/// A command that moves a fader must not reset a band or a ratio, and a command
/// that clears a stage must be able to say so: `update_eq` with `eq_present`
/// false means "remove the EQ", while `update_eq` false means "leave whatever is
/// there". The distinction is the difference between a mixing console and a
/// settings dialog that overwrites.
fn audio_stages(
    view: &crate::api::views::ProjectTimelineAudioSettingsView,
    existing: AudioSettings,
) -> AudioSettings {
    let eq = if view.update_eq {
        let candidate = EqSettings {
            low_frequency_hz: view.eq_low_frequency_hz,
            low_gain_millidecibels: view.eq_low_gain_millidecibels,
            mid_frequency_hz: view.eq_mid_frequency_hz,
            mid_gain_millidecibels: view.eq_mid_gain_millidecibels,
            mid_q_hundredths: view.eq_mid_q_hundredths,
            high_frequency_hz: view.eq_high_frequency_hz,
            high_gain_millidecibels: view.eq_high_gain_millidecibels,
        };
        // A flat EQ is no EQ: storing one would make the project carry a stage
        // that costs samples and changes nothing.
        (view.eq_present && !candidate.is_flat()).then_some(candidate)
    } else {
        existing.eq
    };
    let compressor = if view.update_compressor {
        view.compressor_present.then_some(CompressorSettings {
            threshold_millidecibels: view.compressor_threshold_millidecibels,
            ratio_hundredths: view.compressor_ratio_hundredths,
            attack_milliseconds: view.compressor_attack_milliseconds,
            release_milliseconds: view.compressor_release_milliseconds,
            makeup_gain_millidecibels: view.compressor_makeup_millidecibels,
        })
    } else {
        existing.compressor
    };
    let echo = if view.update_echo {
        // An echo that mixes nothing is no echo: storing one would make every clip
        // pay for a 192 000-frame buffer to add silence.
        (view.echo_present && view.echo_mix_hundredths != 0).then_some(EchoSettings {
            delay_milliseconds: view.echo_delay_milliseconds,
            feedback_hundredths: view.echo_feedback_hundredths,
            mix_hundredths: view.echo_mix_hundredths,
            damping_hz: view.echo_damping_hz,
        })
    } else {
        existing.echo
    };
    let gain_automation = if view.update_gain_curve {
        parse_automation_text(&view.gain_curve, view.gain_curve_present)
    } else {
        existing.gain_automation
    };
    let pan_automation = if view.update_pan_curve {
        parse_automation_text(&view.pan_curve, view.pan_curve_present)
    } else {
        existing.pan_automation
    };
    let voice_enhance = if view.update_voice_enhance {
        // Engaged but doing nothing is no enhancement: storing one would make a
        // clip pay for four notches and two detectors that change no sample.
        let candidate = or_core::VoiceEnhanceSettings {
            hum_hz: view.hum_hz,
            de_ess_hundredths: view.de_ess_hundredths,
            de_reverb_hundredths: view.de_reverb_hundredths,
        };
        (view.voice_enhance_present && !candidate.is_none()).then_some(candidate)
    } else {
        existing.voice_enhance
    };
    let reverb = if view.update_reverb {
        // A mix of zero is no room: storing one would make a clip pay for twelve
        // delay lines that add silence.
        let candidate = or_core::ReverbSettings {
            decay_milliseconds: view.reverb_decay_milliseconds,
            mix_hundredths: view.reverb_mix_hundredths,
            size_hundredths: view.reverb_size_hundredths,
            damping_hundredths: view.reverb_damping_hundredths,
        };
        (view.reverb_present && !candidate.is_silent()).then_some(candidate)
    } else {
        existing.reverb
    };
    let chorus = if view.update_chorus {
        let candidate = or_core::ChorusSettings {
            rate_millihertz: view.chorus_rate_millihertz,
            depth_hundredths_ms: view.chorus_depth_hundredths_ms,
            mix_hundredths: view.chorus_mix_hundredths,
            voices: view.chorus_voices,
        };
        (view.chorus_present && !candidate.is_silent()).then_some(candidate)
    } else {
        existing.chorus
    };
    let pitch = if view.update_pitch {
        // A shift of nothing is no stage: storing one would make a clip run two
        // read heads that pass the signal through unchanged.
        let candidate = or_core::PitchShiftSettings {
            semitones_hundredths: view.pitch_semitones_hundredths,
            mix_hundredths: view.pitch_mix_hundredths,
            preserve_formants: view.pitch_preserve_formants,
        };
        (view.pitch_present && !candidate.is_silent()).then_some(candidate)
    } else {
        existing.pitch
    };
    AudioSettings {
        eq,
        compressor,
        echo,
        gain_automation,
        pan_automation,
        voice_enhance,
        reverb,
        chorus,
        pitch,
        ..existing
    }
}

/// Parses `seconds:value` pairs, or `None` when the caller says there is no curve.
///
/// A malformed curve becomes `None` rather than an error here because this
/// function's caller has already validated the text through the same parse on the
/// way in: the panel sends back what it read. A value that fails to parse is
/// therefore a curve this bridge could never have produced, and storing no curve
/// is the honest answer — the alternative is a clip that silently holds a curve
/// nobody wrote.
fn parse_automation_text(text: &str, present: bool) -> Option<KeyframeTrack> {
    if !present {
        return None;
    }
    let mut keyframes = Vec::new();
    for pair in text.split(',') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let (at, value) = pair.split_once(':')?;
        let seconds: f64 = at.trim().parse().ok()?;
        if !seconds.is_finite() || seconds < 0.0 {
            return None;
        }
        let numerator = (seconds * 1_000_000.0).round() as i64;
        let at = RationalTime::new(numerator, 1_000_000).ok()?;
        let value: i32 = value.trim().parse().ok()?;
        keyframes.push(Keyframe {
            at,
            value,
            easing: KeyframeEasing::default(),
        });
    }
    if keyframes.is_empty() {
        return None;
    }
    keyframes.sort_by_key(|keyframe| keyframe.at);
    if keyframes.windows(2).any(|pair| pair[0].at == pair[1].at) {
        return None;
    }
    Some(KeyframeTrack { keyframes })
}

/// Applies a settings view to a clip's visual settings.
///
/// Every write is guarded by the flag that names it. The guard is the whole
/// point: the view carries a value for every field the compositor has, and a
/// caller that only moves the picture fills the rest with defaults. Writing them
/// unconditionally is what made a drag clear a mask, a blend mode, a chroma key
/// and every extended grade — the values arrived as defaults and were stored as
/// if the caller had chosen them.
///
/// `project_path` is the file the project lives in, needed only to resolve a
/// lookup table by name; `None` means this project has no folder to read one
/// from, which is an error only when the view asks for a table.
fn apply_visual_settings(
    visual: &mut VisualSettings,
    settings: &ProjectTimelineVisualSettingsView,
    project_path: Option<&std::path::Path>,
    held_shaders: &[&str],
) -> Result<(), ProjectBridgeError> {
    visual.transform = Transform {
        x_milli_canvas: settings.x_milli_canvas,
        y_milli_canvas: settings.y_milli_canvas,
        scale_x_milli: settings.scale_x_milli,
        scale_y_milli: settings.scale_y_milli,
        rotation_milli_degrees: settings.rotation_milli_degrees,
        anchor_x_basis_points: settings.anchor_x_basis_points,
        anchor_y_basis_points: settings.anchor_y_basis_points,
    };
    visual.crop = Crop {
        left_basis_points: settings.crop_left_basis_points,
        top_basis_points: settings.crop_top_basis_points,
        right_basis_points: settings.crop_right_basis_points,
        bottom_basis_points: settings.crop_bottom_basis_points,
    };
    visual.opacity = Opacity {
        basis_points: settings.opacity_basis_points,
    };
    if settings.update_adjustment {
        visual.adjustment = settings.adjustment;
    }
    if settings.update_blend {
        visual.blend = match BlendMode::from_shader_code(settings.blend_kind) {
            Some(mode) => mode,
            None => {
                return Err(ProjectBridgeError {
                    code: "INVALID_BLEND_MODE".to_owned(),
                    message: format!(
                        "unknown blend mode code {}: expected 0..={}",
                        settings.blend_kind,
                        BlendMode::ALL.len() - 1
                    ),
                });
            }
        };
    }
    if settings.update_mask {
        visual.mask = match settings.mask_shape_kind {
            0 => None,
            1 | 2 => {
                let shape = if settings.mask_shape_kind == 2 {
                    MaskShape::Ellipse
                } else {
                    MaskShape::Rectangle
                };
                Some(Mask {
                    shape,
                    centre_x_basis_points: settings.mask_centre_x_basis_points,
                    centre_y_basis_points: settings.mask_centre_y_basis_points,
                    width_basis_points: settings.mask_width_basis_points,
                    height_basis_points: settings.mask_height_basis_points,
                    rotation_milli_degrees: settings.mask_rotation_milli_degrees,
                    feather_basis_points: settings.mask_feather_basis_points,
                    inverted: settings.mask_inverted,
                })
            }
            other => {
                return Err(ProjectBridgeError {
                    code: "INVALID_MASK_SHAPE".to_owned(),
                    message: format!("unknown mask shape code {other}: expected 0 (none), 1 or 2"),
                });
            }
        };
    }
    if settings.update_curves {
        // Each curve is parsed on its own so a typo names the channel that
        // carries it, and an all-identity set is stored as absent so a
        // project that never graded pays nothing.
        let mut curves = or_core::ToneCurves::default();
        for (text, channel) in [
            (&settings.curve_master, 0u8),
            (&settings.curve_red, 1u8),
            (&settings.curve_green, 2u8),
            (&settings.curve_blue, 3u8),
        ] {
            if text.trim().is_empty() {
                continue;
            }
            let points = match crate::api::project::parse_curve_text(text) {
                Ok(points) => points,
                Err(message) => {
                    return Err(ProjectBridgeError {
                        code: "INVALID_CURVE".to_owned(),
                        message,
                    });
                }
            };
            let curve = match or_core::ToneCurve::new(points) {
                Ok(curve) => curve,
                Err(error) => {
                    return Err(ProjectBridgeError {
                        code: error.code().to_owned(),
                        message: error.message().to_owned(),
                    });
                }
            };
            match channel {
                0 => curves.master = curve,
                1 => curves.red = curve,
                2 => curves.green = curve,
                _ => curves.blue = curve,
            }
        }
        visual.curves = (!curves.is_identity()).then_some(curves);
    }
    if settings.update_wheels {
        // The three wheels travel as nine plain numbers rather than as a
        // nested view, because a wheel is two axes and a slider and the
        // caller already numbers its fields that way; a nested type would add
        // a layer to the bindings for no reader's benefit.
        let wheels = or_core::ColourWheels {
            shadows: or_core::ColourWheel {
                blue_amber: settings.wheel_shadows_blue_amber,
                green_magenta: settings.wheel_shadows_green_magenta,
                luma_codes: settings.wheel_shadows_luma_codes,
            },
            midtones: or_core::ColourWheel {
                blue_amber: settings.wheel_midtones_blue_amber,
                green_magenta: settings.wheel_midtones_green_magenta,
                luma_codes: settings.wheel_midtones_luma_codes,
            },
            highlights: or_core::ColourWheel {
                blue_amber: settings.wheel_highlights_blue_amber,
                green_magenta: settings.wheel_highlights_green_magenta,
                luma_codes: settings.wheel_highlights_luma_codes,
            },
        };
        if let Err(error) = wheels.validate() {
            return Err(ProjectBridgeError {
                code: error.code().to_owned(),
                message: error.message().to_owned(),
            });
        }
        visual.wheels = (!wheels.is_neutral()).then_some(wheels);
    }
    if settings.update_lut {
        // A table is stored beside the project and referenced by name, so a
        // reference to a name the folder does not hold would render ungraded
        // while the panel showed a name — refused here, where the message can
        // say where to put the file.
        let name = settings.lut_name.trim();
        if name.is_empty() || name == "none" {
            visual.lut = None;
        } else {
            let library = match project_path {
                Some(path) => or_core::LutLibrary::beside_project(path),
                None => {
                    return Err(ProjectBridgeError {
                        code: "LUT_STORAGE".to_owned(),
                        message:
                            "this project has no file on disk, so it has no lut folder to read"
                                .to_owned(),
                    });
                }
            };
            if let Err(error) = library.load(name) {
                return Err(ProjectBridgeError {
                    code: error.code().to_owned(),
                    message: error.message(),
                });
            }
            let reference = or_core::LutReference {
                name: name.to_owned(),
                amount_basis_points: settings.lut_amount_basis_points,
            };
            if !reference.is_valid() {
                return Err(ProjectBridgeError {
                    code: "INVALID_LUT".to_owned(),
                    message: "the table intensity must be between 0 and 100%".to_owned(),
                });
            }
            visual.lut = Some(reference);
        }
    }
    if settings.update_shader {
        // A shader is held by the PROJECT, so a name is checked against the document
        // rather than a folder: storing a name the project does not hold would show a
        // look in the panel that draws nothing.
        let name = settings.shader_name.trim();
        if name.is_empty() || name == "none" {
            visual.shader = None;
        } else {
            if !held_shaders.contains(&name) {
                return Err(ProjectBridgeError {
                    code: "SHADER_NOT_FOUND".to_owned(),
                    message: format!("this project holds no shader named \"{name}\""),
                });
            }
            let reference = or_core::ShaderReference {
                name: name.to_owned(),
                amount_basis_points: settings.shader_amount_basis_points,
                parameters: settings.shader_parameters_milli.clone(),
            };
            if !reference.is_valid() {
                return Err(ProjectBridgeError {
                    code: "INVALID_SHADER_REFERENCE".to_owned(),
                    message: "a shader's intensity must be between 0 and 100% and its values must be within the range a shader can read".to_owned(),
                });
            }
            visual.shader = Some(reference);
        }
    }
    if settings.update_chroma_key {
        // An inert key (no similarity, no smoothness) is the user asking for
        // none, which is what clearing it means.
        let key = ChromaKey {
            red: settings.key_red,
            green: settings.key_green,
            blue: settings.key_blue,
            similarity_basis_points: settings.key_similarity_basis_points,
            smoothness_basis_points: settings.key_smoothness_basis_points,
            spill_basis_points: settings.key_spill_basis_points,
        };
        visual.chroma_key = (settings.chroma_key_present && !key.removes_nothing()).then_some(key);
    }
    if settings.update_background_removal {
        if settings.background_removal_present {
            let removal = or_core::BackgroundRemoval {
                model_id: settings.background_removal_model.trim().to_owned(),
                edge_shift_basis_points: settings.background_removal_edge_shift_basis_points,
                feather_basis_points: settings.background_removal_feather_basis_points,
            };
            if !removal.is_valid() {
                return Err(ProjectBridgeError {
                    code: "INVALID_BACKGROUND_REMOVAL".to_owned(),
                    message: "background removal needs the u2netp or isnet-general model, edge shift within -5000..5000 and feather within 0..10000".to_owned(),
                });
            }
            visual.background_removal = Some(removal);
        } else {
            visual.background_removal = None;
        }
    }
    if settings.update_corner_pin {
        // An identity pin is the user asking for none, which is what clearing it
        // means. It is stored as absent so the file does not carry eight numbers
        // that say "the frame as shot" in a long form.
        let pin = CornerPin {
            top_left: Corner::new(
                settings.corner_pin_top_left_x_basis_points,
                settings.corner_pin_top_left_y_basis_points,
            ),
            top_right: Corner::new(
                settings.corner_pin_top_right_x_basis_points,
                settings.corner_pin_top_right_y_basis_points,
            ),
            bottom_right: Corner::new(
                settings.corner_pin_bottom_right_x_basis_points,
                settings.corner_pin_bottom_right_y_basis_points,
            ),
            bottom_left: Corner::new(
                settings.corner_pin_bottom_left_x_basis_points,
                settings.corner_pin_bottom_left_y_basis_points,
            ),
        };
        // Refused rather than stored: a quad whose corners cross or fall on one
        // line has no transform, and the validator would reject the whole
        // project file on the next load. The caller typed the corners, so the
        // caller is told.
        if settings.corner_pin_present && !pin.is_valid() {
            return Err(ProjectBridgeError {
                code: "INVALID_CORNER_PIN".to_owned(),
                message: "the four corners must form a convex quad inside ten layer widths"
                    .to_owned(),
            });
        }
        // An adjustment layer draws no source of its own: it grades what is
        // already in the frame, and its quad is the whole frame. A pin there
        // would warp a rectangle that carries no picture, so it is refused
        // rather than stored and quietly ignored by the compositor.
        if settings.corner_pin_present && !pin.is_identity() && visual.adjustment {
            return Err(ProjectBridgeError {
                code: "INVALID_CORNER_PIN".to_owned(),
                message: "an adjustment layer has no picture to warp".to_owned(),
            });
        }
        visual.corner_pin = (settings.corner_pin_present && !pin.is_identity()).then_some(pin);
    }
    visual.effects = match crate::api::project::stack_from_view(settings) {
        Some(stack) => stack,
        None => effects_from_view(&visual.effects, settings),
    };
    if settings.update_effect_bypass {
        // The mask is written whole and then trimmed to the stack that
        // actually survived this update: a bypass bit past the end would
        // apply to whatever effect lands in that slot next.
        let mask = settings.effect_bypassed_mask >> visual.effects.len();
        if mask != 0 {
            return Err(ProjectBridgeError {
                code: "INVALID_EFFECT_BYPASS".to_owned(),
                message: "The effect bypass names an effect this clip does not carry.".to_owned(),
            });
        }
        visual.bypassed = settings.effect_bypassed_mask;
    }
    if settings.update_transition_in {
        visual.transition_in = transition_from_view(
            settings.transition_in_kind,
            settings.transition_in_duration,
            settings.transition_in_easing,
        )?;
    }
    if settings.update_transition_out {
        visual.transition_out = transition_from_view(
            settings.transition_out_kind,
            settings.transition_out_duration,
            settings.transition_out_easing,
        )?;
    }
    // One command carries both halves of a video clip's settings, so a
    // change that touches picture and sound is still one undo step. A view
    // without audio leaves the clip's sound untouched.
    if let Some(audio) = settings.audio.as_ref() {
        let fade_in = time_from_view(audio.fade_in)?;
        let fade_out = time_from_view(audio.fade_out)?;
        visual.audio = AudioSettings {
            gain_millidecibels: audio.gain_millidecibels,
            pan_basis_points: audio.pan_basis_points,
            fade_in,
            fade_out,
            noise_reduction_decibels: audio.noise_reduction_decibels,
            ..audio_stages(audio, visual.audio.clone())
        };
    }
    Ok(())
}

#[cfg(test)]
mod pitch_stage_tests {
    use super::audio_stages;
    use crate::api::views::ProjectTimelineAudioSettingsView;
    use or_core::{AudioSettings, PitchShiftSettings};

    /// A view that changes nothing but the fields a lane names.
    ///
    /// Built from the SAME struct the bridge hands the writer, so a field added to
    /// the view without a lane here is a compile error rather than a silent default.
    fn view() -> ProjectTimelineAudioSettingsView {
        let settings = AudioSettings::DEFAULT;
        ProjectTimelineAudioSettingsView {
            gain_millidecibels: settings.gain_millidecibels,
            pan_basis_points: settings.pan_basis_points,
            fade_in: crate::api::views::RationalTimeView {
                numerator: settings.fade_in.numerator(),
                denominator: settings.fade_in.denominator(),
            },
            fade_out: crate::api::views::RationalTimeView {
                numerator: settings.fade_out.numerator(),
                denominator: settings.fade_out.denominator(),
            },
            noise_reduction_decibels: settings.noise_reduction_decibels,
            eq_present: false,
            eq_low_frequency_hz: 0,
            eq_low_gain_millidecibels: 0,
            eq_mid_frequency_hz: 0,
            eq_mid_gain_millidecibels: 0,
            eq_mid_q_hundredths: 0,
            eq_high_frequency_hz: 0,
            eq_high_gain_millidecibels: 0,
            update_eq: false,
            compressor_present: false,
            compressor_threshold_millidecibels: 0,
            compressor_ratio_hundredths: 0,
            compressor_attack_milliseconds: 0,
            compressor_release_milliseconds: 0,
            compressor_makeup_millidecibels: 0,
            update_compressor: false,
            echo_present: false,
            echo_delay_milliseconds: 0,
            echo_feedback_hundredths: 0,
            echo_mix_hundredths: 0,
            echo_damping_hz: 0,
            update_echo: false,
            gain_curve: String::new(),
            gain_curve_present: false,
            update_gain_curve: false,
            pan_curve: String::new(),
            pan_curve_present: false,
            update_pan_curve: false,
            voice_enhance_present: false,
            hum_hz: 0,
            de_ess_hundredths: 0,
            de_reverb_hundredths: 0,
            update_voice_enhance: false,
            reverb_present: false,
            reverb_decay_milliseconds: 0,
            reverb_mix_hundredths: 0,
            reverb_size_hundredths: 0,
            reverb_damping_hundredths: 0,
            update_reverb: false,
            chorus_present: false,
            chorus_rate_millihertz: 0,
            chorus_depth_hundredths_ms: 0,
            chorus_mix_hundredths: 0,
            chorus_voices: 0,
            update_chorus: false,
            pitch_present: false,
            pitch_semitones_hundredths: 0,
            pitch_mix_hundredths: 0,
            pitch_preserve_formants: false,
            update_pitch: false,
        }
    }

    /// A view that asks for a shift writes it, and one that says nothing keeps it.
    #[test]
    fn a_shift_is_written_when_asked_for_and_kept_when_it_is_not_mentioned() {
        let mut asked = view();
        asked.update_pitch = true;
        asked.pitch_present = true;
        asked.pitch_semitones_hundredths = -700;
        asked.pitch_mix_hundredths = 9_000;
        let written = audio_stages(&asked, AudioSettings::DEFAULT);
        assert_eq!(
            written.pitch,
            Some(PitchShiftSettings {
                semitones_hundredths: -700,
                mix_hundredths: 9_000,
                preserve_formants: false,
            }),
            "an asked-for shift must land in the settings"
        );

        // A view that names other stages must not clear the shift it did not mention.
        let mut other = view();
        other.update_reverb = true;
        other.reverb_present = true;
        other.reverb_mix_hundredths = 3_000;
        let kept = audio_stages(&other, written);
        assert_eq!(
            kept.pitch.map(|pitch| pitch.semitones_hundredths),
            Some(-700),
            "a reverb write must not reset the clip's pitch"
        );
    }

    /// The correction travels with the shift, and a write that ignores it keeps it.
    ///
    /// The flag is a field of the SHIFT, not a separate stage: a person who asked
    /// for their voice to be kept while transposing meant it about that
    /// transposition, and a later write that moved the semitones must not silently
    /// drop the correction — nor silently add one.
    #[test]
    fn a_correction_travels_with_the_shift_it_was_asked_for() {
        let mut asked = view();
        asked.update_pitch = true;
        asked.pitch_present = true;
        asked.pitch_semitones_hundredths = 1_200;
        asked.pitch_mix_hundredths = 10_000;
        asked.pitch_preserve_formants = true;
        let written = audio_stages(&asked, AudioSettings::DEFAULT);
        assert_eq!(
            written.pitch.map(|pitch| pitch.preserve_formants),
            Some(true),
            "the correction the view asked for must reach the settings"
        );

        // A write that names the shift again says the whole of it, exactly as it does
        // for the semitones and the mix.
        let mut off = view();
        off.update_pitch = true;
        off.pitch_present = true;
        off.pitch_semitones_hundredths = 1_200;
        off.pitch_mix_hundredths = 10_000;
        off.pitch_preserve_formants = false;
        assert_eq!(
            audio_stages(&off, written.clone())
                .pitch
                .map(|pitch| pitch.preserve_formants),
            Some(false),
            "switching the correction off must write an uncorrected shift, not keep the old one"
        );

        // And a write about ANOTHER stage keeps both halves.
        let mut other = view();
        other.update_chorus = true;
        other.chorus_present = true;
        other.chorus_mix_hundredths = 3_000;
        other.chorus_voices = 2;
        assert_eq!(
            audio_stages(&other, written)
                .pitch
                .map(|pitch| pitch.preserve_formants),
            Some(true),
            "a chorus write must not reset the correction"
        );
    }

    /// Asking for a shift and naming none removes the stage.
    ///
    /// `update_pitch` with `pitch_present` false is "remove it", and a shift of zero
    /// semitones is the same thing: neither should store two read heads that do
    /// nothing.
    #[test]
    fn clearing_removes_the_stage_and_a_zero_shift_is_not_stored() {
        let existing = AudioSettings {
            pitch: Some(PitchShiftSettings {
                semitones_hundredths: 500,
                mix_hundredths: 10_000,
                preserve_formants: false,
            }),
            ..AudioSettings::DEFAULT
        };
        let mut clearing = view();
        clearing.update_pitch = true;
        clearing.pitch_present = false;
        assert_eq!(
            audio_stages(&clearing, existing.clone()).pitch,
            None,
            "clearing must remove the stage"
        );

        let mut zero = view();
        zero.update_pitch = true;
        zero.pitch_present = true;
        zero.pitch_semitones_hundredths = 0;
        zero.pitch_mix_hundredths = 10_000;
        assert_eq!(
            audio_stages(&zero, existing).pitch,
            None,
            "a shift of nothing must store no stage"
        );
    }
}

#[cfg(test)]
mod visual_write_tests {
    use super::apply_visual_settings;
    use crate::api::project::visual_settings_view;
    use or_core::{BlendMode, ChromaKey, EffectReference, Mask, MaskShape, VisualSettings};

    /// A view that states every field a caller might send, as a caller that
    /// rebuilds the value by hand does: the transform it wants, and the default
    /// in every other slot.
    fn view_of(visual: &VisualSettings) -> crate::api::views::ProjectTimelineVisualSettingsView {
        visual_settings_view(visual)
    }

    /// A shader reference is written only when the caller asks for it, and only
    /// against a name the project actually holds.
    ///
    /// Two claims in one lane because they are the two halves of the same mistake:
    /// writing the reference when nothing asked would blank a look on every drag, and
    /// storing a name the project lacks would show a look in the panel that draws
    /// nothing at all.
    #[test]
    fn a_shader_reference_is_written_only_when_asked_and_only_if_held() {
        let mut visual = graded();
        // The view is READ here, never changed: a `mut` binding would suggest the
        // assertion below could be about something this lane wrote.
        let view = view_of(&visual);
        assert_eq!(view.shader_name, "", "an unshaded layer names nothing");
        assert!(!view.update_shader, "and an update does not write one");

        // An update that does not mention the shader keeps what is there.
        visual.shader = Some(or_core::ShaderReference {
            name: "Warm fade".to_owned(),
            amount_basis_points: 4_000,
            parameters: vec![500],
        });
        let untouched = view_of(&visual);
        let mut kept = visual.clone();
        apply_visual_settings(&mut kept, &untouched, None, &["Warm fade"])
            .expect("an update that ignores the shader is valid");
        assert_eq!(
            kept.shader.as_ref().map(|shader| shader.name.as_str()),
            Some("Warm fade"),
            "a drag that never mentioned the shader must not clear it"
        );

        // Asking for a name the project does not hold is refused.
        let mut unheld = view_of(&visual);
        unheld.update_shader = true;
        unheld.shader_name = "Nowhere".to_owned();
        let error = apply_visual_settings(&mut kept, &unheld, None, &["Warm fade"])
            .expect_err("the project holds no such shader");
        assert_eq!(error.code, "SHADER_NOT_FOUND");
        assert_eq!(
            kept.shader.as_ref().map(|shader| shader.name.as_str()),
            Some("Warm fade"),
            "nothing was stored"
        );

        // Asking for one it does hold writes the whole reference.
        let mut held = view_of(&visual);
        held.update_shader = true;
        held.shader_name = "Warm fade".to_owned();
        held.shader_amount_basis_points = 8_000;
        held.shader_parameters_milli = vec![250, -1_500];
        apply_visual_settings(&mut kept, &held, None, &["Warm fade"]).expect("a held shader");
        let reference = kept.shader.as_ref().expect("the reference is stored");
        assert_eq!(reference.name, "Warm fade");
        assert_eq!(reference.amount_basis_points, 8_000);
        assert_eq!(reference.parameters, vec![250, -1_500]);

        // "none" clears it, which is what the panel's None row means.
        let mut cleared = view_of(&kept);
        cleared.update_shader = true;
        cleared.shader_name = "none".to_owned();
        apply_visual_settings(&mut kept, &cleared, None, &["Warm fade"])
            .expect("clearing is valid");
        assert_eq!(kept.shader, None);
    }

    /// The settings a person built up: a mask, a key colour, a blend mode and a
    /// grade, none of which a move gesture mentions.
    fn graded() -> VisualSettings {
        VisualSettings {
            blend: BlendMode::Screen,
            mask: Some(Mask {
                shape: MaskShape::Ellipse,
                centre_x_basis_points: 3_000,
                centre_y_basis_points: 7_000,
                width_basis_points: 4_000,
                height_basis_points: 2_500,
                rotation_milli_degrees: 15_000,
                feather_basis_points: 800,
                inverted: true,
            }),
            chroma_key: Some(ChromaKey {
                red: 12,
                green: 200,
                blue: 30,
                similarity_basis_points: 2_500,
                smoothness_basis_points: 900,
                spill_basis_points: 4_000,
            }),
            corner_pin: Some(tilted()),
            ..VisualSettings::default()
        }
    }

    /// A pin that is not the identity: the top edge pulled in, so the layer sits
    /// on a plane that leans away from the camera.
    fn tilted() -> or_core::CornerPin {
        or_core::CornerPin {
            top_left: or_core::Corner::new(1_500, 1_200),
            top_right: or_core::Corner::new(8_500, 1_200),
            ..or_core::CornerPin::IDENTITY
        }
    }

    /// Moving the picture must not touch anything the caller did not state.
    ///
    /// This is the defect measured on 2026-11-21: the viewer wrote
    /// `update_blend`, `update_mask` and `update_chroma_key` as `true` and filled
    /// the fields with the defaults of a hand-written copy, so dragging a clip
    /// cleared its mask, reset its blend mode to Normal and its key colour to
    /// green. The values were never wrong on the wire — they were values the
    /// caller never chose, written because the flag that says "I did not mention
    /// this" was hardcoded to "write it".
    #[test]
    fn a_transform_only_update_keeps_the_mask_the_blend_and_the_key() {
        let original = graded();
        let mut visual = original.clone();
        let mut view = view_of(&original);
        // Exactly what a move gesture sends: a new position, no flags.
        view.x_milli_canvas = 250;
        view.update_blend = false;
        view.update_mask = false;
        view.update_chroma_key = false;
        view.update_corner_pin = false;
        // The defaults a hand-written copy would carry.
        view.blend_kind = 0;
        view.mask_shape_kind = 0;
        view.chroma_key_present = false;
        view.corner_pin_present = false;

        apply_visual_settings(&mut visual, &view, None, &[]).expect("a transform is always valid");

        assert_eq!(visual.transform.x_milli_canvas, 250, "the move lands");
        assert_eq!(visual.blend, BlendMode::Screen, "the blend mode survives");
        assert_eq!(visual.mask, original.mask, "the mask survives");
        assert_eq!(visual.chroma_key, original.chroma_key, "the key survives");
        assert_eq!(visual.corner_pin, original.corner_pin, "the pin survives");
    }

    /// The other half: when the caller does say what it wants, all three land.
    #[test]
    fn a_stated_mask_a_blend_and_a_key_are_written() {
        let mut visual = VisualSettings::default();
        let mut view = view_of(&graded());
        view.update_blend = true;
        view.update_mask = true;
        view.update_chroma_key = true;
        view.blend_kind = 2;

        apply_visual_settings(&mut visual, &view, None, &[]).expect("a stated value is valid");

        assert_eq!(visual.blend, BlendMode::Screen);
        assert_eq!(visual.mask, graded().mask);
        assert_eq!(visual.chroma_key, graded().chroma_key);
    }

    /// A pin survives the round trip through the view the panel reads, down to
    /// the basis point.
    #[test]
    fn a_pin_makes_the_round_trip_through_the_view_the_panel_reads() {
        let original = graded();
        let mut visual = VisualSettings::default();
        let mut view = view_of(&original);
        view.update_corner_pin = true;

        apply_visual_settings(&mut visual, &view, None, &[]).expect("the corners form a quad");

        assert_eq!(visual.corner_pin, original.corner_pin);
        assert_eq!(
            visual.corner_pin.map(|pin| pin.homography()),
            Some(tilted().homography()),
        );
    }

    /// A pin the compositor cannot solve is refused at the door rather than
    /// stored and rejected on the next load, when the caller is long gone.
    #[test]
    fn a_folded_pin_is_refused_when_it_is_written() {
        let mut visual = VisualSettings::default();
        let mut view = view_of(&VisualSettings::default());
        view.update_corner_pin = true;
        view.corner_pin_present = true;
        // The top edge is pushed below the bottom edge: a bowtie, not a quad.
        view.corner_pin_top_left_y_basis_points = 12_000;
        view.corner_pin_top_right_y_basis_points = 12_000;

        let error = apply_visual_settings(&mut visual, &view, None, &[])
            .expect_err("a bowtie has no transform");

        assert_eq!(error.code, "INVALID_CORNER_PIN");
        assert_eq!(visual.corner_pin, None, "nothing was stored");
    }

    /// An identity pin is the user asking for none, so the file does not carry
    /// eight numbers that say "the frame as shot".
    #[test]
    fn a_pin_that_lands_on_the_frame_is_stored_as_no_pin() {
        let mut visual = graded();
        let mut view = view_of(&visual);
        view.update_corner_pin = true;
        view.corner_pin_present = true;
        view.corner_pin_top_left_x_basis_points = 0;
        view.corner_pin_top_left_y_basis_points = 0;
        view.corner_pin_top_right_x_basis_points = 10_000;
        view.corner_pin_top_right_y_basis_points = 0;
        view.corner_pin_bottom_right_x_basis_points = 10_000;
        view.corner_pin_bottom_right_y_basis_points = 10_000;
        view.corner_pin_bottom_left_x_basis_points = 0;
        view.corner_pin_bottom_left_y_basis_points = 10_000;

        apply_visual_settings(&mut visual, &view, None, &[]).expect("the identity is valid");

        assert_eq!(visual.corner_pin, None);
    }

    /// An adjustment layer grades the frame; it has no picture of its own to
    /// warp, so a pin there is refused rather than stored and ignored.
    #[test]
    fn an_adjustment_layer_refuses_a_pin_it_could_not_use() {
        let mut visual = VisualSettings {
            adjustment: true,
            ..VisualSettings::default()
        };
        let mut view = view_of(&graded());
        view.adjustment = true;
        view.update_adjustment = false;
        view.update_corner_pin = true;

        let error = apply_visual_settings(&mut visual, &view, None, &[])
            .expect_err("a grade carries no picture");

        assert_eq!(error.code, "INVALID_CORNER_PIN");
        assert_eq!(visual.corner_pin, None);
    }

    /// The whole way through the command: a caller that names one effect and
    /// nothing else must end with that effect on the clip.
    ///
    /// The other lanes drive `effects_from_view` directly. This one goes through
    /// `apply_visual_settings`, which is the function the bridge command runs, so
    /// a table that stops one kind short fails the way a person meets it: Apply
    /// answers success and the clip is unchanged.
    #[test]
    fn a_caller_that_names_one_effect_ends_with_that_effect_on_the_clip() {
        // Every kind the writer knows, so the next kind added is covered here
        // without anyone remembering this lane exists.
        let kinds: Vec<EffectReference> = (1..=crate::api::project::LAST_EFFECT_KIND)
            .map(|kind| match kind {
                1 => EffectReference::Brightness { amount_milli: 250 },
                2 => EffectReference::Contrast {
                    amount_milli: 1_250,
                },
                3 => EffectReference::Saturation { amount_milli: 750 },
                4 => EffectReference::GaussianBlur {
                    radius_milli: 4_000,
                },
                5 => EffectReference::Exposure { stops_milli: 500 },
                6 => EffectReference::Temperature { amount_milli: 300 },
                7 => EffectReference::Tint { amount_milli: 300 },
                8 => EffectReference::Vibrance { amount_milli: 400 },
                9 => EffectReference::Vignette {
                    amount_milli: 1_200,
                },
                10 => EffectReference::Sharpen {
                    amount_milli: 1_200,
                    radius_milli: 2_000,
                },
                11 => EffectReference::Posterize { levels: 8 },
                12 => EffectReference::HueRotate {
                    degrees_milli: 90_000,
                },
                13 => EffectReference::MotionBlur {
                    distance_milli: 8_000,
                    angle_milli_degrees: 45_000,
                },
                14 => EffectReference::SpinBlur {
                    sweep_milli_degrees: 40_000,
                },
                15 => EffectReference::ZoomBlur {
                    amount_basis_points: 3_000,
                },
                16 => EffectReference::Glow {
                    radius_milli: 12_000,
                    amount_basis_points: 5_000,
                },
                17 => EffectReference::Grain {
                    amount_basis_points: 3_000,
                    size_hundredths: 2,
                },
                18 => EffectReference::ShadowHighlight {
                    lift_basis_points: 4_000,
                    recover_basis_points: 3_000,
                },
                19 => EffectReference::Clarity {
                    amount_basis_points: 3_500,
                    radius_milli: 24_000,
                },
                20 => EffectReference::Pixelate { size_milli: 24_000 },
                21 => EffectReference::Glitch {
                    distance_milli: 6_000,
                    band_milli: 125,
                },
                22 => EffectReference::EdgeDetect {
                    amount_basis_points: 8_000,
                },
                23 => EffectReference::Sketch {
                    amount_basis_points: 7_000,
                },
                24 => EffectReference::Vhs {
                    chroma_shift_milli: 2_500,
                    scanline_basis_points: 3_000,
                },
                other => panic!("this lane has no entry for kind {other}"),
            })
            .collect();
        for wanted in kinds {
            // A view built from the clip that already carries this effect, but
            // with the clip rebuilt empty: only the one flag is stated, so an
            // effect that arrives came from the append the inspector's Apply
            // takes when the clip has no such effect yet.
            // The view is built FROM the clip that carries the effect, so it
            // travels with that effect's own value; only the flag is added. A
            // view built from an empty clip would carry zeroes and the append
            // would build nothing, which is a different question.
            let stated = VisualSettings {
                effects: vec![wanted],
                ..VisualSettings::default()
            };
            let mut view = visual_settings_view(&stated);
            view.update_brightness = matches!(wanted, EffectReference::Brightness { .. });
            view.update_contrast = matches!(wanted, EffectReference::Contrast { .. });
            view.update_saturation = matches!(wanted, EffectReference::Saturation { .. });
            view.update_gaussian_blur = matches!(wanted, EffectReference::GaussianBlur { .. });
            view.update_exposure = matches!(wanted, EffectReference::Exposure { .. });
            view.update_temperature = matches!(wanted, EffectReference::Temperature { .. });
            view.update_tint = matches!(wanted, EffectReference::Tint { .. });
            view.update_vibrance = matches!(wanted, EffectReference::Vibrance { .. });
            view.update_vignette = matches!(wanted, EffectReference::Vignette { .. });
            view.update_sharpen = matches!(wanted, EffectReference::Sharpen { .. });
            view.update_posterize = matches!(wanted, EffectReference::Posterize { .. });
            view.update_hue_rotate = matches!(wanted, EffectReference::HueRotate { .. });
            view.update_motion_blur = matches!(wanted, EffectReference::MotionBlur { .. });
            view.update_spin_blur = matches!(wanted, EffectReference::SpinBlur { .. });
            view.update_zoom_blur = matches!(wanted, EffectReference::ZoomBlur { .. });
            view.update_glow = matches!(wanted, EffectReference::Glow { .. });
            view.update_grain = matches!(wanted, EffectReference::Grain { .. });
            view.update_shadow_highlight =
                matches!(wanted, EffectReference::ShadowHighlight { .. });
            view.update_clarity = matches!(wanted, EffectReference::Clarity { .. });
            view.update_pixelate = matches!(wanted, EffectReference::Pixelate { .. });
            view.update_glitch = matches!(wanted, EffectReference::Glitch { .. });
            view.update_edge_detect = matches!(wanted, EffectReference::EdgeDetect { .. });
            view.update_sketch = matches!(wanted, EffectReference::Sketch { .. });
            view.update_vhs = matches!(wanted, EffectReference::Vhs { .. });
            let mut visual = VisualSettings::default();
            apply_visual_settings(&mut visual, &view, None, &[])
                .expect("one stated effect is valid");
            assert_eq!(
                visual.effects,
                vec![wanted],
                "{wanted:?} was named on an empty clip and the clip ended with {:?}",
                visual.effects
            );
        }
    }

    /// The other arm: a clip that ALREADY carries the effect and the caller
    /// changes only its value. The update arm keeps an entry the caller did not
    /// state and replaces the one it did, so a kind missing from the modified
    /// table is kept frozen — the slider moves, Apply answers success, and the
    /// picture is the one from before.
    #[test]
    fn a_caller_that_changes_one_effect_replaces_only_that_entry() {
        let changes: Vec<(EffectReference, EffectReference)> = vec![
            (
                EffectReference::Brightness { amount_milli: 100 },
                EffectReference::Brightness { amount_milli: 250 },
            ),
            (
                EffectReference::Contrast {
                    amount_milli: 1_000,
                },
                EffectReference::Contrast {
                    amount_milli: 1_250,
                },
            ),
            (
                EffectReference::GaussianBlur {
                    radius_milli: 2_000,
                },
                EffectReference::GaussianBlur {
                    radius_milli: 4_000,
                },
            ),
            (
                EffectReference::Vignette { amount_milli: 800 },
                EffectReference::Vignette {
                    amount_milli: 1_200,
                },
            ),
            (
                EffectReference::Clarity {
                    amount_basis_points: 2_000,
                    radius_milli: 16_000,
                },
                EffectReference::Clarity {
                    amount_basis_points: 3_500,
                    radius_milli: 24_000,
                },
            ),
            (
                EffectReference::Pixelate { size_milli: 12_000 },
                EffectReference::Pixelate { size_milli: 24_000 },
            ),
            (
                EffectReference::Glitch {
                    distance_milli: 3_000,
                    band_milli: 125,
                },
                EffectReference::Glitch {
                    distance_milli: 6_000,
                    band_milli: 250,
                },
            ),
            (
                EffectReference::EdgeDetect {
                    amount_basis_points: 4_000,
                },
                EffectReference::EdgeDetect {
                    amount_basis_points: 8_000,
                },
            ),
            (
                EffectReference::Sketch {
                    amount_basis_points: 4_000,
                },
                EffectReference::Sketch {
                    amount_basis_points: 7_000,
                },
            ),
            (
                EffectReference::Vhs {
                    chroma_shift_milli: 1_000,
                    scanline_basis_points: 1_500,
                },
                EffectReference::Vhs {
                    chroma_shift_milli: 2_500,
                    scanline_basis_points: 3_000,
                },
            ),
        ];
        for (before, after) in changes {
            let mut visual = VisualSettings {
                // A neighbour the caller says nothing about, so "replace only the
                // stated entry" is observable rather than a one-entry list that
                // would look the same either way.
                effects: vec![EffectReference::Saturation { amount_milli: 800 }, before],
                ..VisualSettings::default()
            };
            let stated = VisualSettings {
                effects: vec![after],
                ..VisualSettings::default()
            };
            let mut view = visual_settings_view(&stated);
            view.update_brightness = matches!(after, EffectReference::Brightness { .. });
            view.update_contrast = matches!(after, EffectReference::Contrast { .. });
            view.update_saturation = matches!(after, EffectReference::Saturation { .. });
            view.update_gaussian_blur = matches!(after, EffectReference::GaussianBlur { .. });
            view.update_exposure = matches!(after, EffectReference::Exposure { .. });
            view.update_temperature = matches!(after, EffectReference::Temperature { .. });
            view.update_tint = matches!(after, EffectReference::Tint { .. });
            view.update_vibrance = matches!(after, EffectReference::Vibrance { .. });
            view.update_vignette = matches!(after, EffectReference::Vignette { .. });
            view.update_sharpen = matches!(after, EffectReference::Sharpen { .. });
            view.update_posterize = matches!(after, EffectReference::Posterize { .. });
            view.update_hue_rotate = matches!(after, EffectReference::HueRotate { .. });
            view.update_motion_blur = matches!(after, EffectReference::MotionBlur { .. });
            view.update_spin_blur = matches!(after, EffectReference::SpinBlur { .. });
            view.update_zoom_blur = matches!(after, EffectReference::ZoomBlur { .. });
            view.update_glow = matches!(after, EffectReference::Glow { .. });
            view.update_grain = matches!(after, EffectReference::Grain { .. });
            view.update_shadow_highlight = matches!(after, EffectReference::ShadowHighlight { .. });
            view.update_clarity = matches!(after, EffectReference::Clarity { .. });
            view.update_pixelate = matches!(after, EffectReference::Pixelate { .. });
            view.update_glitch = matches!(after, EffectReference::Glitch { .. });
            view.update_edge_detect = matches!(after, EffectReference::EdgeDetect { .. });
            view.update_sketch = matches!(after, EffectReference::Sketch { .. });
            view.update_vhs = matches!(after, EffectReference::Vhs { .. });
            apply_visual_settings(&mut visual, &view, None, &[])
                .expect("one stated change is valid");
            assert_eq!(
                visual.effects,
                vec![EffectReference::Saturation { amount_milli: 800 }, after],
                "{after:?} replaced its entry and kept the neighbour"
            );
        }
    }

    /// And Reset can take them away, which is why it sets the same three flags.
    #[test]
    fn a_reset_clears_the_mask_the_blend_and_the_key() {
        let mut visual = graded();
        let mut view = view_of(&VisualSettings::default());
        view.update_blend = true;
        view.update_mask = true;
        view.update_chroma_key = true;
        view.mask_shape_kind = 0;
        view.chroma_key_present = false;

        apply_visual_settings(&mut visual, &view, None, &[]).expect("a reset is valid");

        assert_eq!(visual.blend, BlendMode::Normal);
        assert_eq!(visual.mask, None);
        assert_eq!(visual.chroma_key, None);
    }
}
