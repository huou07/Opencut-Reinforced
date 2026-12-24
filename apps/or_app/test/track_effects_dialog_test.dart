import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:or_app_bridge/or_app_bridge.dart' as rust;
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/editor_timeline_dialogs.dart';

/// The track effects dialog, driven the way a person drives it.
///
/// The dialog reads the catalogue twice: once to draw the library and once when a
/// pick is applied, because the amount it writes is the catalogue's own default
/// rather than a number the app duplicates. Those two reads are a race with a
/// real consequence — the second one can answer with a list that no longer holds
/// the picked id, or fail outright. The code used to answer that with
/// `orElse: () => entries.first`, which applies a DIFFERENT effect and says
/// nothing, and with an out-of-range `first` when the list came back empty.
///
/// These lanes assert the two rules that replace it: never substitute, always say
/// why.
final _project = ProjectReadModel(
  projectId: 'project-a',
  projectInstanceId: 'instance-a',
  revision: BigInt.zero,
  name: 'Track grade',
  dirty: false,
  descriptorPath: '/tmp/project-a.orproj',
);

const _track = ProjectTimelineTrack(
  trackId: 'track-a',
  kind: ProjectTimelineTrackKind.video,
  clipCount: 3,
);

rust.EffectCatalogEntryView _entry(String id, {int? amountMilli}) =>
    rust.EffectCatalogEntryView(
      parameters: const [],
      id: id,
      label: id,
      category: 'colour',
      categoryLabel: 'Colour',
      target: 'clip',
      summary: id,
      tags: const [],
      amountMilli: amountMilli,
    );

/// A swatch that fails, so the panel never reaches the Rust bridge.
Future<rust.EffectPreviewView> _noSwatch({
  required String id,
  required int width,
  required int height,
}) async => rust.EffectPreviewView(
  ok: false,
  code: 'NO_SWATCH',
  message: 'the test draws no swatches',
  png: Uint8List(0),
  width: 0,
  height: 0,
);

