import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/assistant/assistant_controller.dart';
import 'package:or_app/assistant/assistant_panel.dart';
import 'package:or_app/design/or_theme.dart';

/// The Assistant panel at the largest text setting the platforms offer.
///
/// Three of its own shapes were sized at 200 % and failed at 300 % on a
/// 320x440 window, all measured 2026-12-08:
///
/// * the settings dialog's row drew `Get a harness` and `Detect paths` 162 px
///   past the dialog's edge;
/// * the panel's own header column overflowed by 89 px;
/// * a six-line composer measured 291 px inside a 440 px panel, so the
///   transcript was given nothing.
void main() {
  Future<List<String>> overflowsOf(WidgetTester tester, Widget child) async {
    final overflows = <String>[];
    final previous = FlutterError.onError;
    FlutterError.onError = (details) {
      final text = details.exceptionAsString();
      if (text.contains('overflowed by')) {
        overflows.add(
          '${text.split('\n').first} @ ${RegExp(r'file:///[^\s]+').firstMatch(details.toString())?.group(0)}',
        );
      }
    };
    tester.view.physicalSize = const Size(320, 440);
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

  testWidgets('the panel keeps room for the conversation at 300 % text', (
    tester,
  ) async {
    final controller = AssistantController();
    addTearDown(controller.dispose);
    final overflows = await overflowsOf(
      tester,
      AssistantPanel(controller: controller),
    );
    expect(overflows, isEmpty);
    // The property is not "it fits" but "the transcript still has room": a
    // composer that grew to the whole panel would fit and be useless.
    final composer = tester.getSize(
      find.byKey(const ValueKey('assistant-composer')),
    );
    final panel = tester.getSize(find.byKey(const ValueKey('assistant-panel')));
    expect(
      composer.height,
      lessThan(panel.height / 2),
      reason: 'the composer took more than half the panel at 300 % text',
    );
  });
}
