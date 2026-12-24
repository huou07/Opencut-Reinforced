import 'package:flutter/material.dart';

import '../project/export_profile.dart';

class BatchExportProject {
  const BatchExportProject({
    required this.id,
    required this.name,
    required this.defaultProfile,
  });

  final String id;
  final String name;
  final ExportProfile defaultProfile;
}

class BatchExportSelection {
  const BatchExportSelection({
    required this.projectId,
    required this.profile,
    required this.quality,
  });

  final String projectId;
  final ExportProfile profile;
  final ExportQuality quality;
}

/// Picks a set of open projects and the settings each job will keep.
Future<List<BatchExportSelection>?> showBatchExportDialog(
  BuildContext context, {
  required List<BatchExportProject> projects,
}) {
  return showDialog<List<BatchExportSelection>>(
    context: context,
    builder: (_) => _BatchExportDialog(projects: projects),
  );
}

class _BatchExportDialog extends StatefulWidget {
  const _BatchExportDialog({required this.projects});

  final List<BatchExportProject> projects;

  @override
  State<_BatchExportDialog> createState() => _BatchExportDialogState();
}

class _BatchExportDialogState extends State<_BatchExportDialog> {
  late final Map<String, bool> _selected = {
    for (final project in widget.projects) project.id: false,
  };
  late final Map<String, ExportProfile> _profiles = {
    for (final project in widget.projects) project.id: project.defaultProfile,
  };
  late final Map<String, ExportQuality> _qualities = {
    for (final project in widget.projects) project.id: ExportQuality.quality,
  };

  @override
  Widget build(BuildContext context) {
    final anySelected = _selected.values.any((value) => value);
    return AlertDialog(
      key: const ValueKey('batch-export-dialog'),
      title: const Text('Queue exports'),
      content: SizedBox(
        width: 560,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 430),
          child: widget.projects.isEmpty
              ? const Text(
                  'No open project can be queued. Open a project first.',
                  key: ValueKey('batch-export-empty'),
                )
              : ListView.separated(
                  shrinkWrap: true,
                  itemCount: widget.projects.length,
                  separatorBuilder: (_, _) => const Divider(height: 1),
                  itemBuilder: (context, index) {
                    final project = widget.projects[index];
                    final selected = _selected[project.id] ?? false;
                    return Padding(
                      key: ValueKey('batch-export-row-${project.id}'),
                      padding: const EdgeInsets.symmetric(vertical: 6),
                      child: Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Checkbox(
                            key: ValueKey('batch-export-select-${project.id}'),
                            value: selected,
                            onChanged: (value) => setState(
                              () => _selected[project.id] = value ?? false,
                            ),
                          ),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Text(
                                  project.name,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: const TextStyle(
                                    fontSize: 13,
                                    fontWeight: FontWeight.w600,
                                  ),
                                ),
                                const SizedBox(height: 4),
                                Wrap(
                                  spacing: 8,
                                  runSpacing: 4,
                                  children: [
                                    DropdownButton<ExportProfile>(
                                      key: ValueKey(
                                        'batch-export-profile-${project.id}',
                                      ),
                                      value: _profiles[project.id],
                                      isDense: true,
                                      items: [
                                        for (final profile
                                            in ExportProfile.offered)
                                          DropdownMenuItem(
                                            value: profile,
                                            child: Text(profile.label),
                                          ),
                                      ],
                                      onChanged: (value) => setState(() {
                                        if (value != null) {
                                          _profiles[project.id] = value;
                                        }
                                      }),
                                    ),
                                    DropdownButton<ExportQuality>(
                                      key: ValueKey(
                                        'batch-export-quality-${project.id}',
                                      ),
                                      value: _qualities[project.id],
                                      isDense: true,
                                      items: [
                                        for (final quality
                                            in ExportQuality.values)
                                          DropdownMenuItem(
                                            value: quality,
                                            child: Text(quality.label),
                                          ),
                                      ],
                                      onChanged: (value) => setState(() {
                                        if (value != null) {
                                          _qualities[project.id] = value;
                                        }
                                      }),
                                    ),
                                  ],
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    );
                  },
                ),
        ),
      ),
      actions: [
        TextButton(
          key: const ValueKey('batch-export-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('batch-export-confirm'),
          onPressed: anySelected
              ? () => Navigator.of(context).pop([
                  for (final project in widget.projects)
                    if (_selected[project.id] == true)
                      BatchExportSelection(
                        projectId: project.id,
                        profile: _profiles[project.id]!,
                        quality: _qualities[project.id]!,
                      ),
                ])
              : null,
          child: const Text('Choose destinations'),
        ),
      ],
    );
  }
}
