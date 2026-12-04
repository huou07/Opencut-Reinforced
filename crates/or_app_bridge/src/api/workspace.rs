//! The workspace a person opened, as the app can draw it.
//!
//! `or_core::Workspace` landed with a format, four validated rules, a scan and a set of
//! CLI verbs, and nothing in the app read it: a workspace existed on disk and in the
//! terminal, and the Projects screen showed only a flat list of recent files. This
//! exposes the same model rather than a second description of it.
//!
//! The scan is a SEPARATE call from the load, for the reason the core keeps them
//! apart: opening a workspace must not read every project file in it. A workspace of a
//! thousand projects would otherwise cost a thousand decodes before the first pixel.

use std::path::Path;

use or_core::{Workspace, WorkspaceFinding};

use crate::api::views::ProjectBridgeError;

/// One project as the workspace knows it.
#[derive(Clone, Debug)]
pub struct WorkspaceProjectRecord {
    pub project_id: String,
    pub path: String,
    /// The group this project belongs to, or empty when it belongs to none.
    pub group_id: String,
    /// The parent project this one was forked from, or empty when it is a master.
    pub forked_from: String,
    /// The revision the fork parted at, as text, or empty when it is not a branch.
    pub forked_at_revision: String,
}

/// One group in the workspace.
#[derive(Clone, Debug)]
pub struct WorkspaceGroupRecord {
    pub group_id: String,
    pub name: String,
    /// The folder, relative to the manifest.
    pub path: String,
    pub tags: Vec<String>,
    /// How many projects name this group.
    ///
    /// Counted here rather than by the panel so two panels cannot disagree, and so a
    /// caller that only wants the tree does not have to correlate two lists.
    pub project_count: u32,
}

/// A workspace, ready to draw.
#[derive(Clone, Debug)]
pub struct WorkspaceView {
    pub workspace_id: String,
    pub name: String,
    /// The folder the manifest lives in, absolute.
    pub root: String,
    pub groups: Vec<WorkspaceGroupRecord>,
    /// Every project in the workspace, each naming its group.
    ///
    /// One flat list rather than a list per group: the panel groups them, and a caller
    /// that wants a count, a search or an id lookup should not have to walk a tree to
    /// get it. `group_id` is empty for a project in no group.
    pub projects: Vec<WorkspaceProjectRecord>,
    /// The projects that belong to no group, which is a legitimate place for one.
    pub loose_projects: Vec<WorkspaceProjectRecord>,
    pub project_count: u32,
}

/// One problem the scan found, in words a person can act on.
#[derive(Clone, Debug)]
pub struct WorkspaceFindingView {
    /// A stable kind, so the panel can group and icon them without parsing text.
    pub kind: String,
    pub message: String,
    /// The path the finding is about, relative to the manifest.
    pub path: String,
}

/// Reads a workspace from the folder holding its manifest.
///
/// A folder without a manifest is an error rather than an empty workspace: a reader
/// that invented one would report "agrees with its folder" about a folder that holds
/// no workspace, which is the shape of bug the CLI's `workspace_for_write` exists to
/// keep out of the read path.
pub fn load_workspace_view(root: String) -> Result<WorkspaceView, ProjectBridgeError> {
    let workspace = or_core::load_workspace(Path::new(&root)).map_err(workspace_error)?;
    Ok(view(&workspace, Path::new(&root)))
}

/// Audits a loaded workspace against the folder it lives in.
///
/// Separate from the load on purpose: a workspace opens without reading its projects,
/// and this is what reads them.
pub fn scan_workspace_view(root: String) -> Result<Vec<WorkspaceFindingView>, ProjectBridgeError> {
    let workspace = or_core::load_workspace(Path::new(&root)).map_err(workspace_error)?;
    let findings = or_core::scan_workspace(Path::new(&root), &workspace);
    Ok(findings.iter().map(finding_view).collect())
}

