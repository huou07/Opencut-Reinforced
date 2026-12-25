//! The `or timeline …` verbs.
//!
//! Split out of `crates/or_cli/src/commands.rs` (which held fourteen thousand lines) by the
//! jobs it actually does, not by a wish for smaller files: `run_timeline` is 3 414 lines on
//! its own and every helper below it is reached from it and from nothing else — measured,
//! not guessed, by resolving the call graph of every top-level item in that file. Nothing
//! here is new code and nothing changed behaviour; the split is a move.
//!
//! The parent keeps the noun tables, `run`, the shared parsers every noun uses
//! (`parse_cli_rational`, `parse_track_id`, …) and the dispatch, so a reader looking for
//! "where does `or timeline` go" still finds one answer in one place.

use super::*;

/// The project's named audio buses, read for a write.
///
/// The set is written WHOLE (`timeline.buses.set`), so every bus verb reads first.
/// That is deliberate: a bus and the tracks feeding it are one mixer decision, and
/// an add/remove command that patched one entry would let two surfaces build a set
/// neither of them owns.
fn timeline_buses(path: &Path, attached: bool, json: bool) -> Result<Vec<AudioBus>, CliError> {
    let result = timeline_query(
        path,
        attached,
        "timeline.sequence.settings",
        json!({}),
        json,
    )?;
    let settings = result
        .timeline_sequence_settings
        .ok_or_else(|| CliError::operation_message(json, "the settings response was empty"))?;
    Ok(settings.buses)
}

/// The project's held sequences, read from the query the panel uses.
fn project_sequences(
    path: &Path,
    attached: bool,
    json: bool,
) -> Result<Vec<or_core::SequenceSummary>, CliError> {
    let result = timeline_query(path, attached, "project.sequences", json!({}), json)?;
    result
        .project_sequences
        .ok_or_else(|| CliError::operation_message(json, "project.sequences returned nothing"))
}

/// Reads a canvas as `WIDTHxHEIGHT`.
fn parse_cli_canvas(value: &str, json: bool) -> Result<SequenceCanvas, CliError> {
    let invalid = || CliError::usage(json, "--canvas must be WIDTHxHEIGHT, e.g. 1920x1080");
    let (width, height) = value.split_once('x').ok_or_else(invalid)?;
    let width = width.parse::<u32>().map_err(|_| invalid())?;
    let height = height.parse::<u32>().map_err(|_| invalid())?;
    SequenceCanvas::new(width, height).ok_or_else(invalid)
}

/// Writes a bus set back, returning the rendered command result.
fn set_timeline_buses(
    path: &Path,
    attached: bool,
    buses: Vec<AudioBus>,
    json: bool,
) -> Result<String, CliError> {
    let result = timeline_mutation(
        path,
        attached,
        "timeline.buses.set",
        json!({ "buses": buses }),
        json,
    )?;
    Ok(render_timeline_command(&result, attached, json, None))
}

fn parse_bus_id(raw: &str, json: bool) -> Result<BusId, CliError> {
    raw.parse::<BusId>()
        .map_err(|_| CliError::usage(json, format!("--bus must be a bus ID: {raw}")))
}

/// Reads one track's state through the attached session.
///
/// A track command that touches one field must start from the state the project
/// holds, not from the flags on the command line: a `set-track-state` that carried
/// only the fader once erased the effect stack, and one that carried only the
/// stack would erase the fader. Reading first makes every field the command does
/// not mention keep its value.
fn timeline_track_state(
    path: &Path,
    attached: bool,
    track_id: TrackId,
    json: bool,
) -> Result<TrackState, CliError> {
    let result = timeline_query(path, attached, "timeline.tracks", json!({}), json)?;
    let tracks = result
        .timeline_tracks_v2
        .ok_or_else(|| CliError::operation_message(json, "timeline.tracks returned no tracks"))?;
    tracks
        .into_iter()
        .find(|track| track.track_id == track_id)
        .map(|track| track.state)
        .ok_or_else(|| CliError::usage(json, "the track is not on that timeline"))
}

