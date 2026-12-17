import 'dart:async';

import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../widgets/or_widgets.dart';
import 'editor_panel_header.dart';
import 'three_d_scene_service.dart';

const _shapes = ['cube', 'sphere', 'torus'];
const _motions = {
  'turntable': 'Turntable',
  'spin': 'Spin (animation)',
  'pulse': 'Pulse (animation)',
  'wave': 'Wave (animation)',
};
const _colors = [
  ('Blue', 0x3B82F6),
  ('Coral', 0xFB7185),
  ('Amber', 0xF59E0B),
  ('Emerald', 0x10B981),
  ('Violet', 0x8B5CF6),
  ('Silver', 0xE5E7EB),
];

/// Creates a Three.js scene or runs a model file through the host renderer and
/// places the finished clip on the timeline.
class ThreeDPanel extends StatefulWidget {
  const ThreeDPanel({
    super.key,
    required this.service,
    required this.projectPath,
    required this.onImportOutput,
    this.pickModel,
  });

  final ThreeDSceneService service;
  final String projectPath;
  final Future<void> Function(String path) onImportOutput;
  final Future<String?> Function()? pickModel;

  @override
  State<ThreeDPanel> createState() => _ThreeDPanelState();
}

class _ThreeDPanelState extends State<ThreeDPanel> {
  bool _useModel = false;
  String _shape = 'cube';
  int _color = 0x3B82F6;
  String _motion = 'turntable';
  final TextEditingController _model = TextEditingController();
  bool _busy = false;
  String? _jobTool;
  ThreeDRenderState? _state;
  String? _error;
  String? _done;
  Timer? _poll;

  @override
  void dispose() {
    _poll?.cancel();
    _model.dispose();
    super.dispose();
  }

  Future<void> _pickModel() async {
    final pick = widget.pickModel;
    if (pick == null) {
      setState(
        () => _error = 'This window has no file picker for a model file.',
      );
      return;
    }
    final path = await pick();
    if (path == null || path.isEmpty || !mounted) return;
    setState(() {
      _useModel = true;
      _model.text = path;
    });
  }

  Future<void> _render() async {
    if (_busy) return;
    if (widget.projectPath.isEmpty) {
      setState(() => _error = 'Open a project before rendering a 3D scene.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
      _done = null;
      _state = null;
      _jobTool = null;
    });
    final state = await widget.service.render(
      projectPath: widget.projectPath,
      shape: _shape,
      colorRgb: _color,
      motion: _motion,
      modelPath: _useModel ? _model.text.trim() : null,
    );
    if (!mounted) return;
    setState(() => _state = state);
    final failure = state.errorCode != null || state.message != null;
    if (failure && !state.running) {
      setState(() {
        _busy = false;
        _error = state.message ?? state.errorCode;
      });
      return;
    }
    _jobTool = state.tool;
    if (state.running) {
      _poll?.cancel();
      _poll = Timer.periodic(
        const Duration(seconds: 1),
        (_) => unawaited(_pollStatus()),
      );
    } else {
      await _finish(state);
    }
  }

  Future<void> _pollStatus() async {
    final tool = _jobTool;
    if (tool == null || !mounted) return;
    final state = await widget.service.status(tool);
    if (!mounted) return;
    setState(() => _state = state);
    if (state.running) return;
    _poll?.cancel();
    _poll = null;
    if (state.errorCode != null && state.output == null) {
      setState(() {
        _busy = false;
        _error = state.message ?? state.errorCode;
      });
      return;
    }
    await _finish(state);
  }