Future<void> _open(
  WidgetTester tester, {
  required List<rust.EffectCatalogEntryView> Function() entries,
  required void Function(ProjectTimelineTrackState) onWrite,
  ProjectTimelineTrack track = _track,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Builder(
        builder: (context) => Scaffold(
          body: ElevatedButton(
            onPressed: () => showTrackEffectsDialog(
              context: context,
              project: _project,
              track: track,
              label: 'V1',
              loadEntries: ({required String query, String? category}) async =>
                  entries(),
              loadSwatch: _noSwatch,
              onSetState: (_, _, state) async => onWrite(state),
            ),
            child: const Text('open'),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a pick the catalogue no longer carries is refused, not '
      'substituted', (tester) async {
    // The library is drawn from this list, and the apply re-reads it. Putting
    // brightness in the first read and taking it out of the second is exactly the
    // window the substitution lived in.
    var live = [_entry('brightness', amountMilli: 100), _entry('contrast')];
    ProjectTimelineTrackState? written;
    await _open(
      tester,
      entries: () {
        final answer = List.of(live);
        live = [_entry('contrast')];
        return answer;
      },
      onWrite: (state) => written = state,
    );

    // The dialog's content scrolls, so a tile below the fold is a tile a tap
    // misses: the same trap the mixer and inspector lanes hit.
    final tile = find.byKey(const ValueKey('effect-browser-entry-brightness'));
    await tester.ensureVisible(tile);
    await tester.pumpAndSettle();
    await tester.tap(tile);
    await tester.pumpAndSettle();

    // The notice is read BEFORE Apply, because Apply closes the dialog: the
    // sentence exists to be seen while the person is still choosing.
    expect(
      find.byKey(const ValueKey('timeline-track-effects-notice')),
      findsOneWidget,
      reason: 'a refusal nobody can see is a pick that did nothing',
    );
    expect(
      find.textContaining('brightness'),
      findsWidgets,
      reason: 'the notice must name what it could not apply',
    );

    // Then the written value: a notice would be a lie if the stack had also
    // gained the wrong entry, and this is the assertion the old code fails on
    // its own terms — it wrote `contrast`, the first row.
    final apply = find.byKey(const ValueKey('timeline-track-effects-apply'));
    await tester.ensureVisible(apply);
    await tester.pumpAndSettle();
    await tester.tap(apply);
    await tester.pumpAndSettle();
    expect(written, isNotNull);
    expect(
      written!.effects,
      isEmpty,
      reason: 'contrast is not what was picked, so nothing may be written',
    );
  });

  testWidgets('a library that cannot be read says so and adds nothing', (
    tester,
  ) async {
    var calls = 0;
    ProjectTimelineTrackState? written;
    await _open(
      tester,
      entries: () {
        calls += 1;
        if (calls == 1) return [_entry('contrast', amountMilli: 200)];
        throw StateError('the bridge is down');
      },
      onWrite: (state) => written = state,
    );

    final tile = find.byKey(const ValueKey('effect-browser-entry-contrast'));
    await tester.ensureVisible(tile);
    await tester.pumpAndSettle();
    await tester.tap(tile);
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('timeline-track-effects-notice')),
      findsOneWidget,
      reason: 'a library that failed to load must not look like an empty one',
    );
    expect(find.textContaining('could not be read'), findsOneWidget);
    final apply = find.byKey(const ValueKey('timeline-track-effects-apply'));
    await tester.ensureVisible(apply);
    await tester.pumpAndSettle();
    await tester.tap(apply);
    await tester.pumpAndSettle();
    expect(written, isNotNull);
    expect(written!.effects, isEmpty);
  });

  testWidgets('a pick that is carried writes the catalogue default', (
    tester,
  ) async {
    ProjectTimelineTrackState? written;
    await _open(
      tester,
      entries: () => [_entry('brightness', amountMilli: 100)],
      onWrite: (state) => written = state,
    );

    final tile = find.byKey(const ValueKey('effect-browser-entry-brightness'));
    await tester.ensureVisible(tile);
    await tester.pumpAndSettle();
    await tester.tap(tile);
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('timeline-track-effects-notice')),
      findsNothing,
      reason: 'a pick that worked has nothing to explain',
    );
    expect(find.text('brightness'), findsWidgets);

    final apply = find.byKey(const ValueKey('timeline-track-effects-apply'));
    await tester.ensureVisible(apply);
    await tester.pumpAndSettle();
    await tester.tap(apply);
    await tester.pumpAndSettle();
    expect(written!.effects.length, 1);
    expect(written!.effects.single.id, 'brightness');
    expect(written!.effects.single.amountMilli, 100);
    expect(
      written!.updateEffects,
      isTrue,
      reason: 'a stack write has to say it is writing the stack',
    );
  });

  testWidgets('a twelve-effect stack and a notice still fit the window', (
    tester,
  ) async {
    // The dialog grew a notice line, and a column of twelve rows plus the whole
    // library plus one more line is taller than an 800x600 window: the first
    // version overflowed by 51 px and the person would have seen a striped bar
    // instead of a sentence. Scrolling is what makes the extra line cost nothing.
    var entries = [_entry('brightness', amountMilli: 100), _entry('contrast')];
    await _open(
      tester,
      entries: () {
        final answer = List.of(entries);
        entries = [_entry('contrast')];
        return answer;
      },
      onWrite: (_) {},
      track: ProjectTimelineTrack(
        trackId: 'track-a',
        kind: ProjectTimelineTrackKind.video,
        clipCount: 3,
        state: ProjectTimelineTrackState(
          locked: false,
          visible: true,
          muted: false,
          solo: false,
          effects: [
            for (final id in const [
              'brightness',
              'contrast',
              'saturation',
              'exposure',
              'temperature',
              'tint',
              'vibrance',
              'vignette',
              'gaussian_blur',
              'sharpen',
              'glow',
              'grain',
            ])
              ProjectTrackEffect(id: id, amountMilli: 100),
          ],
        ),
      ),
    );

    final tile = find.byKey(const ValueKey('effect-browser-entry-brightness'));
    await tester.ensureVisible(tile);
    await tester.pumpAndSettle();
    await tester.tap(tile);
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('timeline-track-effects-notice')),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('track effect parameters can be edited and reordered', (
    tester,
  ) async {
    ProjectTimelineTrackState? written;
    await _open(
      tester,
      entries: () => [_entry('brightness'), _entry('contrast')],
      onWrite: (state) => written = state,
      track: ProjectTimelineTrack(
        trackId: 'track-a',
        kind: ProjectTimelineTrackKind.video,
        clipCount: 3,
        state: ProjectTimelineTrackState(
          locked: false,
          visible: true,
          muted: false,
          solo: false,
          effects: const [
            ProjectTrackEffect(id: 'brightness', amountMilli: 0),
            ProjectTrackEffect(id: 'contrast', amountMilli: 1000),
          ],
        ),
      ),
    );

    final brightness = find.byKey(
      const ValueKey('timeline-track-effect-brightness-amount_milli-0'),
    );
    await tester.ensureVisible(brightness);
    await tester.pumpAndSettle();
    await tester.enterText(brightness, '25');
    await tester.pump();

    final moveDown = find.byKey(
      const ValueKey('timeline-track-effect-down-brightness'),
    );
    await tester.ensureVisible(moveDown);
    await tester.pumpAndSettle();
    await tester.tap(moveDown);
    await tester.pumpAndSettle();

    final apply = find.byKey(const ValueKey('timeline-track-effects-apply'));
    await tester.ensureVisible(apply);
    await tester.pumpAndSettle();
    await tester.tap(apply);
    await tester.pumpAndSettle();

    expect(written, isNotNull);
    expect(written!.effects.map((effect) => effect.id), [
      'contrast',
      'brightness',
    ]);
    expect(written!.effects.last.amountMilli, 250);
    expect(tester.takeException(), isNull);
  });
}
