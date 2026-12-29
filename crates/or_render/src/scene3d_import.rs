//! Mesh importers for the 3D renderer: glTF/GLB, OBJ/MTL, STL and PLY.
//!
//! Every loader is honest about what it keeps and what it drops: unsupported
//! extensions, missing external files, ignored vertex attribute sets and
//! unsupported compression are returned as warnings alongside the meshes so a
//! caller never mistakes a partial import for a complete one.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::scene3d_types::*;

const MAX_MODEL_BYTES: u64 = 512 * 1024 * 1024;
const MAX_ACCESSOR_COUNT: usize = 20_000_000;
const MAX_CLOUD_POINTS: usize = 50_000;

#[derive(Clone)]
pub(crate) struct LoadedModel {
    pub meshes: Arc<Vec<CpuMesh>>,
    pub warnings: Vec<String>,
    pub has_animation: bool,
}

/// Load a model from `path` at `time_ms`, using a small cache keyed by file
/// identity and (for animated files) sample time.
pub(crate) fn load_model_cached(
    path: &Path,
    time_ms: f64,
    scene_index: Option<usize>,
) -> Result<LoadedModel, String> {
    let metadata = std::fs::metadata(path)
        .map_err(|e| format!("cannot read model {}: {e}", path.display()))?;
    if metadata.len() > MAX_MODEL_BYTES {
        return Err(format!(
            "model {} is larger than the {} MiB import limit",
            path.display(),
            MAX_MODEL_BYTES / (1024 * 1024)
        ));
    }
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let animated = model_is_animated(path);
    let time_key = if animated {
        (time_ms.max(0.0) * 1000.0).round() as u64
    } else {
        0
    };
    let key = (
        path.to_path_buf(),
        modified,
        metadata.len(),
        time_key,
        scene_index.unwrap_or(0),
    );
    let cache = loaded_model_cache();
    if let Ok(mut cache) = cache.lock() {
        cache.clock = cache.clock.wrapping_add(1);
        let clock = cache.clock;
        if let Some((entry, last_used)) = cache.entries.get_mut(&key) {
            *last_used = clock;
            return Ok(entry.clone());
        }
    }
    let mut loaded = load_model_uncached(path, time_ms, scene_index)?;
    if !animated {
        loaded.has_animation = false;
    }
    if let Ok(mut cache) = cache.lock() {
        cache.clock = cache.clock.wrapping_add(1);
        let clock = cache.clock;
        cache.entries.insert(key.clone(), (loaded.clone(), clock));
        while cache.entries.len() > LOADED_MODEL_CACHE_ENTRIES {
            let Some(oldest) = cache
                .entries
                .iter()
                .filter(|(entry_key, _)| **entry_key != key)
                .min_by_key(|(_, (_, last_used))| *last_used)
                .map(|(entry_key, _)| entry_key.clone())
            else {
                break;
            };
            cache.entries.remove(&oldest);
        }
    }
    Ok(loaded)
}

const LOADED_MODEL_CACHE_ENTRIES: usize = 32;

fn loaded_model_cache() -> &'static Mutex<LoadedModelCache> {
    static CACHE: OnceLock<Mutex<LoadedModelCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(LoadedModelCache::default()))
}

/// Drops the process-wide model parse caches a closed project left behind.
///
/// The loaded-model cache holds up to 32 imported models (vertices, textures,
/// animation tracks) and the parsed-glTF cache up to 8 parsed documents. They
/// are keyed by file identity, not by project, so they outlive the project that
/// loaded them. The next project re-imports what it needs.
pub(crate) fn clear_model_caches() {
    if let Ok(mut cache) = loaded_model_cache().lock() {
        cache.entries.clear();
        cache.clock = 0;
    }
    if let Ok(mut cache) = parsed_gltf_cache().lock() {
        cache.entries.clear();
        cache.clock = 0;
    }
}

#[derive(Default)]
#[allow(clippy::type_complexity)]
struct LoadedModelCache {
    entries: HashMap<(PathBuf, u128, u64, u64, usize), (LoadedModel, u64)>,
    clock: u64,
}

const CONVERTED_MODEL_EXTENSIONS: [&str; 2] = ["fbx", "abc"];
const USD_EXTENSIONS: [&str; 4] = ["usd", "usda", "usdc", "usdz"];

const BLENDER_IMPORT_SCRIPT: &str = r#"import os
import sys
import bpy

args = sys.argv[sys.argv.index('--') + 1:]
mode, source, output = args[0], args[1], args[2]
bpy.ops.wm.read_factory_settings(use_empty=True)
if mode == 'fbx':
    bpy.ops.import_scene.fbx(filepath=source)
elif mode == 'usd':
    try:
        bpy.ops.wm.usd_import(filepath=source)
    except AttributeError as exc:
        raise RuntimeError('this Blender build has no USD importer; export USDA/USDZ or GLB instead') from exc
elif mode == 'abc':
    try:
        bpy.ops.wm.alembic_import(filepath=source)
    except AttributeError as exc:
        raise RuntimeError('this Blender build has no Alembic importer; export GLB or install a Blender build with Alembic support') from exc
else:
    raise RuntimeError('unsupported converter mode: ' + mode)
os.makedirs(os.path.dirname(output), exist_ok=True)
bpy.ops.export_scene.gltf(
    filepath=output,
    export_format='GLB',
    export_animations=True,
    export_skins=True,
    export_morph=True,
    export_materials='EXPORT',
    export_texcoords=True,
    export_normals=True,
    export_tangents=True,
    export_yup=True,
    export_apply=False,
)
print('OR_CONVERTED', output)
"#;

fn fnv1a_hash(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn wrapper_log_tail(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let trimmed = text.trim();
    if trimmed.chars().count() <= 600 {
        return trimmed.to_owned();
    }
    trimmed
        .chars()
        .rev()
        .take(600)
        .collect::<String>()
        .chars()
        .rev()
        .collect()
}

fn convert_model_with_blender(path: &Path) -> Result<PathBuf, String> {
    let extension = file_extension(path);
    let mode = match extension.as_str() {
        "fbx" => "fbx",
        "usd" | "usda" | "usdc" | "usdz" => "usd",
        "abc" => "abc",
        _ => return Err(format!("unsupported converter extension '.{extension}'")),
    };
    let metadata = std::fs::metadata(path)
        .map_err(|error| format!("cannot read model {}: {error}", path.display()))?;
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let key = format!(
        "{}:{}:{}:blender-v2",
        canonical.display(),
        modified,
        metadata.len()
    );
    let cache_dir = std::env::temp_dir().join("or-scene3d-converter-cache");
    std::fs::create_dir_all(&cache_dir).map_err(|error| {
        format!(
            "cannot create the 3D conversion cache {}: {error}",
            cache_dir.display()
        )
    })?;
    let hash = fnv1a_hash(key.as_bytes());
    let output = cache_dir.join(format!("{hash:016x}.glb"));
    if output
        .metadata()
        .map(|meta| meta.len() > 0)
        .unwrap_or(false)
    {
        return Ok(output);
    }
    let script_hash = fnv1a_hash(BLENDER_IMPORT_SCRIPT.as_bytes());
    let script = cache_dir.join(format!("or_import_to_gltf_{script_hash:016x}.py"));
    if !script.is_file() {
        let temporary_script = cache_dir.join(format!(
            "or_import_to_gltf_{script_hash:016x}-{}.tmp",
            std::process::id()
        ));
        std::fs::write(&temporary_script, BLENDER_IMPORT_SCRIPT)
            .map_err(|error| format!("cannot write the Blender helper script: {error}"))?;
        let _ = std::fs::rename(temporary_script, &script);
    }
    let temp_output = cache_dir.join(format!("{hash:016x}-{}.glb", std::process::id()));
    let log_path = cache_dir.join(format!("{hash:016x}-{}.log", std::process::id()));
    let log_file = std::fs::File::create(&log_path)
        .map_err(|error| format!("cannot create the Blender log file: {error}"))?;
    let log_for_stderr = log_file
        .try_clone()
        .map_err(|error| format!("cannot share the Blender log file: {error}"))?;
    let blender = std::env::var("OR_BLENDER")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "blender".to_owned());
    let mut command = Command::new(&blender);
    command
        .arg("--background")
        .arg("--factory-startup")
        .arg("--disable-autoexec")
        .arg("--python")
        .arg(&script)
        .arg("--")
        .arg(mode)
        .arg(path)
        .arg(&temp_output)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(log_for_stderr));
    let mut child = command.spawn().map_err(|error| {
        format!(
            "cannot import .{extension}: the optional Blender converter could not be started \
             ({error}). This build imports glb, gltf, obj, stl and ply natively; for fbx, \
             usd/usda/usdc/usdz and abc install Blender or set OR_BLENDER to its path"
        )
    })?;
    let started = Instant::now();
    let timeout = Duration::from_secs(180);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    let tail = wrapper_log_tail(&log_path);
                    let _ = std::fs::remove_file(&temp_output);
                    return Err(format!(
                        "Blender could not convert .{extension} model {}: {tail}",
                        path.display()
                    ));
                }
                break;
            }
            Ok(None) => {
                if started.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let tail = wrapper_log_tail(&log_path);
                    let _ = std::fs::remove_file(&temp_output);
                    return Err(format!(
                        "Blender conversion timed out after 180 s for .{extension} model {}: {tail}",
                        path.display()
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => {
                let _ = child.kill();
                return Err(format!("Blender conversion failed: {error}"));
            }
        }
    }
    let converted_size = std::fs::metadata(&temp_output)
        .map_err(|_| {
            format!(
                "Blender finished without writing a glTF for {}: {}",
                path.display(),
                wrapper_log_tail(&log_path)
            )
        })?
        .len();
    if converted_size == 0 {
        let _ = std::fs::remove_file(&temp_output);
        return Err(format!(
            "Blender wrote an empty glTF for {}: {}",
            path.display(),
            wrapper_log_tail(&log_path)
        ));
    }
    if output.is_file() {
        let _ = std::fs::remove_file(&output);
    }
    if std::fs::rename(&temp_output, &output).is_err() {
        let bytes = std::fs::read(&temp_output)
            .map_err(|error| format!("cannot read the converted model: {error}"))?;
        std::fs::write(&output, bytes)
            .map_err(|error| format!("cannot store the converted model: {error}"))?;
        let _ = std::fs::remove_file(&temp_output);
    }
    let _ = std::fs::remove_file(&log_path);
    Ok(output)
}

fn load_model_uncached(
    path: &Path,
    time_ms: f64,
    scene_index: Option<usize>,
) -> Result<LoadedModel, String> {
    let extension = file_extension(path);
    match extension.as_str() {
        "glb" | "gltf" => load_gltf(path, time_ms, scene_index),
        "obj" => load_obj(path),
        "stl" => load_stl(path),
        "ply" => load_ply(path),
        "usd" | "usda" => crate::scene3d_usd::load_usd(path),
        "usdz" => crate::scene3d_usd::load_usdz(path),
        "usdc" => Err(
            "binary USDC USD files are not supported by the built-in importer; export USDA text, \
             a USDZ containing a USDA layer, or GLB"
                .to_owned(),
        ),
        extension if CONVERTED_MODEL_EXTENSIONS.contains(&extension) => {
            let converted = convert_model_with_blender(path)?;
            let mut loaded = load_gltf(&converted, time_ms, scene_index)?;
            loaded.warnings.insert(
                0,
                format!(
                    "model '{}' (.{extension}) was converted to glTF by the optional Blender \
                     converter; hierarchy, geometry, materials, textures, cameras, skins, morph \
                     targets and animations are limited to what Blender exports to glTF \
                     (procedural shading, constraints, simulations and non-glTF extensions are \
                     not preserved)",
                    path.display()
                ),
            );
            Ok(loaded)
        }
        extension => Err(format!(
            "unsupported 3D model extension '.{extension}'; this build imports glb, gltf, obj, \
             stl, ply natively and fbx, usd/usda/usdc/usdz, abc through the optional Blender \
             converter"
        )),
    }
}

fn file_extension(path: &Path) -> String {
    path.extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Whether the file declares glTF animations (so the mesh depends on time).
pub(crate) fn model_is_animated(path: &Path) -> bool {
    let extension = file_extension(path);
    if CONVERTED_MODEL_EXTENSIONS.contains(&extension.as_str()) {
        // Converted formats may contain animation; treat them as dynamic so
        // the scene mesh cache never freezes the first frame.
        return true;
    }
    if !matches!(extension.as_str(), "glb" | "gltf") {
        return false;
    }
    let modified = std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    type Cache = Mutex<HashMap<(PathBuf, u128, u64), (bool, u64)>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    static CLOCK: OnceLock<Mutex<u64>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (path.to_path_buf(), modified, len);
    if let Ok(mut map) = cache.lock() {
        let clock = CLOCK
            .get_or_init(|| Mutex::new(0))
            .lock()
            .map(|mut value| {
                *value = value.wrapping_add(1);
                *value
            })
            .unwrap_or(0);
        if let Some((found, last_used)) = map.get_mut(&key) {
            *last_used = clock;
            return *found;
        }
    }
    let bytes = std::fs::read(path).unwrap_or_default();
    let json = gltf_json_bytes(&bytes).unwrap_or(&bytes);
    let animated = serde_json::from_slice::<serde_json::Value>(json)
        .ok()
        .and_then(|root| {
            root.get("animations")
                .and_then(|value| value.as_array())
                .map(|animations| !animations.is_empty())
        })
        .unwrap_or(false);
    if let Ok(mut map) = cache.lock() {
        let clock = CLOCK
            .get_or_init(|| Mutex::new(0))
            .lock()
            .map(|mut value| {
                *value = value.wrapping_add(1);
                *value
            })
            .unwrap_or(0);
        map.insert(key.clone(), (animated, clock));
        while map.len() > 128 {
            let Some(oldest) = map
                .iter()
                .filter(|(entry_key, _)| **entry_key != key)
                .min_by_key(|(_, (_, last_used))| *last_used)
                .map(|(entry_key, _)| entry_key.clone())
            else {
                break;
            };
            map.remove(&oldest);
        }
    }
    animated
}

/// Decode a PNG/JPEG texture referenced by an authored scene material.
pub(crate) fn load_texture_from_path(path: &Path) -> Result<Arc<CpuTexture>, String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("texture {} could not be read: {error}", path.display()))?;
    let decoded = image::load_from_memory(&bytes)
        .map_err(|error| format!("texture {} could not be decoded: {error}", path.display()))?;
    let rgba = decoded.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(Arc::new(CpuTexture {
        width,
        height,
        pixels: rgba.into_raw(),
    }))
}

// ---------------------------------------------------------------------------
// glTF / GLB
// ---------------------------------------------------------------------------

#[derive(Clone, Default)]
struct NodePose {
    translation: Option<[f32; 3]>,
    rotation: Option<[f32; 4]>,
    scale: Option<[f32; 3]>,
    weights: Option<Vec<f32>>,
}

#[derive(Clone, Copy)]
struct MaterialInfo {
    base_color: [f32; 3],
    alpha: f32,
    metallic: f32,
    roughness: f32,
    emissive: [f32; 3],
    emissive_strength: f32,
    alpha_mode: BlendMode3d,
    alpha_cutoff: f32,
    double_sided: bool,
    unlit: bool,
    normal_scale: f32,
}

impl Default for MaterialInfo {
    fn default() -> Self {
        Self {
            base_color: [1.0; 3],
            alpha: 1.0,
            metallic: 1.0,
            roughness: 1.0,
            emissive: [0.0; 3],
            emissive_strength: 1.0,
            alpha_mode: BlendMode3d::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            unlit: false,
            normal_scale: 1.0,
        }
    }
}

struct GltfCtx<'a> {
    base_dir: &'a Path,
    buffers: Arc<Vec<Vec<u8>>>,
    accessors: Arc<Vec<serde_json::Value>>,
    views: Arc<Vec<serde_json::Value>>,
    meshes: Arc<Vec<serde_json::Value>>,
    materials: Arc<Vec<serde_json::Value>>,
    textures: Arc<Vec<serde_json::Value>>,
    images: Arc<Vec<serde_json::Value>>,
    nodes: Arc<Vec<serde_json::Value>>,
    skins: Arc<Vec<serde_json::Value>>,
    time_s: f64,
    poses: HashMap<usize, NodePose>,
    node_globals: HashMap<usize, Mat4>,
    node_morph_counts: Vec<usize>,
    has_animation: bool,
    warnings: Vec<String>,
    texture_cache: HashMap<usize, Option<Arc<CpuTexture>>>,
}

fn diag(msg: impl Into<String>) -> String {
    msg.into()
}

struct ParsedGltf {
    root: Arc<serde_json::Value>,
    buffers: Arc<Vec<Vec<u8>>>,
    accessors: Arc<Vec<serde_json::Value>>,
    views: Arc<Vec<serde_json::Value>>,
    meshes: Arc<Vec<serde_json::Value>>,
    materials: Arc<Vec<serde_json::Value>>,
    textures: Arc<Vec<serde_json::Value>>,
    images: Arc<Vec<serde_json::Value>>,
    nodes: Arc<Vec<serde_json::Value>>,
    skins: Arc<Vec<serde_json::Value>>,
    base_dir: PathBuf,
    warnings: Vec<String>,
    texture_cache: Mutex<HashMap<usize, Option<Arc<CpuTexture>>>>,
}

#[derive(Default)]
struct ParsedGltfCache {
    entries: HashMap<(PathBuf, u128, u64), (Arc<ParsedGltf>, u64)>,
    clock: u64,
}

const PARSED_GLTF_CACHE_ENTRIES: usize = 8;
/// Test-only per-path parse counter: the global cache is shared by every test
/// in a parallel crate run, so a single global counter cannot say whether *this*
/// fixture was parsed once per frame or re-parsed because another lane evicted
/// it from the eight-entry cache.
#[cfg(test)]
fn gltf_static_parse_counter(
    path: &Path,
) -> &'static std::sync::Mutex<std::collections::HashMap<PathBuf, u64>> {
    static COUNTS: OnceLock<std::sync::Mutex<std::collections::HashMap<PathBuf, u64>>> =
        OnceLock::new();
    COUNTS.get_or_init(|| {
        let mut map = std::collections::HashMap::new();
        map.insert(path.to_path_buf(), 0);
        std::sync::Mutex::new(map)
    })
}

#[cfg(test)]
fn count_gltf_static_parse(path: &Path) {
    if let Ok(mut counts) = gltf_static_parse_counter(path).lock() {
        *counts.entry(path.to_path_buf()).or_insert(0) += 1;
    }
}

#[cfg(test)]
fn gltf_static_parse_count(path: &Path) -> u64 {
    gltf_static_parse_counter(path)
        .lock()
        .ok()
        .and_then(|counts| counts.get(path).copied())
        .unwrap_or(0)
}

fn parsed_gltf_cache() -> &'static Mutex<ParsedGltfCache> {
    static CACHE: OnceLock<Mutex<ParsedGltfCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(ParsedGltfCache::default()))
}

