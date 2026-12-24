import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/ai_models.dart';
import '../project/project_gateway.dart';
import '../project/project_error_message.dart';
import '../support/byte_size.dart';
import '../widgets/or_widgets.dart';

/// Settings panel for the optional local matting and beat-detection models.
///
/// Both models are installed from a file the person already has, using the same
/// verified installer as `or matte install` and `or beats install`. The panel
/// shows the install state, the pinned licence and size, and never downloads
/// anything without a chosen file.
class AiModelsPanel extends StatefulWidget {
  const AiModelsPanel({super.key, required this.gateway, this.pickFile});

  final ProjectAiModelGateway gateway;
  final Future<String?> Function()? pickFile;

  @override
  State<AiModelsPanel> createState() => _AiModelsPanelState();
}

class _AiModelsPanelState extends State<AiModelsPanel> {
  ProjectAiModelCatalog? _catalog;
  bool _loading = true;
  String? _error;
  String? _busyModel;
  String? _notice;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final catalog = await widget.gateway.aiModels();
      if (!mounted) return;
      setState(() {
        _catalog = catalog;
        _loading = false;
      });
    } on ProjectGatewayException catch (error) {
      if (!mounted) return;
      setState(() {
        _loading = false;
        _error = projectErrorMessage(error);
      });
    } catch (_) {
      if (!mounted) return;
      setState(() {
        _loading = false;
        _error = 'The local model catalog could not be read.';
      });
    }
  }

  Future<void> _install(ProjectAiModel model) async {
    final raw = await showDialog<String>(
      context: context,
      builder: (dialogContext) =>
          _InstallModelDialog(model: model, pickFile: widget.pickFile),
    );
    final path = raw?.trim() ?? '';
    if (path.isEmpty || !mounted) return;
    setState(() {
      _busyModel = model.modelId;
      _error = null;
      _notice = null;
    });
    try {
      final result = await widget.gateway.installAiModel(
        modelId: model.modelId,
        sourcePath: path,
      );
      if (!mounted) return;
      setState(() {
        _busyModel = null;
        if (result.ok) {
          _notice = result.message.isEmpty
              ? '${model.label} installed.'
              : result.message;
        } else {
          _error = result.message.isEmpty
              ? '${model.label} could not be installed.'
              : result.message;
        }
      });
      if (result.ok) await _load();
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _busyModel = null;
        _error = '${model.label} could not be installed: $error';
      });
    }
  }

  Future<void> _remove(ProjectAiModel model) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: Text('Remove ${model.label}?'),
        content: Text(
          'Background removal${model.task == 'matte' ? ' or beat detection ' : ' '}'
          'that uses this model will need it installed again. '
          'Projects are not changed.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const ValueKey('ai-model-remove-confirm'),
            onPressed: () => Navigator.of(dialogContext).pop(true),
            child: const Text('Remove'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    setState(() {
      _busyModel = model.modelId;
      _error = null;
      _notice = null;
    });
    try {
      final result = await widget.gateway.removeAiModel(model.modelId);
      if (!mounted) return;
      setState(() {
        _busyModel = null;
        if (result.ok) {
          _notice = '${model.label} removed.';
        } else {
          _error = result.message.isEmpty
              ? '${model.label} could not be removed.'
              : result.message;
        }
      });
      if (result.ok) await _load();
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _busyModel = null;
        _error = '${model.label} could not be removed: $error';
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    return OrPanel(
      key: const ValueKey('ai-models-panel'),
      title: 'Background removal & beat models',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Text(
            'Optional local models for background removal and beat detection. '
            'Install a model file you already have; the app verifies its size '
            'and checksum and keeps it in its model folder.',
            style: TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.metadataSize,
            ),
          ),
          if (_notice != null) ...[
            const SizedBox(height: OrSpacing.x2),
            Text(
              _notice!,
              key: const ValueKey('ai-models-notice'),
              style: const TextStyle(color: OrColors.success),
            ),
          ],
          if (_error != null) ...[
            const SizedBox(height: OrSpacing.x2),
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  child: Text(
                    _error!,
                    key: const ValueKey('ai-models-error'),
                    style: const TextStyle(color: OrColors.warning),
                  ),
                ),
                TextButton(
                  onPressed: _loading ? null : _load,
                  child: const Text('Retry'),
                ),
              ],
            ),
          ],
          const SizedBox(height: OrSpacing.x3),
          if (_loading)
            const Row(
              children: [
                SizedBox.square(
                  dimension: 16,
                  child: CircularProgressIndicator(strokeWidth: 2),
                ),
                SizedBox(width: OrSpacing.x2),
                Text('Reading installed models…'),
              ],
            )
          else if (_catalog != null) ...[
            for (final model in _catalog!.models)
              _modelCard(model, busy: _busyModel == model.modelId),
            if (_catalog!.models.isEmpty)
              const Text(
                'This build reports no optional models.',
                style: TextStyle(color: OrColors.textMuted),
              ),
            if (_catalog!.storeRoot.isNotEmpty) ...[
              const SizedBox(height: OrSpacing.x1),
              Text(
                'Model folder: ${_catalog!.storeRoot}',
                key: const ValueKey('ai-models-store-root'),
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
            ],
          ],
        ],
      ),
    );
  }

  Widget _modelCard(ProjectAiModel model, {required bool busy}) {
    return Container(
      key: ValueKey('ai-model-${model.modelId}'),
      margin: const EdgeInsets.only(bottom: OrSpacing.x2),
      padding: const EdgeInsets.all(OrSpacing.x3),
      decoration: BoxDecoration(
        color: OrColors.surface,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: OrColors.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  model.label,
                  style: const TextStyle(
                    color: OrColors.text,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
              const SizedBox(width: OrSpacing.x2),
              OrBadge(model.installed ? 'Installed' : 'Not installed'),
            ],
          ),
          const SizedBox(height: OrSpacing.x1),
          Text(
            '${model.taskLabel} · ${byteSizeLabel(model.sizeBytes)} · '
            '${model.license}',
            style: const TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.tinySize,
            ),
          ),
          if (model.summary.isNotEmpty) ...[
            const SizedBox(height: OrSpacing.x1),
            Text(
              model.summary,
              style: const TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
          ],
          if (busy) ...[
            const SizedBox(height: OrSpacing.x2),
            const LinearProgressIndicator(
              key: ValueKey('ai-model-progress'),
              minHeight: 3,
            ),
            const SizedBox(height: OrSpacing.x1),
            const Text(
              'Verifying and installing the model…',
              style: TextStyle(
                color: OrColors.textSecondary,
                fontSize: OrType.tinySize,
              ),
            ),
          ],
          const SizedBox(height: OrSpacing.x2),
          Wrap(
            spacing: OrSpacing.x2,
            runSpacing: OrSpacing.x1,
            children: [
              if (!model.installed)
                OutlinedButton.icon(
                  key: ValueKey('ai-model-install-${model.modelId}'),
                  onPressed: busy ? null : () => _install(model),
                  icon: const Icon(Icons.install_desktop_outlined, size: 16),
                  label: const Text('Install from file…'),
                ),
              if (model.installed)
                OutlinedButton.icon(
                  key: ValueKey('ai-model-remove-${model.modelId}'),
                  onPressed: busy ? null : () => _remove(model),
                  icon: const Icon(Icons.delete_outline, size: 16),
                  label: const Text('Remove'),
                ),
            ],
          ),
        ],
      ),
    );
  }
}

