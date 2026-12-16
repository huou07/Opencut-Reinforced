import 'dart:io';

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../support/file_name.dart';

/// One project as the workspace panel shows it.
///
/// Deliberately not the bridge's own type: a panel should not depend on a generated
/// class, because the generated classes change whenever the bridge does and the panel
/// is the part a person looks at.
class WorkspaceProjectItem {
  const WorkspaceProjectItem({
    required this.projectId,
    required this.path,
    required this.name,
    this.parentId,
    this.forkedAtRevision,
  });

  final String projectId;
  final String path;
  final String name;

  /// The project this one was forked from, or null when it is a master.
  final String? parentId;

  /// The revision the fork parted at, as text.
  final String? forkedAtRevision;

  bool get isBranch => parentId != null;

  /// The file's own name, which is the last resort before an id.
  ///
  /// One rule for every surface that names a file: `fileNameOf` in
  /// `apps/or_app/lib/support/file_name.dart` (evidence §118).
  static String fileName(String path) => fileNameOf(path);
}

/// One group: a name, its tags and the projects it holds.
class WorkspaceGroupItem {
  const WorkspaceGroupItem({
    required this.groupId,
    required this.name,
    required this.path,
    this.tags = const [],
    this.projects = const [],
  });

  final String groupId;
  final String name;
  final String path;
  final List<String> tags;
  final List<WorkspaceProjectItem> projects;
}

/// The workspace as the Projects screen draws it.
class WorkspaceTree {
  const WorkspaceTree({
    required this.name,
    required this.root,
    this.groups = const [],
    this.loose = const [],
  });

  final String name;
  final String root;
  final List<WorkspaceGroupItem> groups;
  final List<WorkspaceProjectItem> loose;

  int get projectCount =>
      loose.length +
      groups.fold(0, (sum, group) => sum + group.projects.length);

  int get branchCount {
    var branches = 0;
    for (final project in loose) {
      if (project.isBranch) branches++;
    }
    for (final group in groups) {
      for (final project in group.projects) {
        if (project.isBranch) branches++;
      }
    }
    return branches;
  }

  bool get isEmpty => projectCount == 0;

  static const WorkspaceTree empty = WorkspaceTree(name: '', root: '');
}

/// A workspace drawn as groups and the branches inside them.
///
/// The panel exists because the workspace model was reachable only from a terminal:
/// `or workspace group`/`add`/`fork` built a real folder with a real manifest, and the
/// Projects screen showed a flat list of recent files that could not tell a master
/// from a branch or say which series either belonged to.
class WorkspacePanel extends StatelessWidget {
  const WorkspacePanel({
    super.key,
    required this.tree,
    this.onOpenProject,
    this.loading = false,
    this.error,
    this.findings = const [],
  });

  final WorkspaceTree tree;

  /// Opens one project by its path. Null when there is no session to open it in.
  final ValueChanged<WorkspaceProjectItem>? onOpenProject;

  final bool loading;

  /// What went wrong reading the workspace, if anything.
  final String? error;