pub(super) fn run_timeline(args: &[OsString], json: bool) -> Result<String, CliError> {
    let Some(action) = args.first().and_then(|value| value.to_str()) else {
        // The list, like every sibling noun. Without it a person who typed `or timeline` was
        // told there IS a timeline action and given no way to find one — and the sibling
        // refusals in this file are built from their own tables precisely so a refusal cannot
        // disagree with the verbs it describes.
        return Err(CliError::usage(
            json,
            format!("expected timeline {}", join_actions(TIMELINE_ACTIONS)),
        ));
    };
    let action_args = &args[1..];
    match action {
        "tracks" => {
            let options = Options::parse(action_args, &["--project", "--attach"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let result = timeline_query(&path, attached, "timeline.tracks", json!({}), json)?;
            render_timeline_tracks(&result, json)
        }
        "settings" => {
            let options = Options::parse(action_args, &["--project", "--attach"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let result = timeline_query(
                &path,
                attached,
                "timeline.sequence.settings",
                json!({}),
                json,
            )?;
            render_timeline_sequence_settings(&result, json)
        }
        "set-frame-rate" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--rate"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let rate = parse_cli_rate(&required_name(&options, "--rate", json)?, "--rate", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequence.set_frame_rate",
                json!({"sequence_frame_rate": rational_rate_value(rate)}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "clear-frame-rate" => {
            let options = Options::parse(action_args, &["--project", "--attach"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequence.set_frame_rate",
                json!({"sequence_frame_rate": null}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "set-shutter" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--basis-points"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let basis_points = parse_u16(
                options.value("--basis-points").ok_or_else(|| {
                    CliError::usage(
                        json,
                        "--basis-points is required; pass 0 to close the shutter",
                    )
                })?,
                "--basis-points",
                json,
            )?;
            // Bounded by the same value the project stores, so a shutter the
            // export would refuse cannot be written into a project either.
            if or_core::ShutterInterval::new(basis_points).is_none() {
                return Err(CliError::usage(
                    json,
                    "--basis-points must be 0 to 30000, in ten-thousandths of one frame \
                     (5000 is a 180-degree shutter)",
                ));
            }
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequence.set_shutter",
                json!({"fraction_basis_points": basis_points}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "set-canvas" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--width", "--height"],
                &["--clear"],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let canvas = if options.has_flag("--clear") {
                if options.value("--width").is_some() || options.value("--height").is_some() {
                    return Err(CliError::usage(
                        json,
                        "--clear does not accept --width or --height",
                    ));
                }
                Value::Null
            } else {
                let width = parse_u32(
                    options
                        .value("--width")
                        .ok_or_else(|| CliError::usage(json, "--width is required"))?,
                    "--width",
                    json,
                )?;
                let height = parse_u32(
                    options
                        .value("--height")
                        .ok_or_else(|| CliError::usage(json, "--height is required"))?,
                    "--height",
                    json,
                )?;
                if SequenceCanvas::new(width, height).is_none() {
                    return Err(CliError::usage(
                        json,
                        "--width and --height must be even, between 16 and 7680, within a 4:1 ratio",
                    ));
                }
                json!({"width": width, "height": height})
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequence.set_canvas",
                json!({"sequence_canvas": canvas}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        // The arithmetic behind the comment "the mix is 4.2 LU from broadcast".
        //
        // The MEASUREMENT is an argument rather than read here: the integrated
        // loudness of a project is the sum of its mix, which only the engine can
        // produce, and a CLI that decided to decode the timeline itself would be a
        // second mixer. An agent that already has the meter's number — from the
        // app, or from `ffmpeg ebur128` on a delivered file — can ask what to do
        // about it without a running endpoint.
        "loudness-target" => {
            let options = Options::parse(
                action_args,
                &["--measured", "--target", "--gain", "--ceiling"],
                &[],
                json,
            )?;
            let measured = match options.value("--measured") {
                Some(raw) => raw
                    .to_str()
                    .and_then(|text| text.parse::<f32>().ok())
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| {
                        CliError::usage(json, "--measured takes an integrated loudness in LUFS")
                    })?,
                None => {
                    return Err(CliError::usage(
                        json,
                        "--measured is required: this verb does the arithmetic, it does not listen",
                    ));
                }
            };
            let target = match options.value("--target") {
                Some(raw) => {
                    let text = raw
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--target must be valid UTF-8"))?;
                    or_core::LoudnessTarget::parse(text).ok_or_else(|| {
                        CliError::usage(json, "--target must be broadcast or streaming")
                    })?
                }
                None => or_core::LoudnessTarget::Broadcast,
            };
            let gain = match options.value("--gain") {
                Some(raw) => parse_i32(
                    raw.to_str()
                        .ok_or_else(|| CliError::usage(json, "--gain must be valid UTF-8"))?,
                    "--gain",
                    json,
                )?,
                None => 0,
            };
            let ceiling = match options.value("--ceiling") {
                Some(raw) => Some(parse_i32(
                    raw.to_str()
                        .ok_or_else(|| CliError::usage(json, "--ceiling must be valid UTF-8"))?,
                    "--ceiling",
                    json,
                )?),
                None => None,
            };
            let correction =
                or_core::correction_for(measured, target, gain, ceiling).ok_or_else(|| {
                    CliError::usage(
                        json,
                        format!("{measured} LUFS is not a loudness this build can act on"),
                    )
                })?;
            Ok(if json {
                json_string(json!({
                    "target": target.wire_name(),
                    "target_lufs": target.lufs(),
                    "measured_lufs": measured,
                    "distance_lu": correction.distance_lu,
                    "gain_millidecibels": correction.gain_millidecibels,
                    "clamped": correction.clamped,
                    "limiter_engaged": correction.limiter_engaged,
                    "actionable": correction.is_actionable(),
                    "summary": or_core::correction_summary(correction, target),
                }))
            } else {
                or_core::correction_summary(correction, target)
            })
        }
        "set-master" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--gain", "--ceiling"],
                &["--clear-ceiling"],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let gain = match options.value("--gain") {
                Some(raw) => parse_i32(
                    raw.to_str()
                        .ok_or_else(|| CliError::usage(json, "--gain must be valid UTF-8"))?,
                    "--gain",
                    json,
                )?,
                None => 0,
            };
            let ceiling = if options.has_flag("--clear-ceiling") {
                if options.value("--ceiling").is_some() {
                    return Err(CliError::usage(
                        json,
                        "--clear-ceiling does not accept --ceiling",
                    ));
                }
                Value::Null
            } else {
                match options.value("--ceiling") {
                    Some(raw) => json!(parse_i32(
                        raw.to_str().ok_or_else(|| CliError::usage(
                            json,
                            "--ceiling must be valid UTF-8",
                        ))?,
                        "--ceiling",
                        json,
                    )?),
                    None => Value::Null,
                }
            };
            if options.value("--gain").is_none() && ceiling.is_null() {
                return Err(CliError::usage(
                    json,
                    "pass --gain, --ceiling or --clear-ceiling",
                ));
            }
            if !(-96_000..=24_000).contains(&gain) {
                return Err(CliError::usage(
                    json,
                    "--gain must be -96000 to 24000 millidecibels",
                ));
            }
            if let Some(ceiling) = ceiling.as_i64()
                && !(-40_000..=0).contains(&ceiling)
            {
                return Err(CliError::usage(
                    json,
                    "--ceiling must be -40000 to 0 millidecibels",
                ));
            }
            let master = json!({ "gain_millidecibels": gain, "ceiling_millidecibels": ceiling });
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.master.set",
                json!({"master": master}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "move-clips" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--track", "--clips", "--delta"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let mut clip_ids = Vec::new();
            for raw in required_name(&options, "--clips", json)?.split(',') {
                let raw = raw.trim();
                if raw.is_empty() {
                    continue;
                }
                clip_ids.push(parse_clip_id(raw, json)?);
            }
            if clip_ids.is_empty() {
                return Err(CliError::usage(json, "--clips needs at least one clip ID"));
            }
            let delta =
                parse_cli_rational(&required_name(&options, "--delta", json)?, "--delta", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clips.move",
                json!({
                    "track_id": track_id,
                    "clip_ids": clip_ids,
                    "delta": rational_value(delta),
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "set-clip-visual" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--clip",
                    "--x",
                    "--y",
                    "--scale",
                    "--scale-x",
                    "--scale-y",
                    "--rotation",
                    "--anchor-x",
                    "--anchor-y",
                    "--opacity",
                    "--crop-left",
                    "--crop-top",
                    "--crop-right",
                    "--crop-bottom",
                    "--brightness",
                    "--contrast",
                    "--saturation",
                    "--blur-radius",
                    "--exposure",
                    "--temperature",
                    "--tint",
                    "--vibrance",
                    "--vignette",
                    "--sharpen-amount",
                    "--sharpen-radius",
                    "--posterize-levels",
                    "--hue-rotate",
                    "--motion-blur-distance",
                    "--motion-blur-angle",
                    "--spin-blur",
                    "--glow-radius",
                    "--glow-amount",
                    "--grain-amount",
                    "--grain-size",
                    "--zoom-blur",
                    "--shadow-lift",
                    "--highlight-recover",
                    "--clarity",
                    "--clarity-radius",
                    "--pixelate",
                    "--glitch-distance",
                    "--glitch-band",
                    "--edge-detect",
                    "--sketch",
                    "--vhs-chroma",
                    "--vhs-scanlines",
                    "--bypass",
                    "--transition-in",
                    "--transition-out",
                    "--blend",
                    "--mask",
                    "--mask-centre-x",
                    "--mask-centre-y",
                    "--mask-width",
                    "--mask-height",
                    "--mask-rotation",
                    "--mask-feather",
                    "--mask-inverted",
                    "--corner-pin",
                    "--key-color",
                    "--key-similarity",
                    "--key-smoothness",
                    "--key-spill",
                    "--background-removal",
                    "--bg-edge-shift",
                    "--bg-feather",
                    "--preset",
                    "--curve-master",
                    "--curve-red",
                    "--curve-green",
                    "--curve-blue",
                    "--lut",
                    "--lut-amount",
                    "--wheel-shadows",
                    "--wheel-midtones",
                    "--wheel-highlights",
                    "--wheel-shadows-luma",
                    "--wheel-midtones-luma",
                    "--wheel-highlights-luma",
                    "--shader",
                    "--shader-amount",
                    "--shader-parameters",
                    // A value, not a bare flag. A one-way `--adjustment` reads
                    // well and cannot be undone: the panel's switch can turn a
                    // grade layer back into a picture layer and the CLI could not,
                    // which is a state one surface can reach and another cannot.
                    // `--frozen` and `--reversed` already take `true|false` here.
                    "--adjustment",
                ],
                // A flag with no value: `--clear-effects` alone means yes.
                &["--clear-effects"],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let (_, kind, clip) = find_clip_state(&path, attached, clip_id, json)?;
            if kind == TrackKind::Audio {
                return Err(CliError::usage(
                    json,
                    "visual settings apply to video, text and caption clips",
                ));
            }
            let ClipSettings::Visual(mut visual) = clip.settings.clone() else {
                return Err(CliError::usage(json, "this clip has no visual settings"));
            };
            if options.value("--scale").is_some()
                && (options.value("--scale-x").is_some() || options.value("--scale-y").is_some())
            {
                return Err(CliError::usage(
                    json,
                    "--scale cannot be combined with --scale-x or --scale-y",
                ));
            }
            if let Some(value) = options.value("--adjustment") {
                visual.adjustment = parse_bool_value(value, "--adjustment", json)?;
            }
            if let Some(value) = optional_i32(&options, "--x", json)? {
                visual.transform.x_milli_canvas = value;
            }
            if let Some(value) = optional_i32(&options, "--y", json)? {
                visual.transform.y_milli_canvas = value;
            }
            if let Some(value) = optional_u32(&options, "--scale", json)? {
                if value == 0 {
                    return Err(CliError::usage(json, "--scale must be positive"));
                }
                visual.transform.scale_x_milli = value;
                visual.transform.scale_y_milli = value;
            }
            if let Some(value) = optional_u32(&options, "--scale-x", json)? {
                visual.transform.scale_x_milli = value;
            }
            if let Some(value) = optional_u32(&options, "--scale-y", json)? {
                visual.transform.scale_y_milli = value;
            }
            if let Some(value) = optional_i32(&options, "--rotation", json)? {
                visual.transform.rotation_milli_degrees = value;
            }
            if let Some(value) = optional_u16(&options, "--anchor-x", json)? {
                visual.transform.anchor_x_basis_points = value;
            }
            if let Some(value) = optional_u16(&options, "--anchor-y", json)? {
                visual.transform.anchor_y_basis_points = value;
            }
            if let Some(value) = optional_u16(&options, "--opacity", json)? {
                visual.opacity = Opacity {
                    basis_points: value,
                };
            }
            if let Some(value) = optional_u16(&options, "--crop-left", json)? {
                visual.crop.left_basis_points = value;
            }
            if let Some(value) = optional_u16(&options, "--crop-top", json)? {
                visual.crop.top_basis_points = value;
            }
            if let Some(value) = optional_u16(&options, "--crop-right", json)? {
                visual.crop.right_basis_points = value;
            }
            if let Some(value) = optional_u16(&options, "--crop-bottom", json)? {
                visual.crop.bottom_basis_points = value;
            }
            apply_effect_flags(&options, &mut visual.effects, &mut visual.bypassed, json)?;
            // A saved look is a grade, so applying one replaces the grade and
            // nothing else: the clip keeps its place, its framing, its mask, its
            // keys and its transitions. It is applied after the individual flags
            // so a caller who passes both gets the preset, not a merge of two
            // opinions about the same stack.
            // A curve is given as the points a person moved: "0:0,128:150,255:255".
            // A lookup table would be unreadable in a command line and a spline
            // needs its handles, so the points are the interface.
            let mut curves = visual.curves.clone().unwrap_or_default();
            let mut curve_given = false;
            for (flag, channel) in [
                ("--curve-master", 0u8),
                ("--curve-red", 1u8),
                ("--curve-green", 2u8),
                ("--curve-blue", 3u8),
            ] {
                let Some(raw) = optional_name(&options, flag, json)? else {
                    continue;
                };
                let points = parse_curve_points(&raw, flag, json)?;
                let curve = or_core::ToneCurve::new(points)
                    .map_err(|error| CliError::usage(json, error.message().to_owned()))?;
                match channel {
                    0 => curves.master = curve,
                    1 => curves.red = curve,
                    2 => curves.green = curve,
                    _ => curves.blue = curve,
                }
                curve_given = true;
            }
            // A wheel is given as its two axes and its brightness, e.g.
            // `--wheel-highlights 18:0:4` for amber eighteen percent, neutral
            // green-magenta and four levels up. One flag per zone rather than six
            // per zone, because a wheel is one control and splitting it would let
            // a caller write half of one.
            let mut wheels = visual.wheels.unwrap_or_default();
            let mut wheels_given = false;
            for (flag, zone) in [
                ("--wheel-shadows", 0u8),
                ("--wheel-midtones", 1u8),
                ("--wheel-highlights", 2u8),
            ] {
                if let Some(raw) = optional_name(&options, flag, json)? {
                    wheels_given = true;
                    let wheel = parse_wheel(&raw, flag, json)?;
                    match zone {
                        0 => wheels.shadows = wheel,
                        1 => wheels.midtones = wheel,
                        _ => wheels.highlights = wheel,
                    }
                }
            }
            // A brightness on its own is a legal half of a wheel: a colourist
            // often lifts a zone without pushing its hue, and refusing that would
            // force an invented axis value.
            for (flag, zone) in [
                ("--wheel-shadows-luma", 0u8),
                ("--wheel-midtones-luma", 1u8),
                ("--wheel-highlights-luma", 2u8),
            ] {
                if let Some(raw) = optional_i32(&options, flag, json)? {
                    let luma = i16::try_from(raw)
                        .map_err(|_| CliError::usage(json, format!("{flag} is out of range")))?;
                    wheels_given = true;
                    match zone {
                        0 => wheels.shadows.luma_codes = luma,
                        1 => wheels.midtones.luma_codes = luma,
                        _ => wheels.highlights.luma_codes = luma,
                    }
                }
            }
            if wheels_given {
                wheels
                    .validate()
                    .map_err(|error| CliError::usage(json, error.message().to_owned()))?;
                visual.wheels = (!wheels.is_neutral()).then_some(wheels);
            }
            if curve_given {
                if curves.is_identity() {
                    // A curve set that changes nothing is stored as absent, so a
                    // project that never graded carries nothing and pays nothing.
                    visual.curves = None;
                } else {
                    curves
                        .validate()
                        .map_err(|error| CliError::usage(json, error.message().to_owned()))?;
                    visual.curves = Some(curves);
                }
            }
            // A table is named by its identity in the project's own folder, and
            // reaching for one this project does not hold is refused rather than
            // stored as a reference that renders ungraded.
            let lut_flag = optional_name(&options, "--lut", json)?;
            let lut_amount = optional_u16(&options, "--lut-amount", json)?;
            if lut_flag.is_some() || lut_amount.is_some() {
                let existing = visual.lut.clone();
                let name = match lut_flag {
                    Some(name) if name == "none" => None,
                    Some(name) => Some(name),
                    None => existing.as_ref().map(|reference| reference.name.clone()),
                };
                match name {
                    None => visual.lut = None,
                    Some(name) => {
                        let (path, _attached) = media_project_path(&options, json)?;
                        let library = or_core::LutLibrary::beside_project(&path);
                        // A table that is not in the folder is refused here, where
                        // the message can name the folder, rather than at render
                        // time where it would look like a missing frame.
                        library
                            .load(&name)
                            .map_err(|error| CliError::usage(json, error.message()))?;
                        // The flag is a percentage because that is what a person
                        // says; the project stores basis points, so 100% is 10 000.
                        let amount = match lut_amount {
                            Some(percent) => percent.saturating_mul(100),
                            None => or_core::LutReference::FULL,
                        };
                        let reference = or_core::LutReference {
                            name,
                            amount_basis_points: amount,
                        };
                        if !reference.is_valid() {
                            return Err(CliError::usage(
                                json,
                                "--lut-amount must be between 0 and 100%",
                            ));
                        }
                        visual.lut = Some(reference);
                    }
                }
            }
            let shader_flag = optional_name(&options, "--shader", json)?;
            let shader_amount = optional_u16(&options, "--shader-amount", json)?;
            let shader_parameters = optional_name(&options, "--shader-parameters", json)?;
            if shader_flag.is_some() || shader_amount.is_some() || shader_parameters.is_some() {
                let existing = visual.shader.clone();
                let name = match shader_flag {
                    Some(name) if name == "none" => None,
                    Some(name) => Some(name),
                    None => existing.as_ref().map(|reference| reference.name.clone()),
                };
                match name {
                    None => visual.shader = None,
                    Some(name) => {
                        let (path, attached) = media_project_path(&options, json)?;
                        let result =
                            timeline_query(&path, attached, "project.shaders", json!({}), json)?;
                        let held = result.project_shaders.unwrap_or_default();
                        if !held.iter().any(|shader| shader.name == name) {
                            return Err(CliError::usage(
                                json,
                                format!(
                                    "--shader must name a shader this project holds; `or timeline shaders` lists them (`{name}` was not found)"
                                ),
                            ));
                        }
                        let amount = shader_amount.unwrap_or_else(|| {
                            existing
                                .as_ref()
                                .map_or(or_core::ShaderReference::FULL, |reference| {
                                    reference.amount_basis_points
                                })
                        });
                        let parameters = match shader_parameters {
                            Some(raw) => raw
                                .split(',')
                                .filter(|part| !part.trim().is_empty())
                                .map(|part| {
                                    part.trim().parse::<i32>().map_err(|_| {
                                        CliError::usage(
                                            json,
                                            "--shader-parameters must be comma-separated integers",
                                        )
                                    })
                                })
                                .collect::<Result<Vec<_>, _>>()?,
                            None => existing
                                .as_ref()
                                .map(|reference| reference.parameters.clone())
                                .unwrap_or_default(),
                        };
                        let reference = or_core::ShaderReference {
                            name,
                            amount_basis_points: amount,
                            parameters,
                        };
                        if !reference.is_valid() {
                            return Err(CliError::usage(
                                json,
                                "--shader-amount must be 0..10000 basis points and parameters bounded",
                            ));
                        }
                        visual.shader = Some(reference);
                    }
                }
            }
            if let Some(value) = optional_name(&options, "--preset", json)? {
                let store = or_core::PresetStore::default();
                let preset = store.find(&value).ok_or_else(|| {
                    CliError::usage(
                        json,
                        format!(
                            "--preset must name a saved look; `or effects presets list` shows what {} holds",
                            store.root().display()
                        ),
                    )
                })?;
                preset.apply_to(&mut visual);
            }
            if let Some(value) = options.value("--blend") {
                // `normal` is the identity, so it is spelled like the other
                // "clear this" forms rather than as a ninth mode name.
                visual.blend = match value.to_str().unwrap_or_default() {
                    "none" | "normal" => BlendMode::Normal,
                    name => BlendMode::parse(name).ok_or_else(|| {
                        CliError::usage(
                            json,
                            format!(
                                "--blend must be one of {} (or none)",
                                BlendMode::ALL
                                    .iter()
                                    .map(|mode| mode.wire_name())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                        )
                    })?,
                };
            }
            if let Some(value) = options.value("--mask") {
                let name = value.to_str().unwrap_or_default();
                visual.mask = match name {
                    "none" => None,
                    "rectangle" | "rect" | "ellipse" => {
                        let shape = MaskShape::parse(name).ok_or_else(|| {
                            CliError::usage(json, "--mask must be rectangle, ellipse or none")
                        })?;
                        Some(Mask {
                            shape,
                            ..visual.mask.unwrap_or_default()
                        })
                    }
                    _ => {
                        return Err(CliError::usage(
                            json,
                            "--mask must be rectangle, ellipse or none",
                        ));
                    }
                };
            }
            // The geometry flags imply a mask, so a person can set a feather
            // without first remembering to create the shape.
            let mut mask = visual.mask.unwrap_or_default();
            let mut touches_mask = false;
            if let Some(value) = optional_u16(&options, "--mask-centre-x", json)? {
                mask.centre_x_basis_points = value;
                touches_mask = true;
            }
            if let Some(value) = optional_u16(&options, "--mask-centre-y", json)? {
                mask.centre_y_basis_points = value;
                touches_mask = true;
            }
            if let Some(value) = optional_u16(&options, "--mask-width", json)? {
                mask.width_basis_points = value;
                touches_mask = true;
            }
            if let Some(value) = optional_u16(&options, "--mask-height", json)? {
                mask.height_basis_points = value;
                touches_mask = true;
            }
            if let Some(value) = optional_i32(&options, "--mask-rotation", json)? {
                mask.rotation_milli_degrees = value;
                touches_mask = true;
            }
            if let Some(value) = optional_u16(&options, "--mask-feather", json)? {
                mask.feather_basis_points = value;
                touches_mask = true;
            }
            if let Some(value) = options.value("--mask-inverted") {
                // A bare flag is a boolean; the parser hands the literal.
                let literal = value.to_str().unwrap_or("true");
                match literal {
                    "true" | "1" | "" => {
                        mask.inverted = true;
                        touches_mask = true;
                    }
                    "false" | "0" => {
                        mask.inverted = false;
                        touches_mask = true;
                    }
                    other => {
                        return Err(CliError::usage(
                            json,
                            format!("--mask-inverted takes true or false, not {other}"),
                        ));
                    }
                }
            }
            if touches_mask {
                visual.mask = Some(mask);
            }
            if let Some(value) = options.value("--corner-pin") {
                visual.corner_pin = parse_corner_pin(value.to_str().unwrap_or_default(), json)?;
            }
            // The key colour is written as #RRGGBB or "none". Any of the three
            // tuning flags implies a key, so a person can widen a matte without
            // repeating the colour.
            let mut key = visual.chroma_key.unwrap_or_default();
            let mut touches_key = false;
            if let Some(value) = options.value("--key-color") {
                let text = value.to_str().unwrap_or_default();
                if text == "none" {
                    visual.chroma_key = None;
                    touches_key = false;
                } else {
                    let color = parse_text_color(value, json)
                        .map_err(|_| CliError::usage(json, "--key-color must be #RRGGBB"))?;
                    key.red = color.red;
                    key.green = color.green;
                    key.blue = color.blue;
                    touches_key = true;
                }
            }
            if let Some(value) = optional_u16(&options, "--key-similarity", json)? {
                key.similarity_basis_points = value;
                touches_key = true;
            }
            if let Some(value) = optional_u16(&options, "--key-smoothness", json)? {
                key.smoothness_basis_points = value;
                touches_key = true;
            }
            if let Some(value) = optional_u16(&options, "--key-spill", json)? {
                key.spill_basis_points = value;
                touches_key = true;
            }
            if touches_key {
                visual.chroma_key = Some(key);
            }
            if let Some(value) = options.value("--background-removal") {
                let model = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--background-removal must be text"))?;
                if model == "none" {
                    visual.background_removal = None;
                } else {
                    let mut removal =
                        visual
                            .background_removal
                            .take()
                            .unwrap_or(or_core::BackgroundRemoval {
                                model_id: model.to_owned(),
                                edge_shift_basis_points: 0,
                                feather_basis_points: 0,
                            });
                    removal.model_id = model.to_owned();
                    if !removal.is_valid() {
                        return Err(CliError::usage(
                            json,
                            "--background-removal expects u2netp, isnet-general or none",
                        ));
                    }
                    visual.background_removal = Some(removal);
                }
            }
            if let Some(value) = optional_i32(&options, "--bg-edge-shift", json)? {
                let mut removal = visual.background_removal.take().ok_or_else(|| {
                    CliError::usage(
                        json,
                        "--bg-edge-shift needs --background-removal MODEL first",
                    )
                })?;
                removal.edge_shift_basis_points = i16::try_from(value).map_err(|_| {
                    CliError::usage(json, "--bg-edge-shift must fit in -5000..5000")
                })?;
                if !removal.is_valid() {
                    return Err(CliError::usage(
                        json,
                        "--bg-edge-shift must be between -5000 and 5000",
                    ));
                }
                visual.background_removal = Some(removal);
            }
            if let Some(value) = optional_u16(&options, "--bg-feather", json)? {
                let mut removal = visual.background_removal.take().ok_or_else(|| {
                    CliError::usage(json, "--bg-feather needs --background-removal MODEL first")
                })?;
                removal.feather_basis_points = value;
                if !removal.is_valid() {
                    return Err(CliError::usage(json, "--bg-feather must be at most 10000"));
                }
                visual.background_removal = Some(removal);
            }
            if let Some(value) = options.value("--transition-in") {
                visual.transition_in = parse_transition_reference(value, "--transition-in", json)?;
            }
            if let Some(value) = options.value("--transition-out") {
                visual.transition_out =
                    parse_transition_reference(value, "--transition-out", json)?;
            }
            let settings = ClipSettings::Visual(visual);
            let result =
                send_clip_update(&path, attached, &clip, clip.content.clone(), settings, json)?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        "add-keyframe" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--clip",
                    "--channel",
                    "--at",
                    "--value",
                    "--easing",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let (_, kind, clip) = find_clip_state(&path, attached, clip_id, json)?;
            if kind == TrackKind::Audio {
                return Err(CliError::usage(
                    json,
                    "animation applies to video, text and caption clips",
                ));
            }
            let ClipSettings::Visual(mut visual) = clip.settings.clone() else {
                return Err(CliError::usage(json, "this clip has no visual settings"));
            };
            let channel = required_name(&options, "--channel", json)?;
            let Some(track) = animation_track(&mut visual.animation, &channel) else {
                return Err(CliError::usage(
                    json,
                    "--channel must be opacity, x, y, scale_x, scale_y, rotation, \
                     mask_centre_x, mask_centre_y, mask_width, mask_height or mask_rotation",
                ));
            };
            let at = parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let value = optional_i32(&options, "--value", json)?
                .ok_or_else(|| CliError::usage(json, "--value is required for a keyframe"))?;
            let easing = match options.value("--easing").and_then(|value| value.to_str()) {
                None => KeyframeEasing::Linear,
                Some(name) => KeyframeEasing::parse(name).ok_or_else(|| {
                    CliError::usage(
                        json,
                        "--easing must be linear, ease_in, ease_out, ease_in_out, ease_out_back, ease_out_bounce or constant",
                    )
                })?,
            };
            upsert_keyframe(&mut track.keyframes, Keyframe { at, value, easing });
            let result = send_clip_update(
                &path,
                attached,
                &clip,
                clip.content.clone(),
                ClipSettings::Visual(visual),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        "clear-animation" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--channel"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let (_, kind, clip) = find_clip_state(&path, attached, clip_id, json)?;
            if kind == TrackKind::Audio {
                return Err(CliError::usage(
                    json,
                    "animation applies to video, text and caption clips",
                ));
            }
            let ClipSettings::Visual(mut visual) = clip.settings.clone() else {
                return Err(CliError::usage(json, "this clip has no visual settings"));
            };
            match options.value("--channel").and_then(|value| value.to_str()) {
                None => visual.animation = ClipAnimation::default(),
                Some(channel) => {
                    let Some(track) = animation_track(&mut visual.animation, channel) else {
                        return Err(CliError::usage(
                            json,
                            "--channel must be opacity, x, y, scale_x, scale_y, rotation, \
                     mask_centre_x, mask_centre_y, mask_width, mask_height or mask_rotation",
                        ));
                    };
                    track.keyframes.clear();
                }
            }
            let result = send_clip_update(
                &path,
                attached,
                &clip,
                clip.content.clone(),
                ClipSettings::Visual(visual),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        // Following a picture needs a decoder in this process, and the IPC surface
        // has no variant that carries a walk: `ApplicationRequest` names a
        // command, a query, a transaction, an export, a motion render and a
        // transcription, and none of them is "measure this clip". Adding one
        // would put a decode pipeline on the far side of a socket the
        // application also answers. So the verb decodes in its own process —
        // which the CLI can do, because `or session serve` already links the
        // same handlers — and the attached form is refused rather than guessed
        // at.
        "follow-motion" | "steady-shot" => {
            let steady = action == "steady-shot";
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--stride"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            if attached {
                return Err(CliError::usage(
                    json,
                    "following a picture needs the decoder, which only the running \
                     application holds; use the ANIMATION section's Follow motion \
                     button instead of --attach",
                ));
            }
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let stride = parse_positive_u32(&options, "--stride", json)?.unwrap_or(1);
            let (track_id, kind, _) = find_clip_state(&path, attached, clip_id, json)?;
            // Refused here rather than by the bridge: a text or caption clip has
            // no picture to follow, and saying so before opening a decoder is
            // both cheaper and a usage error instead of an application failure.
            // The bridge refuses the same clip again, which is the check that
            // matters for the app's own callers.
            if kind != TrackKind::Video {
                return Err(CliError::usage(
                    json,
                    "following a picture applies to video clips",
                ));
            }
            let handle = or_app_bridge::api::project::open_project_in_process(
                path.to_string_lossy().into_owned(),
            )
            .map_err(|error| {
                CliError::application_failure(json, error.code, error.message, None)
            })?;
            let described = handle.summary().map_err(|error| {
                CliError::application_failure(json, error.code, error.message, None)
            })?;
            let view = handle.track_timeline_clip(
                described.project_id,
                described.project_instance_id,
                described.revision,
                track_id.to_string(),
                clip_id.to_string(),
                steady,
                stride,
            );
            if !view.succeeded {
                return Err(CliError::application_failure(
                    json,
                    view.error_code,
                    view.message,
                    None,
                ));
            }
            let saved = handle.save();
            if !saved.succeeded {
                return Err(CliError::application_failure(
                    json,
                    saved.error_code,
                    saved.message,
                    None,
                ));
            }
            let revision = saved
                .view
                .as_ref()
                .map_or(described.revision, |view| view.revision);
            Ok(render_tracking(&view, &track_id, clip_id, revision, json))
        }
        "enhance-audio" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--clip",
                    "--strength",
                    "--preset",
                    "--mains-hz",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let (_, track_kind, clip) = find_clip_state(&path, attached, clip_id, json)?;
            if !matches!(track_kind, TrackKind::Audio | TrackKind::Video) {
                return Err(CliError::usage(
                    json,
                    "audio settings are available for an audio clip or a video clip with media",
                ));
            }
            let strength = match optional_u32(&options, "--strength", json)? {
                Some(value) if value <= 100 => u8::try_from(value).expect("bounded above"),
                Some(value) => {
                    return Err(CliError::usage(
                        json,
                        format!("--strength is a percentage 0..=100, not {value}"),
                    ));
                }
                None => 60,
            };
            let preset = match optional_name(&options, "--preset", json)? {
                None => or_core::VoicePreset::Focused,
                Some(name) => or_core::VoicePreset::parse(&name).ok_or_else(|| {
                    CliError::usage(
                        json,
                        format!(
                            "--preset must be one of {}",
                            or_core::VoicePreset::ALL
                                .iter()
                                .map(|preset| preset.wire_name())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    )
                })?,
            };
            let mains_hz = optional_u32(&options, "--mains-hz", json)?
                .map(|value| u16::try_from(value).unwrap_or(0))
                .unwrap_or(0);
            let mut audio = match clip.settings.clone() {
                ClipSettings::Audio(audio) => audio,
                ClipSettings::Visual(visual) => visual.audio,
            };
            let recipe = or_core::enhance_recipe(preset, strength, mains_hz);
            or_core::apply_recipe(recipe, &mut audio);
            let settings = ClipSettings::Audio(audio);
            // The update command carries the WHOLE clip, not just the field being
            // changed: `deny_unknown_fields` on its arguments means a payload with
            // only `settings` is refused as invalid, which is what the first run of
            // this verb answered. The duration and content are the clip's own, read
            // just above, so passing them through is a copy rather than a decision.
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.update",
                json!({
                    "clip_id": clip.clip_id,
                    "timeline_duration": rational_value(clip.timeline_duration),
                    "content": serde_json::to_value(&clip.content)
                        .expect("clip content is serializable"),
                    "settings": serde_json::to_value(&settings)
                        .expect("clip settings are serializable"),
                }),
                json,
            )?;
            if json {
                return Ok(render_timeline_command(&result, attached, json, None));
            }
            Ok(format!(
                "Enhanced {clip_id}: {}",
                or_core::recipe_summary(recipe)
            ))
        }
        "link" => {
            let options = Options::parse_with(
                action_args,
                &["--project", "--attach", "--id"],
                &["--clip"],
                &["--unlink"],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_ids: Vec<ClipId> = options
                .all("--clip")
                .iter()
                .map(|raw| {
                    raw.to_str()
                        .ok_or_else(|| CliError::usage(json, "--clip must be valid UTF-8"))
                        .and_then(|text| parse_clip_id(text, json))
                })
                .collect::<Result<_, _>>()?;
            if clip_ids.is_empty() {
                return Err(CliError::usage(
                    json,
                    "--clip must name at least one clip to link or unlink",
                ));
            }
            let mut arguments = json!({ "clip_ids": clip_ids });
            if let Some(link) = options.value("--id") {
                let link = link
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?;
                let map = arguments.as_object_mut().expect("an object");
                map.insert(
                    "link".to_owned(),
                    serde_json::to_value(parse_link_id(link, json)?).expect("a link id serialises"),
                );
            }
            if options.flag("--unlink") {
                let map = arguments.as_object_mut().expect("an object");
                map.insert("unlink".to_owned(), serde_json::Value::Bool(true));
            }
            let result =
                timeline_mutation(&path, attached, "timeline.clips.link", arguments, json)?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "set-clip-audio" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--clip",
                    "--gain-millidecibels",
                    "--pan-basis-points",
                    "--fade-in",
                    "--fade-out",
                    "--noise-reduction-db",
                    "--hum-hz",
                    "--de-ess",
                    "--de-reverb",
                    "--eq-low-hz",
                    "--eq-low-db",
                    "--eq-mid-hz",
                    "--eq-mid-db",
                    "--eq-mid-q",
                    "--eq-high-hz",
                    "--eq-high-db",
                    "--compressor-threshold-db",
                    "--compressor-ratio",
                    "--compressor-attack-ms",
                    "--compressor-release-ms",
                    "--compressor-makeup-db",
                    "--echo-delay-ms",
                    "--echo-feedback",
                    "--echo-mix",
                    "--echo-damping-hz",
                    "--reverb-decay-ms",
                    "--reverb-mix",
                    "--reverb-size",
                    "--reverb-damping",
                    "--chorus-rate",
                    "--chorus-depth",
                    "--chorus-mix",
                    "--chorus-voices",
                    "--pitch-semitones",
                    "--pitch-mix",
                    "--pitch-keep-voice",
                    "--gain-curve",
                    "--pan-curve",
                ],
                // `--clear-*` take no value: they name a stage to remove.
                &[
                    "--clear-voice-enhance",
                    "--clear-reverb",
                    "--clear-chorus",
                    "--clear-pitch",
                    "--clear-eq",
                    "--clear-compressor",
                    "--clear-echo",
                    "--clear-gain-curve",
                    "--clear-pan-curve",
                ],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let (_, track_kind, clip) = find_clip_state(&path, attached, clip_id, json)?;
            if !matches!(track_kind, TrackKind::Audio | TrackKind::Video) {
                return Err(CliError::usage(
                    json,
                    "audio settings are available for an audio clip or a video clip with media",
                ));
            }
            let mut audio = match clip.settings.clone() {
                ClipSettings::Audio(audio) => audio,
                ClipSettings::Visual(visual) => visual.audio,
            };
            if let Some(value) = optional_i32(&options, "--gain-millidecibels", json)? {
                audio.gain_millidecibels = value;
            }
            if let Some(value) = optional_i16(&options, "--pan-basis-points", json)? {
                audio.pan_basis_points = value;
            }
            if let Some(value) = options.value("--fade-in") {
                audio.fade_in = parse_cli_rational(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--fade-in must be valid UTF-8"))?,
                    "--fade-in",
                    json,
                )?;
            }
            if let Some(value) = options.value("--fade-out") {
                audio.fade_out = parse_cli_rational(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--fade-out must be valid UTF-8"))?,
                    "--fade-out",
                    json,
                )?;
            }
            if let Some(value) = options.value("--noise-reduction-db") {
                let text = value.to_str().ok_or_else(|| {
                    CliError::usage(json, "--noise-reduction-db must be valid UTF-8")
                })?;
                audio.noise_reduction_decibels = text.parse::<u32>().map_err(|_| {
                    CliError::usage(
                        json,
                        "--noise-reduction-db must be a whole number of decibels",
                    )
                })?;
            }
            // The EQ and the compressor are each one command surface with the
            // clip's existing values as its defaults, so setting one band never
            // silently resets another: a partial write would make a graded clip
            // jump every time a different control was touched.
            if options.flag("--clear-eq") {
                audio.eq = None;
            } else if eq_flag_given(&options) {
                let mut eq = audio.eq.unwrap_or(EqSettings::DEFAULT);
                if let Some(value) = optional_u16(&options, "--eq-low-hz", json)? {
                    eq.low_frequency_hz = value;
                }
                if let Some(value) = optional_i16(&options, "--eq-low-db", json)? {
                    eq.low_gain_millidecibels = value;
                }
                if let Some(value) = optional_u16(&options, "--eq-mid-hz", json)? {
                    eq.mid_frequency_hz = value;
                }
                if let Some(value) = optional_i16(&options, "--eq-mid-db", json)? {
                    eq.mid_gain_millidecibels = value;
                }
                if let Some(value) = optional_u16(&options, "--eq-mid-q", json)? {
                    eq.mid_q_hundredths = value;
                }
                if let Some(value) = optional_u16(&options, "--eq-high-hz", json)? {
                    eq.high_frequency_hz = value;
                }
                if let Some(value) = optional_i16(&options, "--eq-high-db", json)? {
                    eq.high_gain_millidecibels = value;
                }
                // A flat EQ is no EQ: storing one would make a project carry a
                // stage that costs samples and changes nothing.
                audio.eq = if eq.is_flat() { None } else { Some(eq) };
            }
            if options.flag("--clear-compressor") {
                audio.compressor = None;
            } else if compressor_flag_given(&options) {
                let mut compressor = audio.compressor.unwrap_or(CompressorSettings::DEFAULT);
                if let Some(value) = optional_i32(&options, "--compressor-threshold-db", json)? {
                    compressor.threshold_millidecibels = value;
                }
                if let Some(value) = optional_u16(&options, "--compressor-ratio", json)? {
                    compressor.ratio_hundredths = value;
                }
                if let Some(value) = optional_u16(&options, "--compressor-attack-ms", json)? {
                    compressor.attack_milliseconds = value;
                }
                if let Some(value) = optional_u16(&options, "--compressor-release-ms", json)? {
                    compressor.release_milliseconds = value;
                }
                if let Some(value) = optional_i16(&options, "--compressor-makeup-db", json)? {
                    compressor.makeup_gain_millidecibels = value;
                }
                audio.compressor = Some(compressor);
            }
            if options.flag("--clear-echo") {
                audio.echo = None;
            } else if options.value("--echo-delay-ms").is_some()
                || options.value("--echo-feedback").is_some()
                || options.value("--echo-mix").is_some()
                || options.value("--echo-damping-hz").is_some()
            {
                let mut echo = audio.echo.unwrap_or(EchoSettings::DEFAULT);
                if let Some(value) = optional_u16(&options, "--echo-delay-ms", json)? {
                    echo.delay_milliseconds = value;
                }
                if let Some(value) = optional_u16(&options, "--echo-feedback", json)? {
                    echo.feedback_hundredths = value;
                }
                if let Some(value) = optional_u16(&options, "--echo-mix", json)? {
                    echo.mix_hundredths = value;
                }
                if let Some(value) = optional_u16(&options, "--echo-damping-hz", json)? {
                    echo.damping_hz = value;
                }
                // An echo that mixes nothing is no echo: storing one would make
                // every clip pay for a two-second buffer to add silence.
                audio.echo = if echo.is_silent() { None } else { Some(echo) };
            }
            if options.flag("--clear-voice-enhance") {
                audio.voice_enhance = None;
            } else if options.value("--hum-hz").is_some()
                || options.value("--de-ess").is_some()
                || options.value("--de-reverb").is_some()
            {
                let mut voice = audio.voice_enhance.unwrap_or(VoiceEnhanceSettings::NONE);
                if let Some(value) = optional_u16(&options, "--hum-hz", json)? {
                    voice.hum_hz = value;
                }
                if let Some(value) = optional_u8(&options, "--de-ess", json)? {
                    voice.de_ess_hundredths = value;
                }
                if let Some(value) = optional_u8(&options, "--de-reverb", json)? {
                    voice.de_reverb_hundredths = value;
                }
                // Nothing engaged is no stage: storing one would make every clip
                // pay for four notches and two detectors that do nothing.
                audio.voice_enhance = if voice.is_none() { None } else { Some(voice) };
            }
            if options.flag("--clear-chorus") {
                audio.chorus = None;
            } else if options.value("--chorus-rate").is_some()
                || options.value("--chorus-depth").is_some()
                || options.value("--chorus-mix").is_some()
                || options.value("--chorus-voices").is_some()
            {
                // A partial write never resets the fields it did not name, the same
                // rule the reverb and voice stages follow.
                let mut chorus = audio.chorus.unwrap_or(or_core::ChorusSettings::DEFAULT);
                if let Some(value) = optional_u16(&options, "--chorus-rate", json)? {
                    chorus.rate_millihertz = value;
                }
                if let Some(value) = optional_u16(&options, "--chorus-depth", json)? {
                    chorus.depth_hundredths_ms = value;
                }
                if let Some(value) = optional_u16(&options, "--chorus-mix", json)? {
                    chorus.mix_hundredths = value;
                }
                if let Some(value) = optional_u8(&options, "--chorus-voices", json)? {
                    chorus.voices = value;
                }
                audio.chorus = if chorus.is_silent() {
                    None
                } else {
                    Some(chorus)
                };
            }
            if options.flag("--clear-pitch") {
                audio.pitch = None;
            } else if options.value("--pitch-semitones").is_some()
                || options.value("--pitch-mix").is_some()
                || options.value("--pitch-keep-voice").is_some()
            {
                // A partial write never resets the field it did not name, the same
                // rule every other stage follows. Semitones arrive as a whole number
                // and are stored in hundredths, so `--pitch-semitones 12` is an
                // octave and `--pitch-cents 7` would be a finer nudge the CLI does
                // not offer: an agent shifting a music bed needs semitones, and the
                // cents arithmetic belongs in the domain type.
                let mut pitch = audio.pitch.unwrap_or(PitchShiftSettings::DEFAULT);
                if let Some(value) = options.value("--pitch-semitones") {
                    let semitones = value
                        .to_str()
                        .and_then(|text| text.trim().parse::<i16>().ok());
                    let semitones = semitones.filter(|value| {
                        (*value as i32) * 100
                            <= i32::from(PitchShiftSettings::MAX_SEMITONES_HUNDREDTHS)
                            && (*value as i32) * 100
                                >= -i32::from(PitchShiftSettings::MAX_SEMITONES_HUNDREDTHS)
                    });
                    let Some(semitones) = semitones else {
                        return Err(CliError::usage(
                            json,
                            "--pitch-semitones must be a whole number of semitones between -24 and 24",
                        ));
                    };
                    pitch.semitones_hundredths = semitones.saturating_mul(100);
                }
                if let Some(value) = optional_u16(&options, "--pitch-mix", json)? {
                    pitch.mix_hundredths = value;
                }
                // A switch, and it states the whole of the correction rather than
                // flipping it: a partial write that never named this flag keeps the
                // clip's answer, the same rule every other field of the stage follows.
                if let Some(value) = optional_bool(&options, "--pitch-keep-voice", json)? {
                    pitch.preserve_formants = value;
                }
                // A shift of nothing is no stage: storing one would make every clip
                // run two read heads that do nothing at all.
                audio.pitch = if pitch.is_silent() { None } else { Some(pitch) };
            }
            if options.flag("--clear-reverb") {
                audio.reverb = None;
            } else if options.value("--reverb-decay-ms").is_some()
                || options.value("--reverb-mix").is_some()
                || options.value("--reverb-size").is_some()
                || options.value("--reverb-damping").is_some()
            {
                let mut reverb = audio.reverb.unwrap_or(ReverbSettings::DEFAULT);
                if let Some(value) = optional_u16(&options, "--reverb-decay-ms", json)? {
                    reverb.decay_milliseconds = value;
                }
                if let Some(value) = optional_u16(&options, "--reverb-mix", json)? {
                    reverb.mix_hundredths = value;
                }
                if let Some(value) = optional_u16(&options, "--reverb-size", json)? {
                    reverb.size_hundredths = value;
                }
                if let Some(value) = optional_u16(&options, "--reverb-damping", json)? {
                    reverb.damping_hundredths = value;
                }
                // A partial write never resets the fields it did not name, and a
                // mix of nothing is no stage at all.
                audio.reverb = if reverb.is_silent() {
                    None
                } else {
                    Some(reverb)
                };
            }
            if options.flag("--clear-gain-curve") {
                audio.gain_automation = None;
            } else if let Some(raw) = options
                .value("--gain-curve")
                .and_then(|value| value.to_str())
            {
                audio.gain_automation = Some(parse_automation_curve(
                    raw,
                    "--gain-curve",
                    or_core::MIN_AUDIO_GAIN_MILLIDECIBELS,
                    or_core::MAX_AUDIO_GAIN_MILLIDECIBELS,
                    json,
                )?);
            }
            if options.flag("--clear-pan-curve") {
                audio.pan_automation = None;
            } else if let Some(raw) = options
                .value("--pan-curve")
                .and_then(|value| value.to_str())
            {
                audio.pan_automation = Some(parse_automation_curve(
                    raw,
                    "--pan-curve",
                    -10_000,
                    10_000,
                    json,
                )?);
            }
            let settings = match clip.settings.clone() {
                ClipSettings::Audio(_) => ClipSettings::Audio(audio),
                ClipSettings::Visual(visual) => {
                    ClipSettings::Visual(VisualSettings { audio, ..visual })
                }
            };
            let result =
                send_clip_update(&path, attached, &clip, clip.content.clone(), settings, json)?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        "set-clip-playback" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--clip",
                    "--rate",
                    "--reversed",
                    "--frozen",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let (_, kind, clip) = find_clip_state(&path, attached, clip_id, json)?;
            let mut content = clip.content.clone();
            let mut touched = false;
            let mut timeline_duration = clip.timeline_duration;
            {
                let ClipContent::Media {
                    playback_rate,
                    reversed,
                    frozen,
                    source_range,
                    ..
                } = &mut content
                else {
                    return Err(CliError::usage(
                        json,
                        "playback settings apply to media clips",
                    ));
                };
                if let Some(value) = options.value("--rate") {
                    let rate = parse_cli_rate(
                        value
                            .to_str()
                            .ok_or_else(|| CliError::usage(json, "--rate must be valid UTF-8"))?,
                        "--rate",
                        json,
                    )?;
                    let inverse = RationalRate::new(rate.denominator(), rate.numerator())
                        .map_err(|_| CliError::usage(json, "--rate cannot be inverted"))?;
                    timeline_duration = inverse.apply(source_range.duration()).map_err(|_| {
                        CliError::usage(
                            json,
                            "--rate cannot represent this clip's source duration exactly",
                        )
                    })?;
                    *playback_rate = rate;
                    touched = true;
                }
                if let Some(value) = options.value("--reversed") {
                    *reversed = parse_bool_value(value, "--reversed", json)?;
                    touched = true;
                }
                if let Some(value) = options.value("--frozen") {
                    if kind != TrackKind::Video {
                        return Err(CliError::usage(
                            json,
                            "--frozen is available for video clips",
                        ));
                    }
                    *frozen = parse_bool_value(value, "--frozen", json)?;
                    touched = true;
                }
            }
            if !touched {
                return Err(CliError::usage(
                    json,
                    "set at least one of --rate, --reversed, or --frozen",
                ));
            }
            let settings = clip.settings.clone();
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.update",
                json!({
                    "clip_id": clip.clip_id,
                    "timeline_duration": rational_value(timeline_duration),
                    "content": serde_json::to_value(&content)
                        .expect("clip content is serializable"),
                    "settings": serde_json::to_value(&settings)
                        .expect("clip settings are serializable"),
                }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        "overview" => {
            // The whole timeline in one read: sequence settings, every track
            // with all of its clips, and the markers. Replaces reading each
            // track's clip page separately.
            let options = Options::parse(action_args, &["--project", "--attach"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let result = timeline_query(&path, attached, "timeline.overview", json!({}), json)?;
            render_timeline_overview(&result, json)
        }
        "clip" => {
            // One clip's full state (start, duration, transform, keyframes,
            // transitions, effects) without reading a whole track page.
            let options =
                Options::parse(action_args, &["--project", "--attach", "--clip"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let result = timeline_query(
                &path,
                attached,
                "timeline.clip",
                json!({"clip_id": clip_id}),
                json,
            )?;
            render_timeline_clip(&result, json)
        }
        "problems" => {
            // Read-only diagnostics: errors (missing media, same-track overlap),
            // warnings (outside canvas) and info (gaps, cross-track layering,
            // transitions). Cross-track overlap is never a defect.
            let options = Options::parse(action_args, &["--project", "--attach"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let result = timeline_query(&path, attached, "timeline.problems", json!({}), json)?;
            render_timeline_problems(&result, json)
        }
        "clips" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--track", "--offset", "--limit"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let offset = optional_usize(&options, "--offset", 0, json)?;
            let limit = optional_usize(&options, "--limit", MAX_TIMELINE_CLIP_PAGE_SIZE, json)?;
            if limit == 0 || limit > MAX_TIMELINE_CLIP_PAGE_SIZE {
                return Err(CliError::usage(
                    json,
                    format!("--limit must be 1 to {MAX_TIMELINE_CLIP_PAGE_SIZE}"),
                ));
            }
            let result = timeline_query(
                &path,
                attached,
                "timeline.clips",
                json!({"track_id": track_id, "offset": offset, "limit": limit}),
                json,
            )?;
            render_timeline_clips(&result, json)
        }
        "markers" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--offset", "--limit"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let offset = optional_usize(&options, "--offset", 0, json)?;
            let limit = optional_usize(&options, "--limit", MAX_TIMELINE_MARKER_PAGE_SIZE, json)?;
            if limit == 0 || limit > MAX_TIMELINE_MARKER_PAGE_SIZE {
                return Err(CliError::usage(
                    json,
                    format!("--limit must be 1 to {MAX_TIMELINE_MARKER_PAGE_SIZE}"),
                ));
            }
            let result = timeline_query(
                &path,
                attached,
                "timeline.markers",
                json!({"offset": offset, "limit": limit}),
                json,
            )?;
            render_timeline_markers(&result, json)
        }
        "snap" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--clip",
                    "--operation",
                    "--at",
                    "--track",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let operation = required_name(&options, "--operation", json)?;
            if !matches!(operation.as_str(), "move" | "trim-start" | "trim-end") {
                return Err(CliError::usage(
                    json,
                    "--operation must be move, trim-start, or trim-end",
                ));
            }
            let target_time =
                parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let target_track_id = match options.value("--track") {
                Some(value) => Some(parse_track_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--track must be valid UTF-8"))?,
                    json,
                )?),
                None => None,
            };
            if operation == "move" && target_track_id.is_none() {
                return Err(CliError::usage(json, "move snapping requires --track"));
            }
            if operation != "move" && target_track_id.is_some() {
                return Err(CliError::usage(
                    json,
                    "trim snapping does not accept --track",
                ));
            }
            let operation_value = match operation.as_str() {
                "move" => "move",
                "trim-start" => "trim_start",
                "trim-end" => "trim_end",
                _ => unreachable!(),
            };
            let result = timeline_query(
                &path,
                attached,
                "timeline.snap",
                json!({
                    "operation": operation_value,
                    "clip_id": clip_id,
                    "target_track_id": target_track_id,
                    "target_time": rational_value(target_time),
                }),
                json,
            )?;
            render_timeline_snap(&result, json)
        }
        "add-track" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--kind", "--id"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let kind = parse_track_kind(&required_name(&options, "--kind", json)?, json)?;
            let track_id = match options.value("--id") {
                Some(value) => parse_track_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?,
                    json,
                )?,
                None => TrackId::generate(),
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.track.add",
                json!({"track_id": track_id, "kind": kind}),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("track_id", track_id.to_string())),
            ))
        }
        "set-track-state" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--track",
                    "--locked",
                    "--visible",
                    "--muted",
                    "--solo",
                    "--gain",
                    "--pan",
                    "--bus",
                    "--send",
                    "--send-pre-fader",
                    // The same effect flags a clip takes, because a track can hold
                    // the same twelve effects the inspector offers.
                    "--brightness",
                    "--contrast",
                    "--saturation",
                    "--blur-radius",
                    "--exposure",
                    "--temperature",
                    "--tint",
                    "--vibrance",
                    "--vignette",
                    "--sharpen-amount",
                    "--sharpen-radius",
                    "--posterize-levels",
                    "--hue-rotate",
                    "--motion-blur-distance",
                    "--motion-blur-angle",
                    "--spin-blur",
                    "--zoom-blur",
                    "--glow-radius",
                    "--glow-amount",
                    "--grain-amount",
                    "--grain-size",
                    "--shadow-lift",
                    "--highlight-recover",
                    "--clarity",
                    "--clarity-radius",
                    "--pixelate",
                    "--glitch-distance",
                    "--glitch-band",
                    "--edge-detect",
                    "--sketch",
                    "--vhs-chroma",
                    "--vhs-scanlines",
                    "--bypass",
                ],
                // The effect stack flags: naming a track's grade must not require
                // rewriting the whole state, and clearing it must be one word.
                &["--clear-effects"],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let existing = timeline_track_state(&path, attached, track_id, json)?;
            // The stack starts as the track's own and `--clear-effects` clears it
            // in the shared table, at the same point in the order a clip clears
            // it: clearing first would throw away every flag beside it.
            let mut effects = existing.effects().to_vec();
            let mut bypassed = existing.bypassed();
            apply_effect_flags(&options, &mut effects, &mut bypassed, json)?;
            // The bus defaults to what the track already feeds, so adding a grade
            // does not silently un-group the track. "none" sends it back to the
            // master.
            let bus = match optional_name(&options, "--bus", json)? {
                Some(value) if value == "none" => None,
                Some(value) => Some(parse_bus_id(&value, json)?),
                None => existing.bus(),
            };
            // Every switch DEFAULTS TO WHAT THE TRACK ALREADY HAS, for the same
            // reason the bus does: a command that names one field must not reset
            // the others. `--gain` used to default to 0, so routing a track into a
            // group silently returned its fader to unity — a partial write that
            // discards the rest is the defect, even when the discarded value was
            // somebody's carefully set level.
            let state = TrackState::new(
                optional_bool(&options, "--locked", json)?.unwrap_or_else(|| existing.locked()),
                optional_bool(&options, "--visible", json)?.unwrap_or_else(|| existing.visible()),
                optional_bool(&options, "--muted", json)?.unwrap_or_else(|| existing.muted()),
                optional_bool(&options, "--solo", json)?.unwrap_or_else(|| existing.solo()),
            )
            .with_mix(
                optional_i32(&options, "--gain", json)?
                    .unwrap_or_else(|| existing.gain_millidecibels()),
                optional_i16(&options, "--pan", json)?
                    .unwrap_or_else(|| existing.pan_basis_points()),
            )
            .with_effects(effects, bypassed)
            .with_bus(bus)
            // The send defaults to what the track already had, and to a FULL send
            // when the track is joining a bus in this same call: a track routed
            // into a group is normally all the way in, and 0 would mean the group
            // hears nothing.
            .with_send_basis_points(optional_u16(&options, "--send", json)?.unwrap_or_else(|| {
                if bus.is_none() {
                    0
                } else if existing.bus() == bus {
                    existing.send_basis_points()
                } else {
                    10_000
                }
            }))
            // Where the send is taken from defaults to where it is taken from
            // now, for the same reason every switch above does: a command that
            // changes the level must not move the tap, and a command that moves
            // the tap must not change the level.
            .with_send_pre_fader(
                // Cleared when the track leaves every group: a tap is a place a
                // SEND is taken from, so a track with no send cannot have one,
                // and the state validation refuses that combination. Keeping the
                // flag would make "back to the master" a command that writes a
                // state the next read refuses.
                bus.is_some()
                    && optional_bool(&options, "--send-pre-fader", json)?
                        .unwrap_or_else(|| existing.send_is_pre_fader()),
            );
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.track.set_state",
                json!({"track_id": track_id, "state": state}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "plan" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--at", "--save", "--since"],
                &["--dead", "--segments"],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let document = or_core::load_project_file(&path)
                .map_err(|error| CliError::storage(error, json))?;
            let Some(plan) = or_core::RenderPlan::of(&document) else {
                // Two different reasons, said apart, because the next step differs: a project
                // with no rate needs one set before anything can be planned, and a project with
                // a rate but nothing on the timeline needs a clip. One sentence for both
                // ("no frame rate or no content") leaves a person who HAS set the rate reading
                // it twice. Found by running `timeline plan` on a project whose rate was set
                // and whose timeline held a track but no clip.
                let reason = if document.timeline().sequence_frame_rate().is_none() {
                    "this project has no frame rate, so there are no frames to plan: set one \
                     with `timeline set-frame-rate`"
                } else {
                    "this project's timeline holds no timed content, so there are no frames to \
                     plan: add a clip"
                };
                return Err(CliError::usage(json, reason.to_owned()));
            };
            let _ = attached;
            // A saved plan is what lets a LATER run answer "what must be drawn
            // again". Written as the plan's own JSON rather than as the human
            // report, because a reader that has to re-derive a plan from a
            // summary is a reader that can disagree with the writer.
            if let Some(raw) = options.value("--save") {
                let target = std::path::PathBuf::from(raw);
                let encoded = serde_json::to_vec_pretty(&plan)
                    .map_err(|error| CliError::operation_message(json, error.to_string()))?;
                or_core::atomic_replace_bytes(&target, &encoded)
                    .map_err(|error| CliError::storage(error, json))?;
            }
            // The frames a re-render must redo, when a previous plan is named.
            // Frames rather than clips: a clip whose settings moved but which is
            // dead on a frame changes no pixel of it.
            let dirty: Option<Vec<u64>> = match options.value("--since") {
                Some(raw) => {
                    let previous_path = std::path::PathBuf::from(raw);
                    let encoded = std::fs::read(&previous_path).map_err(|error| {
                        CliError::usage(
                            json,
                            format!(
                                "--since {} could not be read: {error}",
                                previous_path.display()
                            ),
                        )
                    })?;
                    let previous: or_core::RenderPlan =
                        serde_json::from_slice(&encoded).map_err(|error| {
                            CliError::usage(
                                json,
                                format!(
                                    "--since {} is not a plan this build wrote: {error}",
                                    previous_path.display()
                                ),
                            )
                        })?;
                    Some(previous.dirty_frames(&plan))
                }
                None => None,
            };
            let at = match options.value("--at") {
                Some(raw) => {
                    let seconds = raw.to_str().and_then(|text| text.parse::<f64>().ok());
                    match seconds {
                        Some(seconds) if seconds >= 0.0 => {
                            let frames = (seconds * f64::from(plan.frame_rate_numerator)
                                / f64::from(plan.frame_rate_denominator))
                            .round();
                            frames as u64
                        }
                        _ => {
                            return Err(CliError::usage(
                                json,
                                "--at takes a number of seconds at or above zero".to_owned(),
                            ));
                        }
                    }
                }
                None => 0,
            };
            if at >= plan.frame_count {
                return Err(CliError::usage(
                    json,
                    format!(
                        "--at {at} is past the end of this render ({} frames)",
                        plan.frame_count
                    ),
                ));
            }
            let dead_only = options.flag("--dead");
            let list_segments = options.flag("--segments");
            let clips: Vec<serde_json::Value> = plan
                .clips
                .iter()
                .filter(|clip| !dead_only || !clip.is_live())
                .map(|clip| {
                    json!({
                        "clip_id": clip.clip_id,
                        "track": clip.track,
                        "clip": clip.clip,
                        "first_frame": clip.first_frame,
                        "end_frame": clip.end_frame,
                        "dead": clip.dead.map(|reason| reason.wire_name()),
                        "why": clip.dead.map(|reason| reason.explanation()),
                    })
                })
                .collect();
            let draws: Vec<String> = plan
                .clips_for(at)
                .into_iter()
                .map(|clip| clip.clip_id.clone())
                .collect();
            Ok(if json {
                json_string(json!({
                    "schema_version": or_core::RENDER_PLAN_SCHEMA_VERSION,
                    "project": plan.project,
                    "revision": plan.revision,
                    "frame_rate": {
                        "numerator": plan.frame_rate_numerator,
                        "denominator": plan.frame_rate_denominator,
                    },
                    "frame_count": plan.frame_count,
                    // The settings that decide what every frame looks like, so a
                    // reader comparing two plans can see the one change that makes
                    // every frame differ without reading eighteen thousand frames.
                    "sequence": {
                        "shutter_basis_points": plan.sequence.shutter_basis_points,
                        "shutter": or_core::ShutterInterval::new(
                            plan.sequence.shutter_basis_points,
                        )
                        .map(|shutter| shutter.summary()),
                        "canvas": plan.sequence.canvas.map(|canvas| json!({
                            "width": canvas.width,
                            "height": canvas.height,
                        })),
                    },
                    "segment_count": plan.segments.len(),
                    "at": at,
                    "draws": draws,
                    "dead_count": plan.dead_clips().len(),
                    "clips": clips,
                    "segments": if list_segments {
                        serde_json::Value::Array(
                            plan.segments
                                .iter()
                                .map(|segment| json!({
                                    "first_frame": segment.first_frame,
                                    "end_frame": segment.end_frame,
                                    "clips": segment.clips.len(),
                                }))
                                .collect(),
                        )
                    } else {
                        serde_json::Value::Null
                    },
                    "digest": plan.digest,
                    "dirty_frame_count": dirty.as_ref().map(Vec::len),
                    "dirty_frames": dirty.as_ref().map(|frames| {
                        // The list can be the whole render, so a large answer is
                        // capped and says how many it left out rather than
                        // printing eighteen thousand numbers at a terminal.
                        let shown = frames.len().min(64);
                        json!({
                            "shown": &frames[..shown],
                            "truncated": frames.len() > shown,
                            "total": frames.len(),
                        })
                    }),
                }))
            } else {
                // The shutter and the canvas on the first line: they are what a
                // frame is EXPOSED with, and a plan that changed nothing else can
                // still dirty every frame through them.
                let sequence = match (
                    or_core::ShutterInterval::new(plan.sequence.shutter_basis_points)
                        .map(|shutter| shutter.summary())
                        .unwrap_or_else(|| "an unknown shutter".to_owned()),
                    plan.sequence.canvas,
                ) {
                    (shutter, Some(canvas)) => {
                        format!("{shutter}, canvas {}x{}", canvas.width, canvas.height)
                    }
                    (shutter, None) => format!("{shutter}, no sequence canvas"),
                };
                let mut text = format!(
                    "{} frames at {}/{} · {sequence} · {} segments · frame {} draws {} clip(s){}",
                    plan.frame_count,
                    plan.frame_rate_numerator,
                    plan.frame_rate_denominator,
                    plan.segments.len(),
                    at,
                    draws.len(),
                    if plan.dead_clips().is_empty() {
                        String::new()
                    } else {
                        format!(" · {} clip(s) draw nothing", plan.dead_clips().len())
                    }
                );
                for clip in plan
                    .clips
                    .iter()
                    .filter(|clip| !dead_only || !clip.is_live())
                {
                    text.push_str(&format!(
                        "\n  {} frames {}..{}",
                        clip.clip_id, clip.first_frame, clip.end_frame
                    ));
                    if let Some(reason) = clip.dead {
                        text.push_str(&format!(" — {}", reason.explanation()));
                    }
                }
                if list_segments {
                    for segment in &plan.segments {
                        text.push_str(&format!(
                            "\n  segment {}..{} — {} clip(s)",
                            segment.first_frame,
                            segment.end_frame,
                            segment.clips.len()
                        ));
                    }
                }
                if let Some(frames) = &dirty {
                    // Said in frames and as a share of the render, because the
                    // number that decides whether a re-render is worth starting
                    // is "how much of it", not "how many".
                    let share = if plan.frame_count == 0 {
                        "0 %".to_owned()
                    } else {
                        format!(
                            "{:.1} %",
                            100.0 * frames.len() as f64 / plan.frame_count as f64
                        )
                    };
                    text.push_str(&format!(
                        "\n{} of {} frames changed since that plan ({share})",
                        frames.len(),
                        plan.frame_count
                    ));
                }
                text
            })
        }
        "buses" => {
            let options = Options::parse(action_args, &["--project", "--attach"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let buses = timeline_buses(&path, attached, json)?;
            Ok(serde_json::to_string_pretty(&json!({
                "bus_count": buses.len(),
                "buses": buses,
            }))
            .map_err(|error| CliError::operation_message(json, error.to_string()))?)
        }
        "add-bus" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--name",
                    "--gain",
                    "--pan",
                    "--reverb-decay-ms",
                    "--reverb-mix",
                    "--reverb-size",
                    "--reverb-damping",
                    "--eq-low-hz",
                    "--eq-low-db",
                    "--eq-mid-hz",
                    "--eq-mid-db",
                    "--eq-high-hz",
                    "--eq-high-db",
                    "--compressor-threshold-db",
                    "--compressor-ratio",
                    "--noise-reduction-db",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let name = required_name(&options, "--name", json)?;
            let mut buses = timeline_buses(&path, attached, json)?;
            let reverb = match optional_u16(&options, "--reverb-decay-ms", json)? {
                Some(decay_milliseconds) => Some(ReverbSettings {
                    decay_milliseconds,
                    mix_hundredths: optional_u16(&options, "--reverb-mix", json)?.unwrap_or(2_000),
                    size_hundredths: optional_u16(&options, "--reverb-size", json)?
                        .unwrap_or(5_000),
                    damping_hundredths: optional_u16(&options, "--reverb-damping", json)?
                        .unwrap_or(4_000),
                }),
                None => None,
            };
            // An EQ or a compressor is all-or-nothing per stage: a band with no
            // level would be a stage that does nothing, so any of its values builds
            // the whole stage from the defaults plus what was given.
            let eq = if options.value("--eq-low-hz").is_some()
                || options.value("--eq-low-db").is_some()
                || options.value("--eq-mid-hz").is_some()
                || options.value("--eq-mid-db").is_some()
                || options.value("--eq-high-hz").is_some()
                || options.value("--eq-high-db").is_some()
            {
                let mut eq = EqSettings::DEFAULT;
                if let Some(value) = optional_u16(&options, "--eq-low-hz", json)? {
                    eq.low_frequency_hz = value;
                }
                if let Some(value) = optional_i16(&options, "--eq-low-db", json)? {
                    eq.low_gain_millidecibels = value.saturating_mul(100);
                }
                if let Some(value) = optional_u16(&options, "--eq-mid-hz", json)? {
                    eq.mid_frequency_hz = value;
                }
                if let Some(value) = optional_i16(&options, "--eq-mid-db", json)? {
                    eq.mid_gain_millidecibels = value.saturating_mul(100);
                }
                if let Some(value) = optional_u16(&options, "--eq-high-hz", json)? {
                    eq.high_frequency_hz = value;
                }
                if let Some(value) = optional_i16(&options, "--eq-high-db", json)? {
                    eq.high_gain_millidecibels = value.saturating_mul(100);
                }
                Some(eq)
            } else {
                None
            };
            let compressor = match optional_i16(&options, "--compressor-threshold-db", json)? {
                Some(threshold_decibels) => Some(CompressorSettings {
                    threshold_millidecibels: i32::from(threshold_decibels) * 1_000,
                    ratio_hundredths: optional_u16(&options, "--compressor-ratio", json)?
                        .unwrap_or(300),
                    ..CompressorSettings::DEFAULT
                }),
                None => None,
            };
            let stages = AudioBusStages {
                noise_reduction_decibels: optional_u32(&options, "--noise-reduction-db", json)?
                    .unwrap_or(0),
                voice_enhance: None,
                eq,
                compressor,
                echo: None,
                chorus: None,
                reverb,
            };
            buses.push(AudioBus::new(
                BusId::generate(),
                name,
                stages,
                optional_i32(&options, "--gain", json)?.unwrap_or(0),
                optional_i16(&options, "--pan", json)?.unwrap_or(0),
            ));
            set_timeline_buses(&path, attached, buses, json)
        }
        "remove-bus" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--bus"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let bus_id = parse_bus_id(&required_name(&options, "--bus", json)?, json)?;
            let mut buses = timeline_buses(&path, attached, json)?;
            let before = buses.len();
            buses.retain(|bus| bus.id() != bus_id);
            if buses.len() == before {
                return Err(CliError::usage(
                    json,
                    "no bus with that ID is on this project",
                ));
            }
            set_timeline_buses(&path, attached, buses, json)
        }
        "set-bus" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--bus",
                    "--name",
                    "--gain",
                    "--pan",
                    "--muted",
                    "--solo",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let bus_id = parse_bus_id(&required_name(&options, "--bus", json)?, json)?;
            let buses = timeline_buses(&path, attached, json)?;
            let Some(bus) = buses.iter().find(|bus| bus.id() == bus_id) else {
                return Err(CliError::usage(
                    json,
                    "no bus with that ID is on this project",
                ));
            };
            // Every field defaults to what the bus already holds, because a command
            // that names one field must change only that field: muting a group must
            // not return its fader to unity, and a rename must not unmute it. The
            // same rule `set-track-state` learned when a send zeroed a track's fader.
            let name = match options.value("--name") {
                Some(raw) => {
                    let name = raw.to_string_lossy().trim().to_owned();
                    if name.is_empty() || name.len() > or_core::AudioBus::MAX_NAME_BYTES {
                        return Err(CliError::usage(json, "--name must be 1 to 64 bytes"));
                    }
                    name
                }
                None => bus.name().to_owned(),
            };
            let updated = or_core::AudioBus::new(
                bus.id(),
                name,
                bus.stages().clone(),
                optional_i32(&options, "--gain", json)?.unwrap_or_else(|| bus.gain_millidecibels()),
                optional_i16(&options, "--pan", json)?.unwrap_or_else(|| bus.pan_basis_points()),
            )
            .with_mute_and_solo(
                optional_bool(&options, "--muted", json)?.unwrap_or_else(|| bus.muted()),
                optional_bool(&options, "--solo", json)?.unwrap_or_else(|| bus.solo()),
            );
            let buses = buses
                .into_iter()
                .map(|existing| {
                    if existing.id() == bus_id {
                        updated.clone()
                    } else {
                        existing
                    }
                })
                .collect();
            set_timeline_buses(&path, attached, buses, json)
        }
        "sequences" => {
            let options = Options::parse(action_args, &["--project", "--attach"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let sequences = project_sequences(&path, attached, json)?;
            if json {
                let rows: Vec<serde_json::Value> = sequences
                    .iter()
                    .map(|sequence| {
                        json!({
                            "id": sequence.id.to_string(),
                            "name": sequence.name,
                            "tracks": sequence.tracks,
                            "clips": sequence.clips,
                        })
                    })
                    .collect();
                return Ok(serde_json::to_string_pretty(&json!({ "sequences": rows }))
                    .expect("a sequence list is serialisable"));
            }
            if sequences.is_empty() {
                return Ok("no sequences".to_owned());
            }
            let mut text = String::new();
            for sequence in &sequences {
                text.push_str(&format!(
                    "{}  {}  {} track(s), {} clip(s)\n",
                    sequence.id, sequence.name, sequence.tracks, sequence.clips
                ));
            }
            Ok(text.trim_end().to_owned())
        }
        "sequence-timeline" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--id"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let sequence_id = required_name(&options, "--id", json)?
                .parse::<SequenceId>()
                .map_err(|_| CliError::usage(json, "--id must be a sequence ID"))?;
            let result = timeline_query(
                &path,
                attached,
                "project.sequence.timeline",
                json!({ "sequence_id": sequence_id }),
                json,
            )?;
            render_timeline_sequence_timeline(&result, json)
        }
        "add-sequence" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--name",
                    "--rate",
                    "--canvas",
                    "--id",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let name = required_name(&options, "--name", json)?;
            let sequence_id = match options.value("--id") {
                Some(value) => value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?
                    .parse::<SequenceId>()
                    .map_err(|_| CliError::usage(json, "--id must be a sequence ID"))?,
                None => SequenceId::generate(),
            };
            let frame_rate = match options.value("--rate") {
                Some(value) => parse_cli_rate(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--rate must be valid UTF-8"))?,
                    "--rate",
                    json,
                )?,
                None => RationalRate::new(24, 1)
                    .map_err(|_| CliError::usage(json, "--rate must be an exact positive rate"))?,
            };
            let canvas = match options.value("--canvas") {
                Some(value) => parse_cli_canvas(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--canvas must be valid UTF-8"))?,
                    json,
                )?,
                None => SequenceCanvas::new(1920, 1080).expect("the default canvas is valid"),
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequences.create",
                json!({
                    "sequence_id": sequence_id,
                    "name": name,
                    "frame_rate": frame_rate,
                    "canvas": canvas,
                }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("sequence_id", sequence_id.to_string())),
            ))
        }
        "insert-compound" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--track",
                    "--sequence",
                    "--at",
                    "--duration",
                    "--id",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let sequence_id = required_name(&options, "--sequence", json)?
                .parse::<SequenceId>()
                .map_err(|_| CliError::usage(json, "--sequence must be a sequence ID"))?;
            let timeline_start =
                parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let timeline_duration = parse_cli_rational(
                &required_name(&options, "--duration", json)?,
                "--duration",
                json,
            )?;
            let clip_id = match options.value("--id") {
                Some(value) => parse_clip_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?,
                    json,
                )?,
                None => ClipId::generate(),
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.insert_content",
                json!({
                    "clip_id": clip_id,
                    "track_id": track_id,
                    "timeline_start": rational_value(timeline_start),
                    "timeline_duration": rational_value(timeline_duration),
                    "content": { "type": "compound", "sequence": sequence_id },
                    "settings": {
                        "kind": "visual",
                        "value": VisualSettings::default(),
                    },
                }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        "in-sequence" => {
            // One verb rather than a second family of verbs, because a sequence IS a
            // timeline and its edits are the timeline's own: `--do` names the command
            // and `--arguments` is the payload that command already documents. A new
            // timeline verb is usable here the day it exists, and there is no second
            // copy of its rules to keep in step.
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--id",
                    "--do",
                    "--arguments",
                    "--input",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let sequence_id = required_name(&options, "--id", json)?
                .parse::<SequenceId>()
                .map_err(|_| CliError::usage(json, "--id must be a sequence ID"))?;
            let command_id = required_name(&options, "--do", json)?;
            let arguments = match options.value("--arguments") {
                Some(value) => {
                    let text = value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--arguments must be valid UTF-8"))?;
                    serde_json::from_str::<Value>(text)
                        .map_err(|_| CliError::usage(json, "--arguments must be a JSON object"))?
                }
                None => match options.value("--input") {
                    Some(value) => {
                        let file = Path::new(value);
                        let text = std::fs::read_to_string(file).map_err(|error| {
                            CliError::usage(json, format!("--input could not be read: {error}"))
                        })?;
                        serde_json::from_str::<Value>(&text)
                            .map_err(|_| CliError::usage(json, "--input must hold a JSON object"))?
                    }
                    None => Value::Object(serde_json::Map::new()),
                },
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequences.command",
                // No `schema_version`: the inner call is this build calling its own
                // dispatch table, so the version the table publishes IS the version.
                // Stating one here would mean the CLI carried a copy of a number the
                // core already knows, and would go stale the day a descriptor moves.
                json!({
                    "sequence_id": sequence_id,
                    "command": {
                        "command_id": command_id,
                        "arguments": arguments,
                    },
                }),
                json,
            )
            .map_err(|error| error.naming_sequence_command(&command_id))?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("sequence_id", sequence_id.to_string())),
            ))
        }
        "remove-sequence" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--id"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let sequence_id = required_name(&options, "--id", json)?
                .parse::<SequenceId>()
                .map_err(|_| CliError::usage(json, "--id must be a sequence ID"))?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequences.remove",
                json!({ "sequence_id": sequence_id }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "rename-sequence" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--id", "--name"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let sequence_id = required_name(&options, "--id", json)?
                .parse::<SequenceId>()
                .map_err(|_| CliError::usage(json, "--id must be a sequence ID"))?;
            let name = required_name(&options, "--name", json)?.to_owned();
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.sequences.rename",
                json!({ "sequence_id": sequence_id, "name": name }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "shaders" => {
            let options = Options::parse(action_args, &["--project", "--attach"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let result = timeline_query(&path, attached, "project.shaders", json!({}), json)?;
            let shaders = result.project_shaders.clone().unwrap_or_default();
            if json {
                return serde_json::to_string_pretty(&json!({ "shaders": shaders }))
                    .map_err(|error| CliError::operation_message(json, error.to_string()));
            }
            if shaders.is_empty() {
                return Ok("no shaders".to_owned());
            }
            let mut lines = String::new();
            for shader in &shaders {
                lines.push_str(&format!(
                    "{}  {}  {} byte(s)\n",
                    shader.id,
                    shader.name,
                    shader.source.len()
                ));
            }
            Ok(lines)
        }
        "add-shader" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--name", "--source", "--id"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let name = required_name(&options, "--name", json)?;
            let source = read_shader_source(&required_name(&options, "--source", json)?, json)?;
            let shader_id = match options.value("--id") {
                Some(value) => parse_shader_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?,
                    json,
                )?,
                None => ShaderId::generate(),
            };
            let result = timeline_mutation(
                &path,
                attached,
                "shader.add",
                json!({ "shader_id": shader_id, "name": name, "source": source }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("shader_id", shader_id.to_string())),
            ))
        }
        "set-shader" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--id", "--name", "--source"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let shader_id = parse_shader_id(&required_name(&options, "--id", json)?, json)?;
            let name = required_name(&options, "--name", json)?;
            let source = read_shader_source(&required_name(&options, "--source", json)?, json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "shader.update",
                json!({ "shader_id": shader_id, "name": name, "source": source }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("shader_id", shader_id.to_string())),
            ))
        }
        "remove-shader" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--id"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let shader_id = parse_shader_id(&required_name(&options, "--id", json)?, json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "shader.remove",
                json!({ "shader_id": shader_id }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "detect-beats" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--media",
                    "--detector",
                    "--sensitivity",
                    "--min-confidence",
                    "--markers",
                    "--offset",
                ],
                &[],
                json,
            )?;
            let output = super::beats::timeline_detect_beats(&options, json)?;
            Ok(output)
        }
        "add-marker" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--at", "--label", "--id"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let timeline_time =
                parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let label = required_name(&options, "--label", json)?;
            let marker_id = match options.value("--id") {
                Some(value) => parse_marker_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?,
                    json,
                )?,
                None => MarkerId::generate(),
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.marker.add",
                json!({
                    "marker_id": marker_id,
                    "timeline_time": rational_value(timeline_time),
                    "label": label,
                }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("marker_id", marker_id.to_string())),
            ))
        }
        "move-marker" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--id", "--to"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let marker_id = parse_marker_id(&required_name(&options, "--id", json)?, json)?;
            let timeline_time =
                parse_cli_rational(&required_name(&options, "--to", json)?, "--to", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.marker.move",
                json!({"marker_id": marker_id, "timeline_time": rational_value(timeline_time)}),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("marker_id", marker_id.to_string())),
            ))
        }
        "rename-marker" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--id", "--label"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let marker_id = parse_marker_id(&required_name(&options, "--id", json)?, json)?;
            let label = required_name(&options, "--label", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.marker.rename",
                json!({"marker_id": marker_id, "label": label}),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("marker_id", marker_id.to_string())),
            ))
        }
        "delete-marker" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--id"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let marker_id = parse_marker_id(&required_name(&options, "--id", json)?, json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.marker.delete",
                json!({"marker_id": marker_id}),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("marker_id", marker_id.to_string())),
            ))
        }
        "remove-track" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--track"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.track.remove",
                json!({"track_id": track_id}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "insert-clip" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--track",
                    "--media",
                    "--at",
                    "--source-start",
                    "--duration",
                    "--id",
                    "--mode",
                    "--overwrite-split-id",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let media_id_text = required_name(&options, "--media", json)?;
            let media_id = media_id_text
                .parse::<MediaId>()
                .ok()
                .filter(|id| id.to_string() == media_id_text)
                .ok_or_else(|| {
                    CliError::usage(json, "--media must be a canonical lowercase UUIDv4")
                })?;
            let timeline_start =
                parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let source_start = parse_cli_rational(
                &required_name(&options, "--source-start", json)?,
                "--source-start",
                json,
            )?;
            let duration = parse_cli_rational(
                &required_name(&options, "--duration", json)?,
                "--duration",
                json,
            )?;
            let clip_id = match options.value("--id") {
                Some(value) => parse_clip_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?,
                    json,
                )?,
                None => ClipId::generate(),
            };
            // The edit mode is an explicit input; `insert` stays the default so
            // every existing script keeps its meaning.
            let mode = match options.value("--mode") {
                None => "insert",
                Some(value) => match value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--mode must be valid UTF-8"))?
                {
                    "insert" => "insert",
                    "overwrite" => "overwrite",
                    _ => {
                        return Err(CliError::usage(json, "--mode must be insert or overwrite"));
                    }
                },
            };
            let overwrite_split_clip_id = match options.value("--overwrite-split-id") {
                Some(value) => Some(parse_clip_id(
                    value.to_str().ok_or_else(|| {
                        CliError::usage(json, "--overwrite-split-id must be valid UTF-8")
                    })?,
                    json,
                )?),
                None => None,
            };
            let mut arguments = json!({
                "clip_id": clip_id,
                "track_id": track_id,
                "media_id": media_id,
                "timeline_start": rational_value(timeline_start),
                "source_range": {
                    "start": rational_value(source_start),
                    "duration": rational_value(duration),
                },
                "mode": mode,
            });
            if let Some(split_clip_id) = overwrite_split_clip_id {
                arguments["overwrite_split_clip_id"] = json!(split_clip_id);
            }
            let result =
                timeline_mutation(&path, attached, "timeline.clip.insert", arguments, json)?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        "import-captions" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--file"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let file = options
                .optional_path("--file")
                .ok_or_else(|| CliError::usage(json, "--file requires a subtitle path"))?;
            let bytes = std::fs::read(&file).map_err(|error| {
                CliError::new(
                    3,
                    json,
                    "application",
                    "CAPTION_FILE_UNREADABLE",
                    format!("The subtitle file could not be read: {error}"),
                )
            })?;
            let plan = parse_caption_file(&bytes).map_err(|error| {
                CliError::new(3, json, "application", error.code(), error.to_string())
            })?;
            let track_id = TrackId::generate();
            let imported = plan.captions.len();
            let clips = plan
                .captions
                .into_iter()
                .map(|caption| TimelineClipState {
                    clip_id: ClipId::generate(),
                    timeline_start: caption.start,
                    timeline_duration: caption.duration,
                    content: ClipContent::Caption {
                        text: caption.text,
                        formatting: TextFormatting::default(),
                    },
                    link: None,
                    settings: ClipSettings::Visual(VisualSettings::default()),
                })
                .collect::<Vec<_>>();
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.captions.import",
                json!({"track_id": track_id, "clips": clips}),
                json,
            )?;
            if json {
                Ok(json_string(json!({
                    "imported": imported,
                    "track_id": track_id,
                    "cues_with_formatting_loss": plan.cues_with_formatting_loss,
                    "empty_cues_skipped": plan.empty_cues_skipped,
                    "command": result,
                })))
            } else {
                Ok(format!(
                    "Imported {imported} captions into a new caption track at revision {}.",
                    result.after_revision
                ))
            }
        }
        "insert-text" | "insert-caption" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--track",
                    "--at",
                    "--duration",
                    "--text",
                    "--id",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let timeline_start =
                parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let duration = parse_cli_rational(
                &required_name(&options, "--duration", json)?,
                "--duration",
                json,
            )?;
            let text = required_name(&options, "--text", json)?;
            let clip_id = match options.value("--id") {
                Some(value) => parse_clip_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?,
                    json,
                )?,
                None => ClipId::generate(),
            };
            let content = if action == "insert-text" {
                ClipContent::Text {
                    text,
                    formatting: TextFormatting::default(),
                }
            } else {
                ClipContent::Caption {
                    text,
                    formatting: TextFormatting::default(),
                }
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.insert_content",
                json!({
                    "clip_id": clip_id,
                    "track_id": track_id,
                    "timeline_start": rational_value(timeline_start),
                    "timeline_duration": rational_value(duration),
                    "content": content,
                    "settings": ClipSettings::Visual(VisualSettings::default()),
                }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", clip_id.to_string())),
            ))
        }
        "set-text" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--track",
                    "--clip",
                    "--text",
                    "--duration",
                    "--font",
                    "--size-pt",
                    "--weight",
                    "--align",
                    "--color",
                    "--anchor",
                    "--offset-x",
                    "--offset-y",
                    "--opacity",
                    "--background",
                    "--background-padding",
                    "--background-opacity",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            // The clip is found by paging the whole track, not by reading the
            // first page. A caption track in a long film holds one clip per
            // subtitle sentence, and `MAX_TIMELINE_CLIP_PAGE_SIZE` is 100: a
            // caller that styled only page 0 silently restyled the first 100
            // cues and reported nothing about the rest, which is why the
            // production script had to split a 124-cue narration into tracks of
            // 100.
            let clip = find_clip_on_track(&path, attached, track_id, clip_id, json)?;
            let (mut text, mut formatting, is_caption) = match &clip.content {
                ClipContent::Text { text, formatting } => (text.clone(), *formatting, false),
                ClipContent::Caption { text, formatting } => (text.clone(), *formatting, true),
                ClipContent::Media { .. } | ClipContent::Compound { .. } => {
                    return Err(CliError::usage(
                        json,
                        "set-text needs a title or caption clip",
                    ));
                }
            };
            if let Some(value) = options.value("--text") {
                text = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--text must be valid UTF-8"))?
                    .to_owned();
            }
            if let Some(value) = options.value("--font") {
                let name = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--font must be valid UTF-8"))?;
                formatting.font = match name {
                    "inter" => FontIdentity::BundledInter,
                    "be-vietnam-pro" => FontIdentity::BeVietnamPro,
                    _ => {
                        return Err(CliError::usage(
                            json,
                            "--font must be inter or be-vietnam-pro",
                        ));
                    }
                };
            }
            if let Some(value) = options.value("--size-pt") {
                let points = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--size-pt must be valid UTF-8"))?
                    .parse::<f64>()
                    .map_err(|_| CliError::usage(json, "--size-pt must be a number"))?;
                if !(4.0..=256.0).contains(&points) {
                    return Err(CliError::usage(json, "--size-pt must be 4..256"));
                }
                formatting.size_milli_points = (points * 1000.0).round() as u32;
            }
            if let Some(value) = options.value("--weight") {
                let name = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--weight must be valid UTF-8"))?;
                formatting.weight = match name {
                    "regular" => TextWeight::Regular,
                    "medium" => TextWeight::Medium,
                    "semibold" => TextWeight::Semibold,
                    "bold" => TextWeight::Bold,
                    _ => {
                        return Err(CliError::usage(
                            json,
                            "--weight must be regular, medium, semibold or bold",
                        ));
                    }
                };
            }
            if let Some(value) = options.value("--align") {
                let name = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--align must be valid UTF-8"))?;
                formatting.alignment = match name {
                    "left" => TextAlignment::Start,
                    "center" => TextAlignment::Center,
                    "right" => TextAlignment::End,
                    _ => {
                        return Err(CliError::usage(
                            json,
                            "--align must be left, center or right",
                        ));
                    }
                };
            }
            if let Some(value) = options.value("--color") {
                formatting.color = parse_text_color(value, json)?;
            }
            if let Some(value) = options.value("--anchor") {
                let name = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--anchor must be valid UTF-8"))?;
                formatting.anchor = match name {
                    "top" => TextVerticalAnchor::Top,
                    "center" => TextVerticalAnchor::Center,
                    "bottom" => TextVerticalAnchor::Bottom,
                    _ => {
                        return Err(CliError::usage(
                            json,
                            "--anchor must be top, center or bottom",
                        ));
                    }
                };
            }
            if let Some(value) = options.value("--offset-x") {
                formatting.offset_x_basis_points = parse_i16(value, "--offset-x", json)?;
            }
            if let Some(value) = options.value("--offset-y") {
                formatting.offset_y_basis_points = parse_i16(value, "--offset-y", json)?;
            }
            if let Some(value) = options.value("--opacity") {
                formatting.opacity_basis_points = parse_u16(value, "--opacity", json)?;
                if formatting.opacity_basis_points > 10_000 {
                    return Err(CliError::usage(json, "--opacity must be 0..10000"));
                }
            }
            if let Some(value) = options.value("--background") {
                let name = value
                    .to_str()
                    .ok_or_else(|| CliError::usage(json, "--background must be valid UTF-8"))?;
                if name == "none" {
                    formatting.background = None;
                } else {
                    let color = parse_text_color(value, json)?;
                    let padding = match options.value("--background-padding") {
                        Some(padding) => parse_u32(padding, "--background-padding", json)?,
                        None => formatting
                            .background
                            .map_or(8_000, |background| background.padding_milli_points),
                    };
                    formatting.background = Some(TextBackground {
                        color,
                        padding_milli_points: padding,
                    });
                }
            }
            if let Some(value) = options.value("--background-opacity") {
                let alpha = parse_u16(value, "--background-opacity", json)?;
                if alpha > 255 {
                    return Err(CliError::usage(json, "--background-opacity must be 0..255"));
                }
                if let Some(background) = formatting.background.as_mut() {
                    background.color.alpha = alpha as u8;
                }
            }
            let duration = match options.value("--duration") {
                Some(value) => parse_cli_rational(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--duration must be valid UTF-8"))?,
                    "--duration",
                    json,
                )?,
                None => clip.timeline_duration,
            };
            let content = if is_caption {
                ClipContent::Caption { text, formatting }
            } else {
                ClipContent::Text { text, formatting }
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.update",
                json!({
                    "clip_id": clip_id,
                    "timeline_duration": rational_value(duration),
                    "content": content,
                    "settings": clip.settings,
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "move-clip" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--track", "--at"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let timeline_start =
                parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.move",
                json!({
                    "clip_id": clip_id,
                    "track_id": track_id,
                    "timeline_start": rational_value(timeline_start),
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "trim-clip" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--edge", "--to"],
                &["--ripple"],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let edge = required_name(&options, "--edge", json)?;
            if !matches!(edge.as_str(), "start" | "end") {
                return Err(CliError::usage(json, "--edge must be start or end"));
            }
            let timeline_time =
                parse_cli_rational(&required_name(&options, "--to", json)?, "--to", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.trim",
                json!({
                    "clip_id": clip_id,
                    "edge": edge,
                    "timeline_time": rational_value(timeline_time),
                    // Opt-in: absent means the plain trim meaning, unchanged.
                    "ripple": options.has_flag("--ripple"),
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "resize-clip" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--edge", "--to"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let edge = required_name(&options, "--edge", json)?;
            if !matches!(edge.as_str(), "start" | "end") {
                return Err(CliError::usage(json, "--edge must be start or end"));
            }
            let timeline_time =
                parse_cli_rational(&required_name(&options, "--to", json)?, "--to", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.resize",
                json!({
                    "clip_id": clip_id,
                    "edge": edge,
                    "timeline_time": rational_value(timeline_time),
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "move-track" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--id", "--to"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--id", json)?, json)?;
            let to_index = required_name(&options, "--to", json)?
                .parse::<usize>()
                .map_err(|_| CliError::usage(json, "--to must be a non-negative index"))?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.track.move",
                json!({
                    "track_id": track_id,
                    "to_index": to_index,
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "slip-clip" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--delta"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let delta =
                parse_cli_rational(&required_name(&options, "--delta", json)?, "--delta", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.slip",
                json!({
                    "clip_id": clip_id,
                    "delta": rational_value(delta),
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "roll-clip" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--delta"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let delta =
                parse_cli_rational(&required_name(&options, "--delta", json)?, "--delta", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.roll",
                json!({
                    "clip_id": clip_id,
                    "delta": rational_value(delta),
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "slide-clip" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--delta"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let delta =
                parse_cli_rational(&required_name(&options, "--delta", json)?, "--delta", json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.slide",
                json!({
                    "clip_id": clip_id,
                    "delta": rational_value(delta),
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "split-clip" => {
            let options = Options::parse(
                action_args,
                &["--project", "--attach", "--clip", "--at", "--id"],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let timeline_time =
                parse_cli_rational(&required_name(&options, "--at", json)?, "--at", json)?;
            let new_clip_id = match options.value("--id") {
                Some(value) => parse_clip_id(
                    value
                        .to_str()
                        .ok_or_else(|| CliError::usage(json, "--id must be valid UTF-8"))?,
                    json,
                )?,
                None => ClipId::generate(),
            };
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.split",
                json!({
                    "clip_id": clip_id,
                    "new_clip_id": new_clip_id,
                    "timeline_time": rational_value(timeline_time),
                }),
                json,
            )?;
            Ok(render_timeline_command(
                &result,
                attached,
                json,
                Some(("clip_id", new_clip_id.to_string())),
            ))
        }
        "ripple-delete-clip" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--clip"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.ripple_delete",
                json!({"clip_id": clip_id}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "duck-clip" => {
            let options = Options::parse(
                action_args,
                &[
                    "--project",
                    "--attach",
                    "--track",
                    "--clip",
                    "--voice-track",
                    "--duck-db",
                ],
                &[],
                json,
            )?;
            let (path, attached) = media_project_path(&options, json)?;
            let track_id = parse_track_id(&required_name(&options, "--track", json)?, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let voice_track_id =
                parse_track_id(&required_name(&options, "--voice-track", json)?, json)?;
            let duck_db = match options.value("--duck-db") {
                Some(value) => value
                    .to_str()
                    .and_then(|text| text.parse::<i32>().ok())
                    .ok_or_else(|| CliError::usage(json, "--duck-db must be a whole dB value"))?,
                None => -12,
            };
            if !(-40..=-1).contains(&duck_db) {
                return Err(CliError::usage(
                    json,
                    "--duck-db must be between -40 and -1",
                ));
            }
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.duck",
                json!({
                    "track_id": track_id,
                    "clip_id": clip_id,
                    "voice_track_id": voice_track_id,
                    "duck_millidecibels": duck_db * 1000,
                }),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        "delete-clip" => {
            let options =
                Options::parse(action_args, &["--project", "--attach", "--clip"], &[], json)?;
            let (path, attached) = media_project_path(&options, json)?;
            let clip_id = parse_clip_id(&required_name(&options, "--clip", json)?, json)?;
            let result = timeline_mutation(
                &path,
                attached,
                "timeline.clip.delete",
                json!({"clip_id": clip_id}),
                json,
            )?;
            Ok(render_timeline_command(&result, attached, json, None))
        }
        _ => Err(CliError::usage(
            json,
            format!(
                "unknown timeline action; expected {}",
                join_actions(TIMELINE_ACTIONS)
            ),
        )),
    }
}

fn render_timeline_tracks(result: &QueryResult, json: bool) -> Result<String, CliError> {
    let tracks = result
        .timeline_tracks_v2
        .as_ref()
        .ok_or_else(|| CliError::operation_message(json, "timeline.tracks returned no tracks"))?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("timeline track result is serializable"),
        ));
    }
    let mut lines = vec![format!(
        "Tracks at revision {}:",
        result.summary.project_revision
    )];
    if tracks.is_empty() {
        lines.push("No tracks.".to_owned());
    } else {
        lines.extend(tracks.iter().map(|track| {
            let kind = match track.kind {
                TrackKind::Video => "video",
                TrackKind::Audio => "audio",
                TrackKind::Text => "text",
                TrackKind::Caption => "caption",
            };
            format!(
                "{} {} ({} clips, locked={}, visible={}, muted={}, solo={})",
                track.track_id,
                kind,
                track.clip_count,
                track.state.locked(),
                track.state.visible(),
                track.state.muted(),
                track.state.solo(),
            )
        }));
    }
    Ok(lines.join("\n"))
}

/// Renders the whole-timeline `timeline.overview` answer.
fn render_timeline_overview(result: &QueryResult, json: bool) -> Result<String, CliError> {
    let overview = result.timeline_overview.as_ref().ok_or_else(|| {
        CliError::operation_message(json, "timeline.overview returned no overview")
    })?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("timeline overview result is serializable"),
        ));
    }
    let mut lines = vec![format!(
        "Timeline overview at revision {}: {} track(s), {} marker(s)",
        result.summary.project_revision,
        overview.tracks.len(),
        overview.markers.len()
    )];
    if let Some((w, h)) = overview.canvas_width.zip(overview.canvas_height) {
        lines.push(format!("Canvas: {w}x{h}"));
    }
    if let Some(rate) = overview.frame_rate {
        lines.push(format!(
            "Frame rate: {}/{}",
            rate.numerator(),
            rate.denominator()
        ));
    }
    if let Some(duration) = overview.duration {
        lines.push(format!(
            "Duration: {}/{} s",
            duration.numerator(),
            duration.denominator()
        ));
    }
    for track in &overview.tracks {
        lines.push(format!(
            "Track {} ({:?}) — {} clip(s)",
            track.track_id,
            track.kind,
            track.clips.len()
        ));
        for clip in &track.clips {
            lines.push(format!("  {}", clip_line(clip)));
        }
    }
    Ok(lines.join("\n"))
}

/// Renders the single `timeline.clip` answer.
fn render_timeline_clip(result: &QueryResult, json: bool) -> Result<String, CliError> {
    let view = result
        .timeline_clip
        .as_ref()
        .ok_or_else(|| CliError::operation_message(json, "timeline.clip returned no clip"))?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("timeline clip result is serializable"),
        ));
    }
    Ok(format!(
        "{} (track {}) at revision {}",
        clip_line(&view.clip),
        view.track_id,
        result.summary.project_revision
    ))
}

/// Renders the grouped `timeline.problems` answer: errors, warnings, info.
fn render_timeline_problems(result: &QueryResult, json: bool) -> Result<String, CliError> {
    let problems = result.timeline_problems.as_ref().ok_or_else(|| {
        CliError::operation_message(json, "timeline.problems returned no problems")
    })?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("timeline problems result is serializable"),
        ));
    }
    let mut lines = vec![format!(
        "Timeline problems at revision {}: {} errors, {} warnings, {} info",
        result.summary.project_revision,
        problems.errors.len(),
        problems.warnings.len(),
        problems.info.len()
    )];
    for (label, entries) in [
        ("ERROR", &problems.errors),
        ("WARNING", &problems.warnings),
        ("INFO", &problems.info),
    ] {
        for problem in entries {
            lines.push(format!("{label} {}: {}", problem.code, problem.message));
        }
    }
    Ok(lines.join("\n"))
}

fn render_timeline_clips(result: &QueryResult, json: bool) -> Result<String, CliError> {
    let page = result
        .timeline_clip_page_v2
        .as_ref()
        .ok_or_else(|| CliError::operation_message(json, "timeline.clips returned no clip page"))?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("timeline clip result is serializable"),
        ));
    }
    let mut lines = vec![format!(
        "Clips on {} at revision {} ({} total, offset {}, limit {}):",
        page.track_id, result.summary.project_revision, page.total_count, page.offset, page.limit
    )];
    if page.items.is_empty() {
        lines.push("No clips in this page.".to_owned());
    } else {
        lines.extend(page.items.iter().map(clip_line));
    }
    if let Some(next_offset) = page.next_offset {
        lines.push(format!("Next offset: {next_offset}"));
    }
    Ok(lines.join("\n"))
}

/// One clip as a text line, shared by the root timeline and a held sequence.
///
/// The two surfaces answer different queries, and a sequence's clips used to be drawn
/// only by the window; a CLI that printed a different shape for the same clip would be
/// a second description of it.
fn clip_line(clip: &TimelineClipState) -> String {
    match &clip.content {
        ClipContent::Media {
            media_id,
            source_range,
            playback_rate: _,
            reversed: _,
            frozen: _,
        } => format!(
            "{} media={} at={} source={} duration={}",
            clip.clip_id,
            media_id,
            format_cli_rational(clip.timeline_start),
            format_cli_rational(source_range.start()),
            format_cli_rational(clip.timeline_duration)
        ),
        ClipContent::Text { text, .. } => format!(
            "{} text={:?} at={} duration={}",
            clip.clip_id,
            text,
            format_cli_rational(clip.timeline_start),
            format_cli_rational(clip.timeline_duration)
        ),
        ClipContent::Caption { text, .. } => format!(
            "{} caption={:?} at={} duration={}",
            clip.clip_id,
            text,
            format_cli_rational(clip.timeline_start),
            format_cli_rational(clip.timeline_duration)
        ),
        ClipContent::Compound { sequence_id } => format!(
            "{} compound={} at={} duration={}",
            clip.clip_id,
            sequence_id,
            format_cli_rational(clip.timeline_start),
            format_cli_rational(clip.timeline_duration)
        ),
    }
}

/// One held sequence, whole: the settings a renderer reads plus every track and clip.
///
/// `or timeline sequences` answers a SUMMARY (name, how many tracks, how many clips) and
/// `project.sequence.timeline` — the query the drill-in panel uses — had no verb at all,
/// so a caller could create a sequence, add a track inside it and fill it, and then had no
/// way to read back what it had built. `or timeline in-sequence --help` names the 26 verbs
/// a sequence accepts; this is the read that closes the loop around them.
fn render_timeline_sequence_timeline(result: &QueryResult, json: bool) -> Result<String, CliError> {
    let sequence = result.sequence_timeline.as_ref().ok_or_else(|| {
        CliError::operation_message(json, "project.sequence.timeline returned no sequence")
    })?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("a sequence timeline is serializable"),
        ));
    }
    let rate = sequence
        .sequence_frame_rate
        .map(format_cli_rate)
        .unwrap_or_else(|| "unset".to_owned());
    let canvas = sequence
        .sequence_canvas
        .map(|canvas| format!("{}x{}", canvas.width(), canvas.height()))
        .unwrap_or_else(|| "unset".to_owned());
    let mut lines = vec![format!(
        "Sequence {} \"{}\" at revision {}:",
        sequence.sequence_id, sequence.name, result.summary.project_revision
    )];
    lines.push(format!(
        "Frame rate: {rate}; canvas: {canvas}; {}",
        sequence.shutter.summary()
    ));
    if sequence.markers.is_empty() {
        lines.push("No markers.".to_owned());
    } else {
        lines.push(format!("{} marker(s):", sequence.markers.len()));
        lines.extend(sequence.markers.iter().map(|marker| {
            format!(
                "  {} at={} label={}",
                marker.marker_id,
                format_cli_rational(marker.timeline_time),
                marker.label
            )
        }));
    }
    if sequence.tracks.is_empty() {
        lines.push("No tracks.".to_owned());
    } else {
        for track in &sequence.tracks {
            let kind = match track.kind {
                TrackKind::Video => "video",
                TrackKind::Audio => "audio",
                TrackKind::Text => "text",
                TrackKind::Caption => "caption",
            };
            lines.push(format!(
                "{} {} ({} clips, locked={}, visible={}, muted={}, solo={})",
                track.track_id,
                kind,
                track.clips.len(),
                track.state.locked(),
                track.state.visible(),
                track.state.muted(),
                track.state.solo(),
            ));
            lines.extend(
                track
                    .clips
                    .iter()
                    .map(|clip| format!("  {}", clip_line(clip))),
            );
        }
    }
    Ok(lines.join("\n"))
}

fn render_timeline_markers(result: &QueryResult, json: bool) -> Result<String, CliError> {
    let page = result.timeline_marker_page.as_ref().ok_or_else(|| {
        CliError::operation_message(json, "timeline.markers returned no marker page")
    })?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("timeline marker result is serializable"),
        ));
    }
    let mut lines = vec![format!(
        "Markers at revision {} ({} total, offset {}, limit {}):",
        result.summary.project_revision, page.total_count, page.offset, page.limit
    )];
    if page.items.is_empty() {
        lines.push("No markers in this page.".to_owned());
    } else {
        lines.extend(page.items.iter().map(|marker| {
            format!(
                "{} at={} label={}",
                marker.marker_id,
                format_cli_rational(marker.timeline_time),
                marker.label
            )
        }));
    }
    if let Some(next_offset) = page.next_offset {
        lines.push(format!("Next offset: {next_offset}"));
    }
    Ok(lines.join("\n"))
}

