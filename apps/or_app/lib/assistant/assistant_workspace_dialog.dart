import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import 'assistant_controller.dart';
import 'assistant_settings.dart';

/// Chooses where the host starts the assistant: its installed agent workspace,
/// the open project folder, or a folder on the host.
Future<({AssistantWorkspaceMode mode, String path})?>
showAssistantWorkspaceDialog({
  required BuildContext context,
  required AssistantController controller,
}) => showDialog<({AssistantWorkspaceMode mode, String path})>(
  context: context,
  builder: (_) => _AssistantWorkspaceDialog(controller: controller),
);

class _AssistantWorkspaceDialog extends StatefulWidget {
  const _AssistantWorkspaceDialog({required this.controller});

  final AssistantController controller;

  @override
  State<_AssistantWorkspaceDialog> createState() =>
      _AssistantWorkspaceDialogState();
}

class _AssistantWorkspaceDialogState extends State<_AssistantWorkspaceDialog> {
  late AssistantWorkspaceMode _mode = widget.controller.workspaceMode;
  late final TextEditingController _path = TextEditingController(
    text: _initialPath(widget.controller),
  );
  String? _error;

  static String _initialPath(AssistantController controller) {
    final custom = controller.settings.workspacePath.trim();
    if (custom.isNotEmpty) return custom;
    final current = controller.workspace.trim();
    return current == 'the host workspace' ? '' : current;
  }

  @override
  void dispose() {
    _path.dispose();
    super.dispose();
  }

  String get _description => switch (_mode) {
    AssistantWorkspaceMode.agent =>
      "The host's installed agent workspace with AGENTS.md, guides, skills "
          'and tools.',
    AssistantWorkspaceMode.project =>
      'The host folder containing the open project.',
    AssistantWorkspaceMode.custom =>
      'A folder on the host that already exists.',
  };

  void _save() {
    final path = _path.text.trim();
    if (_mode == AssistantWorkspaceMode.custom && path.isEmpty) {
      setState(() => _error = 'Enter a folder path on the host.');
      return;
    }
    Navigator.of(context).pop((
      mode: _mode,
      path: _mode == AssistantWorkspaceMode.custom ? path : '',
    ));
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      key: const ValueKey('assistant-workspace-dialog'),
      backgroundColor: OrColors.surface,
      title: const Text('Assistant workspace'),
      content: SizedBox(
        width: OrDialogSizes.width(context, 420),
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                'Currently: ${widget.controller.workspace}',
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
              const SizedBox(height: OrSpacing.x2),
              DropdownButtonFormField<AssistantWorkspaceMode>(
                key: const ValueKey('assistant-workspace-mode'),
                initialValue: _mode,
                isExpanded: true,
                dropdownColor: OrColors.surface,
                decoration: const InputDecoration(
                  labelText: 'Workspace',
                  isDense: true,
                ),
                items: const [
                  DropdownMenuItem(
                    value: AssistantWorkspaceMode.agent,
                    child: Text('Agent workspace'),
                  ),
                  DropdownMenuItem(
                    value: AssistantWorkspaceMode.project,
                    child: Text('Project folder'),
                  ),
                  DropdownMenuItem(
                    value: AssistantWorkspaceMode.custom,
                    child: Text('Choose a folder'),
                  ),
                ],
                onChanged: (value) => setState(() {
                  _mode = value ?? _mode;
                  _error = null;
                }),
              ),
              const SizedBox(height: OrSpacing.x2),
              Text(
                _description,
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                  height: 1.35,
                ),
              ),
              if (_mode == AssistantWorkspaceMode.custom) ...[
                const SizedBox(height: OrSpacing.x2),
                TextField(
                  key: const ValueKey('assistant-workspace-path'),
                  controller: _path,
                  autofocus: true,
                  decoration: InputDecoration(
                    labelText: 'Folder path on the host',
                    hintText: '/home/…/workspace',
                    isDense: true,
                    errorText: _error,
                  ),
                  onSubmitted: (_) => _save(),
                ),
              ],
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          key: const ValueKey('assistant-workspace-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('assistant-workspace-save'),
          onPressed: _save,
          child: const Text('Use workspace'),
        ),
      ],
    );
  }
}

/// Asks for one folder path on the host (the browser has no directory picker
/// for the host filesystem).
Future<String?> showHostWorkspaceFolderDialog({
  required BuildContext context,
  required String initialPath,
}) => showDialog<String>(
  context: context,
  builder: (_) => _HostWorkspaceFolderDialog(initialPath: initialPath),
);

class _HostWorkspaceFolderDialog extends StatefulWidget {
  const _HostWorkspaceFolderDialog({required this.initialPath});

  final String initialPath;

  @override
  State<_HostWorkspaceFolderDialog> createState() =>
      _HostWorkspaceFolderDialogState();
}

class _HostWorkspaceFolderDialogState
    extends State<_HostWorkspaceFolderDialog> {
  late final TextEditingController _path = TextEditingController(
    text: widget.initialPath,
  );
  String? _error;

  @override
  void dispose() {
    _path.dispose();
    super.dispose();
  }

  void _submit() {
    final value = _path.text.trim();
    if (value.isEmpty) {
      setState(() => _error = 'Enter a folder path on the host.');
      return;
    }
    Navigator.of(context).pop(value);
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      key: const ValueKey('assistant-workspace-folder-dialog'),
      backgroundColor: OrColors.surface,
      title: const Text('Choose workspace folder'),
      content: SizedBox(
        width: OrDialogSizes.width(context, 420),
        child: TextField(
          key: const ValueKey('assistant-workspace-folder-path'),
          controller: _path,
          autofocus: true,
          decoration: InputDecoration(
            labelText: 'Folder path on the host',
            hintText: '/home/…/workspace',
            isDense: true,
            errorText: _error,
          ),
          onSubmitted: (_) => _submit(),
        ),
      ),
      actions: [
        TextButton(
          key: const ValueKey('assistant-workspace-folder-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('assistant-workspace-folder-confirm'),
          onPressed: _submit,
          child: const Text('Use folder'),
        ),
      ],
    );
  }
}
