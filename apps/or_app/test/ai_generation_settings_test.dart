import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/shell/motion_materialize_dialog.dart';

void main() {
  test('resolution presets preserve landscape, portrait and custom aspect', () {
    expect(
      ProjectAiGenerationSettings.dimensionsForShortSide(144, 1920, 1080),
      (256, 144),
    );
    expect(
      ProjectAiGenerationSettings.dimensionsForShortSide(360, 1920, 1080),
      (640, 360),
    );
    expect(
      ProjectAiGenerationSettings.dimensionsForShortSide(720, 1920, 1080),
      (1280, 720),
    );
    expect(
      ProjectAiGenerationSettings.dimensionsForShortSide(1080, 1920, 1080),
      (1920, 1080),
    );
    expect(
      ProjectAiGenerationSettings.dimensionsForShortSide(1440, 1920, 1080),
      (2560, 1440),
    );
    expect(
      ProjectAiGenerationSettings.dimensionsForShortSide(1080, 1080, 1920),
      (1080, 1920),
    );
    expect(
      ProjectAiGenerationSettings.dimensionsForShortSide(720, 1080, 1080),
      (720, 720),
    );
    expect(
      ProjectAiGenerationSettings.dimensionsForShortSide(720, 1440, 1080),
      (960, 720),
    );
    expect(
      ProjectAiGenerationSettings.presetForShape(1280, 720, 1920, 1080),
      720,
    );
    expect(
      ProjectAiGenerationSettings.presetForShape(700, 500, 1920, 1080),
      isNull,
    );
  });

  testWidgets(
    'a generation request carries project settings and exact rational rate',
    (tester) async {
      final binding = tester.binding;
      binding.window.physicalSizeTestValue = const Size(1280, 800);
      binding.window.devicePixelRatioTestValue = 1.0;
      addTearDown(() {
        binding.window.clearPhysicalSizeTestValue();
        binding.window.clearDevicePixelRatioTestValue();
      });
      await tester.pumpWidget(
        const MaterialApp(home: Scaffold(body: SizedBox.shrink())),
      );

      MotionMaterializeRequest? seen;
      final dialog = showMotionMaterializeDialog(
        context: tester.element(find.byType(Scaffold)),
        width: 1280,
        height: 720,
        frameRateNumerator: 30000,
        frameRateDenominator: 1001,
        chooseSource: () async => '/tmp/count_words.rs',
        chooseDestination: (_) async => '/tmp/illustration.mkv',
        render: (request) async {
          seen = request;
          return MotionMaterializationOutcome(
            succeeded: true,
            destinationPath: request.destinationPath,
            frameCount: 30,
            width: request.width,
            height: request.height,
            frameRateNumerator: request.frameRate,
            frameRateDenominator: request.frameRateDenominator,
            bytesWritten: 1024,
            errorCode: '',
            message: '',
          );
        },
        addToTimeline: (_) async => true,
      );
      await tester.pumpAndSettle();

      expect(
        tester
            .widget<TextField>(
              find.byKey(const ValueKey('motion-materialize-width')),
            )
            .controller!
            .text,
        '1280',
      );
      expect(
        tester
            .widget<TextField>(
              find.byKey(const ValueKey('motion-materialize-height')),
            )
            .controller!
            .text,
        '720',
      );
      expect(
        tester
            .widget<TextField>(
              find.byKey(const ValueKey('motion-materialize-frame-rate')),
            )
            .controller!
            .text,
        '30000/1001',
      );

      await tester.tap(find.text('Choose file'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Choose location'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('motion-materialize-render')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('motion-materialize-add-to-timeline')),
      );
      await tester.pumpAndSettle();
      await dialog;

      expect(seen, isNotNull);
      expect(seen!.width, 1280);
      expect(seen!.height, 720);
      expect(seen!.frameRate, 30000);
      expect(seen!.frameRateDenominator, 1001);
    },
  );
}