class _InstallModelDialog extends StatefulWidget {
  const _InstallModelDialog({required this.model, this.pickFile});

  final ProjectAiModel model;
  final Future<String?> Function()? pickFile;

  @override
  State<_InstallModelDialog> createState() => _InstallModelDialogState();
}

class _InstallModelDialogState extends State<_InstallModelDialog> {
  final TextEditingController _path = TextEditingController();
  bool _picking = false;

  @override
  void dispose() {
    _path.dispose();
    super.dispose();
  }

  Future<void> _pick() async {
    final pickFile = widget.pickFile;
    if (pickFile == null || _picking) return;
    setState(() => _picking = true);
    try {
      final picked = await pickFile();
      if (!mounted) return;
      if (picked != null && picked.isNotEmpty) _path.text = picked;
    } finally {
      if (mounted) setState(() => _picking = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final model = widget.model;
    return AlertDialog(
      key: const ValueKey('ai-model-install-dialog'),
      scrollable: true,
      title: Text('Install ${model.label}'),
      content: SizedBox(
        width: 460,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              'Choose the ONNX file for ${model.modelId}. The app verifies its '
              'size (${byteSizeLabel(model.sizeBytes)}) and SHA-256 before '
              'accepting it.',
              style: const TextStyle(
                color: OrColors.textSecondary,
                fontSize: OrType.metadataSize,
              ),
            ),
            const SizedBox(height: OrSpacing.x2),
            TextField(
              key: const ValueKey('ai-model-path'),
              controller: _path,
              autofocus: true,
              decoration: const InputDecoration(
                labelText: 'Model file on the host',
                hintText: '/path/to/model.onnx',
                isDense: true,
              ),
            ),
            if (widget.pickFile != null) ...[
              const SizedBox(height: OrSpacing.x1),
              Align(
                alignment: Alignment.centerLeft,
                child: OutlinedButton.icon(
                  key: const ValueKey('ai-model-pick-file'),
                  onPressed: _picking ? null : _pick,
                  icon: const Icon(Icons.folder_open_outlined, size: 16),
                  label: Text(_picking ? 'Choosing…' : 'Choose file…'),
                ),
              ),
            ],
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('ai-model-install-confirm'),
          onPressed: () => Navigator.of(context).pop(_path.text),
          child: const Text('Install'),
        ),
      ],
    );
  }
}
