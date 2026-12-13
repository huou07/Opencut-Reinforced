//! A workspace: the folder that holds many projects and the groups they belong to.
//!
//! One project is one file and one session. A workspace is the level above it —
//! the thing a person keeps open for a series, a campaign or a channel, where the
//! episodes share a style kit and each one is still its own editable project.
//!
//! Two decisions shape everything here.
//!
//! **Paths are relative to the workspace root.** A workspace moved to another
//! folder, another disk or another machine must still open, so nothing is stored
//! as an absolute path. The manifest is the anchor and every project, group and
//! asset is named relative to it.
//!
//! **A branch is a fork of content, not of git.** A project branch records the
//! project it came from, the revision it forked at, and its own file — so making a
//! 9:16 cut of a 16:9 master cannot write over the master, and the lineage stays
//! readable years later without a version-control server.

use crate::{ProjectId, ProjectRevision, UuidV4ParseError};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    error::Error,
    fmt,
    path::{Path, PathBuf},
    str::FromStr,
};
use uuid::{Uuid, Version};

const WORKSPACE_FORMAT_MARKER: &str = "opencut-reinforced-workspace";
pub const CURRENT_WORKSPACE_SCHEMA_VERSION: u32 = 1;

/// The file name a workspace manifest always has, so a folder can be recognised
/// as a workspace without being told.
pub const WORKSPACE_MANIFEST_FILE_NAME: &str = "workspace.json";

/// The longest name a group or workspace may carry.
pub const MAX_WORKSPACE_NAME_BYTES: usize = 200;

/// How many projects one workspace may hold.
///
/// Bounded because every open tab costs memory and a decoder, and an unbounded
/// manifest is an unbounded restore on the next launch.
pub const MAX_WORKSPACE_PROJECTS: usize = 1_000;

/// How many groups one workspace may hold.
pub const MAX_WORKSPACE_GROUPS: usize = 256;

/// The longest relative path a manifest entry may carry.
pub const MAX_WORKSPACE_PATH_BYTES: usize = 4_096;

/// The largest manifest this build will read or write.
///
/// A manifest holds identities and relative paths, never media or timelines, so
/// one megabyte is room for a thousand projects with long folder names; a larger
/// file is a mistake rather than a big workspace.
pub const MAX_WORKSPACE_FILE_BYTES: u64 = 1024 * 1024;

/// Persistent identity for one workspace.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(transparent)]
pub struct WorkspaceId(Uuid);

impl WorkspaceId {
    /// Generates a new UUID version 4 workspace identity.
    pub fn generate() -> Self {
        Self(Uuid::new_v4())
    }
}

impl fmt::Display for WorkspaceId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}

impl FromStr for WorkspaceId {
    type Err = UuidV4ParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let uuid = Uuid::parse_str(value).map_err(UuidV4ParseError::InvalidUuid)?;
        validate_v4(uuid).map(Self)
    }
}

impl<'de> Deserialize<'de> for WorkspaceId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let uuid = Uuid::deserialize(deserializer)?;
        validate_v4(uuid)
            .map(Self)
            .map_err(serde::de::Error::custom)
    }
}

/// Persistent identity for one group inside a workspace.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(transparent)]
pub struct GroupId(Uuid);

impl GroupId {
    /// Generates a new UUID version 4 group identity.
    pub fn generate() -> Self {
        Self(Uuid::new_v4())
    }
}

impl fmt::Display for GroupId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}

impl FromStr for GroupId {
    type Err = UuidV4ParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let uuid = Uuid::parse_str(value).map_err(UuidV4ParseError::InvalidUuid)?;
        validate_v4(uuid).map(Self)
    }
}

impl<'de> Deserialize<'de> for GroupId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let uuid = Uuid::deserialize(deserializer)?;
        validate_v4(uuid)
            .map(Self)
            .map_err(serde::de::Error::custom)
    }
}

fn validate_v4(uuid: Uuid) -> Result<Uuid, UuidV4ParseError> {
    if uuid.get_version() == Some(Version::Random) {
        Ok(uuid)
    } else {
        Err(UuidV4ParseError::NotVersion4)
    }
}

/// Where one project sits in a workspace, and what it was forked from.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceProject {
    /// The project's own persistent identity, recorded so a workspace can be
    /// listed, searched and restored without opening every project.
    ///
    /// It is never a second source of truth: the file is. `scan_workspace`
    /// re-reads each project and reports a recorded identity that disagrees with
    /// the file, because a manifest that silently preferred its own copy would
    /// make one of the two impossible to trust.
    pub id: ProjectId,
    /// The project file, relative to the workspace root.
    pub path: String,
    /// The group this project belongs to, or `None` for one filed directly in
    /// the workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<GroupId>,
    /// What this project was forked from, when it is a branch.
    ///
    /// A fork is a *content* branch: it names the parent project and the revision
    /// it parted at, and it owns its own file and history. It is deliberately not
    /// a git branch — no repository, no merge, no server — because a video
    /// version is not a code change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forked_from: Option<ProjectBranchOrigin>,
}

