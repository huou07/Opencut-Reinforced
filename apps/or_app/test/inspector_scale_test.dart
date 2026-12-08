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
          width: 304,
          height: 760,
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

/// Scrolls the inspector from top to bottom at a phone's width and a 200 % text
/// setting, collecting every overflow it raises.
///
/// The inspector is the densest surface in the app: its own sections stack a
/// heading, a value and a button on one row, and each of those rows was measured
/// only at the default text size. Sweeping it at 200 % found four rows that drew
/// their words past the panel's edge (measured 2026-12-07 at 304 px wide):
/// `A RenderFlex overflowed by 31 pixels on the right.` on the COLOUR WHEELS
/// header, `… by 49 pixels` on each of the four curve editors' footers, and
/// `… by 47 pixels` on the saved-looks header — every one of them a `Row` that a
/// `Spacer` or an `Expanded` could not rescue.
Future<List<String>> _overflowsWhileScrolling(WidgetTester tester) async {
  final overflows = <String>[];
  final previous = FlutterError.onError;
  FlutterError.onError = (details) {
    final text = details.toString();
    final match = RegExp(r'overflowed by ([0-9.]+) pixels[^.]*')
        .firstMatch(text);
    if (match == null) return;
    final creator = text
        .split('\n')
        .firstWhere(
          (line) => line.contains('file:///home/huou07/Projects/OR/apps'),
          orElse: () => '',
        )
        .trim();
    overflows.add('${match.group(0)} @ $creator');
  };
  await _mount(tester, _Gateway(), revision: 1, clip: _clip());
  final scroll = find.byKey(const ValueKey('inspector-scroll'));
  for (var step = 0; step < 24; step++) {
    await tester.drag(scroll, const Offset(0, -400));
    await tester.pump();
  }
  FlutterError.onError = previous;
  tester.takeException();
  return overflows;
}

void main() {
  // 2.0 is the scale the accessibility guidance names most often, and it is the
  // one every lane in this file used to run at. 3.0 is the largest the platforms
  // offer, and a fixed height chosen at 2.0 fails there — that is exactly how the
  // compact bottom bar and the media panel were found (§140). These two scales
  // cover the ends a person can actually choose.
  for (final scale in <double>[2.0, 3.0]) {
    testWidgets('no inspector row draws past the panel at $scale text', (
      tester,
    ) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(304, 760);
      addTearDown(tester.view.reset);
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

      expect(await _overflowsWhileScrolling(tester), isEmpty);
    });
  }
}
