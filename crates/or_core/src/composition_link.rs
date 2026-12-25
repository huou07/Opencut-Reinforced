//! A rendered composition that remembers what it was rendered FROM.
//!
//! A generated clip is a media file. Once it reaches the timeline it is bytes: the
//! code, the scene or the project that produced it is gone, so an edit to the source
//! leaves the timeline showing the old render and nothing on screen says so. The only
//! way back is to find the source, render it again and import it again — and if the
//! source moved or the parameters were different, the timeline changes silently.
//!
//! A link fixes that by recording the four facts that make a render reproducible: the
//! source it came from, the parameters it used, the file it wrote, and a DIGEST of the
//! inputs. Staleness is then a comparison, not an opinion.

use crate::time::RationalTime;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// What a composition was generated from.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompositionSourceKind {
    /// A code file the MotionScene renderer executes.
    Code,
    /// A scene document the MotionScene renderer reads.
    Scene,
}

impl CompositionSourceKind {
    /// The word a person reads, and the word the CLI takes.
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Scene => "scene",
        }
    }

    /// Parses the CLI's spelling.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "code" => Some(Self::Code),
            "scene" => Some(Self::Scene),
            _ => None,
        }
    }
}

/// How a composition was rendered.
///
/// Recorded because it is an INPUT to the bytes: the same source at 24 fps is a
/// different file from the same source at 60, and a refresh that changed it would
/// change what the timeline shows while claiming to be up to date.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompositionRender {
    pub frame_rate_numerator: u32,
    pub frame_rate_denominator: u32,
    pub width: u32,
    pub height: u32,
}

impl CompositionRender {
    pub const DEFAULT: Self = Self {
        frame_rate_numerator: 30,
        frame_rate_denominator: 1,
        width: 1_920,
        height: 1_080,
    };

    pub fn is_valid(self) -> bool {
        self.frame_rate_numerator > 0
            && self.frame_rate_denominator > 0
            && self.width > 0
            && self.height > 0
            && self.width <= 7_680
            && self.height <= 7_680
    }

    /// The parameters as the digest reads them.
    fn digest_fields(self) -> String {
        format!(
            "{}:{}x{}@{}",
            self.width, self.height, self.frame_rate_numerator, self.frame_rate_denominator
        )
    }
}

/// One file a source reads, and the digest of what it held at render time.
///
/// A scene names image assets, and the renderer reads them from the scene's own
/// folder. Editing one of those files changes the picture without changing one byte
/// of the scene, so a digest over the scene alone stays equal and the row keeps
/// saying `current` about a render that no longer matches. This is the dependency
/// the old ledger could not see.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompositionDependency {
    /// Relative to the SOURCE's folder, which is where the renderer reads it from.
    path: String,
    /// What the file held when the render ran.
    digest: String,
}

impl CompositionDependency {
    /// Most dependencies one link may carry.
    pub const MAX_DEPENDENCIES: usize = 64;

    pub fn new(path: String, digest: String) -> Self {
        Self { path, digest }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The dependencies a source names, read beside it, refusing what the renderer refuses.
    ///
    /// Kept next to the rule rather than at each call site, because the CLI records a
    /// link and the refresh re-records it: two implementations of "which file counts"
    /// is how a refresh starts watching a file the record refused.
    ///
    /// A file that cannot be read is LEFT OUT rather than recorded with a digest of
    /// nothing: a missing dependency is not an input, and a link that recorded one would
    /// report the row missing over a scene the renderer would refuse for the same reason.
    pub fn read_beside(source: &std::path::Path, paths: &[String]) -> Vec<Self> {
        // One level, for a caller that already knows its list is complete.
        // `read_transitively` is the one the record and refresh paths use, because a
        // dependency can name its own.
        let base = source.parent().unwrap_or_else(|| std::path::Path::new("."));
        paths
            .iter()
            .filter(|path| Self::is_watchable(path))
            .filter_map(|path| {
                let bytes = std::fs::read(base.join(path)).ok()?;
                Some(Self::new(path.clone(), Self::digest_of(&bytes)))
            })
            .take(Self::MAX_DEPENDENCIES)
            .collect()
    }

    /// The dependencies a source names, plus what THOSE files name, walked to a bound.
    ///
    /// A scene's `assets[]` is one level. A code file's imports are not: `render.py`
    /// imports `palette.py`, which imports `timings.py`, and editing the third changes
    /// the picture while the first is byte-identical — so a link that watched only the
    /// file the person named would answer `current` about a render that no longer
    /// matches. That is a WRONG answer, not a missing one, which is why it is worth
    /// walking.
    ///
    /// The walk is bounded in BOTH directions the renderer bounds it: `MAX_DEPENDENCIES`
    /// files, and [`Self::MAX_DEPENDENCY_DEPTH`] levels, because an import graph is a
    /// graph and a cycle would otherwise be Walked until the file cap hid it. Each file
    /// is folded in once by its resolved path, so a diamond (`a` and `b` both importing
    /// `c`) records `c` once, and a cycle stops when it reaches a file it already has.
    ///
    /// What it does NOT do: decide which imports the language actually loads. It reads
    /// the names a file STATES — `use`/`mod` for Rust, `import`/`from` for Python — and
    /// resolves the ones that land on a file beside it. A name that resolves to a package
    /// or to nothing is left out, because no render read it.
    pub fn read_transitively(source: &std::path::Path, roots: &[String]) -> Vec<Self> {
        let base = source.parent().unwrap_or_else(|| std::path::Path::new("."));
        let mut collected: Vec<Self> = Vec::new();
        let mut seen: std::collections::BTreeSet<std::path::PathBuf> =
            std::collections::BTreeSet::new();
        // One queue of (path relative to the source, how deep), breadth first, so the cap
        // keeps the files NEAREST the source when a graph is wider than it.
        let mut queue: std::collections::VecDeque<(String, u8)> = roots
            .iter()
            .filter(|path| Self::is_watchable(path))
            .map(|path| (path.clone(), 0_u8))
            .collect();
        while let Some((path, depth)) = queue.pop_front() {
            if collected.len() >= Self::MAX_DEPENDENCIES {
                break;
            }
            let resolved = base.join(&path);
            let Ok(canonical) = resolved.canonicalize() else {
                continue;
            };
            if !seen.insert(canonical) {
                continue;
            }
            let Ok(bytes) = std::fs::read(&resolved) else {
                continue;
            };
            let imports = Self::imports_of(&bytes);
            collected.push(Self::new(path.clone(), Self::digest_of(&bytes)));
            if depth >= Self::MAX_DEPENDENCY_DEPTH {
                continue;
            }
            for named in imports {
                if !Self::is_watchable(&named) {
                    continue;
                }
                queue.push_back((named, depth + 1));
            }
        }
        collected
    }

    /// How far from the source a transitive dependency is still recorded.
    ///
    /// Three levels reaches `render.py` → `palette.py` → `timings.py`, which is what a
    /// person writes by hand. A deeper graph is not refused; it is simply not claimed,
    /// and the row's own count says how many files were watched.
    pub const MAX_DEPENDENCY_DEPTH: u8 = 3;

    /// The files a source's text NAMES, relative to the source's own folder.
    ///
    /// Deliberately a text scan rather than a parser: this asks "which sibling files does
    /// this file mention", and a language's own loader is the only thing that could
    /// answer it exactly. Being conservative is the point — a name that does not land on
    /// an existing file beside the source is dropped by the caller, so a wrong guess
    /// costs nothing and a missed import is what the bound is for.
    fn imports_of(bytes: &[u8]) -> Vec<String> {
        let Ok(text) = std::str::from_utf8(bytes) else {
            return Vec::new();
        };
        let mut names = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with("//") || line.starts_with('#') {
                continue;
            }
            let stripped = line.strip_prefix("from ").or_else(|| {
                // `import a, b as c` and `import a` both name the FIRST module; the rest
                // are aliases of the same statement.
                line.strip_prefix("import ")
            });
            let Some(rest) = stripped else {
                // Rust: `mod palette;` and `use palette::…;`
                for prefix in ["mod ", "pub mod ", "use ", "pub use "] {
                    if let Some(rest) = line.strip_prefix(prefix) {
                        names.extend(Self::pythonish(rest));
                    }
                }
                continue;
            };
            names.extend(Self::pythonish(rest));
        }
        names
    }

    /// Turns the tail of an import statement into candidate relative file names.
    fn pythonish(rest: &str) -> Vec<String> {
        let head = rest
            .split(|c: char| c.is_whitespace() || c == ';' || c == ',' || c == ':')
            .find(|part| !part.is_empty())
            .unwrap_or("");
        if head.is_empty() || head.starts_with('{') || head.starts_with('"') {
            return Vec::new();
        }
        let dotted = head.replace("::", "/").replace('.', "/");
        let mut candidates = Vec::new();
        for extension in ["py", "rs"] {
            candidates.push(format!("{dotted}.{extension}"));
            candidates.push(format!("{dotted}/mod.{extension}"));
        }
        candidates
    }

    /// A digest of one dependency file's bytes.
    ///
    /// The same FNV-1a the source digest uses, without the render parameters: a file
    /// an asset was rendered FROM does not care what frame rate the render used.
    pub fn digest_of(bytes: &[u8]) -> String {
        const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0000_0100_0000_01b3;
        let mut hash = OFFSET;
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(PRIME);
        }
        format!("{hash:016x}")
    }

    /// Whether a scene may name this path as an asset at all.
    ///
    /// The rule the render path applies, in the one place a reader can find it: a path the
    /// renderer refuses is not a dependency, because no render ever read it and watching
    /// it would make a row stale forever over a file nothing depends on.
    ///
    /// Absolute, rooted, a URL, or one that climbs out with `..`. The leading-backslash
    /// case is refused on EVERY host rather than only on the one whose path rules make it
    /// rooted: a ledger is portable, and a scene authored on Windows must not become
    /// watchable merely because it was opened on Linux, where the same string is an
    /// ordinary file name that the renderer then fails to find.
    pub fn is_watchable(path: &str) -> bool {
        let relative = std::path::Path::new(path);
        !path.is_empty()
            && !relative.is_absolute()
            && !relative.has_root()
            && !path.starts_with('\\')
            && !path.contains("://")
            && !relative
                .components()
                .any(|component| matches!(component, std::path::Component::ParentDir))
    }

    pub fn is_valid(&self) -> bool {
        !self.path.is_empty()
            && self.path.len() <= 512
            && self.digest.len() == 16
            && self
                .digest
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    }
}

