import 'dart:async';

import 'package:flutter/widgets.dart';

/// The text controller behind the Assistant chat composer.
///
/// Its one job beyond a plain [TextEditingController] is to stop a *late echo*:
/// on Android/Chrome with Gboard (and Vietnamese Telex/VNI IMEs) the browser
/// textarea and the IME composition keep the sentence that was just submitted.
/// Clearing the controller and sending the prompt races that DOM state: the
/// IME commits its composition a frame later, the engine reports the old text
/// back through `TextInputClient.updateEditingValue`, and a copy of the sent
/// prompt reappears in the empty input.
///
/// [clearSubmitted] arms a short window that swallows any incoming value that
/// looks like that echo (the sent text itself, or a prefix of it while the IME
/// re-composes) and re-asserts the empty editing state so the DOM textarea is
/// cleared too ([TextEditingValue] toggles its selection offset between two
/// "empty" spellings, which makes `EditableText` push `setEditingState('')`
/// again without ever exposing the echo to listeners).
///
/// A genuinely different text — the person starting to type the next prompt —
/// ends the window immediately and is accepted as normal.
class ComposerTextEditingController extends TextEditingController {
  ComposerTextEditingController({super.text});

  bool _echoGuard = false;
  String _submitted = '';
  Timer? _echoWindow;
  bool _reassertEmptyToggle = false;

  /// Whether the controller is currently dropping echo values (true between
  /// [clearSubmitted] and the window ending or new text arriving).
  bool get isDroppingEcho => _echoGuard;

  /// Clears the composer after [submitted] was accepted for sending and arms
  /// the echo guard for [window].
  ///
  /// The value becomes exactly [TextEditingValue.empty] (no composing range,
  /// no selection), so the field is visibly and programmatically blank at
  /// once.
  void clearSubmitted(
    String submitted, {
    Duration window = const Duration(milliseconds: 900),
  }) {
    final trimmed = submitted.trim();
    _submitted = trimmed;
    _echoGuard = trimmed.isNotEmpty;
    _echoWindow?.cancel();
    if (_echoGuard) {
      _echoWindow = Timer(window, () {
        _echoWindow = null;
        _echoGuard = false;
        _submitted = '';
      });
    }
    super.value = TextEditingValue.empty;
  }

  /// Puts [text] back after the send was refused before anything left the
  /// device, so the person does not lose what they typed.
  void restoreRefused(String text) {
    _echoWindow?.cancel();
    _echoWindow = null;
    _echoGuard = false;
    _submitted = '';
    value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
  }

  /// Disarms the echo guard (call when the field closes or the session
  /// changes so the next session is not affected).
  void endEchoGuard() {
    _echoWindow?.cancel();
    _echoWindow = null;
    _echoGuard = false;
    _submitted = '';
  }

  @override
  set value(TextEditingValue newValue) {
    if (_echoGuard && _looksLikeEcho(newValue.text)) {
      _reassertEmpty();
      return;
    }
    if (_echoGuard && newValue.text.trim().isNotEmpty) {
      // New text the person typed: the echo window is over.
      endEchoGuard();
    }
    super.value = newValue;
  }

  bool _looksLikeEcho(String text) {
    final candidate = text.trim();
    if (candidate.isEmpty) return true;
    final submitted = _submitted;
    if (submitted.isEmpty) return false;
    // The DOM still holds the sent sentence, or a partly re-composed prefix
    // of it (Gboard/Vietnamese IME commit the word from the front).
    return candidate == submitted || submitted.startsWith(candidate);
  }

  /// Re-asserts an empty value so `EditableText` pushes the cleared state to
  /// the DOM textarea again, without ever exposing non-empty text.
  void _reassertEmpty() {
    _reassertEmptyToggle = !_reassertEmptyToggle;
    super.value = _reassertEmptyToggle
        ? const TextEditingValue(selection: TextSelection.collapsed(offset: 0))
        : TextEditingValue.empty;
  }

  @override
  void dispose() {
    _echoWindow?.cancel();
    _echoWindow = null;
    super.dispose();
  }
}
