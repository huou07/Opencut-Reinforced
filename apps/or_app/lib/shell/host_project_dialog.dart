import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/project_gateway.dart';

/// Opens a host project from a browser without making the person type a path
/// they cannot see. The host's open projects and recent list are offered as
/// rows; a full path field stays for anything not on the list yet.
class HostProjectDialog extends StatefulWidget {
  const HostProjectDialog({super.key, required this.projects});

  final List<HostRecentProject> projects;

  @override
  State<HostProjectDialog> createState() => _HostProjectDialogState();
}

class _HostProjectDialogState extends State<HostProjectDialog> {
  final _path = TextEditingController();

  @override
  void dispose() {
    _path.dispose();
    super.dispose();
  }

  void _submit() {
    final value = _path.text.trim();
    if (value.isEmpty) return;
    Navigator.of(context).pop(value);
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      scrollable: true,
      title: const Text('Open project'),
      content: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 500),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (widget.projects.isNotEmpty) ...[
              const Text(
                'Projects on this host',
                style: TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
              const SizedBox(height: OrSpacing.x1),
              ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 280),
                child: ListView.separated(
                  shrinkWrap: true,
                  itemCount: widget.projects.length,
                  separatorBuilder: (_, _) => const Divider(height: 1),
                  itemBuilder: (context, index) {
                    final project = widget.projects[index];
                    return ListTile(
                      key: ValueKey('host-open-project-$index'),
                      contentPadding: const EdgeInsets.symmetric(
                        horizontal: OrSpacing.x1,
                        vertical: OrSpacing.x1,
                      ),
                      title: Row(
                        children: [
                          Expanded(
                            child: Text(
                              project.name,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: const TextStyle(
                                color: OrColors.text,
                                fontSize: OrType.metadataSize,
                                fontWeight: FontWeight.w600,
                              ),
                            ),
                          ),
                          if (project.open)
                            const Padding(
                              padding: EdgeInsets.only(left: OrSpacing.x1),
                              child: Text(
                                'Open',
                                style: TextStyle(
                                  color: OrColors.primary,
                                  fontSize: OrType.tinySize,
                                ),
                              ),
                            ),
                        ],
                      ),
                      subtitle: Text(
                        project.path,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          color: OrColors.textMuted,
                          fontSize: OrType.tinySize,
                        ),
                      ),
                      onTap: () => Navigator.of(context).pop(project.path),
                    );
                  },
                ),
              ),
              const SizedBox(height: OrSpacing.x2),
            ],
            TextField(
              key: const ValueKey('host-open-project-path'),
              controller: _path,
              decoration: const InputDecoration(
                labelText: 'Project path on the host',
                hintText: '/home/…/project.orproj',
                isDense: true,
              ),
              onSubmitted: (_) => _submit(),
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          key: const ValueKey('host-open-project-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('host-open-project-confirm'),
          onPressed: _submit,
          child: const Text('Open'),
        ),
      ],
    );
  }
}