fn parse_gltf_static(path: &Path) -> Result<Arc<ParsedGltf>, String> {
    let metadata = std::fs::metadata(path)
        .map_err(|e| format!("cannot read model {}: {e}", path.display()))?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let key = (path.to_path_buf(), modified, metadata.len());
    if let Ok(mut cache) = parsed_gltf_cache().lock() {
        cache.clock = cache.clock.wrapping_add(1);
        let clock = cache.clock;
        if let Some((parsed, last_used)) = cache.entries.get_mut(&key) {
            *last_used = clock;
            crate::trace::count("gltf_static_parse_cache_hit", 1);
            return Ok(Arc::clone(parsed));
        }
    }
    let bytes =
        std::fs::read(path).map_err(|e| format!("cannot read model {}: {e}", path.display()))?;
    let (json_bytes, bin_chunk) = gltf_parts(&bytes)?;
    let root: serde_json::Value =
        serde_json::from_slice(json_bytes).map_err(|e| format!("bad glTF JSON: {e}"))?;
    let base_dir = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let mut warnings = Vec::new();
    let buffers_json = array_of(&root, "buffers");
    let mut buffers = Vec::with_capacity(buffers_json.len());
    for buffer in &buffers_json {
        let uri = buffer.get("uri").and_then(|v| v.as_str()).unwrap_or("");
        let data = if uri.is_empty() {
            bin_chunk
                .ok_or_else(|| "GLB has no BIN chunk".to_owned())?
                .to_vec()
        } else if let Some(rest) = uri.strip_prefix("data:") {
            let payload = rest.split_once(',').map(|(_, p)| p).unwrap_or("");
            decode_base64(payload).map_err(|e| format!("bad embedded buffer: {e}"))?
        } else {
            match resolve_external(&base_dir, uri) {
                Ok(file) => std::fs::read(&file)
                    .map_err(|e| format!("cannot read glTF buffer {uri}: {e}"))?,
                Err(error) => {
                    warnings.push(diag(format!("glTF buffer '{uri}': {error}")));
                    Vec::new()
                }
            }
        };
        buffers.push(data);
    }
    let extensions_used = string_array(&root, "extensionsUsed");
    let extensions_required = string_array(&root, "extensionsRequired");
    for extension in &extensions_used {
        if !supported_gltf_extension(extension) {
            warnings.push(diag(format!(
                "glTF extension '{extension}' is not supported and was approximated or ignored"
            )));
        }
        if extensions_required.contains(extension) && !supported_gltf_extension(extension) {
            warnings.push(diag(format!(
                "glTF requires extension '{extension}' which this importer cannot evaluate"
            )));
        }
    }
    let accessors = Arc::new(array_of(&root, "accessors"));
    let views = Arc::new(array_of(&root, "bufferViews"));
    let meshes = Arc::new(array_of(&root, "meshes"));
    let materials = Arc::new(array_of(&root, "materials"));
    let textures = Arc::new(array_of(&root, "textures"));
    let images = Arc::new(array_of(&root, "images"));
    let nodes = Arc::new(array_of(&root, "nodes"));
    let skins = Arc::new(array_of(&root, "skins"));
    let parsed = Arc::new(ParsedGltf {
        root: Arc::new(root),
        buffers: Arc::new(buffers),
        accessors,
        views,
        meshes,
        materials,
        textures,
        images,
        nodes,
        skins,
        base_dir,
        warnings,
        texture_cache: Mutex::new(HashMap::new()),
    });
    crate::trace::count("gltf_static_parse", 1);
    #[cfg(test)]
    count_gltf_static_parse(path);
    if let Ok(mut cache) = parsed_gltf_cache().lock() {
        cache.clock = cache.clock.wrapping_add(1);
        let clock = cache.clock;
        cache
            .entries
            .insert(key.clone(), (Arc::clone(&parsed), clock));
        while cache.entries.len() > PARSED_GLTF_CACHE_ENTRIES {
            let Some(oldest) = cache
                .entries
                .iter()
                .filter(|(entry_key, _)| **entry_key != key)
                .min_by_key(|(_, (_, last_used))| *last_used)
                .map(|(entry_key, _)| entry_key.clone())
            else {
                break;
            };
            cache.entries.remove(&oldest);
        }
    }
    Ok(parsed)
}

fn load_gltf(path: &Path, time_ms: f64, scene_index: Option<usize>) -> Result<LoadedModel, String> {
    let parsed = parse_gltf_static(path)?;
    let texture_cache = parsed
        .texture_cache
        .lock()
        .map(|cache| cache.clone())
        .unwrap_or_default();
    let mut ctx = GltfCtx {
        base_dir: &parsed.base_dir,
        buffers: Arc::clone(&parsed.buffers),
        accessors: Arc::clone(&parsed.accessors),
        views: Arc::clone(&parsed.views),
        meshes: Arc::clone(&parsed.meshes),
        materials: Arc::clone(&parsed.materials),
        textures: Arc::clone(&parsed.textures),
        images: Arc::clone(&parsed.images),
        nodes: Arc::clone(&parsed.nodes),
        skins: Arc::clone(&parsed.skins),
        time_s: time_ms / 1000.0,
        poses: HashMap::new(),
        node_globals: HashMap::new(),
        node_morph_counts: Vec::new(),
        has_animation: false,
        warnings: parsed.warnings.clone(),
        texture_cache,
    };
    ctx.compute_node_morph_counts();
    ctx.sample_animations(&parsed.root);
    ctx.compute_node_globals();
    let scenes = array_of(&parsed.root, "scenes");
    let mut roots: Vec<usize> = Vec::new();
    let chosen = scene_index.unwrap_or(0);
    if let Some(scene) = scenes.get(chosen) {
        roots = unsigned_array(scene, "nodes");
    } else if scene_index.is_some() {
        ctx.warnings.push(diag(format!(
            "glTF scene index {chosen} does not exist; using scene 0"
        )));
        if let Some(scene) = scenes.first() {
            roots = unsigned_array(scene, "nodes");
        }
    }
    if roots.is_empty() {
        roots = (0..ctx.nodes.len()).collect();
    }
    let mut out = Vec::new();
    for node_index in roots {
        ctx.visit_node(node_index, mat4_identity(), 0, &mut out);
    }
    if let Ok(mut cache) = parsed.texture_cache.lock() {
        for (index, texture) in ctx.texture_cache.drain() {
            cache.entry(index).or_insert(texture);
        }
    }
    Ok(LoadedModel {
        meshes: Arc::new(out),
        warnings: ctx.warnings,
        has_animation: ctx.has_animation,
    })
}

fn supported_gltf_extension(extension: &str) -> bool {
    matches!(
        extension,
        "KHR_materials_emissive_strength" | "KHR_materials_unlit" | "KHR_texture_transform"
    )
}

fn array_of(root: &serde_json::Value, key: &str) -> Vec<serde_json::Value> {
    root.get(key)
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default()
}

fn unsigned_array(root: &serde_json::Value, key: &str) -> Vec<usize> {
    root.get(key)
        .and_then(|value| value.as_array())
        .map(|array| {
            array
                .iter()
                .filter_map(|value| value.as_u64().map(|n| n as usize))
                .collect()
        })
        .unwrap_or_default()
}

