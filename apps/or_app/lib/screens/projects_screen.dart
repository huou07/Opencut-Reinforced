import 'package:flutter/material.dart';

import '../design/or_spacing.dart';
import '../project/active_project_card.dart';
import '../project/project_gateway.dart';
import '../project/recent_projects.dart';
import '../support/host_platform.dart';
import '../widgets/or_widgets.dart';
import 'recent_projects_list.dart';
import 'workspace_panel.dart';

class ProjectsScreen extends StatelessWidget {
  const ProjectsScreen({
    super.key,
    required this.project,
    required this.canPickProjects,
    required this.onNewProject,
    required this.onOpenProject,
    required this.onOpenWorkspace,
    required this.onRenameProject,
    required this.onSaveProject,
    required this.onCloseProject,
    required this.recentProjects,
    required this.recentProjectsLoaded,
    required this.recentProjectsUnavailable,
    required this.onOpenRecentProject,
    this.workspace,
    this.workspaceLoading = false,
    this.workspaceError,
    this.workspaceFindings = const [],
    this.onOpenWorkspaceProject,
  });

  final ProjectReadModel? project;
  final bool canPickProjects;
  final VoidCallback onNewProject;
  final VoidCallback onOpenProject;
  final VoidCallback onOpenWorkspace;
  final VoidCallback onRenameProject;
  final VoidCallback onSaveProject;
  final VoidCallback onCloseProject;
  final List<RecentProject> recentProjects;
  final bool recentProjectsLoaded;
  final bool recentProjectsUnavailable;
  final ValueChanged<RecentProject> onOpenRecentProject;

  /// The workspace the active project belongs to.
  ///
  /// Belongs here rather than in a destination of its own: a series is a way of
  /// looking at projects, and a multi-project workspace that lived in another tab
  /// would be a place a person has to remember to visit.
  final WorkspaceTree? workspace;
  final bool workspaceLoading;
  final String? workspaceError;
  final List<String> workspaceFindings;
  final ValueChanged<WorkspaceProjectItem>? onOpenWorkspaceProject;

  @override
  Widget build(BuildContext context) {
    const androidMessage = HostPlatform.projectFileAccessUnavailableReason;

    return OrPageLayout(
      title: 'Projects',
      subtitle: 'Create or open an .orproj project',
      // Named so a scenario can travel this page instead of guessing at the first
      // Scrollable. Measured 2026-12-08 at `text_scale: 3.0`: the Workspace panel
      // above Recent Projects is tall enough that the first recent row is built at
      // `top 1069` in a 800 px window, and `save-reopen`, `reopen-twice` and
      // `clip-speed` all answered `not_hittable … covered by RenderAnimatedOpacity`,
      // which is a tap refused over a row it cannot reach. `home`, `library` and
      // `settings` already carry this key for the same reason.
      scrollKey: const ValueKey('projects-scroll'),
      action: Wrap(
        alignment: WrapAlignment.end,
        crossAxisAlignment: WrapCrossAlignment.center,
        spacing: OrSpacing.x2,
        runSpacing: OrSpacing.x1,
        children: [
          if (canPickProjects)
            FilledButton.icon(
              key: const ValueKey('projects-new-project'),
              onPressed: onNewProject,
              icon: const Icon(Icons.add_outlined),
              label: const Text('New Project'),
            )
          else
            OrUnavailableButton(
              key: const ValueKey('projects-new-project'),
              label: 'New Project',
              icon: Icons.add_outlined,
              primary: true,
              reason: androidMessage,
              onPressed: onNewProject,
            ),
          if (canPickProjects)
            OutlinedButton.icon(
              key: const ValueKey('projects-open-project-action'),
              onPressed: onOpenProject,
              icon: const Icon(Icons.folder_open_outlined),
              label: const Text('Open Project'),
            ),
        ],
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (project case final active?)
            ActiveProjectCard(
              project: active,
              onOpen: onOpenWorkspace,
              onSave: onSaveProject,
              onRename: onRenameProject,
              onClose: onCloseProject,
            )
          else
            OrPanel(
              title: 'Projects',
              padding: EdgeInsets.zero,
              child: Column(
                children: [
                  const OrEmptyState(
                    title: 'No active project',
                    message: 'Create a project or open an existing .orproj file to begin.',
                  ),
                  Padding(
                    padding: const EdgeInsets.only(bottom: OrSpacing.x4),
                    child: canPickProjects
                        ? OutlinedButton.icon(
                            key: const ValueKey('projects-open-project'),
                            onPressed: onOpenProject,
                            icon: const Icon(Icons.folder_open_outlined),
                            label: const Text('Open Project'),
                          )
                        : OrUnavailableButton(
                            key: const ValueKey('projects-open-project'),
                            label: 'Open Project',
                            icon: Icons.folder_open_outlined,
                            reason: androidMessage,
                            onPressed: onOpenProject,
                          ),
                  ),
                ],
              ),
            ),
          const SizedBox(height: OrSpacing.x6),
          // A series that could NOT be read draws the panel too. The shell nulls the
          // tree when the read throws, so drawing on `workspace != null` alone showed
          // nothing at all: the failure report was built, passed down, and then never
          // mounted, and a person got an empty Projects screen instead of the reason.
          // The panel checks `error` before it checks for an empty tree, so the reason
          // is what appears.
          if (workspace != null || workspaceError != null)
            OrPanel(
              title: 'Workspace',
              padding: EdgeInsets.zero,
              child: WorkspacePanel(
                tree: workspace ?? WorkspaceTree.empty,
                loading: workspaceLoading,
                error: workspaceError,
                findings: workspaceFindings,
                onOpenProject: onOpenWorkspaceProject,
              ),
            ),
          if (workspace != null || workspaceError != null)
            const SizedBox(height: OrSpacing.x6),
          OrPanel(
            title: 'Recent Projects',
            padding: EdgeInsets.zero,
            child: RecentProjectsList(
              projects: recentProjects,
              loaded: recentProjectsLoaded,
              unavailable: recentProjectsUnavailable,
              onOpen: onOpenRecentProject,
            ),
          ),
        ],
      ),
    );
  }
}