fn render_timeline_sequence_settings(result: &QueryResult, json: bool) -> Result<String, CliError> {
    let settings = result.timeline_sequence_settings.as_ref().ok_or_else(|| {
        CliError::operation_message(json, "timeline.sequence.settings returned no settings")
    })?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("timeline sequence settings are serializable"),
        ));
    }
    let rate = settings
        .sequence_frame_rate
        .map(format_cli_rate)
        .unwrap_or_else(|| "unset".to_owned());
    // The shutter rides on the frame-rate line rather than taking one of its own:
    // it is a property of how each frame is exposed, and a reader who asked for
    // the sequence settings wants both in one line they can scan.
    Ok(format!(
        "Sequence frame rate: {rate} (revision {}), {}",
        result.summary.project_revision,
        settings.shutter.summary()
    ))
}

fn render_timeline_snap(result: &QueryResult, json: bool) -> Result<String, CliError> {
    let snap = result
        .timeline_snap
        .as_ref()
        .ok_or_else(|| CliError::operation_message(json, "timeline.snap returned no result"))?;
    if json {
        return Ok(json_string(
            serde_json::to_value(result).expect("timeline snap result is serializable"),
        ));
    }
    let target = match snap.target_kind {
        or_core::TimelineSnapTargetKind::None => "none".to_owned(),
        or_core::TimelineSnapTargetKind::TimelineZero => "timeline_zero".to_owned(),
        or_core::TimelineSnapTargetKind::ClipStart => "clip_start".to_owned(),
        or_core::TimelineSnapTargetKind::ClipEnd => "clip_end".to_owned(),
        or_core::TimelineSnapTargetKind::Marker => "marker".to_owned(),
    };
    let mut lines = vec![
        format!("Raw target: {}", format_cli_rational(snap.raw_target_time)),
        format!(
            "Resolved target: {}",
            format_cli_rational(snap.resolved_target_time)
        ),
        format!("Snapped: {}", snap.snapped),
        format!("Target kind: {target}"),
    ];
    if let Some(marker_id) = snap.target_marker_id {
        lines.push(format!("Target marker ID: {marker_id}"));
    }
    Ok(lines.join("\n"))
}