fn string_array(root: &serde_json::Value, key: &str) -> Vec<String> {
    root.get(key)
        .and_then(|value| value.as_array())
        .map(|array| {
            array
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn gltf_json_bytes(bytes: &[u8]) -> Option<&[u8]> {
    if !bytes.starts_with(b"glTF") {
        return Some(bytes);
    }
    if bytes.len() < 20 {
        return None;
    }
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().ok()?) as usize;
    let end = 20usize.checked_add(json_len)?;
    bytes.get(20..end)
}

fn gltf_parts(bytes: &[u8]) -> Result<(&[u8], Option<&[u8]>), String> {
    if !bytes.starts_with(b"glTF") {
        return Ok((bytes, None));
    }
    if bytes.len() < 20 {
        return Err("truncated GLB".to_owned());
    }
    let mut offset = 12usize;
    let mut json = None;
    let mut bin = None;
    while offset + 8 <= bytes.len() {
        let length = u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        let kind = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap());
        let start = offset + 8;
        let end = start
            .checked_add(length)
            .filter(|end| *end <= bytes.len())
            .ok_or("bad GLB chunk length")?;
        let slice = &bytes[start..end];
        if kind == 0x4E4F_534A && json.is_none() {
            json = Some(slice);
        } else if kind == 0x004E_4942 && bin.is_none() {
            bin = Some(slice);
        }
        offset = end;
    }
    let json = json.ok_or("GLB has no JSON chunk")?;
    Ok((json, bin))
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in input.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return Err("bad base64 URI".to_owned()),
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Ok(out)
}

fn resolve_external(base_dir: &Path, uri: &str) -> Result<PathBuf, String> {
    if uri.is_empty() || uri.contains("://") || uri.starts_with('/') || uri.starts_with('\\') {
        return Err("not a local relative path".to_owned());
    }
    let base =
        std::fs::canonicalize(base_dir).map_err(|e| format!("model folder is unreadable: {e}"))?;
    let candidate = base_dir.join(uri);
    let resolved = std::fs::canonicalize(&candidate).map_err(|e| format!("missing file: {e}"))?;
    if !resolved.starts_with(&base) {
        return Err("path escapes the model folder".to_owned());
    }
    Ok(resolved)
}

impl GltfCtx<'_> {
    fn warn(&mut self, message: impl Into<String>) {
        let message = message.into();
        if !self.warnings.iter().any(|existing| existing == &message) {
            self.warnings.push(message);
        }
    }

    fn accessor_components(&self, index: usize) -> usize {
        self.accessors
            .get(index)
            .and_then(|acc| acc.get("type"))
            .and_then(|value| value.as_str())
            .map(|kind| match kind {
                "SCALAR" => 1,
                "VEC2" => 2,
                "VEC3" => 3,
                "VEC4" => 4,
                "MAT2" => 4,
                "MAT3" => 9,
                "MAT4" => 16,
                _ => 1,
            })
            .unwrap_or(1)
    }

    fn read_f32(&self, accessor_index: usize) -> Result<Vec<f32>, String> {
        let Some(acc) = self.accessors.get(accessor_index) else {
            return Err(format!("missing accessor {accessor_index}"));
        };
        let components = self.accessor_components(accessor_index);
        let count = acc.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        if count > MAX_ACCESSOR_COUNT {
            return Err(format!(
                "accessor {accessor_index} exceeds the vertex limit"
            ));
        }
        let component = acc
            .get("componentType")
            .and_then(|v| v.as_u64())
            .unwrap_or(5126);
        let normalized = acc
            .get("normalized")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let (component_size, kind) = component_kind(component)
            .ok_or_else(|| format!("unsupported accessor componentType {component}"))?;
        let mut out = vec![0.0f32; count * components];
        if let Some(view_index) = acc.get("bufferView").and_then(|v| v.as_u64()) {
            let Some(view) = self.views.get(view_index as usize) else {
                return Err("accessor points at a missing bufferView".to_owned());
            };
            let buffer_index = view.get("buffer").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let Some(buffer) = self.buffers.get(buffer_index) else {
                return Err("bufferView points at a missing buffer".to_owned());
            };
            let element_size = component_size * components;
            let stride = view
                .get("byteStride")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
                .filter(|v| *v >= element_size)
                .unwrap_or(element_size);
            let base = view.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize
                + acc.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            for i in 0..count {
                let element = base + i * stride;
                if element + element_size > buffer.len() {
                    break;
                }
                for c in 0..components {
                    let offset = element + c * component_size;
                    let raw = read_component(buffer, offset, kind);
                    out[i * components + c] = normalize_component(raw, component, normalized);
                }
            }
        }
        if let Some(sparse) = acc.get("sparse") {
            self.apply_sparse_f32(sparse, components, component, normalized, &mut out)?;
        }
        Ok(out)
    }

    fn apply_sparse_f32(
        &self,
        sparse: &serde_json::Value,
        components: usize,
        component: u64,
        normalized: bool,
        out: &mut [f32],
    ) -> Result<(), String> {
        let sparse_count = sparse.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let indices = sparse
            .get("indices")
            .ok_or_else(|| "sparse accessor has no indices".to_owned())?;
        let values = sparse
            .get("values")
            .ok_or_else(|| "sparse accessor has no values".to_owned())?;
        let index_view = indices
            .get("bufferView")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| "sparse indices have no bufferView".to_owned())?
            as usize;
        let value_view = values
            .get("bufferView")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| "sparse values have no bufferView".to_owned())?
            as usize;
        let index_component = indices
            .get("componentType")
            .and_then(|v| v.as_u64())
            .unwrap_or(5123);
        let index_size = match index_component {
            5121 => 1,
            5123 => 2,
            5125 => 4,
            other => return Err(format!("unsupported sparse index type {other}")),
        };
        let (value_size, value_kind) = component_kind(component)
            .ok_or_else(|| format!("unsupported sparse value type {component}"))?;
        let some_index_buffer = |view_index: usize| -> Result<(&serde_json::Value, &[u8]), String> {
            let view = self
                .views
                .get(view_index)
                .ok_or_else(|| "sparse bufferView is missing".to_owned())?;
            let buffer_index = view.get("buffer").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let buffer = self
                .buffers
                .get(buffer_index)
                .ok_or_else(|| "sparse buffer is missing".to_owned())?;
            Ok((view, buffer))
        };
        let (idx_view, idx_buf) = some_index_buffer(index_view)?;
        let (val_view, val_buf) = some_index_buffer(value_view)?;
        let idx_base = idx_view
            .get("byteOffset")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize
            + indices
                .get("byteOffset")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;
        let val_base = val_view
            .get("byteOffset")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize
            + values
                .get("byteOffset")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;
        for i in 0..sparse_count {
            let idx_offset = idx_base + i * index_size;
            if idx_offset + index_size > idx_buf.len() {
                break;
            }
            let target = match index_size {
                1 => u32::from(idx_buf[idx_offset]),
                2 => u32::from(u16::from_le_bytes([
                    idx_buf[idx_offset],
                    idx_buf[idx_offset + 1],
                ])),
                _ => u32::from_le_bytes([
                    idx_buf[idx_offset],
                    idx_buf[idx_offset + 1],
                    idx_buf[idx_offset + 2],
                    idx_buf[idx_offset + 3],
                ]),
            } as usize;
            if target >= out.len() / components {
                continue;
            }
            for c in 0..components {
                let offset = val_base + (i * components + c) * value_size;
                if offset + value_size > val_buf.len() {
                    break;
                }
                let raw = read_component(val_buf, offset, value_kind);
                out[target * components + c] = normalize_component(raw, component, normalized);
            }
        }
        Ok(())
    }

    /// Read any integer/float accessor as raw unsigned integers (indices,
    /// JOINTS_0). Supports sparse overrides.
    fn read_u32_accessor(&self, accessor_index: usize) -> Result<Vec<u32>, String> {
        let Some(acc) = self.accessors.get(accessor_index) else {
            return Err(format!("missing accessor {accessor_index}"));
        };
        let components = self.accessor_components(accessor_index);
        let count = acc.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        if count > MAX_ACCESSOR_COUNT * 3 {
            return Err("integer accessor exceeds the limit".to_owned());
        }
        let component = acc
            .get("componentType")
            .and_then(|v| v.as_u64())
            .unwrap_or(5123);
        let mut out = vec![0u32; count * components];
        if let Some(view_index) = acc.get("bufferView").and_then(|v| v.as_u64()) {
            let Some(view) = self.views.get(view_index as usize) else {
                return Err("integer accessor points at a missing bufferView".to_owned());
            };
            let buffer_index = view.get("buffer").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let Some(buffer) = self.buffers.get(buffer_index) else {
                return Err("integer buffer is missing".to_owned());
            };
            let size = match component {
                5121 => 1usize,
                5123 => 2,
                5125 => 4,
                other => return Err(format!("unsupported integer componentType {other}")),
            };
            let element_size = size * components;
            let stride = view
                .get("byteStride")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
                .filter(|v| *v >= element_size)
                .unwrap_or(element_size);
            let base = view.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize
                + acc.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            for i in 0..count {
                let element = base + i * stride;
                if element + element_size > buffer.len() {
                    break;
                }
                for c in 0..components {
                    let offset = element + c * size;
                    let value = match size {
                        1 => u32::from(buffer[offset]),
                        2 => u32::from(u16::from_le_bytes([buffer[offset], buffer[offset + 1]])),
                        _ => u32::from_le_bytes([
                            buffer[offset],
                            buffer[offset + 1],
                            buffer[offset + 2],
                            buffer[offset + 3],
                        ]),
                    };
                    out[i * components + c] = value;
                }
            }
        }
        if let Some(sparse) = acc.get("sparse")
            && let Some(sparse_count) = sparse.get("count").and_then(|v| v.as_u64())
            && let (Some(indices), Some(values)) = (sparse.get("indices"), sparse.get("values"))
            && let (Some(index_view), Some(value_view)) = (
                indices.get("bufferView").and_then(|v| v.as_u64()),
                values.get("bufferView").and_then(|v| v.as_u64()),
            )
        {
            let index_component = indices
                .get("componentType")
                .and_then(|v| v.as_u64())
                .unwrap_or(5123);
            let index_size = match index_component {
                5121 => 1usize,
                5123 => 2,
                5125 => 4,
                _ => 4,
            };
            let value_size = match component {
                5121 => 1usize,
                5123 => 2,
                5125 => 4,
                _ => 4,
            };
            let read_view = |view_index: u64| -> Option<(&serde_json::Value, &[u8])> {
                let view = self.views.get(view_index as usize)?;
                let buffer_index =
                    view.get("buffer").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                let buffer = self.buffers.get(buffer_index)?;
                Some((view, buffer))
            };
            if let (Some((idx_view, idx_buf)), Some((val_view, val_buf))) =
                (read_view(index_view), read_view(value_view))
            {
                let idx_base = idx_view
                    .get("byteOffset")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as usize
                    + indices
                        .get("byteOffset")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0) as usize;
                let val_base = val_view
                    .get("byteOffset")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as usize
                    + values
                        .get("byteOffset")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0) as usize;
                for i in 0..sparse_count as usize {
                    let idx_offset = idx_base + i * index_size;
                    if idx_offset + index_size > idx_buf.len() {
                        break;
                    }
                    let target = match index_size {
                        1 => u32::from(idx_buf[idx_offset]),
                        2 => u32::from(u16::from_le_bytes([
                            idx_buf[idx_offset],
                            idx_buf[idx_offset + 1],
                        ])),
                        _ => u32::from_le_bytes([
                            idx_buf[idx_offset],
                            idx_buf[idx_offset + 1],
                            idx_buf[idx_offset + 2],
                            idx_buf[idx_offset + 3],
                        ]),
                    } as usize;
                    if target >= out.len() / components.max(1) {
                        continue;
                    }
                    for c in 0..components {
                        let offset = val_base + (i * components + c) * value_size;
                        if offset + value_size > val_buf.len() {
                            break;
                        }
                        let value = match value_size {
                            1 => u32::from(val_buf[offset]),
                            2 => u32::from(u16::from_le_bytes([
                                val_buf[offset],
                                val_buf[offset + 1],
                            ])),
                            _ => u32::from_le_bytes([
                                val_buf[offset],
                                val_buf[offset + 1],
                                val_buf[offset + 2],
                                val_buf[offset + 3],
                            ]),
                        };
                        out[target * components + c] = value;
                    }
                }
            }
        }
        Ok(out)
    }

    fn read_indices(&self, accessor_index: usize) -> Result<Vec<u32>, String> {
        self.read_u32_accessor(accessor_index)
    }

    fn sample_animations(&mut self, root: &serde_json::Value) {
        let animations = array_of(root, "animations");
        if animations.is_empty() {
            return;
        }
        self.has_animation = true;
        for animation in animations {
            let samplers = array_of(&animation, "samplers");
            let channels = array_of(&animation, "channels");
            for channel in channels {
                let Some(target) = channel.get("target") else {
                    continue;
                };
                let Some(node) = target.get("node").and_then(|v| v.as_u64()) else {
                    continue;
                };
                let Some(path_name) = target.get("path").and_then(|v| v.as_str()) else {
                    continue;
                };
                if !matches!(path_name, "translation" | "rotation" | "scale" | "weights") {
                    continue;
                }
                let Some(sampler_index) = channel.get("sampler").and_then(|v| v.as_u64()) else {
                    continue;
                };
                let Some(sampler) = samplers.get(sampler_index as usize) else {
                    continue;
                };
                let input = sampler
                    .get("input")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as usize);
                let output = sampler
                    .get("output")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as usize);
                let (Some(input), Some(output)) = (input, output) else {
                    continue;
                };
                let interpolation = sampler
                    .get("interpolation")
                    .and_then(|v| v.as_str())
                    .unwrap_or("LINEAR");
                let Ok(times) = self.read_f32(input) else {
                    continue;
                };
                let Ok(values) = self.read_f32(output) else {
                    continue;
                };
                let components = match path_name {
                    "rotation" => 4,
                    "weights" => self
                        .node_morph_counts
                        .get(node as usize)
                        .copied()
                        .unwrap_or(0),
                    _ => 3,
                };
                if components == 0 {
                    continue;
                }
                if let Some(sampled) = sample_channel(
                    &times,
                    &values,
                    components,
                    interpolation,
                    self.time_s as f32,
                    path_name == "rotation",
                ) {
                    let pose = self.poses.entry(node as usize).or_default();
                    match path_name {
                        "translation" => {
                            pose.translation = Some([sampled[0], sampled[1], sampled[2]]);
                        }
                        "scale" => {
                            pose.scale = Some([sampled[0], sampled[1], sampled[2]]);
                        }
                        "rotation" => {
                            pose.rotation = Some([sampled[0], sampled[1], sampled[2], sampled[3]]);
                        }
                        "weights" => {
                            pose.weights = Some(sampled);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    fn compute_node_morph_counts(&mut self) {
        let counts: Vec<usize> = self
            .nodes
            .iter()
            .map(|node| {
                let Some(mesh_index) = node.get("mesh").and_then(|v| v.as_u64()) else {
                    return 0;
                };
                let Some(mesh) = self.meshes.get(mesh_index as usize) else {
                    return 0;
                };
                mesh.get("primitives")
                    .and_then(|v| v.as_array())
                    .map(|primitives| {
                        primitives
                            .iter()
                            .map(|primitive| {
                                primitive
                                    .get("targets")
                                    .and_then(|v| v.as_array())
                                    .map_or(0, Vec::len)
                            })
                            .max()
                            .unwrap_or(0)
                    })
                    .unwrap_or(0)
            })
            .collect();
        self.node_morph_counts = counts;
    }

    fn compute_node_globals(&mut self) {
        fn walk(
            ctx: &GltfCtx<'_>,
            node_index: usize,
            parent: Mat4,
            depth: usize,
            globals: &mut HashMap<usize, Mat4>,
            visiting: &mut HashSet<usize>,
        ) {
            if depth > 64 || !visiting.insert(node_index) {
                return;
            }
            let Some(node) = ctx.nodes.get(node_index) else {
                return;
            };
            let local = ctx.node_local(node, node_index);
            let world = mat4_mul(parent, local);
            globals.insert(node_index, world);
            for child in unsigned_array(node, "children") {
                walk(ctx, child, world, depth + 1, globals, visiting);
            }
            visiting.remove(&node_index);
        }
        let mut child_set = HashSet::new();
        for node in self.nodes.iter() {
            for child in unsigned_array(node, "children") {
                child_set.insert(child);
            }
        }
        let mut globals = HashMap::new();
        let mut visiting = HashSet::new();
        for index in 0..self.nodes.len() {
            if child_set.contains(&index) {
                continue;
            }
            walk(self, index, mat4_identity(), 0, &mut globals, &mut visiting);
        }
        for index in 0..self.nodes.len() {
            if !globals.contains_key(&index) {
                visiting.clear();
                walk(self, index, mat4_identity(), 0, &mut globals, &mut visiting);
            }
        }
        self.node_globals = globals;
    }

    fn node_local(&self, node: &serde_json::Value, node_index: usize) -> Mat4 {
        if let Some(matrix) = node.get("matrix").and_then(|v| v.as_array())
            && matrix.len() == 16
        {
            let mut out = [[0.0f32; 4]; 4];
            for col in 0..4 {
                for row in 0..4 {
                    out[col][row] = matrix[col * 4 + row].as_f64().unwrap_or(0.0) as f32;
                }
            }
            return out;
        }
        let pose = self.poses.get(&node_index);
        let translation = pose
            .and_then(|p| p.translation)
            .or_else(|| vec3_field(node, "translation"))
            .unwrap_or([0.0; 3]);
        let rotation = pose
            .and_then(|p| p.rotation)
            .or_else(|| quat_field(node, "rotation"))
            .unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let scale = pose
            .and_then(|p| p.scale)
            .or_else(|| vec3_field(node, "scale"))
            .unwrap_or([1.0; 3]);
        mat4_from_trs(translation, rotation, scale)
    }

    fn texture(&mut self, texture_index: usize) -> Option<Arc<CpuTexture>> {
        if let Some(cached) = self.texture_cache.get(&texture_index) {
            return cached.clone();
        }
        let loaded = self.load_texture_uncached(texture_index);
        self.texture_cache.insert(texture_index, loaded.clone());
        loaded
    }

    fn load_texture_uncached(&mut self, texture_index: usize) -> Option<Arc<CpuTexture>> {
        let Some(texture) = self.textures.get(texture_index).cloned() else {
            self.warn(format!("glTF texture {texture_index} is missing"));
            return None;
        };
        let source = texture
            .get("source")
            .and_then(|v| v.as_u64())
            .map(|v| v as usize);
        let Some(source) = source else {
            self.warn(format!(
                "glTF texture {texture_index} has no core image source (an unsupported texture extension is in use)"
            ));
            return None;
        };
        let Some(image) = self.images.get(source).cloned() else {
            self.warn(format!("glTF image {source} is missing"));
            return None;
        };
        let bytes = if let Some(uri) = image.get("uri").and_then(|v| v.as_str()) {
            if let Some(rest) = uri.strip_prefix("data:") {
                let payload = rest.split_once(',').map(|(_, p)| p).unwrap_or("");
                decode_base64(payload).ok()?
            } else {
                match resolve_external(self.base_dir, uri) {
                    Ok(file) => match std::fs::read(&file) {
                        Ok(bytes) => bytes,
                        Err(error) => {
                            self.warn(format!("glTF image '{uri}' could not be read: {error}"));
                            return None;
                        }
                    },
                    Err(error) => {
                        self.warn(format!("glTF image '{uri}': {error}"));
                        return None;
                    }
                }
            }
        } else if let Some(view_index) = image.get("bufferView").and_then(|v| v.as_u64()) {
            let Some(view) = self.views.get(view_index as usize) else {
                self.warn(format!(
                    "glTF image {source} points at a missing bufferView"
                ));
                return None;
            };
            let buffer_index = view.get("buffer").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let Some(buffer) = self.buffers.get(buffer_index) else {
                self.warn(format!("glTF image {source} buffer is missing"));
                return None;
            };
            let offset = view.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let length = view.get("byteLength").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let Some(end) = offset
                .checked_add(length)
                .filter(|end| *end <= buffer.len())
            else {
                self.warn(format!("glTF image {source} bytes are out of range"));
                return None;
            };
            buffer[offset..end].to_vec()
        } else {
            self.warn(format!("glTF image {source} has no uri or bufferView"));
            return None;
        };
        match image::load_from_memory(&bytes) {
            Ok(decoded) => {
                let rgba = decoded.to_rgba8();
                let (width, height) = rgba.dimensions();
                Some(Arc::new(CpuTexture {
                    width,
                    height,
                    pixels: rgba.into_raw(),
                }))
            }
            Err(error) => {
                self.warn(format!(
                    "glTF image {source} could not be decoded ({error}); \
                     this build decodes PNG and JPEG"
                ));
                None
            }
        }
    }

    fn load_texture_slot(
        &mut self,
        info: Option<&serde_json::Value>,
    ) -> (Option<Arc<CpuTexture>>, TextureSlotInfo) {
        let Some(info) = info else {
            return (None, TextureSlotInfo::default());
        };
        let mut slot = TextureSlotInfo::default();
        if let Some(coord) = info.get("texCoord").and_then(|v| v.as_u64()) {
            if coord <= 1 {
                slot.uv_set = coord as u8;
            } else {
                self.warn(format!(
                    "glTF texture uses TEXCOORD_{coord}; only two UV sets are supported, using UV0"
                ));
            }
        }
        if let Some(transform) = info
            .get("extensions")
            .and_then(|e| e.get("KHR_texture_transform"))
        {
            if let Some(offset) = transform.get("offset").and_then(|v| v.as_array())
                && offset.len() >= 2
            {
                slot.offset = [
                    offset[0].as_f64().unwrap_or(0.0) as f32,
                    offset[1].as_f64().unwrap_or(0.0) as f32,
                ];
            }
            if let Some(scale) = transform.get("scale").and_then(|v| v.as_array())
                && scale.len() >= 2
            {
                slot.scale = [
                    scale[0].as_f64().unwrap_or(1.0) as f32,
                    scale[1].as_f64().unwrap_or(1.0) as f32,
                ];
            }
            if let Some(rotation) = transform.get("rotation").and_then(|v| v.as_f64()) {
                slot.rotation = rotation as f32;
            }
            if let Some(coord) = transform.get("texCoord").and_then(|v| v.as_u64())
                && coord <= 1
            {
                slot.uv_set = coord as u8;
            }
        }
        let texture = info
            .get("index")
            .and_then(|v| v.as_u64())
            .and_then(|index| self.texture(index as usize));
        (texture, slot)
    }

    fn material_info(&mut self, material_index: Option<usize>) -> MaterialInfo {
        let Some(material) = material_index.and_then(|index| self.materials.get(index).cloned())
        else {
            return MaterialInfo::default();
        };
        let pbr = material.get("pbrMetallicRoughness");
        let base_factor = pbr
            .and_then(|p| p.get("baseColorFactor"))
            .and_then(|v| v.as_array())
            .map(|array| {
                [
                    array.first().and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                    array.get(1).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                    array.get(2).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                    array.get(3).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                ]
            })
            .unwrap_or([1.0, 1.0, 1.0, 1.0]);
        let metallic = pbr
            .and_then(|p| p.get("metallicFactor"))
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0) as f32;
        let roughness = pbr
            .and_then(|p| p.get("roughnessFactor"))
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0) as f32;
        let emissive = material
            .get("emissiveFactor")
            .and_then(|v| v.as_array())
            .map(|array| {
                [
                    array.first().and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                    array.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                    array.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                ]
            })
            .unwrap_or([0.0; 3]);
        let emissive_strength = material
            .get("extensions")
            .and_then(|e| e.get("KHR_materials_emissive_strength"))
            .and_then(|e| e.get("emissiveStrength"))
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0) as f32;
        let unlit = material
            .get("extensions")
            .and_then(|e| e.get("KHR_materials_unlit"))
            .is_some();
        let alpha_mode = match material
            .get("alphaMode")
            .and_then(|v| v.as_str())
            .unwrap_or("OPAQUE")
        {
            "MASK" => BlendMode3d::Mask,
            "BLEND" => BlendMode3d::Blend,
            _ => BlendMode3d::Opaque,
        };
        let alpha_cutoff = material
            .get("alphaCutoff")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.5) as f32;
        let double_sided = material
            .get("doubleSided")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let normal_scale = material
            .get("normalTexture")
            .and_then(|t| t.get("scale"))
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0) as f32;
        MaterialInfo {
            base_color: [base_factor[0], base_factor[1], base_factor[2]],
            alpha: base_factor[3],
            metallic,
            roughness,
            emissive,
            emissive_strength,
            alpha_mode,
            alpha_cutoff,
            double_sided,
            unlit,
            normal_scale,
        }
    }

    fn visit_node(
        &mut self,
        node_index: usize,
        parent: Mat4,
        depth: usize,
        out: &mut Vec<CpuMesh>,
    ) {
        if depth > 64 {
            self.warn("glTF node hierarchy is deeper than 64 levels; deeper children were skipped");
            return;
        }
        let Some(node) = self.nodes.get(node_index).cloned() else {
            return;
        };
        let local = self.node_local(&node, node_index);
        let world = mat4_mul(parent, local);
        let skin_index = node
            .get("skin")
            .and_then(|v| v.as_u64())
            .map(|v| v as usize);
        let node_weights = self
            .poses
            .get(&node_index)
            .and_then(|pose| pose.weights.clone())
            .or_else(|| {
                node.get("weights")
                    .and_then(|v| v.as_array())
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(|v| v.as_f64().map(|f| f as f32))
                            .collect()
                    })
            });
        if let Some(mesh_index) = node.get("mesh").and_then(|v| v.as_u64())
            && let Some(mesh) = self.meshes.get(mesh_index as usize).cloned()
        {
            let mesh_weights = mesh
                .get("weights")
                .and_then(|v| v.as_array())
                .map(|values| {
                    values
                        .iter()
                        .filter_map(|v| v.as_f64().map(|f| f as f32))
                        .collect::<Vec<f32>>()
                });
            let weights = node_weights.or(mesh_weights);
            let primitives = array_of(&mesh, "primitives");
            for primitive in primitives {
                self.build_primitive(
                    &primitive,
                    world,
                    mesh_index as usize,
                    skin_index,
                    weights.clone(),
                    out,
                );
            }
        }
        for child in unsigned_array(&node, "children") {
            self.visit_node(child, world, depth + 1, out);
        }
    }

    fn build_primitive(
        &mut self,
        primitive: &serde_json::Value,
        world: Mat4,
        mesh_index: usize,
        skin_index: Option<usize>,
        node_weights: Option<Vec<f32>>,
        out: &mut Vec<CpuMesh>,
    ) {
        if primitive
            .get("extensions")
            .and_then(|e| e.get("KHR_draco_mesh_compression"))
            .is_some()
        {
            self.warn(format!(
                "glTF mesh {mesh_index} uses Draco compression, which is not supported; primitive skipped"
            ));
            return;
        }
        let attrs = primitive.get("attributes");
        let Some(position_accessor) = attrs
            .and_then(|a| a.get("POSITION"))
            .and_then(|v| v.as_u64())
            .map(|v| v as usize)
        else {
            self.warn(format!(
                "glTF mesh {mesh_index} primitive has no POSITION attribute; skipped"
            ));
            return;
        };
        let Ok(positions_flat) = self.read_f32(position_accessor) else {
            self.warn(format!(
                "glTF mesh {mesh_index} POSITION accessor failed; skipped"
            ));
            return;
        };
        let mut positions: Vec<[f32; 3]> = positions_flat
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| [c[0], c[1], c[2]])
            .collect();
        if positions.is_empty() {
            return;
        }
        let mut normals = attrs
            .and_then(|a| a.get("NORMAL"))
            .and_then(|v| v.as_u64())
            .and_then(|v| self.read_f32(v as usize).ok())
            .map(|flat| {
                flat.as_chunks::<3>()
                    .0
                    .iter()
                    .map(|c| [c[0], c[1], c[2]])
                    .collect::<Vec<_>>()
            })
            .filter(|list| list.len() == positions.len());
        if attrs.and_then(|a| a.get("NORMAL")).is_some() && normals.is_none() {
            self.warn(format!(
                "glTF mesh {mesh_index} NORMAL data is inconsistent; smooth normals were computed"
            ));
        }
        let uvs = attrs
            .and_then(|a| a.get("TEXCOORD_0"))
            .and_then(|v| v.as_u64())
            .and_then(|v| self.read_f32(v as usize).ok())
            .map(|flat| {
                flat.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| [c[0], c[1]])
                    .collect::<Vec<_>>()
            })
            .filter(|list| list.len() == positions.len());
        let uvs2 = attrs
            .and_then(|a| a.get("TEXCOORD_1"))
            .and_then(|v| v.as_u64())
            .and_then(|v| self.read_f32(v as usize).ok())
            .map(|flat| {
                flat.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| [c[0], c[1]])
                    .collect::<Vec<_>>()
            })
            .filter(|list| list.len() == positions.len());
        let mut tangents = attrs
            .and_then(|a| a.get("TANGENT"))
            .and_then(|v| v.as_u64())
            .and_then(|v| self.read_f32(v as usize).ok())
            .map(|flat| {
                flat.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| [c[0], c[1], c[2], c[3]])
                    .collect::<Vec<_>>()
            })
            .filter(|list| list.len() == positions.len());
        if attrs.and_then(|a| a.get("TANGENT")).is_some() && tangents.is_none() {
            self.warn(format!(
                "glTF mesh {mesh_index} TANGENT data is inconsistent; tangents were generated"
            ));
        }
        let colors = attrs
            .and_then(|a| a.get("COLOR_0"))
            .and_then(|v| v.as_u64())
            .and_then(|index| {
                let components = self.accessor_components(index as usize);
                let flat = self.read_f32(index as usize).ok()?;
                let list: Vec<[f32; 4]> = if components == 4 {
                    flat.as_chunks::<4>()
                        .0
                        .iter()
                        .map(|c| [c[0], c[1], c[2], c[3]])
                        .collect()
                } else {
                    flat.as_chunks::<3>()
                        .0
                        .iter()
                        .map(|c| [c[0], c[1], c[2], 1.0])
                        .collect()
                };
                (list.len() == positions.len()).then_some(list)
            });

        // Morph targets: apply weighted position/normal/tangent deltas.
        let targets = primitive
            .get("targets")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        if !targets.is_empty() {
            let weights = node_weights.clone().unwrap_or_default();
            for (target_index, target) in targets.iter().enumerate() {
                let weight = weights.get(target_index).copied().unwrap_or(0.0);
                if weight == 0.0 {
                    continue;
                }
                if let Some(accessor) = target.get("POSITION").and_then(|v| v.as_u64())
                    && let Ok(flat) = self.read_f32(accessor as usize)
                    && flat.len() == positions.len() * 3
                {
                    for (i, position) in positions.iter_mut().enumerate() {
                        for c in 0..3 {
                            position[c] += flat[i * 3 + c] * weight;
                        }
                    }
                }
                if let Some(accessor) = target.get("NORMAL").and_then(|v| v.as_u64())
                    && let Some(normals) = normals.as_mut()
                    && let Ok(flat) = self.read_f32(accessor as usize)
                    && flat.len() == normals.len() * 3
                {
                    for (i, normal) in normals.iter_mut().enumerate() {
                        for c in 0..3 {
                            normal[c] += flat[i * 3 + c] * weight;
                        }
                    }
                }
                if let Some(accessor) = target.get("TANGENT").and_then(|v| v.as_u64())
                    && let Some(tangents) = tangents.as_mut()
                    && let Ok(flat) = self.read_f32(accessor as usize)
                    && flat.len() == tangents.len() * 4
                {
                    for (i, tangent) in tangents.iter_mut().enumerate() {
                        for c in 0..3 {
                            tangent[c] += flat[i * 4 + c] * weight;
                        }
                    }
                }
            }
            if let Some(normals) = normals.as_mut() {
                for normal in normals.iter_mut() {
                    let n = Vec3(*normal).normalized();
                    *normal = n.0;
                }
            }
        }

        let raw_indices = primitive
            .get("indices")
            .and_then(|v| v.as_u64())
            .and_then(|v| self.read_indices(v as usize).ok())
            .unwrap_or_else(|| (0..positions.len() as u32).collect());
        let mode = primitive.get("mode").and_then(|v| v.as_u64()).unwrap_or(4);
        let (topology, indices) = match mode {
            4 => (PrimitiveTopology3d::Triangles, raw_indices),
            5 => {
                let mut out_indices = Vec::with_capacity(raw_indices.len());
                if raw_indices.len() >= 3 {
                    for i in 0..raw_indices.len() - 2 {
                        if i % 2 == 0 {
                            out_indices.extend([
                                raw_indices[i],
                                raw_indices[i + 1],
                                raw_indices[i + 2],
                            ]);
                        } else {
                            out_indices.extend([
                                raw_indices[i + 1],
                                raw_indices[i],
                                raw_indices[i + 2],
                            ]);
                        }
                    }
                }
                (PrimitiveTopology3d::Triangles, out_indices)
            }
            6 => {
                let mut out_indices = Vec::with_capacity(raw_indices.len() * 3);
                if raw_indices.len() >= 3 {
                    for i in 1..raw_indices.len() - 1 {
                        out_indices.extend([raw_indices[0], raw_indices[i], raw_indices[i + 1]]);
                    }
                }
                (PrimitiveTopology3d::Triangles, out_indices)
            }
            1 => {
                let mut out_indices = raw_indices.clone();
                if out_indices.len() % 2 == 1 {
                    out_indices.pop();
                }
                (PrimitiveTopology3d::Lines, out_indices)
            }
            2 => {
                let mut out_indices = Vec::with_capacity(raw_indices.len() * 2);
                if raw_indices.len() >= 2 {
                    for i in 0..raw_indices.len() {
                        out_indices
                            .extend([raw_indices[i], raw_indices[(i + 1) % raw_indices.len()]]);
                    }
                }
                (PrimitiveTopology3d::Lines, out_indices)
            }
            3 => {
                let mut out_indices = Vec::with_capacity(raw_indices.len() * 2);
                if raw_indices.len() >= 2 {
                    for i in 0..raw_indices.len() - 1 {
                        out_indices.extend([raw_indices[i], raw_indices[i + 1]]);
                    }
                }
                (PrimitiveTopology3d::Lines, out_indices)
            }
            0 => (PrimitiveTopology3d::Points, raw_indices),
            other => {
                self.warn(format!(
                    "glTF mesh {mesh_index} uses unsupported primitive mode {other}; skipped"
                ));
                return;
            }
        };
        let mut valid = Vec::with_capacity(indices.len());
        let mut dropped = 0usize;
        match topology {
            PrimitiveTopology3d::Triangles => {
                for tri in indices.as_chunks::<3>().0 {
                    if tri.iter().all(|i| (*i as usize) < positions.len()) {
                        valid.extend_from_slice(tri);
                    } else {
                        dropped += 1;
                    }
                }
            }
            PrimitiveTopology3d::Lines => {
                for pair in indices.as_chunks::<2>().0 {
                    if pair.iter().all(|i| (*i as usize) < positions.len()) {
                        valid.extend_from_slice(pair);
                    } else {
                        dropped += 1;
                    }
                }
            }
            PrimitiveTopology3d::Points => {
                for index in &indices {
                    if (*index as usize) < positions.len() {
                        valid.push(*index);
                    } else {
                        dropped += 1;
                    }
                }
            }
        }
        if dropped > 0 {
            self.warn(format!(
                "glTF mesh {mesh_index} had {dropped} primitive(s) with out-of-range indices; dropped"
            ));
        }
        if valid.is_empty() {
            return;
        }

        // Linear-blend skinning: vertex world = jointGlobal * inverseBind * local.
        let mut skinned = false;
        if let Some(skin_index) = skin_index
            && let Some(skin) = self.skins.get(skin_index).cloned()
        {
            let joints = unsigned_array(&skin, "joints");
            if joints.is_empty() {
                self.warn(format!(
                    "glTF skin {skin_index} has no joints; using the node transform"
                ));
            } else {
                let inverse_binds: Vec<Mat4> = skin
                    .get("inverseBindMatrices")
                    .and_then(|v| v.as_u64())
                    .and_then(|accessor| self.read_f32(accessor as usize).ok())
                    .map(|flat| {
                        flat.as_chunks::<16>()
                            .0
                            .iter()
                            .map(|chunk| {
                                let mut m = [[0.0f32; 4]; 4];
                                for col in 0..4 {
                                    for row in 0..4 {
                                        m[col][row] = chunk[col * 4 + row];
                                    }
                                }
                                m
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let joints_raw = attrs
                    .and_then(|a| a.get("JOINTS_0"))
                    .and_then(|v| v.as_u64())
                    .and_then(|v| self.read_u32_accessor(v as usize).ok());
                let weights_flat = attrs
                    .and_then(|a| a.get("WEIGHTS_0"))
                    .and_then(|v| v.as_u64())
                    .and_then(|v| self.read_f32(v as usize).ok());
                if attrs.and_then(|a| a.get("JOINTS_1")).is_some()
                    || attrs.and_then(|a| a.get("WEIGHTS_1")).is_some()
                {
                    self.warn(format!(
                        "glTF mesh {mesh_index} has more than four skin influences; JOINTS_0/WEIGHTS_0 are used"
                    ));
                }
                match (joints_raw, weights_flat) {
                    (Some(joints_raw), Some(weights))
                        if joints_raw.len() >= positions.len() * 4
                            && weights.len() >= positions.len() * 4 =>
                    {
                        let joint_mats: Vec<Mat4> = joints
                            .iter()
                            .enumerate()
                            .map(|(index, joint)| {
                                let global = self
                                    .node_globals
                                    .get(joint)
                                    .copied()
                                    .unwrap_or_else(mat4_identity);
                                let bind = inverse_binds
                                    .get(index)
                                    .copied()
                                    .unwrap_or_else(mat4_identity);
                                mat4_mul(global, bind)
                            })
                            .collect();
                        for i in 0..positions.len() {
                            let mut blended = [[0.0f32; 4]; 4];
                            let mut total = 0.0f32;
                            for k in 0..4 {
                                let weight = weights[i * 4 + k];
                                if weight <= 0.0 {
                                    continue;
                                }
                                let joint = joints_raw[i * 4 + k] as usize;
                                let Some(matrix) = joint_mats.get(joint) else {
                                    continue;
                                };
                                total += weight;
                                for col in 0..4 {
                                    for row in 0..4 {
                                        blended[col][row] += matrix[col][row] * weight;
                                    }
                                }
                            }
                            if total > 1e-8 {
                                for blended_row in &mut blended {
                                    for value in blended_row {
                                        *value /= total;
                                    }
                                }
                                positions[i] = transform_point(blended, Vec3(positions[i])).0;
                                if let Some(normals) = normals.as_mut() {
                                    normals[i] =
                                        transform_normal(blended, Vec3(normals[i])).0;
                                }
                                if let Some(tangents) = tangents.as_mut() {
                                    let t = transform_normal(
                                        blended,
                                        Vec3([
                                            tangents[i][0],
                                            tangents[i][1],
                                            tangents[i][2],
                                        ]),
                                    );
                                    tangents[i] =
                                        [t.0[0], t.0[1], t.0[2], tangents[i][3]];
                                }
                            }
                        }
                        skinned = true;
                    }
                    _ => self.warn(format!(
                        "glTF mesh {mesh_index} skin {skin_index} lacks JOINTS_0/WEIGHTS_0; using the node transform"
                    )),
                }
            }
        }

        let material_index = primitive
            .get("material")
            .and_then(|v| v.as_u64())
            .map(|v| v as usize);
        let info = self.material_info(material_index);
        let mut mesh = CpuMesh::new(info.base_color, info.metallic, info.roughness, 0.0);
        mesh.color = info.base_color;
        mesh.alpha = info.alpha;
        mesh.emissive = info.emissive;
        mesh.emissive_strength = info.emissive_strength;
        mesh.alpha_mode = info.alpha_mode;
        mesh.alpha_cutoff = info.alpha_cutoff;
        mesh.double_sided = info.double_sided;
        mesh.unlit = info.unlit;
        mesh.normal_scale = info.normal_scale;
        if let Some(material) = material_index.and_then(|i| self.materials.get(i).cloned()) {
            let pbr = material.get("pbrMetallicRoughness");
            let (base_texture, base_slot) =
                self.load_texture_slot(pbr.and_then(|p| p.get("baseColorTexture")));
            if base_texture.is_some() {
                mesh.base_texture = base_texture;
            }
            mesh.texture_slots[0] = base_slot;
            let (orm_texture, orm_slot) =
                self.load_texture_slot(pbr.and_then(|p| p.get("metallicRoughnessTexture")));
            if orm_texture.is_some() {
                mesh.orm_texture = orm_texture;
            }
            mesh.texture_slots[1] = orm_slot;
            let (normal_texture, normal_slot) =
                self.load_texture_slot(material.get("normalTexture"));
            if normal_texture.is_some() {
                mesh.normal_texture = normal_texture;
            }
            mesh.texture_slots[2] = normal_slot;
            let (emissive_texture, emissive_slot) =
                self.load_texture_slot(material.get("emissiveTexture"));
            if emissive_texture.is_some() {
                mesh.emissive_texture = emissive_texture;
            }
            mesh.texture_slots[3] = emissive_slot;
            let (occlusion_texture, occlusion_slot) =
                self.load_texture_slot(material.get("occlusionTexture"));
            if occlusion_texture.is_some() {
                mesh.occlusion_texture = occlusion_texture;
            }
            mesh.texture_slots[4] = occlusion_slot;
        }
        mesh.topology = topology;
        let mesh_world = if skinned { mat4_identity() } else { world };
        mesh.add_mesh_attributes(
            mesh_world,
            &positions,
            normals.as_deref().unwrap_or(&[]),
            uvs.as_deref().unwrap_or(&[]),
            uvs2.as_deref(),
            tangents.as_deref(),
            colors.as_deref(),
            &valid,
        );
        if !mesh.vertices.is_empty() {
            out.push(mesh);
        }
    }
}
fn vec3_field(node: &serde_json::Value, key: &str) -> Option<[f32; 3]> {
    let array = node.get(key)?.as_array()?;
    Some([
        array.first()?.as_f64()? as f32,
        array.get(1)?.as_f64()? as f32,
        array.get(2)?.as_f64()? as f32,
    ])
}

fn quat_field(node: &serde_json::Value, key: &str) -> Option<[f32; 4]> {
    let array = node.get(key)?.as_array()?;
    Some([
        array.first()?.as_f64()? as f32,
        array.get(1)?.as_f64()? as f32,
        array.get(2)?.as_f64()? as f32,
        array.get(3)?.as_f64()? as f32,
    ])
}

fn component_kind(component: u64) -> Option<(usize, u8)> {
    // 0 float, 1 unsigned, 2 signed
    match component {
        5120 => Some((1, 2)),
        5121 => Some((1, 1)),
        5122 => Some((2, 2)),
        5123 => Some((2, 1)),
        5125 => Some((4, 1)),
        5126 => Some((4, 0)),
        _ => None,
    }
}

fn read_component(buffer: &[u8], offset: usize, kind: u8) -> f32 {
    match kind {
        0 => f32::from_le_bytes(buffer[offset..offset + 4].try_into().unwrap()),
        1 => u32::from_le_bytes(buffer[offset..offset + 4].try_into().unwrap()) as f32,
        _ => i32::from_le_bytes(buffer[offset..offset + 4].try_into().unwrap()) as f32,
    }
}

fn normalize_component(raw: f32, component: u64, normalized: bool) -> f32 {
    if !normalized {
        return raw;
    }
    match component {
        5120 => (raw / 127.0).max(-1.0),
        5121 => raw / 255.0,
        5122 => (raw / 32767.0).max(-1.0),
        5123 => raw / 65535.0,
        5125 => raw / 4_294_967_295.0,
        _ => raw,
    }
}

fn sample_channel(
    times: &[f32],
    values: &[f32],
    components: usize,
    interpolation: &str,
    time: f32,
    rotation: bool,
) -> Option<Vec<f32>> {
    if times.is_empty() || components == 0 {
        return None;
    }
    let cubic = interpolation == "CUBICSPLINE";
    let stride = if cubic { components * 3 } else { components };
    if values.len() < times.len() * stride {
        return None;
    }
    let value_at = |key: usize, slot: usize| -> Vec<f32> {
        let base = if cubic {
            key * stride + components + slot * components
        } else {
            key * stride + slot * components
        };
        if base + components <= values.len() {
            values[base..base + components].to_vec()
        } else {
            vec![0.0; components]
        }
    };
    let first = value_at(0, 0);
    if time <= times[0] {
        return Some(first);
    }
    let last_key = times.len() - 1;
    if time >= times[last_key] {
        return Some(value_at(last_key, 0));
    }
    let mut index = 0usize;
    while index + 1 < times.len() && time > times[index + 1] {
        index += 1;
    }
    let t0 = times[index];
    let t1 = times[index + 1];
    let span = (t1 - t0).max(1e-8);
    let s = ((time - t0) / span).clamp(0.0, 1.0);
    if interpolation == "STEP" {
        return Some(value_at(index, 0));
    }
    let p0 = value_at(index, 0);
    let p1 = value_at(index + 1, 0);
    if cubic {
        let out_base = index * stride + components * 2;
        let in_base = (index + 1) * stride;
        let zero = vec![0.0f32; components];
        let out0 = values.get(out_base..out_base + components).unwrap_or(&zero);
        let in1 = values.get(in_base..in_base + components).unwrap_or(&zero);
        let s2 = s * s;
        let s3 = s2 * s;
        let h00 = 2.0 * s3 - 3.0 * s2 + 1.0;
        let h10 = s3 - 2.0 * s2 + s;
        let h01 = -2.0 * s3 + 3.0 * s2;
        let h11 = s3 - s2;
        let mut out = vec![0.0f32; components];
        for c in 0..components {
            out[c] = h00 * p0[c] + h10 * span * out0[c] + h01 * p1[c] + h11 * span * in1[c];
        }
        if rotation {
            normalize_quat_in_place(&mut out);
        }
        return Some(out);
    }
    let mut out = vec![0.0f32; components];
    if rotation && components == 4 {
        let a = [p0[0], p0[1], p0[2], p0[3]];
        let b = [p1[0], p1[1], p1[2], p1[3]];
        let q = quat_slerp(a, b, s);
        out.copy_from_slice(&q);
    } else {
        for c in 0..components {
            out[c] = p0[c] + (p1[c] - p0[c]) * s;
        }
    }
    Some(out)
}

fn quat_slerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let mut b = b;
    let mut dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    if dot < 0.0 {
        b = [-b[0], -b[1], -b[2], -b[3]];
        dot = -dot;
    }
    if dot > 0.9995 {
        let mut out = [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
            a[3] + (b[3] - a[3]) * t,
        ];
        normalize_quat_in_place(&mut out);
        return out;
    }
    let theta = dot.clamp(-1.0, 1.0).acos();
    let sin_theta = theta.sin();
    let wa = ((1.0 - t) * theta).sin() / sin_theta;
    let wb = (t * theta).sin() / sin_theta;
    [
        a[0] * wa + b[0] * wb,
        a[1] * wa + b[1] * wb,
        a[2] * wa + b[2] * wb,
        a[3] * wa + b[3] * wb,
    ]
}

fn normalize_quat_in_place(q: &mut [f32]) {
    if q.len() < 4 {
        return;
    }
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 1e-8 {
        for value in &mut q[..4] {
            *value /= len;
        }
    } else {
        q[0] = 0.0;
        q[1] = 0.0;
        q[2] = 0.0;
        q[3] = 1.0;
    }
}

// ---------------------------------------------------------------------------
// OBJ / MTL
// ---------------------------------------------------------------------------

#[derive(Clone, Default)]
struct ObjMaterial {
    name: String,
    base_color: [f32; 3],
    alpha: f32,
    metallic: f32,
    roughness: f32,
    emissive: [f32; 3],
    base_texture: Option<Arc<CpuTexture>>,
    normal_texture: Option<Arc<CpuTexture>>,
    emissive_texture: Option<Arc<CpuTexture>>,
    warnings: Vec<String>,
}

#[derive(Default)]
struct ObjGroup {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
    has_normals: bool,
    normals_complete: bool,
    face_smoothing: Vec<u32>,
}

fn compute_obj_smoothing_normals(group: &ObjGroup) -> Vec<[f32; 3]> {
    let mut out = vec![[0.0f32, 0.0, 0.0]; group.positions.len()];
    let mut sums: HashMap<([u32; 3], u32), Vec3> = HashMap::new();
    let key_of = |position: [f32; 3]| {
        [
            position[0].to_bits(),
            position[1].to_bits(),
            position[2].to_bits(),
        ]
    };
    let triangle_count = group.indices.len() / 3;
    let mut face_normals = Vec::with_capacity(triangle_count);
    for triangle_index in 0..triangle_count {
        let tri = &group.indices[triangle_index * 3..triangle_index * 3 + 3];
        let (Some(i0), Some(i1), Some(i2)) = (
            group.positions.get(tri[0] as usize),
            group.positions.get(tri[1] as usize),
            group.positions.get(tri[2] as usize),
        ) else {
            face_normals.push(Vec3::new(0.0, 0.0, 0.0));
            continue;
        };
        let p0 = Vec3(*i0);
        let p1 = Vec3(*i1);
        let p2 = Vec3(*i2);
        let face = p1.sub(p0).cross(p2.sub(p0));
        face_normals.push(face);
        let smoothing = group
            .face_smoothing
            .get(triangle_index)
            .copied()
            .unwrap_or(0);
        if smoothing == 0 {
            let normal = if face.len() > 1e-12 {
                face.normalized().0
            } else {
                [0.0, 0.0, 1.0]
            };
            for vertex in tri {
                if let Some(slot) = out.get_mut(*vertex as usize) {
                    *slot = normal;
                }
            }
        } else {
            for position in [*i0, *i1, *i2] {
                let entry = sums.entry((key_of(position), smoothing)).or_default();
                *entry = entry.add(face);
            }
        }
    }
    if !sums.is_empty() {
        for triangle_index in 0..triangle_count {
            let tri = &group.indices[triangle_index * 3..triangle_index * 3 + 3];
            let smoothing = group
                .face_smoothing
                .get(triangle_index)
                .copied()
                .unwrap_or(0);
            if smoothing == 0 {
                continue;
            }
            for vertex in tri {
                let Some(position) = group.positions.get(*vertex as usize) else {
                    continue;
                };
                if let Some(sum) = sums.get(&(key_of(*position), smoothing)) {
                    let normal = if sum.len() > 1e-12 {
                        sum.normalized().0
                    } else {
                        [0.0, 0.0, 1.0]
                    };
                    if let Some(slot) = out.get_mut(*vertex as usize) {
                        *slot = normal;
                    }
                }
            }
        }
    }
    out
}

fn load_obj(path: &Path) -> Result<LoadedModel, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("cannot read OBJ {}: {e}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut warnings = Vec::new();
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut texcoords: Vec<[f32; 2]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut materials: HashMap<String, ObjMaterial> = HashMap::new();
    let mut current_material = String::new();
    let mut current_group = String::new();
    let mut current_smoothing: u32 = 0;
    let mut groups: Vec<(String, String, PrimitiveTopology3d, ObjGroup)> = Vec::new();
    let mut group_index: HashMap<(String, String, u8), usize> = HashMap::new();

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("v") => {
                let values: Vec<f32> = parts.filter_map(|p| p.parse().ok()).collect();
                if values.len() >= 3 {
                    positions.push([values[0], values[1], values[2]]);
                }
            }
            Some("vt") => {
                let values: Vec<f32> = parts.filter_map(|p| p.parse().ok()).collect();
                if values.len() >= 2 {
                    texcoords.push([values[0], values[1]]);
                }
            }
            Some("vn") => {
                let values: Vec<f32> = parts.filter_map(|p| p.parse().ok()).collect();
                if values.len() >= 3 {
                    normals.push([values[0], values[1], values[2]]);
                }
            }
            Some("mtllib") => {
                let rest: Vec<&str> = parts.collect();
                let name = rest.join(" ");
                if !name.is_empty() {
                    match resolve_external(base_dir, &name) {
                        Ok(mtl_path) => {
                            let loaded = parse_mtl(&mtl_path, &mut warnings);
                            for material in loaded {
                                materials.insert(material.name.clone(), material);
                            }
                        }
                        Err(error) => {
                            warnings.push(diag(format!("OBJ mtllib '{name}': {error}")));
                        }
                    }
                }
            }
            Some("o") => {
                current_group = parts.collect::<Vec<_>>().join(" ");
            }
            Some("g") => {
                let name = parts.collect::<Vec<_>>().join(" ");
                if !name.is_empty() {
                    current_group = name;
                }
            }
            Some("s") => {
                let token = parts.next().unwrap_or("off");
                current_smoothing = if token.eq_ignore_ascii_case("off") {
                    0
                } else {
                    token.parse::<u32>().unwrap_or(1)
                };
            }
            Some("usemtl") => {
                current_material = parts.collect::<Vec<_>>().join(" ");
            }
            Some("f") => {
                let key = (current_group.clone(), current_material.clone(), 0u8);
                let index = *group_index.entry(key.clone()).or_insert_with(|| {
                    groups.push((
                        key.0,
                        key.1,
                        PrimitiveTopology3d::Triangles,
                        ObjGroup::default(),
                    ));
                    groups.len() - 1
                });
                let group = &mut groups[index].3;
                let mut face_positions = Vec::new();
                let mut face_normals = Vec::new();
                let mut face_uvs = Vec::new();
                let mut normals_ok = true;
                for token in parts {
                    let mut fields = token.split('/');
                    let v = fields.next().and_then(|s| s.parse::<i64>().ok());
                    let vt = fields.next().and_then(|s| s.parse::<i64>().ok());
                    let vn = fields.next().and_then(|s| s.parse::<i64>().ok());
                    let Some(v) = v.and_then(|v| resolve_obj_index(v, positions.len())) else {
                        normals_ok = false;
                        continue;
                    };
                    let vt = vt.and_then(|v| resolve_obj_index(v, texcoords.len()));
                    let vn = vn.and_then(|v| resolve_obj_index(v, normals.len()));
                    if vn.is_none() {
                        normals_ok = false;
                    }
                    face_positions.push(v);
                    face_uvs.push(vt);
                    face_normals.push(vn);
                }
                if face_positions.len() < 3 {
                    continue;
                }
                if !normals_ok {
                    group.normals_complete = false;
                }
                for i in 1..face_positions.len() - 1 {
                    for &corner in &[0usize, i, i + 1] {
                        let p = positions[face_positions[corner]];
                        let uv = face_uvs[corner]
                            .and_then(|uv| texcoords.get(uv).copied())
                            .unwrap_or([0.0, 0.0]);
                        let normal = face_normals[corner]
                            .and_then(|n| normals.get(n).copied())
                            .unwrap_or([0.0; 3]);
                        let vertex = group.positions.len() as u32;
                        group.positions.push(p);
                        group.uvs.push(uv);
                        group.normals.push(normal);
                        if normal != [0.0, 0.0, 0.0] {
                            group.has_normals = true;
                        }
                        group.indices.push(vertex);
                    }
                    group.face_smoothing.push(current_smoothing);
                }
            }
            Some("l") => {
                let key = (current_group.clone(), current_material.clone(), 1u8);
                let index = *group_index.entry(key.clone()).or_insert_with(|| {
                    groups.push((
                        key.0,
                        key.1,
                        PrimitiveTopology3d::Lines,
                        ObjGroup::default(),
                    ));
                    groups.len() - 1
                });
                let group = &mut groups[index].3;
                let mut corners = Vec::new();
                for token in parts {
                    let mut fields = token.split('/');
                    let v = fields.next().and_then(|s| s.parse::<i64>().ok());
                    let vt = fields.next().and_then(|s| s.parse::<i64>().ok());
                    let vn = fields.next().and_then(|s| s.parse::<i64>().ok());
                    if let Some(v) = v.and_then(|v| resolve_obj_index(v, positions.len())) {
                        corners.push((
                            v,
                            vt.and_then(|v| resolve_obj_index(v, texcoords.len())),
                            vn.and_then(|v| resolve_obj_index(v, normals.len())),
                        ));
                    } else {
                        group.normals_complete = false;
                    }
                }
                for pair in corners.windows(2) {
                    for &(v, vt, vn) in pair {
                        let vertex = group.positions.len() as u32;
                        group.positions.push(positions[v]);
                        group.uvs.push(
                            vt.and_then(|uv| texcoords.get(uv).copied())
                                .unwrap_or([0.0, 0.0]),
                        );
                        let normal = vn
                            .and_then(|n| normals.get(n).copied())
                            .unwrap_or([0.0, 0.0, 1.0]);
                        if vn.is_some() {
                            group.has_normals = true;
                        } else {
                            group.normals_complete = false;
                        }
                        group.normals.push(normal);
                        group.indices.push(vertex);
                    }
                }
            }
            Some("p") => {
                let key = (current_group.clone(), current_material.clone(), 2u8);
                let index = *group_index.entry(key.clone()).or_insert_with(|| {
                    groups.push((
                        key.0,
                        key.1,
                        PrimitiveTopology3d::Points,
                        ObjGroup::default(),
                    ));
                    groups.len() - 1
                });
                let group = &mut groups[index].3;
                for token in parts {
                    let mut fields = token.split('/');
                    let v = fields.next().and_then(|s| s.parse::<i64>().ok());
                    let vt = fields.next().and_then(|s| s.parse::<i64>().ok());
                    let vn = fields.next().and_then(|s| s.parse::<i64>().ok());
                    if let Some(v) = v.and_then(|v| resolve_obj_index(v, positions.len())) {
                        let vertex = group.positions.len() as u32;
                        group.positions.push(positions[v]);
                        group.uvs.push(
                            vt.and_then(|v| resolve_obj_index(v, texcoords.len()))
                                .and_then(|uv| texcoords.get(uv).copied())
                                .unwrap_or([0.0, 0.0]),
                        );
                        let vn = vn.and_then(|v| resolve_obj_index(v, normals.len()));
                        let normal = vn
                            .and_then(|n| normals.get(n).copied())
                            .unwrap_or([0.0, 0.0, 1.0]);
                        if vn.is_some() {
                            group.has_normals = true;
                        } else {
                            group.normals_complete = false;
                        }
                        group.normals.push(normal);
                        group.indices.push(vertex);
                    }
                }
            }
            _ => {}
        }
    }
    if positions.is_empty() {
        return Err("OBJ file contains no vertices".to_owned());
    }
    let mut out = Vec::new();
    for (object_name, material_name, topology, group) in groups {
        if group.indices.is_empty() {
            continue;
        }
        let material = materials
            .get(&material_name)
            .cloned()
            .unwrap_or_else(|| ObjMaterial {
                name: material_name.clone(),
                base_color: [0.75, 0.75, 0.75],
                alpha: 1.0,
                metallic: 0.0,
                roughness: 0.5,
                ..ObjMaterial::default()
            });
        for warning in &material.warnings {
            if !warnings.iter().any(|existing| existing == warning) {
                warnings.push(warning.clone());
            }
        }
        let mut mesh = CpuMesh::new(
            material.base_color,
            material.metallic,
            material.roughness,
            0.0,
        );
        mesh.color = material.base_color;
        mesh.alpha = material.alpha;
        mesh.emissive = material.emissive;
        mesh.emissive_strength = if material.emissive.iter().any(|v| *v > 0.0) {
            1.0
        } else {
            0.0
        };
        mesh.alpha_mode = if material.alpha < 1.0 {
            BlendMode3d::Blend
        } else {
            BlendMode3d::Opaque
        };
        mesh.base_texture = material.base_texture.clone();
        mesh.normal_texture = material.normal_texture.clone();
        mesh.emissive_texture = material.emissive_texture.clone();
        mesh.topology = topology;
        let normals_to_use = if topology == PrimitiveTopology3d::Triangles {
            if group.normals_complete && group.has_normals {
                group.normals
            } else {
                compute_obj_smoothing_normals(&group)
            }
        } else if group.normals_complete {
            group.normals
        } else {
            vec![[0.0, 0.0, 1.0]; group.positions.len()]
        };
        mesh.add_mesh(
            mat4_identity(),
            &group.positions,
            &normals_to_use,
            &group.uvs,
            &group.indices,
        );
        let _ = object_name;
        if !mesh.vertices.is_empty() {
            out.push(mesh);
        }
    }
    Ok(LoadedModel {
        meshes: Arc::new(out),
        warnings,
        has_animation: false,
    })
}

