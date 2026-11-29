import 'package:flutter/material.dart';

import 'package:or_app/design/or_colors.dart';
import 'package:or_app/design/or_spacing.dart';
import 'package:or_app/design/or_typography.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/project_error_message.dart';
import 'package:or_app/screens/editor_panel_header.dart';

/// Which rendered clips no longer match what produced them.
///
/// The reason this panel exists: a generated clip reaches the timeline as BYTES. The
/// code that made it is not on screen, so editing that code leaves a clip showing an
/// old render with nothing to say so, and the person finds out at the premiere. The
/// engine can already answer the question (`or composition list`); this is the answer
/// where the person is looking.
///
/// It shows nothing at all when every link is current. A panel that says "all good"
/// for the common case is a panel people stop reading, and the one time it matters they
/// have already learned to ignore it.
class CompositionPanel extends StatelessWidget {
  const CompositionPanel({
    super.key,
    required this.compositions,
    this.onRefresh,
    this.onSelect,
    this.onLoadDependencies,
    this.onRender,
    this.onToggleWatch,
  });

  final List<ProjectComposition> compositions;

  /// Re-reads the links. Absent rather than inert when there is no session: a
  /// Refresh that cannot refresh is a control that teaches people not to trust it.
  final VoidCallback? onRefresh;

  /// Opens the clip a link rendered into, by the MEDIA ITEM the link names.
  ///
  /// A media id, not a link id: the clip is what the person wants to see, and the
  /// link is how this panel knows about it. The host resolves one to the other.
  final ValueChanged<String>? onSelect;

  /// Asks what one render read beside its own source.
  ///
  /// Asked when a person expands a row rather than when the panel opens: the row
  /// already carries how MANY files there are, and reading every dependency of every
  /// link to draw the list would stat the whole folder on each refresh.
  final Future<List<ProjectCompositionDependency>> Function(String id)?
  onLoadDependencies;

  /// Asks the engine to render one link again, and answers what came of it.
  ///
  /// Absent rather than inert without a session, the same rule Refresh follows. It is
  /// only offered on a [ProjectComposition.isStale] row: a render is a job the app runs,
  /// and running one for a link that needs no render is the failure mode the verb itself
  /// refuses (`R22`).
  final Future<ProjectCompositionRefresh> Function(String id)? onRender;

  /// Asks this render to keep itself current, or stops asking.
  ///
  /// Offered on every row the panel draws, including a stale one, because a person who
  /// has just been told their render moved on is exactly the person who wants to say
  /// "and keep it current from now on". Absent rather than inert without a session, the
  /// same rule Refresh follows.
  final Future<bool> Function(String id, {required bool watching})?
  onToggleWatch;

  /// Only the rows that need attention, which is what the panel draws.
  List<ProjectComposition> get attention =>
      compositions.where((row) => row.needsAttention).toList(growable: false);

  @override
  Widget build(BuildContext context) {
    final rows = attention;
    if (rows.isEmpty) return const SizedBox.shrink();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        EditorPanelHeader(
          title: 'Renders (${rows.length})',
          trailing: onRefresh == null
              ? null
              : IconButton(
                  key: const ValueKey('composition-refresh'),
                  tooltip: 'Check the sources again',
                  onPressed: onRefresh,
                  padding: EdgeInsets.zero,
                  constraints: const BoxConstraints.tightFor(
                    width: 28,
                    height: 28,
                  ),
                  icon: const Icon(
                    Icons.refresh,
                    size: 14,
                    color: OrColors.textSecondary,
                  ),
                ),
        ),
        const Divider(height: 1),
        Padding(
          padding: const EdgeInsets.all(OrSpacing.x2),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              // The sentence that explains why a row is here. A person who has never
              // used a render link has no reason to guess what "stale" means about a
              // clip they can see playing correctly.
              const Text(
                'These clips came from code or a scene. Something they were rendered '
                'from has changed, or the clip they went into is gone, so the timeline '
                'is not showing what the source says.',
                key: ValueKey('composition-explain'),
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.metadataCompactSize,
                  height: 1.35,
                ),
              ),
              const SizedBox(height: OrSpacing.x2),
              for (final row in rows)
                _CompositionRow(
                  key: ValueKey('composition-row-${row.id}'),
                  composition: row,
                  onSelect: onSelect == null
                      ? null
                      : () => onSelect!(row.mediaId),
                  onLoadDependencies: onLoadDependencies == null
                      ? null
                      : () => onLoadDependencies!(row.id),
                  onRender: onRender == null || !row.isStale
                      ? null
                      : () => onRender!(row.id),
                  onToggleWatch: onToggleWatch == null
                      ? null
                      : (watching) =>
                            onToggleWatch!(row.id, watching: watching),
                ),
            ],
          ),
        ),
      ],
    );
  }
}

class _CompositionRow extends StatefulWidget {
  const _CompositionRow({
    super.key,
    required this.composition,
    this.onSelect,
    this.onLoadDependencies,
    this.onRender,
    this.onToggleWatch,
  });

  final ProjectComposition composition;
  final VoidCallback? onSelect;

