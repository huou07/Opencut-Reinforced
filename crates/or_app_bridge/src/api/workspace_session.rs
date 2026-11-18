//! The window's own tab list, persisted so a restart can reopen what was open.
//!
//! The Rust session model (`or_core::WorkspaceSession`) landed before this bridge
//! did, which meant the shell had a tab strip nothing could restore: closing the app
//! lost the row of open projects even though the model that describes it was sitting
//! there with a format, a schema number and thirteen lanes. This exposes that model
//! rather than inventing a second description of the same thing.
//!
//! The file lives where the app puts machine-local state, **not** in the workspace
//! manifest: a tab is not content (closing one must not look like an edit to a shared
//! file), two OR windows would fight over one tab list, and a backup should not carry
//! somebody's open tabs.

use std::path::Path;

use crate::api::views::ProjectBridgeError;

/// One remembered tab: which project, which file, and what the person was looking at.
#[derive(Clone, Debug)]
pub struct RememberedTab {
    pub project_id: String,
    pub path: String,
    /// The playhead as `numerator/denominator`, or empty when none was stored.
    pub playhead: String,
    pub selected_clip_id: Option<String>,
    pub selected_track_id: Option<String>,
    pub scroll_pixels: i64,
    pub zoom_per_mille: i64,
}

/// What the window remembered: the tabs, in order, and which one was in front.
#[derive(Clone, Debug)]
pub struct RememberedSession {
    /// Empty when the file does not exist yet, which is the first launch.
    pub tabs: Vec<RememberedTab>,
    /// The project id of the tab that was in front, or empty when none was.
    pub active_project_id: String,
}

/// Reads the session file, reporting a broken one rather than silently starting over.
///
/// A missing file is an empty session — that is the first launch, not an error. A
/// present-but-unreadable file is an error, because a person whose tabs vanished
/// deserves to know why instead of assuming they closed them.
pub fn load_workspace_session(path: String) -> Result<RememberedSession, ProjectBridgeError> {
    let session = or_core::load_session(Path::new(&path)).map_err(session_error)?;
    Ok(RememberedSession {
        tabs: session
            .tabs
            .iter()
            .map(|tab| RememberedTab {
                project_id: tab.project.to_string(),
                path: tab.path.clone(),
                playhead: tab
                    .view
                    .playhead
                    .map(|(numerator, denominator)| format!("{numerator}/{denominator}"))
                    .unwrap_or_default(),
                selected_clip_id: tab.view.selected_clip.clone(),
                selected_track_id: tab.view.selected_track.clone(),
                scroll_pixels: tab.view.scroll_pixels,
                zoom_per_mille: tab.view.zoom_per_mille,
            })
            .collect(),
        active_project_id: session
            .active
            .map(|project| project.to_string())
            .unwrap_or_default(),
    })
}

/// Writes the session file, atomically.
///
/// The state is rebuilt through the model's own methods rather than written as JSON
/// here: `open` is what refuses a project twice in one window, and a second writer
/// that skipped it would produce a file the model refuses to read back.
pub fn save_workspace_session(
    path: String,
    tabs: Vec<RememberedTab>,
    active_project_id: String,
) -> Result<(), ProjectBridgeError> {
    let mut session = or_core::WorkspaceSession::new();
    for tab in &tabs {
        let project =
            tab.project_id
                .parse::<or_core::ProjectId>()
                .map_err(|_| ProjectBridgeError {
                    code: "INVALID_PROJECT_ID".to_owned(),
                    message: format!("{} is not a project id", tab.project_id),
                })?;
        session
            .open(project, tab.path.clone())
            .map_err(session_error)?;
        if let Some(view) = tab_view(tab)? {
            session.set_view(project, view).map_err(session_error)?;
        }
    }
    if !active_project_id.is_empty() {
        let active = active_project_id
            .parse::<or_core::ProjectId>()
            .map_err(|_| ProjectBridgeError {
                code: "INVALID_PROJECT_ID".to_owned(),
                message: format!("{active_project_id} is not a project id"),
            })?;
        // Activating a tab that is not open is refused by the model, so a stale
        // active id from the panel becomes "no active tab" rather than an error that
        // loses the whole session.
        session.activate(active);
    }
    or_core::save_session(Path::new(&path), &session).map_err(session_error)
}

/// The view a remembered tab carries, or `None` when it carries nothing.
///
/// A tab nobody looked at must store no view — the model asserts that, and this
/// returns `None` rather than a default view so an untouched tab stays untouched.
fn tab_view(tab: &RememberedTab) -> Result<Option<or_core::TabViewState>, ProjectBridgeError> {
    let playhead = if tab.playhead.is_empty() {
        None
    } else {
        let (numerator, denominator) =
            tab.playhead
                .split_once('/')
                .ok_or_else(|| ProjectBridgeError {
                    code: "INVALID_PLAYHEAD".to_owned(),
                    message: "a playhead is numerator/denominator".to_owned(),
                })?;
        let numerator = numerator.parse::<i64>().map_err(|_| ProjectBridgeError {
            code: "INVALID_PLAYHEAD".to_owned(),
            message: format!("{numerator} is not a numerator"),
        })?;
        let denominator = denominator.parse::<i64>().map_err(|_| ProjectBridgeError {
            code: "INVALID_PLAYHEAD".to_owned(),
            message: format!("{denominator} is not a denominator"),
        })?;
        Some((numerator, denominator))
    };
    // The model stores selections as the ids it was given rather than as parsed
    // types, so the bridge hands back exactly what it received.
    let selected_clip = tab.selected_clip_id.clone().filter(|id| !id.is_empty());
    let selected_track = tab.selected_track_id.clone().filter(|id| !id.is_empty());
    if playhead.is_none()
        && selected_clip.is_none()
        && selected_track.is_none()
        && tab.scroll_pixels == 0
        && tab.zoom_per_mille == 0
    {
        return Ok(None);
    }
    Ok(Some(or_core::TabViewState {
        playhead,
        selected_clip,
        selected_track,
        scroll_pixels: tab.scroll_pixels,
        zoom_per_mille: tab.zoom_per_mille,
    }))
}

