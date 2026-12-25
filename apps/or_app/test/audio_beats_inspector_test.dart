import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/editor_inspector_panel.dart';

ProjectReadModel _view() => ProjectReadModel(
  projectId: 'project-1',
  projectInstanceId: 'instance-1',
  revision: BigInt.one,
  name: 'Project',
  dirty: false,
  descriptorPath: '/tmp/project.orproj',
);

class _Session implements ProjectSessionHandle {}

class _Gateway implements ProjectGateway {
  @override
  Future<ProjectTimelineAudioSettings> getTimelineClipAudioSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async => ProjectTimelineAudioSettings(
    gainMilliDecibels: 0,
    panBasisPoints: 0,
    fadeIn: ProjectRationalTime(BigInt.zero, 1),
    fadeOut: ProjectRationalTime(BigInt.zero, 1),
    noiseReductionDecibels: 0,
  );

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

ProjectTimelineClip _clip() => ProjectTimelineClip(
  clipId: 'clip-1',
  mediaId: 'media-1',
  hasAudio: true,
  timelineStart: ProjectRationalTime(BigInt.zero, 1),
  timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
);

void main() {
  testWidgets('an audio clip can reach and trigger the BEATS detector', (
    tester,
  ) async {
    final calls = <String>[];
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData.dark(),
        home: Scaffold(
          body: SizedBox(
            width: 360,
            height: 900,
            child: EditorInspectorPanel(
              isProjectWorkspace: true,
              project: _view(),
              gateway: _Gateway(),
              session: _Session(),
              trackId: 'track-1',
              clipId: 'clip-1',
              clip: _clip(),
              isVisualTrack: false,
              isAudioTrack: true,
              trackLocked: false,
              busy: false,
              onUpdate: (project, track, clip, settings) async => null,
              onUpdateAudio: (project, track, clip, settings) async => null,
              onDetectBeats:
                  (
                    project,
                    mediaId,
                    timelineOffset,
                    detector,
                    addMarkers,
                  ) async {
                    calls.add('$mediaId:$detector:$addMarkers');
                    return project;
                  },
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final detect = find.byKey(
      const ValueKey('inspector-detect-beats'),
      skipOffstage: false,
    );
    for (var step = 0; step < 40 && detect.evaluate().isEmpty; step++) {
      await tester.drag(find.byType(ListView).first, const Offset(0, -300));
      await tester.pump();
    }
    expect(detect, findsOneWidget);
    await tester.ensureVisible(detect);
    await tester.pumpAndSettle();
    await tester.tap(detect);
    await tester.pumpAndSettle();
    expect(calls, ['media-1:beat-this:true']);
    expect(tester.takeException(), isNull);
  });
}
