//! Matte cutout cache and preview sampling.
//!
//! Owns the bounded, keyed matte cutout cache and the per-clip matte model
//! selection; the render loop asks for a cutout by clip/settings identity.

use super::*;

pub(super) struct MatteCache {
    entries: std::collections::HashMap<String, std::sync::Arc<Vec<u8>>>,
    order: std::collections::VecDeque<String>,
    bytes: usize,
    preview_samples: Vec<PreviewMatteSample>,
}

pub(super) struct PreviewMatteSample {
    group: String,
    pixels: std::sync::Arc<Vec<u8>>,
    cutout: std::sync::Arc<Vec<u8>>,
}

pub(super) static MATTE_CACHE: std::sync::OnceLock<std::sync::Mutex<MatteCache>> =
    std::sync::OnceLock::new();
pub(super) static MATTE_VERIFIED: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashSet<String>>,
> = std::sync::OnceLock::new();
pub(super) const MATTE_CACHE_BYTE_LIMIT: usize = 160 * 1024 * 1024;
pub(super) const MATTE_CACHE_ENTRIES: usize = 2048;
pub(super) const PREVIEW_MATTE_SAMPLES: usize = 4;

pub(super) fn matte_cache() -> &'static std::sync::Mutex<MatteCache> {
    MATTE_CACHE.get_or_init(|| {
        std::sync::Mutex::new(MatteCache {
            entries: std::collections::HashMap::new(),
            order: std::collections::VecDeque::new(),
            bytes: 0,
            preview_samples: Vec::new(),
        })
    })
}

pub(super) fn matte_cache_key(group: &str, fingerprint: u64) -> String {
    format!("{group}|{fingerprint:016x}")
}

/// Drops every cached matte cutout (process-wide, up to 160 MB) when a project
/// closes: the entries are keyed by decoded-frame fingerprint, not by project,
/// so they would otherwise outlive the session that produced them.
pub(super) fn clear_matte_cache() {
    let Ok(mut state) = matte_cache().lock() else {
        return;
    };
    state.entries.clear();
    state.order.clear();
    state.preview_samples.clear();
    state.bytes = 0;
}

pub(super) fn insert_matte_cache(key: String, shared: std::sync::Arc<Vec<u8>>) {
    let Ok(mut state) = matte_cache().lock() else {
        return;
    };
    if let Some(previous) = state.entries.remove(&key) {
        state.bytes = state.bytes.saturating_sub(previous.len());
    }
    state.order.retain(|entry| entry != &key);
    state.bytes = state.bytes.saturating_add(shared.len());
    state
        .entries
        .insert(key.clone(), std::sync::Arc::clone(&shared));
    state.order.push_back(key);
    while (state.bytes > MATTE_CACHE_BYTE_LIMIT && state.order.len() > 1)
        || state.order.len() > MATTE_CACHE_ENTRIES
    {
        if let Some(oldest) = state.order.pop_front()
            && let Some(removed) = state.entries.remove(&oldest)
        {
            state.bytes = state.bytes.saturating_sub(removed.len());
        }
    }
}

pub(super) fn cached_matte_cutout(key: &str) -> Option<std::sync::Arc<Vec<u8>>> {
    let Ok(mut state) = matte_cache().lock() else {
        return None;
    };
    let hit = state.entries.get(key).cloned()?;
    state.order.retain(|entry| entry != key);
    state.order.push_back(key.to_owned());
    Some(hit)
}

/// Whether two source frames differ only by tiny codec noise.
///
/// Preview playback may skip frames while an expensive model runs; the next
/// decoded frame then differs by a handful of codec-noise levels. Reusing a
/// matte for that frame avoids a 600 ms inference for a visually identical
/// picture. The limits are deliberately tight; moving content fails at the
/// first changed pixel above the delta cap.
pub(crate) fn nearly_identical_matte_input(a: &[u8], b: &[u8], width: u32, height: u32) -> bool {
    if a.len() != b.len()
        || a.len() != (width as usize) * (height as usize) * 4
        || width == 0
        || height == 0
    {
        return false;
    }
    let total_pixels = a.len() / 4;
    let mut changed = 0usize;
    for (pa, pb) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
        let mut differs = false;
        for channel in 0..4 {
            let delta = pa[channel].abs_diff(pb[channel]);
            if delta > 8 {
                return false;
            }
            differs |= delta > 0;
        }
        if differs {
            changed += 1;
            if changed.saturating_mul(200) > total_pixels {
                return false;
            }
        }
    }
    true
}

