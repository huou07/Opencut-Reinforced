import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/sequence_name_dialog.dart';
import 'package:or_app/screens/sequence_output_dialog.dart';

/// Dialogs are the one surface a person cannot scroll out of.
///
/// A panel can grow a scroll bar, a sheet can be dismissed and reopened, but a
/// dialog whose content is taller than the window has no route to the fields
/// below the fold — the buttons at the bottom are drawn, the form above them is
/// clipped, and nothing in the frame says so. The framework's only signal is a
/// `RenderFlex overflowed` stripe, which is why a lane that watches for it is
/// enough here, and why the check below is about EVERY dialog rather than the
/// two that were measured.
void main() {
  Future<void> open(
    WidgetTester tester,
    Widget dialog, {
    required Size size,
    required double scale,
  }) async {
    // A fresh tree per window: a dialog left on the navigator by the previous
    // iteration would answer the next one's finders, and the sizes differ.
    await tester.pumpWidget(const SizedBox.shrink());
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = size;
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = scale;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () =>
                  showDialog<void>(context: context, builder: (_) => dialog),
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
  }

  const awkward = [
    // The narrowest window the product supports, at three text settings.
    (Size(320, 440), 1.0),
    (Size(320, 440), 2.0),
    (Size(320, 640), 2.0),
    // A laptop in landscape with the browser snapped above the app.
    (Size(1024, 360), 1.0),
    (Size(1024, 360), 2.0),
    (Size(640, 360), 2.0),
  ];

  testWidgets('the sequence output form fits the windows people have', (
    tester,
  ) async {
    // Four stacked fields plus a width/height row: measured 2026-12-07 the form
    // needed 48 px more than a 320x440 window at a NORMAL text setting (and
    // 248 px more at 640x360 with 200 %), so the shutter field this dialog
    // exists for was below the fold on the phone a sequence can be made on.
    for (final (size, scale) in awkward) {
      await open(
        tester,
        const SequenceOutputDialog(
          width: 1920,
          height: 1080,
          rateNumerator: 24,
          rateDenominator: 1,
          shutterBasisPoints: 5000,
        ),
        size: size,
        scale: scale,
      );
      expect(
        tester.takeException(),
        isNull,
        reason:
            'the sequence output form must fit '
            '${size.width.round()}x${size.height.round()} at $scale',
      );
      expect(
        find.byKey(const ValueKey('sequence-output-shutter')),
        findsOneWidget,
        reason: 'the shutter field is why the dialog was opened',
      );
    }
  });

  testWidgets('renaming a sequence fits a phone at a large text setting', (
    tester,
  ) async {
    // The rename form is taller than the create form — same content, longer
    // title — and it was the only one of the two that overflowed: `by 24 pixels
    // on the bottom.` at 320x440 with 200 % text.
    for (final (size, scale) in const [
      (Size(320, 440), 2.0),
      (Size(320, 440), 1.0),
      (Size(1024, 360), 2.0),
    ]) {
      await open(
        tester,
        const SequenceNameDialog(initialName: 'Shot A'),
        size: size,
        scale: scale,
      );
      expect(
        tester.takeException(),
        isNull,
        reason:
            'renaming must fit ${size.width.round()}x${size.height.round()} '
            'at $scale',
      );
      expect(
        find.byKey(const ValueKey('sequence-name-create')),
        findsOneWidget,
        reason: 'the confirm button must be reachable',
      );
    }
  });

  testWidgets('every dialog that stacks its fields can scroll them', (
    tester,
  ) async {
    // The runtime lanes above cover the two dialogs that were measured. This
    // covers the family: a dialog whose content is a Column is the shape that
    // can outgrow a window, and `scrollable: true` is the one-line answer the
    // framework provides. The floor is the count today, so a reader that stops
    // finding them cannot pass.
    final root = Directory('lib');
    expect(
      root.existsSync(),
      isTrue,
      reason: 'the lane runs from apps/or_app, where lib/ is the package',
    );
    final offenders = <String>[];
    var stacked = 0;
    for (final file in root.listSync(recursive: true).whereType<File>()) {
      if (!file.path.endsWith('.dart')) continue;
      final source = file.readAsStringSync();
      for (final match in RegExp('AlertDialog\\(').allMatches(source)) {
        final window = source.substring(
          match.end,
          (match.end + 900).clamp(0, source.length),
        );
        if (!RegExp('content:\\s*Column\\(').hasMatch(window)) continue;
        stacked += 1;
        if (!window.contains('scrollable: true')) {
          final line = source.substring(0, match.start).split('\n').length;
          offenders.add('${file.path}:$line');
        }
      }
    }
    expect(
      stacked,
      greaterThan(8),
      reason: 'the scan must still find the dialogs it is judging',
    );
    expect(
      offenders,
      isEmpty,
      reason:
          'a dialog whose content is a Column must pass `scrollable: true`, '
          'or its lower fields are unreachable on a short window',
    );
  });
}
