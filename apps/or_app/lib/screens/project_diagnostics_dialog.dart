import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/project_diagnostics.dart';

/// Shows the same read-only diagnostics the CLI's `project validate` and the
/// Assistant's timeline check use.
Future<void> showProjectDiagnosticsDialog({
  required BuildContext context,
  required ProjectDiagnostics diagnostics,
  Future<ProjectDiagnostics> Function()? onRefresh,
}) => showDialog<void>(
  context: context,
  builder: (context) =>
      _ProjectDiagnosticsDialog(initial: diagnostics, onRefresh: onRefresh),
);

class _ProjectDiagnosticsDialog extends StatefulWidget {
  const _ProjectDiagnosticsDialog({required this.initial, this.onRefresh});

  final ProjectDiagnostics initial;
  final Future<ProjectDiagnostics> Function()? onRefresh;

  @override
  State<_ProjectDiagnosticsDialog> createState() =>
      _ProjectDiagnosticsDialogState();
}

class _ProjectDiagnosticsDialogState extends State<_ProjectDiagnosticsDialog> {
  late ProjectDiagnostics _diagnostics = widget.initial;
  bool _refreshing = false;
  String? _error;

  Future<void> _refresh() async {
    final refresh = widget.onRefresh;
    if (refresh == null || _refreshing) return;
    setState(() {
      _refreshing = true;
      _error = null;
    });
    try {
      final next = await refresh();
      if (!mounted) return;
      setState(() {
        _diagnostics = next;
        _refreshing = false;
      });
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _refreshing = false;
        _error = 'The project check could not run: $error';
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final diagnostics = _diagnostics;
    return AlertDialog(
      key: const ValueKey('project-diagnostics-dialog'),
      title: Row(
        children: [
          Icon(
            diagnostics.ok ? Icons.check_circle_outline : Icons.error_outline,
            size: 20,
            color: diagnostics.ok ? OrColors.success : OrColors.warning,
          ),
          const SizedBox(width: OrSpacing.x2),
          Expanded(
            child: Text(
              diagnostics.ok
                  ? 'Project check passed'
                  : 'Project needs attention',
            ),
          ),
        ],
      ),
      content: SizedBox(
        width: 560,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (_error != null)
                Padding(
                  padding: const EdgeInsets.only(bottom: OrSpacing.x2),
                  child: Text(
                    _error!,
                    key: const ValueKey('project-diagnostics-error'),
                    style: const TextStyle(color: OrColors.warning),
                  ),
                ),
              Text(
                _summaryLine(diagnostics),
                key: const ValueKey('project-diagnostics-summary'),
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.metadataSize,
                ),
              ),
              if (diagnostics.missingMedia.isNotEmpty) ...[
                const SizedBox(height: OrSpacing.x2),
                Text(
                  'Missing media (${diagnostics.missingMedia.length}): '
                  '${diagnostics.missingMedia.join(', ')}',
                  key: const ValueKey('project-diagnostics-missing-media'),
                  style: const TextStyle(color: OrColors.warning),
                ),
              ],
              const SizedBox(height: OrSpacing.x3),
              if (diagnostics.isEmpty)
                Text(
                  'No errors, warnings, or timeline notes were reported.',
                  key: const ValueKey('project-diagnostics-clean'),
                  style: TextStyle(color: OrColors.textMuted),
                ),
              _section('Errors', diagnostics.errors, 'error'),
              _section('Warnings', diagnostics.warnings, 'warning'),
              _section('Timeline notes', diagnostics.info, 'info'),
            ],
          ),
        ),
      ),
      actions: [
        if (widget.onRefresh != null)
          TextButton.icon(
            key: const ValueKey('project-diagnostics-refresh'),
            onPressed: _refreshing ? null : _refresh,
            icon: _refreshing
                ? const SizedBox(
                    width: 14,
                    height: 14,
                    child: CircularProgressIndicator(strokeWidth: 2),
                  )
                : const Icon(Icons.refresh, size: 16),
            label: const Text('Check again'),
          ),
        FilledButton(
          key: const ValueKey('project-diagnostics-close'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Close'),
        ),
      ],
    );
  }

  Widget _section(
    String label,
    List<ProjectDiagnosticItem> items,
    String level,
  ) {
    if (items.isEmpty) return const SizedBox.shrink();
    return Padding(
      padding: const EdgeInsets.only(bottom: OrSpacing.x2),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(
            '$label (${items.length})',
            style: const TextStyle(
              color: OrColors.text,
              fontWeight: FontWeight.w600,
            ),
          ),
          const SizedBox(height: OrSpacing.x1),
          for (final item in items)
            Container(
              key: ValueKey('project-diagnostic-$level-${item.code}'),
              margin: const EdgeInsets.only(bottom: OrSpacing.x1),
              padding: const EdgeInsets.all(OrSpacing.x2),
              decoration: BoxDecoration(
                color: OrColors.surface,
                borderRadius: BorderRadius.circular(6),
                border: Border.all(color: OrColors.border),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    item.code.isEmpty ? label : item.code,
                    style: const TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: 2),
                  Text(item.message),
                  if (item.at != null || item.clipId != null)
                    Padding(
                      padding: const EdgeInsets.only(top: 2),
                      child: Text(
                        [
                          if (item.at != null) 'at ${_seconds(item.at!)}',
                          if (item.trackId != null) 'track ${item.trackId}',
                          if (item.clipId != null) 'clip ${item.clipId}',
                        ].join(' · '),
                        style: TextStyle(
                          color: OrColors.textMuted,
                          fontSize: OrType.tinySize,
                        ),
                      ),
                    ),
                ],
              ),
            ),
        ],
      ),
    );
  }

  String _summaryLine(ProjectDiagnostics diagnostics) {
    final parts = <String>[
      '${diagnostics.errors.length} errors',
      '${diagnostics.warnings.length} warnings',
      '${diagnostics.info.length} notes',
    ];
    if (diagnostics.duration != null) {
      parts.add('duration ${_seconds(diagnostics.duration!)}');
    }
    if (diagnostics.canvasWidth != null && diagnostics.canvasHeight != null) {
      parts.add('${diagnostics.canvasWidth}×${diagnostics.canvasHeight}');
    }
    if (diagnostics.frameRate != null) {
      parts.add('${diagnostics.frameRate} fps');
    }
    return parts.join(' · ');
  }

  String _seconds(String rational) {
    final parts = rational.split('/');
    if (parts.length != 2) return rational;
    final numerator = double.tryParse(parts[0]);
    final denominator = double.tryParse(parts[1]);
    if (numerator == null || denominator == null || denominator == 0) {
      return rational;
    }
    final seconds = numerator / denominator;
    return '${seconds.toStringAsFixed(2)} s';
  }
}
