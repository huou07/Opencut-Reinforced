import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/timeline_edit_target.dart';
import 'package:or_app/screens/timeline_sequence_view.dart';

ProjectSequenceTimeline sequenceWith({
  required List<ProjectSequenceTrack> tracks,
  List<ProjectTimelineMarker> markers = const [],
}) => ProjectSequenceTimeline(
  projectId: 'project-1',
  projectInstanceId: 'instance-1',
  projectRevision: 7,
  sequenceId: 'sequence-1',
  name: 'Shot A',
  tracks: tracks,
  markers: markers,
);

ProjectSequenceTrack track(String id, List<ProjectTimelineClip> clips) =>
    ProjectSequenceTrack(
      trackId: id,
      kind: ProjectTimelineTrackKind.video,
      state: const ProjectTimelineTrackState(
        locked: false,
        visible: true,
        muted: false,
        solo: false,
      ),
      clips: clips,
    );

ProjectTimelineClip clip(String id, {String sequenceId = ''}) =>
    ProjectTimelineClip(
      clipId: id,
      contentKind: sequenceId.isEmpty
          ? ProjectTimelineClipContentKind.text
          : ProjectTimelineClipContentKind.compound,
      sequenceId: sequenceId.isEmpty ? null : sequenceId,
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.one, 1),
    );

void main() {
  group('a sequence reshaped for the panel', () {
    test('every track becomes a row and a complete page', () {
      final view = SequenceTimelineView.of(
        sequenceWith(
          tracks: [
            track('track-a', [clip('clip-1'), clip('clip-2')]),
            track('track-b', const []),
          ],
        ),
      );

      expect(view.tracks.items.map((row) => row.trackId), [
        'track-a',
        'track-b',
      ]);
      expect(view.tracks.items.first.clipCount, 2);
      expect(view.tracks.items.last.clipCount, 0);

      final page = view.clipPages['track-a']!;
      expect(page.items.length, 2);
      // COMPLETE, not paged: a sequence arrives in one answer, so a "load more" row would
      // have nothing to fetch.
      expect(page.totalCount, page.items.length);
      expect(page.nextOffset, isNull);
    });

    test(
      'an empty track still gets a page, so the panel draws an empty row',
      () {
        final view = SequenceTimelineView.of(
          sequenceWith(tracks: [track('track-a', const [])]),
        );
        final page = view.clipPages['track-a']!;
        expect(page.items, isEmpty);
        expect(page.totalCount, 0);
        expect(page.nextOffset, isNull);
      },
    );

    test('the project identity travels through rather than being invented', () {
      final view = SequenceTimelineView.of(
        sequenceWith(tracks: [track('track-a', const [])]),
      );
      expect(view.tracks.projectId, 'project-1');
      expect(view.tracks.projectInstanceId, 'instance-1');
      expect(view.tracks.projectRevision, BigInt.from(7));
      expect(view.clipPages['track-a']!.projectRevision, BigInt.from(7));
    });

    test('a sequence carries its own markers and no buses', () {
      final view = SequenceTimelineView.of(
        sequenceWith(
          tracks: [track('track-a', const [])],
          markers: [
            ProjectTimelineMarker(
              markerId: 'marker-1',
              timelineTime: ProjectRationalTime(BigInt.from(2), 1),
              label: 'Beat',
            ),
          ],
        ),
      );
      // A MARKER is allowed inside a sequence — `timeline.marker.add` is one of the verbs a
      // sequence may run — and this lane used to assert the opposite, on the strength of a
      // comment about a type that does not exist in this tree. A marker the sequence holds is
      // drawn at that level.
      expect(view.markerPage, isNotNull);
      expect(view.markerPage!.items.map((marker) => marker.label), ['Beat']);
      // Buses are the OTHER half and are genuinely absent: the flattening ignores a held
      // timeline's routing, so the engine refuses one that states it. That absence is what
      // the lane was for, and it is still asserted.
      expect(view.tracks.buses, isEmpty);
    });

    test(
      'a sequence with no markers answers an empty page rather than nothing',
      () {
        final view = SequenceTimelineView.of(
          sequenceWith(tracks: [track('track-a', const [])]),
        );
        // Empty is a real ANSWER ("this sequence holds none"), distinct from "this level does
        // not have markers": the panel draws the control either way, and a null page would make
        // it hide the control it just gained.
        expect(view.markerPage, isNotNull);
        expect(view.markerPage!.items, isEmpty);
        expect(view.markerPage!.nextOffset, isNull);
      },
    );
  });

  group('the target implied by what the screen is showing', () {
    test('no open sequence means the root timeline', () {
      // The ONE rule the drill-in rests on: the scope is derived from the fact that decides
      // it, so there is no stored target that can fall out of step with the screen.
      expect(editTargetFor(null).isRoot, isTrue);
      expect(editTargetFor(null).sequenceId, isNull);
    });

    test('an open sequence means that sequence, named', () {
      final target = editTargetFor(
        ProjectSequenceTimeline(
          projectId: 'project-1',
          projectInstanceId: 'instance-1',
          projectRevision: 0,
          sequenceId: 'sequence-a',
          name: 'Shot',
          tracks: const [],
        ),
      );
      expect(target.isRoot, isFalse);
      expect(target.sequenceId, 'sequence-a');
    });

    test('two different open sequences give two different targets', () {
      // What a bool could not express, and why a scope is a value: an edit aimed at one
      // shot must not be accepted by a panel showing another.
      ProjectSequenceTimeline open(String id) => ProjectSequenceTimeline(
        projectId: 'project-1',
        projectInstanceId: 'instance-1',
        projectRevision: 0,
        sequenceId: id,
        name: id,
        tracks: const [],
      );
      expect(editTargetFor(open('a')), isNot(editTargetFor(open('b'))));
      expect(editTargetFor(open('a')), editTargetFor(open('a')));
    });
  });

  group('a timeline edit target', () {
    test('root names no sequence and a sequence names its own', () {
      expect(TimelineEditTarget.root.isRoot, isTrue);
      expect(TimelineEditTarget.root.sequenceId, isNull);
      const target = TimelineEditTargetSequence('sequence-1');
      expect(target.isRoot, isFalse);
      expect(target.sequenceId, 'sequence-1');
    });

    test('two sequence targets differ when their sequences do', () {
      // The reason a scope is a VALUE and not a bool: an edit aimed at one shot must not be
      // accepted by a panel showing another.
      expect(
        const TimelineEditTargetSequence('a'),
        isNot(const TimelineEditTargetSequence('b')),
      );
      expect(
        const TimelineEditTargetSequence('a'),
        const TimelineEditTargetSequence('a'),
      );
    });
  });
}
