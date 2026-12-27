import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/project_gateway.dart';
import 'export_flow.dart';

/// The Export Status Queue panel: Running, Waiting and Finished sections.
///
/// Shown as an anchored popover on desktop and a bottom sheet on compact
/// viewports. It owns the only cancel controls for exports; the main Export
/// button never turns into a cancel button.
class ExportStatusQueuePanel extends StatelessWidget {
  const ExportStatusQueuePanel({
    super.key,
    required this.queue,
    required this.onCancel,
    required this.onReorder,
    required this.onClearFinished,
    required this.onClose,
    this.showClose = true,
  });

  final ValueListenable<ProjectExportQueueSnapshot> queue;
  final Future<void> Function(String jobId) onCancel;
  final Future<void> Function(String jobId, int newIndex) onReorder;
  final Future<void> Function() onClearFinished;
  final VoidCallback onClose;
  final bool showClose;

  @override
  Widget build(BuildContext context) {
    return ValueListenableBuilder<ProjectExportQueueSnapshot>(
      valueListenable: queue,
      builder: (context, snapshot, _) {
        final running = snapshot.running;
        final waiting = snapshot.waiting;
        final history = snapshot.history;
        return Column(
          key: const ValueKey('export-status-queue'),
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(
                OrSpacing.x4,
                OrSpacing.x3,
                OrSpacing.x2,
                OrSpacing.x2,
              ),
              child: Row(
                children: [
                  const Expanded(
                    child: Text(
                      'Export Status Queue',
                      style: TextStyle(
                        fontSize: OrType.metadataSize,
                        fontWeight: FontWeight.w700,
                      ),
                    ),
                  ),
                  if (history.isNotEmpty)
                    TextButton(
                      key: const ValueKey('export-queue-clear-finished'),
                      onPressed: () => onClearFinished(),
                      child: const Text('Clear finished'),
                    ),
                  if (showClose)
                    IconButton(
                      key: const ValueKey('export-queue-close'),
                      tooltip: 'Close',
                      onPressed: onClose,
                      icon: const Icon(Icons.close, size: 18),
                    ),
                ],
              ),
            ),
            const Divider(height: 1),
            Flexible(
              child: SingleChildScrollView(
                padding: const EdgeInsets.fromLTRB(
                  OrSpacing.x4,
                  OrSpacing.x2,
                  OrSpacing.x4,
                  OrSpacing.x4,
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    _SectionHeader(
                      key: const ValueKey('export-queue-running'),
                      label: 'Running',
                      count: running == null ? 0 : 1,
                    ),
                    if (running == null)
                      const _EmptyLine('Nothing is exporting right now.')
                    else
                      _RunningRow(
                        item: running,
                        onCancel: () => onCancel(running.jobId),
                      ),
                    const SizedBox(height: OrSpacing.x3),
                    _SectionHeader(
                      key: const ValueKey('export-queue-waiting'),
                      label: 'Waiting',
                      count: waiting.length,
                    ),
                    if (waiting.isEmpty)
                      const _EmptyLine('No exports are waiting.')
                    else
                      _WaitingList(
                        items: waiting,
                        onCancel: onCancel,
                        onReorder: onReorder,
                      ),
                    const SizedBox(height: OrSpacing.x3),
                    _SectionHeader(
                      key: const ValueKey('export-queue-finished'),
                      label: 'Finished',
                      count: history.length,
                    ),
                    if (history.isEmpty)
                      const _EmptyLine('Finished exports appear here.')
                    else
                      for (final item in history)
                        _FinishedRow(
                          key: ValueKey('export-queue-history-${item.jobId}'),
                          item: item,
                        ),
                  ],
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}

class _SectionHeader extends StatelessWidget {
  const _SectionHeader({super.key, required this.label, required this.count});

  final String label;
  final int count;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: OrSpacing.x1),
      child: Row(
        children: [
          Text(
            label.toUpperCase(),
            style: const TextStyle(
              fontSize: OrType.tinySize,
              fontWeight: FontWeight.w700,
              letterSpacing: 0.8,
              color: OrColors.textMuted,
            ),
          ),
          const SizedBox(width: OrSpacing.x2),
          Text(
            '$count',
            style: const TextStyle(
              fontSize: OrType.tinySize,
              color: OrColors.textMuted,
              fontFeatures: [FontFeature.tabularFigures()],
            ),
          ),
        ],
      ),
    );
  }
}

class _EmptyLine extends StatelessWidget {
  const _EmptyLine(this.text);
  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: OrSpacing.x1),
    child: Text(
      text,
      style: const TextStyle(
        fontSize: OrType.tinySize,
        color: OrColors.textMuted,
      ),
    ),
  );
}

