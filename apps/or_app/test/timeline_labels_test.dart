import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/support/timeline_labels.dart';

/// One name for a track, everywhere a track is named.
///
/// The timeline header, the clip tooltip, the insert dialog's target picker, the
/// music dialog's "lower music under" list and the sequence contents panel all
/// have to say what a track is. Two of them carried their own copy of the kind
/// switch and two more carried the numbering rule, so the same track could be
/// `V1` in one place and `Video 1` in another — which is how a person ends up
/// unable to tell which row a control will change.
void main() {
  ProjectTimelineTrack track(String id, ProjectTimelineTrackKind kind) =>
      ProjectTimelineTrack(trackId: id, kind: kind, clipCount: 0);

  test('each kind is numbered among its own kind, in timeline order', () {
    final labels = timelineTrackLabels([
      track('v1', ProjectTimelineTrackKind.video),
      track('a1', ProjectTimelineTrackKind.audio),
      track('v2', ProjectTimelineTrackKind.video),
      track('t1', ProjectTimelineTrackKind.text),
      track('c1', ProjectTimelineTrackKind.caption),
      track('a2', ProjectTimelineTrackKind.audio),
    ]);
    expect(labels['v1'], 'V1');
    expect(labels['v2'], 'V2');
    expect(labels['a1'], 'A1');
    expect(labels['a2'], 'A2');
    expect(labels['t1'], 'T1');
    expect(labels['c1'], 'C1');
  });

  test(
    'the label of a track is the one placed beside it, not its position',
    () {
      final labels = timelineTrackLabels([
        track('a1', ProjectTimelineTrackKind.audio),
        track('v1', ProjectTimelineTrackKind.video),
        track('v2', ProjectTimelineTrackKind.video),
      ]);
      expect(
        labels['v1'],
        'V1',
        reason: 'the first video track, not the second row',
      );
      expect(labels['v2'], 'V2');
      expect(
        labels['a1'],
        'A1',
        reason: 'a track before V1 does not consume a video number',
      );
    },
  );

  test('an empty timeline names nothing', () {
    expect(timelineTrackLabels(const []), isEmpty);
  });

  test('every kind has one word, and it is not the id', () {
    expect(trackKindLabel(ProjectTimelineTrackKind.video), 'Video');
    expect(trackKindLabel(ProjectTimelineTrackKind.audio), 'Audio');
    expect(trackKindLabel(ProjectTimelineTrackKind.text), 'Text');
    expect(trackKindLabel(ProjectTimelineTrackKind.caption), 'Caption');
  });

  test('no screen spells the four kind words for itself again', () {
    // The copy this lane exists to prevent: the same four-arm switch, written a
    // second time in a screen, drifting one word at a time. The scan is narrow on
    // purpose — it looks for the four kind arms lined up inside one file — so a
    // screen that genuinely needs one kind's word is not accused of anything.
    final arms = RegExp(
      r"ProjectTimelineTrackKind\.(video|audio|text|caption) => '[^']*'",
    );
    final offenders = <String>[];
    var scanned = 0;
    for (final entity in Directory('lib').listSync(recursive: true)) {
      if (entity is! File || !entity.path.endsWith('.dart')) continue;
      scanned++;
      final source = entity.readAsStringSync();
      final kinds = arms
          .allMatches(source)
          .map((match) => match.group(1))
          .toSet();
      // `Directory.listSync` answers the host's separator, so a Windows run sees
      // `lib\\support\\timeline_labels.dart` and the exclusion has to normalise
      // first (the Windows gate for `e81d7901` failed exactly here).
      final path = entity.path.replaceAll(r'\', '/');
      if (kinds.length >= 3 && !path.endsWith('support/timeline_labels.dart')) {
        offenders.add(path);
      }
    }
    expect(scanned, greaterThan(80), reason: 'the scan read the sources');
    expect(
      offenders,
      isEmpty,
      reason:
          'a screen drawing three or four kind words has its own copy of '
          'trackKindLabel, which is how the timeline header and the sequence '
          'panel come to say two different things about one track',
    );
  });
}
