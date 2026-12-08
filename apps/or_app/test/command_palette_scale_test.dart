import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/shell/command_palette.dart';

/// The palette drew a row's trailing `Developer Preview` caption on the label's
/// own line. At the largest text setting the two cannot share a 208 px row.
///
/// Measured 2026-12-08 on a 320-wide window at `text_scale: 3.0`:
/// `A RenderFlex overflowed by 37 pixels on the right.` from the row inside
/// `apps/or_app/lib/shell/command_palette.dart`, with the caption cut off at the
/// dialog's own edge. The caption is a fact a person needs before choosing that
/// destination, so it moves under the label rather than being dropped.
void main() {
  testWidgets('a palette row keeps its caption at 300 % text', (tester) async {
    tester.view.physicalSize = const Size(320, 440);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final overflows = <String>[];
    final previous = FlutterError.onError;
    try {
      FlutterError.onError = (details) {
        if (details.exceptionAsString().contains('overflowed')) {
          overflows.add(
            '${details.exceptionAsString().split('\n').first} @ '
            '${RegExp(r'file:///[^ ]+command_palette\.dart:[0-9]+').firstMatch(details.toString())?.group(0)}',
          );
        }
      };
      await tester.pumpWidget(
        MaterialApp(
          theme: OrTheme.dark,
          home: MediaQuery(
            data: const MediaQueryData(
              size: Size(320, 440),
              textScaler: TextScaler.linear(3),
            ),
            child: Builder(
              builder: (context) => Scaffold(
                body: Center(
                  child: ElevatedButton(
                    onPressed: () => showOrCommandPalette(context, (_) {}),
                    child: const Text('open'),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
    } finally {
      FlutterError.onError = previous;
    }
    expect(overflows, isEmpty);
    // The preview destination is the only row that carries the caption, and both
    // halves are still on screen.
    expect(find.byType(OrPreviewCaption), findsWidgets);
    expect(
      find.byKey(const ValueKey('command-editorPreview')),
      findsOneWidget,
      reason: 'the preview row must still be offered',
    );
  });
}
