//! What a workspace has open right now: tabs, the active tab, and each tab's own
//! view state.
//!
//! Deliberately **not** part of `workspace.rs`. That file records what a workspace
//! *contains* — a durable fact a person edits and a backup carries. This file
//! records what is *open* — a runtime fact that a restart may reasonably change,
//! that two windows may hold different answers to, and that no backup should
//! restore as if it were content.
//!
//! Keeping them apart is what makes the multi-project model honest: a project can
//! be in a workspace without being open, and open without having been saved. A
//! manifest that also stored tabs would make closing a tab look like an edit to a
//! shared file, and two OR windows on one workspace would fight over it.
//!
//! The state is still **saved** — restoring a workspace after a relaunch is a
//! requirement, not a nicety — but into its own file, at a path the caller names,
//! so it can live in the platform's application-data directory rather than in the
//! folder a person zips and hands to a colleague.

use crate::project::ProjectId;
use crate::workspace::WorkspaceId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// Format marker, so a foreign JSON file is refused rather than half-read.
pub const SESSION_FORMAT: &str = "opencut-reinforced-session";

/// The schema this build writes.
///
/// It moves when the shape changes in a way an older build would refuse, which is
/// the same rule the project file follows.
pub const CURRENT_SESSION_SCHEMA_VERSION: u32 = 1;

/// The file a workspace's open state is written to by default.
pub const SESSION_FILE_NAME: &str = "session.json";

/// How many tabs one session may hold.
///
/// A bound, not a target: each tab is a live project with its own decoders and
/// caches, so a session that claimed ten thousand is claiming memory this process
/// does not have.
pub const MAX_SESSION_TABS: usize = 64;

/// The largest session file accepted, so a damaged or hostile file cannot ask for
/// unbounded memory before the bound above is even checked.
pub const MAX_SESSION_FILE_BYTES: u64 = 256 * 1024;

/// Where the playhead was, and what was selected in one tab.
///
/// Every field is optional because a tab that was just opened has not been looked
/// at yet, and inventing a playhead of zero would silently move a restored tab to
/// the head of the timeline.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TabViewState {
    /// The playhead, as an exact rational number of seconds, in the same
    /// numerator/denominator pair the project file uses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playhead: Option<(i64, i64)>,
    /// The selected clip, when one was selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_clip: Option<String>,
    /// The selected track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_track: Option<String>,
    /// How far the timeline was scrolled, in pixels.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub scroll_pixels: i64,
    /// How far the viewer was zoomed, in per-mille of fit.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub zoom_per_mille: i64,
}

fn is_zero(value: &i64) -> bool {
    *value == 0
}

impl TabViewState {
    /// Whether this state says anything at all.
    ///
    /// A tab whose view was never touched stores nothing, so a session file stays
    /// small and a diff of it shows only what a person actually changed.
    pub fn is_empty(&self) -> bool {
        self.playhead.is_none()
            && self.selected_clip.is_none()
            && self.selected_track.is_none()
            && self.scroll_pixels == 0
            && self.zoom_per_mille == 0
    }

    /// Whether the playhead is a valid rational time.
    ///
    /// The denominator must be positive: a stored playhead of `5/0` is not a time
    /// and a restored tab built from it would either panic or silently sit at
    /// zero, which is the failure this check exists to make loud.
    pub fn is_valid(&self) -> bool {
        match self.playhead {
            None => true,
            Some((_, denominator)) => denominator > 0,
        }
    }
}

/// One open tab.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionTab {
    /// The project this tab shows.
    pub project: ProjectId,
    /// The absolute project path the tab was opened from.
    ///
    /// Absolute here, unlike the manifest: a session is machine-local state and a
    /// tab that opened a project outside the workspace folder is a legitimate
    /// thing to restore. The manifest is the portable record and stays relative.
    pub path: String,
    /// This tab's own view state.
    #[serde(default, skip_serializing_if = "TabViewState::is_empty")]
    pub view: TabViewState,
}

