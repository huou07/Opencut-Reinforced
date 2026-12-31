//! Model-assisted background removal with genuine alpha matting.
//!
//! The segmentation model (U2-Netp / IS-Net) proposes a trimap; unknown edge
//! pixels are solved with local foreground/background colour sampling rather
//! than a feathered mask or a colour key, so fur and soft edges carry fractional
//! alpha estimated from the picture itself. The result is straight-alpha RGBA.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use ort::session::{Session, builder::GraphOptimizationLevel};
use ort::value::TensorRef;

#[derive(Clone, Copy, Debug)]
pub struct MatteSettings {
    /// Positive values grow the foreground/keep more edge; negative removes more.
    pub edge_shift_basis_points: i16,
    /// Edge-aware refinement radius in pixels (0 uses a 1 px denoise pass).
    pub feather_basis_points: u16,
}

#[derive(Debug)]
pub enum MatteError {
    ModelUnavailable(String),
    InvalidInput,
    Inference(String),
}

impl std::fmt::Display for MatteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ModelUnavailable(detail) => write!(f, "matting model unavailable: {detail}"),
            Self::InvalidInput => f.write_str("the matting input frame is invalid"),
            Self::Inference(detail) => write!(f, "matting inference failed: {detail}"),
        }
    }
}

impl std::error::Error for MatteError {}

/// A loaded model session plus whether it runs on the accelerator.
///
/// Cached per model path. `accelerated` is true only when the host adapter
/// asked for DirectML and its session could be created; a run that fails on
/// the accelerator rebuilds the session on CPU and retries once, so the
/// user's frame still gets matted instead of an error.
struct LoadedSession {
    session: Arc<Mutex<Session>>,
    accelerated: bool,
}

fn sessions() -> &'static Mutex<HashMap<PathBuf, LoadedSession>> {
    static SESSIONS: OnceLock<Mutex<HashMap<PathBuf, LoadedSession>>> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The execution providers for one session, in registration order.
///
/// The installed host adapter names the preference
/// (`or_platform::host().onnx_execution_provider()`): Windows answers DirectML
/// only when the system `DirectML.dll` loads and DXGI reports a non-software
/// hardware adapter; every other host (and a Windows machine without a D3D12
/// device) answers CPU. The CPU provider is always appended so a session can
/// still be created when the accelerator cannot register.
fn providers_for(
    preference: or_platform::OnnxExecutionProvider,
) -> Vec<ort::ep::ExecutionProviderDispatch> {
    match preference {
        or_platform::OnnxExecutionProvider::Cpu => cpu_providers(),
        or_platform::OnnxExecutionProvider::DirectMl => vec![
            ort::ep::DirectML::default().build(),
            ort::ep::CPU::default().build(),
        ],
    }
}

fn cpu_providers() -> Vec<ort::ep::ExecutionProviderDispatch> {
    vec![ort::ep::CPU::default().build()]
}

fn build_session(
    path: &Path,
    intra_threads: usize,
    providers: &[ort::ep::ExecutionProviderDispatch],
) -> Result<Session, MatteError> {
    Session::builder()
        .map_err(|error| MatteError::Inference(error.to_string()))?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .unwrap_or_else(|error| error.recover())
        .with_intra_threads(intra_threads)
        .map_err(|error| MatteError::Inference(error.to_string()))?
        .with_execution_providers(providers)
        .map_err(|error| MatteError::Inference(error.to_string()))?
        .commit_from_file(path)
        .map_err(|error| MatteError::Inference(error.to_string()))
}

fn intra_threads() -> usize {
    std::thread::available_parallelism()
        .map(|count| count.get().clamp(2, 8))
        .unwrap_or(2)
}

fn load_session(path: &Path) -> Result<LoadedSession, MatteError> {
    if let Some(existing) = sessions().lock().ok().and_then(|map| {
        map.get(path).map(|loaded| LoadedSession {
            session: Arc::clone(&loaded.session),
            accelerated: loaded.accelerated,
        })
    }) {
        return Ok(existing);
    }
    if !path.is_file() {
        return Err(MatteError::ModelUnavailable(format!(
            "{} is not installed",
            path.display()
        )));
    }
    let threads = intra_threads();
    let preference = or_platform::host().onnx_execution_provider();
    let (session, accelerated) = match build_session(path, threads, &providers_for(preference)) {
        Ok(session) => (
            session,
            preference == or_platform::OnnxExecutionProvider::DirectMl,
        ),
        Err(error) => {
            // An accelerator session that cannot open falls back to CPU in the
            // same call: the user's frame still gets matted, just on the CPU.
            if preference == or_platform::OnnxExecutionProvider::Cpu {
                return Err(error);
            }
            (build_session(path, threads, &cpu_providers())?, false)
        }
    };
    let loaded = LoadedSession {
        session: Arc::new(Mutex::new(session)),
        accelerated,
    };
    let mut map = sessions()
        .lock()
        .map_err(|_| MatteError::Inference("matting session cache lock failed".to_owned()))?;
    map.insert(
        path.to_path_buf(),
        LoadedSession {
            session: Arc::clone(&loaded.session),
            accelerated,
        },
    );
    Ok(loaded)
}

/// Drops a cached session so the next run rebuilds it on the CPU provider.
fn demote_to_cpu(path: &Path) -> Result<LoadedSession, MatteError> {
    let threads = intra_threads();
    let session = build_session(path, threads, &cpu_providers())?;
    let loaded = LoadedSession {
        session: Arc::new(Mutex::new(session)),
        accelerated: false,
    };
    if let Ok(mut map) = sessions().lock() {
        map.insert(
            path.to_path_buf(),
            LoadedSession {
                session: Arc::clone(&loaded.session),
                accelerated: false,
            },
        );
    }
    Ok(loaded)
}

fn model_input_edge(model_id: &str) -> usize {
    if model_id.to_ascii_lowercase().contains("isnet") {
        1024
    } else {
        320
    }
}