fn resolve_obj_index(index: i64, len: usize) -> Option<usize> {
    if index > 0 {
        let resolved = (index - 1) as usize;
        (resolved < len).then_some(resolved)
    } else if index < 0 {
        let resolved = len as i64 + index;
        (resolved >= 0 && (resolved as usize) < len).then_some(resolved as usize)
    } else {
        None
    }
}

fn parse_mtl(path: &Path, warnings: &mut Vec<String>) -> Vec<ObjMaterial> {
    let Ok(text) = std::fs::read_to_string(path) else {
        warnings.push(diag(format!(
            "OBJ material file {} is unreadable",
            path.display()
        )));
        return Vec::new();
    };
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut out: Vec<ObjMaterial> = Vec::new();
    let mut current = ObjMaterial {
        name: String::new(),
        base_color: [0.75, 0.75, 0.75],
        alpha: 1.0,
        metallic: 0.0,
        roughness: 0.5,
        ..ObjMaterial::default()
    };
    let flush = |current: &mut ObjMaterial, out: &mut Vec<ObjMaterial>| {
        if !current.name.is_empty() {
            out.push(current.clone());
            *current = ObjMaterial {
                name: String::new(),
                base_color: [0.75, 0.75, 0.75],
                alpha: 1.0,
                metallic: 0.0,
                roughness: 0.5,
                ..ObjMaterial::default()
            };
        }
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let keyword = parts.next().unwrap_or("");
        match keyword {
            "newmtl" => {
                flush(&mut current, &mut out);
                current.name = parts.collect::<Vec<_>>().join(" ");
            }
            "Kd" => {
                let v: Vec<f32> = parts.filter_map(|p| p.parse().ok()).collect();
                if v.len() >= 3 {
                    current.base_color = [
                        srgb_to_linear(v[0]),
                        srgb_to_linear(v[1]),
                        srgb_to_linear(v[2]),
                    ];
                }
            }
            "Ke" => {
                let v: Vec<f32> = parts.filter_map(|p| p.parse().ok()).collect();
                if v.len() >= 3 {
                    current.emissive = [
                        srgb_to_linear(v[0]),
                        srgb_to_linear(v[1]),
                        srgb_to_linear(v[2]),
                    ];
                }
            }
            "d" => {
                if let Some(value) = parts.next().and_then(|p| p.parse::<f32>().ok()) {
                    current.alpha = value.clamp(0.0, 1.0);
                }
            }
            "Tr" => {
                if let Some(value) = parts.next().and_then(|p| p.parse::<f32>().ok()) {
                    current.alpha = (1.0 - value).clamp(0.0, 1.0);
                }
            }
            "Ns" => {
                if let Some(value) = parts.next().and_then(|p| p.parse::<f32>().ok()) {
                    current.roughness = (2.0 / (value.max(2.0) + 2.0)).sqrt().clamp(0.02, 1.0);
                }
            }
            "Pr" => {
                if let Some(value) = parts.next().and_then(|p| p.parse::<f32>().ok()) {
                    current.roughness = value.clamp(0.0, 1.0);
                }
            }
            "Pm" => {
                if let Some(value) = parts.next().and_then(|p| p.parse::<f32>().ok()) {
                    current.metallic = value.clamp(0.0, 1.0);
                }
            }
            "map_Kd" | "map_Ka" | "map_Bump" | "bump" | "norm" | "map_Ke" => {
                let file = parts.last().unwrap_or("");
                if file.is_empty() {
                    continue;
                }
                let texture = match resolve_external(base_dir, file) {
                    Ok(texture_path) => load_image_file(&texture_path),
                    Err(error) => Err(error.to_string()),
                };
                match texture {
                    Ok(texture_bytes) => match image::load_from_memory(&texture_bytes) {
                        Ok(decoded) => {
                            let rgba = decoded.to_rgba8();
                            let (width, height) = rgba.dimensions();
                            let texture = Arc::new(CpuTexture {
                                width,
                                height,
                                pixels: rgba.into_raw(),
                            });
                            match keyword {
                                "map_Kd" | "map_Ka" => current.base_texture = Some(texture),
                                "map_Bump" | "bump" | "norm" => {
                                    current.normal_texture = Some(texture)
                                }
                                "map_Ke" => current.emissive_texture = Some(texture),
                                _ => {}
                            }
                        }
                        Err(error) => current.warnings.push(diag(format!(
                            "OBJ texture '{file}' could not be decoded: {error}"
                        ))),
                    },
                    Err(error) => current
                        .warnings
                        .push(diag(format!("OBJ texture '{file}': {error}"))),
                }
            }
            _ => {}
        }
    }
    flush(&mut current, &mut out);
    out
}