/// Every effect flag a clip or a track can carry, applied to one stack.
///
/// One table, because the inspector offers twelve effects and a track's CLI
/// surface offered four: a person could put a vignette on a clip and not on the
/// track above it, with nothing to explain why. The two readers had already
/// drifted — a track could take `--blur-radius` but not `--pixelate` — and a
/// second copy of this ladder is how the next effect lands in one place only.
///
/// Effects with two numbers read the value the stack already holds, so naming
/// one number never resets its partner: `--sharpen-radius` on a clip already
/// sharpened by 20 % keeps the 20 %.
fn apply_effect_flags(
    options: &Options,
    effects: &mut Vec<EffectReference>,
    bypassed: &mut u32,
    json: bool,
) -> Result<(), CliError> {
    if let Some(value) = optional_i16(options, "--brightness", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Brightness {
                amount_milli: value,
            },
        );
    }
    if let Some(value) = optional_u16(options, "--contrast", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Contrast {
                amount_milli: value,
            },
        );
    }
    if let Some(value) = optional_u16(options, "--saturation", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Saturation {
                amount_milli: value,
            },
        );
    }
    if let Some(value) = optional_u32(options, "--blur-radius", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::GaussianBlur {
                radius_milli: value,
            },
        );
    }
    if let Some(value) = optional_i16(options, "--exposure", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Exposure { stops_milli: value },
        );
    }
    if let Some(value) = optional_i16(options, "--temperature", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Temperature {
                amount_milli: value,
            },
        );
    }
    if let Some(value) = optional_i16(options, "--tint", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Tint {
                amount_milli: value,
            },
        );
    }
    if let Some(value) = optional_i16(options, "--vibrance", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Vibrance {
                amount_milli: value,
            },
        );
    }
    if let Some(value) = optional_u16(options, "--vignette", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Vignette {
                amount_milli: value,
            },
        );
    }
    if let Some(value) = optional_i32(options, "--hue-rotate", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::HueRotate {
                degrees_milli: value,
            },
        );
    }
    // A streak needs both a length and a direction, so they are read
    // together: a distance without an angle would silently mean
    // horizontal, and an angle without a distance would be a no-op the
    // caller thought they had set.
    let motion_distance = optional_u32(options, "--motion-blur-distance", json)?;
    let motion_angle = optional_i32(options, "--motion-blur-angle", json)?;
    if motion_distance.is_some() || motion_angle.is_some() {
        let distance = motion_distance.unwrap_or(8_000);
        let angle = motion_angle.unwrap_or(0);
        upsert_effect(
            effects,
            bypassed,
            EffectReference::MotionBlur {
                distance_milli: distance,
                angle_milli_degrees: angle,
            },
        );
    }
    let glow_radius = optional_u32(options, "--glow-radius", json)?;
    let glow_amount = optional_u16(options, "--glow-amount", json)?;
    if glow_radius.is_some() || glow_amount.is_some() {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Glow {
                radius_milli: glow_radius.unwrap_or(12_000),
                amount_basis_points: glow_amount.unwrap_or(5_000),
            },
        );
    }
    let grain_amount = optional_u16(options, "--grain-amount", json)?;
    let grain_size = optional_u8(options, "--grain-size", json)?;
    if grain_amount.is_some() || grain_size.is_some() {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Grain {
                amount_basis_points: grain_amount.unwrap_or(3_000),
                size_hundredths: grain_size.unwrap_or(2),
            },
        );
    }
    if let Some(value) = optional_i32(options, "--spin-blur", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::SpinBlur {
                sweep_milli_degrees: value,
            },
        );
    }
    if let Some(value) = optional_u16(options, "--zoom-blur", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::ZoomBlur {
                amount_basis_points: value,
            },
        );
    }
    if let Some(value) = optional_u8(options, "--posterize-levels", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Posterize { levels: value },
        );
    }
    // Sharpening is one effect with two numbers, so it is written when
    // either arrives and takes the other from what the clip already has.
    let sharpen_amount = optional_u16(options, "--sharpen-amount", json)?;
    let sharpen_radius = optional_u32(options, "--sharpen-radius", json)?;
    if sharpen_amount.is_some() || sharpen_radius.is_some() {
        let existing = effects.iter().find_map(|effect| match *effect {
            EffectReference::Sharpen {
                amount_milli,
                radius_milli,
            } => Some((amount_milli, radius_milli)),
            _ => None,
        });
        let (amount_milli, radius_milli) = existing.unwrap_or((0, 2_000));
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Sharpen {
                amount_milli: sharpen_amount.unwrap_or(amount_milli),
                radius_milli: sharpen_radius.unwrap_or(radius_milli),
            },
        );
    }
    // Shadow lift and highlight recovery are one curve with two numbers,
    // so either flag writes the effect and takes the other from what the
    // clip already has — the same rule sharpening follows.
    let shadow_lift = optional_u16(options, "--shadow-lift", json)?;
    let highlight_recover = optional_u16(options, "--highlight-recover", json)?;
    if shadow_lift.is_some() || highlight_recover.is_some() {
        let existing = effects.iter().find_map(|effect| match *effect {
            EffectReference::ShadowHighlight {
                lift_basis_points,
                recover_basis_points,
            } => Some((lift_basis_points, recover_basis_points)),
            _ => None,
        });
        let (lift_basis_points, recover_basis_points) = existing.unwrap_or((0, 0));
        upsert_effect(
            effects,
            bypassed,
            EffectReference::ShadowHighlight {
                lift_basis_points: shadow_lift.unwrap_or(lift_basis_points),
                recover_basis_points: highlight_recover.unwrap_or(recover_basis_points),
            },
        );
    }
    // Local contrast: two numbers, so either flag writes the effect and
    // keeps the other from what the clip already carries. A radius given on
    // its own with no amount would be a control that does nothing, so the
    // default amount is used only when the effect is being created for the
    // first time by an amount flag.
    let clarity_amount = optional_u16(options, "--clarity", json)?;
    let clarity_radius = optional_u32(options, "--clarity-radius", json)?;
    if clarity_amount.is_some() || clarity_radius.is_some() {
        let existing = effects.iter().find_map(|effect| match *effect {
            EffectReference::Clarity {
                amount_basis_points,
                radius_milli,
            } => Some((amount_basis_points, radius_milli)),
            _ => None,
        });
        let (amount_basis_points, radius_milli) = existing.unwrap_or((0, 24_000));
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Clarity {
                amount_basis_points: clarity_amount.unwrap_or(amount_basis_points),
                radius_milli: clarity_radius.unwrap_or(radius_milli),
            },
        );
    }
    // Pixelate: one number, and a block smaller than a pixel is the
    // no-op a person gets by dragging the slider to its left end.
    if let Some(size_milli) = optional_u32(options, "--pixelate", json)? {
        upsert_effect(effects, bypassed, EffectReference::Pixelate { size_milli });
    }
    // Glitch: two numbers, read the same way clarity's pair is, because naming
    // one of them must not reset the other. The band defaults to sixty
    // thousandths of the picture height, which is a fault rather than a tear.
    let glitch_distance = optional_u32(options, "--glitch-distance", json)?;
    let glitch_band = optional_u32(options, "--glitch-band", json)?;
    if glitch_distance.is_some() || glitch_band.is_some() {
        let existing = effects.iter().find_map(|effect| match *effect {
            EffectReference::Glitch {
                distance_milli,
                band_milli,
            } => Some((distance_milli, band_milli)),
            _ => None,
        });
        let (distance_milli, band_milli) = existing.unwrap_or((0, 60));
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Glitch {
                distance_milli: glitch_distance.unwrap_or(distance_milli),
                band_milli: glitch_band.unwrap_or(band_milli),
            },
        );
    }
    // The three one-number looks.
    if let Some(amount_basis_points) = optional_u16(options, "--edge-detect", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::EdgeDetect {
                amount_basis_points,
            },
        );
    }
    if let Some(amount_basis_points) = optional_u16(options, "--sketch", json)? {
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Sketch {
                amount_basis_points,
            },
        );
    }
    // The tape look's two faults, on the clarity pattern: a caller that sets the
    // scanlines keeps the chroma error the clip already had.
    let vhs_chroma = optional_u32(options, "--vhs-chroma", json)?;
    let vhs_scanlines = optional_u16(options, "--vhs-scanlines", json)?;
    if vhs_chroma.is_some() || vhs_scanlines.is_some() {
        let existing = effects.iter().find_map(|effect| match *effect {
            EffectReference::Vhs {
                chroma_shift_milli,
                scanline_basis_points,
            } => Some((chroma_shift_milli, scanline_basis_points)),
            _ => None,
        });
        let (chroma_shift_milli, scanline_basis_points) = existing.unwrap_or((0, 0));
        upsert_effect(
            effects,
            bypassed,
            EffectReference::Vhs {
                chroma_shift_milli: vhs_chroma.unwrap_or(chroma_shift_milli),
                scanline_basis_points: vhs_scanlines.unwrap_or(scanline_basis_points),
            },
        );
    }
    // Bypassing names the effect by the same word a caller used to set it, so
    // "-1" and "bypass-1" address the same entry without the caller having to
    // learn an index.
    if let Some(value) = optional_name(options, "--bypass", json)? {
        let index = effect_index(effects, &value).ok_or_else(|| {
            CliError::usage(
                json,
                format!("--bypass kind must name an effect this stack carries: {value}"),
            )
        })?;
        *bypassed ^= 1 << index;
    }
    // Clearing is last, so a caller who asks for both gets an empty stack rather
    // than a stack holding only the flag that happened to be read after the clear.
    if options.flag("--clear-effects") {
        effects.clear();
        *bypassed = 0;
    }
    Ok(())
}

