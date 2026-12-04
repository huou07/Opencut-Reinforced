import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/sequence_contents_panel.dart';

/// A clip inside a sequence can be MOVED and TRIMMED from the panel.
///
/// Before this, the contents panel could add a track, put a title in, and take a clip out —
/// but not move or trim one. A person could see a shot's contents and change almost nothing
/// about them, which reads as a read-only panel with two buttons rather than as an editor.
ProjectSequenceTimeline sequenceWithOneClip() {
  return ProjectSequenceTimeline(
    projectId: 'project',
    projectInstanceId: 'instance',
    projectRevision: 1,
    sequenceId: 'outer',
    name: 'Outer',
    tracks: [
      ProjectSequenceTrack(
        trackId: 'track-text',
        kind: ProjectTimelineTrackKind.text,
        state: ProjectTimelineTrackState.defaults,
        clips: [
          ProjectTimelineClip(
            clipId: 'clip-1',
            contentKind: ProjectTimelineClipContentKind.text,
            text: 'A line',
            playbackRate: const ProjectRationalRate(1, 1),
            timelineStart: ProjectRationalTime(BigInt.from(2), 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      ),
    ],
  );
}

Widget host({
  Future<void> Function(ProjectSequenceClipTarget)? onAskMove,
  void Function(ProjectSequenceClipTarget, String)? onTrimClip,
}) {
  return MaterialApp(
    home: Scaffold(
      body: SequenceContentsPanel(
        sequence: sequenceWithOneClip(),
        onRefresh: () {},
        onClose: () {},
        onAddTrack: (_) {},
        onAskMove: onAskMove,
        onTrimClip: onTrimClip,
      ),
    ),
  );
}

void main() {
  testWidgets('the row offers a move and two trims', (tester) async {
    await tester.pumpWidget(
      host(onAskMove: (_) async {}, onTrimClip: (_, _) {}),
    );
    expect(
      find.byKey(const ValueKey('sequence-move-track-text-clip-1')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('sequence-trim-in-track-text-clip-1')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('sequence-trim-out-track-text-clip-1')),
      findsOneWidget,
    );
  });

  testWidgets('moving a clip names the clip and its current start', (
    tester,
  ) async {
    ProjectSequenceClipTarget? asked;
    await tester.pumpWidget(
      host(onAskMove: (target) async => asked = target, onTrimClip: (_, _) {}),
    );
    await tester.tap(
      find.byKey(const ValueKey('sequence-move-track-text-clip-1')),
    );
    await tester.pumpAndSettle();
    expect(asked, isNotNull);
    expect(asked!.clipId, 'clip-1');
    expect(asked!.trackId, 'track-text');
    expect(
      asked!.timelineStart,
      ProjectRationalTime(BigInt.from(2), 1),
      reason: 'the dialog starts where the clip already is',
    );
  });

  testWidgets('trimming names which edge', (tester) async {
    final edges = <String>[];
    await tester.pumpWidget(
      host(onAskMove: (_) async {}, onTrimClip: (_, edge) => edges.add(edge)),
    );
    await tester.tap(
      find.byKey(const ValueKey('sequence-trim-in-track-text-clip-1')),
    );
    await tester.tap(
      find.byKey(const ValueKey('sequence-trim-out-track-text-clip-1')),
    );
    await tester.pumpAndSettle();
    // The engine's own words for the edges, because the callback forwards them straight to
    // `TimelineTrimEdge`, whose serde names these are.
    expect(edges, <String>['start', 'end']);
  });

  testWidgets('with no session the controls are absent, not inert', (
    tester,
  ) async {
    await tester.pumpWidget(host());
    expect(
      find.byKey(const ValueKey('sequence-move-track-text-clip-1')),
      findsNothing,
    );
    expect(
      find.byKey(const ValueKey('sequence-trim-in-track-text-clip-1')),
      findsNothing,
    );
  });
}