class _QueueItemTitle extends StatelessWidget {
  const _QueueItemTitle({required this.item});
  final ProjectExportQueueItem item;

  @override
  Widget build(BuildContext context) {
    final profile = item.profile.isEmpty ? 'export' : item.profile;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          item.projectName.isEmpty ? 'Untitled project' : item.projectName,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: const TextStyle(
            fontSize: OrType.metadataCompactSize,
            fontWeight: FontWeight.w600,
          ),
        ),
        const SizedBox(height: 1),
        Text(
          [
            profile,
            if (item.settingsSummary.isNotEmpty) item.settingsSummary,
            item.outputName,
          ].join(' · '),
          maxLines: 2,
          overflow: TextOverflow.ellipsis,
          style: const TextStyle(
            fontSize: OrType.tinySize,
            color: OrColors.textMuted,
          ),
        ),
      ],
    );
  }
}

class _RunningRow extends StatelessWidget {
  const _RunningRow({required this.item, required this.onCancel});

  final ProjectExportQueueItem item;
  final VoidCallback onCancel;

  @override
  Widget build(BuildContext context) {
    final fraction = item.fraction;
    return Container(
      key: ValueKey('export-queue-running-${item.jobId}'),
      padding: const EdgeInsets.symmetric(vertical: OrSpacing.x1),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.center,
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                _QueueItemTitle(item: item),
                const SizedBox(height: OrSpacing.x1),
                Row(
                  children: [
                    Text(
                      item.progressLabel,
                      key: const ValueKey('export-queue-running-progress'),
                      style: const TextStyle(
                        color: OrColors.exportProgress,
                        fontSize: OrType.tinySize,
                        fontWeight: FontWeight.w600,
                        fontFeatures: [FontFeature.tabularFigures()],
                      ),
                    ),
                    const SizedBox(width: OrSpacing.x2),
                    Expanded(
                      child: LinearProgressIndicator(
                        value: fraction,
                        minHeight: 3,
                        backgroundColor: OrColors.border,
                        valueColor: const AlwaysStoppedAnimation<Color>(
                          OrColors.exportProgress,
                        ),
                      ),
                    ),
                  ],
                ),
                if (item.detail case final detail? when detail.isNotEmpty) ...[
                  const SizedBox(height: 2),
                  Text(
                    detail,
                    // The encoder/fallback line is a sentence, not a label: a
                    // 10-bit H.264 fallback names the cause and the way out. One
                    // line cut it to `h264_vaapi: h26...`, so two lines at least
                    // lets the reader see which encoder opened and why.
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(
                      fontSize: OrType.tinySize,
                      color: OrColors.textMuted,
                    ),
                  ),
                ],
              ],
            ),
          ),
          const SizedBox(width: OrSpacing.x2),
          TextButton(
            key: const ValueKey('export-queue-cancel-running'),
            onPressed: onCancel,
            child: const Text('Cancel'),
          ),
        ],
      ),
    );
  }
}

class _WaitingList extends StatelessWidget {
  const _WaitingList({
    required this.items,
    required this.onCancel,
    required this.onReorder,
  });

  final List<ProjectExportQueueItem> items;
  final Future<void> Function(String jobId) onCancel;
  final Future<void> Function(String jobId, int newIndex) onReorder;