/// The lineage a forked project records about where it came from.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectBranchOrigin {
    /// The project this branch parted from.
    pub parent: ProjectId,
    /// The parent's revision at the moment of the fork.
    pub revision: ProjectRevision,
}

/// One group: a series or campaign whose projects share a look and a home.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceGroup {
    pub id: GroupId,
    pub name: String,
    /// The folder this group owns, relative to the workspace root.
    pub path: String,
    /// Labels a person can search by, such as `series` or `campaign`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// The whole manifest: what a workspace contains, not what is open today.
///
/// Open tabs, selection, playhead and unsaved state are runtime and never stored
/// here; restoring them is a separate concern that reads this manifest.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<WorkspaceGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<WorkspaceProject>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkspaceFileV1 {
    format: String,
    schema_version: u32,
    workspace: Workspace,
}

/// Why a workspace manifest could not be read or written.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkspaceError {
    /// The manifest is not valid JSON, or not the envelope this build expects.
    InvalidManifest,
    /// The `format` marker is not this product's.
    WrongFormatMarker,
    /// The manifest names a schema version this build does not implement.
    UnsupportedSchemaVersion(u64),
    /// Two entries share an identity or a path, which makes one unreachable.
    DuplicateEntry(&'static str),
    /// A name is empty, too long, or otherwise unusable.
    InvalidName(&'static str),
    /// A path escapes the workspace root or is absolute.
    UnsafePath(String),
    /// A count exceeds what the workspace may hold.
    TooMany(&'static str),
    /// The manifest is larger than this build will read or write.
    ManifestTooLarge {
        /// The limit that was exceeded.
        max_bytes: u64,
    },
    /// The manifest could not be serialized.
    SerializationFailure,
    /// Reading or writing the file failed.
    Io(String),
}

impl fmt::Display for WorkspaceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidManifest => formatter.write_str("the workspace file is not valid JSON"),
            Self::WrongFormatMarker => {
                formatter.write_str("the workspace format marker is not recognized")
            }
            Self::UnsupportedSchemaVersion(version) => {
                write!(
                    formatter,
                    "workspace schema version {version} is not supported"
                )
            }
            Self::DuplicateEntry(what) => {
                write!(formatter, "the workspace names two {what}s twice")
            }
            Self::InvalidName(what) => {
                write!(formatter, "the workspace has an invalid {what} name")
            }
            Self::UnsafePath(path) => write!(
                formatter,
                "the workspace names a path that leaves its own folder: {path}"
            ),
            Self::TooMany(what) => write!(formatter, "the workspace holds too many {what}s"),
            Self::ManifestTooLarge { max_bytes } => {
                write!(
                    formatter,
                    "the workspace file is larger than {max_bytes} bytes"
                )
            }
            Self::SerializationFailure => {
                formatter.write_str("the workspace document could not be serialized")
            }
            Self::Io(detail) => write!(
                formatter,
                "the workspace file could not be reached: {detail}"
            ),
        }
    }
}

impl Error for WorkspaceError {}