fn optional_i16(options: &Options, flag: &str, json: bool) -> Result<Option<i16>, CliError> {
    let Some(value) = options.value(flag) else {
        return Ok(None);
    };
    parse_i16(value, flag, json).map(Some)
}

fn optional_i32(options: &Options, flag: &str, json: bool) -> Result<Option<i32>, CliError> {
    let Some(value) = options.value(flag) else {
        return Ok(None);
    };
    value
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?
        .parse::<i32>()
        .map(Some)
        .map_err(|_| CliError::usage(json, format!("{flag} must be an integer")))
}

/// Reads a required integer flag, with the message the optional helpers use.
fn parse_i32(raw: &str, flag: &str, json: bool) -> Result<i32, CliError> {
    raw.parse::<i32>()
        .map_err(|_| CliError::usage(json, format!("{flag} must be an integer")))
}

fn optional_u16(options: &Options, flag: &str, json: bool) -> Result<Option<u16>, CliError> {
    let Some(value) = options.value(flag) else {
        return Ok(None);
    };
    parse_u16(value, flag, json).map(Some)
}

/// The position of an effect of `kind` in a stack, by its wire name.
///
/// A caller names the effect it set, not a slot: the slot moves when an earlier
/// effect is cleared, and a bypass addressed to the wrong slot would switch off
/// a grade nobody asked about.
/// A curve written as `input:output` pairs, comma separated.
///
/// The form a person types, and the form a script can emit: `"0:0,128:150,255:255"`.
/// Spaces around the pairs are allowed because a shell will often add them.
/// Parses a wheel as `blue_amber:green_magenta:luma`, each a percentage of full
/// travel except the brightness, which is code levels.
/// A corner pin as four corners, clockwise from the top left.
///
/// Each corner is `x:y` in percent of the layer's own width and height, so
/// `0:0,100:0,100:100,0:100` is the frame as shot and
/// `10:10,90:0,100:100,0:100` leans the top edge in. Percent rather than basis
/// points because a person reading a pin off a monitor thinks in percent, and
/// because the numbers are allowed outside the frame — a pin exists to put a
/// corner where the picture is not.
fn parse_corner_pin(raw: &str, json: bool) -> Result<Option<or_core::CornerPin>, CliError> {
    let raw = raw.trim();
    if raw == "none" || raw.is_empty() {
        return Ok(None);
    }
    let corners: Vec<&str> = raw.split(',').map(str::trim).collect();
    if corners.len() != 4 {
        return Err(CliError::usage(
            json,
            "--corner-pin takes four corners, top left first, for example 10:10,90:0,100:100,0:100",
        ));
    }
    let mut parsed = [or_core::Corner::new(0, 0); 4];
    for (index, corner) in corners.iter().enumerate() {
        let parts: Vec<&str> = corner.split(':').map(str::trim).collect();
        if parts.len() != 2 {
            return Err(CliError::usage(
                json,
                format!(
                    "corner {} of --corner-pin must be x:y in percent",
                    index + 1
                ),
            ));
        }
        let mut basis_points = [0_i32; 2];
        for (axis, text) in parts.iter().enumerate() {
            let percent = text.parse::<i32>().map_err(|_| {
                CliError::usage(
                    json,
                    format!(
                        "corner {} of --corner-pin must be a whole percent",
                        index + 1
                    ),
                )
            })?;
            // Written as a multiplication so the rounding direction is the
            // caller's, the same way a wheel's percentages are stored.
            let value = percent.saturating_mul(100);
            if value.abs() > or_core::CornerPin::MAX_BASIS_POINTS {
                return Err(CliError::usage(
                    json,
                    format!(
                        "corner {} of --corner-pin is outside ±{}% of the layer",
                        index + 1,
                        or_core::CornerPin::MAX_BASIS_POINTS / 100
                    ),
                ));
            }
            basis_points[axis] = value;
        }
        parsed[index] = or_core::Corner::new(basis_points[0], basis_points[1]);
    }
    let pin = or_core::CornerPin {
        top_left: parsed[0],
        top_right: parsed[1],
        bottom_right: parsed[2],
        bottom_left: parsed[3],
    };
    // Refused here rather than stored: a quad whose corners cross has no
    // transform, and the project validator would reject the file on load, long
    // after the command reported success.
    if !pin.is_valid() {
        return Err(CliError::usage(
            json,
            "--corner-pin corners must form a quad that does not cross or fold",
        ));
    }
    Ok((!pin.is_identity()).then_some(pin))
}