/// One rendered composition and the facts that produced it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompositionLink {
    /// Stable across renders, so a refresh updates one row instead of adding another.
    id: String,
    /// What produced the render.
    source_kind: CompositionSourceKind,
    /// The source, relative to the project when it can be expressed that way.
    ///
    /// Relative because a project is portable: an absolute path in a link breaks the
    /// moment the folder moves, which is the same rule the workspace manifest follows.
    source: String,
    /// The media item this link renders into.
    media_id: String,
    /// The file the render wrote, relative to the project when possible.
    output: String,
    render: CompositionRender,
    /// Digest of the source bytes, the render parameters and every dependency at the
    /// last render.
    ///
    /// Over all three, because a frame-rate change makes the existing file wrong just
    /// as surely as an edit to the code does, and an asset the source reads is an
    /// input even though it lives in a different file.
    digest: String,
    /// The files this source reads, and what they held when it was rendered.
    ///
    /// Absent in ledgers written before this existed, which is why it defaults: an
    /// older link simply has no dependencies to check, and it is not wrong — it was
    /// recorded by a build that could not see them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dependencies: Vec<CompositionDependency>,
    /// Whether a person asked this render to keep itself current.
    ///
    /// A DECLARATION, not a daemon. The ledger is a file beside the project, read by a
    /// window that is open and by verbs that are run; nothing here starts a process or
    /// watches a folder on its own. What the flag decides is whether a surface that is
    /// ALREADY looking at the folder — the panel that keeps a fingerprint current, the
    /// `--auto` sweep — renders this link without being asked again.
    ///
    /// Absent in every ledger written before this existed, and false is the right
    /// default: a render that rewrites a file without being asked is a change nobody
    /// agreed to.
    #[serde(default, skip_serializing_if = "is_false")]
    auto_refresh: bool,
}

/// `skip_serializing_if` for a plain bool, so a link that is not watched writes no key.
const fn is_false(value: &bool) -> bool {
    !*value
}

impl CompositionLink {
    /// Longest a link's id may be, in bytes.
    pub const MAX_ID_BYTES: usize = 64;
    /// Most links one project may hold.
    pub const MAX_LINKS: usize = 512;

    /// A digest of the inputs to a render: the source's bytes and the parameters.
    ///
    /// FNV-1a over the bytes, and the parameters spelled in. Not a cryptographic
    /// hash: this answers "did the inputs change", which needs no adversary, and a
    /// dependency-free function keeps the core's dependency set honest. The
    /// parameters are separated from the bytes by a marker so a source ending in the
    /// digits of a frame rate cannot produce the same digest as a different rate.
    pub fn digest_of(source_bytes: &[u8], render: CompositionRender) -> String {
        Self::digest_of_inputs(source_bytes, render, &[])
    }

    /// A digest of every input to a render: the source, its parameters and the files
    /// it reads.
    ///
    /// A dependency is folded in by PATH as well as digest, so swapping which file an
    /// asset points at is visible even when both files happen to hold the same bytes
    /// today: the next edit to either one lands on a different input.
    pub fn digest_of_inputs(
        source_bytes: &[u8],
        render: CompositionRender,
        dependencies: &[CompositionDependency],
    ) -> String {
        let recorded: Vec<String> = dependencies
            .iter()
            .map(|dependency| dependency.digest.clone())
            .collect();
        Self::digest_of_reads(source_bytes, render, dependencies, &recorded)
    }

    /// A digest of what a folder HOLDS, given each dependency's digest as read.
    ///
    /// `digests` is positionally parallel to `dependencies`; an entry is empty when
    /// the file could not be read, which folds in as "not this file". Split from
    /// `digest_of_inputs` so a caller that has just read the folder does not have to
    /// read it again to ask what changed: the two answers come from one walk.
    pub fn digest_of_reads(
        source_bytes: &[u8],
        render: CompositionRender,
        dependencies: &[CompositionDependency],
        digests: &[String],
    ) -> String {
        const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0000_0100_0000_01b3;
        let mut hash = OFFSET;
        for byte in source_bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(PRIME);
        }
        for byte in b"\x00or-render\x00" {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(PRIME);
        }
        for byte in render.digest_fields().as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(PRIME);
        }
        for (index, dependency) in dependencies.iter().enumerate() {
            // Named, so a path swap cannot hash the same as the file it replaced.
            for byte in b"\x00or-dep\x00" {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(PRIME);
            }
            for byte in dependency.path.as_bytes() {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(PRIME);
            }
            let digest = digests
                .get(index)
                .map_or(dependency.digest.as_str(), String::as_str);
            for byte in digest.as_bytes() {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(PRIME);
            }
        }
        format!("{hash:016x}")
    }

    /// Builds a link from the facts a caller states.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: String,
        source_kind: CompositionSourceKind,
        source: String,
        media_id: String,
        output: String,
        render: CompositionRender,
        digest: String,
    ) -> Self {
        Self {
            id,
            source_kind,
            source,
            media_id,
            output,
            render,
            digest,
            dependencies: Vec::new(),
            auto_refresh: false,
        }
    }

    /// Records the files this source reads.
    ///
    /// A chain rather than another argument, for the same reason the provenance is a
    /// chain on a preset: the callers that capture a link know the source and the
    /// parameters, and only the one that walked the scene knows what it needs from
    /// disk. A defaulted argument at every call site would read as "this source reads
    /// nothing", which is a claim about the scene rather than a statement about the
    /// caller.
    #[must_use]
    pub fn with_dependencies(mut self, dependencies: Vec<CompositionDependency>) -> Self {
        self.dependencies = dependencies;
        self
    }

    /// Replaces the parameters a refresh renders with.
    ///
    /// Used when the project's generation settings have moved on and a deliberate
    /// refresh asks for a new size or rate; the link then records the parameters that
    /// actually produced the bytes.
    #[must_use]
    pub fn with_render(mut self, render: CompositionRender) -> Self {
        self.render = render;
        self
    }

    /// Asks this render to keep itself current, or stops asking.
    pub const fn with_auto_refresh(mut self, auto_refresh: bool) -> Self {
        self.auto_refresh = auto_refresh;
        self
    }

    /// Whether a person asked this render to keep itself current.
    pub const fn auto_refresh(&self) -> bool {
        self.auto_refresh
    }

    /// The files this source reads, and what they held at render time.
    pub fn dependencies(&self) -> &[CompositionDependency] {
        &self.dependencies
    }

    /// The source's path on this machine, resolved against the project's folder.
    ///
    /// `status_in` resolves the path for itself, because judging a source needs to read
    /// it. A caller that has to DO something with the path — re-render it, open it, copy
    /// it — needs the same resolution, and a second implementation of it at the call
    /// site is how a ledger that refuses a path climbing out of the project gets read by
    /// something that does not.
    pub fn resolved_source(&self, root: &Path) -> std::path::PathBuf {
        resolve(root, &self.source)
    }

    /// The output's path on this machine, resolved against the project's folder.
    ///
    /// The output is what a re-render REPLACES, so a refresh that guessed the path
    /// would either write a second file beside the first or overwrite a file the ledger
    /// does not describe.
    pub fn resolved_output(&self, root: &Path) -> std::path::PathBuf {
        resolve(root, &self.output)
    }

    /// The dependencies that no longer match what the render recorded.
    ///
    /// Two lists, because the two answers ask for different work. An EDITED image is a
    /// re-render; a DELETED one is a file to put back, and calling it stale would send
    /// a person to a render button that cannot succeed. A dependency that cannot be
    /// read for any other reason is reported with the missing ones: the renderer would
    /// not read it either.
    pub fn dependency_states(&self, root: &Path) -> (Vec<String>, Vec<String>) {
        self.dependency_states_and_digests(root).0
    }

    /// The same answer, plus what each dependency held when it was read.
    ///
    /// The digests come back with the states because the caller that judges a
    /// link's state folds every dependency's digest into the observed source
    /// digest. Reading each file TWICE — once to say whether it moved and once
    /// inside `digest_of_inputs` — would read the same bytes for one answer, and
    /// a folder of images is the case where that shows.
    fn dependency_states_and_digests(
        &self,
        root: &Path,
    ) -> ((Vec<String>, Vec<String>), Vec<String>) {
        let base = resolve(root, &self.source);
        let base = base.parent().unwrap_or(root);
        let mut changed = Vec::new();
        let mut missing = Vec::new();
        let mut digests = Vec::with_capacity(self.dependencies.len());
        for dependency in &self.dependencies {
            let path = base.join(&dependency.path);
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let digest = CompositionDependency::digest_of(&bytes);
                    if digest != dependency.digest {
                        changed.push(dependency.path.clone());
                    }
                    digests.push(digest);
                }
                Err(_) => {
                    missing.push(dependency.path.clone());
                    digests.push(String::new());
                }
            }
        }
        ((changed, missing), digests)
    }

    /// A cheap fingerprint of every file this link's state depends on.
    ///
    /// Stat only — no file is opened. The answer changes when a file's length, its
    /// modification time or the set of paths changes, and it is what a watcher polls:
    /// a panel that re-read every source and every image on a timer would read the
    /// whole folder to learn that nothing happened, while a fingerprint that matches
    /// the last one says so for the price of a few `stat` calls.
    ///
    /// It is NOT the digest and never stands in for one. Two different pictures can
    /// share a length and a timestamp (a tool that preserves mtime, a coarse clock, a
    /// same-size rewrite inside one tick), so a matching fingerprint means "asking
    /// again is unnecessary", not "the render is current". A caller that needs the
    /// answer reads the state, which reads the bytes.
    pub fn fingerprint(&self, root: &Path) -> u64 {
        const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0000_0100_0000_01b3;
        let mut hash = OFFSET;
        let mut fold = |bytes: &[u8]| {
            for byte in bytes {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(PRIME);
            }
        };
        // The RECORDED digest belongs in the fingerprint: a link re-recorded against the
        // same files is a different row with the same bytes, and a watcher that only
        // looked at the folder would not notice the ledger change.
        fold(self.digest.as_bytes());
        let source = resolve(root, &self.source);
        let base = source.parent().unwrap_or(root).to_path_buf();
        let mut paths: Vec<PathBuf> = Vec::with_capacity(self.dependencies.len() + 1);
        paths.push(source);
        for dependency in &self.dependencies {
            paths.push(base.join(&dependency.path));
        }
        for path in paths {
            // The PATH is folded in as well as its stamp, so a dependency list that
            // gained or lost an entry changes the fingerprint even when every file in
            // the new list happens to match a stamp in the old one.
            fold(path.to_string_lossy().as_bytes());
            match std::fs::metadata(&path) {
                Ok(metadata) => {
                    fold(&metadata.len().to_le_bytes());
                    if let Ok(modified) = metadata.modified()
                        && let Ok(since) = modified.duration_since(std::time::UNIX_EPOCH)
                    {
                        fold(&since.as_nanos().to_le_bytes());
                    }
                }
                // A file that cannot be seen is a state of its own: a deletion, a
                // permission change and a folder that became a file must all change the
                // fingerprint, and none of them has a length to fold.
                Err(error) => {
                    fold(format!("\0missing\0{}", error.kind() as i32).as_bytes());
                }
            }
        }
        hash
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub const fn source_kind(&self) -> CompositionSourceKind {
        self.source_kind
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn media_id(&self) -> &str {
        &self.media_id
    }

    pub fn output(&self) -> &str {
        &self.output
    }

    pub const fn render(&self) -> CompositionRender {
        self.render
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// Records the digest a fresh render produced.
    pub fn with_digest(mut self, digest: String) -> Self {
        self.digest = digest;
        self
    }

    pub fn is_valid(&self) -> bool {
        !self.id.is_empty()
            && self.id.len() <= Self::MAX_ID_BYTES
            && !self.source.is_empty()
            && !self.output.is_empty()
            && !self.media_id.is_empty()
            && self.render.is_valid()
            // The digest is written by `digest_of`, so it is 16 lowercase hex digits
            // and nothing else. A hand-edited file with a different shape would make
            // every comparison unequal and report a link permanently stale, which is
            // a wrong answer rather than a missing one.
            && self.digest.len() == 16
            && self
                .digest
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
            // Recorded by this build, so a link can carry a dependency list; a
            // list longer than the cap, or one entry that is not a path and a
            // sixteen-hex digest, is a file somebody edited rather than one this
            // build wrote.
            && self.dependencies.len() <= CompositionDependency::MAX_DEPENDENCIES
            && self.dependencies.iter().all(CompositionDependency::is_valid)
    }
}

/// Whether a link's render still matches its source.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompositionState {
    /// The source and the render's recorded inputs agree.
    Current,
    /// The source changed since the render.
    Stale,
    /// The source could not be read, so nothing can be claimed about it.
    Missing,
    /// The media item this render went into is no longer in the project.
    ///
    /// A state of its own rather than a flavour of stale, because the two ask for
    /// different actions and a re-render is the WRONG one here: the source is fine, the
    /// render is fine, and there is nothing in the project for the result to be put
    /// into. Reporting it as stale would send a person to re-render a scene that needs
    /// no re-rendering, and the fresh file would land nowhere. It also wins over
    /// `Stale`: a link whose media is gone is a link whose state on the timeline cannot
    /// be seen at all, whatever its source says.
    Detached,
}

impl CompositionState {
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Stale => "stale",
            Self::Missing => "missing",
            Self::Detached => "detached",
        }
    }

    /// What to DO about a state that is not a stale render.
    ///
    /// The sentence lives next to the state because two surfaces ask it — the CLI's
    /// refresh verb and the window's re-render button — and a refusal that reads one way
    /// in a terminal and another in the panel is two answers to one question. It is
    /// phrased as the action, not as the state, because "stale" is already on the row and
    /// repeating it explains nothing.
    pub fn refresh_refusal(self, detail: &str) -> String {
        match self {
            Self::Current => {
                "its source has not moved, so a render would write the same file again".to_owned()
            }
            Self::Missing => {
                let cause = if detail.is_empty() {
                    "the source cannot be read".to_owned()
                } else {
                    detail.to_owned()
                };
                format!("{cause} — restore the file, then refresh")
            }
            Self::Detached => format!("{detail} — bring the clip back first"),
            Self::Stale => "it has moved on".to_owned(),
        }
    }

    /// Whether an operator should act on this state.
    pub const fn needs_attention(self) -> bool {
        !matches!(self, Self::Current)
    }
}

