import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/support/composer_text_controller.dart';

void main() {
  test('clearSubmitted empties the field including any composing range', () {
    final controller = ComposerTextEditingController();
    addTearDown(controller.dispose);
    controller.value = const TextEditingValue(
      text: 'xin chào bạn',
      selection: TextSelection.collapsed(offset: 12),
      composing: TextRange(start: 4, end: 12),
    );

    controller.clearSubmitted('xin chào bạn');

    expect(controller.text, isEmpty);
    expect(controller.value, TextEditingValue.empty);
    expect(controller.value.composing, TextRange.empty);
  });

  test('an IME echo of the sent text cannot come back into the field', () {
    final controller = ComposerTextEditingController();
    addTearDown(controller.dispose);
    controller.value = const TextEditingValue(
      text: 'xin chào',
      selection: TextSelection.collapsed(offset: 8),
    );
    controller.clearSubmitted('xin chào');

    // Gboard/Telex commits the sentence a frame later: the engine reports the
    // old text back through updateEditingValue.
    controller.value = const TextEditingValue(
      text: 'xin chào',
      selection: TextSelection.collapsed(offset: 8),
      composing: TextRange(start: 0, end: 8),
    );
    expect(controller.text, isEmpty);
    expect(controller.isDroppingEcho, isTrue);

    // A partially re-composed prefix of the sent sentence is also an echo.
    controller.value = const TextEditingValue(
      text: 'xin chà',
      selection: TextSelection.collapsed(offset: 7),
      composing: TextRange(start: 0, end: 7),
    );
    expect(controller.text, isEmpty);

    // The value still changed internally enough for EditableText to push the
    // cleared state to the DOM textarea again (two "empty" spellings).
    final seen = <TextEditingValue>[];
    controller.addListener(() => seen.add(controller.value));
    controller.value = const TextEditingValue(
      text: 'xin chào',
      selection: TextSelection.collapsed(offset: 8),
    );
    expect(seen, isNotEmpty);
    expect(seen.every((value) => value.text.isEmpty), isTrue);
  });

  test('text the person types after sending is accepted', () {
    final controller = ComposerTextEditingController();
    addTearDown(controller.dispose);
    controller.value = const TextEditingValue(
      text: 'xin chào',
      selection: TextSelection.collapsed(offset: 8),
    );
    controller.clearSubmitted('xin chào');

    controller.value = const TextEditingValue(
      text: 'tiếp theo',
      selection: TextSelection.collapsed(offset: 8),
    );
    expect(controller.text, 'tiếp theo');
    expect(controller.isDroppingEcho, isFalse);
  });

  test('the echo guard expires after its window', () async {
    final controller = ComposerTextEditingController();
    addTearDown(controller.dispose);
    controller.value = const TextEditingValue(text: 'hello');
    controller.clearSubmitted(
      'hello',
      window: const Duration(milliseconds: 30),
    );
    controller.value = const TextEditingValue(text: 'hello');
    expect(controller.text, isEmpty);
    await Future<void>.delayed(const Duration(milliseconds: 60));
    expect(controller.isDroppingEcho, isFalse);
    controller.value = const TextEditingValue(text: 'hello');
    expect(controller.text, 'hello');
  });

  test('a refused send restores the text for the person to retry', () {
    final controller = ComposerTextEditingController();
    addTearDown(controller.dispose);
    controller.value = const TextEditingValue(text: 'soạn tiếp');
    controller.clearSubmitted('soạn tiếp');
    expect(controller.text, isEmpty);

    controller.restoreRefused('soạn tiếp');
    expect(controller.text, 'soạn tiếp');
    expect(
      controller.selection,
      const TextSelection.collapsed(offset: 'soạn tiếp'.length),
    );
    expect(controller.isDroppingEcho, isFalse);
  });

  test('endEchoGuard lets the next session type freely', () {
    final controller = ComposerTextEditingController();
    addTearDown(controller.dispose);
    controller.clearSubmitted('hello');
    expect(controller.isDroppingEcho, isTrue);
    controller.endEchoGuard();
    expect(controller.isDroppingEcho, isFalse);
    controller.value = const TextEditingValue(text: 'hello');
    expect(controller.text, 'hello');
  });
}