fn load_image_file(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|error| format!("missing texture file: {error}"))
}

fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

// ---------------------------------------------------------------------------
// STL
// ---------------------------------------------------------------------------

fn load_stl(path: &Path) -> Result<LoadedModel, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("cannot read STL {}: {e}", path.display()))?;
    if bytes.len() < 15 {
        return Err("STL file is too short".to_owned());
    }
    let binary = bytes.len() >= 84 && {
        let count = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
        84usize
            .checked_add(count.saturating_mul(50))
            .is_some_and(|expected| expected == bytes.len())
    };
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut warnings = Vec::new();
    if binary {
        let count = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
        let mut offset = 84usize;
        for _ in 0..count {
            let normal = [
                f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()),
                f32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()),
                f32::from_le_bytes(bytes[offset + 8..offset + 12].try_into().unwrap()),
            ];
            offset += 12;
            let base = positions.len() as u32;
            for _ in 0..3 {
                positions.push([
                    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()),
                    f32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()),
                    f32::from_le_bytes(bytes[offset + 8..offset + 12].try_into().unwrap()),
                ]);
                normals.push(normal);
                offset += 12;
            }
            offset += 2;
            indices.extend([base, base + 1, base + 2]);
        }
    } else {
        let text = String::from_utf8_lossy(&bytes);
        let mut facet_normal = [0.0f32; 3];
        let mut facet_vertices: Vec<[f32; 3]> = Vec::new();
        for line in text.lines() {
            let mut parts = line.split_whitespace();
            match parts.next() {
                Some("facet") => {
                    if parts.next() == Some("normal") {
                        let values: Vec<f32> = parts.filter_map(|p| p.parse().ok()).collect();
                        facet_normal = if values.len() >= 3 {
                            [values[0], values[1], values[2]]
                        } else {
                            [0.0; 3]
                        };
                    }
                    facet_vertices.clear();
                }
                Some("vertex") => {
                    let values: Vec<f32> = parts.filter_map(|p| p.parse().ok()).collect();
                    if values.len() >= 3 {
                        facet_vertices.push([values[0], values[1], values[2]]);
                    }
                }
                Some("endfacet") => {
                    if facet_vertices.len() == 3 {
                        let base = positions.len() as u32;
                        for vertex in facet_vertices.drain(..) {
                            positions.push(vertex);
                            normals.push(facet_normal);
                        }
                        indices.extend([base, base + 1, base + 2]);
                    }
                    facet_vertices.clear();
                }
                _ => {}
            }
        }
    }
    if positions.is_empty() {
        return Err("STL file contains no triangles".to_owned());
    }
    // Recompute any zero normals per face so lighting stays correct.
    for tri in indices.as_chunks::<3>().0 {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let n = Vec3(positions[b])
            .sub(Vec3(positions[a]))
            .cross(Vec3(positions[c]).sub(Vec3(positions[a])))
            .normalized();
        for index in [a, b, c] {
            if Vec3(normals[index]).len() < 1e-6 {
                normals[index] = n.0;
            }
        }
    }
    let mut mesh = CpuMesh::new([0.74, 0.76, 0.80], 0.05, 0.6, 0.0);
    mesh.add_mesh(mat4_identity(), &positions, &normals, &[], &indices);
    let mut out = Vec::new();
    if !mesh.vertices.is_empty() {
        out.push(mesh);
    }
    warnings.push(diag(
        "STL carries geometry only; units are whatever the file was exported in",
    ));
    Ok(LoadedModel {
        meshes: Arc::new(out),
        warnings,
        has_animation: false,
    })
}

// ---------------------------------------------------------------------------
// PLY
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlyType {
    Char,
    UChar,
    Short,
    UShort,
    Int,
    UInt,
    Float,
    Double,
}

impl PlyType {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "char" | "int8" => Some(Self::Char),
            "uchar" | "uint8" => Some(Self::UChar),
            "short" | "int16" => Some(Self::Short),
            "ushort" | "uint16" => Some(Self::UShort),
            "int" | "int32" => Some(Self::Int),
            "uint" | "uint32" => Some(Self::UInt),
            "float" | "float32" => Some(Self::Float),
            "double" | "float64" => Some(Self::Double),
            _ => None,
        }
    }

    fn size(self) -> usize {
        match self {
            Self::Char | Self::UChar => 1,
            Self::Short | Self::UShort => 2,
            Self::Int | Self::UInt | Self::Float => 4,
            Self::Double => 8,
        }
    }
}

