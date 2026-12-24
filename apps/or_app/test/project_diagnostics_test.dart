import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_diagnostics.dart';
import 'package:or_app/screens/project_diagnostics_dialog.dart';

Map<String, Object?> _result() => {
  'query_id': 'project.validate',
  'schema_version': 1,
  'project_id': 'p',
  'project_instance_id': 'i',
  'project_revision': 7,
  'project_validate': {
    'ok': false,
    'errors': [
      {
        'level': 'error',
        'code': 'MISSING_MEDIA',
        'track_id': 'track-1',
        'clip_id': 'clip-1',
        'at': {'numerator': 3, 'denominator': 2},
        'message': 'clip clip-1 references a media item that is not in the project library',
      },
    ],
    'warnings': [
      {
        'level': 'warning',
        'code': 'CLIP_OUTSIDE_CANVAS',
        'message': 'clip clip-1 is placed outside the sequence canvas',
      },
    ],
    'info': [
      {'level': 'info', 'code': 'GAP', 'message': 'gap before clip clip-1'},
    ],
    'duration': {'numerator': 20, 'denominator': 1},
    'canvas_width': 1920,
    'canvas_height': 1080,
    'frame_rate': {'numerator': 30, 'denominator': 1},
    'missing_media': ['media-1'],
  },
};

void main() {
  test('project.validate JSON is parsed into the GUI diagnostic model', () {
    final diagnostics = ProjectDiagnostics.fromQueryResult(_result());
    expect(diagnostics.ok, isFalse);
    expect(diagnostics.errors, hasLength(1));
    expect(diagnostics.errors.single.code, 'MISSING_MEDIA');
    expect(diagnostics.errors.single.at, '3/2');
    expect(diagnostics.warnings.single.code, 'CLIP_OUTSIDE_CANVAS');
    expect(diagnostics.info.single.code, 'GAP');
    expect(diagnostics.missingMedia, ['media-1']);
    expect(diagnostics.duration, '20/1');
    expect(diagnostics.canvasWidth, 1920);
    expect(diagnostics.frameRate, '30/1');
  });

  testWidgets('diagnostics dialog lists errors, warnings and notes', (
    tester,
  ) async {
    final diagnostics = ProjectDiagnostics.fromQueryResult(_result());
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: ElevatedButton(
              onPressed: () => showProjectDiagnosticsDialog(
                context: context,
                diagnostics: diagnostics,
              ),
              child: const Text('check'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('check'));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('project-diagnostics-dialog')),
      findsOneWidget,
    );
    expect(find.text('Project needs attention'), findsOneWidget);
    expect(find.textContaining('MISSING_MEDIA'), findsOneWidget);
    expect(find.textContaining('CLIP_OUTSIDE_CANVAS'), findsOneWidget);
    expect(find.textContaining('gap before clip'), findsOneWidget);
    expect(find.textContaining('1.50 s'), findsOneWidget);
    expect(find.textContaining('1920×1080'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
