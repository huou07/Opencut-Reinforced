import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/editor_inspector_panel.dart';

ProjectReadModel _read() => ProjectReadModel(
  projectId: 'project-1',
  projectInstanceId: 'instance-1',
  revision: BigInt.one,
  name: 'Project',
  dirty: false,
  descriptorPath: '/tmp/project.orproj',
);

class _Session implements ProjectSessionHandle {}

class _Gateway implements ProjectGateway {
  @override
  Future<ProjectTimelineVisualSettings> getTimelineClipVisualSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async => ProjectTimelineVisualSettings.identity;

  @override
  Future<ProjectClipAnimation> getTimelineClipAnimation(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async => ProjectClipAnimation.empty;

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

/// The commit bar is pinned under the Inspector's scrollable list, so its height
/// is the list's loss. Its message line had no bound: at the largest text setting
/// the sentence alone grew the bar past the panel.
///
/// Measured 2026-12-08 through `scripts/ui_scenarios/cross-track-move.json` at
/// `text_scale: 3.0` — `A RenderFlex overflowed by 14 pixels on the bottom` from
/// `Column` in `apps/or_app/lib/screens/editor_inspector_panel.dart`, raised
/// mid-drag while a refusal was on screen.
void main() {
  testWidgets('the commit bar keeps its sentence inside the panel at 300 %', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 350);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final overflows = <String>[];
    final previous = FlutterError.onError;
    try {
      FlutterError.onError = (details) {
        if (details.exceptionAsString().contains('overflowed')) {
          overflows.add(
            '${details.exceptionAsString().split('\n').first} @ '
            '${RegExp(r'file:///[^\s]+').firstMatch(details.toString())?.group(0)}',
          );
        }
      };
      await tester.pumpWidget(
        MaterialApp(
          theme: OrTheme.dark,
          home: MediaQuery(
            data: const MediaQueryData(textScaler: TextScaler.linear(3.0)),
            child: Scaffold(
              body: EditorInspectorPanel(
                onClose: () {},
                isProjectWorkspace: true,
                project: _read(),
                gateway: _Gateway(),
                session: _Session(),
                clipId: 'clip-1',
                trackId: 'track-1',
                isVisualTrack: true,
                isAudioTrack: false,
                trackLocked: false,
                busy: false,
                onUpdate: (read, track, clip, settings) async => read,
                onUpdateAudio: (read, track, clip, settings) async => read,
              ),
            ),
          ),
        ),
      );
      await tester.pump();
      // The refusal is what makes the bar grow. A field the formatter accepts but
      // `_readSettings` cannot parse is the reachable refusal: the formatter lets
      // an empty string through (it is a partial entry), and Apply turns that into
      // the sentence this bar pins above its buttons.
      // The field is inside the panel's own scroll view, so it has to be brought
      // into view first — at 300 % the first row is the only one on screen.
      await tester.scrollUntilVisible(
        find.byKey(const ValueKey('inspector-visual-x')),
        120,
        scrollable: find.descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        ),
      );
      await tester.enterText(
        find.byKey(const ValueKey('inspector-visual-x')),
        '',
      );
      await tester.pump();
      await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 60));
    } finally {
      FlutterError.onError = previous;
    }
    expect(overflows, isEmpty);
    expect(
      find.byKey(const ValueKey('inspector-error')),
      findsOneWidget,
      reason: 'the message must still be shown — capped, not hidden',
    );
  });
}