#[derive(Clone)]
#[allow(dead_code)]
enum PlyProperty {
    Scalar {
        name: String,
        kind: PlyType,
    },
    List {
        name: String,
        count: PlyType,
        item: PlyType,
    },
}

#[derive(Clone)]
struct PlyElement {
    name: String,
    count: usize,
    properties: Vec<PlyProperty>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlyFormat {
    Ascii,
    BinaryLe,
    BinaryBe,
}

struct PlyReader<'a> {
    bytes: &'a [u8],
    offset: usize,
    format: PlyFormat,
}

impl PlyReader<'_> {
    fn read_scalar(&mut self, kind: PlyType) -> Option<f64> {
        let size = kind.size();
        if self.offset + size > self.bytes.len() {
            return None;
        }
        let slice = &self.bytes[self.offset..self.offset + size];
        self.offset += size;
        let value = match kind {
            PlyType::Char => f64::from(slice[0] as i8),
            PlyType::UChar => f64::from(slice[0]),
            PlyType::Short => {
                let raw = [slice[0], slice[1]];
                f64::from(if self.format == PlyFormat::BinaryBe {
                    i16::from_be_bytes(raw)
                } else {
                    i16::from_le_bytes(raw)
                })
            }
            PlyType::UShort => {
                let raw = [slice[0], slice[1]];
                f64::from(if self.format == PlyFormat::BinaryBe {
                    u16::from_be_bytes(raw)
                } else {
                    u16::from_le_bytes(raw)
                })
            }
            PlyType::Int => {
                let raw = [slice[0], slice[1], slice[2], slice[3]];
                f64::from(if self.format == PlyFormat::BinaryBe {
                    i32::from_be_bytes(raw)
                } else {
                    i32::from_le_bytes(raw)
                })
            }
            PlyType::UInt => {
                let raw = [slice[0], slice[1], slice[2], slice[3]];
                f64::from(if self.format == PlyFormat::BinaryBe {
                    u32::from_be_bytes(raw)
                } else {
                    u32::from_le_bytes(raw)
                })
            }
            PlyType::Float => {
                let raw = [slice[0], slice[1], slice[2], slice[3]];
                f64::from(if self.format == PlyFormat::BinaryBe {
                    f32::from_be_bytes(raw)
                } else {
                    f32::from_le_bytes(raw)
                })
            }
            PlyType::Double => {
                let raw = [
                    slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
                ];
                if self.format == PlyFormat::BinaryBe {
                    f64::from_be_bytes(raw)
                } else {
                    f64::from_le_bytes(raw)
                }
            }
        };
        Some(value)
    }
}

