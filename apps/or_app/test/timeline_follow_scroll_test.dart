import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/editor_timeline_panel.dart';

ProjectReadModel _project(BigInt revision) => ProjectReadModel(
  projectId: 'project-follow',
  projectInstanceId: 'instance-follow',
  revision: revision,
  name: 'Follow',
  dirty: false,
  descriptorPath: '/tmp/follow.orproj',
);

ProjectRationalTime _seconds(num value) =>
    ProjectRationalTime(BigInt.from((value * 1000).round()), 1000);

ProjectPreviewState _preview({
  required num position,
  required bool playing,
  num end = 120,
}) => ProjectPreviewState(
  position: _seconds(position),
  presentedTime: _seconds(position),
  contentEnd: _seconds(end),
  sequenceFrameRate: const ProjectRationalRate(24, 1),
  playing: playing,
  generation: BigInt.zero,
  frameSequence: BigInt.zero,
  width: 640,
  height: 360,
);

ProjectTimelineTracks _tracks(BigInt revision) => ProjectTimelineTracks(
  projectId: 'project-follow',
  projectInstanceId: 'instance-follow',
  projectRevision: revision,
  items: const [
    ProjectTimelineTrack(
      trackId: 'track-1',
      kind: ProjectTimelineTrackKind.video,
      clipCount: 1,
    ),
  ],
);

Map<String, ProjectTimelineClipPage> _pages(BigInt revision) => {
  'track-1': ProjectTimelineClipPage(
    projectId: 'project-follow',
    projectInstanceId: 'instance-follow',
    projectRevision: revision,
    trackId: 'track-1',
    items: [
      ProjectTimelineClip(
        clipId: 'clip-1',
        mediaId: 'media-1',
        timelineStart: ProjectRationalTime(BigInt.zero, 1),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        timelineDuration: ProjectRationalTime(BigInt.from(5), 1),
      ),
    ],
    totalCount: 1,
    offset: 0,
    limit: 100,
    nextOffset: null,
  ),
};

Widget _panel({
  required GlobalKey<EditorTimelinePanelState> key,
  required ProjectReadModel project,
  required ValueListenable<ProjectPreviewState?> preview,
  required bool compact,
  ValueListenable<bool>? followSuppressed,
}) => MaterialApp(
  theme: OrTheme.dark,
  home: Scaffold(
    body: SizedBox(
      width: double.infinity,
      height: 520,
      child: EditorTimelinePanel(
        key: key,
        compact: compact,
        previewState: preview,
        followPlayheadSuppressed: followSuppressed,
        isProjectWorkspace: true,
        project: project,
        tracks: _tracks(project.revision),
        clipPages: _pages(project.revision),
        markerPage: null,
        loadingMoreTracks: const <String>{},
        loadingMoreMarkers: false,
        loading: false,
        error: null,
        busy: false,
        onImportMedia: null,
        onAddVideoTrack: null,
        onAddAudioTrack: null,
        onAddTextTrack: null,
        onAddCaptionTrack: null,
        onRemoveTrack: null,
        onSetTrackState: null,
        onCreateBus: null,
        onMoveTrack: null,
        onLoadMore: null,
        onLoadMoreMarkers: null,
        onRefresh: null,
        onMoveClip: null,
        onDuplicateClip: null,
        onResolveSnap: null,
        onDeleteClip: null,
        onTrimClip: null,
        onSplitClip: null,
        onSlipClip: null,
        onRollClip: null,
        onSlideClip: null,
        onRippleDeleteClip: null,
        onUpdateTextClip: null,
        onMoveMarker: null,
        onRenameMarker: null,
        onDeleteMarker: null,
        snapEnabled: true,
        onTimelineEditError: (_) {},
        mediaItems: const [],
        mediaPreviews: const {},
        onAddMediaToTimeline: null,
      ),
    ),
  ),
);

Future<void> _setViewport(WidgetTester tester, Size size) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
}