  Future<void> _finish(ThreeDRenderState state) async {
    _poll?.cancel();
    _poll = null;
    if (state.failed || (state.output == null && state.exitCode != 0)) {
      setState(() {
        _busy = false;
        _error = state.lastLine.isNotEmpty
            ? '${state.detail}: ${state.lastLine}'
            : state.detail;
      });
      return;
    }
    final output = state.output;
    if (output == null || output.isEmpty) {
      setState(() {
        _busy = false;
        _error = 'The render finished without naming an output file.';
      });
      return;
    }
    try {
      await widget.onImportOutput(output);
      if (!mounted) return;
      setState(() {
        _busy = false;
        _done = 'Rendered and added to the timeline.';
      });
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = 'The render finished but could not be imported: $error';
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = _state;
    return ColoredBox(
      color: OrColors.backgroundRaised,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const EditorPanelHeader(title: '3D scene'),
          const Divider(height: 1),
          Expanded(
            child: SingleChildScrollView(
              key: const ValueKey('three-d-scroll'),
              padding: const EdgeInsets.all(OrSpacing.x2),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(
                    'Create a Three.js scene here or render a glTF/GLB model '
                    'through the host companion. The result is an ordinary '
                    'video clip, so preview and export use it like any other.',
                    style: TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: OrType.metadataCompactSize,
                      height: 1.4,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x2),
                  SegmentedButton<bool>(
                    key: const ValueKey('three-d-mode'),
                    segments: const [
                      ButtonSegment(value: false, label: Text('Build scene')),
                      ButtonSegment(value: true, label: Text('Model file')),
                    ],
                    selected: {_useModel},
                    onSelectionChanged: _busy
                        ? null
                        : (values) => setState(() => _useModel = values.first),
                  ),
                  const SizedBox(height: OrSpacing.x2),
                  if (_useModel) ...[
                    TextField(
                      key: const ValueKey('three-d-model-path'),
                      controller: _model,
                      enabled: !_busy,
                      decoration: const InputDecoration(
                        labelText: 'glTF or GLB file on the host',
                        isDense: true,
                      ),
                    ),
                    const SizedBox(height: OrSpacing.x1),
                    Align(
                      alignment: Alignment.centerLeft,
                      child: OutlinedButton(
                        key: const ValueKey('three-d-pick-model'),
                        onPressed: _busy ? null : _pickModel,
                        child: const Text('Choose model…'),
                      ),
                    ),
                  ] else ...[
                    DropdownButtonFormField<String>(
                      key: const ValueKey('three-d-shape'),
                      initialValue: _shape,
                      isExpanded: true,
                      decoration: const InputDecoration(
                        labelText: 'Shape',
                        isDense: true,
                      ),
                      items: [
                        for (final shape in _shapes)
                          DropdownMenuItem(
                            value: shape,
                            child: Text(
                              shape[0].toUpperCase() + shape.substring(1),
                            ),
                          ),
                      ],
                      onChanged: _busy
                          ? null
                          : (value) {
                              if (value != null) setState(() => _shape = value);
                            },
                    ),
                    const SizedBox(height: OrSpacing.x2),
                    DropdownButtonFormField<String>(
                      key: const ValueKey('three-d-motion'),
                      initialValue: _motion,
                      isExpanded: true,
                      decoration: const InputDecoration(
                        labelText: 'Animation',
                        isDense: true,
                      ),
                      items: [
                        for (final entry in _motions.entries)
                          DropdownMenuItem(
                            value: entry.key,
                            child: Text(entry.value),
                          ),
                      ],
                      onChanged: _busy
                          ? null
                          : (value) {
                              if (value != null) {
                                setState(() => _motion = value);
                              }
                            },
                    ),
                    const SizedBox(height: OrSpacing.x2),
                    Text(
                      'Colour',
                      style: TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                    const SizedBox(height: OrSpacing.x1),
                    Wrap(
                      spacing: OrSpacing.x1,
                      runSpacing: OrSpacing.x1,
                      children: [
                        for (final option in _colors)
                          ChoiceChip(
                            key: ValueKey(
                              'three-d-color-${option.$1.toLowerCase()}',
                            ),
                            label: Text(option.$1),
                            selected: _color == option.$2,
                            onSelected: _busy
                                ? null
                                : (_) => setState(() => _color = option.$2),
                          ),
                      ],
                    ),
                  ],
                  const SizedBox(height: OrSpacing.x3),
                  FilledButton(
                    key: const ValueKey('three-d-render'),
                    onPressed: _busy ? null : _render,
                    child: Text(
                      _busy ? 'Rendering…' : 'Render and add to timeline',
                    ),
                  ),
                  if (_busy) ...[
                    const SizedBox(height: OrSpacing.x2),
                    const LinearProgressIndicator(),
                  ],
                  if (state != null) ...[
                    const SizedBox(height: OrSpacing.x2),
                    Text(
                      state.detail.isEmpty
                          ? (state.running
                                ? 'Rendering the scene…'
                                : 'Render finished.')
                          : state.detail,
                      key: const ValueKey('three-d-status'),
                      style: TextStyle(
                        color: OrColors.textSecondary,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                    if (state.lastLine.isNotEmpty)
                      Text(
                        state.lastLine,
                        maxLines: 3,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          fontFamily: 'monospace',
                          fontSize: OrType.tinySize,
                          color: OrColors.textMuted,
                        ),
                      ),
                    if (state.input != null)
                      Text(
                        'Source: ${state.input}',
                        style: const TextStyle(
                          fontSize: OrType.tinySize,
                          color: OrColors.textMuted,
                        ),
                      ),
                  ],
                  if (_done != null) ...[
                    const SizedBox(height: OrSpacing.x2),
                    Text(
                      _done!,
                      key: const ValueKey('three-d-done'),
                      style: const TextStyle(
                        color: OrColors.success,
                        fontSize: OrType.metadataCompactSize,
                      ),
                    ),
                  ],
                  if (_error != null) ...[
                    const SizedBox(height: OrSpacing.x2),
                    OrBadge('Failed', color: OrColors.danger),
                    const SizedBox(height: OrSpacing.x1),
                    Text(
                      _error!,
                      key: const ValueKey('three-d-error'),
                      style: TextStyle(
                        color: OrColors.danger,
                        fontSize: OrType.tinySize,
                        height: 1.35,
                      ),
                    ),
                  ],
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}
