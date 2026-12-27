import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../screens/editor_labels.dart';
import '../design/or_typography.dart';
import '../design/or_spacing.dart';
import '../project/project_gateway.dart';
import '../widgets/or_widgets.dart';
import 'export_flow.dart';

class AppTopBar extends StatelessWidget {
  const AppTopBar({
    super.key,
    required this.title,
    required this.compact,
    required this.onOpenCommandPalette,
    required this.onHome,
    this.onOpenProjects,
    this.onOpenLibrary,
    this.onOpenFiles,
    this.onOpenSettings,
    this.onExitEditorPreview,
    this.onExport,
    this.onCancelExport,
    this.exportIsActive = false,
    this.exportProgress,
    this.exportQueue,
    this.exportQueueActive = false,
    this.onOpenExportQueue,
    this.onCancelImport,
    this.importIsActive = false,
    this.statusLabel,
    this.statusIsError = false,
    this.statusIcon,
    this.projectDirty,
    this.onUndo,
    this.onRedo,
    this.onRenameProject,
    this.onSaveProject,
    this.onSaveProjectAs,
    this.onCloseProject,
    this.onOpenTabs,
    this.tabCount = 0,
    this.activeTabName = '',
    this.activeTabDirty = false,
  });

  final String title;
  final bool compact;
  final VoidCallback onOpenCommandPalette;
  final VoidCallback onHome;
  final VoidCallback? onOpenProjects;
  final VoidCallback? onOpenLibrary;
  final VoidCallback? onOpenFiles;
  final VoidCallback? onOpenSettings;
  final VoidCallback? onExitEditorPreview;
  final VoidCallback? onExport;
  final VoidCallback? onCancelExport;
  final bool exportIsActive;

  /// Frame-level export progress, isolated so the small badge repaints without
  /// rebuilding the whole editor or timeline.
  final ValueListenable<ExportProgress>? exportProgress;

  /// Host-owned global export queue, observed locally so a frame tick repaints
  /// only the compact status control beside Export.
  final ValueListenable<ProjectExportQueueSnapshot>? exportQueue;
  final bool exportQueueActive;
  final VoidCallback? onOpenExportQueue;

  /// The import stop button. A folder of recordings could only be waited out
  /// before this existed.
  final VoidCallback? onCancelImport;
  final bool importIsActive;
  final String? statusLabel;
  final bool statusIsError;

  /// Overrides the status glyph for a transient statement that is not a save or
  /// export message (an import batch reports progress through the same slot).
  final IconData? statusIcon;

  /// Non-null while a project is open. The bar then owns the project's save
  /// state, its history controls and the project menu, so the workspace below
  /// does not need a second title row (docs/archive/legacy/EDITOR_WORKSPACE_DESIGN.md).
  final bool? projectDirty;
  final VoidCallback? onUndo;
  final VoidCallback? onRedo;
  final VoidCallback? onRenameProject;
  final VoidCallback? onSaveProject;
  final VoidCallback? onSaveProjectAs;
  final VoidCallback? onCloseProject;

  /// On a compact window the strip is replaced by a project switcher sheet.
  final VoidCallback? onOpenTabs;
  final int tabCount;
  final String activeTabName;
  final bool activeTabDirty;

