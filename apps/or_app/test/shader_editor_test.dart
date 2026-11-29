import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/shader_editor_dialog.dart';

/// The shader editor offers a source that draws something, and saves what was typed.
///
/// A dialog that opened on an empty multi-line field would be a dialog a person has to
/// leave to learn what the renderer accepts, so the starting source is part of the
/// contract; and a Save that dropped the body would store the name and lose the shader.
void main() {
  Widget host(Widget child) => MaterialApp(home: Scaffold(body: child));

  testWidgets('a new shader starts from a source that draws something', (
    tester,
  ) async {
    ShaderEditorSave? saved;
    await tester.pumpWidget(
      host(
        Builder(
          builder: (context) => TextButton(
            onPressed: () async {
              saved = await showDialog<ShaderEditorDecision>(
                context: context,
                builder: (context) => const ShaderEditorDialog(),
              ) as ShaderEditorSave?;
            },
            child: const Text('open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();

    final sourceField = find.byKey(const ValueKey('shader-editor-source'));
    expect(sourceField, findsOneWidget);
    final field = tester.widget<TextField>(sourceField);
    expect(field.controller!.text, ShaderEditorDialog.startingSource);
    expect(
      field.controller!.text,
      contains('fn fs_main'),
      reason:
          'the starting source must define the entry point the renderer calls',
    );

    await tester.enterText(
      find.byKey(const ValueKey('shader-editor-name')),
      '  Warm fade  ',
    );
    await tester.enterText(
      sourceField,
      '@fragment\nfn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }',
    );
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('shader-editor-save')));
    await tester.pumpAndSettle();

    expect(saved, isNotNull);
    expect(
      saved!.id,
      '',
      reason: 'a new shader has no id until the host mints one',
    );
    expect(saved!.name, 'Warm fade', reason: 'the name is trimmed');
    expect(saved!.source, contains('fs_main'));
  });

  testWidgets('a shader with no name cannot be saved', (tester) async {
    await tester.pumpWidget(host(const ShaderEditorDialog()));
    final save = tester.widget<FilledButton>(
      find.byKey(const ValueKey('shader-editor-save')),
    );
    expect(
      save.onPressed,
      isNull,
      reason: 'a project cannot hold a shader it cannot show in a picker',
    );

    await tester.enterText(
      find.byKey(const ValueKey('shader-editor-name')),
      'Fade',
    );
    await tester.pump();
    final enabled = tester.widget<FilledButton>(
      find.byKey(const ValueKey('shader-editor-save')),
    );
    expect(enabled.onPressed, isNotNull);
  });

  testWidgets('a held shader can be removed from the editor', (tester) async {
    ShaderEditorDecision? decision;
    await tester.pumpWidget(
      host(
        Builder(
          builder: (context) => TextButton(
            onPressed: () async {
              decision = await showDialog<ShaderEditorDecision>(
                context: context,
                builder: (context) => const ShaderEditorDialog(
                  id: 'shader-1',
                  name: 'Warm fade',
                  source: 'x',
                  canRemove: true,
                ),
              );
            },
            child: const Text('open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('shader-editor-remove')));
    await tester.pumpAndSettle();

    expect(decision, isA<ShaderEditorRemove>());
    expect((decision! as ShaderEditorRemove).id, 'shader-1');
  });
}