fn load_ply(path: &Path) -> Result<LoadedModel, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("cannot read PLY {}: {e}", path.display()))?;
    let header_end = bytes
        .windows(11)
        .position(|window| window == b"end_header\n")
        .map(|position| position + 11)
        .or_else(|| {
            bytes
                .windows(12)
                .position(|window| window == b"end_header\r\n")
                .map(|position| position + 12)
        })
        .ok_or_else(|| "PLY header is missing end_header".to_owned())?;
    let header = String::from_utf8_lossy(&bytes[..header_end]);
    let mut format = PlyFormat::Ascii;
    let mut elements: Vec<PlyElement> = Vec::new();
    for line in header.lines() {
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("format") => {
                format = match parts.next() {
                    Some("ascii") => PlyFormat::Ascii,
                    Some("binary_little_endian") => PlyFormat::BinaryLe,
                    Some("binary_big_endian") => PlyFormat::BinaryBe,
                    other => return Err(format!("unsupported PLY format {other:?}")),
                };
            }
            Some("element") => {
                let name = parts.next().unwrap_or("").to_owned();
                let count = parts
                    .next()
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                elements.push(PlyElement {
                    name,
                    count,
                    properties: Vec::new(),
                });
            }
            Some("property") => {
                let Some(element) = elements.last_mut() else {
                    continue;
                };
                match parts.next() {
                    Some("list") => {
                        let Some(count) = parts.next().and_then(PlyType::parse) else {
                            continue;
                        };
                        let Some(item) = parts.next().and_then(PlyType::parse) else {
                            continue;
                        };
                        let name = parts.next().unwrap_or("").to_owned();
                        element
                            .properties
                            .push(PlyProperty::List { name, count, item });
                    }
                    Some(type_name) => {
                        let Some(kind) = PlyType::parse(type_name) else {
                            continue;
                        };
                        let name = parts.next().unwrap_or("").to_owned();
                        element.properties.push(PlyProperty::Scalar { name, kind });
                    }
                    None => {}
                }
            }
            _ => {}
        }
    }
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut colors: Vec<[f32; 4]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut has_normals = false;
    let mut has_uvs = false;
    let mut has_colors = false;
    let mut warnings = Vec::new();
    if format == PlyFormat::Ascii {
        let text = String::from_utf8_lossy(&bytes[header_end..]);
        let mut tokens = text.split_whitespace();
        for element in &elements {
            for _ in 0..element.count {
                if element.name == "vertex" {
                    let mut x = 0.0;
                    let mut y = 0.0;
                    let mut z = 0.0;
                    let mut nx = 0.0;
                    let mut ny = 0.0;
                    let mut nz = 0.0;
                    let mut u = 0.0;
                    let mut v = 0.0;
                    let mut r = 1.0;
                    let mut g = 1.0;
                    let mut b = 1.0;
                    let mut a = 1.0;
                    for property in &element.properties {
                        match property {
                            PlyProperty::Scalar { name, kind } => {
                                let value: f64 = tokens
                                    .next()
                                    .and_then(|token| token.parse().ok())
                                    .unwrap_or(0.0);
                                let value = ply_vertex_scalar(name, value, *kind);
                                match name.as_str() {
                                    "x" => x = value,
                                    "y" => y = value,
                                    "z" => z = value,
                                    "nx" => {
                                        nx = value;
                                        has_normals = true;
                                    }
                                    "ny" => {
                                        ny = value;
                                        has_normals = true;
                                    }
                                    "nz" => {
                                        nz = value;
                                        has_normals = true;
                                    }
                                    "u" | "s" | "texture_u" => {
                                        u = value;
                                        has_uvs = true;
                                    }
                                    "v" | "t" | "texture_v" => {
                                        v = value;
                                        has_uvs = true;
                                    }
                                    "red" | "r" => {
                                        r = value;
                                        has_colors = true;
                                    }
                                    "green" | "g" => {
                                        g = value;
                                        has_colors = true;
                                    }
                                    "blue" | "b" => {
                                        b = value;
                                        has_colors = true;
                                    }
                                    "alpha" | "a" => a = value,
                                    _ => {}
                                }
                            }
                            PlyProperty::List { count: _, item, .. } => {
                                let count: usize = tokens
                                    .next()
                                    .and_then(|token| token.parse::<f64>().ok())
                                    .unwrap_or(0.0)
                                    .max(0.0)
                                    as usize;
                                for _ in 0..count {
                                    let _ = (tokens.next(), item);
                                }
                            }
                        }
                    }
                    positions.push([x as f32, y as f32, z as f32]);
                    normals.push([nx as f32, ny as f32, nz as f32]);
                    uvs.push([u as f32, v as f32]);
                    colors.push([r as f32, g as f32, b as f32, a as f32]);
                } else {
                    for property in &element.properties {
                        match property {
                            PlyProperty::Scalar { .. } => {
                                let _ = tokens.next();
                            }
                            PlyProperty::List { count: _, item, .. } => {
                                let count: usize = tokens
                                    .next()
                                    .and_then(|token| token.parse::<f64>().ok())
                                    .unwrap_or(0.0)
                                    .max(0.0)
                                    as usize;
                                for _ in 0..count {
                                    let _ = (tokens.next(), item);
                                }
                            }
                        }
                    }
                }
            }
        }
    } else {
        let mut reader = PlyReader {
            bytes: &bytes[header_end..],
            offset: 0,
            format,
        };
        for element in &elements {
            for _ in 0..element.count {
                if element.name == "vertex" {
                    let mut x = 0.0f32;
                    let mut y = 0.0f32;
                    let mut z = 0.0f32;
                    let mut nx = 0.0f32;
                    let mut ny = 0.0f32;
                    let mut nz = 0.0f32;
                    let mut u = 0.0f32;
                    let mut v = 0.0f32;
                    let mut r = 1.0f32;
                    let mut g = 1.0f32;
                    let mut b = 1.0f32;
                    let mut a = 1.0f32;
                    for property in &element.properties {
                        match property {
                            PlyProperty::Scalar { name, kind } => {
                                let raw = reader.read_scalar(*kind).unwrap_or(0.0);
                                let value = ply_vertex_scalar(name, raw, *kind) as f32;
                                match name.as_str() {
                                    "x" => x = value,
                                    "y" => y = value,
                                    "z" => z = value,
                                    "nx" => {
                                        nx = value;
                                        has_normals = true;
                                    }
                                    "ny" => {
                                        ny = value;
                                        has_normals = true;
                                    }
                                    "nz" => {
                                        nz = value;
                                        has_normals = true;
                                    }
                                    "u" | "s" | "texture_u" => {
                                        u = value;
                                        has_uvs = true;
                                    }
                                    "v" | "t" | "texture_v" => {
                                        v = value;
                                        has_uvs = true;
                                    }
                                    "red" | "r" => {
                                        r = value;
                                        has_colors = true;
                                    }
                                    "green" | "g" => {
                                        g = value;
                                        has_colors = true;
                                    }
                                    "blue" | "b" => {
                                        b = value;
                                        has_colors = true;
                                    }
                                    "alpha" | "a" => a = value,
                                    _ => {}
                                }
                            }
                            PlyProperty::List { count, item, .. } => {
                                let list_count =
                                    reader.read_scalar(*count).unwrap_or(0.0).max(0.0) as usize;
                                for _ in 0..list_count {
                                    let _ = reader.read_scalar(*item);
                                }
                            }
                        }
                    }
                    positions.push([x, y, z]);
                    normals.push([nx, ny, nz]);
                    uvs.push([u, v]);
                    colors.push([r, g, b, a]);
                } else if element.name == "face" {
                    for property in &element.properties {
                        match property {
                            PlyProperty::Scalar { kind, .. } => {
                                let _ = reader.read_scalar(*kind);
                            }
                            PlyProperty::List { count, item, .. } => {
                                let list_count =
                                    reader.read_scalar(*count).unwrap_or(0.0).max(0.0) as usize;
                                let mut face = Vec::with_capacity(list_count);
                                for _ in 0..list_count {
                                    let index =
                                        reader.read_scalar(*item).unwrap_or(0.0).max(0.0) as u32;
                                    face.push(index);
                                }
                                if face.len() >= 3 {
                                    for i in 1..face.len() - 1 {
                                        indices.extend([face[0], face[i], face[i + 1]]);
                                    }
                                }
                            }
                        }
                    }
                } else {
                    for property in &element.properties {
                        match property {
                            PlyProperty::Scalar { kind, .. } => {
                                let _ = reader.read_scalar(*kind);
                            }
                            PlyProperty::List { count, item, .. } => {
                                let list_count =
                                    reader.read_scalar(*count).unwrap_or(0.0).max(0.0) as usize;
                                for _ in 0..list_count {
                                    let _ = reader.read_scalar(*item);
                                }
                            }
                        }
                    }
                }
            }
        }
        // ASCII path never fills faces; read them separately below.
    }
    if format == PlyFormat::Ascii {
        // Re-scan for face elements (the loop above only consumed vertex lines).
        if elements.iter().any(|e| e.name == "face") {
            let text = String::from_utf8_lossy(&bytes[header_end..]);
            let mut tokens = text.split_whitespace();
            // Skip every token belonging to elements before faces.
            for element in &elements {
                for _ in 0..element.count {
                    if element.name == "face" {
                        for property in &element.properties {
                            match property {
                                PlyProperty::List { count: _, item, .. } => {
                                    let list_count = tokens
                                        .next()
                                        .and_then(|token| token.parse::<usize>().ok())
                                        .unwrap_or(0);
                                    let mut face = Vec::with_capacity(list_count);
                                    for _ in 0..list_count {
                                        let _ = item;
                                        if let Some(index) =
                                            tokens.next().and_then(|t| t.parse::<u32>().ok())
                                        {
                                            face.push(index);
                                        }
                                    }
                                    if face.len() >= 3 {
                                        for i in 1..face.len() - 1 {
                                            indices.extend([face[0], face[i], face[i + 1]]);
                                        }
                                    }
                                }
                                PlyProperty::Scalar { .. } => {
                                    let _ = tokens.next();
                                }
                            }
                        }
                    } else {
                        for property in &element.properties {
                            match property {
                                PlyProperty::Scalar { .. } => {
                                    let _ = tokens.next();
                                }
                                PlyProperty::List { count, item, .. } => {
                                    let _ = (count, item);
                                    let list_count = tokens
                                        .next()
                                        .and_then(|token| token.parse::<usize>().ok())
                                        .unwrap_or(0);
                                    for _ in 0..list_count {
                                        let _ = tokens.next();
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if positions.is_empty() {
        return Err("PLY file contains no vertices".to_owned());
    }
    let mut mesh = CpuMesh::new([0.78, 0.78, 0.78], 0.0, 0.6, 0.0);
    if !has_normals {
        normals.clear();
    }
    if !has_uvs {
        uvs.clear();
    }
    let color_slice = has_colors.then_some(colors.as_slice());
    if indices.is_empty() {
        warnings.push(diag(
            "PLY contains a point cloud without faces; points are drawn as small markers",
        ));
        let count = positions.len().min(MAX_CLOUD_POINTS);
        if count < positions.len() {
            warnings.push(diag(format!(
                "PLY point cloud was truncated to {MAX_CLOUD_POINTS} markers for rendering"
            )));
        }
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        for p in positions.iter().take(count) {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        let diagonal =
            ((max[0] - min[0]).powi(2) + (max[1] - min[1]).powi(2) + (max[2] - min[2]).powi(2))
                .sqrt();
        let radius = (diagonal * 0.002).max(1e-4);
        for position in positions.iter().take(count) {
            let cx = position[0];
            let cy = position[1];
            let cz = position[2];
            let offsets = [
                ([radius, 0.0, 0.0], [-1.0, 0.0, 0.0]),
                ([-radius, 0.0, 0.0], [1.0, 0.0, 0.0]),
                ([0.0, radius, 0.0], [0.0, -1.0, 0.0]),
                ([0.0, -radius, 0.0], [0.0, 1.0, 0.0]),
                ([0.0, 0.0, radius], [0.0, 0.0, -1.0]),
                ([0.0, 0.0, -radius], [0.0, 0.0, 1.0]),
            ];
            let vertices =
                offsets.map(|(offset, _)| [cx + offset[0], cy + offset[1], cz + offset[2]]);
            let faces: [[u32; 3]; 8] = [
                [0, 2, 4],
                [2, 1, 4],
                [1, 3, 4],
                [3, 0, 4],
                [2, 0, 5],
                [1, 2, 5],
                [3, 1, 5],
                [0, 3, 5],
            ];
            let mut marker_positions = Vec::with_capacity(24);
            let mut marker_normals = Vec::with_capacity(24);
            let marker_indices: Vec<u32> = (0..24).collect();
            for face in faces {
                let a = Vec3(vertices[face[0] as usize]);
                let b = Vec3(vertices[face[1] as usize]);
                let c = Vec3(vertices[face[2] as usize]);
                let n = b.sub(a).cross(c.sub(a)).normalized().0;
                marker_positions.push(vertices[face[0] as usize]);
                marker_positions.push(vertices[face[1] as usize]);
                marker_positions.push(vertices[face[2] as usize]);
                marker_normals.extend([n, n, n]);
            }
            mesh.add_mesh(
                mat4_identity(),
                &marker_positions,
                &marker_normals,
                &[],
                &marker_indices,
            );
        }
    } else {
        mesh.add_mesh_colored(
            mat4_identity(),
            &positions,
            &normals,
            &uvs,
            color_slice,
            &indices,
        );
    }
    let mut out = Vec::new();
    if !mesh.vertices.is_empty() {
        out.push(mesh);
    }
    Ok(LoadedModel {
        meshes: Arc::new(out),
        warnings,
        has_animation: false,
    })
}

fn ply_vertex_scalar(name: &str, value: f64, kind: PlyType) -> f64 {
    let integral = matches!(
        kind,
        PlyType::Char
            | PlyType::UChar
            | PlyType::Short
            | PlyType::UShort
            | PlyType::Int
            | PlyType::UInt
    );
    match name {
        "red" | "green" | "blue" | "r" | "g" | "b" | "alpha" | "a" => {
            if integral {
                let max = match kind {
                    PlyType::UChar => 255.0,
                    PlyType::UShort => 65535.0,
                    _ => 255.0,
                };
                (value / max).clamp(0.0, 1.0)
            } else if value > 1.0 {
                (value / 255.0).clamp(0.0, 1.0)
            } else {
                value.clamp(0.0, 1.0)
            }
        }
        _ => value,
    }
}

// ---------------------------------------------------------------------------
// Inspection
// ---------------------------------------------------------------------------

/// Describe a model without rendering it: geometry totals, bounds, external
/// dependencies, animation and every importer warning.
pub(crate) fn inspect_model(path: &Path) -> Result<serde_json::Value, String> {
    let metadata = std::fs::metadata(path)
        .map_err(|e| format!("cannot read model {}: {e}", path.display()))?;
    let loaded = load_model_cached(path, 0.0, None)?;
    let mut vertex_count = 0usize;
    let mut triangle_count = 0usize;
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    let mut mesh_centers = Vec::new();
    for mesh in loaded.meshes.iter() {
        vertex_count += mesh.vertices.len();
        triangle_count += match mesh.topology {
            PrimitiveTopology3d::Triangles => mesh.indices.len() / 3,
            PrimitiveTopology3d::Lines => mesh.indices.len() / 2,
            PrimitiveTopology3d::Points => mesh.indices.len(),
        };
        let (mesh_min, mesh_max) = mesh.bounds();
        for i in 0..3 {
            min[i] = min[i].min(mesh_min[i]);
            max[i] = max[i].max(mesh_max[i]);
        }
        mesh_centers.push(mesh.center());
    }
    if vertex_count == 0 {
        min = [0.0; 3];
        max = [0.0; 3];
    }
    let format = file_extension(path);
    let mut extra = serde_json::Map::new();
    if CONVERTED_MODEL_EXTENSIONS.contains(&format.as_str()) {
        extra.insert(
            "converter".to_owned(),
            serde_json::json!("optional-blender-to-gltf"),
        );
    } else if USD_EXTENSIONS.contains(&format.as_str()) {
        extra.insert(
            "converter".to_owned(),
            serde_json::json!("built-in-usda-preview-surface"),
        );
    }
    if format == "gltf" || format == "glb" {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("cannot read model {}: {e}", path.display()))?;
        let json = gltf_parts(&bytes)
            .map(|(json, _)| json.to_vec())
            .unwrap_or(bytes);
        if let Ok(root) = serde_json::from_slice::<serde_json::Value>(&json) {
            extra.insert(
                "scenes".to_owned(),
                serde_json::json!(array_of(&root, "scenes").len()),
            );
            extra.insert(
                "nodes".to_owned(),
                serde_json::json!(array_of(&root, "nodes").len()),
            );
            extra.insert(
                "materials".to_owned(),
                serde_json::json!(array_of(&root, "materials").len()),
            );
            extra.insert(
                "textures".to_owned(),
                serde_json::json!(array_of(&root, "textures").len()),
            );
            extra.insert(
                "images".to_owned(),
                serde_json::json!(array_of(&root, "images").len()),
            );
            extra.insert(
                "animations".to_owned(),
                serde_json::json!(array_of(&root, "animations").len()),
            );
            extra.insert(
                "skins".to_owned(),
                serde_json::json!(array_of(&root, "skins").len()),
            );
            extra.insert(
                "cameras".to_owned(),
                serde_json::json!(array_of(&root, "cameras").len()),
            );
            let extensions_used = string_array(&root, "extensionsUsed");
            let unsupported: Vec<String> = extensions_used
                .iter()
                .filter(|extension| !supported_gltf_extension(extension))
                .cloned()
                .collect();
            extra.insert(
                "extensions_used".to_owned(),
                serde_json::json!(extensions_used),
            );
            extra.insert(
                "unsupported_extensions".to_owned(),
                serde_json::json!(unsupported),
            );
            let mut dependencies = Vec::new();
            for key in ["buffers", "images"] {
                for entry in array_of(&root, key) {
                    if let Some(uri) = entry.get("uri").and_then(|v| v.as_str())
                        && !uri.starts_with("data:")
                    {
                        let present =
                            resolve_external(path.parent().unwrap_or_else(|| Path::new(".")), uri)
                                .is_ok();
                        dependencies.push(serde_json::json!({
                            "uri": uri,
                            "kind": key,
                            "present": present,
                        }));
                    }
                }
            }
            extra.insert("dependencies".to_owned(), serde_json::json!(dependencies));
        }
    }
    if format == "obj" {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let mut dependencies = Vec::new();
        if let Ok(text) = std::fs::read_to_string(path) {
            for line in text.lines() {
                if let Some(rest) = line.trim_start().strip_prefix("mtllib ") {
                    let name = rest.trim();
                    let present = resolve_external(parent, name).is_ok();
                    dependencies.push(serde_json::json!({
                        "uri": name,
                        "kind": "mtllib",
                        "present": present,
                    }));
                }
            }
        }
        extra.insert("dependencies".to_owned(), serde_json::json!(dependencies));
    }
    Ok(serde_json::json!({
        "path": path.display().to_string(),
        "format": format,
        "bytes": metadata.len(),
        "meshes": loaded.meshes.len(),
        "vertices": vertex_count,
        "triangles": triangle_count,
        "bounds": {
            "min": min,
            "max": max,
            "size": [max[0] - min[0], max[1] - min[1], max[2] - min[2]],
        },
        "animated": loaded.has_animation,
        "warnings": loaded.warnings,
        "details": serde_json::Value::Object(extra),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn animated_gltf_reuses_static_parse_across_ten_timestamps() {
        let scratch = or_scratch::Scratch::new("gltf-static-parse");
        let path = fixture_gltf(scratch.path(), false);
        let before = gltf_static_parse_count(&path);
        let mut first_z = None;
        let mut last_z = None;
        for index in 0..10 {
            let time_ms = index as f64 * 100.0;
            let model = load_model_cached(&path, time_ms, None).unwrap();
            let z = model.meshes[0].vertices[0].position[2];
            if index == 0 {
                first_z = Some(z);
            }
            last_z = Some(z);
        }
        // Per-fixture parse count: this lane's own fixture is parsed at most
        // once regardless of what other lanes parse in parallel (the shared
        // eight-entry cache can evict entries, which is not this claim).
        let after = gltf_static_parse_count(&path);
        assert!(
            after.saturating_sub(before) <= 1,
            "static glTF parse must not repeat per frame: {} parses",
            after.saturating_sub(before)
        );
        assert_ne!(first_z, last_z, "pose evaluation must follow time");
    }

    fn write_red_png(path: &Path) {
        image::save_buffer(path, &[255, 0, 0, 255], 1, 1, image::ColorType::Rgba8).unwrap();
    }

    struct BinWriter {
        bytes: Vec<u8>,
    }

    impl BinWriter {
        fn new() -> Self {
            Self { bytes: Vec::new() }
        }
        fn align(&mut self) {
            while !self.bytes.len().is_multiple_of(4) {
                self.bytes.push(0);
            }
        }
        fn push_f32s(&mut self, values: &[[f32; 3]]) -> (usize, usize) {
            self.align();
            let offset = self.bytes.len();
            for value in values {
                for component in value {
                    self.bytes.extend_from_slice(&component.to_le_bytes());
                }
            }
            (offset, self.bytes.len() - offset)
        }
        fn push_vec2s(&mut self, values: &[[f32; 2]]) -> (usize, usize) {
            self.align();
            let offset = self.bytes.len();
            for value in values {
                for component in value {
                    self.bytes.extend_from_slice(&component.to_le_bytes());
                }
            }
            (offset, self.bytes.len() - offset)
        }
        fn push_vec4s(&mut self, values: &[[f32; 4]]) -> (usize, usize) {
            self.align();
            let offset = self.bytes.len();
            for value in values {
                for component in value {
                    self.bytes.extend_from_slice(&component.to_le_bytes());
                }
            }
            (offset, self.bytes.len() - offset)
        }
        fn push_u16s(&mut self, values: &[u16]) -> (usize, usize) {
            self.align();
            let offset = self.bytes.len();
            for value in values {
                self.bytes.extend_from_slice(&value.to_le_bytes());
            }
            (offset, self.bytes.len() - offset)
        }
        fn push_floats(&mut self, values: &[f32]) -> (usize, usize) {
            self.align();
            let offset = self.bytes.len();
            for value in values {
                self.bytes.extend_from_slice(&value.to_le_bytes());
            }
            (offset, self.bytes.len() - offset)
        }
    }

    fn fixture_gltf(dir: &Path, missing_texture: bool) -> PathBuf {
        let quad_positions = [
            [-1.0, -1.0, 0.0],
            [1.0, -1.0, 0.0],
            [1.0, 1.0, 0.0],
            [-1.0, 1.0, 0.0],
        ];
        let strip_positions = [
            [3.0, -1.0, 0.0],
            [4.0, -1.0, 0.0],
            [3.0, 1.0, 0.0],
            [4.0, 1.0, 0.0],
        ];
        let normals = [[0.0, 0.0, 1.0]; 4];
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let colors = [[1.0, 0.5, 0.25, 1.0]; 4];
        let indices = [0u16, 1, 2, 0, 2, 3];
        let times = [0.0f32, 1.0];
        let translations = [[1.0, 0.0, 0.0], [1.0, 0.0, 2.0]];
        let mut bin = BinWriter::new();
        let (quad_pos_off, quad_pos_len) = bin.push_f32s(&quad_positions);
        let (quad_norm_off, quad_norm_len) = bin.push_f32s(&normals);
        let (quad_uv_off, quad_uv_len) = bin.push_vec2s(&uvs);
        let (quad_col_off, quad_col_len) = bin.push_vec4s(&colors);
        let (index_off, index_len) = bin.push_u16s(&indices);
        let (strip_pos_off, strip_pos_len) = bin.push_f32s(&strip_positions);
        let (times_off, times_len) = bin.push_floats(&times);
        let (trans_off, trans_len) = bin.push_f32s(&translations);
        let png_path = dir.join("red.png");
        write_red_png(&png_path);
        if missing_texture {
            let _ = std::fs::remove_file(&png_path);
        }
        let bin_path = dir.join("mesh.bin");
        std::fs::write(&bin_path, &bin.bytes).unwrap();
        let image_uri = if missing_texture {
            "missing.png"
        } else {
            "red.png"
        };
        let document = json!({
            "asset": {"version": "2.0"},
            "extensionsUsed": ["KHR_materials_variants"],
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [
                {
                    "matrix": [1,0,0,0, 0,1,0,0, 0,0,1,0, 0,2,0,1],
                    "children": [1]
                },
                {"translation": [1,0,0], "mesh": 0}
            ],
            "meshes": [{
                "primitives": [
                    {
                        "attributes": {
                            "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2, "COLOR_0": 4
                        },
                        "indices": 3,
                        "material": 0
                    },
                    {
                        "attributes": {"POSITION": 5, "NORMAL": 1},
                        "mode": 5
                    },
                    {
                        "attributes": {"POSITION": 0},
                        "extensions": {"KHR_draco_mesh_compression": {"bufferView": 0}},
                        "material": 0
                    }
                ]
            }],
            "materials": [{
                "pbrMetallicRoughness": {
                    "baseColorFactor": [0.8, 0.6, 0.4, 0.75],
                    "baseColorTexture": {"index": 0},
                    "metallicFactor": 0.2,
                    "roughnessFactor": 0.3
                },
                "emissiveFactor": [0.1, 0.2, 0.3],
                "emissiveTexture": {"index": 0},
                "normalTexture": {"index": 0, "scale": 0.8},
                "alphaMode": "BLEND",
                "doubleSided": true,
                "extensions": {"KHR_materials_emissive_strength": {"emissiveStrength": 2.5}}
            }],
            "textures": [{"source": 0}],
            "images": [{"uri": image_uri}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3", "min": [-1,-1,0], "max": [1,1,0]},
                {"bufferView": 1, "componentType": 5126, "count": 4, "type": "VEC3"},
                {"bufferView": 2, "componentType": 5126, "count": 4, "type": "VEC2"},
                {"bufferView": 3, "componentType": 5123, "count": 6, "type": "SCALAR"},
                {"bufferView": 4, "componentType": 5126, "count": 4, "type": "VEC4"},
                {"bufferView": 5, "componentType": 5126, "count": 4, "type": "VEC3"},
                {"bufferView": 6, "componentType": 5126, "count": 2, "type": "SCALAR"},
                {"bufferView": 7, "componentType": 5126, "count": 2, "type": "VEC3"}
            ],
            "bufferViews": [
                {"buffer": 0, "byteOffset": quad_pos_off, "byteLength": quad_pos_len},
                {"buffer": 0, "byteOffset": quad_norm_off, "byteLength": quad_norm_len},
                {"buffer": 0, "byteOffset": quad_uv_off, "byteLength": quad_uv_len},
                {"buffer": 0, "byteOffset": index_off, "byteLength": index_len},
                {"buffer": 0, "byteOffset": quad_col_off, "byteLength": quad_col_len},
                {"buffer": 0, "byteOffset": strip_pos_off, "byteLength": strip_pos_len},
                {"buffer": 0, "byteOffset": times_off, "byteLength": times_len},
                {"buffer": 0, "byteOffset": trans_off, "byteLength": trans_len}
            ],
            "buffers": [{"uri": "mesh.bin", "byteLength": bin.bytes.len()}],
            "animations": [{
                "samplers": [{"input": 6, "output": 7, "interpolation": "LINEAR"}],
                "channels": [{"sampler": 0, "target": {"node": 1, "path": "translation"}}]
            }]
        });
        let path = dir.join("tree.gltf");
        std::fs::write(&path, serde_json::to_string_pretty(&document).unwrap()).unwrap();
        path
    }

    #[test]
    fn animated_model_cache_hits_by_identity_and_time() {
        let scratch = or_scratch::Scratch::new("gltf-model-cache");
        let path = fixture_gltf(scratch.path(), false);
        let first = load_model_cached(&path, 0.0, None).unwrap();
        let again = load_model_cached(&path, 0.0, None).unwrap();
        assert!(
            Arc::ptr_eq(&first.meshes, &again.meshes),
            "same time hits the cache"
        );
        let later = load_model_cached(&path, 500.0, None).unwrap();
        assert!(later.has_animation);
        assert!(!Arc::ptr_eq(&first.meshes, &later.meshes));
    }

    #[test]
    fn gltf_external_dependencies_matrix_animation_and_materials() {
        let scratch = or_scratch::Scratch::new("gltf-fixture");
        let path = fixture_gltf(scratch.path(), false);
        let model = load_model_uncached(&path, 0.0, None).unwrap();
        assert_eq!(model.meshes.len(), 2, "Draco primitive must be skipped");
        assert!(model.has_animation);
        assert!(
            model
                .warnings
                .iter()
                .any(|w| w.contains("KHR_materials_variants"))
        );
        assert!(model.warnings.iter().any(|w| w.contains("Draco")));
        let textured = &model.meshes[0];
        assert!(textured.base_texture.is_some(), "external PNG must load");
        assert_eq!(textured.alpha_mode, BlendMode3d::Blend);
        assert!((textured.alpha - 0.75).abs() < 1e-6);
        assert!(textured.double_sided);
        assert!((textured.metallic - 0.2).abs() < 1e-6);
        assert!((textured.roughness - 0.3).abs() < 1e-6);
        assert!((textured.emissive_strength - 2.5).abs() < 1e-6);
        assert!(textured.normal_texture.is_some());
        assert!(textured.emissive_texture.is_some());
        assert_eq!(textured.vertices.len(), 4);
        assert_eq!(textured.indices.len(), 6);
        assert!((textured.vertices[0].color[1] - 0.5).abs() < 1e-6);
        let strip = &model.meshes[1];
        // glTF default material is metallic 1, roughness 1.
        assert!((strip.metallic - 1.0).abs() < 1e-6);
        assert!((strip.roughness - 1.0).abs() < 1e-6);
        assert_eq!(
            strip.indices.len(),
            6,
            "strip of four vertices is two triangles"
        );

        let (min0, max0) = (
            model
                .meshes
                .iter()
                .map(|m| m.bounds().0[2])
                .fold(f32::MAX, f32::min),
            model
                .meshes
                .iter()
                .map(|m| m.bounds().1[0])
                .fold(f32::MIN, f32::max),
        );
        assert!(
            (min0 - 0.0).abs() < 1e-4,
            "matrix translation + child kept z at 0"
        );
        assert!(
            (max0 - 5.0).abs() < 1e-4,
            "child x translation kept x in 0..5"
        );
        let model_mid = load_model_uncached(&path, 500.0, None).unwrap();
        let mid_z = model_mid
            .meshes
            .iter()
            .map(|m| m.bounds().0[2])
            .fold(f32::MAX, f32::min);
        assert!(
            (mid_z - 1.0).abs() < 1e-3,
            "animation should move the node to z=1, got {mid_z}"
        );
        let model_end = load_model_uncached(&path, 1000.0, None).unwrap();
        let end_z = model_end
            .meshes
            .iter()
            .map(|m| m.bounds().1[2])
            .fold(f32::MIN, f32::max);
        assert!((end_z - 2.0).abs() < 1e-3, "animation end z=2, got {end_z}");
    }

    #[test]
    fn gltf_missing_texture_is_reported_not_silent() {
        let scratch = or_scratch::Scratch::new("gltf-missing");
        let path = fixture_gltf(scratch.path(), true);
        let model = load_model_uncached(&path, 0.0, None).unwrap();
        assert!(model.meshes[0].base_texture.is_none());
        assert!(
            model
                .warnings
                .iter()
                .any(|warning| warning.contains("missing.png"))
        );
        let info = inspect_model(&path).unwrap();
        let dependencies = info["details"]["dependencies"].as_array().unwrap();
        assert!(dependencies.iter().any(|d| d["present"] == false));
    }

    #[test]
    fn glb_embeds_image_in_bin_chunk() {
        let scratch = or_scratch::Scratch::new("glb-embedded");
        let dir = scratch.path();
        let quad = [[-1.0f32, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0]];
        let normals = [[0.0f32, 0.0, 1.0]; 3];
        let mut bin = Vec::new();
        for p in quad.iter().chain(normals.iter()) {
            for c in p {
                bin.extend_from_slice(&c.to_le_bytes());
            }
        }
        let png_offset = bin.len();
        bin.extend_from_slice(&[137, 80, 78, 71]);
        let png = {
            let png_path = dir.join("probe.png");
            write_red_png(&png_path);
            let bytes = std::fs::read(&png_path).unwrap();
            let _ = std::fs::remove_file(&png_path);
            bytes
        };
        bin.truncate(png_offset);
        bin.extend_from_slice(&png);
        let json = json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1}, "material": 0}]}],
            "materials": [{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicFactor": 0.0, "roughnessFactor": 0.5}}],
            "textures": [{"source": 0}],
            "images": [{"bufferView": 2, "mimeType": "image/png"}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"}
            ],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 36},
                {"buffer": 0, "byteOffset": png_offset, "byteLength": png.len()}
            ],
            "buffers": [{"byteLength": bin.len()}]
        });
        let json_bytes = serde_json::to_vec(&json).unwrap();
        let mut glb = Vec::new();
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
        glb.extend_from_slice(&(total as u32).to_le_bytes());
        glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        glb.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
        glb.extend_from_slice(&json_bytes);
        glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        glb.extend_from_slice(&0x004E_4942u32.to_le_bytes());
        glb.extend_from_slice(&bin);
        let path = dir.join("embedded.glb");
        std::fs::write(&path, glb).unwrap();
        let model = load_model_uncached(&path, 0.0, None).unwrap();
        assert_eq!(model.meshes.len(), 1);
        assert!(model.meshes[0].base_texture.is_some());
        assert_eq!(model.meshes[0].indices.len(), 3);
        assert!((model.meshes[0].metallic - 0.0).abs() < 1e-6);
    }

    #[test]
    fn obj_mtl_resolves_texture_and_materials() {
        let scratch = or_scratch::Scratch::new("obj-fixture");
        let dir = scratch.path();
        write_red_png(&dir.join("paint.png"));
        std::fs::write(
            dir.join("mat.mtl"),
            "newmtl red\nKd 0.5 0.25 0.125\nd 0.5\nPr 0.35\nPm 0.6\nmap_Kd paint.png\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("shape.obj"),
            "mtllib mat.mtl\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\nusemtl red\nf 1/1/1 2/2/1 3/3/1\nf 1/1/1 3/3/1 4/4/1\n",
        )
        .unwrap();
        let model = load_model_uncached(&dir.join("shape.obj"), 0.0, None).unwrap();
        assert_eq!(model.meshes.len(), 1);
        let mesh = &model.meshes[0];
        assert_eq!(mesh.indices.len(), 6);
        assert!(mesh.base_texture.is_some());
        assert!(mesh.alpha < 1.0 && mesh.alpha > 0.49);
        assert!((mesh.metallic - 0.6).abs() < 1e-6);
        assert!((mesh.roughness - 0.35).abs() < 1e-6);
        assert!(mesh.color[0] > mesh.color[1]);
    }

    #[test]
    fn stl_ascii_and_binary_load() {
        let scratch = or_scratch::Scratch::new("stl-fixture");
        let dir = scratch.path();
        let ascii = dir.join("tri.stl");
        std::fs::write(
            &ascii,
            "solid tri\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid tri\n",
        )
        .unwrap();
        let model = load_model_uncached(&ascii, 0.0, None).unwrap();
        assert_eq!(model.meshes.len(), 1);
        assert_eq!(model.meshes[0].indices.len(), 3);

        let binary = dir.join("bin.stl");
        let mut bytes = vec![0u8; 80];
        bytes.extend_from_slice(&2u32.to_le_bytes());
        for z in [0.0f32, 1.0] {
            // normal, then three vertices
            for value in [0.0f32, 0.0, 1.0] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            for value in [0.0f32, 0.0, z, 1.0, 0.0, z, 0.0, 1.0, z] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            bytes.extend_from_slice(&0u16.to_le_bytes());
        }
        std::fs::write(&binary, bytes).unwrap();
        let model = load_model_uncached(&binary, 0.0, None).unwrap();
        assert_eq!(model.meshes[0].indices.len(), 6);
    }

    #[test]
    fn ply_ascii_faces_colors_and_point_cloud() {
        let scratch = or_scratch::Scratch::new("ply-fixture");
        let dir = scratch.path();
        let with_faces = dir.join("mesh.ply");
        std::fs::write(
            &with_faces,
            "ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0 255 0 0\n1 0 0 0 255 0\n0 1 0 0 0 255\n3 0 1 2\n",
        )
        .unwrap();
        let model = load_model_uncached(&with_faces, 0.0, None).unwrap();
        assert_eq!(model.meshes[0].indices.len(), 3);
        assert!((model.meshes[0].vertices[0].color[0] - 1.0).abs() < 1e-3);

        let cloud = dir.join("cloud.ply");
        std::fs::write(
            &cloud,
            "ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nend_header\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n",
        )
        .unwrap();
        let model = load_model_uncached(&cloud, 0.0, None).unwrap();
        assert!(!model.meshes.is_empty());
        assert!(
            model
                .warnings
                .iter()
                .any(|warning| warning.contains("point cloud"))
        );
    }

    fn write_gltf_file(dir: &Path, name: &str, mut document: Value, bin: &[u8]) -> PathBuf {
        let bin_name = format!("{name}.bin");
        std::fs::write(dir.join(&bin_name), bin).unwrap();
        document["buffers"] = json!([{"uri": bin_name, "byteLength": bin.len()}]);
        let path = dir.join(format!("{name}.gltf"));
        std::fs::write(&path, serde_json::to_string_pretty(&document).unwrap()).unwrap();
        path
    }

    #[test]
    fn gltf_skinning_follows_joint_animation_and_cancels_node_transform() {
        let scratch = or_scratch::Scratch::new("gltf-skin");
        let dir = scratch.path();
        let positions = [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let normals = [[0.0f32, 0.0, 1.0]; 3];
        let joints = [0u16; 12];
        let weights = [[0.0f32, 0.0, 0.0, 1.0]; 3];
        let identity = [
            1.0f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        let times = [0.0f32, 1.0];
        let translations = [[0.0f32, 0.0, 0.0], [2.0, 0.0, 0.0]];
        let mut bin = BinWriter::new();
        let (pos_off, pos_len) = bin.push_f32s(&positions);
        let (nrm_off, nrm_len) = bin.push_f32s(&normals);
        let (joint_off, joint_len) = bin.push_u16s(&joints);
        let (weight_off, weight_len) = bin.push_vec4s(&weights);
        let (ibm_off, ibm_len) = bin.push_floats(&identity);
        let (time_off, time_len) = bin.push_floats(&times);
        let (trans_off, trans_len) = bin.push_f32s(&translations);
        let document = json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0, 1]}],
            "nodes": [
                {"name": "joint"},
                {"mesh": 0, "skin": 0, "translation": [10.0, 0.0, 0.0]}
            ],
            "skins": [{"joints": [0], "inverseBindMatrices": 4}],
            "meshes": [{"primitives": [{
                "attributes": {"POSITION": 0, "NORMAL": 1, "JOINTS_0": 2, "WEIGHTS_0": 3}
            }]}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 2, "componentType": 5123, "count": 3, "type": "VEC4"},
                {"bufferView": 3, "componentType": 5126, "count": 3, "type": "VEC4"},
                {"bufferView": 4, "componentType": 5126, "count": 1, "type": "MAT4"},
                {"bufferView": 5, "componentType": 5126, "count": 2, "type": "SCALAR"},
                {"bufferView": 6, "componentType": 5126, "count": 2, "type": "VEC3"}
            ],
            "bufferViews": [
                {"buffer": 0, "byteOffset": pos_off, "byteLength": pos_len},
                {"buffer": 0, "byteOffset": nrm_off, "byteLength": nrm_len},
                {"buffer": 0, "byteOffset": joint_off, "byteLength": joint_len},
                {"buffer": 0, "byteOffset": weight_off, "byteLength": weight_len},
                {"buffer": 0, "byteOffset": ibm_off, "byteLength": ibm_len},
                {"buffer": 0, "byteOffset": time_off, "byteLength": time_len},
                {"buffer": 0, "byteOffset": trans_off, "byteLength": trans_len}
            ],
            "animations": [{
                "samplers": [{"input": 5, "output": 6, "interpolation": "LINEAR"}],
                "channels": [{"sampler": 0, "target": {"node": 0, "path": "translation"}}]
            }]
        });
        let path = write_gltf_file(dir, "skinned", document, &bin.bytes);
        let start = load_model_uncached(&path, 0.0, None).unwrap();
        assert!(start.has_animation);
        assert!(!start.warnings.iter().any(|w| w.contains("skinning")));
        let (min0, max0) = start.meshes[0].bounds();
        assert!(
            (min0[0] - 0.0).abs() < 1e-4,
            "node translation 10 must cancel: {min0:?}"
        );
        assert!((max0[0] - 1.0).abs() < 1e-4);
        let end = load_model_uncached(&path, 1000.0, None).unwrap();
        let (min1, max1) = end.meshes[0].bounds();
        assert!(
            (min1[0] - 2.0).abs() < 1e-3,
            "joint movement should shift +2: {min1:?}"
        );
        assert!((max1[0] - 3.0).abs() < 1e-3);
    }

    #[test]
    fn gltf_morph_target_weights_animate() {
        let scratch = or_scratch::Scratch::new("gltf-morph");
        let dir = scratch.path();
        let positions = [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let normals = [[0.0f32, 0.0, 1.0]; 3];
        let delta = [[0.0f32, 1.0, 0.0]; 3];
        let times = [0.0f32, 1.0];
        let weights = [0.0f32, 1.0];
        let mut bin = BinWriter::new();
        let (pos_off, pos_len) = bin.push_f32s(&positions);
        let (nrm_off, nrm_len) = bin.push_f32s(&normals);
        let (delta_off, delta_len) = bin.push_f32s(&delta);
        let (time_off, time_len) = bin.push_floats(&times);
        let (weight_off, weight_len) = bin.push_floats(&weights);
        let document = json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0}],
            "meshes": [{"weights": [0.0], "primitives": [{
                "attributes": {"POSITION": 0, "NORMAL": 1},
                "targets": [{"POSITION": 2}]
            }]}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 3, "componentType": 5126, "count": 2, "type": "SCALAR"},
                {"bufferView": 4, "componentType": 5126, "count": 2, "type": "SCALAR"}
            ],
            "bufferViews": [
                {"buffer": 0, "byteOffset": pos_off, "byteLength": pos_len},
                {"buffer": 0, "byteOffset": nrm_off, "byteLength": nrm_len},
                {"buffer": 0, "byteOffset": delta_off, "byteLength": delta_len},
                {"buffer": 0, "byteOffset": time_off, "byteLength": time_len},
                {"buffer": 0, "byteOffset": weight_off, "byteLength": weight_len}
            ],
            "animations": [{
                "samplers": [{"input": 3, "output": 4, "interpolation": "LINEAR"}],
                "channels": [{"sampler": 0, "target": {"node": 0, "path": "weights"}}]
            }]
        });
        let path = write_gltf_file(dir, "morph", document, &bin.bytes);
        let start = load_model_uncached(&path, 0.0, None).unwrap();
        let (_, max0) = start.meshes[0].bounds();
        assert!(
            (max0[1] - 1.0).abs() < 1e-4,
            "weight 0 keeps the base: {max0:?}"
        );
        let mid = load_model_uncached(&path, 500.0, None).unwrap();
        let (_, max_mid) = mid.meshes[0].bounds();
        assert!(
            (max_mid[1] - 1.5).abs() < 1e-3,
            "weight 0.5 adds 0.5: {max_mid:?}"
        );
        let end = load_model_uncached(&path, 1000.0, None).unwrap();
        let (_, max_end) = end.meshes[0].bounds();
        assert!(
            (max_end[1] - 2.0).abs() < 1e-3,
            "weight 1 adds 1.0: {max_end:?}"
        );
    }

    #[test]
    fn gltf_sparse_accessor_second_uv_tangent_and_texture_transform() {
        let scratch = or_scratch::Scratch::new("gltf-sparse-uv");
        let dir = scratch.path();
        write_red_png(&dir.join("red.png"));
        let positions = [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let zeros = [[0.0f32, 0.0, 0.0]; 3];
        let normals = [[0.0f32, 0.0, 1.0]; 3];
        let uv0 = [[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0]];
        let uv1 = [[0.25f32, 0.25], [0.5, 0.25], [0.25, 0.75]];
        let tangents = [[1.0f32, 0.0, 0.0, 1.0]; 3];
        let mut bin = BinWriter::new();
        let (zero_off, zero_len) = bin.push_f32s(&zeros);
        let (sparse_idx_off, sparse_idx_len) = bin.push_u16s(&[0, 1, 2]);
        let (sparse_val_off, sparse_val_len) = bin.push_f32s(&positions);
        let (nrm_off, nrm_len) = bin.push_f32s(&normals);
        let (uv0_off, uv0_len) = bin.push_vec2s(&uv0);
        let (uv1_off, uv1_len) = bin.push_vec2s(&uv1);
        let (tan_off, tan_len) = bin.push_vec4s(&tangents);
        let document = json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [{
                "attributes": {
                    "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2,
                    "TEXCOORD_1": 3, "TANGENT": 4
                },
                "material": 0
            }]}],
            "materials": [{
                "pbrMetallicRoughness": {
                    "baseColorTexture": {
                        "index": 0,
                        "texCoord": 1,
                        "extensions": {"KHR_texture_transform": {
                            "offset": [0.1, 0.2],
                            "scale": [2.0, 3.0],
                            "rotation": 0.5
                        }}
                    }
                }
            }],
            "textures": [{"source": 0}],
            "images": [{"uri": "red.png"}],
            "accessors": [
                {
                    "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
                    "sparse": {
                        "count": 3,
                        "indices": {"bufferView": 1, "componentType": 5123},
                        "values": {"bufferView": 2}
                    }
                },
                {"bufferView": 3, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 4, "componentType": 5126, "count": 3, "type": "VEC2"},
                {"bufferView": 5, "componentType": 5126, "count": 3, "type": "VEC2"},
                {"bufferView": 6, "componentType": 5126, "count": 3, "type": "VEC4"}
            ],
            "bufferViews": [
                {"buffer": 0, "byteOffset": zero_off, "byteLength": zero_len},
                {"buffer": 0, "byteOffset": sparse_idx_off, "byteLength": sparse_idx_len},
                {"buffer": 0, "byteOffset": sparse_val_off, "byteLength": sparse_val_len},
                {"buffer": 0, "byteOffset": nrm_off, "byteLength": nrm_len},
                {"buffer": 0, "byteOffset": uv0_off, "byteLength": uv0_len},
                {"buffer": 0, "byteOffset": uv1_off, "byteLength": uv1_len},
                {"buffer": 0, "byteOffset": tan_off, "byteLength": tan_len}
            ]
        });
        let path = write_gltf_file(dir, "sparse", document, &bin.bytes);
        let model = load_model_uncached(&path, 0.0, None).unwrap();
        assert!(
            !model.warnings.iter().any(|w| w.contains("sparse")
                || w.contains("TEXCOORD_1")
                || w.contains("texture_transform")),
            "supported features should not warn: {:?}",
            model.warnings
        );
        let mesh = &model.meshes[0];
        assert!((mesh.vertices[1].position[0] - 1.0).abs() < 1e-5);
        assert!((mesh.vertices[2].position[1] - 1.0).abs() < 1e-5);
        assert!((mesh.vertices[0].uv2[0] - 0.25).abs() < 1e-5);
        assert!((mesh.vertices[1].uv2[0] - 0.5).abs() < 1e-5);
        assert!(mesh.has_tangents);
        assert!((mesh.vertices[0].tangent[0] - 1.0).abs() < 1e-5);
        let slot = mesh.texture_slots[0];
        assert_eq!(slot.uv_set, 1);
        assert!((slot.offset[0] - 0.1).abs() < 1e-6);
        assert!((slot.offset[1] - 0.2).abs() < 1e-6);
        assert!((slot.scale[0] - 2.0).abs() < 1e-6);
        assert!((slot.scale[1] - 3.0).abs() < 1e-6);
        assert!((slot.rotation - 0.5).abs() < 1e-6);
        assert!(mesh.base_texture.is_some());
    }

    #[test]
    fn gltf_points_and_lines_keep_their_topology() {
        let scratch = or_scratch::Scratch::new("gltf-lines");
        let dir = scratch.path();
        let positions = [
            [0.0f32, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ];
        let indices = [0u16, 1, 2, 3];
        let mut bin = BinWriter::new();
        let (pos_off, pos_len) = bin.push_f32s(&positions);
        let (idx_off, idx_len) = bin.push_u16s(&indices);
        let document = json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [
                {"attributes": {"POSITION": 0}, "indices": 1, "mode": 1},
                {"attributes": {"POSITION": 0}, "indices": 1, "mode": 3},
                {"attributes": {"POSITION": 0}, "mode": 0}
            ]}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5123, "count": 4, "type": "SCALAR"}
            ],
            "bufferViews": [
                {"buffer": 0, "byteOffset": pos_off, "byteLength": pos_len},
                {"buffer": 0, "byteOffset": idx_off, "byteLength": idx_len}
            ]
        });
        let path = write_gltf_file(dir, "lines", document, &bin.bytes);
        let model = load_model_uncached(&path, 0.0, None).unwrap();
        assert_eq!(model.meshes.len(), 3);
        assert_eq!(model.meshes[0].topology, PrimitiveTopology3d::Lines);
        assert_eq!(model.meshes[0].indices.len(), 4);
        assert_eq!(model.meshes[1].topology, PrimitiveTopology3d::Lines);
        assert_eq!(model.meshes[1].indices.len(), 6);
        assert_eq!(model.meshes[2].topology, PrimitiveTopology3d::Points);
        assert_eq!(model.meshes[2].indices.len(), 4);
        assert!(model.warnings.is_empty(), "{:?}", model.warnings);
    }

    #[test]
    fn obj_smoothing_groups_lines_and_points_are_imported() {
        let scratch = or_scratch::Scratch::new("obj-smooth-lines");
        let path = scratch.path().join("mesh.obj");
        std::fs::write(
            &path,
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\ns 1\nf 1 2 4\nf 1 4 3\ns off\nf 1 2 3\nl 1 2\np 1 2 3 4\n",
        )
        .unwrap();
        let model = load_model_uncached(&path, 0.0, None).unwrap();
        let triangles = model
            .meshes
            .iter()
            .find(|mesh| mesh.topology == PrimitiveTopology3d::Triangles)
            .expect("triangle group");
        assert_eq!(triangles.indices.len() / 3, 3);
        assert!(
            triangles
                .vertices
                .iter()
                .all(|vertex| Vec3(vertex.normal).len() > 0.5)
        );
        let lines = model
            .meshes
            .iter()
            .find(|mesh| mesh.topology == PrimitiveTopology3d::Lines)
            .expect("line group");
        assert_eq!(lines.indices.len(), 2);
        let points = model
            .meshes
            .iter()
            .find(|mesh| mesh.topology == PrimitiveTopology3d::Points)
            .expect("point group");
        assert_eq!(points.indices.len(), 4);
        assert!(model.warnings.is_empty(), "{:?}", model.warnings);
    }

    fn usda_cube() -> &'static str {
        r#"#usda 1.0