/// Everything a relaunch needs to put the window back.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceSession {
    /// The workspace this session belongs to, so a session file cannot be applied
    /// to the wrong workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<WorkspaceId>,
    /// The open tabs, in the order the person arranged them.
    ///
    /// Order is content: tab order is a decision the person made with a drag.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<SessionTab>,
    /// The tab that was in front, by project id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<ProjectId>,
}

/// Why a session could not be read or written.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SessionError {
    /// The file is larger than `MAX_SESSION_FILE_BYTES`.
    TooLarge,
    /// The file does not parse, or names the wrong format.
    Malformed(String),
    /// The session breaks one of the rules below.
    Invalid(String),
    /// The filesystem refused.
    Io(String),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => formatter.write_str("the session file is too large to be real"),
            Self::Malformed(detail) => {
                write!(formatter, "the session file could not be read: {detail}")
            }
            Self::Invalid(detail) => write!(formatter, "the session is not usable: {detail}"),
            Self::Io(detail) => {
                write!(formatter, "the session file could not be written: {detail}")
            }
        }
    }
}

impl std::error::Error for SessionError {}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionFileV1 {
    format: String,
    schema_version: u32,
    session: WorkspaceSession,
}

impl WorkspaceSession {
    /// An empty session.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether nothing is open.
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    /// The tab for one project, if it is open.
    pub fn tab(&self, project: ProjectId) -> Option<&SessionTab> {
        self.tabs.iter().find(|tab| tab.project == project)
    }

    /// Opens a project in a tab, or brings forward the one already open.
    ///
    /// A project is never open twice in one window: two tabs on one file would
    /// each hold their own document and the second save would silently discard
    /// the first tab's work. Opening an already-open project therefore reuses its
    /// tab and makes it active.
    pub fn open(
        &mut self,
        project: ProjectId,
        path: impl Into<String>,
    ) -> Result<(), SessionError> {
        if let Some(existing) = self.tabs.iter().position(|tab| tab.project == project) {
            self.active = Some(self.tabs[existing].project);
            return Ok(());
        }
        if self.tabs.len() >= MAX_SESSION_TABS {
            return Err(SessionError::Invalid(format!(
                "a session holds at most {MAX_SESSION_TABS} tabs"
            )));
        }
        let path = path.into();
        if path.trim().is_empty() {
            return Err(SessionError::Invalid(
                "a tab needs the path it was opened from".to_owned(),
            ));
        }
        self.tabs.push(SessionTab {
            project,
            path,
            view: TabViewState::default(),
        });
        self.active = Some(project);
        Ok(())
    }

    /// Closes one project's tab and chooses what becomes active.
    ///
    /// Closing the active tab activates its right-hand neighbour, or its left when
    /// it was last, which is what every tab strip does. Closing the only tab
    /// leaves nothing active, and the session says so rather than keeping an
    /// `active` that names no tab.
    pub fn close(&mut self, project: ProjectId) -> bool {
        let Some(index) = self.tabs.iter().position(|tab| tab.project == project) else {
            return false;
        };
        self.tabs.remove(index);
        if self.active == Some(project) {
            self.active = self
                .tabs
                .get(index)
                .or_else(|| self.tabs.get(index.checked_sub(1)?))
                .map(|tab| tab.project);
        }
        // An `active` naming a tab that is no longer open is the state that makes
        // a shell paint an empty editor and report no error.
        if self.active.is_some_and(|active| self.tab(active).is_none()) {
            self.active = self.tabs.first().map(|tab| tab.project);
        }
        true
    }

    /// Moves a tab to a new position, keeping the active tab active.
    pub fn move_tab(&mut self, project: ProjectId, to: usize) -> bool {
        let Some(index) = self.tabs.iter().position(|tab| tab.project == project) else {
            return false;
        };
        let to = to.min(self.tabs.len().saturating_sub(1));
        if index == to {
            return true;
        }
        let tab = self.tabs.remove(index);
        self.tabs.insert(to, tab);
        true
    }