fn session_error(error: or_core::SessionError) -> ProjectBridgeError {
    ProjectBridgeError {
        code: "SESSION_UNREADABLE".to_owned(),
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "or-bridge-session-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&directory).expect("a scratch directory");
        directory.join(or_core::SESSION_FILE_NAME)
    }

    fn tab(project: or_core::ProjectId, path: &str) -> RememberedTab {
        RememberedTab {
            project_id: project.to_string(),
            path: path.to_owned(),
            playhead: String::new(),
            selected_clip_id: None,
            selected_track_id: None,
            scroll_pixels: 0,
            zoom_per_mille: 0,
        }
    }

    /// A saved session comes back with the same tabs, order and active tab.
    #[test]
    fn a_session_survives_a_save_and_a_load() {
        let path = scratch("roundtrip");
        let first = or_core::ProjectId::generate();
        let second = or_core::ProjectId::generate();
        save_workspace_session(
            path.to_string_lossy().into_owned(),
            vec![tab(first, "/one.orproj"), tab(second, "/two.orproj")],
            second.to_string(),
        )
        .expect("the session must save");
        let loaded = load_workspace_session(path.to_string_lossy().into_owned())
            .expect("the session must load");
        assert_eq!(loaded.tabs.len(), 2);
        assert_eq!(loaded.tabs[0].path, "/one.orproj");
        assert_eq!(loaded.tabs[1].project_id, second.to_string());
        assert_eq!(loaded.active_project_id, second.to_string());
    }

    /// A tab's view survives, including the playhead as an exact fraction.
    #[test]
    fn a_playhead_survives_as_a_fraction() {
        let path = scratch("playhead");
        let project = or_core::ProjectId::generate();
        let mut remembered = tab(project, "/view.orproj");
        remembered.playhead = "7/3".to_owned();
        remembered.scroll_pixels = 128;
        remembered.zoom_per_mille = 250;
        save_workspace_session(
            path.to_string_lossy().into_owned(),
            vec![remembered],
            project.to_string(),
        )
        .expect("the session must save");
        let loaded = load_workspace_session(path.to_string_lossy().into_owned())
            .expect("the session must load");
        assert_eq!(loaded.tabs[0].playhead, "7/3");
        assert_eq!(loaded.tabs[0].zoom_per_mille, 250);
        assert_eq!(loaded.tabs[0].scroll_pixels, 128);
    }

    /// A tab nobody looked at stores no view, so the file stays minimal.
    #[test]
    fn an_untouched_tab_stores_no_view() {
        let path = scratch("untouched");
        let project = or_core::ProjectId::generate();
        save_workspace_session(
            path.to_string_lossy().into_owned(),
            vec![tab(project, "/plain.orproj")],
            project.to_string(),
        )
        .expect("the session must save");
        let text = std::fs::read_to_string(&path).expect("the file must exist");
        assert!(
            !text.contains("view"),
            "an untouched tab must not store a view: {text}"
        );
    }

    /// A missing file is an empty session; the first launch is not an error.
    #[test]
    fn a_missing_file_is_an_empty_session() {
        let path = scratch("missing");
        let loaded = load_workspace_session(path.to_string_lossy().into_owned())
            .expect("a missing file is the first launch");
        assert!(loaded.tabs.is_empty());
        assert!(loaded.active_project_id.is_empty());
    }

    /// A present but unreadable file is reported, not silently replaced.
    #[test]
    fn a_broken_file_is_reported() {
        let path = scratch("broken");
        std::fs::write(&path, b"{ not json").expect("the fixture must write");
        let error = load_workspace_session(path.to_string_lossy().into_owned())
            .expect_err("a broken file must be reported");
        assert_eq!(error.code, "SESSION_UNREADABLE");
        assert!(!error.message.is_empty());
    }

    /// A malformed playhead is refused with the reason, not dropped.
    #[test]
    fn a_malformed_playhead_is_refused() {
        let path = scratch("badplayhead");
        let project = or_core::ProjectId::generate();
        let mut remembered = tab(project, "/bad.orproj");
        remembered.playhead = "seven".to_owned();
        let error = save_workspace_session(
            path.to_string_lossy().into_owned(),
            vec![remembered],
            project.to_string(),
        )
        .expect_err("a malformed playhead must be refused");
        assert_eq!(error.code, "INVALID_PLAYHEAD");
    }

    /// A stale active id loses no tabs, and the file never names a tab that is gone.
    ///
    /// The model's `open` already selects the tab it opens, so after a stale
    /// activation the active tab is that one rather than nothing — which is the right
    /// answer for a window whose only tab is visibly in front. What must never happen
    /// is an `active` naming a project the session does not hold, because a restore
    /// would then look for a tab that is not there.
    #[test]
    fn a_stale_active_id_does_not_lose_the_tabs() {
        let path = scratch("staleactive");
        let open = or_core::ProjectId::generate();
        let closed = or_core::ProjectId::generate();
        save_workspace_session(
            path.to_string_lossy().into_owned(),
            vec![tab(open, "/open.orproj")],
            closed.to_string(),
        )
        .expect("a stale active id is not a save failure");
        let loaded = load_workspace_session(path.to_string_lossy().into_owned())
            .expect("the session must load");
        assert_eq!(loaded.tabs.len(), 1);
        assert_eq!(
            loaded.active_project_id,
            open.to_string(),
            "the active tab must be a tab the session actually holds"
        );
    }
}
