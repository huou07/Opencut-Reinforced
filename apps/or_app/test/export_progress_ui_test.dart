import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_colors.dart';
import 'package:or_app/shell/app_top_bar.dart';
import 'package:or_app/shell/export_flow.dart';

Widget _bar({
  required bool compact,
  required ValueListenable<ExportProgress> progress,
}) => MaterialApp(
  home: Scaffold(
    body: Column(
      children: [
        AppTopBar(
          title: 'Export workspace',
          compact: compact,
          onOpenCommandPalette: () {},
          onHome: () {},
          onExport: () {},
          onCancelExport: () {},
          exportIsActive: true,
          exportProgress: progress,
        ),
        const Expanded(child: SizedBox()),
      ],
    ),
  ),
);

void main() {
  testWidgets('mobile top bar shows tabular bright-green current/total', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final progress = ValueNotifier<ExportProgress>(
      const ExportProgress(
        phase: ExportProgressPhase.running,
        currentFrame: 120,
        totalFrames: 300,
      ),
    );
    addTearDown(progress.dispose);
    await tester.pumpWidget(_bar(compact: true, progress: progress));
    expect(find.byKey(const ValueKey('export-progress')), findsOneWidget);
    expect(find.text('120/300'), findsOneWidget);
    final label = tester.widget<Text>(
      find.byKey(const ValueKey('export-progress-label')),
    );
    expect(label.style?.color, OrColors.exportProgress);
    expect(
      label.style?.fontFeatures,
      contains(const FontFeature.tabularFigures()),
    );
    expect(tester.takeException(), isNull);

    // Preparing with no total yet shows 0/... rather than NaN.
    progress.value = const ExportProgress(phase: ExportProgressPhase.preparing);
    await tester.pump();
    expect(find.text('0/...'), findsOneWidget);

    // Completion settles on total/total immediately.
    progress.value = const ExportProgress(
      phase: ExportProgressPhase.completed,
      currentFrame: 300,
      totalFrames: 300,
    );
    await tester.pump();
    expect(find.text('300/300'), findsOneWidget);

    // Failed and cancelled drop the badge back to the status/Export button.
    progress.value = const ExportProgress(
      phase: ExportProgressPhase.failed,
      currentFrame: 12,
      totalFrames: 300,
    );
    await tester.pump();
    expect(find.byKey(const ValueKey('export-progress')), findsNothing);
    progress.value = const ExportProgress(phase: ExportProgressPhase.cancelled);
    await tester.pump();
    expect(find.byKey(const ValueKey('export-progress')), findsNothing);
  });

  testWidgets('desktop top bar shows frames and percentage without overflow', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(1280, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final progress = ValueNotifier<ExportProgress>(
      const ExportProgress(
        phase: ExportProgressPhase.running,
        currentFrame: 120,
        totalFrames: 300,
      ),
    );
    addTearDown(progress.dispose);
    await tester.pumpWidget(_bar(compact: false, progress: progress));
    expect(find.text('120 / 300 frames · 40%'), findsOneWidget);
    expect(find.byKey(const ValueKey('export-progress')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the progress badge shows the measured fps while running', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final progress = ValueNotifier<ExportProgress>(
      const ExportProgress(
        phase: ExportProgressPhase.running,
        currentFrame: 120,
        totalFrames: 300,
        fps: 42.5,
      ),
    );
    addTearDown(progress.dispose);
    await tester.pumpWidget(_bar(compact: true, progress: progress));
    expect(find.text('120/300 · 42.5 fps'), findsOneWidget);

    // Before any rate has been measured the badge is the counts alone.
    progress.value = const ExportProgress(
      phase: ExportProgressPhase.running,
      currentFrame: 0,
      totalFrames: 300,
    );
    await tester.pump();
    expect(find.text('0/300'), findsOneWidget);
    expect(find.textContaining('fps'), findsNothing);

    // Desktop reads the same measurement.
    tester.view.physicalSize = const Size(1280, 800);
    progress.value = const ExportProgress(
      phase: ExportProgressPhase.running,
      currentFrame: 120,
      totalFrames: 300,
      fps: 42.5,
    );
    await tester.pumpWidget(_bar(compact: false, progress: progress));
    expect(find.text('120 / 300 frames · 40% · 42.5 fps'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