/// One link and what its source says now.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompositionStatus {
    pub id: String,
    pub state: CompositionState,
    /// The digest the source produces NOW, or empty when it could not be read.
    pub observed_digest: String,
    /// Why the source could not be read, when it could not.
    pub detail: String,
}

/// Every link in a project, as one durable value.
///
/// A separate file beside the project rather than a field in it, for the same reason
/// the session row is separate: a render link is not content a viewer of the finished
/// video sees, and a project should open in a build that predates this without its
/// format having grown a key. It is also what makes a stale link REPORTABLE: the row
/// has to exist before the render does, or the first edit is the one nobody notices.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompositionLedger {
    pub format: String,
    pub schema_version: u32,
    #[serde(default)]
    pub links: Vec<CompositionLink>,
}

/// The marker the ledger file starts with.
pub const COMPOSITION_LEDGER_FORMAT: &str = "opencut-reinforced-compositions";
/// The only schema version this build writes.
pub const CURRENT_COMPOSITION_SCHEMA_VERSION: u32 = 1;
/// The file name a ledger lives under, beside the project.
pub const COMPOSITION_LEDGER_FILE: &str = "compositions.json";

impl CompositionLedger {
    pub fn empty() -> Self {
        Self {
            format: COMPOSITION_LEDGER_FORMAT.to_owned(),
            schema_version: CURRENT_COMPOSITION_SCHEMA_VERSION,
            links: Vec::new(),
        }
    }

    /// The link with this id.
    pub fn link(&self, id: &str) -> Option<&CompositionLink> {
        self.links.iter().find(|link| link.id() == id)
    }

    /// Adds a link, replacing the row for the same MEDIA ITEM.
    ///
    /// Replaced by media rather than by id because a refresh is exactly the case where
    /// the id changes: an id derived from the render's digest is a different id the
    /// moment the source is edited, so replacing by id would leave the stale row and
    /// add a current one beside it — one composition reporting two states, and a
    /// person left to guess which row the timeline is showing. A media item reaches
    /// the timeline once, so it holds one link. This is what the first version of the
    /// verb got wrong, and running it found it: `composition_count` went from 1 to 2
    /// after a single re-record.
    pub fn record(&mut self, link: CompositionLink) -> Result<(), CompositionLedgerError> {
        if !link.is_valid() {
            return Err(CompositionLedgerError::InvalidLink);
        }
        if let Some(existing) = self
            .links
            .iter_mut()
            .find(|row| row.media_id() == link.media_id() || row.id() == link.id())
        {
            // Replacing is how a re-render updates its own row, and replacing is only honest
            // for the SAME render: a different source (or a different output) is a second
            // thing a person asked for, and overwriting it with no message lost a row while
            // `composition_count` stayed the same.
            // An ID the caller stated is a deliberate replacement, so it is honoured: the
            // refusal exists to stop a SECOND render taking a row nobody asked it to take,
            // and the caller who names the row has asked. Without this the refusal's own
            // sentence ("pass the id its row answered") was advice the verb then refused to
            // follow — found by doing exactly what it said.
            if existing.id() != link.id()
                && (existing.source() != link.source() || existing.output() != link.output())
            {
                return Err(CompositionLedgerError::MediaAlreadyLinked {
                    existing: existing.id().to_owned(),
                    source: existing.source().to_owned(),
                });
            }
            *existing = link;
            self.links.sort_by(|left, right| left.id().cmp(right.id()));
            return Ok(());
        }
        if self.links.len() >= CompositionLink::MAX_LINKS {
            return Err(CompositionLedgerError::TooManyLinks);
        }
        self.links.push(link);
        self.links.sort_by(|left, right| left.id().cmp(right.id()));
        Ok(())
    }

    /// Removes a link, answering whether it was there.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.links.len();
        self.links.retain(|link| link.id() != id);
        self.links.len() != before
    }

    /// Checks ONE link against the filesystem.
    ///
    /// Reading the source is the whole test: a digest over the file as it is now,
    /// compared with the digest the render recorded. A source that cannot be read is
    /// reported as MISSING rather than stale, because "the file is gone" and "the file
    /// changed" need different answers from whoever reads it.
    pub fn status_of(&self, id: &str, root: &Path) -> Option<CompositionStatus> {
        let link = self.link(id)?;
        Some(link.status_in(root))
    }

    /// A fingerprint of every link in the ledger, for a caller watching the folder.
    ///
    /// One number over the whole ledger rather than one per link: a panel polls to
    /// decide whether to read the list again, and reading the list is all-or-nothing.
    pub fn fingerprint(&self, root: &Path) -> u64 {
        const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0000_0100_0000_01b3;
        let mut hash = OFFSET;
        for link in &self.links {
            for byte in link.fingerprint(root).to_le_bytes() {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(PRIME);
            }
        }
        hash
    }

    /// The links a surface should render now, because their people asked them to keep
    /// up and their sources have moved.
    ///
    /// A PLAN, not an action: this function reads nothing it does not have to and starts
    /// nothing. What it refuses matters more than what it returns —
    ///
    /// - a link that did NOT ask is never here, which is the whole difference between a
    ///   render that keeps up and a file that changes under a person;
    /// - a link whose source is MISSING or whose clip is DETACHED is never here either.
    ///   Those need a person (find the file, bring the clip back), and a sweep that
    ///   retried them would fail on every pass for as long as the file stayed gone;
    /// - a link that is CURRENT is not here, so an unchanged folder costs the walk and
    ///   nothing else.
    ///
    /// Ordered by id so two runs over one folder ask in the same order, which is what
    /// makes a failure report comparable between runs.
    pub fn auto_refresh_candidates(
        &self,
        root: &Path,
        media: Option<&std::collections::HashSet<String>>,
    ) -> Vec<String> {
        let mut candidates: Vec<String> = self
            .links
            .iter()
            .filter(|link| link.auto_refresh)
            .filter(|link| link.status_in_project(root, media).state == CompositionState::Stale)
            .map(|link| link.id().to_owned())
            .collect();
        candidates.sort();
        candidates
    }

    /// The watched links that need a PERSON, and why each one does.
    ///
    /// `auto_refresh_candidates` answers "which watched render moved on", and the sweep that
    /// acts on it can only answer that question. A watched link in `missing` or `detached` is
    /// asking for something else — a file to put back, a clip to bring back — and before this
    /// existed the sweep reported "No watched render has moved on" while one of its watched
    /// renders was missing, which reads as "everything is fine".
    pub fn watched_links_needing_attention(
        &self,
        root: &Path,
        media: Option<&std::collections::HashSet<String>>,
    ) -> Vec<CompositionStatus> {
        let mut rows: Vec<CompositionStatus> = self
            .links
            .iter()
            .filter(|link| link.auto_refresh)
            .map(|link| link.status_in_project(root, media))
            .filter(|status| {
                matches!(
                    status.state,
                    CompositionState::Missing | CompositionState::Detached
                )
            })
            .collect();
        rows.sort_by(|left, right| left.id.cmp(&right.id));
        rows
    }

    /// Checks every link.
    pub fn statuses(&self, root: &Path) -> Vec<CompositionStatus> {
        self.links.iter().map(|link| link.status_in(root)).collect()
    }

    /// Checks one link against the filesystem AND the project's media.
    ///
    /// `media` is the set of media ids the project holds, or `None` when the caller
    /// cannot see the project at all. The difference matters: a build that cannot read
    /// the project must NOT report every link as detached, because "the clip is gone"
    /// and "I could not look" are the two answers this whole module exists to keep
    /// apart. `None` therefore claims nothing about the media, and only a set that
    /// genuinely excludes the link's id produces
    /// [`CompositionState::Detached`].
    pub fn status_of_in_project(
        &self,
        id: &str,
        root: &Path,
        media: Option<&std::collections::HashSet<String>>,
    ) -> Option<CompositionStatus> {
        Some(self.link(id)?.status_in_project(root, media))
    }

    /// Checks every link against the filesystem and the project's media.
    pub fn statuses_in_project(
        &self,
        root: &Path,
        media: Option<&std::collections::HashSet<String>>,
    ) -> Vec<CompositionStatus> {
        self.links
            .iter()
            .map(|link| link.status_in_project(root, media))
            .collect()
    }

    /// The links that need attention, against the project's media.
    pub fn stale_in_project(
        &self,
        root: &Path,
        media: Option<&std::collections::HashSet<String>>,
    ) -> Vec<CompositionStatus> {
        self.statuses_in_project(root, media)
            .into_iter()
            .filter(|status| status.state.needs_attention())
            .collect()
    }

    /// The links that need attention, in id order.
    pub fn stale(&self, root: &Path) -> Vec<CompositionStatus> {
        self.statuses(root)
            .into_iter()
            .filter(|status| status.state.needs_attention())
            .collect()
    }

    /// Validates the whole ledger, which is what a reader runs before trusting it.
    pub fn validate(&self) -> Result<(), CompositionLedgerError> {
        if self.format != COMPOSITION_LEDGER_FORMAT
            || self.schema_version != CURRENT_COMPOSITION_SCHEMA_VERSION
        {
            return Err(CompositionLedgerError::UnsupportedFormat);
        }
        if self.links.len() > CompositionLink::MAX_LINKS {
            return Err(CompositionLedgerError::TooManyLinks);
        }
        let mut seen = std::collections::BTreeSet::new();
        for link in &self.links {
            if !link.is_valid() || !seen.insert(link.id()) {
                return Err(CompositionLedgerError::InvalidLink);
            }
        }
        Ok(())
    }
}

