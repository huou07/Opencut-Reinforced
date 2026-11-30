import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/sequence_contents_panel.dart';

/// A held sequence with one caption track and nothing on it.
ProjectSequenceTimeline _sequenceWithCaptionTrack() => ProjectSequenceTimeline(
  projectId: 'project-1',
  projectInstanceId: 'instance-1',
  projectRevision: 4,
  sequenceId: 'sequence-1',
  name: 'Shot A',
  tracks: [
    ProjectSequenceTrack(
      trackId: 'track-caption',
      kind: ProjectTimelineTrackKind.caption,
      state: ProjectTimelineTrackState.defaults,
      clips: const [],
    ),
  ],
);

void main() {
  testWidgets('a caption track offers a caption and not only a title', (
    tester,
  ) async {
    final asked = <ProjectSequenceTitleTarget>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SequenceContentsPanel(
            sequence: _sequenceWithCaptionTrack(),
            loading: false,
            error: null,
            onRefresh: () {},
            onClose: () {},
            onAddTrack: (_) {},
            onRemoveClip: (_) {},
            onAskTitle: (target) async => asked.add(target),
            onAskCaption: (target) async => asked.add(target),
            onAskMove: null,
            onTrimClip: null,
          ),
        ),
      ),
    );
    // A caption track is not a text track, so a sequence holding ONLY a caption track has no
    // "Add a title" button — the engine would refuse the title on that track. The caption
    // button is what must exist, and it names the track the caption goes on.
    expect(find.byKey(const ValueKey('sequence-insert-title')), findsNothing);
    final caption = find.byKey(const ValueKey('sequence-insert-caption'));
    expect(caption, findsOneWidget);

    await tester.tap(caption);
    await tester.pump();
    expect(asked.single.trackId, 'track-caption');
    expect(asked.single.timelineStart.numerator, BigInt.zero);
  });

  testWidgets('a sequence with no caption track offers no caption button', (
    tester,
  ) async {
    final asked = <ProjectSequenceTitleTarget>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SequenceContentsPanel(
            sequence: ProjectSequenceTimeline(
              projectId: 'project-1',
              projectInstanceId: 'instance-1',
              projectRevision: 4,
              sequenceId: 'sequence-1',
              name: 'Shot A',
              tracks: [
                ProjectSequenceTrack(
                  trackId: 'track-text',
                  kind: ProjectTimelineTrackKind.text,
                  state: ProjectTimelineTrackState.defaults,
                  clips: const [],
                ),
              ],
            ),
            loading: false,
            error: null,
            onRefresh: () {},
            onClose: () {},
            onAddTrack: (_) {},
            onRemoveClip: (_) {},
            onAskTitle: (target) async => asked.add(target),
            onAskCaption: (target) async => asked.add(target),
            onAskMove: null,
            onTrimClip: null,
          ),
        ),
      ),
    );
    expect(find.byKey(const ValueKey('sequence-insert-caption')), findsNothing);
    expect(find.byKey(const ValueKey('sequence-insert-title')), findsOneWidget);
  });
}