  @override
  Widget build(BuildContext context) {
    // One shortcut, named the way the current platform spells it. Showing the
    // macOS Command glyph on Linux or Windows told those users to press a key
    // their keyboard does not have.
    final commandShortcut = defaultTargetPlatform == TargetPlatform.macOS
        ? '⌘ K'
        : 'Ctrl+K';
    return Container(
      key: const ValueKey('app-top-bar'),
      height: OrSpacing.topBarHeight,
      padding: EdgeInsets.symmetric(horizontal: compact ? 6 : OrSpacing.x5),
      decoration: const BoxDecoration(
        color: OrColors.backgroundRaised,
        border: Border(bottom: BorderSide(color: OrColors.border)),
      ),
      child: LayoutBuilder(
        builder: (context, constraints) {
          final showFullBrand = OrBreakpoints.isWide(constraints.maxWidth);
          // Measured 2026-10-25 at 800 px: the project extras plus a labelled
          // Export button overflowed the row by 63 px. Labels go before
          // controls do.
          final labelledExport = constraints.maxWidth >= 1000;
          // Five project icons need ~200 px. A phone-width bar collapses them
          // into one menu; an 800 px window keeps every action literal.
          final literalProjectActions = constraints.maxWidth >= 760;
          final showSaveStateText = constraints.maxWidth >= 1100;
          // The dot is the floor, but colour alone is not a statement: below
          // the width where the word fits, the dot carries the state as a
          // semantics label instead of only as a hue. Measured 2026-11-14 at
          // 1024 px: the bar showed a grey or amber dot with no readable state
          // at all, and a screen reader had nothing to announce.
          final showsSaveStateWord =
              !compact &&
              showSaveStateText &&
              (statusLabel == null || !statusIsError);
          // A project workspace names the project once, here. The developer
          // preview chip is product scaffolding, not editing information, so it
          // stays out of that mode.
          final showPreviewBadge = showFullBrand && projectDirty == null;
          final dirty = projectDirty;

          return Row(
            children: [
              if (onExitEditorPreview != null) ...[
                Tooltip(
                  message: 'Exit Editor Shell Preview',
                  child: IconButton(
                    key: const ValueKey('exit-editor-preview'),
                    onPressed: onExitEditorPreview,
                    icon: const Icon(Icons.arrow_back_outlined, size: 19),
                    color: OrColors.textSecondary,
                  ),
                ),
                const SizedBox(width: OrSpacing.x2),
              ],
              // Measured 2026-11-09 at 320 px: with the brand box and divider
              // in place the title had 10 px and its own save dot overflowed
              // by 5. Below 360 px the box is redundant with the leading back
              // control, so the title keeps the room instead.
              if (!compact || constraints.maxWidth >= 360)
                OrFocusRing(
                  radius: 8,
                  child: InkWell(
                    key: const ValueKey('or-brand-home'),
                    onTap: onHome,
                    borderRadius: BorderRadius.circular(OrRadii.small),
                    child: Container(
                      width: 30,
                      height: 30,
                      alignment: Alignment.center,
                      decoration: BoxDecoration(
                        border: Border.all(color: OrColors.borderStrong),
                        borderRadius: BorderRadius.circular(7),
                      ),
                      child: const Text(
                        'OR',
                        style: TextStyle(
                          fontSize: OrType.metadataCompactSize,
                          fontWeight: FontWeight.w700,
                        ),
                      ),
                    ),
                  ),
                ),
              if (showFullBrand) ...[
                const SizedBox(width: OrSpacing.x3),
                // The wordmark is the one item in this bar whose width is a
                // FIXED cost that nothing else can make room for, and it is the
                // least informative: the brand box beside it already says OR. At
                // the largest text setting it did not fit — measured 2026-12-08
                // on 1440x900 at 3.0, `A RenderFlex overflowed by 7.4 pixels on
                // the right` from this Row. It is a Flexible now, so a window
                // that needs the room gives it up in the wordmark rather than in
                // the project's own name, which sits in the Expanded beside it.
                Flexible(
                  child: Text(
                    'Opencut Reinforced',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(
                      fontSize: OrType.metadataSize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                ),
              ],
              // Measured 2026-11-09 at 320 px in the compact editor: the
              // brand block, divider and actions came to 302 px against 296 px
              // of room, so the title row overflowed. The framing gaps shrink
              // in the compact bar; no control is removed.
              if (!compact || constraints.maxWidth >= 360) ...[
                SizedBox(width: compact ? OrSpacing.x2 : OrSpacing.x4),
                Container(width: 1, height: 24, color: OrColors.border),
              ],
              SizedBox(width: compact ? OrSpacing.x2 : OrSpacing.x4),
              Expanded(
                child: Row(
                  children: [
                    Flexible(
                      child: Text(
                        title,
                        // The workspace names its project here, so this is the
                        // one place a test or harness reads that name.
                        key: projectDirty != null
                            ? const ValueKey('workspace-project-name')
                            : null,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          color: OrColors.textSecondary,
                          fontSize: OrType.metadataSize,
                          fontWeight: FontWeight.w500,
                        ),
                      ),
                    ),
                    if (dirty != null) ...[
                      const SizedBox(width: OrSpacing.x2),
                      // Flexible, and the word inside it Flexible too: the dot
                      // alone is the state when there is no room for the word,
                      // which is the rule this block already follows — "one
                      // save-state statement at a time". Measured 2026-12-08 on
                      // 1440x900 at the largest text setting: the title shrank to
                      // its 161 px share and the fixed `Unsaved` word beside it
                      // still overflowed by 24 px, so the row drew past the bar.
                      Flexible(
                        child: Tooltip(
                          message: dirty
                              ? 'Unsaved changes · ${shortcutLabel('S')} saves'
                              : 'Every change is on disk',
                          child: LayoutBuilder(
                            builder: (context, constraints) {
                              // At 320 px the title's share can be narrower than
                              // the 7 px save dot. Draw nothing there instead of
                              // an overflowing row; the tooltip still names the
                              // state for a screen reader.
                              if (constraints.maxWidth < 7) {
                                return const SizedBox.shrink();
                              }
                              return Row(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  Semantics(
                                    label: showsSaveStateWord
                                        ? null
                                        : (dirty ? 'Unsaved' : 'Saved'),
                                    child: Container(
                                      key: const ValueKey('project-save-dot'),
                                      width: 7,
                                      height: 7,
                                      decoration: BoxDecoration(
                                        shape: BoxShape.circle,
                                        color: dirty
                                            ? OrColors.warning
                                            : OrColors.textMuted,
                                      ),
                                    ),
                                  ),
                                  // One save-state statement at a time: when the bar
                                  // already carries a transient status (export or a
                                  // recovery problem) the dot alone stands for the
                                  // dirty state.
                                  if (showsSaveStateWord) ...[
                                    const SizedBox(width: OrSpacing.x1),
                                    Flexible(
                                      child: Text(
                                        dirty ? 'Unsaved' : 'Saved',
                                        key: const ValueKey(
                                          'project-save-state',
                                        ),
                                        maxLines: 1,
                                        overflow: TextOverflow.ellipsis,
                                        style: TextStyle(
                                          color: dirty
                                              ? OrColors.warning
                                              : OrColors.textMuted,
                                          fontSize: OrType.tinySize,
                                        ),
                                      ),
                                    ),
                                  ],
                                ],
                              );
                            },
                          ),
                        ),
                      ),
                    ],
                  ],
                ),
              ),
              // The tab manager is a navigation control, not a function of the
              // number of open projects: with zero or one project it still shows
              // the current one and offers create/open. The phone layout uses
              // the same button; the desktop strip above the editor remains an
              // additional view of the same model.
              if (onOpenTabs != null)
                _TabsButton(
                  compact: compact,
                  tabCount: tabCount,
                  activeTabName: activeTabName,
                  activeTabDirty: activeTabDirty,
                  onPressed: onOpenTabs!,
                ),
              // All five project actions stay as icons in the one bar. At
              // 800 px the previous design painted Undo and Close off-screen,
              // so the icons are the floor and the labels above them are what
              // collapse first.
              if (dirty != null && !literalProjectActions)
                PopupMenuButton<String>(
                  key: const ValueKey('workspace-actions'),
                  tooltip: 'Project actions',
                  icon: const Icon(Icons.more_horiz, size: 19),
                  iconColor: OrColors.textSecondary,
                  onSelected: (choice) {
                    switch (choice) {
                      case 'rename':
                        onRenameProject?.call();
                      case 'save':
                        onSaveProject?.call();
                      case 'saveas':
                        onSaveProjectAs?.call();
                      case 'undo':
                        onUndo?.call();
                      case 'redo':
                        onRedo?.call();
                      case 'close':
                        onCloseProject?.call();
                      case 'home':
                        onHome();
                      case 'projects':
                        onOpenProjects?.call();
                      case 'library':
                        onOpenLibrary?.call();
                      case 'files':
                        onOpenFiles?.call();
                      case 'settings':
                        onOpenSettings?.call();
                    }
                  },
                  itemBuilder: (context) => [
                    const PopupMenuItem(
                      value: 'rename',
                      child: Text('Rename project…'),
                    ),
                    PopupMenuItem(
                      value: 'save',
                      enabled: dirty,
                      child: const Text('Save now'),
                    ),
                    PopupMenuItem(
                      value: 'saveas',
                      enabled: onSaveProjectAs != null,
                      child: const Text('Save as…'),
                    ),
                    PopupMenuItem(
                      value: 'undo',
                      enabled: onUndo != null,
                      child: const Text('Undo'),
                    ),
                    PopupMenuItem(
                      value: 'redo',
                      enabled: onRedo != null,
                      child: const Text('Redo'),
                    ),
                    const PopupMenuDivider(),
                    const PopupMenuItem(
                      value: 'close',
                      child: Text('Close project'),
                    ),
                    const PopupMenuDivider(),
                    const PopupMenuItem(value: 'home', child: Text('Home')),
                    PopupMenuItem(
                      value: 'projects',
                      enabled: onOpenProjects != null,
                      child: const Text('Projects'),
                    ),
                    PopupMenuItem(
                      value: 'library',
                      enabled: onOpenLibrary != null,
                      child: const Text('Library'),
                    ),
                    if (onOpenFiles != null)
                      const PopupMenuItem(
                        value: 'files',
                        child: Text('Host & device files'),
                      ),
                    PopupMenuItem(
                      value: 'settings',
                      enabled: onOpenSettings != null,
                      child: const Text('Settings'),
                    ),
                  ],
                ),
              if (dirty != null && literalProjectActions) ...[
                _TopBarIcon(
                  buttonKey: 'workspace-rename',
                  tooltip: 'Rename project',
                  icon: Icons.drive_file_rename_outline,
                  onPressed: onRenameProject,
                ),
                _TopBarIcon(
                  buttonKey: 'workspace-save',
                  tooltip: dirty ? 'Save now (${shortcutLabel('S')})' : 'Saved',
                  icon: Icons.save_outlined,
                  onPressed: dirty ? onSaveProject : null,
                ),
                _TopBarIcon(
                  buttonKey: 'workspace-undo',
                  tooltip: 'Undo (${shortcutLabel('Z')})',
                  icon: Icons.undo_outlined,
                  onPressed: onUndo,
                ),
                _TopBarIcon(
                  buttonKey: 'workspace-redo',
                  tooltip: 'Redo (${shortcutLabel('Z', shift: true)})',
                  icon: Icons.redo_outlined,
                  onPressed: onRedo,
                ),
                _TopBarIcon(
                  buttonKey: 'workspace-close',
                  tooltip: 'Close project',
                  icon: Icons.close,
                  onPressed: onCloseProject,
                ),
                const SizedBox(width: OrSpacing.x2),
              ],
              // One transient statement at a time: an export or recovery
              // message is more urgent than the dirty dot's label, and the
              // text is dropped before the icon so the bar never overflows.
              if (statusLabel != null) ...[
                Tooltip(
                  key: const ValueKey('export-status'),
                  message: statusLabel!,
                  child: Icon(
                    statusIsError
                        ? Icons.warning_amber_outlined
                        : (statusIcon ?? Icons.save_outlined),
                    size: 15,
                    color: statusIsError
                        ? OrColors.warning
                        : OrColors.textMuted,
                  ),
                ),
                // The transient line is the only visible statement of what
                // the app is doing — an export's progress, its completion, a
                // failure — so it keeps its text at every desktop width. Only a
                // phone-width bar folds it into the tooltip. Measured
                // 2026-11-14 at 1024 px: "Export complete" existed only as a
                // tooltip on a grey icon, so a person who looked away had no
                // way to tell a finished export from a silent one.
                if (!compact) ...[
                  const SizedBox(width: OrSpacing.x1),
                  // A batch import writes a long transient line ("Importing 2
                  // of 5 · recording-2026-11-06.wav") and the row also has to
                  // hold the stop button, so the text yields space instead of
                  // overflowing the bar.
                  Flexible(
                    child: Text(
                      statusLabel!,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        color: statusIsError
                            ? OrColors.warning
                            : OrColors.textMuted,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                  ),
                  const SizedBox(width: OrSpacing.x3),
                ] else
                  const SizedBox(width: OrSpacing.x1),
              ],
              if (exportQueue != null && onOpenExportQueue != null)
                ValueListenableBuilder<ProjectExportQueueSnapshot>(
                  valueListenable: exportQueue!,
                  builder: (context, snapshot, _) => _ExportQueueButton(
                    snapshot: snapshot,
                    compact: compact,
                    onPressed: onOpenExportQueue!,
                  ),
                ),
              if (exportQueue == null && exportProgress != null)
                ValueListenableBuilder<ExportProgress>(
                  valueListenable: exportProgress!,
                  builder: (context, progress, _) => progress.showsFrameBadge
                      ? _ExportProgressBadge(
                          progress: progress,
                          compact: compact,
                        )
                      : const SizedBox.shrink(),
                ),
              if (onExport != null) ...[
                if (compact || !labelledExport)
                  Tooltip(
                    message: 'Export project',
                    child: IconButton(
                      key: const ValueKey('export-project'),
                      onPressed: onExport,
                      icon: const Icon(Icons.ios_share_outlined, size: 18),
                      color: OrColors.textSecondary,
                      padding: EdgeInsets.zero,
                      constraints: const BoxConstraints(
                        minWidth: 40,
                        minHeight: 40,
                      ),
                    ),
                  )
                else
                  OutlinedButton.icon(
                    key: const ValueKey('export-project'),
                    onPressed: onExport,
                    icon: const Icon(Icons.ios_share_outlined, size: 17),
                    label: const Text('Export'),
                    style: OutlinedButton.styleFrom(
                      minimumSize: const Size(0, OrControlSizes.button),
                      padding: const EdgeInsets.symmetric(
                        horizontal: OrSpacing.x3,
                      ),
                      textStyle: const TextStyle(
                        fontSize: OrType.metadataCompactSize,
                      ),
                    ),
                  ),
                const SizedBox(width: OrSpacing.x1),
              ],
              if (importIsActive && onCancelImport != null) ...[
                Tooltip(
                  message: 'Stop importing',
                  child: IconButton(
                    key: const ValueKey('cancel-import'),
                    onPressed: onCancelImport,
                    icon: const Icon(Icons.stop_circle_outlined, size: 17),
                    color: OrColors.textSecondary,
                  ),
                ),
                const SizedBox(width: OrSpacing.x1),
              ],
              if (showPreviewBadge) ...[
                const _PreviewBadge(),
                const SizedBox(width: OrSpacing.x3),
              ],
              if (onOpenFiles != null) ...[
                IconButton(
                  key: const ValueKey('open-files'),
                  tooltip: 'Host & device files',
                  onPressed: onOpenFiles,
                  icon: const Icon(Icons.folder_copy_outlined, size: 18),
                  color: OrColors.textSecondary,
                ),
                const SizedBox(width: OrSpacing.x1),
              ],
              if (showFullBrand)
                OutlinedButton.icon(
                  key: const ValueKey('open-command-palette'),
                  onPressed: onOpenCommandPalette,
                  icon: const Icon(Icons.search_outlined, size: 17),
                  label: Row(
                    children: [
                      const Text('Search commands'),
                      const SizedBox(width: OrSpacing.x2),
                      Text(
                        commandShortcut,
                        style: const TextStyle(
                          color: OrColors.textMuted,
                          fontSize: OrType.tinySize,
                        ),
                      ),
                    ],
                  ),
                  style: OutlinedButton.styleFrom(
                    minimumSize: const Size(0, OrControlSizes.button),
                    padding: const EdgeInsets.symmetric(
                      horizontal: OrSpacing.x3,
                    ),
                    textStyle: const TextStyle(
                      fontSize: OrType.metadataCompactSize,
                    ),
                  ),
                )
              else
                Tooltip(
                  message: 'Search commands ($commandShortcut)',
                  child: IconButton(
                    key: const ValueKey('open-command-palette'),
                    onPressed: onOpenCommandPalette,
                    icon: const Icon(Icons.search_outlined),
                    color: OrColors.textSecondary,
                  ),
                ),
            ],
          );
        },
      ),
    );
  }
}

class _ExportQueueButton extends StatelessWidget {
  const _ExportQueueButton({
    required this.snapshot,
    required this.compact,
    required this.onPressed,
  });