  /// Renders this link again. Present only on a stale row.
  final Future<ProjectCompositionRefresh> Function()? onRender;

  /// Asks this render to keep itself current, or stops asking. Present only with a
  /// session.
  final Future<bool> Function(bool watching)? onToggleWatch;

  /// Reads the files this render read, on the first expand.
  final Future<List<ProjectCompositionDependency>> Function()?
  onLoadDependencies;

  @override
  State<_CompositionRow> createState() => _CompositionRowState();
}

class _CompositionRowState extends State<_CompositionRow> {
  /// What the last render answered, empty before the first one.
  ///
  /// A render has three answers and only one of them changes the row: it wrote a file,
  /// it declined because there was nothing to do, or it failed. The row is drawn from
  /// the ledger, so without this line the first and the third look identical — the
  /// spinner stops and the row still says what it said.
  String _answer = '';

  /// The files, once somebody has asked. Null means "not asked yet", which is a
  /// different thing from "asked and there are none".
  List<ProjectCompositionDependency>? _dependencies;
  bool _loading = false;

  /// True while a render is running, so the button cannot be pressed twice and the row
  /// says what is happening instead of looking inert.
  bool _rendering = false;

  /// True while the bell is being written, so a second press cannot race the first.
  bool _toggling = false;

  /// Asks the ledger to change what this row says about keeping itself current.
  ///
  /// The answer drawn is the LEDGER's, not the request: a save that did not land must
  /// not leave a filled bell on screen. The parent reloads the list afterwards, which is
  /// what makes the row agree with the file.
  Future<void> _toggleWatch() async {
    final toggle = widget.onToggleWatch;
    if (toggle == null) return;
    setState(() => _toggling = true);
    try {
      await toggle(!widget.composition.autoRefresh);
    } on ProjectGatewayException catch (error) {
      if (mounted) setState(() => _answer = projectErrorMessage(error));
    } catch (error) {
      if (mounted) {
        setState(() => _answer = 'The watch did not change: $error');
      }
    } finally {
      if (mounted) setState(() => _toggling = false);
    }
  }

  /// Starts the render.
  ///
  /// The "once" guarantee is the BUTTON's: `_rendering` disables it, so there is no path
  /// to a second call while the first is running. A guard here as well would be a second
  /// mechanism for one rule, and a sabotage that removed it stayed green — which is what
  /// a redundant guard looks like from a lane. Removed rather than left looking load
  /// bearing.
  Future<void> _render() async {
    final render = widget.onRender;
    if (render == null) return;
    setState(() => _rendering = true);
    try {
      final answer = await render();
      if (mounted) setState(() => _answer = answer.label);
    } on ProjectGatewayException catch (error) {
      // The engine's own message is where the reason lives, so it is read here rather
      // than dropped: a spinner that stops with the row unchanged is indistinguishable
      // from a button that was never wired up.
      if (mounted) setState(() => _answer = projectErrorMessage(error));
    } catch (error) {
      // Anything that is not a bridge refusal still has to be visible. A missing catch
      // here would leave the row silent AND the exception unhandled, which is the worse
      // of the two: the person sees a button that does nothing and the log sees nothing
      // either.
      if (mounted) {
        setState(() => _answer = 'The render did not finish: $error');
      }
    } finally {
      if (mounted) setState(() => _rendering = false);
    }
  }

