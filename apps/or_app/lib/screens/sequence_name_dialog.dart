import 'package:flutter/material.dart';

/// Asks for the name a sequence will carry.
///
/// Its own widget rather than a closure inside the picker so the rule it enforces can
/// be tested on its own: a name is what tells two sequences apart in a list, and an
/// empty one is refused here rather than by a round trip that would report the same
/// thing in the engine's words.
///
/// The answer is the TRIMMED name, or null when the person backed out. Spaces are
/// trimmed because the engine trims too, and a dialog that accepted "  " would send a
/// name the engine then refuses.
///
/// Created and RENAMED by the same dialog, because it is the same question: a rename
/// asks what a name should be, and the only difference is whether there was an answer
/// already. Two dialogs would be two rules about what a name may be, and the second
/// would be the one nobody tested.
class SequenceNameDialog extends StatefulWidget {
  const SequenceNameDialog({super.key, this.initialName});

  /// What the sequence is called now, when this is a rename.
  ///
  /// A `rename` rather than an `isRename` flag: the field's starting text IS the whole
  /// difference, and a boolean beside it could disagree with it.
  final String? initialName;

  @override
  State<SequenceNameDialog> createState() => _SequenceNameDialogState();
}

class _SequenceNameDialogState extends State<SequenceNameDialog> {
  late final TextEditingController _controller = TextEditingController(
    text: widget.initialName,
  );

  /// Selects the whole name on open, so a person renaming something can replace it by
  /// typing and keep it by pressing enter — the two things a rename is usually for.
  @override
  void initState() {
    super.initState();
    if ((widget.initialName ?? '').isNotEmpty) {
      _controller.selection = TextSelection(
        baseOffset: 0,
        extentOffset: _controller.text.length,
      );
    }
  }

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
      // Scrollable because the rename form is the taller of the two: measured
      // 2026-12-07 at 320x440 with a 200 % text setting, `Rename sequence`
      // needed 24 px more than the screen had. A name field that cannot be
      // reached on the phone the sequence was made on is not a form.
      scrollable: true,
      title: Text(
        widget.initialName == null ? 'New sequence' : 'Rename sequence',
      ),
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
          child: Text(widget.initialName == null ? 'Create' : 'Rename'),
        ),
      ],
    );
  }
}
