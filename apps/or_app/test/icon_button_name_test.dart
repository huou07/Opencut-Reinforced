import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// Every icon-only control has to say what it does.
///
/// An `IconButton` draws a glyph and nothing else: with no `tooltip` and no
/// `Semantics` wrapper its accessibility node has an EMPTY label and an empty
/// tooltip, so a screen reader announces a button and no name. Measured with a
/// probe that mounted the two shapes side by side — the named one reported
/// `tooltip=[Clear the search]` and the bare one `tooltip=[]`, both with
/// `label=[]`, which is why the tooltip is the thing this lane looks for.
///
/// The sweep that found this read every `IconButton` in `apps/or_app/lib` (100
/// of them) and found exactly one without a name, in the effect browser's search
/// field. A lane rather than a one-line fix because the count is 100, and the
/// next field to grow a clear button is written by copying the last one.
///
/// The window is the constructor's OWN argument list, brace-matched from the
/// `IconButton(` on its line. The first version looked 16 lines either side and
/// PASSED against its own mutant: the neighbouring control's `tooltip:` was
/// inside the window, so removing this button's name changed nothing the lane
/// could see.
///
/// The second class is the same defect without an `IconButton`: an `InkWell` or
/// `InkResponse` whose whole child is a glyph, with an `onTap` and no name. The
/// sweep of `apps/or_app/lib` found six — a message's dismiss cross, two motion
/// checkboxes, a layer-outline swatch, the saved-transition eye and a replay
/// button. Measured the same way: a bare `InkResponse(child: Icon(…))` reports
/// `label=[]` and `tooltip=[]`, and the same control under
/// `Semantics(label: …)` reports the label.
///
/// A drag handle is NOT this class and is deliberately out of scope: the two
/// viewer overlays draw `GestureDetector`s whose `onPanStart`/`onUpdate`/`onEnd`
/// are the whole control, with no `onTap`, so a label there would announce a
/// control nobody can operate from a screen reader.
void main() {
  test('every icon-only control carries a name', () {
    final offenders = <String>[];
    for (final file in _dartFiles()) {
      final source = file.readAsStringSync();
      var search = 0;
      while (true) {
        final index = source.indexOf('IconButton(', search);
        if (index < 0) break;
        search = index + 1;
        final lineStart = source.lastIndexOf('\n', index) + 1;
        final before = source.substring(lineStart, index);
        // A comment is not a control, and neither is a longer identifier that
        // merely ends in this one: `const _IconButton({` and `myIconButton(`
        // both match the literal `IconButton(`, and the first of those is a
        // wrapper's own declaration rather than a control.
        if (before.contains('//')) continue;
        if (index > 0 && _isWordCharacter(source[index - 1])) continue;
        final open = index + 'IconButton('.length - 1;
        final arguments = _balanced(source, open);
        if (arguments.contains('tooltip:')) continue;
        // Most of these are named from OUTSIDE: `Tooltip(message: …, child:
        // IconButton(…))`, which is the shape `app_top_bar.dart` uses so the
        // tooltip can also carry a shortcut. Reading only the constructor would
        // call eight named controls nameless.
        if (_namedByWrapper(source, index)) continue;
        final line = _lineOf(source, index);
        offenders.add('${file.path}:$line');
      }
    }
    expect(
      offenders,
      isEmpty,
      reason:
          'an icon-only control with no tooltip announces no name: '
          '${offenders.join(', ')}',
    );
  });

  test('the scan still finds the controls it is about', () {
    // A scan that stopped matching would pass for ever; the app has ~100 of
    // these, so a floor well under the real count catches a reader that broke.
    var buttons = 0;
    for (final file in _dartFiles()) {
      final source = file.readAsStringSync();
      var search = 0;
      while (true) {
        final index = source.indexOf('IconButton(', search);
        if (index < 0) break;
        search = index + 1;
        final lineStart = source.lastIndexOf('\n', index) + 1;
        if (source.substring(lineStart, index).contains('//')) continue;
        if (index > 0 && _isWordCharacter(source[index - 1])) continue;
        buttons += 1;
      }
    }
    expect(
      buttons,
      greaterThan(80),
      reason: 'the icon buttons are still found',
    );
    // And the reader must survive the shapes in this file.
    expect(
      _balanced('IconButton(key: const ValueKey("a"), onPressed: () {})', 10),
      contains('ValueKey'),
    );
  });

  test('every glyph-only tap target carries a name', () {
    final offenders = <String>[];
    var controls = 0;
    for (final file in _dartFiles()) {
      final source = file.readAsStringSync();
      for (final opener in const ['InkWell(', 'InkResponse(']) {
        var search = 0;
        while (true) {
          final index = source.indexOf(opener, search);
          if (index < 0) break;
          search = index + 1;
          final lineStart = source.lastIndexOf('\n', index) + 1;
          if (source.substring(lineStart, index).contains('//')) continue;
          if (index > 0 && _isWordCharacter(source[index - 1])) continue;
          final open = index + opener.length - 1;
          final arguments = _balanced(source, open);
          // A widget with words in it announces those words; only a control whose
          // whole child is a glyph has nothing to say.
          if (!arguments.contains('Icon(')) continue;
          if (arguments.contains('Text(')) continue;
          if (!arguments.contains('onTap:')) continue;
          if (arguments.contains('tooltip:')) continue;
          controls += 1;
          if (_namedEnclosure(source, index)) continue;
          offenders.add('${file.path}:${_lineOf(source, index)}');
        }
      }
    }
    expect(
      controls,
      greaterThan(5),
      reason: 'the glyph-only controls are still found',
    );
    expect(
      offenders,
      isEmpty,
      reason:
          'a tap target that draws only a glyph announces no name: '
          '${offenders.join(', ')}',
    );
  });
}