  final ProjectExportQueueSnapshot snapshot;
  final bool compact;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final active = snapshot.hasActive;
    if (!active) {
      final size = compact ? 20.0 : 32.0;
      return Tooltip(
        message: 'Export status queue',
        child: InkWell(
          key: const ValueKey('export-queue-button'),
          onTap: onPressed,
          borderRadius: BorderRadius.circular(OrRadii.small),
          child: SizedBox(
            width: size,
            height: size,
            child: Icon(
              Icons.queue_outlined,
              size: compact ? 16 : 18,
              color: OrColors.textSecondary,
            ),
          ),
        ),
      );
    }
    final running = snapshot.running;
    final label = running == null ? '0/...' : running.progressLabel;
    final waiting = snapshot.waiting.length;
    final color = OrColors.exportProgress;
    return Tooltip(
      message:
          'Export status queue · $label${waiting > 0 ? ' · +$waiting waiting' : ''}',
      child: InkWell(
        key: const ValueKey('export-queue-button'),
        onTap: onPressed,
        borderRadius: BorderRadius.circular(OrRadii.small),
        child: Container(
          margin: EdgeInsets.only(right: compact ? 1 : OrSpacing.x2),
          padding: EdgeInsets.symmetric(
            horizontal: compact ? 3 : 8,
            vertical: compact ? 2 : 3,
          ),
          decoration: BoxDecoration(
            border: Border.all(color: color.withValues(alpha: 0.45)),
            borderRadius: BorderRadius.circular(OrRadii.small),
            color: color.withValues(alpha: 0.08),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              if (!compact) ...[
                Icon(Icons.queue_outlined, size: 14, color: color),
                const SizedBox(width: 3),
              ],
              Text(
                label,
                key: const ValueKey('export-queue-progress-label'),
                maxLines: 1,
                style: TextStyle(
                  color: color,
                  fontSize: compact
                      ? OrType.tinySize
                      : OrType.metadataCompactSize,
                  fontWeight: FontWeight.w600,
                  fontFeatures: const [FontFeature.tabularFigures()],
                  height: 1.1,
                ),
              ),
              if (waiting > 0) ...[
                const SizedBox(width: 3),
                Text(
                  '+$waiting',
                  key: const ValueKey('export-queue-waiting-count'),
                  style: TextStyle(
                    color: color,
                    fontSize: compact
                        ? OrType.tinySize
                        : OrType.metadataCompactSize,
                    fontWeight: FontWeight.w700,
                    fontFeatures: const [FontFeature.tabularFigures()],
                    height: 1.1,
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

class _TabsButton extends StatelessWidget {
  const _TabsButton({
    required this.compact,
    required this.tabCount,
    required this.activeTabName,
    required this.activeTabDirty,
    required this.onPressed,
  });

  final bool compact;
  final int tabCount;
  final String activeTabName;
  final bool activeTabDirty;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final count = tabCount == 0 ? '' : ' ($tabCount)';
    return IconButton(
      key: const ValueKey('project-tabs-open'),
      tooltip:
          'Open projects$count${activeTabName.isEmpty ? '' : ' · $activeTabName'}',
      onPressed: onPressed,
      constraints: BoxConstraints(
        minWidth: compact ? 44 : 36,
        minHeight: compact ? 44 : 36,
      ),
      padding: EdgeInsets.zero,
      icon: Stack(
        clipBehavior: Clip.none,
        children: [
          const Icon(Icons.tab, size: 19),
          if (activeTabDirty)
            Positioned(
              right: -2,
              top: -1,
              child: Container(
                width: 6,
                height: 6,
                decoration: const BoxDecoration(
                  color: OrColors.warning,
                  shape: BoxShape.circle,
                ),
              ),
            ),
        ],
      ),
      color: OrColors.textSecondary,
    );
  }
}

class _TopBarIcon extends StatelessWidget {
  const _TopBarIcon({
    required this.buttonKey,
    required this.tooltip,
    required this.icon,
    required this.onPressed,
  });

  final String buttonKey;
  final String tooltip;
  final IconData icon;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    return IconButton(
      key: ValueKey(buttonKey),
      tooltip: tooltip,
      onPressed: onPressed,
      icon: Icon(icon, size: 18),
      color: OrColors.textSecondary,
      visualDensity: VisualDensity.compact,
    );
  }
}

class _PreviewBadge extends StatelessWidget {
  const _PreviewBadge();
  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: OrSpacing.x2,
        vertical: 5,
      ),
      decoration: BoxDecoration(
        border: Border.all(color: OrColors.border),
        borderRadius: BorderRadius.circular(OrRadii.small),
      ),
      child: const Text(
        'Developer Preview',
        style: TextStyle(
          color: OrColors.textSecondary,
          fontSize: OrType.tinySize,
        ),
      ),
    );
  }
}

class _ExportProgressBadge extends StatelessWidget {
  const _ExportProgressBadge({required this.progress, required this.compact});

  final ExportProgress progress;
  final bool compact;

  @override
  Widget build(BuildContext context) {
    final label = compact ? progress.compactLabel : progress.fullLabel;
    final fraction = progress.fraction ?? 0;
    final color = OrColors.exportProgress;
    return Semantics(
      label: 'Export progress $label',
      child: Tooltip(
        message: progress.fullLabel,
        child: Padding(
          key: const ValueKey('export-progress'),
          padding: EdgeInsets.only(right: compact ? 2 : OrSpacing.x2),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Text(
                label,
                key: const ValueKey('export-progress-label'),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  color: color,
                  fontSize: compact
                      ? OrType.tinySize
                      : OrType.metadataCompactSize,
                  fontWeight: FontWeight.w600,
                  fontFeatures: const [FontFeature.tabularFigures()],
                  height: 1.1,
                ),
              ),
              const SizedBox(height: 2),
              SizedBox(
                width: compact ? 48 : 148,
                height: 2,
                child: LinearProgressIndicator(
                  value: fraction,
                  minHeight: 2,
                  backgroundColor: OrColors.border,
                  valueColor: AlwaysStoppedAnimation<Color>(color),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