fn view(workspace: &Workspace, root: &Path) -> WorkspaceView {
    let groups = workspace
        .groups
        .iter()
        .map(|group| WorkspaceGroupRecord {
            group_id: group.id.to_string(),
            name: group.name.clone(),
            path: group.path.clone(),
            tags: group.tags.clone(),
            project_count: workspace
                .projects
                .iter()
                .filter(|project| project.group == Some(group.id))
                .count() as u32,
        })
        .collect();
    let projects: Vec<WorkspaceProjectRecord> =
        workspace.projects.iter().map(project_view).collect();
    let loose_projects: Vec<WorkspaceProjectRecord> = projects
        .iter()
        .filter(|project| project.group_id.is_empty())
        .cloned()
        .collect();
    let project_count = projects.len() as u32;
    WorkspaceView {
        workspace_id: workspace.id.to_string(),
        name: workspace.name.clone(),
        root: root.to_string_lossy().into_owned(),
        groups,
        projects,
        loose_projects,
        project_count,
    }
}

/// The projects inside one group, in the order the manifest stores them.
///
/// Private on purpose: it takes the core's own `Workspace`, and a public function with
/// a domain type in its signature makes the binding generator treat the model as an
/// opaque handle the app would have to own. The bridge's public surface is views and
/// strings; the model stays inside.
fn workspace_projects_in(workspace: &Workspace, group: &str) -> Vec<WorkspaceProjectRecord> {
    let group_id = workspace
        .groups
        .iter()
        .find(|candidate| candidate.name == group)
        .map(|candidate| candidate.id);
    let Some(group_id) = group_id else {
        return Vec::new();
    };
    workspace
        .projects
        .iter()
        .filter(|project| project.group == Some(group_id))
        .map(project_view)
        .collect()
}

/// Reads one group's projects from disk.
///
/// A group is asked for by name rather than by id because a name is what the panel
/// shows and what a caller has: an id is an implementation detail that a saved view
/// would have to carry, and a renamed group would break it.
pub fn load_workspace_group_projects(
    root: String,
    group: String,
) -> Result<Vec<WorkspaceProjectRecord>, ProjectBridgeError> {
    let workspace = or_core::load_workspace(Path::new(&root)).map_err(workspace_error)?;
    Ok(workspace_projects_in(&workspace, &group))
}

fn project_view(project: &or_core::WorkspaceProject) -> WorkspaceProjectRecord {
    WorkspaceProjectRecord {
        project_id: project.id.to_string(),
        path: project.path.clone(),
        group_id: project
            .group
            .map(|group| group.to_string())
            .unwrap_or_default(),
        forked_from: project
            .forked_from
            .as_ref()
            .map(|origin| origin.parent.to_string())
            .unwrap_or_default(),
        forked_at_revision: project
            .forked_from
            .as_ref()
            .map(|origin| origin.revision.value().to_string())
            .unwrap_or_default(),
    }
}

fn finding_view(finding: &WorkspaceFinding) -> WorkspaceFindingView {
    let kind = match finding {
        WorkspaceFinding::MissingProject { .. } => "missing_project",
        WorkspaceFinding::IdMismatch { .. } => "id_mismatch",
        WorkspaceFinding::Unreadable { .. } => "unreadable",
        WorkspaceFinding::MissingGroupFolder { .. } => "missing_group_folder",
    };
    WorkspaceFindingView {
        kind: kind.to_owned(),
        message: finding.to_string(),
        path: match finding {
            WorkspaceFinding::MissingProject { path, .. }
            | WorkspaceFinding::IdMismatch { path, .. }
            | WorkspaceFinding::Unreadable { path, .. }
            | WorkspaceFinding::MissingGroupFolder { path, .. } => path.clone(),
        },
    }
}

