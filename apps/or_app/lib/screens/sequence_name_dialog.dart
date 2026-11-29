import 'package:flutter/material.dart';

/// Asks for the name a new sequence will carry.
///
/// Its own widget rather than a closure inside the picker so the rule it enforces can
/// be tested on its own: a name is what tells two sequences apart in a list, and an
/// empty one is refused here rather than by a round trip that would report the same
/// thing in the engine's words.
///
/// The answer is the TRIMMED name, or null when the person backed out. Spaces are
/// trimmed because the engine trims too, and a dialog that accepted "  " would send a
/// name the engine then refuses.
class SequenceNameDialog extends StatefulWidget {
  const SequenceNameDialog({super.key});

  @override
  State<SequenceNameDialog> createState() => _SequenceNameDialogState();
}

class _SequenceNameDialogState extends State<SequenceNameDialog> {
  final TextEditingController _controller = TextEditingController();

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _submit() {
    final name = _controller.text.trim();
    if (name.isEmpty) return;
    Navigator.of(context).pop(name);
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('New sequence'),
      content: TextField(
        key: const ValueKey('sequence-name-field'),
        controller: _controller,
        autofocus: true,
        decoration: const InputDecoration(
          labelText: 'Name',
          hintText: 'e.g. Title shot',
        ),
        onChanged: (_) => setState(() {}),
        onSubmitted: (_) => _submit(),
      ),
      actions: [
        TextButton(
          key: const ValueKey('sequence-name-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('sequence-name-create'),
          // Disabled rather than silent, for the same reason every other control in
          // this product is: a button that does nothing when pressed teaches people
          // the feature is broken.
          onPressed: _controller.text.trim().isEmpty ? null : _submit,
          child: const Text('Create'),
        ),
      ],
    );
  }
}