  @override
  Widget build(BuildContext context) {
    return ReorderableListView.builder(
      shrinkWrap: true,
      physics: const NeverScrollableScrollPhysics(),
      buildDefaultDragHandles: false,
      itemCount: items.length,
      onReorderItem: (oldIndex, newIndex) {
        if (oldIndex < 0 || oldIndex >= items.length) return;
        final target = newIndex.clamp(0, items.length - 1);
        if (target == oldIndex) return;
        final jobId = items[oldIndex].jobId;
        onReorder(jobId, target);
      },
      itemBuilder: (context, index) {
        final item = items[index];
        return _WaitingRow(
          key: ValueKey('export-queue-waiting-${item.jobId}'),
          item: item,
          index: index,
          total: items.length,
          onCancel: () => onCancel(item.jobId),
          onMoveUp: index == 0 ? null : () => onReorder(item.jobId, index - 1),
          onMoveDown: index == items.length - 1
              ? null
              : () => onReorder(item.jobId, index + 1),
        );
      },
    );
  }
}

class _WaitingRow extends StatelessWidget {
  const _WaitingRow({
    super.key,
    required this.item,
    required this.index,
    required this.total,
    required this.onCancel,
    required this.onMoveUp,
    required this.onMoveDown,
  });

  final ProjectExportQueueItem item;
  final int index;
  final int total;
  final VoidCallback onCancel;
  final VoidCallback? onMoveUp;
  final VoidCallback? onMoveDown;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 2),
      child: Row(
        children: [
          ReorderableDragStartListener(
            index: index,
            child: const Tooltip(
              message: 'Drag to reorder',
              child: Padding(
                padding: EdgeInsets.only(right: 4),
                child: Icon(
                  Icons.drag_handle,
                  size: 18,
                  color: OrColors.textMuted,
                ),
              ),
            ),
          ),
          Expanded(child: _QueueItemTitle(item: item)),
          IconButton(
            key: ValueKey('export-queue-move-up-${item.jobId}'),
            tooltip: 'Move up',
            onPressed: onMoveUp,
            icon: const Icon(Icons.keyboard_arrow_up, size: 18),
            visualDensity: VisualDensity.compact,
            constraints: const BoxConstraints(minWidth: 32, minHeight: 32),
          ),
          IconButton(
            key: ValueKey('export-queue-move-down-${item.jobId}'),
            tooltip: 'Move down',
            onPressed: onMoveDown,
            icon: const Icon(Icons.keyboard_arrow_down, size: 18),
            visualDensity: VisualDensity.compact,
            constraints: const BoxConstraints(minWidth: 32, minHeight: 32),
          ),
          TextButton(
            key: ValueKey('export-queue-cancel-${item.jobId}'),
            onPressed: onCancel,
            style: TextButton.styleFrom(
              minimumSize: const Size(0, 32),
              padding: const EdgeInsets.symmetric(horizontal: 8),
            ),
            child: const Text('Remove'),
          ),
        ],
      ),
    );
  }
}

class _FinishedRow extends StatelessWidget {
  const _FinishedRow({super.key, required this.item});
  final ProjectExportQueueItem item;

  @override
  Widget build(BuildContext context) {
    final failed = item.status == 'failed';
    final cancelled = item.status == 'cancelled';
    final succeeded = item.status == 'succeeded';
    final color = failed
        ? OrColors.warning
        : (cancelled ? OrColors.textMuted : OrColors.exportProgress);
    final word = succeeded ? 'Completed' : (failed ? 'Failed' : 'Cancelled');
    final message = failed
        ? (item.errorCode == null
              ? item.errorMessage
              : exportRefusalSentence(item.errorCode!) ?? item.errorMessage)
        : null;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: 2),
            child: Icon(
              failed
                  ? Icons.error_outline
                  : (cancelled
                        ? Icons.cancel_outlined
                        : Icons.check_circle_outline),
              size: 15,
              color: color,
            ),
          ),
          const SizedBox(width: OrSpacing.x2),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                _QueueItemTitle(item: item),
                Text(
                  message == null || message.isEmpty
                      ? word
                      : '$word · $message',
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: OrType.tinySize, color: color),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