fn workspace_error(error: or_core::WorkspaceError) -> ProjectBridgeError {
    ProjectBridgeError {
        code: "WORKSPACE_UNREADABLE".to_owned(),
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use or_core::{GroupId, ProjectId, ProjectRevision, WorkspaceGroup, WorkspaceProject};

    fn workspace_with_two_groups() -> Workspace {
        let mut workspace = Workspace::new("Series A");
        let geometry = GroupId::generate();
        workspace.groups.push(WorkspaceGroup {
            id: geometry,
            name: "geometry".to_owned(),
            path: "groups/geometry".to_owned(),
            tags: vec!["series".to_owned()],
        });
        workspace.groups.push(WorkspaceGroup {
            id: GroupId::generate(),
            name: "shorts".to_owned(),
            path: "groups/shorts".to_owned(),
            tags: Vec::new(),
        });
        let master = ProjectId::generate();
        workspace.projects.push(WorkspaceProject {
            id: master,
            path: "groups/geometry/master.orproj".to_owned(),
            group: Some(geometry),
            forked_from: None,
        });
        workspace.projects.push(WorkspaceProject {
            id: ProjectId::generate(),
            path: "groups/geometry/portrait.orproj".to_owned(),
            group: Some(geometry),
            forked_from: Some(or_core::ProjectBranchOrigin {
                parent: master,
                revision: ProjectRevision::INITIAL,
            }),
        });
        workspace.projects.push(WorkspaceProject {
            id: ProjectId::generate(),
            path: "loose.orproj".to_owned(),
            group: None,
            forked_from: None,
        });
        workspace
    }

    /// The view counts each group's projects and keeps the loose ones apart.
    #[test]
    fn a_group_reports_how_many_projects_it_holds() {
        let workspace = workspace_with_two_groups();
        let view = view(&workspace, Path::new("/tmp/series"));
        assert_eq!(view.groups.len(), 2);
        assert_eq!(view.groups[0].name, "geometry");
        assert_eq!(view.groups[0].project_count, 2);
        assert_eq!(view.groups[1].project_count, 0);
        assert_eq!(view.project_count, 3);
        assert_eq!(
            view.loose_projects.len(),
            1,
            "a project in no group is a legitimate place for one"
        );
        assert_eq!(view.loose_projects[0].path, "loose.orproj");
        // One flat list as well, because a caller that wants a count, a search or an
        // id lookup should not have to walk a tree to get it.
        assert_eq!(view.projects.len(), 3);
        assert_eq!(
            view.projects
                .iter()
                .filter(|project| project.group_id.is_empty())
                .count(),
            1,
            "a loose project names no group, and empty is how the view says so"
        );
    }

    /// A fork reports its parent and the revision it parted at.
    #[test]
    fn a_branch_reports_its_parent() {
        let workspace = workspace_with_two_groups();
        let view = view(&workspace, Path::new("/tmp/series"));
        let projects = workspace_projects_in(&workspace, "geometry");
        assert_eq!(projects.len(), 2);
        let branch = projects
            .iter()
            .find(|project| !project.forked_from.is_empty())
            .expect("the fixture holds one branch");
        assert_eq!(branch.forked_from, projects[0].project_id);
        assert_eq!(branch.forked_at_revision, "0");
        let master = &projects[0];
        assert!(
            master.forked_from.is_empty(),
            "a master has no parent, and empty is how the view says so"
        );
        assert_eq!(view.groups[0].tags, vec!["series".to_owned()]);
    }

    /// Asking for a group by name that is not there returns nothing rather than
    /// every project, which is the shape of a filter that silently stops filtering.
    #[test]
    fn an_unknown_group_holds_nothing() {
        let workspace = workspace_with_two_groups();
        assert!(workspace_projects_in(&workspace, "nope").is_empty());
    }

    /// A folder with no manifest is refused, because a reader must not invent one.
    #[test]
    fn a_folder_without_a_manifest_is_an_error() {
        let directory = std::env::temp_dir().join(format!(
            "or-bridge-workspace-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&directory).expect("a scratch directory");
        let error = load_workspace_view(directory.to_string_lossy().into_owned())
            .expect_err("a folder with no workspace must be reported");
        assert_eq!(error.code, "WORKSPACE_UNREADABLE");
        let _ = std::fs::remove_dir_all(&directory);
    }
}