  /// Problems the scan found, in words a person can act on.
  final List<String> findings;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    if (loading) {
      return Padding(
        key: const ValueKey('workspace-loading'),
        padding: const EdgeInsets.all(OrSpacing.x4),
        child: Row(
          children: [
            const SizedBox(
              width: 14,
              height: 14,
              child: CircularProgressIndicator(strokeWidth: 1.5),
            ),
            const SizedBox(width: OrSpacing.x2),
            // A sentence in a `Row` is unbounded: measured 2026-12-07 at 320 wide
            // with a 200 % text setting the Projects list drew `A RenderFlex
            // overflowed by 224 pixels on the right.` from
            // `workspace_panel.dart:131`, so the sentence that says what the list
            // is doing was drawn past the panel.
            Flexible(
              child: Text(
                'Reading the workspace…',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
            ),
          ],
        ),
      );
    }
    final failure = error;
    if (failure != null) {
      return Padding(
        key: const ValueKey('workspace-error'),
        padding: const EdgeInsets.all(OrSpacing.x4),
        child: Text(
          failure,
          style: TextStyle(color: OrColors.warning, fontSize: OrType.tinySize),
        ),
      );
    }
    if (tree.isEmpty && findings.isEmpty) {
      return const SizedBox.shrink();
    }
    return Column(
      key: const ValueKey('workspace-tree'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(
            OrSpacing.x4,
            OrSpacing.x3,
            OrSpacing.x4,
            OrSpacing.x1,
          ),
          child: Row(
            children: [
              Expanded(
                child: Text(
                  tree.name,
                  key: const ValueKey('workspace-name'),
                  style: theme.textTheme.titleSmall?.copyWith(
                    color: OrColors.text,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
              Text(
                _summary(tree),
                key: const ValueKey('workspace-summary'),
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
            ],
          ),
        ),
        if (findings.isNotEmpty)
          Padding(
            key: const ValueKey('workspace-findings'),
            padding: const EdgeInsets.fromLTRB(
              OrSpacing.x4,
              0,
              OrSpacing.x4,
              OrSpacing.x1,
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                for (final finding in findings)
                  Text(
                    finding,
                    style: TextStyle(
                      color: OrColors.warning,
                      fontSize: OrType.tinySize,
                    ),
                  ),
              ],
            ),
          ),
        for (final group in tree.groups) _group(theme, group),
        if (tree.loose.isNotEmpty) _looseGroup(theme),
      ],
    );
  }

  /// "3 projects · 2 branches", which is the question a series lead asks first.
  static String _summary(WorkspaceTree tree) {
    final projects = tree.projectCount;
    final branches = tree.branchCount;
    final projectWord = projects == 1 ? 'project' : 'projects';
    if (branches == 0) return '$projects $projectWord';
    final branchWord = branches == 1 ? 'branch' : 'branches';
    return '$projects $projectWord · $branches $branchWord';
  }

  Widget _group(ThemeData theme, WorkspaceGroupItem group) {
    return Column(
      key: ValueKey('workspace-group-${group.name}'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(
            OrSpacing.x4,
            OrSpacing.x2,
            OrSpacing.x4,
            OrSpacing.x1,
          ),
          child: LayoutBuilder(
            builder: (context, constraints) {
              // Tags are the first thing to go when the row cannot hold them: the
              // group's name and its project count are what a person is reading for,
              // and a chip that pushes them off the line is decoration winning over
              // information. Below this width the tags are simply not drawn.
              final showTags = constraints.maxWidth >= 360;
              return Row(
                children: [
                  Icon(
                    Icons.folder_outlined,
                    size: 14,
                    color: OrColors.textSecondary,
                  ),
                  const SizedBox(width: OrSpacing.x1),
                  Expanded(
                    child: Text(
                      group.name,
                      style: TextStyle(
                        color: OrColors.text,
                        fontSize: OrType.metadataSize,
                        fontWeight: FontWeight.w600,
                      ),
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                  if (showTags && group.tags.isNotEmpty)
                    // One ellipsised string rather than a row of chips: a Row gives
                    // its children unbounded width, so a list of chips cannot shrink
                    // and overflows instead. Clipping the paint would hide the
                    // overflow from a person while still failing the layout.
                    Flexible(
                      flex: 2,
                      child: Padding(
                        padding: const EdgeInsets.only(left: OrSpacing.x1),
                        child: Text(
                          group.tags.join(' · '),
                          style: TextStyle(
                            color: OrColors.textMuted,
                            fontSize: OrType.tinySize,
                          ),
                          overflow: TextOverflow.ellipsis,
                          textAlign: TextAlign.right,
                        ),
                      ),
                    ),
                  const SizedBox(width: OrSpacing.x1),
                  Text(
                    '${group.projects.length}',
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                    ),
                  ),
                ],
              );
            },
          ),
        ),
        if (group.projects.isEmpty)
          Padding(
            padding: const EdgeInsets.fromLTRB(
              OrSpacing.x6,
              0,
              OrSpacing.x4,
              OrSpacing.x2,
            ),
            child: Text(
              'No projects yet',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
        for (final project in group.projects) _projectRow(project, depth: 1),
      ],
    );
  }

  Widget _looseGroup(ThemeData theme) {
    return Column(
      key: const ValueKey('workspace-loose'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(
            OrSpacing.x4,
            OrSpacing.x2,
            OrSpacing.x4,
            OrSpacing.x1,
          ),
          child: Text(
            'Not in a group',
            style: TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.tinySize,
              fontWeight: FontWeight.w600,
            ),
          ),
        ),
        for (final project in tree.loose) _projectRow(project, depth: 1),
      ],
    );
  }

  Widget _projectRow(WorkspaceProjectItem project, {required int depth}) {
    final open = onOpenProject;
    return InkWell(
      key: ValueKey('workspace-project-${project.projectId}'),
      onTap: open == null ? null : () => open(project),
      child: Padding(
        padding: EdgeInsets.fromLTRB(
          OrSpacing.x4 + depth * OrSpacing.x3,
          OrSpacing.x1,
          OrSpacing.x4,
          OrSpacing.x1,
        ),
        child: Row(
          children: [
            Icon(
              project.isBranch
                  ? Icons.call_split_outlined
                  : Icons.movie_outlined,
              size: 14,
              color: OrColors.textMuted,
            ),
            const SizedBox(width: OrSpacing.x1),
            Expanded(
              child: Text(
                project.name,
                style: TextStyle(
                  color: OrColors.text,
                  fontSize: OrType.metadataSize,
                ),
                overflow: TextOverflow.ellipsis,
              ),
            ),
            if (project.isBranch)
              Flexible(
                child: _chip(
                  project.forkedAtRevision == null
                      ? 'branch'
                      : 'branch from r${project.forkedAtRevision}',
                ),
              ),
          ],
        ),
      ),
    );
  }

  Widget _chip(String label) => Container(
    padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
    decoration: BoxDecoration(
      color: OrColors.backgroundRaised,
      borderRadius: BorderRadius.circular(3),
      border: Border.all(color: OrColors.border),
    ),
    child: Text(
      label,
      style: TextStyle(color: OrColors.textMuted, fontSize: OrType.tinySize),
      overflow: TextOverflow.ellipsis,
      softWrap: false,
    ),
  );
}

/// What reading a workspace produced: the tree, and what the scan complained about.
///
/// Two fields rather than an exception for the findings: a workspace with one moved
/// project is still a workspace worth drawing, and a person should see the series they
/// have while being told what is wrong with it.
class WorkspaceReadResult {
  const WorkspaceReadResult({
    required this.tree,
    this.findings = const <String>[],
  });

  final WorkspaceTree tree;
  final List<String> findings;
}

/// The workspace folder a project belongs to, found from the project's own path.
///
/// A project inside a workspace is `…/groups/<group>/projects/<name>/project.orproj`
/// and the manifest sits at the workspace root above `groups/`. Looking upward from
/// the file is how the panel learns about a workspace without asking the person to
/// find the folder: opening any project of a series brings the series with it.
///
/// Returns null when no enclosing folder holds a manifest, which is the ordinary case
/// for a project someone keeps on its own.
String? workspaceRootFor(
  String projectPath, {
  bool Function(String)? hasManifest,
}) => _workspaceRootFor(projectPath, hasManifest);

/// The default lookup the app uses, named so a shell can be handed it or a stub.
String? workspaceForProjectPath(String projectPath) =>
    workspaceRootFor(projectPath);

String? _workspaceRootFor(
  String projectPath,
  bool Function(String)? hasManifest,
) {
  // A browser has no project filesystem to walk. This lookup runs when a project
  // opens; its dart:io File probe used to throw as an unhandled future on the web
  // and surface as a page-level Error on every project switch.
  if (kIsWeb) return null;
  final looks =
      hasManifest ??
      (String root) =>
          File('$root${Platform.pathSeparator}workspace.json').existsSync();
  var directory = File(projectPath).parent;
  // A workspace root is a person's own folder, not something nested deeply: the
  // documented layout puts `groups/` directly under it, so six levels is already more
  // than the layout can produce and stops a walk from the bottom of a long path.
  for (var level = 0; level < 6; level++) {
    final root = directory.path;
    if (looks(root)) return root;
    final parent = directory.parent;
    if (parent.path == root) break;
    directory = parent;
  }
  return null;
}
