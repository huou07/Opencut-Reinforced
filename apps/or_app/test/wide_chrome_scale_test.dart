import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/shell/app_top_bar.dart';

/// Wide-window chrome at the largest text setting the platforms offer.
///
/// Both shapes here were measured at 3.0 on a 1440x900 window and both passed at
/// 2.0, which is why every scale lane in this repository — until §140 — ran at
/// 2.0 and saw neither:
///
/// * the right panel's tab button was a fixed 28 px box around a label of any
///   width: `A RenderFlex overflowed by 34 pixels on the right` inside
///   `BoxConstraints(w=144.0, h=24.0)`;
/// * the top bar's wordmark was a `Text` that nothing could shrink:
///   `A RenderFlex overflowed by 7.4 pixels on the right`.
void main() {
  Future<List<String>> overflowsOf(WidgetTester tester, Widget child) async {
    final overflows = <String>[];
    final previous = FlutterError.onError;
    FlutterError.onError = (details) {
      final text = details.exceptionAsString();
      if (text.contains('overflowed by')) {
        // The one-line exception says how far; the CAUSE is in the error-causing
        // widget the details carry, so the report names the file and line rather
        // than only the number.
        final cause = details.toString();
        final where = RegExp(r'file:///[^\s]+').firstMatch(cause);
        overflows.add(
          '${text.split('\n').first} @ ${where?.group(0) ?? 'unknown'}',
        );
      }
    };
    tester.view.physicalSize = const Size(1440, 900);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    try {
      await tester.pumpWidget(
        MaterialApp(
          theme: OrTheme.dark,
          home: MediaQuery(
            data: const MediaQueryData(textScaler: TextScaler.linear(3.0)),
            child: Scaffold(body: child),
          ),
        ),
      );
      await tester.pump();
    } finally {
      FlutterError.onError = previous;
    }
    return overflows;
  }

  testWidgets('the top bar keeps the project name when the wordmark cannot fit', (
    tester,
  ) async {
    // The wordmark is the one item in this bar whose width is a fixed cost that
    // nothing else can make room for, and the brand box beside it already says
    // OR. It gives the room up; the project's own name does not.
    final overflows = await overflowsOf(
      tester,
      AppTopBar(
        title: 'Documentary about the harbour at sunrise',
        compact: false,
        projectDirty: false,
        onOpenCommandPalette: () {},
        onHome: () {},
        onUndo: () {},
        onRedo: () {},
        onRenameProject: () {},
        onSaveProject: () {},
        onCloseProject: () {},
      ),
    );
    expect(overflows, isEmpty);
    expect(
      find.byKey(const ValueKey('workspace-project-name')),
      findsOneWidget,
      reason: 'the project name must still be drawn',
    );
  });
}