impl Workspace {
    /// A new, empty workspace with a generated identity.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: WorkspaceId::generate(),
            name: name.into(),
            groups: Vec::new(),
            projects: Vec::new(),
        }
    }

    /// The project whose identity is `id`, if the workspace holds it.
    pub fn project(&self, id: ProjectId) -> Option<&WorkspaceProject> {
        self.projects.iter().find(|project| project.id == id)
    }

    /// The group whose identity is `id`, if the workspace holds it.
    pub fn group(&self, id: GroupId) -> Option<&WorkspaceGroup> {
        self.groups.iter().find(|group| group.id == id)
    }

    /// Every project filed under `group`, in manifest order.
    pub fn projects_in(&self, group: GroupId) -> impl Iterator<Item = &WorkspaceProject> {
        self.projects
            .iter()
            .filter(move |project| project.group == Some(group))
    }

    /// Adds a group, refusing a duplicate identity or a name another group holds.
    ///
    /// A duplicate name is refused because a person picks a group by its name;
    /// two groups called "episode" is a list nobody can act on.
    pub fn add_group(&mut self, group: WorkspaceGroup) -> Result<(), WorkspaceError> {
        if self.groups.len() >= MAX_WORKSPACE_GROUPS {
            return Err(WorkspaceError::TooMany("group"));
        }
        if self.groups.iter().any(|existing| existing.id == group.id)
            || self
                .groups
                .iter()
                .any(|existing| existing.name.eq_ignore_ascii_case(&group.name))
        {
            return Err(WorkspaceError::DuplicateEntry("group"));
        }
        validate_name(&group.name, "group")?;
        check_relative_path(&group.path)?;
        self.groups.push(group);
        Ok(())
    }

    /// Adds a project, refusing a duplicate project or a path already claimed.
    pub fn add_project(&mut self, project: WorkspaceProject) -> Result<(), WorkspaceError> {
        if self.projects.len() >= MAX_WORKSPACE_PROJECTS {
            return Err(WorkspaceError::TooMany("project"));
        }
        if self
            .projects
            .iter()
            .any(|existing| existing.id == project.id)
        {
            return Err(WorkspaceError::DuplicateEntry("project"));
        }
        if self
            .projects
            .iter()
            .any(|existing| existing.path.eq_ignore_ascii_case(&project.path))
        {
            return Err(WorkspaceError::DuplicateEntry("project file"));
        }
        check_relative_path(&project.path)?;
        if let Some(group) = project.group
            && self.group(group).is_none()
        {
            return Err(WorkspaceError::InvalidName("group reference"));
        }
        self.projects.push(project);
        Ok(())
    }

    /// Checks everything `add_group`/`add_project` check, for a manifest that
    /// arrived from a file rather than from this process.
    ///
    /// Reading and writing share one rule: a hand-edited manifest with a
    /// duplicate or an escaping path is refused at open, not at the first use.
    pub fn validate(&self) -> Result<(), WorkspaceError> {
        validate_name(&self.name, "workspace")?;
        if self.groups.len() > MAX_WORKSPACE_GROUPS {
            return Err(WorkspaceError::TooMany("group"));
        }
        if self.projects.len() > MAX_WORKSPACE_PROJECTS {
            return Err(WorkspaceError::TooMany("project"));
        }
        let mut group_ids = HashSet::with_capacity(self.groups.len());
        let mut group_names = HashSet::with_capacity(self.groups.len());
        let mut group_paths = HashSet::with_capacity(self.groups.len());
        for group in &self.groups {
            validate_name(&group.name, "group")?;
            check_relative_path(&group.path)?;
            if !group_ids.insert(group.id) || !group_paths.insert(group.path.to_lowercase()) {
                return Err(WorkspaceError::DuplicateEntry("group"));
            }
            if !group_names.insert(group.name.to_lowercase()) {
                return Err(WorkspaceError::DuplicateEntry("group"));
            }
        }
        let mut project_ids = HashSet::with_capacity(self.projects.len());
        let mut project_paths = HashSet::with_capacity(self.projects.len());
        for project in &self.projects {
            check_relative_path(&project.path)?;
            // The `.orproj` suffix is the convention, not a rule: a workspace may
            // hold a project under any name, and refusing a hand-renamed folder
            // would make the manifest stricter than the product.
            if !project_ids.insert(project.id) || !project_paths.insert(project.path.to_lowercase())
            {
                return Err(WorkspaceError::DuplicateEntry("project"));
            }
            if let Some(group) = project.group
                && !group_ids.contains(&group)
            {
                return Err(WorkspaceError::InvalidName("group reference"));
            }
        }
        Ok(())
    }

    /// The manifest as UTF-8 JSON with a trailing newline.
    pub fn encode(&self) -> Result<String, WorkspaceError> {
        self.validate()?;
        let file = WorkspaceFileV1 {
            format: WORKSPACE_FORMAT_MARKER.to_owned(),
            schema_version: CURRENT_WORKSPACE_SCHEMA_VERSION,
            workspace: self.clone(),
        };
        let mut encoded = serde_json::to_string_pretty(&file)
            .map_err(|_| WorkspaceError::SerializationFailure)?;
        encoded.push('\n');
        Ok(encoded)
    }

    /// Reads a manifest, validating it before returning anything.
    pub fn decode(encoded: &str) -> Result<Self, WorkspaceError> {
        #[derive(Deserialize)]
        struct Probe {
            format: Option<String>,
            schema_version: Option<u64>,
        }
        let probe: Probe =
            serde_json::from_str(encoded).map_err(|_| WorkspaceError::InvalidManifest)?;
        if probe.format.as_deref() != Some(WORKSPACE_FORMAT_MARKER) {
            return Err(WorkspaceError::WrongFormatMarker);
        }
        match probe.schema_version {
            Some(version) if version == u64::from(CURRENT_WORKSPACE_SCHEMA_VERSION) => {}
            Some(other) => return Err(WorkspaceError::UnsupportedSchemaVersion(other)),
            None => return Err(WorkspaceError::InvalidManifest),
        }
        let file: WorkspaceFileV1 =
            serde_json::from_str(encoded).map_err(|_| WorkspaceError::InvalidManifest)?;
        file.workspace.validate()?;
        Ok(file.workspace)
    }

    /// Where `project` lives, resolved against `root`.
    ///
    /// The join is safe because `check_relative_path` refused anything that could
    /// leave the root, so this cannot be talked into reading `../../etc/passwd`.
    pub fn project_path(&self, root: &Path, project: &WorkspaceProject) -> PathBuf {
        root.join(&project.path)
    }

    /// The manifest path inside `root`.
    pub fn manifest_path(root: &Path) -> PathBuf {
        root.join(WORKSPACE_MANIFEST_FILE_NAME)
    }
}

