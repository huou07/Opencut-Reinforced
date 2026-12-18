import 'package:flutter/material.dart';

import '../design/or_typography.dart';

/// Collects the host path for a new project without a browser prompt. The host
/// supplies the starting path, so accepting the default is one tap on a phone.
class HostProjectPathDialog extends StatefulWidget {
  const HostProjectPathDialog({
    super.key,
    required this.initialPath,
    this.title = 'Create project',
    this.confirmLabel = 'Create',
  });

  final String initialPath;
  final String title;
  final String confirmLabel;

  @override
  State<HostProjectPathDialog> createState() => _HostProjectPathDialogState();
}

class _HostProjectPathDialogState extends State<HostProjectPathDialog> {
  late final TextEditingController _path = TextEditingController(
    text: widget.initialPath,
  );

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
      title: Text(widget.title),
      content: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 500),
        child: TextField(
          key: const ValueKey('host-project-path-input'),
          controller: _path,
          autofocus: true,
          decoration: const InputDecoration(
            labelText: 'Project file on the host',
            hintText: '/home/…/project.orproj',
            isDense: true,
            helperStyle: TextStyle(fontSize: OrType.tinySize),
          ),
          onSubmitted: (_) => _submit(),
        ),
      ),
      actions: [
        TextButton(
          key: const ValueKey('host-project-path-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('host-project-path-confirm'),
          onPressed: _submit,
          child: Text(widget.confirmLabel),
        ),
      ],
    );
  }
}