impl CompositionLink {
    /// This link's state against the filesystem and the project's media.
    ///
    /// The media check comes FIRST: a render whose clip is gone has nowhere to go, so a
    /// re-render is not the action it needs, and reporting it as stale would send a
    /// person to do the wrong thing well.
    fn status_in_project(
        &self,
        root: &Path,
        media: Option<&std::collections::HashSet<String>>,
    ) -> CompositionStatus {
        let mut status = self.status_in(root);
        if media.is_some_and(|ids| !ids.contains(&self.media_id)) {
            status.state = CompositionState::Detached;
            status.detail = format!(
                "the media item {} this render went into is no longer in the project",
                self.media_id
            );
        }
        status
    }

    /// This link's state against the filesystem under `root`.
    fn status_in(&self, root: &Path) -> CompositionStatus {
        let path = resolve(root, &self.source);
        match std::fs::read(&path) {
            Ok(bytes) => {
                let ((changed, missing), digests) = self.dependency_states_and_digests(root);
                // The observed digest folds in the digests READ, not the ones
                // recorded: the question is what the folder holds now.
                let observed = CompositionLink::digest_of_reads(
                    &bytes,
                    self.render,
                    &self.dependencies,
                    &digests,
                );
                // A dependency that moved makes a row STALE even when the source bytes
                // still agree, and one that is GONE makes it MISSING: a deleted image is
                // a file to put back, not an edit to re-render. Checked before the
                // digest comparison, because the digest already folds the dependencies
                // in and would otherwise report every such case as the same flat "stale".
                if !missing.is_empty() {
                    return CompositionStatus {
                        id: self.id.clone(),
                        state: CompositionState::Missing,
                        observed_digest: observed,
                        detail: format!("{} this render reads is gone", missing.join(", ")),
                    };
                }
                let state = if !changed.is_empty() || observed != self.digest {
                    CompositionState::Stale
                } else {
                    CompositionState::Current
                };
                if !changed.is_empty() {
                    return CompositionStatus {
                        id: self.id.clone(),
                        state,
                        observed_digest: observed,
                        detail: format!("{} changed since this was rendered", changed.join(", ")),
                    };
                }
                CompositionStatus {
                    id: self.id.clone(),
                    state,
                    observed_digest: observed,
                    detail: String::new(),
                }
            }
            Err(error) => CompositionStatus {
                id: self.id.clone(),
                state: CompositionState::Missing,
                observed_digest: String::new(),
                detail: error.to_string(),
            },
        }
    }
}

/// Resolves a stored path against the project's folder.
///
/// An absolute path is taken as it is, because a link may legitimately point outside
/// the project (a code file that lives in a repository). A relative one is joined, and
/// a path that tries to climb out with `..` is REFUSED: a ledger is a file, and a file
/// can be edited, so following it out of the folder is how one project reads another's
/// source.
fn resolve(root: &Path, stored: &str) -> PathBuf {
    let candidate = Path::new(stored);
    if candidate.is_absolute() {
        return candidate.to_path_buf();
    }
    let joined = root.join(candidate);
    let mut depth: i32 = 0;
    for component in candidate.components() {
        match component {
            std::path::Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    // Refuse by pointing at a path that cannot exist rather than by
                    // returning the escaped one: the caller's failure is then "the
                    // source could not be read", which is true.
                    return root.join("\u{0}refused");
                }
            }
            std::path::Component::Normal(_) => depth += 1,
            _ => {}
        }
    }
    joined
}

/// Why a ledger could not be used.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CompositionLedgerError {
    /// The file is not a ledger this build reads.
    UnsupportedFormat,
    /// A link is malformed, or two links share an id.
    InvalidLink,
    /// The project holds more links than the model allows.
    TooManyLinks,
    /// A second link names a media item the ledger already has one for.
    ///
    /// A media item reaches the timeline once, so it holds ONE link — replacing it is how a
    /// re-render updates its own row rather than adding a second. But replacing is only right
    /// when it is the SAME render: recording a different SOURCE against a media item that
    /// already has one used to overwrite it in silence, so a person who rendered a scene and
    /// then recorded a code card into the same clip lost the scene's row with no message and
    /// no change to `composition_count`.
    MediaAlreadyLinked {
        /// The link that already claims the item.
        existing: String,
        /// The source that link was recorded for.
        source: String,
    },
}

impl CompositionLedgerError {
    pub fn message(&self) -> &'static str {
        match self {
            Self::UnsupportedFormat => "the composition ledger is not one this build reads",
            Self::InvalidLink => "the composition ledger holds a link this build cannot use",
            Self::TooManyLinks => "the project holds more composition links than the limit",
            Self::MediaAlreadyLinked { .. } => {
                "that media item already has a render recorded for a different source"
            }
        }
    }
}

/// Reads a ledger, or answers an empty one when the file is absent.
///
/// A MISSING file is an empty ledger and a PRESENT-BUT-BROKEN one is an error, the
/// same rule the workspace session follows: a project that never used a link is not a
/// problem, while a ledger that cannot be read must not be silently replaced — the
/// next save would then erase every link it held.
pub fn load_ledger(path: &Path) -> Result<CompositionLedger, CompositionLedgerError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(CompositionLedger::empty());
        }
        Err(_) => return Err(CompositionLedgerError::UnsupportedFormat),
    };
    let ledger: CompositionLedger =
        serde_json::from_slice(&bytes).map_err(|_| CompositionLedgerError::UnsupportedFormat)?;
    ledger.validate()?;
    Ok(ledger)
}

/// Writes a ledger beside its project.
///
/// Through the same atomic replace the project uses: a half-written ledger would be
/// read as broken and refused, which loses every link at once.
pub fn save_ledger(path: &Path, ledger: &CompositionLedger) -> std::io::Result<()> {
    ledger
        .validate()
        .map_err(|_| std::io::Error::other("the composition ledger is not valid"))?;
    let encoded = serde_json::to_vec_pretty(ledger)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    crate::project_storage::atomic_replace_bytes(path, &encoded)
        .map_err(|error| std::io::Error::other(error.to_string()))
}

/// The duration a render covers, from the frame count it produced.
///
/// A link does not store a duration — the file it wrote does — but a caller that
/// wants to compare a render's length with a clip's needs the same clock.
pub fn render_duration(frame_count: u64, render: CompositionRender) -> Option<RationalTime> {
    let numerator = i64::try_from(frame_count).ok()?;
    RationalTime::new(
        numerator * i64::from(render.frame_rate_denominator),
        render.frame_rate_numerator,
    )
    .ok()
}

