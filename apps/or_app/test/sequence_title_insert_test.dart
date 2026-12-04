import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/sequence_contents_panel.dart';

/// A sequence's panel must be able to PUT a title into it.
///
/// The defect this lane exists for: the window could create a sequence, add a track to it
/// and take a clip out, but had no way to add one. Every sequence made in the window
/// stayed empty for ever, the panel said "no clips", and the compound clip drawing it was
/// transparent — with the CLI as the only door. The panel HAD an empty state and a refresh
/// button, which is exactly the shape that reads as finished.
ProjectSequenceTimeline sequenceWith({required bool textTrack}) {
  return ProjectSequenceTimeline(
    projectId: 'project',
    projectInstanceId: 'instance',
    projectRevision: 1,
    sequenceId: 'sequence',
    name: 'Shot',
    tracks: [
      if (textTrack)
        const ProjectSequenceTrack(
          trackId: 'track-text',
          kind: ProjectTimelineTrackKind.text,
          state: ProjectTimelineTrackState.defaults,
          clips: [],
        ),
    ],
  );
}

Widget host({
  required ProjectSequenceTimeline sequence,
  Future<void> Function(ProjectSequenceTitleTarget)? onAskTitle,
}) {
  return MaterialApp(
    home: Scaffold(
      body: SequenceContentsPanel(
        sequence: sequence,
        onRefresh: () {},
        onClose: () {},
        onAddTrack: (_) {},
        onAskTitle: onAskTitle,
      ),
    ),
  );
}

void main() {
  testWidgets('a text track offers a way to add a title to it', (tester) async {
    ProjectSequenceTitleTarget? asked;
    await tester.pumpWidget(
      host(
        sequence: sequenceWith(textTrack: true),
        onAskTitle: (target) async => asked = target,
      ),
    );

    final button = find.byKey(const ValueKey('sequence-insert-title'));
    expect(button, findsOneWidget, reason: 'a text track can hold a title');

    await tester.tap(button);
    await tester.pump();

    expect(asked, isNotNull, reason: 'the button must reach the callback');
    expect(
      asked!.trackId,
      'track-text',
      reason: 'the title goes on the text track',
    );
  });

  testWidgets('a sequence with no text track offers no title button', (
    tester,
  ) async {
    // Absent rather than disabled: a disabled button whose reason has to be guessed is
    // worse than a button that is not there beside the three that make a track.
    await tester.pumpWidget(
      host(sequence: sequenceWith(textTrack: false), onAskTitle: (_) async {}),
    );

    expect(
      find.byKey(const ValueKey('sequence-insert-title')),
      findsNothing,
      reason: 'there is nowhere to put a title, so the offer is absent',
    );
    // And the way out is still on screen: the track buttons are what creates one.
    expect(
      find.byKey(const ValueKey('sequence-add-text-track')),
      findsOneWidget,
    );
  });

  testWidgets(
    'a title appended to a filled sequence starts after what is there',
    (tester) async {
      // Starting at zero would land on top of the clip already there and be refused as an
      // overlap — a button that disappears the moment the sequence has content.
      ProjectSequenceTitleTarget? asked;
      final sequence = ProjectSequenceTimeline(
        projectId: 'project',
        projectInstanceId: 'instance',
        projectRevision: 1,
        sequenceId: 'sequence',
        name: 'Shot',
        // No `const`: `ProjectRationalTime` holds a `BigInt`, so a const literal cannot
        // carry one. The list is built at run time for that reason and not by preference.
        tracks: [
          ProjectSequenceTrack(
            trackId: 'track-text',
            kind: ProjectTimelineTrackKind.text,
            state: ProjectTimelineTrackState.defaults,
            clips: [
              ProjectTimelineClip(
                clipId: 'clip-1',
                contentKind: ProjectTimelineClipContentKind.text,
                timelineStart: ProjectRationalTime(BigInt.zero, 1),
                timelineDuration: ProjectRationalTime(BigInt.from(3), 1),
              ),
            ],
          ),
        ],
      );
      await tester.pumpWidget(
        host(sequence: sequence, onAskTitle: (target) async => asked = target),
      );

      await tester.tap(find.byKey(const ValueKey('sequence-insert-title')));
      await tester.pump();

      expect(asked, isNotNull);
      expect(
        asked!.timelineStart.compareTo(ProjectRationalTime(BigInt.from(3), 1)),
        0,
        reason: 'a title appended after a three-second clip starts at three seconds',
      );
    },
  );
}