fn parse_wheel(raw: &str, flag: &str, json: bool) -> Result<or_core::ColourWheel, CliError> {
    let parts: Vec<&str> = raw.split(':').map(str::trim).collect();
    if parts.len() != 3 {
        return Err(CliError::usage(
            json,
            format!("{flag} takes blue_amber:green_magenta:luma, for example 18:0:4"),
        ));
    }
    let parse = |text: &str, name: &str| -> Result<i32, CliError> {
        text.parse::<i32>()
            .map_err(|_| CliError::usage(json, format!("{flag} {name} must be a whole number")))
    };
    let amber = parse(parts[0], "blue-to-amber")?;
    let magenta = parse(parts[1], "green-to-magenta")?;
    let luma = parse(parts[2], "brightness")?;
    // The percentages are of full travel, and the engine stores basis points, so
    // 18 means 1800. Written as a multiplication rather than a division so the
    // rounding direction is the caller's, not the compiler's.
    let wheel = or_core::ColourWheel {
        blue_amber: i16::try_from(amber.saturating_mul(100))
            .map_err(|_| CliError::usage(json, format!("{flag} blue-to-amber is out of range")))?,
        green_magenta: i16::try_from(magenta.saturating_mul(100)).map_err(|_| {
            CliError::usage(json, format!("{flag} green-to-magenta is out of range"))
        })?,
        luma_codes: i16::try_from(luma)
            .map_err(|_| CliError::usage(json, format!("{flag} brightness is out of range")))?,
    };
    Ok(wheel)
}

