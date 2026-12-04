import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';

/// What a person decided in the shader editor.
///
/// Three shapes rather than one with nullable fields, because "save this shader",
/// "save it under a new name" and "remove it" are different decisions and a dialog that
/// answered a union would leave the caller deciding which it meant.
sealed class ShaderEditorDecision {
  const ShaderEditorDecision();
}

/// Writes a new shader, or replaces the one being edited.
class ShaderEditorSave extends ShaderEditorDecision {
  const ShaderEditorSave({
    required this.id,
    required this.name,
    required this.source,
  });

  /// Empty for a new shader, which the host mints an id for.
  final String id;
  final String name;
  final String source;
}

/// Removes the shader being edited.
class ShaderEditorRemove extends ShaderEditorDecision {
  const ShaderEditorRemove({required this.id});

  final String id;
}

/// Edits one shader: its name and the WGSL a layer will draw.
///
/// The source is the whole document, so it is a multi-line field with a monospace face
/// rather than a single line: a shader a person cannot read is a shader they cannot fix.
/// The dialog does NOT judge the WGSL — the renderer owns that contract, and a source
/// that does not compile is reported where it is drawn, with the compiler's own words.
class ShaderEditorDialog extends StatefulWidget {
  const ShaderEditorDialog({
    super.key,
    this.id = '',
    this.name = '',
    this.source = '',
    this.canRemove = false,
  });

  final String id;
  final String name;
  final String source;

  /// Whether the shader being edited is held by the project, and therefore removable.
  final bool canRemove;

  /// The smallest source that draws anything, offered to a person who is writing one
  /// from nothing: an empty field gives no clue what the renderer will accept.
  static const startingSource = '''
@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 1.0, 1.0, 1.0);
}
''';

  @override
  State<ShaderEditorDialog> createState() => _ShaderEditorDialogState();
}

class _ShaderEditorDialogState extends State<ShaderEditorDialog> {
  late final TextEditingController _name = TextEditingController(
    text: widget.name,
  );
  late final TextEditingController _source = TextEditingController(
    text: widget.source.isEmpty
        ? ShaderEditorDialog.startingSource
        : widget.source,
  );

  @override
  void dispose() {
    _name.dispose();
    _source.dispose();
    super.dispose();
  }

  bool get _complete =>
      _name.text.trim().isNotEmpty && _source.text.trim().isNotEmpty;

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: Text(widget.id.isEmpty ? 'New shader' : 'Edit shader'),
      content: SizedBox(
        width: OrDialogSizes.width(context, 560),
        child: SingleChildScrollView(
          key: const ValueKey('shader-editor'),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              const Text(
                'WGSL the renderer draws over a layer. A shader reads the picture at '
                '@binding(0) and may take one uniform block at @binding(1); it must '
                'define fs_main. A source that will not compile is reported where the '
                'layer is drawn, not here.',
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.metadataSize,
                ),
              ),
              const SizedBox(height: OrSpacing.x3),
              TextField(
                key: const ValueKey('shader-editor-name'),
                controller: _name,
                onChanged: (_) => setState(() {}),
                decoration: const InputDecoration(labelText: 'Name'),
              ),
              const SizedBox(height: OrSpacing.x2),
              TextField(
                key: const ValueKey('shader-editor-source'),
                controller: _source,
                minLines: 12,
                maxLines: 24,
                style: const TextStyle(
                  fontFamily: 'monospace',
                  fontSize: OrType.tinySize,
                ),
                onChanged: (_) => setState(() {}),
                decoration: const InputDecoration(labelText: 'Source (WGSL)'),
              ),
            ],
          ),
        ),
      ),
      actions: [
        if (widget.canRemove)
          TextButton(
            key: const ValueKey('shader-editor-remove'),
            onPressed: () =>
                Navigator.of(context).pop(ShaderEditorRemove(id: widget.id)),
            child: const Text('Remove'),
          ),
        TextButton(
          key: const ValueKey('shader-editor-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('shader-editor-save'),
          onPressed: _complete
              ? () => Navigator.of(context).pop(
                  ShaderEditorSave(
                    id: widget.id,
                    name: _name.text.trim(),
                    source: _source.text,
                  ),
                )
              : null,
          child: const Text('Save'),
        ),
      ],
    );
  }
}