pub(super) fn matte_model_group(
    clip: &VideoClip,
    removal: &or_core::BackgroundRemoval,
    width: u32,
    height: u32,
) -> Option<String> {
    let manifest = or_ai::matting_model(&removal.model_id)?;
    let root = crate::transcription::model_store_root()?;
    let model_path = or_ai::model_artifact_path(&root, &manifest)?;
    let stamp = std::fs::metadata(&model_path)
        .ok()
        .map(|meta| {
            let modified = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            format!("{}:{}", meta.len(), modified)
        })
        .unwrap_or_else(|| "missing".to_owned());
    Some(format!(
        "{}|{width}x{height}|{}|{}|{}|{stamp}",
        clip.source.uri(),
        removal.model_id,
        removal.edge_shift_basis_points,
        removal.feather_basis_points,
    ))
}

pub(super) fn preview_cached_neighbour_cutout(
    clip: &VideoClip,
    removal: &or_core::BackgroundRemoval,
    width: u32,
    height: u32,
    fingerprint: u64,
) -> Option<std::sync::Arc<Vec<u8>>> {
    let group = matte_model_group(clip, removal, width, height)?;
    cached_matte_cutout(&matte_cache_key(&group, fingerprint))
}

pub(super) fn raw_matte_cutout(
    clip: &VideoClip,
    removal: &or_core::BackgroundRemoval,
    pixels: &[u8],
    width: u32,
    height: u32,
    fingerprint: u64,
) -> Result<std::sync::Arc<Vec<u8>>, PreviewError> {
    let cache = matte_cache();
    let verified_cache =
        MATTE_VERIFIED.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()));
    let manifest = or_ai::matting_model(&removal.model_id).ok_or_else(|| {
        PreviewError::new(
            "MATTING_MODEL_UNKNOWN",
            format!("unknown matting model {}", removal.model_id),
        )
    })?;
    let root = crate::transcription::model_store_root().ok_or_else(|| {
        PreviewError::new(
            "MATTING_MODEL_MISSING",
            "the host has no model folder to hold the matting model",
        )
    })?;
    let model_path = or_ai::model_artifact_path(&root, &manifest).ok_or_else(|| {
        PreviewError::new(
            "MATTING_MODEL_MISSING",
            format!(
                "download and install the {} matting model in this host's model store before using background removal",
                removal.model_id
            ),
        )
    })?;
    // The model file can be removed and reinstalled at the same path. Its
    // length and mtime stamp make both the verification memo and the frame
    // cache invalidate when that happens.
    let stamp = std::fs::metadata(&model_path)
        .ok()
        .map(|meta| {
            let modified = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            format!("{}:{}", meta.len(), modified)
        })
        .unwrap_or_else(|| "missing".to_owned());
    let verification_key = format!("{}|{stamp}", model_path.display());
    let verified = verified_cache
        .lock()
        .ok()
        .is_some_and(|set| set.contains(&verification_key));
    if !verified {
        or_ai::verify_installed_model(&root, &manifest)
            .map_err(|error| PreviewError::new("MATTING_MODEL_INVALID", error.to_string()))?;
        if let Ok(mut set) = verified_cache.lock() {
            set.insert(verification_key);
        }
    }
    // The frame's content, not its timeline time, names the cached cutout:
    // a still image or a held frame decodes the same picture at every
    // timestamp, and relinking a file with different bytes must miss the
    // cache. The model stamp invalidates the same entry when a model file
    // is replaced or reinstalled.
    let group = format!(
        "{}|{width}x{height}|{}|{}|{}|{stamp}",
        clip.source.uri(),
        removal.model_id,
        removal.edge_shift_basis_points,
        removal.feather_basis_points,
    );
    let key = matte_cache_key(&group, fingerprint);
    if let Some(hit) = cached_matte_cutout(&key) {
        or_render::trace::count("matte_cache_hits", 1);
        return Ok(hit);
    }
    if preview_frame_render()
        && let Ok(state) = cache.lock()
        && let Some(sample) = state
            .preview_samples
            .iter()
            .find(|sample| sample.group == group)
        && nearly_identical_matte_input(&sample.pixels, pixels, width, height)
    {
        let hit = std::sync::Arc::clone(&sample.cutout);
        drop(state);
        insert_matte_cache(key, std::sync::Arc::clone(&hit));
        or_render::trace::count("matte_near_duplicate_hits", 1);
        return Ok(hit);
    }
    or_render::trace::count("matte_inferences", 1);
    let trace_inference = or_render::trace::start();
    let cutout = or_media::matting::apply_background_removal(
        &model_path,
        &removal.model_id,
        pixels,
        width,
        height,
        or_media::matting::MatteSettings {
            edge_shift_basis_points: removal.edge_shift_basis_points,
            feather_basis_points: removal.feather_basis_points,
        },
    )
    .map_err(|error| match error {
        or_media::matting::MatteError::ModelUnavailable(detail) => {
            PreviewError::new("MATTING_MODEL_MISSING", detail)
        }
        other => PreviewError::new("MATTING_INFERENCE_FAILED", other.to_string()),
    })?;
    or_render::trace::record_at("matte_inference", trace_inference);
    let shared = std::sync::Arc::new(cutout);
    insert_matte_cache(key, std::sync::Arc::clone(&shared));
    if preview_frame_render()
        && let Ok(mut state) = cache.lock()
    {
        state.preview_samples.retain(|sample| sample.group != group);
        state.preview_samples.push(PreviewMatteSample {
            group,
            pixels: std::sync::Arc::new(pixels.to_vec()),
            cutout: std::sync::Arc::clone(&shared),
        });
        while state.preview_samples.len() > PREVIEW_MATTE_SAMPLES {
            state.preview_samples.remove(0);
        }
    }
    Ok(shared)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn matte_cutout(
    resources: &RenderResources,
    program_key: ProgramKey,
    frame_rate: Option<or_core::RationalRate>,
    clip: &VideoClip,
    removal: &or_core::BackgroundRemoval,
    pixels: &[u8],
    width: u32,
    height: u32,
    source_time: RationalTime,
    cancellation: &CancellationToken,
) -> Result<Vec<u8>, PreviewError> {
    let fingerprint = frame_fingerprint(pixels, width, height);
    let current = raw_matte_cutout(clip, removal, pixels, width, height, fingerprint)?;
    if clip.frozen || clip.nested.is_some() || matches!(clip.source, MediaSourceRef::Scene3d { .. })
    {
        return Ok((*current).clone());
    }
    let Some(frame_rate) = frame_rate else {
        return Ok((*current).clone());
    };
    let Ok(one_frame) =
        RationalTime::new(i64::from(frame_rate.denominator()), frame_rate.numerator())
    else {
        return Ok((*current).clone());
    };
    let Ok(source_delta) = clip.playback_rate.apply(one_frame) else {
        return Ok((*current).clone());
    };
    let mut neighbours: Vec<(bool, or_media::VideoFrame, std::sync::Arc<Vec<u8>>)> =
        Vec::with_capacity(2);
    for (is_previous, neighbour_time) in [
        (true, source_time.checked_sub(source_delta)),
        (false, source_time.checked_add(source_delta)),
    ] {
        let Ok(neighbour_time) = neighbour_time else {
            continue;
        };
        if neighbour_time.numerator() < 0 {
            continue;
        }
        match resources.decode_video_frame(
            program_key,
            clip.id,
            &clip.source,
            neighbour_time,
            cancellation,
        ) {
            Ok(Some(frame)) => {
                let descriptor = frame.descriptor();
                if descriptor.width() != width || descriptor.height() != height {
                    continue;
                }
                let frame_pixels = frame.pixels();
                if frame_pixels.len() != (width as usize) * (height as usize) * 4 {
                    continue;
                }
                let neighbour_fingerprint = frame_fingerprint(frame_pixels, width, height);
                if neighbour_fingerprint == fingerprint {
                    continue;
                }
                let cutout = if preview_frame_render() {
                    // Preview playback may be skipping frames. Do not pay a
                    // model inference for a neighbour just to stabilise the
                    // current frame's edge pixels; reuse it only when a
                    // previous render already cached that exact frame.
                    match preview_cached_neighbour_cutout(
                        clip,
                        removal,
                        width,
                        height,
                        neighbour_fingerprint,
                    ) {
                        Some(cached) => cached,
                        None => continue,
                    }
                } else {
                    raw_matte_cutout(
                        clip,
                        removal,
                        frame_pixels,
                        width,
                        height,
                        neighbour_fingerprint,
                    )?
                };
                neighbours.push((is_previous, frame, cutout));
            }
            Ok(None) => {}
            Err(or_media::DecodeError::Cancelled) => {
                return Err(PreviewError::new(
                    "PREVIEW_CANCELLED",
                    "preview request was superseded",
                ));
            }
            Err(_) => {}
        }
    }
    if neighbours.is_empty() {
        return Ok((*current).clone());
    }
    let previous = neighbours
        .iter()
        .find(|(is_previous, _, _)| *is_previous)
        .map(|(_, frame, cutout)| or_media::matting::TemporalMatteFrame {
            source_rgba: frame.pixels(),
            cutout_rgba: cutout.as_slice(),
        });
    let next = neighbours
        .iter()
        .find(|(is_previous, _, _)| !*is_previous)
        .map(|(_, frame, cutout)| or_media::matting::TemporalMatteFrame {
            source_rgba: frame.pixels(),
            cutout_rgba: cutout.as_slice(),
        });
    or_media::matting::refine_temporal(pixels, current.as_slice(), width, height, previous, next)
        .map_err(|error| PreviewError::new("MATTING_INFERENCE_FAILED", error.to_string()))
}
