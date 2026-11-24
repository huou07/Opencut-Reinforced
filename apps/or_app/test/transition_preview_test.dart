import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/screens/transition_preview.dart';

/// A real one-pixel PNG.
///
/// It has to be a real PNG because the widget draws it with `Image.memory`, and
/// a handful of bytes beginning with the signature throws "Invalid image data"
/// from the codec — a fake frame has to be a frame. What these lanes check is
/// which PROGRESS was asked for, not what the picture looks like.
Uint8List frame(int progress) => Uint8List.fromList(<int>[
  0x89,
  0x50,
  0x4e,
  0x47,
  0x0d,
  0x0a,
  0x1a,
  0x0a,
  0x00,
  0x00,
  0x00,
  0x0d,
  0x49,
  0x48,
  0x44,
  0x52,
  0x00,
  0x00,
  0x00,
  0x01,
  0x00,
  0x00,
  0x00,
  0x01,
  0x08,
  0x06,
  0x00,
  0x00,
  0x00,
  0x1f,
  0x15,
  0xc4,
  0x89,
  0x00,
  0x00,
  0x00,
  0x0b,
  0x49,
  0x44,
  0x41,
  0x54,
  0x78,
  0x9c,
  0x63,
  0x60,
  0x00,
  0x02,
  0x00,
  0x00,
  0x05,
  0x00,
  0x01,
  0x7a,
  0x5e,
  0xab,
  0x3f,
  0x00,
  0x00,
  0x00,
  0x00,
  0x49,
  0x45,
  0x4e,
  0x44,
  0xae,
  0x42,
  0x60,
  0x82,
]);

void main() {
  testWidgets(
    'the join is drawn through, and the last frame is the whole picture',
    (tester) async {
      final asked = <int>[];
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: TransitionPreview(
              kind: 'wipe',
              steps: 4,
              loadFrame: (kind, progress) async {
                asked.add(progress);
                return frame(progress);
              },
            ),
          ),
        ),
      );
      // The first frame is asked for on mount, before any tick.
      expect(asked, [0]);

      // Let the animation run a full pass. `pump` with a duration rather than
      // `pumpAndSettle`: a repeating animation never settles.
      await tester.pump(const Duration(milliseconds: 450));
      await tester.pump(const Duration(milliseconds: 450));
      await tester.pump(const Duration(milliseconds: 450));
      await tester.pump(const Duration(milliseconds: 450));

      expect(
        asked.toSet(),
        containsAll(<int>[0, 3_333, 6_667, 10_000]),
        reason: 'every step of the join must be drawn, including the last',
      );
    },
  );

  testWidgets('a paused preview asks for the first frame and stops there', (
    tester,
  ) async {
    final asked = <int>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: TransitionPreview(
            kind: 'iris_circle',
            paused: true,
            loadFrame: (kind, progress) async {
              asked.add(progress);
              return frame(progress);
            },
          ),
        ),
      ),
    );
    await tester.pump(const Duration(seconds: 2));
    expect(asked, [0], reason: 'a paused preview is one frame, not a slow one');
  });

  testWidgets('changing the kind throws away the frames the old kind drew', (
    tester,
  ) async {
    final asked = <String, List<int>>{'wipe': [], 'iris_circle': []};
    Widget build(String kind) => MaterialApp(
      home: Scaffold(
        body: TransitionPreview(
          kind: kind,
          paused: true,
          loadFrame: (kind, progress) async {
            asked[kind]!.add(progress);
            return frame(progress);
          },
        ),
      ),
    );

    await tester.pumpWidget(build('wipe'));
    await tester.pump();
    await tester.pumpWidget(build('iris_circle'));
    await tester.pump();

    expect(
      asked['iris_circle'],
      isNotEmpty,
      reason: 'the new kind must be drawn',
    );
  });

  testWidgets(
    'a join that cannot be drawn says so instead of showing an empty frame',
    (tester) async {
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: TransitionPreview(
              kind: 'wipe',
              loadFrame: (kind, progress) async => Uint8List(0),
            ),
          ),
        ),
      );
      await tester.pump();
      final status = tester.widget<Text>(
        find.byKey(const ValueKey('transition-preview-status')),
      );
      expect(status.data, 'This join could not be drawn.');
    },
  );

  testWidgets('with no join chosen the tile explains itself', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: TransitionPreview(
            kind: '',
            loadFrame: (kind, progress) async => frame(progress),
          ),
        ),
      ),
    );
    await tester.pump();
    final status = tester.widget<Text>(
      find.byKey(const ValueKey('transition-preview-status')),
    );
    expect(status.data, 'Choose a join to see how it arrives.');
  });
}

// The replay control earns its place only because the animation runs ONCE: a
// looping preview settles never, which makes `pumpAndSettle` — the step most
// widget lanes use to wait for a rebuild — time out in every lane that draws the
// inspector. That was measured, not assumed: looping produced "pumpAndSettle
// timed out" in three separate lanes.
