import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/shell/export_flow.dart';
import 'package:or_app/support/timeline_layers.dart';

ProjectTimelineTrack track(String id, ProjectTimelineTrackKind kind) =>
    ProjectTimelineTrack(trackId: id, kind: kind, clipCount: 0);

void main() {
  group('track layer mapping', () {
    test(
      'visual tracks are numbered from 1 and audio tracks have no layer',
      () {
        final tracks = [
          track('v1', ProjectTimelineTrackKind.video),
          track('a1', ProjectTimelineTrackKind.audio),
          track('t1', ProjectTimelineTrackKind.text),
          track('c1', ProjectTimelineTrackKind.caption),
          track('a2', ProjectTimelineTrackKind.audio),
        ];
        expect(timelineTrackLayerNumber(tracks, 'v1'), 1);
        expect(timelineTrackLayerNumber(tracks, 'a1'), isNull);
        expect(timelineTrackLayerNumber(tracks, 't1'), 2);
        expect(timelineTrackLayerNumber(tracks, 'c1'), 3);
        expect(timelineTrackLayerNumber(tracks, 'a2'), isNull);
        expect(timelineLayerCount(tracks), 3);
        expect(timelineTrackHasLayer(ProjectTimelineTrackKind.video), isTrue);
        expect(timelineTrackHasLayer(ProjectTimelineTrackKind.text), isTrue);
        expect(timelineTrackHasLayer(ProjectTimelineTrackKind.caption), isTrue);
        expect(timelineTrackHasLayer(ProjectTimelineTrackKind.audio), isFalse);
      },
    );

    test(
      'raising or lowering swaps with the adjacent visual track across audio',
      () {
        final tracks = [
          track('v1', ProjectTimelineTrackKind.video),
          track('a1', ProjectTimelineTrackKind.audio),
          track('v2', ProjectTimelineTrackKind.video),
        ];
        expect(timelineTrackLayerTargetIndex(tracks, 'v1', 1), 2);
        expect(timelineTrackLayerTargetIndex(tracks, 'v1', -1), isNull);
        expect(timelineTrackLayerTargetIndex(tracks, 'v2', -1), 0);
        expect(timelineTrackLayerTargetIndex(tracks, 'v2', 1), isNull);
        expect(timelineTrackLayerTargetIndex(tracks, 'a1', 1), isNull);
        expect(timelineTrackLayerTargetIndex(tracks, 'a1', -1), isNull);
      },
    );

    test('layer moves follow the backend 0-based global track index', () {
      final tracks = [
        track('v1', ProjectTimelineTrackKind.video),
        track('a1', ProjectTimelineTrackKind.audio),
        track('v2', ProjectTimelineTrackKind.video),
      ];
      final moved = timelineTracksMoved(tracks, 'v1', 2);
      expect(moved.map((item) => item.trackId), ['a1', 'v2', 'v1']);
      expect(timelineTrackLayerNumber(moved, 'v2'), 1);
      expect(timelineTrackLayerNumber(moved, 'v1'), 2);
      expect(timelineTrackLayerNumber(moved, 'a1'), isNull);
    });
  });

  group('export frame progress', () {
    ProjectExportJob job({
      required bool succeeded,
      required String state,
      BigInt? completed,
      BigInt? total,
    }) => ProjectExportJob(
      succeeded: succeeded,
      errorCode: '',
      message: '',
      jobId: 'job-1',
      state: state,
      progressCompleted: completed,
      progressTotal: total,
    );

    test('preparing with no total yet never shows NaN or divides by zero', () {
      final preparing = ExportProgress.fromJob(
        job(succeeded: true, state: 'running', completed: BigInt.zero),
      );
      expect(preparing.phase, ExportProgressPhase.preparing);
      expect(preparing.isPreparing, isTrue);
      expect(preparing.fraction, isNull);
      expect(preparing.percent, isNull);
      expect(preparing.compactLabel, '0/...');
      expect(preparing.fullLabel, 'Preparing…');
      expect(preparing.showsFrameBadge, isTrue);
    });

    test('running reports current/total and a matching percentage', () {
      final running = ExportProgress.fromJob(
        job(
          succeeded: true,
          state: 'running',
          completed: BigInt.from(120),
          total: BigInt.from(300),
        ),
      );
      expect(running.phase, ExportProgressPhase.running);
      expect(running.compactLabel, '120/300');
      expect(running.fullLabel, '120 / 300 frames · 40%');
      expect(running.fraction, 0.4);
      expect(running.percent, 40);
      expect(running.showsFrameBadge, isTrue);
    });

    test('completed shows total/total', () {
      final completed = ExportProgress.fromJob(
        job(
          succeeded: true,
          state: 'succeeded',
          completed: BigInt.from(300),
          total: BigInt.from(300),
        ),
      );
      expect(completed.phase, ExportProgressPhase.completed);
      expect(completed.compactLabel, '300/300');
      expect(completed.fullLabel, '300 / 300 frames · 100%');
      expect(completed.showsFrameBadge, isTrue);
    });

    test('failed and cancelled drop the frame badge for the status path', () {
      final failed = ExportProgress.fromJob(
        job(
          succeeded: false,
          state: 'failed',
          completed: BigInt.from(12),
          total: BigInt.from(300),
        ),
      );
      expect(failed.phase, ExportProgressPhase.failed);
      expect(failed.showsFrameBadge, isFalse);

      final cancelled = ExportProgress.fromJob(
        job(succeeded: true, state: 'cancelled'),
      );
      expect(cancelled.phase, ExportProgressPhase.cancelled);
      expect(cancelled.showsFrameBadge, isFalse);
    });
  });
}