(
    defaultPrim = "World"
)

def Xform "World"
{
    def Mesh "Cube"
    {
        int[] faceVertexCounts = [4, 4, 4, 4, 4, 4]
        int[] faceVertexIndices = [0, 1, 3, 2, 4, 5, 7, 6, 0, 4, 6, 2, 1, 3, 7, 5, 0, 1, 5, 4, 2, 3, 7, 6]
        point3f[] points = [(-1, -1, -1), (1, -1, -1), (-1, 1, -1), (1, 1, -1), (-1, -1, 1), (1, -1, 1), (-1, 1, 1), (1, 1, 1)]
        uniform token subdivisionScheme = "none"
        rel material:binding = </World/Looks/Mat>
    }

    def Scope "Looks"
    {
        def Material "Mat"
        {
            token outputs:surface.connect = </World/Looks/Mat/PreviewSurface.outputs:surface>

            def Shader "PreviewSurface"
            {
                uniform token info:id = "UsdPreviewSurface"
                color3f inputs:diffuseColor = (0.8, 0.2, 0.1)
                float inputs:metallic = 0.3
                float inputs:roughness = 0.4
                token outputs:surface
            }
        }
    }
}
"#
    }

    fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, data) in entries {
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
        }
        out
    }

    #[test]
    fn usda_and_usdz_import_mesh_material_and_transforms() {
        let scratch = or_scratch::Scratch::new("usd-import");
        let dir = scratch.path();
        let usda_path = dir.join("cube.usda");
        std::fs::write(&usda_path, usda_cube()).unwrap();
        let model = load_model_uncached(&usda_path, 0.0, None).unwrap();
        assert_eq!(model.meshes.len(), 1);
        assert_eq!(model.meshes[0].indices.len() / 3, 12);
        assert!((model.meshes[0].color[0] - 0.8).abs() < 1e-5);
        assert!((model.meshes[0].color[1] - 0.2).abs() < 1e-5);
        assert!((model.meshes[0].metallic - 0.3).abs() < 1e-5);
        assert!((model.meshes[0].roughness - 0.4).abs() < 1e-5);
        let (min, max) = model.meshes[0].bounds();
        assert!((min[0] + 1.0).abs() < 1e-4);
        assert!((max[1] - 1.0).abs() < 1e-4);
        assert!(model.warnings.is_empty(), "{:?}", model.warnings);

        let usdz_path = dir.join("cube.usdz");
        let zip = stored_zip(&[("cube.usda", usda_cube().as_bytes())]);
        std::fs::write(&usdz_path, zip).unwrap();
        let zipped = load_model_uncached(&usdz_path, 0.0, None).unwrap();
        assert_eq!(zipped.meshes.len(), 1);
        assert_eq!(zipped.meshes[0].indices.len() / 3, 12);

        let binary_usdz = dir.join("binary.usdz");
        let zip = stored_zip(&[("cube.usdc", b"PXR-USDC fake")]);
        std::fs::write(&binary_usdz, zip).unwrap();
        let error = match load_model_uncached(&binary_usdz, 0.0, None) {
            Ok(_) => panic!("binary USDZ should be rejected"),
            Err(error) => error,
        };
        assert!(error.contains("USDC"), "{error}");
        let usdc = dir.join("cube.usdc");
        std::fs::write(&usdc, b"PXR-USDC fake").unwrap();
        let error = match load_model_uncached(&usdc, 0.0, None) {
            Ok(_) => panic!("binary USDC should be rejected"),
            Err(error) => error,
        };
        assert!(error.contains("USDC"), "{error}");
    }
}