    /// Makes one open tab active.
    pub fn activate(&mut self, project: ProjectId) -> bool {
        if self.tab(project).is_none() {
            return false;
        }
        self.active = Some(project);
        true
    }

    /// Records where the playhead is in one tab.
    pub fn set_view(&mut self, project: ProjectId, view: TabViewState) -> Result<(), SessionError> {
        if !view.is_valid() {
            return Err(SessionError::Invalid(
                "a playhead needs a positive denominator".to_owned(),
            ));
        }
        let tab = self
            .tabs
            .iter_mut()
            .find(|tab| tab.project == project)
            .ok_or_else(|| {
                SessionError::Invalid("that project is not open in this session".to_owned())
            })?;
        tab.view = view;
        Ok(())
    }

    /// Checks every rule a stored session must hold.
    ///
    /// Run on both read and write, so a hand-edited file is refused at open rather
    /// than producing a window that half-restores.
    pub fn validate(&self) -> Result<(), SessionError> {
        if self.tabs.len() > MAX_SESSION_TABS {
            return Err(SessionError::Invalid(format!(
                "a session holds at most {MAX_SESSION_TABS} tabs"
            )));
        }
        let mut seen: HashMap<ProjectId, &str> = HashMap::new();
        for tab in &self.tabs {
            if let Some(previous) = seen.insert(tab.project, tab.path.as_str()) {
                return Err(SessionError::Invalid(format!(
                    "the same project is open twice ({} and {})",
                    previous, tab.path
                )));
            }
            if tab.path.trim().is_empty() {
                return Err(SessionError::Invalid(
                    "a tab has no project path".to_owned(),
                ));
            }
            if !tab.view.is_valid() {
                return Err(SessionError::Invalid(
                    "a tab carries a playhead with no positive denominator".to_owned(),
                ));
            }
        }
        if let Some(active) = self.active
            && !seen.contains_key(&active)
        {
            return Err(SessionError::Invalid(
                "the active tab names a project that is not open".to_owned(),
            ));
        }
        Ok(())
    }

    /// The bytes a session file holds.
    pub fn encode(&self) -> Result<Vec<u8>, SessionError> {
        self.validate()?;
        let file = SessionFileV1 {
            format: SESSION_FORMAT.to_owned(),
            schema_version: CURRENT_SESSION_SCHEMA_VERSION,
            session: self.clone(),
        };
        serde_json::to_vec_pretty(&file).map_err(|error| SessionError::Malformed(error.to_string()))
    }

    /// Reads a session from bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, SessionError> {
        let file: SessionFileV1 = serde_json::from_slice(bytes)
            .map_err(|error| SessionError::Malformed(error.to_string()))?;
        if file.format != SESSION_FORMAT {
            return Err(SessionError::Malformed(format!(
                "expected {SESSION_FORMAT}, found {}",
                file.format
            )));
        }
        if file.schema_version > CURRENT_SESSION_SCHEMA_VERSION {
            return Err(SessionError::Malformed(format!(
                "the session was written by a newer build (schema {})",
                file.schema_version
            )));
        }
        file.session.validate()?;
        Ok(file.session)
    }
}

/// Reads a session file, treating a missing file as an empty session.
///
/// A missing file is the first launch and is not an error. A *present* file that
/// cannot be read **is** an error: silently starting empty would look like the
/// person's tabs vanished.
pub fn load_session(path: &Path) -> Result<WorkspaceSession, SessionError> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(WorkspaceSession::new());
        }
        Err(error) => return Err(SessionError::Io(error.to_string())),
    };
    if metadata.len() > MAX_SESSION_FILE_BYTES {
        return Err(SessionError::TooLarge);
    }
    let bytes = std::fs::read(path).map_err(|error| SessionError::Io(error.to_string()))?;
    WorkspaceSession::decode(&bytes)
}