void main() {
  testWidgets(
    'a revision change and transient null preview keep timeline scroll and playhead',
    (tester) async {
      await _setViewport(tester, const Size(1280, 720));
      final preview = ValueNotifier<ProjectPreviewState?>(
        _preview(position: 20, playing: false),
      );
      addTearDown(preview.dispose);
      final key = GlobalKey<EditorTimelinePanelState>();
      await tester.pumpWidget(
        _panel(
          key: key,
          project: _project(BigInt.one),
          preview: preview,
          compact: false,
        ),
      );
      await tester.pumpAndSettle();
      final panel = key.currentState!;
      panel.restoreView(zoom: 1, scrollPixels: 3000);
      await tester.pumpAndSettle();
      final beforeOffset = panel.timelineScrollPixels;
      expect(beforeOffset, closeTo(3000, 2));
      expect(panel.playheadTime, _seconds(20));

      // Simulate a transform commit: new revision plus the old parent bug's
      // transient preview null and then the same playhead snapshot.
      preview.value = null;
      await tester.pumpWidget(
        _panel(
          key: key,
          project: _project(BigInt.two),
          preview: preview,
          compact: false,
        ),
      );
      await tester.pump();
      expect(
        panel.timelineScrollPixels,
        closeTo(beforeOffset, 0.5),
        reason: 'a revision refresh must not clamp the horizontal scroll',
      );
      expect(
        panel.playheadTime,
        _seconds(20),
        reason: 'playhead must not blank on a revision change',
      );

      preview.value = _preview(position: 20, playing: false);
      await tester.pump();
      expect(panel.timelineScrollPixels, closeTo(beforeOffset, 0.5));
      expect(panel.playheadTime, _seconds(20));

      // A paused edit/revision with a different transform does not follow.
      preview.value = _preview(position: 60, playing: false);
      await tester.pump();
      expect(
        panel.timelineScrollPixels,
        closeTo(beforeOffset, 0.5),
        reason: 'paused preview updates must never move the timeline',
      );
    },
  );

  testWidgets('timeline follows a playing playhead and stops on pause', (
    tester,
  ) async {
    await _setViewport(tester, const Size(1280, 720));
    final preview = ValueNotifier<ProjectPreviewState?>(
      _preview(position: 2, playing: true),
    );
    addTearDown(preview.dispose);
    final key = GlobalKey<EditorTimelinePanelState>();
    await tester.pumpWidget(
      _panel(
        key: key,
        project: _project(BigInt.one),
        preview: preview,
        compact: false,
      ),
    );
    await tester.pumpAndSettle();
    final panel = key.currentState!;
    expect(panel.timelineScrollPixels, 0);

    // Advance past the right trigger and keep ticking like preview playback.
    for (var step = 0; step < 40; step++) {
      preview.value = _preview(position: 15 + step * 0.15, playing: true);
      await tester.pump(const Duration(milliseconds: 16));
    }
    final followed = panel.timelineScrollPixels;
    expect(followed, greaterThan(0));
    final playheadPixels =
        panel.playheadTime!.secondsForDisplay * panel.timelineZoom * 64;
    // The follow keeps the playhead comfortably inside the viewport, near its
    // right anchor rather than dragging the content by a whole page.
    expect(playheadPixels - followed, lessThan(1280));

    // Pause: moving the position must not scroll the timeline any more.
    preview.value = _preview(position: 15.5, playing: false);
    await tester.pump();
    final pausedOffset = panel.timelineScrollPixels;
    preview.value = _preview(position: 90, playing: false);
    await tester.pump();
    expect(panel.timelineScrollPixels, closeTo(pausedOffset, 0.5));
  });

  testWidgets('canvas transform editing suppresses follow while playing', (
    tester,
  ) async {
    await _setViewport(tester, const Size(1280, 720));
    final preview = ValueNotifier<ProjectPreviewState?>(
      _preview(position: 2, playing: true),
    );
    final suppressed = ValueNotifier<bool>(true);
    addTearDown(preview.dispose);
    addTearDown(suppressed.dispose);
    final key = GlobalKey<EditorTimelinePanelState>();
    await tester.pumpWidget(
      _panel(
        key: key,
        project: _project(BigInt.one),
        preview: preview,
        compact: false,
        followSuppressed: suppressed,
      ),
    );
    await tester.pumpAndSettle();
    final panel = key.currentState!;
    for (var step = 0; step < 30; step++) {
      preview.value = _preview(position: 15 + step * 0.2, playing: true);
      await tester.pump(const Duration(milliseconds: 16));
    }
    expect(panel.timelineScrollPixels, 0);
    suppressed.value = false;
    for (var step = 0; step < 20; step++) {
      preview.value = _preview(position: 21 + step * 0.2, playing: true);
      await tester.pump(const Duration(milliseconds: 16));
    }
    expect(panel.timelineScrollPixels, greaterThan(0));
  });

  testWidgets('follow works on mobile portrait where the header is pills', (
    tester,
  ) async {
    await _setViewport(tester, const Size(390, 760));
    final preview = ValueNotifier<ProjectPreviewState?>(
      _preview(position: 2, playing: true),
    );
    addTearDown(preview.dispose);
    final key = GlobalKey<EditorTimelinePanelState>();
    await tester.pumpWidget(
      _panel(
        key: key,
        project: _project(BigInt.one),
        preview: preview,
        compact: true,
      ),
    );
    await tester.pumpAndSettle();
    final panel = key.currentState!;
    for (var step = 0; step < 40; step++) {
      preview.value = _preview(position: 7 + step * 0.05, playing: true);
      await tester.pump(const Duration(milliseconds: 16));
    }
    final offset = panel.timelineScrollPixels;
    expect(offset, greaterThan(0));
    final playheadX =
        panel.playheadTime!.secondsForDisplay * panel.timelineZoom * 64;
    expect(playheadX - offset, inInclusiveRange(0, 390));
  });
}
