import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// The inspector rebuilds a clip's visual settings from the fields it SHOWS, so every
/// field it does not show has to be carried through by hand.
///
/// That is not a theory: `ProjectTimelineVisualSettings.copyWith` once dropped a mask, a
/// blend mode and a chroma key on a drag, and the copy lane exists because of it. A
/// shader's parameters are the same hazard in a different place — the panel has no
/// control for them, so nothing in the widget tree would ever remind its author to
/// forward them, and moving the strength slider would clear a shader's numbers.
///
/// This lane reads the source and holds the three statements together, because the
/// panel's settings value is built by hand and no type checks that it named every field.
void main() {
  final source = File('lib/screens/editor_inspector_panel.dart')
      .readAsStringSync();

  test('the panel carries a shader parameters through every rebuild', () {
    expect(
      source,
      contains('_shaderParametersMilli = settings.shaderParametersMilli;'),
      reason: 'the panel never reads the clip\'s parameters, so a rebuild would clear them',
    );
    expect(
      source,
      contains('shaderParametersMilli: _shaderParametersMilli,'),
      reason: 'the panel holds parameters it never writes back',
    );
  });

  test('choosing a different shader does not inherit the previous parameters', () {
    // The name change and the parameter reset have to be in one statement group: a
    // picker that set the name alone would hand the new shader the old numbers.
    final picker = source.indexOf("_shaderName = value ?? '';");
    expect(picker, greaterThan(0));
    final window = source.substring(picker, picker + 400);
    expect(
      window,
      contains('_shaderParametersMilli = const [];'),
      reason: 'a shader picked from the menu kept the previous shader\'s parameters',
    );
  });

  test('a shader the project lost takes its parameters with it', () {
    final gone = source.indexOf(
      'if (!_shaders.any((shader) => shader.name == _shaderName)) {',
    );
    expect(gone, greaterThan(0));
    final window = source.substring(gone, gone + 300);
    expect(
      window,
      contains('_shaderParametersMilli = const [];'),
      reason: 'a clip still asked for parameters of a shader that is gone',
    );
  });
}