/// Writes a session file atomically, through the same storage boundary project
/// saves use.
pub fn save_session(path: &Path, session: &WorkspaceSession) -> Result<(), SessionError> {
    session.validate()?;
    let bytes = session.encode()?;
    crate::project_storage::atomic_replace_bytes(path, &bytes)
        .map_err(|error| SessionError::Io(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> ProjectId {
        ProjectId::generate()
    }

    #[test]
    fn a_project_is_never_open_in_two_tabs() {
        let id = project();
        let mut session = WorkspaceSession::new();
        session.open(id, "/a.orproj").unwrap();
        session.open(project(), "/b.orproj").unwrap();
        session.open(id, "/a.orproj").unwrap();
        assert_eq!(session.tabs.len(), 2, "the second open must reuse the tab");
        assert_eq!(session.active, Some(id), "and it must come to the front");
    }

    #[test]
    fn closing_the_active_tab_activates_its_neighbour() {
        let first = project();
        let second = project();
        let third = project();
        let mut session = WorkspaceSession::new();
        session.open(first, "/1.orproj").unwrap();
        session.open(second, "/2.orproj").unwrap();
        session.open(third, "/3.orproj").unwrap();
        assert!(session.activate(second));
        assert!(session.close(second));
        assert_eq!(
            session.active,
            Some(third),
            "closing a middle tab must activate the one to its right"
        );
        assert!(session.close(third));
        assert_eq!(
            session.active,
            Some(first),
            "closing the last tab must fall back to its left"
        );
        assert!(session.close(first));
        assert_eq!(session.active, None, "an empty session has no active tab");
    }

    #[test]
    fn closing_a_project_that_is_not_open_changes_nothing() {
        let mut session = WorkspaceSession::new();
        let project = project();
        session.open(project, "/a.orproj").unwrap();
        assert!(!session.close(self::project()));
        assert_eq!(session.tabs.len(), 1);
        assert_eq!(session.active, Some(project));
    }

    #[test]
    fn moving_a_tab_keeps_the_active_one_active() {
        let first = project();
        let second = project();
        let third = project();
        let mut session = WorkspaceSession::new();
        session.open(first, "/1.orproj").unwrap();
        session.open(second, "/2.orproj").unwrap();
        session.open(third, "/3.orproj").unwrap();
        assert!(session.activate(first));
        assert!(session.move_tab(first, 2));
        assert_eq!(
            session
                .tabs
                .iter()
                .map(|tab| tab.project)
                .collect::<Vec<_>>(),
            vec![second, third, first]
        );
        assert_eq!(
            session.active,
            Some(first),
            "a drag must not change which tab is in front"
        );
    }

    #[test]
    fn a_session_round_trips_through_its_file() {
        let first = project();
        let second = project();
        let mut session = WorkspaceSession::new();
        session.workspace = Some(WorkspaceId::generate());
        session.open(first, "/1.orproj").unwrap();
        session.open(second, "/2.orproj").unwrap();
        session
            .set_view(
                second,
                TabViewState {
                    playhead: Some((7, 2)),
                    selected_clip: Some("clip-7".to_owned()),
                    ..TabViewState::default()
                },
            )
            .unwrap();
        let bytes = session.encode().unwrap();
        let read = WorkspaceSession::decode(&bytes).unwrap();
        assert_eq!(read, session);
        assert_eq!(read.tab(second).unwrap().view.playhead, Some((7, 2)));
    }

    #[test]
    fn a_playhead_with_no_denominator_is_refused() {
        let id = project();
        let mut session = WorkspaceSession::new();
        session.open(id, "/a.orproj").unwrap();
        let error = session
            .set_view(
                id,
                TabViewState {
                    playhead: Some((5, 0)),
                    ..TabViewState::default()
                },
            )
            .expect_err("a zero denominator is not a time");
        assert!(error.to_string().contains("positive denominator"));
    }

    /// `validate` refuses a bad playhead even when `set_view` was not used.
    ///
    /// `set_view` already checks this, so the only way to reach `validate`'s own
    /// check is a hand-edited file — which is exactly the case the check exists
    /// for. Without this lane, deleting the check left every test green, because
    /// the only other route into a session went through `set_view`.
    #[test]
    fn a_hand_edited_file_cannot_smuggle_a_bad_playhead_past_validation() {
        let id = project();
        let mut session = WorkspaceSession::new();
        session.open(id, "/a.orproj").unwrap();
        session.tabs[0].view.playhead = Some((3, 0));
        let error = session
            .encode()
            .expect_err("a zero-denominator playhead must be refused at encode");
        assert!(
            error.to_string().contains("positive denominator"),
            "{error}"
        );

        // And the same file refuses to load, so a hand edit cannot get in through
        // the reader either.
        let bytes = br#"{
            "format": "opencut-reinforced-session",
            "schema_version": 1,
            "session": {
                "tabs": [
                    {
                        "project": "8ab5fc96-d377-41ed-ac1c-49aa6caf37bf",
                        "path": "/a.orproj",
                        "view": { "playhead": [3, 0] }
                    }
                ],
                "active": "8ab5fc96-d377-41ed-ac1c-49aa6caf37bf"
            }
        }"#;
        let error = WorkspaceSession::decode(bytes).expect_err("the reader must refuse it too");
        assert!(
            error.to_string().contains("positive denominator"),
            "{error}"
        );
    }

    #[test]
    fn the_same_project_cannot_be_stored_twice() {
        let id = project();
        let mut session = WorkspaceSession::new();
        session.open(id, "/a.orproj").unwrap();
        // A hand-edited file, which is the only way to reach this state.
        session.tabs.push(SessionTab {
            project: id,
            path: "/a-again.orproj".to_owned(),
            view: TabViewState::default(),
        });
        let error = session.encode().expect_err("a duplicate must be refused");
        assert!(error.to_string().contains("open twice"), "{error}");
    }

    #[test]
    fn an_active_tab_that_is_not_open_is_refused() {
        let id = project();
        let mut session = WorkspaceSession::new();
        session.open(id, "/a.orproj").unwrap();
        session.active = Some(project());
        let error = session
            .encode()
            .expect_err("a dangling active tab must be refused");
        assert!(error.to_string().contains("not open"), "{error}");
    }

    #[test]
    fn a_foreign_file_is_refused_rather_than_half_read() {
        let bytes = br#"{"format":"something-else","schema_version":1,"session":{}}"#;
        let error = WorkspaceSession::decode(bytes).expect_err("a foreign format must be refused");
        assert!(
            error
                .to_string()
                .contains("expected opencut-reinforced-session")
        );
    }

    #[test]
    fn a_newer_schema_is_refused_with_its_version() {
        let bytes = br#"{"format":"opencut-reinforced-session","schema_version":99,"session":{}}"#;
        let error = WorkspaceSession::decode(bytes).expect_err("a newer schema must be refused");
        assert!(error.to_string().contains("newer build"), "{error}");
        assert!(error.to_string().contains("99"), "{error}");
    }

    #[test]
    fn an_untouched_tab_stores_no_view_state() {
        let id = project();
        let mut session = WorkspaceSession::new();
        session.open(id, "/a.orproj").unwrap();
        let bytes = session.encode().unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(
            !text.contains("view"),
            "a tab nobody looked at must not store a view: {text}"
        );
    }

    #[test]
    fn a_missing_file_is_an_empty_session_but_a_broken_one_is_an_error() {
        let directory = std::env::temp_dir().join(format!(
            "or-session-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join(SESSION_FILE_NAME);
        let empty = load_session(&path).expect("a missing file is the first launch");
        assert!(empty.is_empty());

        std::fs::write(&path, b"{ not json").unwrap();
        let error = load_session(&path).expect_err("a present but broken file must be reported");
        assert!(!error.to_string().is_empty());

        // A saved empty session reads back as an empty session, and the file
        // exists afterwards — the point is that writing an empty session is
        // legal, not that it suddenly contains something.
        let session = WorkspaceSession::new();
        save_session(&path, &session).unwrap();
        assert!(path.is_file(), "a saved session writes a file");
        assert!(load_session(&path).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&directory);
    }
}