/// Reads the workspace whose root is `root`, validating it before returning.
pub fn load_workspace(root: &Path) -> Result<Workspace, WorkspaceError> {
    let path = Workspace::manifest_path(root);
    // The path travels with the reason: `WorkspaceError::Io` is displayed as
    // "the workspace file could not be reached", and a reader who cannot see
    // WHICH file is looking at a workspace with no manifest and no next step.
    let bytes = std::fs::read(&path)
        .map_err(|error| WorkspaceError::Io(format!("{}: {error}", path.display())))?;
    if bytes.len() as u64 > MAX_WORKSPACE_FILE_BYTES {
        return Err(WorkspaceError::ManifestTooLarge {
            max_bytes: MAX_WORKSPACE_FILE_BYTES,
        });
    }
    let encoded = std::str::from_utf8(&bytes).map_err(|_| WorkspaceError::InvalidManifest)?;
    Workspace::decode(encoded)
}

/// Writes the manifest atomically, so an interrupted save cannot leave a
/// workspace that will not open.
///
/// Atomicity matters more here than for one project: the manifest is the list of
/// *every* project, so a half-written one loses the whole workspace's memory of
/// what it holds even though every project file is intact.
pub fn save_workspace(root: &Path, workspace: &Workspace) -> Result<(), WorkspaceError> {
    let encoded = workspace.encode()?;
    if encoded.len() as u64 > MAX_WORKSPACE_FILE_BYTES {
        return Err(WorkspaceError::ManifestTooLarge {
            max_bytes: MAX_WORKSPACE_FILE_BYTES,
        });
    }
    let path = Workspace::manifest_path(root);
    crate::project_storage::atomic_replace_bytes(&path, encoded.as_bytes())
        .map_err(|error| WorkspaceError::Io(format!("{}: {error}", path.display())))
}

/// One thing `scan_workspace` found wrong with a workspace on disk.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkspaceFinding {
    /// The manifest names a project file that is not there.
    MissingProject {
        /// The identity the manifest recorded.
        id: ProjectId,
        /// The relative path that did not resolve to a file.
        path: String,
    },
    /// The file is there but its own identity is not the one recorded.
    IdMismatch {
        /// The identity the manifest recorded.
        recorded: ProjectId,
        /// The identity the file actually carries.
        actual: ProjectId,
        /// The relative path it was read from.
        path: String,
    },
    /// The file is there but could not be read as a project.
    Unreadable {
        /// The relative path.
        path: String,
        /// Why, in the codec's or the filesystem's own words.
        detail: String,
    },
    /// A project is filed under a group whose folder does not exist.
    MissingGroupFolder {
        /// The group's name, for a person reading the report.
        name: String,
        /// The relative path that did not resolve to a folder.
        path: String,
    },
}

impl fmt::Display for WorkspaceFinding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingProject { path, .. } => {
                write!(
                    formatter,
                    "{path} is named by the workspace but is not there"
                )
            }
            Self::IdMismatch {
                recorded,
                actual,
                path,
            } => write!(
                formatter,
                "{path} says it is {actual}, but the workspace recorded {recorded}"
            ),
            Self::Unreadable { path, detail } => {
                write!(formatter, "{path} could not be read: {detail}")
            }
            Self::MissingGroupFolder { name, path } => {
                write!(formatter, "group {name} has no folder at {path}")
            }
        }
    }
}

