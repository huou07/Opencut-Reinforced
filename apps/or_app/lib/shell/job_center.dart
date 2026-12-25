import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';

/// One piece of background work, as the job centre draws it.
///
/// Deliberately not an `ExportFlow` or a `JobSnapshot`: the centre draws a row,
/// and a row needs to say WHICH PROJECT the work belongs to. A job that cannot
/// name its project is the defect the centre exists to fix — before it, a
/// background export was a spinner on a tab and a sentence in the status slot of
/// whichever project happened to be in front.
@immutable
class OrJobEntry {
  const OrJobEntry({
    required this.projectId,
    required this.projectName,
    required this.kind,
    required this.state,
    this.completed,
    this.total,
    this.detail,
    this.failureMessage,
    this.queueJobId,
  });

  /// The tab this work belongs to.
  ///
  /// Carried because the DISPLAYED name is not an identity: two projects may be
  /// called "Untitled", and cancelling by name would then stop the wrong one.
  /// Not drawn — a person reads the name.
  final String projectId;

  /// The project's display name, because "Export" alone does not say whose.
  final String projectName;

  /// What the work is: `Export`, `Import`, `Transcription`.
  final String kind;

  /// The engine's own word: `running`, `succeeded`, `cancelled`, `failed`.
  final String state;

  final BigInt? completed;
  final BigInt? total;

  /// One job-specific fact, such as the encoder an export opened.
  final String? detail;
  final String? failureMessage;

  /// For a queued batch export, the queue's own job id so cancel reaches the
  /// right row even when one project has several queued exports.
  final String? queueJobId;

  /// Whether the job has not finished, so the centre can say what is still
  /// going rather than only what once happened.
  bool get isRunning =>
      state == 'running' || state == 'queued' || state == 'pending';

  bool get failed => state == 'failed';

  /// How far along, as 0..1, or null when the engine has not said.
  ///
  /// Null rather than zero: a bar pinned at 0% and a bar with no measurement are
  /// different statements, and only one of them is true here.
  double? get fraction {
    final done = completed;
    final all = total;
    if (done == null || all == null) return null;
    if (all <= BigInt.zero) return null;
    return done.toDouble() / all.toDouble();
  }

  /// The line under the project name.
  String get progressWords {
    if (failed) return failureMessage ?? 'Failed';
    final done = completed;
    final all = total;
    if (done != null && all != null && all > BigInt.zero) {
      final percent = (fraction! * 100).round();
      return '$kind · $percent% of ${all.toString()} frames';
    }
    final one = detail;
    if (one != null && one.isNotEmpty) return '$kind · $one';
    return kind;
  }
}

/// Every job the workspace knows about, grouped by project.
///
/// A dialog rather than a panel because it answers a question asked from
/// anywhere in the app ("what is my machine doing?") and the answer is short.
class JobCenterDialog extends StatelessWidget {
  const JobCenterDialog({
    super.key,
    required this.jobs,
    this.onCancel,
    this.onRefresh,
    this.onBatchExport,
  });

  final List<OrJobEntry> jobs;
  final void Function(OrJobEntry job)? onCancel;
  final VoidCallback? onRefresh;
  final VoidCallback? onBatchExport;

  static Future<void> show(
    BuildContext context, {
    required List<OrJobEntry> jobs,
    void Function(OrJobEntry job)? onCancel,
    VoidCallback? onRefresh,
    VoidCallback? onBatchExport,
  }) {
    return showDialog<void>(
      context: context,
      builder: (_) => JobCenterDialog(
        jobs: jobs,
        onCancel: onCancel,
        onRefresh: onRefresh,
        onBatchExport: onBatchExport,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final running = jobs.where((job) => job.isRunning).length;
    return AlertDialog(
      title: Text(
        jobs.isEmpty ? 'Nothing is running' : 'Work ($running running)',
      ),
      content: SizedBox(
        width: OrDialogSizes.width(context, 460),
        child: jobs.isEmpty
            ? const Text(
                'Exports, imports and analysis asked of this workspace appear '
                'here, with the project each one belongs to.',
                key: ValueKey('job-center-empty'),
              )
            : ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 420),
                child: ListView.separated(
                  shrinkWrap: true,
                  itemCount: jobs.length,
                  separatorBuilder: (_, _) => const Divider(height: 1),
                  itemBuilder: (context, index) =>
                      _JobRow(job: jobs[index], onCancel: onCancel),
                ),
              ),
      ),
      actions: [
        if (onBatchExport != null)
          TextButton(
            key: const ValueKey('job-center-batch-export'),
            onPressed: onBatchExport,
            child: const Text('Queue exports'),
          ),
        if (onRefresh != null)
          TextButton(
            key: const ValueKey('job-center-refresh'),
            onPressed: onRefresh,
            child: const Text('Refresh'),
          ),
        TextButton(
          key: const ValueKey('job-center-close'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Close'),
        ),
      ],
    );
  }
}

class _JobRow extends StatelessWidget {
  const _JobRow({required this.job, this.onCancel});

  final OrJobEntry job;
  final void Function(OrJobEntry job)? onCancel;

  @override
  Widget build(BuildContext context) {
    final fraction = job.fraction;
    return Padding(
      key: ValueKey<String>('job-center-row-${job.projectId}-${job.kind}'),
      padding: const EdgeInsets.symmetric(vertical: OrSpacing.x2),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Icon(
            job.failed
                ? Icons.error_outline
                : (job.isRunning ? Icons.sync : Icons.check_circle_outline),
            size: 16,
            color: job.failed
                ? OrColors.warning
                : (job.isRunning ? OrColors.selection : OrColors.textMuted),
          ),
          const SizedBox(width: OrSpacing.x2),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  job.projectName,
                  style: const TextStyle(
                    fontSize: OrType.metadataSize,
                    fontWeight: FontWeight.w600,
                  ),
                ),
                const SizedBox(height: 2),
                Text(
                  job.progressWords,
                  style: const TextStyle(
                    fontSize: OrType.tinySize,
                    color: OrColors.textMuted,
                  ),
                ),
                if (fraction != null) ...[
                  const SizedBox(height: 4),
                  LinearProgressIndicator(
                    key: ValueKey<String>(
                      'job-center-progress-${job.projectId}-${job.kind}',
                    ),
                    value: fraction,
                    minHeight: 3,
                    backgroundColor: OrColors.border,
                  ),
                ],
              ],
            ),
          ),
          // Only while there is something to stop: a cancel button on a finished
          // job is a control that cannot do what it says.
          if (job.isRunning && onCancel != null)
            TextButton(
              key: ValueKey<String>(
                'job-center-cancel-${job.projectId}-${job.kind}',
              ),
              onPressed: () => onCancel!(job),
              child: const Text('Cancel'),
            ),
        ],
      ),
    );
  }
}