  Future<void> _expand() async {
    final load = widget.onLoadDependencies;
    if (load == null) return;
    setState(() => _loading = true);
    try {
      final rows = await load();
      if (!mounted) return;
      setState(() {
        _dependencies = rows;
        _loading = false;
      });
    } catch (_) {
      // A ledger that cannot be read is not a render that is wrong. Closing the
      // list keeps the last answer off screen rather than claiming the render read
      // nothing, which would be a statement about the scene.
      if (!mounted) return;
      setState(() => _loading = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final composition = widget.composition;
    // Three different problems with three different answers, and the colour says which
    // without a sentence. A missing source wants the file found; a changed source wants a
    // re-render; a DETACHED render wants its clip put back, and a re-render is the wrong
    // move because there is nothing left in the project for the result to go into.
    final colour = switch (composition.state) {
      'missing' => OrColors.danger,
      'detached' => OrColors.ai,
      _ => OrColors.warning,
    };
    final glyph = switch (composition.state) {
      'missing' => Icons.help_outline,
      'detached' => Icons.link_off,
      _ => Icons.update,
    };
    return Padding(
      padding: const EdgeInsets.only(bottom: OrSpacing.x2),
      child: InkWell(
        key: ValueKey('composition-${composition.id}'),
        onTap: widget.onSelect,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                Icon(glyph, size: 12, color: colour),
                const SizedBox(width: OrSpacing.x1),
                Expanded(
                  // The NAME first and the folder under it, because the row has
                  // one line and truncates from the end: a long path loses exactly
                  // the part a person recognises, so two scenes in different
                  // folders would render as the same string.
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        composition.sourceName ?? composition.source,
                        key: ValueKey('composition-name-${composition.id}'),
                        style: TextStyle(
                          color: colour,
                          fontSize: OrType.metadataCompactSize,
                          fontWeight: FontWeight.w600,
                        ),
                        overflow: TextOverflow.ellipsis,
                      ),
                      if (composition.sourceFolder.isNotEmpty)
                        Text(
                          composition.sourceFolder,
                          key: ValueKey('composition-folder-${composition.id}'),
                          style: const TextStyle(
                            color: OrColors.textMuted,
                            fontSize: OrType.tinySize,
                          ),
                          overflow: TextOverflow.ellipsis,
                        ),
                    ],
                  ),
                ),
                // Only when there is something to list. A render that reads nothing
                // beside its source has no files to show, and a control that opened an
                // empty list would teach people it does nothing.
                // Only on a stale row, and only when a session can render: an inert
                // control teaches people the button does not work.
                if (widget.onRender != null)
                  IconButton(
                    key: ValueKey('composition-render-${composition.id}'),
                    tooltip: 'Render this again from its source',
                    onPressed: _rendering ? null : _render,
                    padding: EdgeInsets.zero,
                    constraints: const BoxConstraints.tightFor(
                      width: 24,
                      height: 24,
                    ),
                    icon: _rendering
                        ? const SizedBox(
                            width: 10,
                            height: 10,
                            child: CircularProgressIndicator(
                              strokeWidth: 1.5,
                              color: OrColors.warning,
                            ),
                          )
                        : Icon(
                            Icons.play_circle_outline,
                            size: 12,
                            color: OrColors.warning,
                          ),
                  ),
                if (widget.onToggleWatch != null)
                  IconButton(
                    key: ValueKey('composition-watch-${composition.id}'),
                    tooltip: composition.autoRefresh
                        ? 'Stop keeping this render current'
                        : 'Keep this render current when its source moves',
                    onPressed: _toggling ? null : _toggleWatch,
                    padding: EdgeInsets.zero,
                    constraints: const BoxConstraints.tightFor(
                      width: 24,
                      height: 24,
                    ),
                    // Filled bell means "this one looks after itself", which is a STATE
                    // of the row rather than an action someone is about to take.
                    icon: Icon(
                      composition.autoRefresh
                          ? Icons.notifications_active
                          : Icons.notifications_none,
                      size: 12,
                      color: composition.autoRefresh
                          ? OrColors.selection
                          : OrColors.textSecondary,
                    ),
                  ),
                if (composition.dependencies > 0 &&
                    widget.onLoadDependencies != null)
                  IconButton(
                    key: ValueKey('composition-files-${composition.id}'),
                    tooltip:
                        composition.watchedLabel ?? 'Files this render read',
                    onPressed: _loading ? null : _expand,
                    padding: EdgeInsets.zero,
                    constraints: const BoxConstraints.tightFor(
                      width: 24,
                      height: 24,
                    ),
                    icon: Icon(
                      _dependencies == null ? Icons.folder_open : Icons.folder,
                      size: 12,
                      color: OrColors.textSecondary,
                    ),
                  ),
              ],
            ),
            const SizedBox(height: 2),
            Text(
              _rendering ? 'Rendering again…' : composition.label,
              key: ValueKey('composition-label-${composition.id}'),
              style: const TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
                height: 1.3,
              ),
            ),
            // The answer to the last render, beside the state rather than instead of
            // it: the state is the ledger's truth about the file, and this is what the
            // button just said. One replacing the other would mean a person could
            // either see what the link is or what pressing did, never both.
            if (_answer.isNotEmpty)
              Text(
                _answer,
                key: ValueKey('composition-answer-${composition.id}'),
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  height: 1.3,
                ),
              ),
            // Only when there is something to say. A code render reads nothing but
            // itself, and "reads 0 files" on every one of those rows is a line that
            // teaches people to stop reading the lines.
            if (composition.watchedLabel case final watched?)
              Text(
                watched,
                key: ValueKey('composition-watched-${composition.id}'),
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  height: 1.3,
                ),
              ),
            // Said on every watched row, stale or not: a person who asked a render to
            // look after itself needs to see that it took, and the fact is true whether
            // or not the source happens to have moved this second.
            if (composition.autoRefresh)
              Text(
                'Keeps itself current',
                key: ValueKey('composition-auto-${composition.id}'),
                style: const TextStyle(
                  // The same cyan the rest of the window uses for "this is on", so the
                  // line reads as a state rather than as metadata.
                  color: OrColors.selection,
                  fontSize: OrType.tinySize,
                  height: 1.3,
                ),
              ),
            if (_dependencies case final rows?)
              for (final dependency in rows)
                Padding(
                  key: ValueKey(
                    'composition-file-${composition.id}-${dependency.path}',
                  ),
                  padding: const EdgeInsets.only(left: OrSpacing.x3, top: 2),
                  child: Text(
                    '${dependency.path} — ${dependency.stateLabel}',
                    style: TextStyle(
                      color: dependency.missing
                          ? OrColors.danger
                          : dependency.changed
                          ? OrColors.warning
                          : OrColors.textMuted,
                      fontSize: OrType.tinySize,
                      height: 1.3,
                    ),
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
          ],
        ),
      ),
    );
  }
}