/// Re-reads every project a workspace names and reports what does not agree.
///
/// Separate from `load_workspace` on purpose: opening a workspace must not cost
/// a read of every project in it, and a workspace whose files have moved is still
/// a workspace a person may want to repair rather than a failure to open. Returns
/// the findings in manifest order, empty when everything agrees.
pub fn scan_workspace(root: &Path, workspace: &Workspace) -> Vec<WorkspaceFinding> {
    let mut findings = Vec::new();
    for group in &workspace.groups {
        if !root.join(&group.path).is_dir() {
            findings.push(WorkspaceFinding::MissingGroupFolder {
                name: group.name.clone(),
                path: group.path.clone(),
            });
        }
    }
    for project in &workspace.projects {
        let path = workspace.project_path(root, project);
        if !path.is_file() {
            findings.push(WorkspaceFinding::MissingProject {
                id: project.id,
                path: project.path.clone(),
            });
            continue;
        }
        match crate::load_project_file(&path) {
            Ok(document) => {
                if document.id() != project.id {
                    findings.push(WorkspaceFinding::IdMismatch {
                        recorded: project.id,
                        actual: document.id(),
                        path: project.path.clone(),
                    });
                }
            }
            Err(error) => findings.push(WorkspaceFinding::Unreadable {
                path: project.path.clone(),
                detail: error.to_string(),
            }),
        }
    }
    findings
}

/// A name must be usable as a folder name and readable in a tab.
fn validate_name(name: &str, what: &'static str) -> Result<(), WorkspaceError> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || name.len() > MAX_WORKSPACE_NAME_BYTES
        || name.contains(['/', '\\'])
        || name.contains('\0')
        || trimmed != name
    {
        return Err(WorkspaceError::InvalidName(what));
    }
    Ok(())
}

/// A stored path is relative to the workspace root and cannot leave it.
///
/// Absolute paths are refused because portability is the point: a manifest that
/// said `/Users/me/Movies/a.orproj` would break for every other person and every
/// other machine. `..` is refused for the same reason — a workspace that could
/// name its parent could not be moved without changing what it means.
fn check_relative_path(path: &str) -> Result<(), WorkspaceError> {
    let unsafe_path = || WorkspaceError::UnsafePath(path.to_owned());
    if path.trim().is_empty() || path.len() > MAX_WORKSPACE_PATH_BYTES {
        return Err(unsafe_path());
    }
    if path.starts_with('/') || path.starts_with('\\') || path.contains('\0') {
        return Err(unsafe_path());
    }
    // A Windows drive prefix is absolute even though it has no leading slash.
    if path.len() >= 2 && path.as_bytes()[1] == b':' {
        return Err(unsafe_path());
    }
    for component in path.split(['/', '\\']) {
        if component == ".." {
            return Err(unsafe_path());
        }
    }
    Ok(())
}

/// Where an installed agent workspace keeps its task skills.
///
/// The app installs the bundle's `.agents/skills/<name>/SKILL.md` files into the
/// folder a person chose, and a harness discovers them from there. This is a
/// constant rather than a string in two places because the CLI lists from the same
/// folder the harness reads.
pub const AGENT_SKILLS_DIR: &str = ".agents/skills";

/// One task skill found under [`AGENT_SKILLS_DIR`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AgentSkill {
    /// The folder name, which is also the name the harness invokes.
    pub name: String,
    /// The one-line purpose from the file's front matter, empty when it has none.
    pub description: String,
    /// The skill file, so a caller can print it or name it in a refusal.
    pub path: PathBuf,
}

impl AgentSkill {
    /// The folder name and the sentence, as one line a list can print.
    pub fn summary(&self) -> String {
        if self.description.is_empty() {
            self.name.clone()
        } else {
            format!("{} — {}", self.name, self.description)
        }
    }
}

/// Every skill installed under `root`'s `.agents/skills`, sorted by name.
///
/// A folder with no skills directory is an empty list rather than an error: a
/// workspace that predates the bundle, or one a person made by hand, is still a
/// workspace, and a listing verb that failed on it would be a dead end where the
/// question "what skills do I have?" has a true answer ("none").
///
/// A skill file that cannot be read or whose front matter is broken is skipped
/// rather than failing the whole list, because the other four are still
/// answerable; [`agent_skill_text`] is the verb that reports a specific one.
pub fn agent_skills(root: &Path) -> Result<Vec<AgentSkill>, WorkspaceError> {
    let skills_dir = root.join(AGENT_SKILLS_DIR);
    let entries = match std::fs::read_dir(&skills_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(WorkspaceError::Io(format!(
                "{}: {error}",
                skills_dir.display()
            )));
        }
    };
    let mut skills = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else { continue };
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let path = entry.path().join("SKILL.md");
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        skills.push(AgentSkill {
            description: skill_description(&text),
            name,
            path,
        });
    }
    skills.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(skills)
}

/// The whole text of one installed skill, or `None` when `root` has no such skill.
///
/// `name` is a folder name, so it is matched against the folder names rather than
/// joined onto the path: a caller passing `../../etc` finds no skill instead of
/// reading a file outside the workspace.
pub fn agent_skill_text(root: &Path, name: &str) -> Result<Option<String>, WorkspaceError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    for skill in agent_skills(root)? {
        if skill.name == trimmed {
            let text = std::fs::read_to_string(&skill.path).map_err(|error| {
                WorkspaceError::Io(format!("{}: {error}", skill.path.display()))
            })?;
            return Ok(Some(text));
        }
    }
    Ok(None)
}

