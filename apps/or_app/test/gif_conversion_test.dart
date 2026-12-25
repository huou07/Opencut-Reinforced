import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/project/gif_conversion.dart';
import 'package:or_app/screens/gif_convert_dialog.dart';

void main() {
  testWidgets(
    'GIF dialog explains transparency and returns chosen timing and size',
    (tester) async {
      GifConvertOptions? result;
      const info = GifInfo(
        width: 320,
        height: 180,
        frames: 10,
        durationMs: 1000,
        loopCount: 0,
        loopInfinite: true,
        hasTransparency: true,
        webmAlphaSupported: false,
        matroskaAlphaSupported: true,
      );
      await tester.pumpWidget(
        MaterialApp(
          theme: OrTheme.dark,
          home: Builder(
            builder: (context) => Scaffold(
              body: Center(
                child: TextButton(
                  key: const ValueKey('open'),
                  onPressed: () async {
                    result = await showGifConvertDialog(
                      context,
                      name: 'spinner.gif',
                      info: info,
                    );
                  },
                  child: const Text('Open'),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.byKey(const ValueKey('open')));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('gif-convert-dialog')), findsOneWidget);
      expect(find.textContaining('10 frames'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('gif-convert-transparency-note')),
        findsOneWidget,
      );

      // Choosing MP4 explicitly warns that alpha will be lost.
      await tester.tap(find.byKey(const ValueKey('gif-convert-format')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('MP4 (opaque video)').last);
      await tester.pumpAndSettle();
      expect(find.textContaining('transparency will be lost'), findsOneWidget);

      await tester.enterText(
        find.byKey(const ValueKey('gif-convert-width')),
        '160',
      );
      await tester.enterText(
        find.byKey(const ValueKey('gif-convert-height')),
        '90',
      );
      await tester.enterText(
        find.byKey(const ValueKey('gif-convert-fps')),
        '12',
      );
      await tester.tap(find.byKey(const ValueKey('gif-convert-confirm')));
      await tester.pumpAndSettle();

      expect(result, isNotNull);
      expect(result!.width, 160);
      expect(result!.height, 90);
      expect(result!.fps, 12);
      expect(result!.format, GifOutputFormat.mp4);
      expect(result!.loops, 1);
    },
  );
}
