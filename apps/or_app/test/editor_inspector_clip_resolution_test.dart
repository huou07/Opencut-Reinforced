import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/editor_inspector_panel.dart';

ProjectReadModel _view(int revision) => ProjectReadModel(
  projectId: 'project-1',
  projectInstanceId: 'instance-1',
  revision: BigInt.from(revision),
  name: 'Project',
  dirty: false,
  descriptorPath: '/tmp/project.orproj',
);

class _Session implements ProjectSessionHandle {}

class _Gateway implements ProjectGateway {
  int audioReads = 0;
  int visualReads = 0;
  int noise = 12;

  @override
  Future<ProjectTimelineVisualSettings> getTimelineClipVisualSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async {
    visualReads++;
    return ProjectTimelineVisualSettings.identity;
  }

  @override
  Future<ProjectTimelineAudioSettings> getTimelineClipAudioSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async {
    audioReads++;
    return ProjectTimelineAudioSettings(
      gainMilliDecibels: 0,
      panBasisPoints: 0,
      fadeIn: ProjectRationalTime(BigInt.zero, 1),
      fadeOut: ProjectRationalTime(BigInt.zero, 1),
      noiseReductionDecibels: noise,
    );
  }

  @override
  Future<ProjectClipAnimation> getTimelineClipAnimation(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async => ProjectClipAnimation.empty;

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

ProjectTimelineClip _clip() => ProjectTimelineClip(
  clipId: 'clip-1',
  hasAudio: true,
  timelineStart: ProjectRationalTime(BigInt.zero, 1),
  timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
);

Future<void> _mount(
  WidgetTester tester,
  _Gateway gateway, {
  required int revision,
  ProjectTimelineClip? clip,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: ThemeData.dark(),
      home: Scaffold(
        body: SizedBox(
          width: 360,
          height: 900,
          child: EditorInspectorPanel(
            isProjectWorkspace: true,
            project: _view(revision),
            gateway: gateway,
            session: _Session(),
            trackId: 'track-1',
            clipId: 'clip-1',
            clip: clip,
            isVisualTrack: true,
            isAudioTrack: false,
            trackLocked: false,
            busy: false,
            onUpdate: (project, track, clip, settings) async => null,
            onUpdateAudio: (project, track, clip, settings) async => null,
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a clip that resolves after its page only draws fresh audio', (
    tester,
  ) async {
    final gateway = _Gateway();
    // The shell first holds revision 5 while the clip page still says 4, so the
    // clip does not resolve; then the page catches up and the clip arrives with
    // NO revision change.
    await _mount(tester, gateway, revision: 5);
    expect(gateway.audioReads, 0, reason: 'no resolved clip, no audio read');
    gateway.noise = 0;
    await _mount(tester, gateway, revision: 5, clip: _clip());
    expect(gateway.audioReads, 1, reason: 'the resolved clip is read once');
    final controller = find.byKey(const ValueKey('inspector-scroll'));
    for (var step = 0; step < 30; step++) {
      await tester.drag(controller, const Offset(0, -300));
      await tester.pump();
    }
    await tester.pumpAndSettle();
    final field = find.byKey(
      const ValueKey('inspector-audio-noise_reduction_db'),
      skipOffstage: false,
    );
    expect(
      tester.widget<TextField>(field).controller!.text,
      '0',
      reason:
          'the row is drawn from the clip, so its value has to be re-read when '
          'the clip arrives, not left at the number the previous clip had',
    );
    expect(tester.takeException(), isNull);
  });
}