/// Whether [index] sits inside a `Tooltip(message: …)` or `Semantics(label: …)`.
///
/// Unlike [_namedByWrapper] this looks for the ENCLOSING widget rather than the
/// immediate `child:` chain, because the controls in this class are nested
/// several layers down (`Semantics(label: …, child: InkWell(… child: Icon(…)))`)
/// and reading only the two words before the constructor would call them bare.
bool _namedEnclosure(String source, int index) {
  for (final wrapper in const ['Tooltip(', 'Semantics(']) {
    var search = 0;
    while (true) {
      final open = source.indexOf(wrapper, search);
      if (open < 0) break;
      search = open + 1;
      if (open > index) break;
      final arguments = _balanced(source, open + wrapper.length - 1);
      if (open + arguments.length < index) continue;
      if (arguments.contains(wrapper == 'Tooltip(' ? 'message:' : 'label:')) {
        return true;
      }
    }
  }
  return false;
}

bool _isWordCharacter(String character) =>
    RegExp(r'[A-Za-z0-9_]').hasMatch(character);

/// Whether the control at [index] is the `child:` of a `Tooltip` with a message.
bool _namedByWrapper(String source, int index) {
  var cursor = index;
  // Step back over `child:`, `const` and whitespace, which is all that may sit
  // between the wrapper and the control it names.
  while (true) {
    final before = source.substring(0, cursor).trimRight();
    if (before.endsWith('child:')) {
      cursor = before.length - 'child:'.length;
      continue;
    }
    if (before.endsWith('const')) {
      cursor = before.length - 'const'.length;
      continue;
    }
    break;
  }
  final before = source.substring(0, cursor).trimRight();
  final open = before.lastIndexOf('Tooltip(');
  if (open < 0) return false;
  // The wrapper's own arguments must not be re-read from a Tooltip further up
  // the tree: `_balanced` stops at its closing paren, so a `Tooltip` that closed
  // before this control cannot have produced the text we just walked past.
  return _balanced(before, open + 'Tooltip'.length).contains('message:');
}

/// The text between the `(` at [open] and its matching `)`.
String _balanced(String source, int open) {
  var depth = 0;
  for (var index = open; index < source.length; index += 1) {
    final character = source[index];
    if (character == '(') depth += 1;
    if (character == ')') {
      depth -= 1;
      if (depth == 0) return source.substring(open, index + 1);
    }
  }
  return source.substring(open);
}

int _lineOf(String source, int offset) {
  var line = 1;
  for (var index = 0; index < offset && index < source.length; index += 1) {
    if (source[index] == '\n') line += 1;
  }
  return line;
}

Iterable<File> _dartFiles() sync* {
  for (final entity in Directory('lib').listSync(recursive: true)) {
    if (entity is File && entity.path.endsWith('.dart')) yield entity;
  }
}