/// A convenience for callers that hold a source path and want the stored form.
///
/// Relative to `root` when the source lives inside it, absolute otherwise. The same
/// rule the workspace manifest uses, and for the same reason: a portable project has
/// no absolute paths in it.
pub fn stored_source_path(root: &Path, source: &Path) -> String {
    if let Ok(relative) = source.strip_prefix(root) {
        return relative.to_string_lossy().replace('\\', "/");
    }
    source.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::{
        COMPOSITION_LEDGER_FORMAT, CompositionDependency, CompositionLedger,
        CompositionLedgerError, CompositionLink, CompositionRender, CompositionSourceKind,
        CompositionState, load_ledger, render_duration, save_ledger, stored_source_path,
    };
    use std::path::Path;

    /// A ledger folder that removes itself.
    ///
    /// It used to build a path under `/tmp` and never remove it; these lanes left an
    /// `or-composition-*` folder each, per run, which is part of how this host's
    /// 7.7 GB tmpfs filled and `cargo expand` began failing with
    /// `No space left on device (os error 28)`.
    fn scratch(label: &str) -> or_scratch::Scratch {
        or_scratch::Scratch::new(label)
    }

    /// One file in the scratch folder, created if the folder is not there yet.
    fn write(base: &std::path::Path, name: &str, bytes: &[u8]) {
        std::fs::write(base.join(name), bytes).expect("the fixture file is writable");
    }

    fn link(id: &str, source: &str, digest: &str) -> CompositionLink {
        CompositionLink::new(
            id.to_owned(),
            CompositionSourceKind::Code,
            source.to_owned(),
            format!("media-{id}"),
            format!("{id}.mp4"),
            CompositionRender::DEFAULT,
            digest.to_owned(),
        )
    }

    /// A render whose clip is gone is DETACHED, not stale.
    ///
    /// The distinction is the whole point: stale asks for a re-render, detached asks for
    /// the media to be put back, and a re-render of a detached link writes a file that
    /// lands nowhere. Four cases, because three of them can pass while one is broken:
    /// a link whose media is present, one whose media is gone, one whose SOURCE is also
    /// gone (detached must win, or a person chases a file that is not the problem), and
    /// a caller that cannot see the project at all (`None` claims nothing).
    #[test]
    fn a_render_whose_clip_is_gone_is_detached_rather_than_stale() {
        let guard = scratch("detached");
        let root = guard.path().to_path_buf();
        std::fs::write(root.join("scene.js"), b"draw()").expect("the source");
        let digest = CompositionLink::digest_of(b"draw()", CompositionRender::DEFAULT);
        let mut ledger = CompositionLedger::empty();
        ledger
            .record(link("one", "scene.js", &digest))
            .expect("record");

        let present = std::collections::HashSet::from(["media-one".to_owned()]);
        let status = ledger
            .status_of_in_project("one", &root, Some(&present))
            .expect("the link");
        assert_eq!(
            status.state,
            CompositionState::Current,
            "a link whose media is in the project is judged by its source alone"
        );

        let absent = std::collections::HashSet::new();
        let status = ledger
            .status_of_in_project("one", &root, Some(&absent))
            .expect("the link");
        assert_eq!(
            status.state,
            CompositionState::Detached,
            "a clip that left the project cannot be shown as an up-to-date render"
        );
        assert!(
            status.detail.contains("media-one"),
            "the answer must name the media a person has to find: {}",
            status.detail
        );

        // The source is edited away AND the media is gone. Detached still wins: the
        // action it asks for is the one that exists.
        std::fs::remove_file(root.join("scene.js")).expect("the source goes");
        let status = ledger
            .status_of_in_project("one", &root, Some(&absent))
            .expect("the link");
        assert_eq!(
            status.state,
            CompositionState::Detached,
            "the media is the answer that matters when both are wrong"
        );

        // A caller that cannot read the project must not answer "detached": nothing was
        // checked, and claiming a clip is gone is worse than claiming nothing.
        let status = ledger
            .status_of_in_project("one", &root, None)
            .expect("the link");
        assert_eq!(
            status.state,
            CompositionState::Missing,
            "not being able to look is not the same answer as having looked"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    /// The ledger-wide form has to agree with the one-link form.
    ///
    /// Two entry points that could disagree is how a panel and a verb come to show
    /// different answers for the same project, so this asserts the whole list and the
    /// attention-only list against the same fixture.
    #[test]
    fn the_whole_ledger_answers_the_way_one_link_does() {
        let guard = scratch("ledger-detached");
        let root = guard.path().to_path_buf();
        std::fs::write(root.join("scene.js"), b"draw()").expect("the source");
        let digest = CompositionLink::digest_of(b"draw()", CompositionRender::DEFAULT);
        let mut ledger = CompositionLedger::empty();
        ledger
            .record(link("one", "scene.js", &digest))
            .expect("record");
        ledger
            .record(link("two", "scene.js", &digest))
            .expect("record");

        let only_one = std::collections::HashSet::from(["media-one".to_owned()]);
        let statuses = ledger.statuses_in_project(&root, Some(&only_one));
        let states: Vec<&str> = statuses.iter().map(|row| row.state.wire_name()).collect();
        assert_eq!(
            states,
            vec!["current", "detached"],
            "one link's media is in the project and the other's is not"
        );
        let attention = ledger.stale_in_project(&root, Some(&only_one));
        assert_eq!(
            attention.len(),
            1,
            "the attention list is the detached row alone, and saying it twice would be two rows for one problem"
        );
        assert_eq!(attention[0].id, "two");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// The digest answers "did the inputs change", so every input has to move it.
    ///
    /// Written as four separate assertions because three of them can pass while one
    /// is broken: bytes, and each of the two parameters that decide the frames.
    #[test]
    fn the_digest_moves_with_the_bytes_and_with_every_parameter() {
        let base = CompositionRender::DEFAULT;
        let digest = CompositionLink::digest_of(b"scene", base);
        assert_eq!(
            digest,
            CompositionLink::digest_of(b"scene", base),
            "the same inputs must produce the same digest, or nothing is comparable"
        );
        assert_ne!(
            digest,
            CompositionLink::digest_of(b"sceno", base),
            "one edited byte must be a different render"
        );
        assert_ne!(
            digest,
            CompositionLink::digest_of(
                b"scene",
                CompositionRender {
                    frame_rate_numerator: 60,
                    frame_rate_denominator: 1,
                    ..base
                }
            ),
            "the same code at 60 fps is a different file, so it must be a different digest"
        );
        assert_ne!(
            digest,
            CompositionLink::digest_of(
                b"scene",
                CompositionRender {
                    width: 3_840,
                    height: 2_160,
                    ..base
                }
            ),
            "the same code at 4K is a different file"
        );
        // The parameter marker is what keeps a source that ENDS in a frame rate from
        // colliding with a different rate on shorter bytes.
        let trailing = CompositionLink::digest_of(b"30", base);
        assert_ne!(
            trailing,
            CompositionLink::digest_of(
                b"30",
                CompositionRender {
                    frame_rate_numerator: 60,
                    ..base
                }
            )
        );
    }

    /// A source that changed is STALE; one that vanished is MISSING.
    ///
    /// Two states because they need different answers from whoever reads them: a
    /// stale link wants a re-render, a missing one wants the file found. Collapsing
    /// them would report a moved source as an edit.
    #[test]
    fn a_link_reports_stale_and_missing_apart() {
        let guard = scratch("states");
        let root = guard.path().to_path_buf();
        let source = root.join("scene.js");
        std::fs::write(&source, b"draw(1);").expect("write the source");
        let digest = CompositionLink::digest_of(b"draw(1);", CompositionRender::DEFAULT);
        let mut ledger = CompositionLedger::empty();
        ledger
            .record(link("one", "scene.js", &digest))
            .expect("record");

        let status = ledger.status_of("one", &root).expect("the link is there");
        assert_eq!(status.state, CompositionState::Current);

        std::fs::write(&source, b"draw(2);").expect("edit the source");
        let status = ledger.status_of("one", &root).expect("the link is there");
        assert_eq!(
            status.state,
            CompositionState::Stale,
            "an edited source must be reported stale"
        );
        assert_ne!(
            status.observed_digest, digest,
            "and the new digest is named"
        );
        assert!(
            status.detail.is_empty(),
            "a source that read fine has nothing to explain"
        );

        std::fs::remove_file(&source).expect("remove the source");
        let status = ledger.status_of("one", &root).expect("the link is there");
        assert_eq!(
            status.state,
            CompositionState::Missing,
            "a source that cannot be read is not a source that changed"
        );
        assert!(
            !status.detail.is_empty(),
            "the reason it could not be read belongs in the answer"
        );
        assert_eq!(status.observed_digest, "");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Recording the same id twice REPLACES the row, which is what a refresh does.
    ///
    /// Two rows for one composition would report two states about one file and a
    /// person would have to guess which one the timeline is showing.
    #[test]
    fn a_refresh_replaces_its_row_instead_of_adding_one() {
        let mut ledger = CompositionLedger::empty();
        let first = link("one", "scene.js", "0000000000000001");
        let second = first.clone().with_digest("0000000000000002".to_owned());
        ledger.record(first).expect("record");
        ledger.record(second).expect("re-record");
        assert_eq!(ledger.links.len(), 1, "one composition is one row");
        assert_eq!(ledger.links[0].digest(), "0000000000000002");
        assert!(ledger.remove("one"));
        assert!(!ledger.remove("one"), "removing nothing answers so");
    }

    /// A re-record of the SAME media replaces the row, even when the id changed.
    ///
    /// The defect running the verb found: the id is derived from the digest, so
    /// editing the source changed the id too, and replacing by id left the stale row
    /// and added a current one beside it — `composition_count` went from 1 to 2 after
    /// one re-record. A media item reaches the timeline once, so it holds one link.
    #[test]
    fn a_re_render_of_one_clip_keeps_one_row_whatever_its_id() {
        let mut ledger = CompositionLedger::empty();
        ledger
            .record(link("link-aaaaaaaaaaaa", "scene.js", "0000000000000001"))
            .expect("record");
        // The edited source produces a new digest and therefore a new id — but the
        // same media item, because a render still lands in the clip it was imported
        // for. Building the second link with a DIFFERENT media id would be a
        // different clip, and the lane would prove nothing.
        let first = ledger.links[0].clone();
        let second = CompositionLink::new(
            "link-bbbbbbbbbbbb".to_owned(),
            first.source_kind(),
            first.source().to_owned(),
            first.media_id().to_owned(),
            first.output().to_owned(),
            first.render(),
            "0000000000000002".to_owned(),
        );
        ledger.record(second).expect("re-record");
        assert_eq!(
            ledger.links.len(),
            1,
            "one clip holds one link, so a refresh must not add a second row: {:?}",
            ledger
                .links
                .iter()
                .map(|link| (link.id(), link.media_id(), link.digest()))
                .collect::<Vec<_>>()
        );
        assert_eq!(ledger.links[0].id(), "link-bbbbbbbbbbbb");
        assert_eq!(ledger.links[0].digest(), "0000000000000002");
    }

    /// Recording a DIFFERENT source against a linked media item is REFUSED, not applied.
    ///
    /// Found by running the verbs: a project held a scene in one clip, and recording a code
    /// card against the SAME media item replaced the scene's row in silence —
    /// `composition_count` stayed at 2 and nothing said anything. The person had asked for a
    /// second render, not for the first one to disappear.
    ///
    /// Replacing is still right for the case it was written for: a re-render of the SAME
    /// render, which is what a refresh does and what `a_re_render_of_one_clip_keeps_one_row_
    /// whatever_its_id` covers.
    #[test]
    fn a_second_source_cannot_take_a_media_items_row_without_saying_so() {
        let mut ledger = CompositionLedger::empty();
        let scene = link("link-aaaaaaaaaaaa", "scene.js", "0000000000000001");
        let media = scene.media_id().to_owned();
        ledger.record(scene).expect("record");

        // A different SOURCE and a different OUTPUT, the same clip.
        let code = CompositionLink::new(
            "link-bbbbbbbbbbbb".to_owned(),
            CompositionSourceKind::Code,
            "card.rs".to_owned(),
            media,
            "render2.webm".to_owned(),
            CompositionRender::DEFAULT,
            "0000000000000002".to_owned(),
        );
        let refusal = ledger.record(code).expect_err("a second source is refused");
        match &refusal {
            CompositionLedgerError::MediaAlreadyLinked { existing, source } => {
                assert_eq!(existing, "link-aaaaaaaaaaaa", "the refusal names the row");
                assert_eq!(source, "scene.js", "and what that row was recorded for");
            }
            other => panic!("the wrong refusal: {other:?}"),
        }
        assert_eq!(ledger.links.len(), 1, "the scene's row is still there");
        assert_eq!(ledger.links[0].source(), "scene.js");

        // NAMING the row is a deliberate replacement, and it is honoured — the refusal's own
        // sentence tells a person to do exactly this, so a refusal that then refused it too
        // would be advice nobody could follow.
        let deliberate = CompositionLink::new(
            "link-aaaaaaaaaaaa".to_owned(),
            CompositionSourceKind::Code,
            "card.rs".to_owned(),
            ledger.links[0].media_id().to_owned(),
            "render2.webm".to_owned(),
            CompositionRender::DEFAULT,
            "0000000000000003".to_owned(),
        );
        ledger
            .record(deliberate)
            .expect("naming the row replaces it");
        assert_eq!(ledger.links.len(), 1);
        assert_eq!(ledger.links[0].source(), "card.rs");

        // And a re-record of the SAME source refreshes its row whatever the id, which is
        // what a refresh does.
        let refreshed = CompositionLink::new(
            "link-cccccccccccc".to_owned(),
            CompositionSourceKind::Code,
            "card.rs".to_owned(),
            ledger.links[0].media_id().to_owned(),
            "render2.webm".to_owned(),
            CompositionRender::DEFAULT,
            "0000000000000004".to_owned(),
        );
        ledger.record(refreshed).expect("a refresh replaces");
        assert_eq!(ledger.links.len(), 1);
        assert_eq!(ledger.links[0].digest(), "0000000000000004");
    }

    /// A ledger survives being written and read, and a broken one is REFUSED.    /// A ledger survives being written and read, and a broken one is REFUSED.
    ///
    /// Refused rather than replaced: the next save would erase every link the file
    /// held, which is the failure that loses work silently.
    #[test]
    fn a_ledger_round_trips_and_a_broken_one_is_refused() {
        let guard = scratch("round-trip");
        let root = guard.path().to_path_buf();
        let path = root.join(super::COMPOSITION_LEDGER_FILE);
        // A MISSING file is an empty ledger, not an error: a project that never used
        // a link is not a problem.
        let empty = load_ledger(&path).expect("a missing file is an empty ledger");
        assert!(empty.links.is_empty());
        assert_eq!(empty.format, COMPOSITION_LEDGER_FORMAT);

        let mut ledger = CompositionLedger::empty();
        ledger
            .record(link("one", "scene.js", "0000000000000001"))
            .expect("record");
        save_ledger(&path, &ledger).expect("save");
        let read = load_ledger(&path).expect("read back");
        assert_eq!(read, ledger, "the ledger must survive its own file");

        std::fs::write(&path, b"{ not json").expect("break it");
        assert_eq!(
            load_ledger(&path),
            Err(CompositionLedgerError::UnsupportedFormat),
            "a ledger that cannot be read must be refused, not replaced"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A hand-edited ledger cannot smuggle a bad digest or a climbing path past a read.
    ///
    /// The ledger is a FILE, so it can be edited: a digest of the wrong shape would
    /// make every comparison unequal and report a link permanently stale, and a
    /// relative path climbing out with `..` would let one project read another's
    /// source.
    #[test]
    fn a_hand_edited_ledger_is_refused_rather_than_trusted() {
        let mut ledger = CompositionLedger::empty();
        ledger
            .record(link("one", "scene.js", "0000000000000001"))
            .expect("record");

        // Through the FILE, because `record` is the door the model controls.
        let encoded = serde_json::to_value(&ledger).expect("json");
        let mut broken = encoded.clone();
        broken["links"][0]["digest"] = serde_json::json!("NOT-A-DIGEST");
        let read: CompositionLedger = serde_json::from_value(broken).expect("it parses");
        assert_eq!(
            read.validate(),
            Err(CompositionLedgerError::InvalidLink),
            "a digest of the wrong shape must be refused"
        );

        // An UPPERCASE digest is refused too: `digest_of` writes lowercase, so an
        // uppercase one did not come from this build.
        let mut upper = encoded.clone();
        upper["links"][0]["digest"] = serde_json::json!("000000000000000A");
        let read: CompositionLedger = serde_json::from_value(upper).expect("it parses");
        assert_eq!(read.validate(), Err(CompositionLedgerError::InvalidLink));

        // Two rows with one id is a file that reports two states about one file.
        let mut duplicate = encoded.clone();
        let first = duplicate["links"][0].clone();
        duplicate["links"]
            .as_array_mut()
            .expect("links")
            .push(first);
        let read: CompositionLedger = serde_json::from_value(duplicate).expect("it parses");
        assert_eq!(read.validate(), Err(CompositionLedgerError::InvalidLink));

        // And a version this build does not read.
        let mut future = encoded;
        future["schema_version"] = serde_json::json!(2);
        let read: CompositionLedger = serde_json::from_value(future).expect("it parses");
        assert_eq!(
            read.validate(),
            Err(CompositionLedgerError::UnsupportedFormat)
        );
    }

    /// A path climbing out of the project is refused, and one inside stays inside.
    #[test]
    fn a_link_cannot_read_outside_its_project() {
        let guard = scratch("escape");
        let root = guard.path().to_path_buf();
        std::fs::create_dir_all(root.join("inside")).expect("inside");
        std::fs::write(root.join("inside/scene.js"), b"draw();").expect("write");
        let digest = CompositionLink::digest_of(b"draw();", CompositionRender::DEFAULT);

        let mut ledger = CompositionLedger::empty();
        ledger
            .record(link("inside", "inside/scene.js", &digest))
            .expect("record");
        assert_eq!(
            ledger.status_of("inside", &root).expect("link").state,
            CompositionState::Current,
            "a relative path inside the project must resolve"
        );

        // A climb is reported as missing, which is true: the caller asked for a source
        // that this build will not read.
        let mut climbing = CompositionLedger::empty();
        climbing
            .record(link("up", "../../etc/passwd", &digest))
            .expect("record");
        assert_eq!(
            climbing.status_of("up", &root).expect("link").state,
            CompositionState::Missing,
            "a path climbing out of the project must not be read"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The paths a caller acts on are resolved the same way the state is judged.
    ///
    /// `status_in` resolves for itself, so a caller that re-renders or opens a link has
    /// to resolve too — and a second implementation at the call site is exactly how a
    /// climb this module refuses gets followed by something that does not refuse it. The
    /// lane asserts the walk-out is refused HERE, at the accessor a caller would reach
    /// for, rather than trusting that the reader remembered.
    #[test]
    fn a_link_hands_out_resolved_paths_and_refuses_the_same_ones() {
        let guard = scratch("resolve");
        let root = guard.path().to_path_buf();
        std::fs::create_dir_all(root.join("inside")).expect("inside");
        let digest = CompositionLink::digest_of(b"draw();", CompositionRender::DEFAULT);
        let inside = link("inside", "inside/scene.js", &digest);
        assert_eq!(
            inside.resolved_source(&root),
            root.join("inside/scene.js"),
            "a relative source is resolved against the project's folder"
        );
        assert_eq!(
            inside.resolved_output(&root),
            root.join("inside.mp4"),
            "and so is the file the render wrote"
        );

        // An absolute source is taken as it is, because a code file may live in a
        // repository outside the project. The path has to be absolute for the PLATFORM
        // under test: a leading `/` is rooted on Windows without being absolute, so the
        // Windows answer joins it onto the current drive and this assertion would be
        // measuring the platform's path rules rather than the resolver's.
        let outside_source = if cfg!(windows) {
            r"C:\repo\scene.js"
        } else {
            "/opt/repo/scene.js"
        };
        let outside = link("outside", outside_source, &digest);
        assert_eq!(
            outside.resolved_source(&root),
            std::path::PathBuf::from(outside_source),
            "an absolute source must be taken as it is"
        );

        // A climb is refused by pointing at a path that cannot exist, which is what
        // makes the caller's failure "the source could not be read" — true — rather
        // than a read of another project's file.
        let climbing = link("up", "../../etc/passwd", &digest);
        let resolved = climbing.resolved_source(&root);
        assert!(
            !resolved.starts_with(std::path::Path::new("/etc")),
            "a climb must not resolve outside the project, and it resolved to {}",
            resolved.display()
        );
        assert!(
            !resolved.exists(),
            "and it must name a path that cannot exist, not one a read would succeed on"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Which paths a source is watched through, and which the renderer refuses.
    ///
    /// The rule lives in one function so the record verb and the refresh verb cannot
    /// disagree about it: a refresh that watched a file the record refused would make a
    /// row stale forever, and a refresh that refused one the record watched would leave a
    /// row current about a picture that had changed.
    #[test]
    fn a_dependency_is_only_what_the_renderer_would_read() {
        assert!(CompositionDependency::is_watchable("images/logo.png"));
        assert!(CompositionDependency::is_watchable("logo.png"));
        assert!(!CompositionDependency::is_watchable(""));
        assert!(!CompositionDependency::is_watchable("/etc/passwd"));
        assert!(!CompositionDependency::is_watchable("../secret.png"));
        assert!(!CompositionDependency::is_watchable(
            "images/../../secret.png"
        ));
        assert!(!CompositionDependency::is_watchable(
            "https://example.com/a.png"
        ));
        assert!(
            !CompositionDependency::is_watchable(r"\\host\share\a.png"),
            "a rooted path is not absolute on Windows, and the renderer refuses it there"
        );
    }

    /// Reading a dependency list keeps the order, refuses what the renderer refuses, and
    /// skips a file that is not there.
    #[test]
    fn a_dependency_list_is_read_beside_its_source() {
        let guard = scratch("read-beside");
        let root = guard.path().to_path_buf();
        std::fs::create_dir_all(root.join("images")).expect("images");
        std::fs::write(root.join("images/logo.png"), b"one").expect("logo");
        std::fs::write(root.join("images/icon.png"), b"two").expect("icon");
        let source = root.join("scene.json");
        std::fs::write(&source, b"{}").expect("scene");
        let read = CompositionDependency::read_beside(
            &source,
            &[
                "images/logo.png".to_owned(),
                "../secret.png".to_owned(),
                "images/missing.png".to_owned(),
                "images/icon.png".to_owned(),
            ],
        );
        assert_eq!(
            read.iter()
                .map(CompositionDependency::path)
                .collect::<Vec<_>>(),
            vec!["images/logo.png", "images/icon.png"],
            "a refusal and an absent file are both left out, and the rest keep their order"
        );
        assert_eq!(
            read[0].digest(),
            CompositionDependency::digest_of(b"one"),
            "the digest is of the bytes that were read"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A render's duration comes from its frame count and its own frame rate.
    #[test]
    fn a_render_duration_is_derived_from_its_own_clock() {
        let at_thirty = render_duration(300, CompositionRender::DEFAULT).expect("a duration");
        assert_eq!(
            at_thirty,
            crate::time::RationalTime::new(10, 1).expect("10s")
        );
        let at_sixty = render_duration(
            300,
            CompositionRender {
                frame_rate_numerator: 60,
                frame_rate_denominator: 1,
                ..CompositionRender::DEFAULT
            },
        )
        .expect("a duration");
        assert_eq!(
            at_sixty,
            crate::time::RationalTime::new(5, 1).expect("5s"),
            "the same frame count at twice the rate is half the duration"
        );
    }

    /// A stored path is relative when it can be, and unchanged when it cannot.
    #[test]
    fn a_source_inside_the_project_is_stored_relative_to_it() {
        let root = Path::new("/projects/episode");
        assert_eq!(
            stored_source_path(root, Path::new("/projects/episode/motion/scene.js")),
            "motion/scene.js",
            "a portable project has no absolute paths in it"
        );
        assert_eq!(
            stored_source_path(root, Path::new("/opt/repo/scene.js")),
            "/opt/repo/scene.js",
            "a source that lives outside stays absolute, because it has no relative form"
        );
    }

    /// A link with a malformed field is refused at the door.
    #[test]
    fn a_link_must_be_well_formed_before_it_is_recorded() {
        let mut ledger = CompositionLedger::empty();
        assert_eq!(
            ledger.record(link("", "scene.js", "0000000000000001")),
            Err(CompositionLedgerError::InvalidLink),
            "a link with no id cannot be refreshed or removed"
        );
        assert_eq!(
            ledger.record(link("one", "", "0000000000000001")),
            Err(CompositionLedgerError::InvalidLink),
            "a link with no source cannot be checked"
        );
        assert_eq!(
            ledger.record(CompositionLink::new(
                "two".to_owned(),
                CompositionSourceKind::Scene,
                "scene.json".to_owned(),
                "media".to_owned(),
                "out.mp4".to_owned(),
                CompositionRender {
                    width: 0,
                    ..CompositionRender::DEFAULT
                },
                "0000000000000001".to_owned(),
            )),
            Err(CompositionLedgerError::InvalidLink),
            "a render with no width is not a render"
        );
        assert!(ledger.links.is_empty(), "a refused link must not be stored");
    }

    /// A file the source reads is an input to the render, even though it is not the
    /// source.
    ///
    /// The scene renderer reads a scene's images from the scene's own folder, so editing
    /// one changes the picture without changing one byte of the scene. Before this, the
    /// digest stayed equal and the row kept saying `current` about a render that no
    /// longer matched — the one gap in the graph that produced a WRONG answer rather
    /// than a missing one.
    #[test]
    fn an_image_a_scene_reads_is_part_of_what_was_rendered() {
        let guard = scratch("dep-edited");
        let root = guard.path().to_path_buf();
        std::fs::write(root.join("scene.json"), br#"{"layers":[]}"#).expect("the scene");
        std::fs::create_dir_all(root.join("images")).expect("the images folder");
        std::fs::write(root.join("images/logo.png"), b"one").expect("the image");

        let dependency = CompositionDependency::new(
            "images/logo.png".to_owned(),
            CompositionDependency::digest_of(b"one"),
        );
        let dependencies = vec![dependency];
        let digest = CompositionLink::digest_of_inputs(
            br#"{"layers":[]}"#,
            CompositionRender::DEFAULT,
            &dependencies,
        );
        let mut ledger = CompositionLedger::empty();
        ledger
            .record(link("one", "scene.json", &digest).with_dependencies(dependencies))
            .expect("record");

        let status = ledger.status_of("one", &root).expect("the link");
        assert_eq!(
            status.state,
            CompositionState::Current,
            "an untouched image leaves the render current"
        );

        std::fs::write(root.join("images/logo.png"), b"two").expect("the edit");
        let status = ledger.status_of("one", &root).expect("the link");
        assert_eq!(
            status.state,
            CompositionState::Stale,
            "an image the scene reads is an input, so editing it makes the render stale"
        );
        assert_eq!(
            status.detail, "images/logo.png changed since this was rendered",
            "the row has to name the file that moved, or a person re-renders to find out"
        );
        assert!(
            !status.detail.contains("scene.json"),
            "the scene itself did not change, and naming it would send a person to the wrong file"
        );
    }

    /// A dependency that was deleted asks for the file, not for a re-render.
    ///
    /// The two are different work. Re-rendering a scene whose image is gone either fails
    /// or silently drops the layer, so a state that offers a render button for a missing
    /// file is an answer that cannot be acted on.
    #[test]
    fn an_image_a_scene_reads_that_is_gone_asks_for_the_file_not_a_render() {
        let guard = scratch("dep-missing");
        let root = guard.path().to_path_buf();
        std::fs::write(root.join("scene.json"), b"scene").expect("the scene");
        std::fs::create_dir_all(root.join("images")).expect("the images folder");
        std::fs::write(root.join("images/logo.png"), b"one").expect("the image");

        let dependencies = vec![CompositionDependency::new(
            "images/logo.png".to_owned(),
            CompositionDependency::digest_of(b"one"),
        )];
        let digest =
            CompositionLink::digest_of_inputs(b"scene", CompositionRender::DEFAULT, &dependencies);
        let mut ledger = CompositionLedger::empty();
        ledger
            .record(link("one", "scene.json", &digest).with_dependencies(dependencies))
            .expect("record");

        std::fs::remove_file(root.join("images/logo.png")).expect("the delete");
        let status = ledger.status_of("one", &root).expect("the link");
        assert_eq!(
            status.state,
            CompositionState::Missing,
            "a deleted image is a file to put back, not an edit to re-render"
        );
        assert_eq!(
            status.detail, "images/logo.png this render reads is gone",
            "the answer names the file rather than the source a person would have to guess"
        );
        let (changed, missing) = ledger
            .link("one")
            .expect("the link")
            .dependency_states(&root);
        assert!(changed.is_empty(), "nothing was edited: {changed:?}");
        assert_eq!(missing, vec!["images/logo.png".to_owned()]);
    }

    /// The name a dependency is recorded under is part of the digest.
    ///
    /// Two files holding the same bytes are not interchangeable: the scene reads one
    /// path, so pointing the asset at the other is a change, and folding only the digest
    /// would make the swap invisible until the next edit to either file.
    #[test]
    fn a_dependency_path_is_part_of_the_digest() {
        let render = CompositionRender::DEFAULT;
        let logo = CompositionDependency::digest_of(b"same");
        let left = vec![CompositionDependency::new(
            "images/logo.png".to_owned(),
            logo.clone(),
        )];
        let right = vec![CompositionDependency::new(
            "images/other.png".to_owned(),
            logo,
        )];
        assert_ne!(
            CompositionLink::digest_of_inputs(b"scene", render, &left),
            CompositionLink::digest_of_inputs(b"scene", render, &right),
            "two different files with the same bytes are two different inputs"
        );
        assert_eq!(
            CompositionLink::digest_of_inputs(b"scene", render, &[]),
            CompositionLink::digest_of(b"scene", render),
            "a source that reads nothing digests exactly as it did before dependencies existed"
        );

        // And a link that reads nothing writes no key, so a ledger of code renders is
        // exactly the document it was before this existed rather than the same document
        // with a `dependencies: []` on every row.
        let plain =
            serde_json::to_string(&link("one", "scene.js", "0000000000000001")).expect("serialise");
        assert!(
            !plain.contains("dependencies"),
            "a link with no dependencies writes no key: {plain}"
        );

        // And the CONTENT of each dependency is folded in, not only its name: a digest
        // that called itself a digest of the inputs while ignoring what they held would
        // be claiming a check it does not perform.
        let one = vec![CompositionDependency::new(
            "images/logo.png".to_owned(),
            CompositionDependency::digest_of(b"one"),
        )];
        let two = vec![CompositionDependency::new(
            "images/logo.png".to_owned(),
            CompositionDependency::digest_of(b"two"),
        )];
        assert_ne!(
            CompositionLink::digest_of_inputs(b"scene", render, &one),
            CompositionLink::digest_of_inputs(b"scene", render, &two),
            "the bytes a dependency holds are an input to the render"
        );
    }

    /// What a sweep renders, and — more importantly — what it leaves alone.
    ///
    /// The three exclusions are the feature: a link nobody asked to watch, a link whose
    /// file is gone and a link whose clip left the project all need a person rather than
    /// another attempt, and a sweep that retried them would fail on every pass for as
    /// long as the cause lasted.
    #[test]
    fn a_watch_reaches_a_render_whose_source_moved_and_nothing_else() {
        use std::collections::HashSet;
        let guard = scratch("auto-refresh");
        let root = guard.path().to_path_buf();
        std::fs::create_dir_all(&root).expect("the folder");
        std::fs::write(root.join("scene.json"), b"draw()").expect("the source");
        let render = CompositionRender::DEFAULT;
        let current = CompositionLink::digest_of(b"draw()", render);
        let moved = CompositionLink::digest_of(b"something else", render);

        let watched_stale = CompositionLink::new(
            "aaa".to_owned(),
            CompositionSourceKind::Scene,
            "scene.json".to_owned(),
            "media-1".to_owned(),
            "one.mp4".to_owned(),
            render,
            moved.clone(),
        )
        .with_auto_refresh(true);
        // The same files, a link nobody asked to watch.
        let unwatched_stale = CompositionLink::new(
            "bbb".to_owned(),
            CompositionSourceKind::Scene,
            "scene.json".to_owned(),
            "media-2".to_owned(),
            "two.mp4".to_owned(),
            render,
            moved.clone(),
        );
        // Asked to watch, but the file it names is not there.
        let watched_missing = CompositionLink::new(
            "ccc".to_owned(),
            CompositionSourceKind::Scene,
            "gone.json".to_owned(),
            "media-3".to_owned(),
            "three.mp4".to_owned(),
            render,
            moved,
        )
        .with_auto_refresh(true);
        // Asked to watch, and already current.
        let watched_current = CompositionLink::new(
            "ddd".to_owned(),
            CompositionSourceKind::Scene,
            "scene.json".to_owned(),
            "media-4".to_owned(),
            "four.mp4".to_owned(),
            render,
            current,
        )
        .with_auto_refresh(true);
        let mut ledger = CompositionLedger::empty();
        for link in [
            watched_stale.clone(),
            unwatched_stale,
            watched_missing,
            watched_current,
        ] {
            ledger.record(link).expect("a link");
        }

        // Four MEDIA ids, because `record` replaces by media item rather than by id:
        // four links sharing one item would leave one link and this lane would prove
        // nothing about the other three.
        let media: HashSet<String> = ["media-1", "media-2", "media-3", "media-4"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(
            ledger.auto_refresh_candidates(&root, Some(&media)),
            vec!["aaa".to_owned()],
            "only the watched, stale, reachable render may be swept"
        );

        // The clip leaving the project turns the one candidate into a row that needs a
        // person, so the sweep stops asking for it.
        let empty: HashSet<String> = HashSet::new();
        assert!(
            ledger
                .auto_refresh_candidates(&root, Some(&empty))
                .is_empty(),
            "a detached render needs its clip back, not another render"
        );

        // And the rows a sweep cannot act on are still NAMED to the caller, in state order.
        // Found by running it: `--auto` answered "No watched render has moved on" while a
        // watched render was MISSING, which reads as "everything is fine".
        // With the project's media VISIBLE the missing file is `missing`, and the watched
        // rows that need nobody are left out.
        let attention = ledger.watched_links_needing_attention(&root, Some(&media));
        let named: Vec<(&str, crate::CompositionState)> = attention
            .iter()
            .map(|status| (status.id.as_str(), status.state))
            .collect();
        assert_eq!(
            named,
            vec![("ccc", crate::CompositionState::Missing)],
            "a watched render that needs a person is named, and the watched rows that need \
             nobody (stale is the sweep's own job, current needs nothing) are not: a list \
             that named every watched row would say nothing"
        );

        // A caller that CANNOT see the project makes no claim about the media, so the
        // answer falls back to what the FILES say: the stale render is the sweep's job and
        // the current one needs nothing, which leaves only the missing file.
        let blind = ledger.watched_links_needing_attention(&root, None);
        assert_eq!(
            blind.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            vec!["ccc"],
            "a caller blind to the project claims nothing about a clip it cannot see"
        );
    }

    /// A watch is a declared flag that an older ledger does not carry.
    ///
    /// Absent must read as false, and a link that is not watched must write no key —
    /// otherwise every ledger this build touches grows a field for every row, including
    /// the ones nobody watches.
    #[test]
    fn a_ledger_written_before_a_watch_existed_reads_as_unwatched() {
        let encoded = r#"{"format":"opencut-reinforced-compositions","schema_version":1,"links":[
            {"id":"one","source_kind":"scene","source":"scene.json","media_id":"media-1",
             "output":"one.mp4",
             "render":{"frame_rate_numerator":30,"frame_rate_denominator":1,"width":1920,"height":1080},
             "digest":"0123456789abcdef"}]}"#;
        let ledger: CompositionLedger = serde_json::from_str(encoded).expect("an older ledger");
        let link = ledger.link("one").expect("the link");
        assert!(!link.auto_refresh(), "an absent flag is not a watch");
        let back = serde_json::to_string(&link).expect("encode");
        assert!(
            !back.contains("auto_refresh"),
            "an unwatched link must write no watch key, and it wrote {back}"
        );

        let watched = link.clone().with_auto_refresh(true);
        let encoded = serde_json::to_string(&watched).expect("encode");
        assert!(
            encoded.contains("\"auto_refresh\":true"),
            "a watched link must say so, and it wrote {encoded}"
        );
        let restored: CompositionLink = serde_json::from_str(&encoded).expect("read back");
        assert!(restored.auto_refresh());
    }

    /// A fingerprint answers "worth asking again" without reading a byte.
    ///
    /// The four things a watcher must notice: a file's bytes changing (through the
    /// stamp), a file being deleted, the dependency LIST changing, and the link being
    /// re-recorded. The first is checked with a rewrite of a different LENGTH, because
    /// a same-length rewrite inside one clock tick is exactly the case this design
    /// does not claim to catch — the doc comment says so, and a lane that pretended
    /// otherwise would be testing the filesystem's resolution.
    #[test]
    fn a_fingerprint_notices_every_change_a_watcher_must_see() {
        let guard = scratch("fingerprint");
        let root = guard.path().to_path_buf();
        std::fs::create_dir_all(root.join("images")).expect("the folder");
        std::fs::write(root.join("scene.js"), b"draw()").expect("the source");
        std::fs::write(root.join("images/logo.png"), b"first").expect("the image");
        let dependency = CompositionDependency::new(
            "images/logo.png".to_owned(),
            CompositionDependency::digest_of(b"first"),
        );
        let mut link = CompositionLink::new(
            "one".to_owned(),
            CompositionSourceKind::Scene,
            "scene.js".to_owned(),
            "media-one".to_owned(),
            "one.mp4".to_owned(),
            CompositionRender::DEFAULT,
            CompositionLink::digest_of(b"draw()", CompositionRender::DEFAULT),
        );
        let plain = link.fingerprint(&root);
        assert_eq!(
            plain,
            link.fingerprint(&root),
            "the same files are the same fingerprint"
        );

        // A dependency list that gained an entry, before any file moves.
        link = link.with_dependencies(vec![dependency.clone()]);
        let watched = link.fingerprint(&root);
        assert_ne!(
            plain, watched,
            "a render that started reading an image is a different fingerprint"
        );

        // The bytes, through the stamp on disk.
        std::fs::write(root.join("images/logo.png"), b"second, longer").expect("the edit");
        let edited = link.fingerprint(&root);
        assert_ne!(watched, edited, "an edited image changes the fingerprint");

        // The source, not only its dependencies.
        std::fs::write(root.join("scene.js"), b"draw(again)").expect("the edit");
        let source_moved = link.fingerprint(&root);
        assert_ne!(
            edited, source_moved,
            "an edited source changes the fingerprint"
        );

        // A deletion.
        std::fs::remove_file(root.join("images/logo.png")).expect("the delete");
        let gone = link.fingerprint(&root);
        assert_ne!(
            source_moved, gone,
            "a deleted image changes the fingerprint"
        );

        // And the link being re-recorded, which no folder walk can see.
        let recorded = link.clone().with_digest("0000000000000000".to_owned());
        assert_ne!(
            gone,
            recorded.fingerprint(&root),
            "re-recording a link against unchanged files is a change a watcher must see"
        );
    }

    /// The state and the digest come from ONE walk of the folder.
    ///
    /// A link's observed digest folds each dependency's CURRENT bytes in, so
    /// answering it and answering "which of these moved" used to read every file
    /// twice. The two answers now share one read, and this lane pins the thing that
    /// makes that safe: `digest_of_reads` with the digests just read equals
    /// `digest_of_inputs` with the same files on disk — so a caller that folded in
    /// what it read is asking the same question as one that re-read.
    /// A file three levels down is a dependency, and editing it makes the row stale.
    ///
    /// The defect this pins: `render.py` imports `palette.py`, which imports `timings.py`.
    /// Editing the THIRD file changes the picture while the first is byte-identical, so a
    /// link watching only the file the person named would answer `current` about a render
    /// that no longer matches — a wrong answer rather than a missing one.
    #[test]
    fn a_dependency_of_a_dependency_is_watched() {
        let scratch = scratch("imports");
        let base = scratch.path();
        write(base, "render.py", b"import palette\nprint('render')\n");
        write(base, "palette.py", b"from timings import FRAMES\n");
        write(base, "timings.py", b"FRAMES = 30\n");

        let read = CompositionDependency::read_transitively(
            &base.join("render.py"),
            &["render.py".to_owned()],
        );
        let paths: Vec<&str> = read.iter().map(|entry| entry.path()).collect();
        assert!(
            paths.contains(&"timings.py"),
            "a file two imports deep is still read at render time; watched: {paths:?}"
        );

        // The rendered picture would change, so the digest must move.
        let before = read
            .iter()
            .find(|entry| entry.path() == "timings.py")
            .expect("timings is a dependency")
            .digest()
            .to_owned();
        write(base, "timings.py", b"FRAMES = 60\n");
        let after = CompositionDependency::read_transitively(
            &base.join("render.py"),
            &["render.py".to_owned()],
        )
        .into_iter()
        .find(|entry| entry.path() == "timings.py")
        .expect("timings is still a dependency")
        .digest()
        .to_owned();
        assert_ne!(
            before, after,
            "editing a deep dependency must move its digest"
        );
    }

    /// A diamond and a cycle each record a file once, and a cycle terminates.
    #[test]
    fn an_import_graph_records_each_file_once_and_survives_a_cycle() {
        let scratch = scratch("cycles");
        let base = scratch.path();
        // a imports b and c; b imports c; c imports a. A naive walk never returns.
        write(base, "a.py", b"import b\nimport c\n");
        write(base, "b.py", b"import c\n");
        write(base, "c.py", b"import a\n");

        let read =
            CompositionDependency::read_transitively(&base.join("a.py"), &["a.py".to_owned()]);
        let paths: Vec<&str> = read.iter().map(|entry| entry.path()).collect();
        for name in ["a.py", "b.py", "c.py"] {
            assert_eq!(
                paths.iter().filter(|path| **path == name).count(),
                1,
                "{name} must be recorded exactly once in {paths:?}"
            );
        }
    }

    /// A name that lands on nothing beside the source is not a dependency.
    #[test]
    fn an_import_that_names_no_local_file_is_left_out() {
        let scratch = scratch("stdlib");
        let base = scratch.path();
        write(base, "render.py", b"import os\nimport sys\n");
        let read = CompositionDependency::read_transitively(
            &base.join("render.py"),
            &["render.py".to_owned()],
        );
        let paths: Vec<&str> = read.iter().map(|entry| entry.path()).collect();
        assert_eq!(
            paths,
            vec!["render.py"],
            "a standard-library name resolves to no file here, so nothing else is watched"
        );
    }

    #[test]
    fn a_dependency_is_read_once_for_both_its_state_and_its_digest() {
        let guard = scratch("dep-once");
        let root = guard.path().to_path_buf();
        std::fs::create_dir_all(root.join("images")).expect("the folder");
        std::fs::write(root.join("scene.js"), b"draw()").expect("the source");
        std::fs::write(root.join("images/logo.png"), b"first").expect("the image");
        let recorded = CompositionDependency::new(
            "images/logo.png".to_owned(),
            CompositionDependency::digest_of(b"first"),
        );
        let render = CompositionRender::DEFAULT;
        let mut link = CompositionLink::new(
            "one".to_owned(),
            CompositionSourceKind::Scene,
            "scene.js".to_owned(),
            "media-one".to_owned(),
            "one.mp4".to_owned(),
            render,
            CompositionLink::digest_of_inputs(b"draw()", render, std::slice::from_ref(&recorded)),
        )
        .with_dependencies(vec![recorded]);

        // A current link: nothing moved, and the two ways of asking agree.
        let ((changed, missing), digests) = link.dependency_states_and_digests(&root);
        assert!(changed.is_empty() && missing.is_empty());
        assert_eq!(
            CompositionLink::digest_of_reads(b"draw()", render, link.dependencies(), &digests),
            CompositionLink::digest_of_inputs(b"draw()", render, link.dependencies()),
            "the digest of what was read is the digest of what is on disk"
        );

        // An edited image: one read, and it already answers both questions.
        std::fs::write(root.join("images/logo.png"), b"second").expect("the edit");
        let ((changed, missing), digests) = link.dependency_states_and_digests(&root);
        assert_eq!(changed, vec!["images/logo.png".to_owned()]);
        assert!(missing.is_empty());
        let observed =
            CompositionLink::digest_of_reads(b"draw()", render, link.dependencies(), &digests);
        // The DEFECT this lane was written for: `observed_digest` is documented as
        // what the source produces now, and it used to fold the RECORDED dependency
        // digests in — so an edited image left it equal to the recorded digest while
        // the row was correctly reported stale. Two answers to one question, and the
        // machine-readable one was the wrong one.
        assert_ne!(
            observed,
            link.digest(),
            "an edited image is a different input set, so the observed digest must move"
        );
        assert_eq!(
            link.status_in(&root).observed_digest,
            observed,
            "the status reports the digest this lane just computed"
        );
        // The comparison is against a list carrying the digests the walk READ,
        // because that is the only list `digest_of_inputs` would agree with once a
        // file has moved: it folds the digests it is handed, and handing it the
        // RECORDED ones is asking about the render, not about the folder.
        let as_read: Vec<CompositionDependency> = link
            .dependencies()
            .iter()
            .zip(&digests)
            .map(|(dependency, digest)| {
                CompositionDependency::new(dependency.path.clone(), digest.clone())
            })
            .collect();
        assert_eq!(
            observed,
            CompositionLink::digest_of_inputs(b"draw()", render, &as_read),
            "the single walk saw exactly what a second walk would see"
        );

        // A deleted one: the digest slot is EMPTY rather than the recorded value, so a
        // missing file cannot fold in as the file it replaced.
        std::fs::remove_file(root.join("images/logo.png")).expect("the delete");
        let ((changed, missing), digests) = link.dependency_states_and_digests(&root);
        assert!(changed.is_empty());
        assert_eq!(missing, vec!["images/logo.png".to_owned()]);
        assert_eq!(digests, vec![String::new()]);

        // And the state the ledger reports agrees with all of it.
        link = link.with_dependencies(vec![CompositionDependency::new(
            "images/logo.png".to_owned(),
            CompositionDependency::digest_of(b"first"),
        )]);
        assert_eq!(link.status_in(&root).state, CompositionState::Missing);
    }

    /// An older ledger has no dependency list, and that is not a broken ledger.
    #[test]
    fn a_ledger_written_before_dependencies_still_reads() {
        let guard = scratch("dep-old");
        let root = guard.path().to_path_buf();
        std::fs::write(root.join("scene.js"), b"draw()").expect("the source");
        let digest = CompositionLink::digest_of(b"draw()", CompositionRender::DEFAULT);
        // Built as a document rather than a literal so it is exactly what a build
        // without the dependency field wrote: the key is absent, not empty.
        let written = serde_json::json!({
            "format": COMPOSITION_LEDGER_FORMAT,
            "schema_version": 1,
            "links": [{
                "id": "one",
                "source_kind": "code",
                "source": "scene.js",
                "media_id": "media-one",
                "output": "one.mp4",
                "render": {
                    "frame_rate_numerator": 30,
                    "frame_rate_denominator": 1,
                    "width": 1920,
                    "height": 1080,
                },
                "digest": digest,
            }],
        })
        .to_string();
        let path = root.join(super::COMPOSITION_LEDGER_FILE);
        std::fs::write(&path, written).expect("the ledger");

        let ledger = load_ledger(&path).expect("an older ledger loads");
        let link = ledger.link("one").expect("the link");
        assert!(
            link.dependencies().is_empty(),
            "a link recorded by a build that could not see dependencies has none"
        );
        let status = ledger.status_of("one", &root).expect("the status");
        assert_eq!(
            status.state,
            CompositionState::Current,
            "an older link is judged by its source alone, which is what it recorded"
        );
    }

    /// A dependency list this build would not write is refused, not loaded blind.
    #[test]
    fn a_dependency_list_that_cannot_be_checked_is_refused() {
        let mut ledger = CompositionLedger::empty();
        let many: Vec<_> = (0..=CompositionDependency::MAX_DEPENDENCIES)
            .map(|index| {
                CompositionDependency::new(
                    format!("images/{index}.png"),
                    CompositionDependency::digest_of(b"x"),
                )
            })
            .collect();
        assert_eq!(
            ledger.record(link("one", "scene.json", "0000000000000001").with_dependencies(many)),
            Err(CompositionLedgerError::InvalidLink),
            "a list past the cap is a file somebody wrote by hand"
        );
        assert_eq!(
            ledger.record(
                link("two", "scene.json", "0000000000000001").with_dependencies(vec![
                    CompositionDependency::new(String::new(), String::new())
                ])
            ),
            Err(CompositionLedgerError::InvalidLink),
            "an entry with no path and no digest describes nothing to check"
        );
        assert!(ledger.links.is_empty(), "a refused link must not be stored");
    }
}