fn parse_curve_points(
    raw: &str,
    flag: &str,
    json: bool,
) -> Result<Vec<or_core::CurvePoint>, CliError> {
    let mut points = Vec::new();
    for pair in raw.split(',') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let Some((input, output)) = pair.split_once(':') else {
            return Err(CliError::usage(
                json,
                format!("{flag} needs input:output pairs, like 0:0,128:150,255:255"),
            ));
        };
        let input = input
            .trim()
            .parse::<u8>()
            .map_err(|_| CliError::usage(json, format!("{flag} input levels must be 0 to 255")))?;
        let output = output
            .trim()
            .parse::<u8>()
            .map_err(|_| CliError::usage(json, format!("{flag} output levels must be 0 to 255")))?;
        points.push(or_core::CurvePoint::new(input, output));
    }
    if points.is_empty() {
        return Err(CliError::usage(
            json,
            format!("{flag} needs at least two points"),
        ));
    }
    Ok(points)
}

/// Parses `AT:VALUE` pairs into a keyframe track, in the flag's own units.
///
/// The time is in seconds, because that is the unit a person draws in and the unit
/// the panel shows; the value stays in the parameter's own unit (millidecibels for
/// gain, basis points for pan) so nothing is silently rescaled. Points are sorted
/// and must be strictly increasing in time — a curve that doubles back has no
/// single value at that moment, and choosing one would be inventing behaviour.
fn parse_automation_curve(
    raw: &str,
    flag: &str,
    minimum: i32,
    maximum: i32,
    json: bool,
) -> Result<or_core::KeyframeTrack, CliError> {
    let mut keyframes = Vec::new();
    for pair in raw.split(',') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let Some((at, value)) = pair.split_once(':') else {
            return Err(CliError::usage(
                json,
                format!("{flag} needs seconds:value pairs, like 0:0,1.5:-6000,3:0"),
            ));
        };
        let at = at.trim();
        let (numerator, denominator) = match at.split_once('.') {
            Some((whole, fraction)) => {
                let scale = 10_i64.pow(u32::try_from(fraction.len()).unwrap_or(0));
                let whole = whole.parse::<i64>().map_err(|_| {
                    CliError::usage(json, format!("{flag} times must be seconds, like 1.5"))
                })?;
                let fraction = fraction.parse::<i64>().map_err(|_| {
                    CliError::usage(json, format!("{flag} times must be seconds, like 1.5"))
                })?;
                (
                    whole.saturating_mul(scale).saturating_add(fraction),
                    u32::try_from(scale).unwrap_or(1),
                )
            }
            None => (
                at.parse::<i64>().map_err(|_| {
                    CliError::usage(json, format!("{flag} times must be seconds, like 1.5"))
                })?,
                1_u32,
            ),
        };
        let at = or_core::RationalTime::new(numerator, denominator).map_err(|_| {
            CliError::usage(json, format!("{flag} has a time that is not representable"))
        })?;
        let value = value
            .trim()
            .parse::<i32>()
            .map_err(|_| CliError::usage(json, format!("{flag} values must be integers")))?;
        if value < minimum || value > maximum {
            return Err(CliError::usage(
                json,
                format!("{flag} values must be {minimum} to {maximum}"),
            ));
        }
        keyframes.push(or_core::Keyframe {
            at,
            value,
            easing: or_core::KeyframeEasing::default(),
        });
    }
    if keyframes.is_empty() {
        return Err(CliError::usage(
            json,
            format!("{flag} needs at least one point"),
        ));
    }
    keyframes.sort_by_key(|keyframe| keyframe.at);
    if keyframes.windows(2).any(|pair| pair[0].at == pair[1].at) {
        return Err(CliError::usage(
            json,
            format!("{flag} cannot have two points at the same time"),
        ));
    }
    Ok(or_core::KeyframeTrack { keyframes })
}

