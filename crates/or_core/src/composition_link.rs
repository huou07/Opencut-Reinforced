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
    /// Digest of the source bytes and the render parameters at the last render.
    ///
    /// Over BOTH, because a frame-rate change makes the existing file wrong just as
    /// surely as an edit to the code does.
    digest: String,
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
        }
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
                let observed = CompositionLink::digest_of(&bytes, self.render);
                let state = if observed == self.digest {
                    CompositionState::Current
                } else {
                    CompositionState::Stale
                };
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
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompositionLedgerError {
    /// The file is not a ledger this build reads.
    UnsupportedFormat,
    /// A link is malformed, or two links share an id.
    InvalidLink,
    /// The project holds more links than the model allows.
    TooManyLinks,
}

impl CompositionLedgerError {
    pub const fn message(self) -> &'static str {
        match self {
            Self::UnsupportedFormat => "the composition ledger is not one this build reads",
            Self::InvalidLink => "the composition ledger holds a link this build cannot use",
            Self::TooManyLinks => "the project holds more composition links than the limit",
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
        COMPOSITION_LEDGER_FORMAT, CompositionLedger, CompositionLedgerError, CompositionLink,
        CompositionRender, CompositionSourceKind, CompositionState, load_ledger, render_duration,
        save_ledger, stored_source_path,
    };
    use std::path::Path;

    fn scratch(label: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "or-composition-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&path).expect("scratch directory");
        path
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
        let root = scratch("detached");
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
        let root = scratch("ledger-detached");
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
        let root = scratch("states");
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

    /// A ledger survives being written and read, and a broken one is REFUSED.
    ///
    /// Refused rather than replaced: the next save would erase every link the file
    /// held, which is the failure that loses work silently.
    #[test]
    fn a_ledger_round_trips_and_a_broken_one_is_refused() {
        let root = scratch("round-trip");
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
        let root = scratch("escape");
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
}