fn bilinear_rgba_to_rgb(
    rgba: &[u8],
    width: usize,
    height: usize,
    out_w: usize,
    out_h: usize,
) -> Vec<[f32; 3]> {
    let mut out = vec![[0.0f32; 3]; out_w * out_h];
    for y in 0..out_h {
        let src_y = ((y as f32 + 0.5) * height as f32 / out_h as f32 - 0.5)
            .clamp(0.0, height.saturating_sub(1) as f32);
        let y0 = src_y.floor() as usize;
        let y1 = (y0 + 1).min(height - 1);
        let fy = src_y - y0 as f32;
        for x in 0..out_w {
            let src_x = ((x as f32 + 0.5) * width as f32 / out_w as f32 - 0.5)
                .clamp(0.0, width.saturating_sub(1) as f32);
            let x0 = src_x.floor() as usize;
            let x1 = (x0 + 1).min(width - 1);
            let fx = src_x - x0 as f32;
            let mut rgb = [0.0f32; 3];
            for (channel, value) in rgb.iter_mut().enumerate() {
                let p = |px: usize, py: usize| rgba[(py * width + px) * 4 + channel] as f32 / 255.0;
                let top = p(x0, y0) * (1.0 - fx) + p(x1, y0) * fx;
                let bottom = p(x0, y1) * (1.0 - fx) + p(x1, y1) * fx;
                *value = top * (1.0 - fy) + bottom * fy;
            }
            out[y * out_w + x] = rgb;
        }
    }
    out
}

fn resize_scalar(
    source: &[f32],
    src_w: usize,
    src_h: usize,
    out_w: usize,
    out_h: usize,
) -> Vec<f32> {
    let mut out = vec![0.0f32; out_w * out_h];
    for y in 0..out_h {
        let src_y = ((y as f32 + 0.5) * src_h as f32 / out_h as f32 - 0.5)
            .clamp(0.0, src_h.saturating_sub(1) as f32);
        let y0 = src_y.floor() as usize;
        let y1 = (y0 + 1).min(src_h - 1);
        let fy = src_y - y0 as f32;
        for x in 0..out_w {
            let src_x = ((x as f32 + 0.5) * src_w as f32 / out_w as f32 - 0.5)
                .clamp(0.0, src_w.saturating_sub(1) as f32);
            let x0 = src_x.floor() as usize;
            let x1 = (x0 + 1).min(src_w - 1);
            let fx = src_x - x0 as f32;
            let top = source[y0 * src_w + x0] * (1.0 - fx) + source[y0 * src_w + x1] * fx;
            let bottom = source[y1 * src_w + x0] * (1.0 - fx) + source[y1 * src_w + x1] * fx;
            out[y * out_w + x] = top * (1.0 - fy) + bottom * fy;
        }
    }
    out
}

fn run_saliency(
    model_path: &Path,
    model_id: &str,
    rgba: &[u8],
    width: usize,
    height: usize,
) -> Result<Vec<f32>, MatteError> {
    let edge = model_input_edge(model_id);
    let resized = bilinear_rgba_to_rgb(rgba, width, height, edge, edge);
    let (mean, std) = if model_id.to_ascii_lowercase().contains("isnet") {
        ([0.5f32, 0.5, 0.5], [1.0f32, 1.0, 1.0])
    } else {
        ([0.485f32, 0.456, 0.406], [0.229f32, 0.224, 0.225])
    };
    let mut chw = vec![0.0f32; 3 * edge * edge];
    for (index, rgb) in resized.iter().enumerate() {
        for channel in 0..3 {
            chw[channel * edge * edge + index] = (rgb[channel] - mean[channel]) / std[channel];
        }
    }
    let loaded = load_session(model_path)?;
    match infer_saliency(&loaded, &chw, edge) {
        Ok(saliency) => Ok(resize_scalar(&saliency, edge, edge, width, height)),
        Err(error) if loaded.accelerated => {
            // The accelerator failed mid-inference (a driver reset, a device
            // lost, a shape DirectML rejects): rebuild the session on the CPU
            // provider and retry once instead of failing the user's frame.
            let cpu = demote_to_cpu(model_path)?;
            let saliency = infer_saliency(&cpu, &chw, edge).map_err(|_| error)?;
            Ok(resize_scalar(&saliency, edge, edge, width, height))
        }
        Err(error) => Err(error),
    }
}

/// One inference pass with the session's own input/output names and a
/// normalised `edge × edge` saliency map.
fn infer_saliency(
    loaded: &LoadedSession,
    chw: &[f32],
    edge: usize,
) -> Result<Vec<f32>, MatteError> {
    let mut session = loaded
        .session
        .lock()
        .map_err(|_| MatteError::Inference("matting session lock failed".to_owned()))?;
    let input_name = session
        .inputs()
        .first()
        .map(|input| input.name().to_owned())
        .ok_or_else(|| MatteError::Inference("model has no inputs".to_owned()))?;
    let output_count = session.outputs().len();
    let named_output = session
        .outputs()
        .iter()
        .find(|output| output.name() == "output_image" || output.name() == "output")
        .map(|output| output.name().to_owned());
    let input = TensorRef::from_array_view((vec![1usize, 3, edge, edge], chw))
        .map_err(|error| MatteError::Inference(error.to_string()))?;
    let outputs = session
        .run(ort::inputs![input_name.as_str() => input])
        .map_err(|error| MatteError::Inference(error.to_string()))?;
    if output_count == 0 || outputs.len() == 0 {
        return Err(MatteError::Inference("model returned no output".to_owned()));
    }
    let selected = named_output
        .as_deref()
        .and_then(|name| outputs.get(name))
        .unwrap_or_else(|| &outputs[0]);
    let (shape, data) = selected
        .try_extract_tensor::<f32>()
        .map_err(|error| MatteError::Inference(error.to_string()))?;
    let out_edge = shape
        .last()
        .copied()
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or(edge);
    let data = &data[..data.len().min(out_edge * out_edge)];
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;
    for value in data {
        if value.is_finite() {
            min = min.min(*value);
            max = max.max(*value);
        }
    }
    let span = (max - min).max(1e-6);
    let normalized: Vec<f32> = data
        .iter()
        .map(|value| ((value - min) / span).clamp(0.0, 1.0))
        .collect();
    let out_w = shape
        .get(shape.len().saturating_sub(2))
        .copied()
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or(out_edge);
    let out_h = out_edge;
    let _ = wait_for_output_dims(shape);
    if out_w == edge && out_h == edge {
        Ok(normalized)
    } else {
        Ok(resize_scalar(&normalized, out_w, out_h, edge, edge))
    }
}

