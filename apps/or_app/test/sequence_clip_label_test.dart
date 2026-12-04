import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/sequence_contents_panel.dart';

/// A sequence's panel names what it holds, never by identifier.
///
/// The defect this lane exists for: a compound clip inside a sequence was labelled
/// `Sequence 02426a3e-bc39-41f3-96b2-38e3db6eeb3f` — a UUID shown to a person on the one
/// surface that exists to say what a clip contains. It is the same defect `mediaName`
/// prevents for a media clip, in the place a person is most likely to look.
ProjectTimelineClip compoundClip({String? name}) {
  return ProjectTimelineClip(
    clipId: 'clip-sequence',
    contentKind: ProjectTimelineClipContentKind.compound,
    sequenceId: '02426a3e-bc39-41f3-96b2-38e3db6eeb3f',
    sequenceName: name,
    playbackRate: const ProjectRationalRate(1, 1),
    timelineStart: ProjectRationalTime(BigInt.zero, 1),
    timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
  );
}

Widget host(ProjectTimelineClip clip) {
  return MaterialApp(
    home: Scaffold(
      body: SequenceContentsPanel(
        sequence: ProjectSequenceTimeline(
          projectId: 'project',
          projectInstanceId: 'instance',
          projectRevision: 1,
          sequenceId: 'outer',
          name: 'Outer',
          tracks: [
            ProjectSequenceTrack(
              trackId: 'track-video',
              kind: ProjectTimelineTrackKind.video,
              state: ProjectTimelineTrackState.defaults,
              clips: [clip],
            ),
          ],
        ),
        onRefresh: () {},
        onClose: () {},
        onAddTrack: (_) {},
      ),
    ),
  );
}

void main() {
  testWidgets('a compound clip is labelled with the sequence NAME', (
    tester,
  ) async {
    await tester.pumpWidget(host(compoundClip(name: 'Shot A')));
    expect(find.text('Shot A'), findsOneWidget);
    expect(
      find.textContaining('02426a3e'),
      findsNothing,
      reason: 'an identifier must never reach the screen',
    );
  });

  testWidgets('a sequence the project no longer holds reads as Sequence', (
    tester,
  ) async {
    await tester.pumpWidget(host(compoundClip()));
    expect(find.text('Sequence'), findsOneWidget);
    expect(
      find.textContaining('02426a3e'),
      findsNothing,
      reason: 'a dangling reference is not an excuse to show an identifier',
    );
  });
}