fn effect_index(effects: &[EffectReference], kind: &str) -> Option<usize> {
    effects.iter().position(|effect| effect.wire_name() == kind)
}

/// Whether any flag of the EQ surface was given, so a caller that changed one
/// band keeps the others.
fn eq_flag_given(options: &Options) -> bool {
    [
        "--eq-low-hz",
        "--eq-low-db",
        "--eq-mid-hz",
        "--eq-mid-db",
        "--eq-mid-q",
        "--eq-high-hz",
        "--eq-high-db",
    ]
    .iter()
    .any(|flag| options.value(flag).is_some())
}

/// Whether any flag of the compressor surface was given.
fn compressor_flag_given(options: &Options) -> bool {
    [
        "--compressor-threshold-db",
        "--compressor-ratio",
        "--compressor-attack-ms",
        "--compressor-release-ms",
        "--compressor-makeup-db",
    ]
    .iter()
    .any(|flag| options.value(flag).is_some())
}

fn optional_u8(options: &Options, flag: &str, json: bool) -> Result<Option<u8>, CliError> {
    let Some(value) = options.value(flag) else {
        return Ok(None);
    };
    parse_u8(value, flag, json).map(Some)
}

fn parse_bool_value(value: &OsStr, flag: &str, json: bool) -> Result<bool, CliError> {
    match value
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?
    {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(CliError::usage(
            json,
            format!("{flag} must be true or false"),
        )),
    }
}

/// Keeps at most one effect of each kind, dropping a neutral value so a caller
/// can clear an effect by setting its identity amount.
/// Writes one effect into the stack and keeps the bypass mask aligned with it.
///
/// The mask is one bit per position, so removing or moving an entry has to carry
/// the bits with their effects. Writing an entry in place keeps its own bit;
/// removing an entry drops that bit and shifts the higher ones down. Leaving the
/// mask alone is not a cosmetic error: zeroing the live effect at index 0 while
/// index 1 is bypassed leaves a bit naming an entry that no longer exists, which
/// validation then refuses as an operation with no explanation — and with three
/// entries it instead silently switches the wrong effect off.
fn upsert_effect(effects: &mut Vec<EffectReference>, bypassed: &mut u32, effect: EffectReference) {
    let neutral = match effect {
        EffectReference::Brightness { amount_milli } => amount_milli == 0,
        EffectReference::Contrast { amount_milli }
        | EffectReference::Saturation { amount_milli }
        | EffectReference::Vignette { amount_milli } => amount_milli == 0,
        EffectReference::GaussianBlur { radius_milli } => radius_milli == 0,
        EffectReference::Exposure { stops_milli } => stops_milli == 0,
        EffectReference::Vibrance { amount_milli } => amount_milli == 0,
        EffectReference::Temperature { amount_milli } | EffectReference::Tint { amount_milli } => {
            amount_milli == 0
        }
        EffectReference::HueRotate { degrees_milli } => degrees_milli == 0,
        EffectReference::Sharpen {
            amount_milli,
            radius_milli,
        } => amount_milli == 0 || radius_milli == 0,
        EffectReference::Posterize { levels } => levels >= 64,
        EffectReference::MotionBlur { distance_milli, .. } => distance_milli == 0,
        EffectReference::SpinBlur {
            sweep_milli_degrees,
        } => sweep_milli_degrees == 0,
        EffectReference::ZoomBlur {
            amount_basis_points,
        } => amount_basis_points == 0,
        EffectReference::Glow {
            radius_milli,
            amount_basis_points,
        } => radius_milli == 0 || amount_basis_points == 0,
        EffectReference::Grain {
            amount_basis_points,
            ..
        } => amount_basis_points == 0,
        // Both amounts at zero is a curve that maps every value to itself, so the
        // entry would be a button that does nothing.
        EffectReference::ShadowHighlight {
            lift_basis_points,
            recover_basis_points,
        } => lift_basis_points == 0 && recover_basis_points == 0,
        EffectReference::Clarity {
            amount_basis_points,
            ..
        } => amount_basis_points == 0,
        EffectReference::Pixelate { size_milli } => size_milli <= 1_000,
        // A distance of zero is a displacement of nothing, and the band alone
        // draws the picture it was given.
        EffectReference::Glitch {
            distance_milli,
            band_milli,
        } => distance_milli == 0 || band_milli == 0,
        EffectReference::EdgeDetect {
            amount_basis_points,
        }
        | EffectReference::Sketch {
            amount_basis_points,
        } => amount_basis_points == 0,
        EffectReference::Vhs {
            chroma_shift_milli,
            scanline_basis_points,
        } => chroma_shift_milli == 0 && scanline_basis_points == 0,
    };
    let kind = std::mem::discriminant(&effect);
    let existing = effects
        .iter()
        .position(|candidate| std::mem::discriminant(candidate) == kind);
    match (existing, neutral) {
        // Replacing a value in place: the entry keeps its position, so it keeps
        // its bit too.
        (Some(index), false) => effects[index] = effect,
        // Removing an entry: its bit goes and every bit above it moves down one,
        // so the effect that was switched off stays switched off.
        (Some(index), true) => {
            effects.remove(index);
            let low = *bypassed & ((1 << index) - 1);
            let high = *bypassed >> (index + 1);
            *bypassed = low | (high << index);
        }
        (None, false) => effects.push(effect),
        (None, true) => {}
    }
}

/// Parses `KIND:NUM/DEN` or `none`; the duration is a rational timeline time.
fn parse_transition_reference(
    value: &OsStr,
    flag: &str,
    json: bool,
) -> Result<Option<TransitionReference>, CliError> {
    let raw = value
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?;
    if raw.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    let Some((kind, duration)) = raw.split_once(':') else {
        return Err(CliError::usage(
            json,
            format!("{flag} must be KIND:NUM/DEN or none"),
        ));
    };
    // The wire names live on the kind itself so the CLI, the MCP tool and the
    // picker cannot drift: a name the renderer draws is a name every caller
    // accepts, and a name it does not is refused with the full list.
    let normalized = kind.replace('-', "_");
    let kind = TransitionKind::parse(&normalized).ok_or_else(|| {
        let names = TransitionKind::ALL
            .iter()
            .map(|kind| kind.wire_name())
            .collect::<Vec<_>>()
            .join(", ");
        CliError::usage(json, format!("{flag} kind must be one of {names}, or none"))
    })?;
    // `KIND:NUM/DEN[:EASING]` — the easing is optional so every command written
    // before easing existed still parses, and absent means steady rather than a
    // default nobody chose.
    let (duration, easing) = match duration.split_once(':') {
        Some((duration, easing)) => {
            let easing =
                TransitionEasing::parse(&easing.to_ascii_lowercase()).ok_or_else(|| {
                    let names = TransitionEasing::ALL
                        .iter()
                        .map(|easing| easing.wire_name())
                        .collect::<Vec<_>>()
                        .join(", ");
                    CliError::usage(
                        json,
                        format!("{flag} easing must be one of {names}, or gone"),
                    )
                })?;
            (duration, easing)
        }
        None => (duration, TransitionEasing::Linear),
    };
    let duration = parse_cli_rational(duration, flag, json)?;
    Ok(Some(TransitionReference {
        kind,
        duration,
        easing,
    }))
}

/// Locates one clip without the caller naming its track.
///
/// `timeline.clip.update` needs the clip's full current state, so every
/// settings verb reads the track list and walks bounded clip pages first.
/// The clip with `clip_id` on `track_id`, reading every page of the track.
fn find_clip_state(
    path: &Path,
    attached: bool,
    clip_id: ClipId,
    json: bool,
) -> Result<(TrackId, TrackKind, TimelineClipState), CliError> {
    let tracks_result = timeline_query(path, attached, "timeline.tracks", json!({}), json)?;
    let tracks = tracks_result
        .timeline_tracks_v2
        .ok_or_else(|| CliError::operation_message(json, "timeline.tracks returned no tracks"))?;
    for track in tracks {
        let mut offset = 0usize;
        loop {
            let result = timeline_query(
                path,
                attached,
                "timeline.clips",
                json!({
                    "track_id": track.track_id,
                    "offset": offset,
                    "limit": MAX_TIMELINE_CLIP_PAGE_SIZE,
                }),
                json,
            )?;
            let page = result.timeline_clip_page_v2.ok_or_else(|| {
                CliError::operation_message(json, "timeline.clips returned no clip page")
            })?;
            let next = page.next_offset;
            if let Some(clip) = page.items.into_iter().find(|clip| clip.clip_id == clip_id) {
                return Ok((track.track_id, track.kind, clip));
            }
            match next {
                Some(next) => offset = next,
                None => break,
            }
        }
    }
    Err(CliError::usage(
        json,
        format!("clip {clip_id} was not found in this project"),
    ))
}

/// Sends the full clip state back through `timeline.clip.update`.
fn send_clip_update(
    path: &Path,
    attached: bool,
    clip: &TimelineClipState,
    content: ClipContent,
    settings: ClipSettings,
    json: bool,
) -> Result<CommandResult, CliError> {
    timeline_mutation(
        path,
        attached,
        "timeline.clip.update",
        json!({
            "clip_id": clip.clip_id,
            "timeline_duration": rational_value(clip.timeline_duration),
            "content": serde_json::to_value(&content).expect("clip content is serializable"),
            "settings": serde_json::to_value(&settings).expect("clip settings are serializable"),
        }),
        json,
    )
}

fn render_timeline_command(
    result: &CommandResult,
    attached: bool,
    json: bool,
    identity: Option<(&str, String)>,
) -> String {
    if json {
        let mut output = json!({"command": result});
        if let Some((key, value)) = identity {
            output[key] = Value::String(value);
        }
        return json_string(output);
    }
    let action = if result.changed {
        "Updated"
    } else {
        "No change to"
    };
    let persistence = if attached {
        " Save the live project explicitly to persist it."
    } else {
        ""
    };
    match identity {
        Some((kind, id)) => format!(
            "{action} timeline {kind} {id} at revision {}.{persistence}",
            result.after_revision
        ),
        None => format!(
            "{action} timeline at revision {}.{persistence}",
            result.after_revision
        ),
    }
}

fn parse_link_id(value: &str, json: bool) -> Result<LinkId, CliError> {
    value.parse::<LinkId>().map_err(|_| {
        CliError::usage(
            json,
            format!("--id must be a link id this build wrote, not `{value}`"),
        )
    })
}

fn parse_shader_id(value: &str, json: bool) -> Result<ShaderId, CliError> {
    value
        .parse()
        .map_err(|_| CliError::usage(json, "shader ID must be a canonical lowercase UUIDv4"))
}

/// Reads a shader's source from a file.
///
/// A file rather than a shell argument: a shader is many lines and a person pasting one
/// into a command line is a person whose shell will eat the angle brackets. A source
/// that is not UTF-8 is refused with the same code the checker uses, because the reason
/// is the same — the renderer cannot compile bytes it cannot read as text.
fn read_shader_source(path: &str, json: bool) -> Result<String, CliError> {
    let bytes = std::fs::read(path)
        .map_err(|_| CliError::usage(json, format!("cannot read shader source {path}")))?;
    String::from_utf8(bytes).map_err(|_| CliError::usage(json, format!("{path} is not UTF-8")))
}

fn parse_marker_id(value: &str, json: bool) -> Result<MarkerId, CliError> {
    value
        .parse()
        .map_err(|_| CliError::usage(json, "marker ID must be a canonical lowercase UUIDv4"))
}

fn parse_track_kind(value: &str, json: bool) -> Result<TrackKind, CliError> {
    match value {
        "video" => Ok(TrackKind::Video),
        "audio" => Ok(TrackKind::Audio),
        "text" => Ok(TrackKind::Text),
        "caption" => Ok(TrackKind::Caption),
        _ => Err(CliError::usage(
            json,
            "--kind must be video, audio, text, or caption",
        )),
    }
}

/// The keyframe channel a CLI name selects, in the order the inspector shows.
fn animation_track<'a>(
    animation: &'a mut ClipAnimation,
    channel: &str,
) -> Option<&'a mut KeyframeTrack> {
    match channel {
        "opacity" => Some(&mut animation.opacity_basis_points),
        "x" => Some(&mut animation.x_milli_canvas),
        "y" => Some(&mut animation.y_milli_canvas),
        "scale_x" => Some(&mut animation.scale_x_milli),
        "scale_y" => Some(&mut animation.scale_y_milli),
        "rotation" => Some(&mut animation.rotation_milli_degrees),
        "mask_centre_x" => Some(&mut animation.mask_centre_x_basis_points),
        "mask_centre_y" => Some(&mut animation.mask_centre_y_basis_points),
        "mask_width" => Some(&mut animation.mask_width_basis_points),
        "mask_height" => Some(&mut animation.mask_height_basis_points),
        "mask_rotation" => Some(&mut animation.mask_rotation_milli_degrees),
        _ => None,
    }
}

/// Inserts a keyframe in time order, replacing one already at the same time.
///
/// An agent that retries a command produces the same project, and a person
/// editing a value at the same offset does not accumulate duplicates.
fn upsert_keyframe(keyframes: &mut Vec<Keyframe>, keyframe: Keyframe) {
    match keyframes.binary_search_by(|probe| probe.at.cmp(&keyframe.at)) {
        Ok(index) => keyframes[index] = keyframe,
        Err(index) => keyframes.insert(index, keyframe),
    }
}

fn rational_rate_value(value: RationalRate) -> Value {
    json!({"numerator": value.numerator(), "denominator": value.denominator()})
}

fn format_cli_rational(value: RationalTime) -> String {
    format!("{}/{}", value.numerator(), value.denominator())
}

fn parse_text_color(value: &std::ffi::OsStr, json: bool) -> Result<TextColor, CliError> {
    let raw = value
        .to_str()
        .ok_or_else(|| CliError::usage(json, "color must be valid UTF-8"))?;
    let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if hex.len() != 6 && hex.len() != 8 {
        return Err(CliError::usage(json, "color must be #RRGGBB or #RRGGBBAA"));
    }
    let parsed = u32::from_str_radix(hex, 16)
        .map_err(|_| CliError::usage(json, "color must be hexadecimal"))?;
    if hex.len() == 6 {
        Ok(TextColor {
            red: ((parsed >> 16) & 0xFF) as u8,
            green: ((parsed >> 8) & 0xFF) as u8,
            blue: (parsed & 0xFF) as u8,
            alpha: 255,
        })
    } else {
        Ok(TextColor {
            red: ((parsed >> 24) & 0xFF) as u8,
            green: ((parsed >> 16) & 0xFF) as u8,
            blue: ((parsed >> 8) & 0xFF) as u8,
            alpha: (parsed & 0xFF) as u8,
        })
    }
}

fn parse_i16(value: &std::ffi::OsStr, flag: &str, json: bool) -> Result<i16, CliError> {
    value
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?
        .parse::<i16>()
        .map_err(|_| CliError::usage(json, format!("{flag} must be an integer")))
}

fn parse_u8(value: &std::ffi::OsStr, flag: &str, json: bool) -> Result<u8, CliError> {
    value
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?
        .parse::<u8>()
        .map_err(|_| CliError::usage(json, format!("{flag} must be an integer")))
}

fn parse_u16(value: &std::ffi::OsStr, flag: &str, json: bool) -> Result<u16, CliError> {
    value
        .to_str()
        .ok_or_else(|| CliError::usage(json, format!("{flag} must be valid UTF-8")))?
        .parse::<u16>()
        .map_err(|_| CliError::usage(json, format!("{flag} must be an integer")))
}

/// A boolean flag that was not given answers `None`, so a caller decides the
/// default instead of receiving one it never asked for.
fn optional_bool(options: &Options, flag: &str, json: bool) -> Result<Option<bool>, CliError> {
    match options.value(flag) {
        None => Ok(None),
        Some(_) => required_bool(options, flag, json).map(Some),
    }
}

fn required_bool(options: &Options, flag: &str, json: bool) -> Result<bool, CliError> {
    match required_name(options, flag, json)?.as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(CliError::usage(
            json,
            format!("{flag} must be true or false"),
        )),
    }
}

/// Two decimals of a source pixel. A walk reports fractional offsets, and a JSON
/// consumer that saw `-107.99999237060547` would be reading float noise as a
/// measurement.
fn hundredths(value: f32) -> f64 {
    (f64::from(value) * 100.0).round() / 100.0
}

/// Renders one walk for a caller.
///
/// The sentence is assembled here rather than in the bridge because the bridge
/// has no reader in mind: it returns the numbers, and each surface says what
/// they mean in its own voice.
fn render_tracking(
    view: &or_app_bridge::api::project_tracking::ProjectClipTrackingView,
    track_id: &TrackId,
    clip_id: ClipId,
    revision: u64,
    json: bool,
) -> String {
    if json {
        return json_string(json!({
            "clip_id": clip_id.to_string(),
            "track_id": track_id.to_string(),
            "steady": view.steady,
            "keyframes": view.keyframes,
            "measured_frames": view.measured_frames,
            "moved_pixels_x": hundredths(view.moved_pixels_x),
            "moved_pixels_y": hundredths(view.moved_pixels_y),
            "source_width": view.source_width,
            "source_height": view.source_height,
            "working_factor": view.working_factor,
            "gaps": view.gaps,
            "revision": revision,
        }));
    }
    let verb = if view.steady { "Steadied" } else { "Followed" };
    let mut line = format!(
        "{verb} timeline clip {clip_id} at revision {revision}: {} frames measured, \
         {} keyframes written, moved {} x {} px.",
        view.measured_frames,
        view.keyframes,
        hundredths(view.moved_pixels_x),
        hundredths(view.moved_pixels_y),
    );
    if view.gaps > 0 {
        line.push_str(&format!(
            " {} frame(s) could not be read, so the chain was broken there rather \
             than measured across.",
            view.gaps
        ));
    }
    if view.working_factor > 1 {
        line.push_str(&format!(
            " Measured at 1/{} of the source resolution.",
            view.working_factor
        ));
    }
    line
}