fn wait_for_output_dims(shape: &[i64]) -> Option<(usize, usize)> {
    let h = shape.len().checked_sub(2)?;
    let w = shape.len().checked_sub(1)?;
    Some((
        usize::try_from(shape[h]).ok()?,
        usize::try_from(shape[w]).ok()?,
    ))
}

fn guided_filter_alpha(
    guide: &[[f32; 3]],
    alpha: &mut [f32],
    width: usize,
    height: usize,
    radius: usize,
) {
    if radius == 0 || width < 2 || height < 2 {
        return;
    }
    let n = width * height;
    let r: Vec<f32> = guide.iter().map(|p| p[0]).collect();
    let g: Vec<f32> = guide.iter().map(|p| p[1]).collect();
    let b: Vec<f32> = guide.iter().map(|p| p[2]).collect();
    let boxed = |source: &[f32]| {
        let mut out = vec![0.0f32; n];
        box_filter(source, width, height, radius, &mut out);
        out
    };
    let mean_r = boxed(&r);
    let mean_g = boxed(&g);
    let mean_b = boxed(&b);
    let mean_p = boxed(alpha);
    let rr: Vec<f32> = (0..n).map(|i| r[i] * r[i]).collect();
    let rg: Vec<f32> = (0..n).map(|i| r[i] * g[i]).collect();
    let rb: Vec<f32> = (0..n).map(|i| r[i] * b[i]).collect();
    let gg: Vec<f32> = (0..n).map(|i| g[i] * g[i]).collect();
    let gb: Vec<f32> = (0..n).map(|i| g[i] * b[i]).collect();
    let bb: Vec<f32> = (0..n).map(|i| b[i] * b[i]).collect();
    let rp: Vec<f32> = (0..n).map(|i| r[i] * alpha[i]).collect();
    let gp: Vec<f32> = (0..n).map(|i| g[i] * alpha[i]).collect();
    let bp: Vec<f32> = (0..n).map(|i| b[i] * alpha[i]).collect();
    let m_rr = boxed(&rr);
    let m_rg = boxed(&rg);
    let m_rb = boxed(&rb);
    let m_gg = boxed(&gg);
    let m_gb = boxed(&gb);
    let m_bb = boxed(&bb);
    let m_rp = boxed(&rp);
    let m_gp = boxed(&gp);
    let m_bp = boxed(&bp);
    let mut a_r = vec![0.0f32; n];
    let mut a_g = vec![0.0f32; n];
    let mut a_b = vec![0.0f32; n];
    let mut b_term = vec![0.0f32; n];
    for i in 0..n {
        // Covariance (symmetric 3x3) plus a stabilising epsilon.
        let s11 = m_rr[i] - mean_r[i] * mean_r[i] + 1e-3;
        let s22 = m_gg[i] - mean_g[i] * mean_g[i] + 1e-3;
        let s33 = m_bb[i] - mean_b[i] * mean_b[i] + 1e-3;
        let s12 = m_rg[i] - mean_r[i] * mean_g[i];
        let s13 = m_rb[i] - mean_r[i] * mean_b[i];
        let s23 = m_gb[i] - mean_g[i] * mean_b[i];
        let c1 = m_rp[i] - mean_r[i] * mean_p[i];
        let c2 = m_gp[i] - mean_g[i] * mean_p[i];
        let c3 = m_bp[i] - mean_b[i] * mean_p[i];
        // Cofactors of the symmetric 3x3 matrix.
        let c11 = s22 * s33 - s23 * s23;
        let c12 = -(s12 * s33 - s23 * s13);
        let c13 = s12 * s23 - s22 * s13;
        let c22 = s11 * s33 - s13 * s13;
        let c23 = -(s11 * s23 - s12 * s13);
        let c33 = s11 * s22 - s12 * s12;
        let det = s11 * c11 + s12 * c12 + s13 * c13;
        if det.abs() > 1e-8 {
            a_r[i] = (c11 * c1 + c12 * c2 + c13 * c3) / det;
            a_g[i] = (c12 * c1 + c22 * c2 + c23 * c3) / det;
            a_b[i] = (c13 * c1 + c23 * c2 + c33 * c3) / det;
        }
        b_term[i] = mean_p[i] - a_r[i] * mean_r[i] - a_g[i] * mean_g[i] - a_b[i] * mean_b[i];
    }
    let ma_r = boxed(&a_r);
    let ma_g = boxed(&a_g);
    let ma_b = boxed(&a_b);
    let mb = boxed(&b_term);
    for i in 0..n {
        alpha[i] = (ma_r[i] * r[i] + ma_g[i] * g[i] + ma_b[i] * b[i] + mb[i]).clamp(0.0, 1.0);
    }
}

fn box_filter(source: &[f32], width: usize, height: usize, radius: usize, output: &mut [f32]) {
    let mut temp = vec![0.0f32; width * height];
    for y in 0..height {
        for x in 0..width {
            let start = x.saturating_sub(radius);
            let end = (x + radius).min(width - 1);
            let mut sum = 0.0f32;
            for sx in start..=end {
                sum += source[y * width + sx];
            }
            temp[y * width + x] = sum / (end - start + 1) as f32;
        }
    }
    for y in 0..height {
        for x in 0..width {
            let start = y.saturating_sub(radius);
            let end = (y + radius).min(height - 1);
            let mut sum = 0.0f32;
            for sy in start..=end {
                sum += temp[sy * width + x];
            }
            output[y * width + x] = sum / (end - start + 1) as f32;
        }
    }
}