/// The `description:` line of a skill file's front matter, empty when there is none.
///
/// The front matter is the small YAML block a harness reads, but only two keys are
/// asked for here and the values are one-line strings, so a full YAML reader would
/// be a dependency for a field this parser reads in four lines. A block without a
/// closing fence is not front matter, which is how a Markdown file that merely
/// starts with `---` (a horizontal rule) stays a file with no description.
fn skill_description(text: &str) -> String {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return String::new();
    }
    for line in lines {
        let line = line.trim();
        if line == "---" {
            break;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key.trim() == "description" {
            return unquote(value.trim()).to_owned();
        }
    }
    String::new()
}

fn unquote(value: &str) -> &str {
    if value.len() >= 2 {
        let bytes = value.as_bytes();
        let quoted = (bytes[0] == b'"' && bytes[value.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[value.len() - 1] == b'\'');
        if quoted {
            return &value[1..value.len() - 1];
        }
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project with a valid version 4 identity derived from `seed`.
    ///
    /// The identity is a real v4 UUID rather than a numbered string because
    /// `ProjectId` refuses anything that is not version 4 — which is the property
    /// that stops a hand-written manifest from impersonating a project.
    fn project(seed: u128, path: &str, group: Option<GroupId>) -> WorkspaceProject {
        let mut bytes = seed.to_be_bytes();
        // Set the version nibble to 4 and the variant bits to RFC 4122, so the
        // value parses as the same kind of identity the product generates.
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        WorkspaceProject {
            id: ProjectId::from_str(&Uuid::from_bytes(bytes).to_string())
                .expect("a version 4 identity"),
            path: path.to_owned(),
            group,
            forked_from: None,
        }
    }

    fn a_workspace() -> Workspace {
        Workspace::new("Series")
    }

    /// A workspace round-trips through its manifest with every field intact.
    #[test]
    fn a_workspace_round_trips_through_its_manifest() {
        let mut workspace = a_workspace();
        let group = WorkspaceGroup {
            id: GroupId::generate(),
            name: "geometry-series".to_owned(),
            path: "groups/geometry-series".to_owned(),
            tags: vec!["series".to_owned()],
        };
        workspace.add_group(group.clone()).expect("group");
        workspace
            .add_project(WorkspaceProject {
                id: ProjectId::generate(),
                path: "groups/geometry-series/projects/master/project.orproj".to_owned(),
                group: Some(group.id),
                forked_from: Some(ProjectBranchOrigin {
                    parent: ProjectId::generate(),
                    revision: ProjectRevision::INITIAL,
                }),
            })
            .expect("project");

        let encoded = workspace.encode().expect("encode");
        assert!(encoded.ends_with('\n'));
        let decoded = Workspace::decode(&encoded).expect("decode");
        assert_eq!(decoded, workspace);
        assert_eq!(decoded.projects_in(group.id).count(), 1);
    }

    /// A path that could leave the workspace is refused on the way in, so a
    /// moved workspace cannot start reading outside its own folder.
    #[test]
    fn a_path_that_leaves_the_workspace_is_refused() {
        let mut workspace = a_workspace();
        for path in [
            "/Users/me/Movies/a.orproj",
            "../outside.orproj",
            "groups/../../outside.orproj",
            "C:/Users/a.orproj",
            "\\\\server\\share\\a.orproj",
        ] {
            let result = workspace.add_project(project(1, path, None));
            assert!(
                matches!(result, Err(WorkspaceError::UnsafePath(_))),
                "{path} must be refused, got {result:?}"
            );
        }
        // A path inside the workspace is accepted, including a nested one.
        assert!(
            workspace
                .add_project(project(2, "groups/a/projects/b/project.orproj", None))
                .is_ok()
        );
    }

    /// Two projects cannot claim the same identity or the same file, because one
    /// of them would be unreachable.
    #[test]
    fn a_duplicate_project_is_refused_by_identity_and_by_path() {
        let mut workspace = a_workspace();
        let first = project(1, "a.orproj", None);
        workspace.add_project(first.clone()).expect("first");
        assert_eq!(
            workspace.add_project(project(1, "b.orproj", None)),
            Err(WorkspaceError::DuplicateEntry("project"))
        );
        assert_eq!(
            workspace.add_project(project(2, "a.orproj", None)),
            Err(WorkspaceError::DuplicateEntry("project file"))
        );
        // The same path in different case is the same file on macOS and Windows.
        assert_eq!(
            workspace.add_project(project(3, "A.ORPROJ", None)),
            Err(WorkspaceError::DuplicateEntry("project file"))
        );
    }

    /// A project may not be filed under a group the workspace does not hold.
    #[test]
    fn a_project_may_not_name_a_missing_group() {
        let mut workspace = a_workspace();
        assert_eq!(
            workspace.add_project(project(1, "a.orproj", Some(GroupId::generate()))),
            Err(WorkspaceError::InvalidName("group reference"))
        );
    }

    /// A newer manifest is reported as a version this build does not implement,
    /// rather than as damage.
    #[test]
    fn a_newer_manifest_says_so() {
        let workspace = a_workspace();
        let encoded = workspace.encode().expect("encode");
        let newer = encoded.replacen("\"schema_version\": 1", "\"schema_version\": 2", 1);
        assert_ne!(newer, encoded, "the fixture must actually be patched");
        assert_eq!(
            Workspace::decode(&newer),
            Err(WorkspaceError::UnsupportedSchemaVersion(2))
        );
        let wrong = encoded.replacen("opencut-reinforced-workspace", "something-else", 1);
        assert_eq!(
            Workspace::decode(&wrong),
            Err(WorkspaceError::WrongFormatMarker)
        );
        assert_eq!(
            Workspace::decode("not json"),
            Err(WorkspaceError::InvalidManifest)
        );
    }

    /// A hand-edited manifest holding a duplicate is refused at open, not at the
    /// first use.
    #[test]
    fn a_manifest_with_a_duplicate_is_refused_at_open() {
        let mut workspace = a_workspace();
        workspace
            .add_project(project(1, "a.orproj", None))
            .expect("a");
        let encoded = workspace.encode().expect("encode");
        // Duplicate the project by hand, the way a merge or a mistaken edit would.
        let doubled = encoded.replacen(
            "\"projects\": [",
            &format!(
                "\"projects\": [\n      {{\"id\": \"{}\", \"path\": \"a.orproj\"}},",
                project(1, "a.orproj", None).id
            ),
            1,
        );
        assert_ne!(doubled, encoded);
        assert_eq!(
            Workspace::decode(&doubled),
            Err(WorkspaceError::DuplicateEntry("project"))
        );
    }

    /// A branch records the parent and the revision it forked at, and forking
    /// twice from the same revision is two independent projects.
    #[test]
    fn a_branch_keeps_its_parent_and_revision() {
        let mut workspace = a_workspace();
        let master = project(1, "groups/a/projects/master/project.orproj", None);
        let parent = master.id;
        workspace.add_project(master).expect("master");
        let origin = ProjectBranchOrigin {
            parent,
            revision: ProjectRevision::INITIAL,
        };
        for (index, path) in [
            "groups/a/projects/landscape/project.orproj",
            "groups/a/projects/portrait/project.orproj",
        ]
        .into_iter()
        .enumerate()
        {
            workspace
                .add_project(WorkspaceProject {
                    id: ProjectId::generate(),
                    path: path.to_owned(),
                    group: None,
                    forked_from: Some(origin),
                })
                .unwrap_or_else(|error| panic!("branch {index}: {error:?}"));
        }
        let branches: Vec<_> = workspace
            .projects
            .iter()
            .filter(|project| {
                project
                    .forked_from
                    .is_some_and(|fork| fork.parent == parent)
            })
            .collect();
        assert_eq!(branches.len(), 2);
        assert_eq!(
            workspace.projects.len(),
            3,
            "the master is still one project"
        );
    }

    /// A manifest survives a round trip through the filesystem, and an
    /// interrupted write cannot leave a workspace that will not open.
    #[test]
    fn a_manifest_survives_the_filesystem() {
        let directory = std::env::temp_dir().join(format!("or-workspace-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&directory).expect("directory");
        let mut workspace = a_workspace();
        workspace
            .add_project(project(1, "projects/a/project.orproj", None))
            .expect("project");

        save_workspace(&directory, &workspace).expect("save");
        assert!(Workspace::manifest_path(&directory).exists());
        assert_eq!(load_workspace(&directory).expect("load"), workspace);

        // A second save replaces the first rather than appending to it, so the
        // manifest is the current state and not a growing log.
        workspace.name = "Renamed".to_owned();
        save_workspace(&directory, &workspace).expect("resave");
        let reloaded = load_workspace(&directory).expect("reload");
        assert_eq!(reloaded.name, "Renamed");
        assert_eq!(reloaded.projects.len(), 1);

        // A folder with no manifest is a missing workspace, not a damaged one.
        let empty = directory.join("empty");
        std::fs::create_dir_all(&empty).expect("empty");
        assert!(matches!(load_workspace(&empty), Err(WorkspaceError::Io(_))));

        std::fs::remove_dir_all(&directory).expect("cleanup");
    }

    /// The skills a folder installs are listed by name and purpose, and a name
    /// that is not a folder cannot reach a file outside the workspace.
    #[test]
    fn the_installed_skills_are_listed_and_bounded() {
        let directory = std::env::temp_dir().join(format!("or-skills-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&directory).expect("directory");
        // A folder with no skills is an answer ("none"), not a failure.
        assert_eq!(agent_skills(&directory).expect("none"), Vec::new());

        let skills = directory.join(AGENT_SKILLS_DIR);
        std::fs::create_dir_all(skills.join("beta")).expect("beta");
        std::fs::create_dir_all(skills.join("alpha")).expect("alpha");
        std::fs::write(
            skills.join("alpha").join("SKILL.md"),
            "---\nname: alpha\ndescription: \"Do the first thing.\"\n---\n\n# Alpha\n",
        )
        .expect("alpha file");
        // No front matter at all: the folder still names a skill.
        std::fs::write(
            skills.join("beta").join("SKILL.md"),
            "# Beta\n\nNo front matter here.\n",
        )
        .expect("beta file");

        let listed = agent_skills(&directory).expect("listed");
        assert_eq!(
            listed
                .iter()
                .map(|skill| skill.name.as_str())
                .collect::<Vec<_>>(),
            ["alpha", "beta"],
            "sorted by name"
        );
        assert_eq!(listed[0].description, "Do the first thing.");
        assert_eq!(listed[1].description, "");
        assert_eq!(listed[0].summary(), "alpha — Do the first thing.");

        let text = agent_skill_text(&directory, "beta").expect("text");
        assert!(text.expect("beta").contains("No front matter here."));
        // A name is a folder name, so a path-shaped one finds nothing instead of
        // reading outside the workspace.
        assert_eq!(
            agent_skill_text(&directory, "../../etc").expect("traversal"),
            None
        );
        assert_eq!(agent_skill_text(&directory, "").expect("empty"), None);

        std::fs::remove_dir_all(&directory).expect("cleanup");
    }

    /// A scan reports a project the manifest records but the folder no longer
    /// holds, an identity that disagrees with the file, and a damaged file —
    /// without one of them stopping the others from being reported.
    #[test]
    fn a_scan_reports_what_the_folder_disagrees_with() {
        let root = std::env::temp_dir().join(format!("or-workspace-scan-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).expect("root");
        let mut workspace = a_workspace();
        let group = WorkspaceGroup {
            id: GroupId::generate(),
            name: "g".to_owned(),
            path: "groups/g".to_owned(),
            tags: Vec::new(),
        };
        workspace.add_group(group.clone()).expect("group");
        std::fs::create_dir_all(root.join(&group.path)).expect("group folder");

        // One project really on disk, recorded with the wrong identity.
        let present = root.join("a.orproj");
        or_core_save_placeholder(&present);
        let recorded = project(9, "a.orproj", Some(group.id));
        workspace.add_project(recorded.clone()).expect("project");
        // One named but absent.
        workspace
            .add_project(project(10, "gone.orproj", Some(group.id)))
            .expect("absent");
        // One present but not a project.
        std::fs::write(root.join("damaged.orproj"), "not a project").expect("damaged");
        workspace
            .add_project(project(11, "damaged.orproj", Some(group.id)))
            .expect("damaged entry");

        let findings = scan_workspace(&root, &workspace);
        assert!(
            findings.iter().any(|finding| matches!(
                finding,
                WorkspaceFinding::MissingProject { path, .. } if path == "gone.orproj"
            )),
            "{findings:?}"
        );
        assert!(
            findings.iter().any(|finding| matches!(
                finding,
                WorkspaceFinding::IdMismatch { recorded: r, .. } if *r == recorded.id
            )),
            "{findings:?}"
        );
        assert!(
            findings.iter().any(|finding| matches!(
                finding,
                WorkspaceFinding::Unreadable { path, .. } if path == "damaged.orproj"
            )),
            "{findings:?}"
        );
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    /// The scan helper writes a real, minimal project through the product's own
    /// writer so the identity it reports is the product's, not a fixture's.
    fn or_core_save_placeholder(path: &Path) {
        use crate::project_storage::save_project_file_atomic;
        let document = crate::ProjectDocument::new("Scan fixture");
        save_project_file_atomic(path, &document).expect("project file");
    }

    /// Names are usable as folder names and readable in a tab.
    #[test]
    fn a_name_that_cannot_be_a_folder_is_refused() {
        for name in ["", "  ", "a/b", "a\\b", " leading", "trailing "] {
            assert!(
                validate_name(name, "group").is_err(),
                "{name:?} must be refused"
            );
        }
        assert!(validate_name("episode-01", "group").is_ok());
    }
}
