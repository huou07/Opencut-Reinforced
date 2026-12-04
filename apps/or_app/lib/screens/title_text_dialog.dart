import 'package:flutter/material.dart';

/// Asks for the words a title will carry.
///
/// The same rule the sequence-name dialog applies, for the same reason: an empty title is
/// refused here rather than by a round trip that would report the same thing in the
/// engine's words. The answer is the TRIMMED text, or null when the person backed out.
///
/// The title is placed with the engine's default formatting — the panel that would offer
/// a font, a size and a colour is the timeline, and a dialog that grew four more fields
/// would be a second inspector rather than a way to put something in a sequence.
class TitleTextDialog extends StatefulWidget {
  const TitleTextDialog({super.key, this.initial = ''});

  /// What the field starts with, so asking twice does not lose what was typed.
  final String initial;

  @override
  State<TitleTextDialog> createState() => _TitleTextDialogState();
}

class _TitleTextDialogState extends State<TitleTextDialog> {
  late final TextEditingController _controller = TextEditingController(
    text: widget.initial,
  );

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _submit() {
    final text = _controller.text.trim();
    if (text.isEmpty) return;
    Navigator.of(context).pop(text);
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('New title'),
      content: TextField(
        key: const ValueKey('title-text-field'),
        controller: _controller,
        autofocus: true,
        decoration: const InputDecoration(
          labelText: 'Text',
          hintText: 'e.g. Chapter one',
        ),
        onChanged: (_) => setState(() {}),
        onSubmitted: (_) => _submit(),
      ),
      actions: [
        TextButton(
          key: const ValueKey('title-text-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('title-text-add'),
          // Disabled rather than silent, as every other control in this product is.
          onPressed: _controller.text.trim().isEmpty ? null : _submit,
          child: const Text('Add'),
        ),
      ],
    );
  }
}