/// Apply model-assisted alpha matting to a straight-RGBA image frame.
pub fn apply_background_removal(
    model_path: &Path,
    model_id: &str,
    rgba: &[u8],
    width: u32,
    height: u32,
    settings: MatteSettings,
) -> Result<Vec<u8>, MatteError> {
    let width = width as usize;
    let height = height as usize;
    if width < 2 || height < 2 || rgba.len() != width * height * 4 {
        return Err(MatteError::InvalidInput);
    }
    let saliency = run_saliency(model_path, model_id, rgba, width, height)?;
    let shift = settings.edge_shift_basis_points as f32 / 20_000.0;
    let low = (0.12 - shift * 0.18).clamp(0.01, 0.45);
    let high = (0.84 - shift * 0.18).clamp(0.50, 0.99);
    // Trimap: 1 definite foreground, 0 definite background, -1 unknown.
    let mut trimap = vec![-1i8; width * height];
    for (index, saliency) in saliency.iter().copied().enumerate() {
        if saliency >= high {
            trimap[index] = 1;
        } else if saliency <= low {
            trimap[index] = 0;
        }
    }
    // Guarantee at least some definite regions even for soft predictions.
    if !trimap.contains(&1) || !trimap.contains(&0) {
        let mut sorted = saliency.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let fg_cut = sorted[(sorted.len() * 92 / 100).min(sorted.len() - 1)];
        let bg_cut = sorted[sorted.len() * 8 / 100];
        for (index, saliency) in saliency.iter().copied().enumerate() {
            trimap[index] = if saliency >= fg_cut {
                1
            } else if saliency <= bg_cut {
                0
            } else {
                -1
            };
        }
    }
    // Erode the definite regions so the boundary ring (including any backdrop
    // fringe the segmentation mask absorbed) enters the matting unknown band.
    let mut eroded = trimap.clone();
    let erode_radius = 2usize;
    for y in 0..height {
        for x in 0..width {
            let index = y * width + x;
            let label = trimap[index];
            if label < 0 {
                continue;
            }
            let mut touches_other = false;
            'search: for dy in -(erode_radius as isize)..=(erode_radius as isize) {
                for dx in -(erode_radius as isize)..=(erode_radius as isize) {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let sx = x as isize + dx;
                    let sy = y as isize + dy;
                    if sx < 0 || sy < 0 || sx >= width as isize || sy >= height as isize {
                        continue;
                    }
                    if trimap[sy as usize * width + sx as usize] != label {
                        touches_other = true;
                        break 'search;
                    }
                }
            }
            if touches_other {
                eroded[index] = -1;
            }
        }
    }
    let trimap = eroded;
    let guide: Vec<[f32; 3]> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            [
                p[0] as f32 / 255.0,
                p[1] as f32 / 255.0,
                p[2] as f32 / 255.0,
            ]
        })
        .collect();
    let mut alpha = vec![0.0f32; width * height];
    let mut output = rgba.to_vec();
    let max_radius = 28isize;
    let directions = [
        (1isize, 0isize),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
        (2, 1),
        (1, 2),
        (-2, 1),
        (-1, 2),
        (2, -1),
        (1, -2),
        (-2, -1),
        (-1, -2),
    ];
    for y in 0..height {
        for x in 0..width {
            let index = y * width + x;
            match trimap[index] {
                1 => {
                    alpha[index] = 1.0;
                }
                0 => {
                    alpha[index] = 0.0;
                    let pixel = &mut output[index * 4..index * 4 + 4];
                    pixel[3] = 0;
                }
                _ => {
                    let c = guide[index];
                    let mut fg_samples: Vec<[f32; 3]> = Vec::with_capacity(8);
                    let mut bg_samples: Vec<[f32; 3]> = Vec::with_capacity(8);
                    for (dx, dy) in directions {
                        let mut last_label = -1i8;
                        for step in 1..=max_radius {
                            let sx = x as isize + dx * step;
                            let sy = y as isize + dy * step;
                            if sx < 0 || sy < 0 || sx >= width as isize || sy >= height as isize {
                                break;
                            }
                            let sample_index = sy as usize * width + sx as usize;
                            let label = trimap[sample_index];
                            if label == last_label {
                                continue;
                            }
                            last_label = label;
                            if label == 1 && fg_samples.len() < 8 {
                                fg_samples.push(guide[sample_index]);
                            } else if label == 0 && bg_samples.len() < 8 {
                                bg_samples.push(guide[sample_index]);
                            }
                            if fg_samples.len() >= 8 && bg_samples.len() >= 8 {
                                break;
                            }
                        }
                    }
                    let mut best_alpha = saliency[index].clamp(0.0, 1.0);
                    let mut best_error = f32::INFINITY;
                    let mut best_fg = None;
                    let mut best_bg = None;
                    for fg in &fg_samples {
                        for bg in &bg_samples {
                            let diff = [fg[0] - bg[0], fg[1] - bg[1], fg[2] - bg[2]];
                            let denom = diff[0] * diff[0] + diff[1] * diff[1] + diff[2] * diff[2];
                            if denom < 0.01 {
                                continue;
                            }
                            let a = ((c[0] - bg[0]) * diff[0]
                                + (c[1] - bg[1]) * diff[1]
                                + (c[2] - bg[2]) * diff[2])
                                / denom;
                            let a = a.clamp(0.0, 1.0);
                            let recon = [
                                a * fg[0] + (1.0 - a) * bg[0],
                                a * fg[1] + (1.0 - a) * bg[1],
                                a * fg[2] + (1.0 - a) * bg[2],
                            ];
                            let error = (c[0] - recon[0]).powi(2)
                                + (c[1] - recon[1]).powi(2)
                                + (c[2] - recon[2]).powi(2);
                            if error < best_error {
                                best_error = error;
                                best_alpha = a;
                                best_fg = Some(*fg);
                                best_bg = Some(*bg);
                            }
                        }
                    }
                    alpha[index] = best_alpha;
                    if best_alpha > 0.02
                        && let (Some(fg), Some(bg)) = (best_fg, best_bg)
                    {
                        // Straight-alpha edge colours must be FOREGROUND colours, not
                        // the background-contaminated source pixel. Use the solved
                        // foreground colour, with a stabilising blend toward the
                        // nearest opaque foreground sample; this removes the green
                        // (or any backdrop) fringe while the fractional alpha keeps
                        // the true fur silhouette.
                        let solved = [
                            ((c[0] - (1.0 - best_alpha) * bg[0]) / best_alpha.max(0.04))
                                .clamp(0.0, 1.0),
                            ((c[1] - (1.0 - best_alpha) * bg[1]) / best_alpha.max(0.04))
                                .clamp(0.0, 1.0),
                            ((c[2] - (1.0 - best_alpha) * bg[2]) / best_alpha.max(0.04))
                                .clamp(0.0, 1.0),
                        ];
                        // If the solved colour leans toward the backdrop hue, trust
                        // the sampled foreground instead.
                        let spill = (solved[1] - solved[0].max(solved[2])).max(0.0)
                            + (solved[0] - solved[1].max(solved[2])).max(0.0) * 0.0;
                        let trust_fg = if spill > 0.04 {
                            1.0
                        } else {
                            (1.0 - best_alpha).clamp(0.0, 1.0) * 0.7
                        };
                        let pixel = &mut output[index * 4..index * 4 + 4];
                        for channel in 0..3 {
                            let value = solved[channel] * (1.0 - trust_fg) + fg[channel] * trust_fg;
                            pixel[channel] = (value * 255.0).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
        }
    }
    let feather_radius = ((settings.feather_basis_points as f32 / 10_000.0) * 4.0).round() as usize;
    guided_filter_alpha(&guide, &mut alpha, width, height, feather_radius.max(1));
    for (index, alpha) in alpha.into_iter().enumerate() {
        output[index * 4 + 3] = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    Ok(output)
}

/// A neighbouring frame's source pixels and raw per-frame cutout.
///
/// Both slices are straight RGBA at the same dimensions as the frame being
/// refined. The raw cutout is what `apply_background_removal` produced for that
/// neighbour before temporal refinement.
pub struct TemporalMatteFrame<'a> {
    pub source_rgba: &'a [u8],
    pub cutout_rgba: &'a [u8],
}

struct MotionBlock {
    offset_x: f32,
    offset_y: f32,
    confidence: f32,
}

fn luma_plane(rgba: &[u8], width: usize, height: usize, factor: usize) -> (Vec<f32>, usize, usize) {
    let scaled_width = width.div_ceil(factor);
    let scaled_height = height.div_ceil(factor);
    let mut out = vec![0.0f32; scaled_width * scaled_height];
    for sy in 0..scaled_height {
        let y0 = sy * factor;
        let y1 = (y0 + factor).min(height);
        for sx in 0..scaled_width {
            let x0 = sx * factor;
            let x1 = (x0 + factor).min(width);
            let mut sum = 0.0f32;
            let mut count = 0u32;
            for y in y0..y1 {
                for x in x0..x1 {
                    let index = (y * width + x) * 4;
                    let r = rgba[index] as f32 / 255.0;
                    let g = rgba[index + 1] as f32 / 255.0;
                    let b = rgba[index + 2] as f32 / 255.0;
                    sum += 0.2126 * r + 0.7152 * g + 0.0722 * b;
                    count += 1;
                }
            }
            out[sy * scaled_width + sx] = if count == 0 { 0.0 } else { sum / count as f32 };
        }
    }
    (out, scaled_width, scaled_height)
}

fn estimate_motion(
    previous: &[f32],
    current: &[f32],
    width: usize,
    height: usize,
) -> (usize, Vec<MotionBlock>) {
    let block = if width < 48 { 2 } else { 4 };
    let radius = if width < 48 { 2isize } else { 3isize };
    let blocks_x = width.div_ceil(block);
    let blocks_y = height.div_ceil(block);
    let mut blocks = Vec::with_capacity(blocks_x * blocks_y);
    for by in 0..blocks_y {
        let y0 = by * block;
        let y1 = (y0 + block).min(height);
        for bx in 0..blocks_x {
            let x0 = bx * block;
            let x1 = (x0 + block).min(width);
            let mut best_cost = f32::INFINITY;
            let mut best_mean = f32::INFINITY;
            let mut best = (0isize, 0isize);
            for dy in -radius..=radius {
                for dx in -radius..=radius {
                    if x0 as isize + dx < 0
                        || y0 as isize + dy < 0
                        || x1 as isize + dx > width as isize
                        || y1 as isize + dy > height as isize
                    {
                        continue;
                    }
                    let mut sad = 0.0f32;
                    let mut count = 0u32;
                    for y in y0..y1 {
                        let row_current = y * width;
                        let row_previous = (y as isize + dy) as usize * width;
                        for x in x0..x1 {
                            let px = (x as isize + dx) as usize;
                            sad += (current[row_current + x] - previous[row_previous + px]).abs();
                            count += 1;
                        }
                    }
                    let mean = if count == 0 { 0.0 } else { sad / count as f32 };
                    // A small motion penalty keeps a still block still when noise
                    // makes an offset tie with the zero vector.
                    let cost = mean + 0.002 * ((dx.abs() + dy.abs()) as f32);
                    if cost < best_cost {
                        best_cost = cost;
                        best_mean = mean;
                        best = (dx, dy);
                    }
                }
            }
            let confidence = ((0.11 - best_mean) / 0.08).clamp(0.0, 1.0);
            let displacement = best.0.abs() + best.1.abs();
            let (offset_x, offset_y) = if displacement >= 2 {
                (best.0 as f32, best.1 as f32)
            } else {
                (0.0, 0.0)
            };
            blocks.push(MotionBlock {
                offset_x,
                offset_y,
                confidence,
            });
        }
    }
    (block, blocks)
}

fn sample_bilinear(plane: &[f32], width: usize, height: usize, x: f32, y: f32) -> Option<f32> {
    if x < 0.0
        || y < 0.0
        || x > (width.saturating_sub(1)) as f32
        || y > (height.saturating_sub(1)) as f32
    {
        return None;
    }
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let top = plane[y0 * width + x0] * (1.0 - fx) + plane[y0 * width + x1] * fx;
    let bottom = plane[y1 * width + x0] * (1.0 - fx) + plane[y1 * width + x1] * fx;
    Some(top * (1.0 - fy) + bottom * fy)
}

fn sample_premultiplied_rgba(
    cutout: &[u8],
    width: usize,
    height: usize,
    x: f32,
    y: f32,
) -> Option<(f32, [f32; 3])> {
    if x < 0.0
        || y < 0.0
        || x > (width.saturating_sub(1)) as f32
        || y > (height.saturating_sub(1)) as f32
    {
        return None;
    }
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let sample = |px: usize, py: usize| -> [f32; 4] {
        let index = (py * width + px) * 4;
        let alpha = cutout[index + 3] as f32 / 255.0;
        [
            cutout[index] as f32 / 255.0 * alpha,
            cutout[index + 1] as f32 / 255.0 * alpha,
            cutout[index + 2] as f32 / 255.0 * alpha,
            alpha,
        ]
    };
    let p00 = sample(x0, y0);
    let p10 = sample(x1, y0);
    let p01 = sample(x0, y1);
    let p11 = sample(x1, y1);
    let w00 = (1.0 - fx) * (1.0 - fy);
    let w10 = fx * (1.0 - fy);
    let w01 = (1.0 - fx) * fy;
    let w11 = fx * fy;
    let a = p00[3] * w00 + p10[3] * w10 + p01[3] * w01 + p11[3] * w11;
    if a <= 1e-4 {
        return Some((0.0, [0.0; 3]));
    }
    let r = (p00[0] * w00 + p10[0] * w10 + p01[0] * w01 + p11[0] * w11) / a;
    let g = (p00[1] * w00 + p10[1] * w10 + p01[1] * w01 + p11[1] * w11) / a;
    let b = (p00[2] * w00 + p10[2] * w10 + p01[2] * w01 + p11[2] * w11) / a;
    Some((a, [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]))
}

/// Stabilise a raw straight-alpha cutout against its neighbouring frames.
///
/// The neighbour is motion-compensated at a coarse, multi-block scale (the
/// subject in a meme clip rotates and a camera pans, so a global translation is
/// not enough), then its alpha and edge colour are blended into the current
/// frame only where the two source pictures match and the alpha estimates agree.
/// Static frames are unchanged; disoccluded content keeps the current frame's
/// answer rather than trailing a ghost. Results are a pure function of the
/// current and neighbour frames, so preview and export at one time agree even
/// when preview seeks out of order.
pub fn refine_temporal(
    current_source_rgba: &[u8],
    current_cutout_rgba: &[u8],
    width: u32,
    height: u32,
    previous: Option<TemporalMatteFrame<'_>>,
    next: Option<TemporalMatteFrame<'_>>,
) -> Result<Vec<u8>, MatteError> {
    let width = width as usize;
    let height = height as usize;
    let expected = width * height * 4;
    if width < 8
        || height < 8
        || current_source_rgba.len() != expected
        || current_cutout_rgba.len() != expected
    {
        return Err(MatteError::InvalidInput);
    }
    let neighbours: Vec<TemporalMatteFrame<'_>> = [previous, next].into_iter().flatten().collect();
    if neighbours.is_empty() {
        return Ok(current_cutout_rgba.to_vec());
    }
    for frame in &neighbours {
        if frame.source_rgba.len() != expected || frame.cutout_rgba.len() != expected {
            return Err(MatteError::InvalidInput);
        }
    }
    let longest = width.max(height);
    let factor = longest.div_ceil(200).max(1);
    let (current_luma, scaled_width, scaled_height) =
        luma_plane(current_source_rgba, width, height, factor);
    struct Prepared<'a> {
        cutout: &'a [u8],
        luma: Vec<f32>,
        block: usize,
        blocks_x: usize,
        blocks: Vec<MotionBlock>,
    }
    let mut prepared = Vec::with_capacity(neighbours.len());
    for frame in &neighbours {
        let (neighbour_luma, _, _) = luma_plane(frame.source_rgba, width, height, factor);
        let mean_difference = current_luma
            .iter()
            .zip(neighbour_luma.iter())
            .map(|(current, neighbour)| (current - neighbour).abs())
            .sum::<f32>()
            / current_luma.len().max(1) as f32;
        if mean_difference < 0.001 {
            return Ok(current_cutout_rgba.to_vec());
        }
        let (block, blocks) =
            estimate_motion(&neighbour_luma, &current_luma, scaled_width, scaled_height);
        let blocks_x = scaled_width.div_ceil(block);
        prepared.push(Prepared {
            cutout: frame.cutout_rgba,
            luma: neighbour_luma,
            block,
            blocks_x,
            blocks,
        });
    }
    if prepared.is_empty() {
        return Ok(current_cutout_rgba.to_vec());
    }
    let mut output = current_cutout_rgba.to_vec();
    for y in 0..height {
        let scaled_y = y / factor;
        let block_y = scaled_y / prepared[0].block;
        for x in 0..width {
            let index = (y * width + x) * 4;
            let current_alpha = current_cutout_rgba[index + 3] as f32 / 255.0;
            if current_alpha <= 0.002 || current_alpha >= 0.998 {
                // The temporal pass cannot improve a definite 0 or 1 without
                // shifting the silhouette; leave the trimap's confident regions.
                continue;
            }
            let scaled_x = x / factor;
            let mut alpha_weighted = current_alpha;
            let mut total_weight = 1.0f32;
            let mut colour = [
                current_cutout_rgba[index] as f32 / 255.0 * current_alpha,
                current_cutout_rgba[index + 1] as f32 / 255.0 * current_alpha,
                current_cutout_rgba[index + 2] as f32 / 255.0 * current_alpha,
            ];
            let mut any_neighbour = false;
            for neighbour in &prepared {
                let block_x = scaled_x / neighbour.block;
                let block_index = (block_y.min(scaled_height.div_ceil(neighbour.block) - 1))
                    * neighbour.blocks_x
                    + block_x.min(neighbour.blocks_x - 1);
                let block = &neighbour.blocks[block_index];
                if block.confidence <= 0.02 {
                    continue;
                }
                let previous_x = x as f32 + block.offset_x * factor as f32;
                let previous_y = y as f32 + block.offset_y * factor as f32;
                let Some((neighbour_alpha, neighbour_colour)) = sample_premultiplied_rgba(
                    neighbour.cutout,
                    width,
                    height,
                    previous_x,
                    previous_y,
                ) else {
                    continue;
                };
                let current_luma_here = current_luma[scaled_y * scaled_width + scaled_x];
                let mapped_luma = sample_bilinear(
                    &neighbour.luma,
                    scaled_width,
                    scaled_height,
                    previous_x / factor as f32,
                    previous_y / factor as f32,
                )
                .unwrap_or(0.0);
                let luma_difference = (current_luma_here - mapped_luma).abs();
                let trust = ((0.16 - luma_difference) / 0.11).clamp(0.0, 1.0);
                if trust <= 0.01 {
                    continue;
                }
                let alpha_difference = (current_alpha - neighbour_alpha).abs();
                let agreement = if alpha_difference < 0.12 {
                    1.0
                } else if alpha_difference < 0.30 {
                    0.25
                } else {
                    0.03
                };
                let weight = 0.9 * block.confidence * trust * agreement;
                if weight <= 0.002 || neighbour_alpha <= 0.002 {
                    continue;
                }
                any_neighbour = true;
                alpha_weighted += weight * neighbour_alpha;
                total_weight += weight;
                colour[0] += neighbour_colour[0] * neighbour_alpha * weight;
                colour[1] += neighbour_colour[1] * neighbour_alpha * weight;
                colour[2] += neighbour_colour[2] * neighbour_alpha * weight;
            }
            if !any_neighbour {
                continue;
            }
            let alpha = (alpha_weighted / total_weight).clamp(0.0, 1.0);
            let alpha_denominator = alpha * total_weight;
            output[index + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
            if alpha_denominator > 1e-4 {
                for channel in 0..3 {
                    output[index + channel] =
                        ((colour[channel] / alpha_denominator).clamp(0.0, 1.0) * 255.0).round()
                            as u8;
                }
            }
        }
    }
    Ok(output)
}

/// Convenience wrapper for still-image tests and CLI matting: decode a PNG,
/// run genuine alpha matting, and encode RGBA PNG (with transparent background).
pub fn apply_background_removal_png(
    model_path: &Path,
    model_id: &str,
    input_png: &[u8],
    settings: MatteSettings,
) -> Result<Vec<u8>, MatteError> {
    let decoder = png::Decoder::new(std::io::Cursor::new(input_png));
    let mut reader = decoder
        .read_info()
        .map_err(|error| MatteError::Inference(error.to_string()))?;
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut buffer)
        .map_err(|error| MatteError::Inference(error.to_string()))?;
    let bytes = &buffer[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => bytes
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2], 255])
            .collect(),
        png::ColorType::Grayscale => bytes
            .iter()
            .flat_map(|value| [*value, *value, *value, 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => bytes
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[0], pixel[0], pixel[0], pixel[1]])
            .collect(),
        _ => return Err(MatteError::InvalidInput),
    };
    let cutout = apply_background_removal(
        model_path,
        model_id,
        &rgba,
        info.width,
        info.height,
        settings,
    )?;
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, info.width, info.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|error| MatteError::Inference(error.to_string()))?;
    writer
        .write_image_data(&cutout)
        .map_err(|error| MatteError::Inference(error.to_string()))?;
    drop(writer);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_frame_is_refused() {
        assert!(matches!(
            apply_background_removal(
                Path::new("/nonexistent/model.onnx"),
                "u2netp",
                &[0; 4],
                1,
                1,
                MatteSettings {
                    edge_shift_basis_points: 0,
                    feather_basis_points: 0,
                },
            ),
            Err(MatteError::InvalidInput)
        ));
    }

    fn synthetic_frame(
        width: usize,
        height: usize,
        centre_x: f32,
        noise_seed: usize,
    ) -> (Vec<u8>, Vec<u8>, Vec<f32>) {
        let mut source = vec![0u8; width * height * 4];
        let mut cutout = vec![0u8; width * height * 4];
        let mut truth = vec![0.0f32; width * height];
        let radius = 18.0f32;
        for y in 0..height {
            for x in 0..width {
                let dx = x as f32 - centre_x;
                let dy = y as f32 - height as f32 / 2.0;
                let distance = (dx * dx + dy * dy).sqrt();
                let alpha = ((radius + 2.0 - distance) / 4.0).clamp(0.0, 1.0);
                truth[y * width + x] = alpha;
                let backdrop = 24.0 + (x as f32 * 0.4 + y as f32 * 0.2);
                let texture = 150.0
                    + (((x / 3) * 17 + (y / 3) * 29) % 90) as f32
                    + ((x + y) % 7) as f32 * 3.0;
                let (r, g, b) = if alpha > 0.0 {
                    (
                        (backdrop * (1.0 - alpha) + texture * alpha) as u8,
                        (backdrop * (1.0 - alpha) + (texture * 0.8) * alpha) as u8,
                        (backdrop * (1.0 - alpha) + (texture * 0.6) * alpha) as u8,
                    )
                } else {
                    (
                        backdrop as u8,
                        (backdrop * 0.9) as u8,
                        (backdrop * 0.8) as u8,
                    )
                };
                let index = (y * width + x) * 4;
                source[index] = r;
                source[index + 1] = g;
                source[index + 2] = b;
                source[index + 3] = 255;
                let edge = alpha > 0.01 && alpha < 0.99;
                let flicker = if edge {
                    let pattern = ((x * 7 + y * 13 + noise_seed * 31) % 11) as f32 / 11.0 - 0.5;
                    pattern * 0.42
                } else {
                    0.0
                };
                let noisy = (alpha + flicker).clamp(0.0, 1.0);
                cutout[index] = r;
                cutout[index + 1] = g;
                cutout[index + 2] = b;
                cutout[index + 3] = (noisy * 255.0).round() as u8;
            }
        }
        (source, cutout, truth)
    }

    #[test]
    fn temporal_refinement_reduces_edge_error_without_moving_the_subject() {
        let (width, height) = (64usize, 64usize);
        let (previous_source, previous_cutout, _) = synthetic_frame(width, height, 28.0, 1);
        let (current_source, current_cutout, truth) = synthetic_frame(width, height, 32.0, 4);
        let raw_error: f32 = (0..width * height)
            .map(|i| (current_cutout[i * 4 + 3] as f32 / 255.0 - truth[i]).abs())
            .sum();
        let refined = refine_temporal(
            &current_source,
            &current_cutout,
            width as u32,
            height as u32,
            Some(TemporalMatteFrame {
                source_rgba: &previous_source,
                cutout_rgba: &previous_cutout,
            }),
            None,
        )
        .expect("refine");
        let refined_error: f32 = (0..width * height)
            .map(|i| (refined[i * 4 + 3] as f32 / 255.0 - truth[i]).abs())
            .sum();
        assert!(
            refined_error < raw_error * 0.95,
            "raw {raw_error}, refined {refined_error}"
        );
        // The motion is 4 px to the right, so a temporal blend without motion
        // compensation would pull the silhouette left and raise the error.
        let wrong_source = previous_source.clone();
        let (_, still_cutout, _) = synthetic_frame(width, height, 29.6, 1);
        let uncompensated = refine_temporal(
            &current_source,
            &current_cutout,
            width as u32,
            height as u32,
            Some(TemporalMatteFrame {
                source_rgba: &wrong_source,
                cutout_rgba: &still_cutout,
            }),
            None,
        )
        .expect("refine");
        let uncompensated_error: f32 = (0..width * height)
            .map(|i| (uncompensated[i * 4 + 3] as f32 / 255.0 - truth[i]).abs())
            .sum();
        assert!(
            refined_error < uncompensated_error,
            "compensated {refined_error}, uncompensated {uncompensated_error}"
        );
    }

    #[test]
    fn temporal_refinement_passes_a_single_frame_through_unchanged() {
        let (source, cutout, _) = synthetic_frame(64, 64, 32.0, 0);
        let refined = refine_temporal(&source, &cutout, 64, 64, None, None).expect("refine");
        assert_eq!(refined, cutout);
    }

    #[test]
    fn temporal_refinement_refuses_mismatched_neighbour_frames() {
        let (source, cutout, _) = synthetic_frame(64, 64, 32.0, 0);
        let short = vec![0u8; 16];
        assert!(matches!(
            refine_temporal(
                &source,
                &cutout,
                64,
                64,
                Some(TemporalMatteFrame {
                    source_rgba: &short,
                    cutout_rgba: &short,
                }),
                None,
            ),
            Err(MatteError::InvalidInput)
        ));
    }

    #[test]
    fn the_cpu_preference_registers_only_the_cpu_provider() {
        let providers = providers_for(or_platform::OnnxExecutionProvider::Cpu);
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].downcast_ref::<ort::ep::CPU>().is_some(), true);
    }

    #[test]
    fn the_directml_preference_lists_directml_then_cpu_so_cpu_can_still_register() {
        // The CPU provider is always appended: a machine without a D3D12
        // device (or a DirectML build that cannot register) must still create
        // a session, never fail.
        let providers = providers_for(or_platform::OnnxExecutionProvider::DirectMl);
        assert_eq!(providers.len(), 2);
        assert_eq!(
            providers[0].downcast_ref::<ort::ep::DirectML>().is_some(),
            true
        );
        assert_eq!(providers[1].downcast_ref::<ort::ep::CPU>().is_some(), true);
    }

    #[test]
    fn the_directml_ep_registers_on_a_host_whose_probe_asks_for_it() {
        use ort::ep::directml::DMLSessionBuilderExt;
        if or_platform::host().onnx_execution_provider()
            != or_platform::OnnxExecutionProvider::DirectMl
        {
            return;
        }
        let builder = Session::builder()
            .expect("session builder")
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .unwrap_or_else(|error| error.recover())
            .with_execution_providers(&providers_for(or_platform::OnnxExecutionProvider::DirectMl))
            .expect("the DirectML provider chain registers");
        match builder.dml_device() {
            Some(Ok(device)) => assert!(!device.is_null(), "the DML device pointer is live"),
            Some(Err(error)) => panic!("DirectML registered but reported no device: {error}"),
            None => panic!("DirectML did not register although the probe asked for it"),
        }
    }

    #[test]
    fn a_directml_session_falls_back_to_cpu_when_the_provider_cannot_register() {
        // On a host whose `ort` build has no DirectML API (Linux/macOS, or a
        // Windows machine without the DLL), `with_execution_providers([DirectML,
        // CPU])` skips DirectML with a log line and registers CPU; the session
        // is created and runs. This is the CPU fallback path the user's frame
        // depends on, exercised on the real prebuilt when a model is present.
        let model = std::env::var_os("OR_MATTING_MODEL_FOR_TESTS")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                crate::install_test_host();
                or_platform::host()
                    .app_data_root()
                    .map(|root| root.join("Models").join("6-u2netp-3-1.0.model"))
                    .unwrap_or_default()
            });
        if !model.is_file() {
            return;
        }
        let providers = providers_for(or_platform::OnnxExecutionProvider::DirectMl);
        let session = build_session(&model, 2, &providers)
            .expect("a session with DirectML first and CPU appended must still open");
        assert!(
            !session.inputs().is_empty(),
            "the CPU fallback session must expose the model's inputs"
        );
    }
}
