import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/sequence_contents_panel.dart';

ProjectSequenceTimeline _read({
  required String name,
  required List<ProjectSequenceTrack> tracks,
}) => ProjectSequenceTimeline(
  projectId: 'project',
  projectInstanceId: 'instance',
  projectRevision: 3,
  sequenceId: 'sequence-1',
  name: name,
  tracks: tracks,
);

ProjectSequenceTrack _track({
  required ProjectTimelineTrackKind kind,
  List<ProjectTimelineClip> clips = const [],
  bool locked = false,
}) => ProjectSequenceTrack(
  trackId: 'track-1',
  kind: kind,
  state: ProjectTimelineTrackState(
    locked: locked,
    visible: true,
    muted: false,
    solo: false,
  ),
  clips: clips,
);

ProjectTimelineClip _clip({
  String clipId = 'clip-1',
  ProjectTimelineClipContentKind kind = ProjectTimelineClipContentKind.media,
  String? mediaName,
  String? text,
  String? sequenceId,
  String? sequenceName,
  ProjectRationalTime? duration,
}) => ProjectTimelineClip(
  clipId: clipId,
  contentKind: kind,
  mediaName: mediaName,
  text: text,
  sequenceId: sequenceId,
  sequenceName: sequenceName,
  timelineStart: ProjectRationalTime(BigInt.zero, 1),
  timelineDuration: duration ?? ProjectRationalTime(BigInt.from(7), 2),
);

Future<void> _pump(WidgetTester tester, SequenceContentsPanel panel) =>
    tester.pumpWidget(MaterialApp(home: Scaffold(body: panel)));

void main() {
  testWidgets('the counts line states the shutter a camera would', (
    tester,
  ) async {
    // Two conversions answered the same question and disagreed: the output dialog
    // multiplied by 360/10 000 (360 degrees IS one frame interval) while this
    // panel divided by a hundred, so a 180 degree shutter — 5 000
    // ten-thousandths — was drawn as "50.0° shutter" on the very panel a person
    // opens to find out what shape their shot is. 5 000 was measured on Debian
    // through the real window before the fix.
    await _pump(
      tester,
      SequenceContentsPanel(
        sequence: ProjectSequenceTimeline(
          projectId: 'project',
          projectInstanceId: 'instance',
          projectRevision: 3,
          sequenceId: 'sequence-1',
          name: 'Shot A',
          tracks: const [],
          shutterBasisPoints: 5000,
        ),
        loading: false,
        error: null,
      ),
    );
    await tester.pump();
    final counts = tester.widget<Text>(
      find.byKey(const ValueKey('sequence-contents-counts')),
    );
    expect(counts.data, contains('180.0° shutter'));
    expect(counts.data, isNot(contains('50.0°')));

    // Zero is a CLOSED shutter rather than "0.0°", which reads like a setting
    // nobody made.
    await _pump(
      tester,
      SequenceContentsPanel(
        sequence: ProjectSequenceTimeline(
          projectId: 'project',
          projectInstanceId: 'instance',
          projectRevision: 3,
          sequenceId: 'sequence-1',
          name: 'Shot A',
          tracks: const [],
        ),
        loading: false,
        error: null,
      ),
    );
    await tester.pump();
    final closed = tester.widget<Text>(
      find.byKey(const ValueKey('sequence-contents-counts')),
    );
    expect(closed.data, contains('closed shutter'));
  });

  testWidgets('an empty sequence fits the room a phone leaves for it', (
    tester,
  ) async {
    // The empty state is a sentence plus three "Add … track" buttons inside an
    // Expanded. Measured 2026-12-07 at 320x440 with a 200 % text setting, the
    // panel had 265 px of body and the column inside it overflowed by 2 px —
    // cutting off the text-track button, which is the one that makes a title
    // possible.
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 440);
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            height: 297,
            child: SequenceContentsPanel(
              sequence: _read(name: 'Shot A', tracks: const []),
              loading: false,
              error: null,
              onAddTrack: (_) {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    expect(tester.takeException(), isNull);
    for (final kind in ['video', 'audio', 'text']) {
      expect(
        find.byKey(ValueKey('sequence-add-$kind-track'), skipOffstage: false),
        findsOneWidget,
        reason: 'the way to add a $kind track must still be drawn',
      );
    }
    // Drawn AND scrollable to: the scroll view above the empty state is what
    // makes the third button reachable when the three of them do not fit.
    expect(
      find.ancestor(
        of: find.byKey(const ValueKey('sequence-contents-empty')),
        matching: find.byType(SingleChildScrollView),
      ),
      findsOneWidget,
      reason: 'the empty state must scroll rather than clip its last button',
    );
  });

  testWidgets('a short panel drops its counts line, not its controls', (
    tester,
  ) async {
    // The header and the counts line are fixed rows above the Expanded track
    // list. At 1024x360 with a 200 % text setting the rail was given 114.6 px
    // and the column overflowed by 98 px, so the LIST the panel exists for was
    // pushed off the bottom. The counts line is the row that gives: the header
    // still names the sequence and still holds every action.
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 360);
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            height: 114.6,
            child: SequenceContentsPanel(
              sequence: _read(name: 'Shot A', tracks: const []),
              loading: false,
              error: null,
              onAddTrack: (_) {},
              onRemove: () {},
              onRename: () {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    expect(tester.takeException(), isNull);
    expect(
      find.byKey(const ValueKey('sequence-contents-counts')),
      findsNothing,
      reason: 'the counts line is the row that gives way',
    );
    expect(
      find.byKey(const ValueKey('sequence-contents-remove')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('sequence-contents-rename')),
      findsOneWidget,
    );
  });

  testWidgets('a sequence can be removed from the panel that is reading it', (
    tester,
  ) async {
    var removed = false;
    await _pump(
      tester,
      SequenceContentsPanel(
        sequence: _read(
          name: 'Shot A',
          tracks: [
            _track(kind: ProjectTimelineTrackKind.video, clips: [_clip()]),
          ],
        ),
        onRemove: () => removed = true,
      ),
    );
    expect(
      find.byKey(const ValueKey('sequence-contents-remove')),
      findsOneWidget,
      reason:
          'the engine could remove a sequence and the panel could not, so a '
          'shot made by mistake stayed in every picker',
    );
    await tester.tap(find.byKey(const ValueKey('sequence-contents-remove')));
    await tester.pumpAndSettle();
    expect(removed, isTrue);
  });

  testWidgets('no remove control is drawn when nobody can remove it', (
    tester,
  ) async {
    await _pump(
      tester,
      SequenceContentsPanel(
        sequence: _read(
          name: 'Shot A',
          tracks: [_track(kind: ProjectTimelineTrackKind.video)],
        ),
      ),
    );
    expect(
      find.byKey(const ValueKey('sequence-contents-remove')),
      findsNothing,
      reason:
          'a control that cannot act is absorbed by the eye and teaches '
          'people not to trust the row',
    );
  });

  testWidgets('a clip is named by its file, never by its media id', (
    tester,
  ) async {
    await _pump(
      tester,
      SequenceContentsPanel(
        sequence: _read(
          name: 'Shot',
          tracks: [
            _track(
              kind: ProjectTimelineTrackKind.video,
              clips: [_clip(mediaName: 'mo1.wav')],
            ),
          ],
        ),
      ),
    );
    // The defect this lane exists for: a media id is an internal identifier and a
    // timeline that drew one would be unreadable. `media_name` exists to stop that.
    expect(find.text('mo1.wav'), findsOneWidget);
    expect(find.textContaining('clip-1'), findsNothing);
  });

  testWidgets('a title shows the words a person wrote', (tester) async {
    await _pump(
      tester,
      SequenceContentsPanel(
        sequence: _read(
          name: 'Shot',
          tracks: [
            _track(
              kind: ProjectTimelineTrackKind.text,
              clips: [
                _clip(
                  kind: ProjectTimelineClipContentKind.text,
                  text: 'Opening line\nsecond line',
                ),
              ],
            ),
          ],
        ),
      ),
    );
    expect(find.text('Opening line'), findsOneWidget);
  });

  testWidgets('an empty sequence says so rather than drawing a blank panel', (
    tester,
  ) async {
    await _pump(
      tester,
      SequenceContentsPanel(
        sequence: _read(name: 'Shot', tracks: const []),
      ),
    );
    // A person who placed a compound clip of nothing should learn it here, not from a
    // frame that draws transparent.
    expect(
      find.byKey(const ValueKey('sequence-contents-empty')),
      findsOneWidget,
    );
  });

  testWidgets('the counts say how much the sequence holds', (tester) async {
    await _pump(
      tester,
      SequenceContentsPanel(
        sequence: _read(
          name: 'Title shot',
          tracks: [
            _track(
              kind: ProjectTimelineTrackKind.video,
              clips: [
                _clip(),
                _clip(clipId: 'clip-2'),
              ],
            ),
            _track(
              kind: ProjectTimelineTrackKind.audio,
              clips: [_clip(clipId: 'clip-0')],
            ),
          ],
        ),
      ),
    );
    expect(find.text('Title shot'), findsOneWidget);
    // The counts line also states what the sequence IS now, because the three values the
    // renderer reads are settable and a person reading "holds 3 clips" still cannot tell a
    // 1080p shot from a 320x180 one.
    expect(
      find.textContaining('2 track(s) · 3 clip(s)'),
      findsOneWidget,
      reason: 'the counts are still the first thing the line says',
    );
  });

  testWidgets('a failed read names the reason instead of looking empty', (
    tester,
  ) async {
    await _pump(
      tester,
      const SequenceContentsPanel(
        sequence: null,
        error: 'That sequence is gone.',
      ),
    );
    // "Could not read" and "holds nothing" are different answers, and a panel that
    // drew the second for the first would hide a real problem.
    expect(
      find.byKey(const ValueKey('sequence-contents-error')),
      findsOneWidget,
    );
    expect(find.byKey(const ValueKey('sequence-contents-empty')), findsNothing);
  });

  testWidgets('a locked track says it is locked', (tester) async {
    await _pump(
      tester,
      SequenceContentsPanel(
        sequence: _read(
          name: 'Shot',
          tracks: [
            _track(
              kind: ProjectTimelineTrackKind.video,
              locked: true,
              clips: [_clip()],
            ),
          ],
        ),
      ),
    );
    expect(find.byIcon(Icons.lock_outline), findsOneWidget);
  });

  testWidgets('a compound clip is named by the sequence it draws', (
    tester,
  ) async {
    await _pump(
      tester,
      SequenceContentsPanel(
        sequence: _read(
          name: 'Shot',
          tracks: [
            _track(
              kind: ProjectTimelineTrackKind.video,
              clips: [
                _clip(
                  kind: ProjectTimelineClipContentKind.compound,
                  sequenceId: 'sequence-2',
                  sequenceName: 'Shot 2',
                ),
              ],
            ),
          ],
        ),
      ),
    );
    // A sequence inside a sequence says WHICH one: two compounds of two different
    // sequences are two different pictures, and a row reading only "Sequence" would
    // make them the same shape on screen.
    //
    // It says which one by NAME. This lane used to assert `Sequence sequence-2` — the id —
    // and it was pinning the defect rather than the contract: an identifier a person cannot
    // read is not a name, and R16p says a surface that shows a compound clip shows the
    // sequence's name. The fixture now carries one, and the id must not reach the screen.
    expect(find.text('Shot 2'), findsOneWidget);
    expect(find.textContaining('sequence-2'), findsNothing);
  });

  testWidgets('an empty sequence offers the way past it', (tester) async {
    final asked = <ProjectTimelineTrackKind>[];
    await _pump(
      tester,
      SequenceContentsPanel(
        sequence: _read(name: 'Shot', tracks: const []),
        onAddTrack: asked.add,
      ),
    );
    // A panel that states "this sequence is empty" and stops leaves the person with a
    // fact and no way past it. The buttons are the way past it.
    expect(
      find.byKey(const ValueKey('sequence-add-video-track')),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const ValueKey('sequence-add-audio-track')));
    await tester.pumpAndSettle();
    expect(asked, [ProjectTimelineTrackKind.audio]);
  });

  testWidgets('a clip can be taken out of the sequence', (tester) async {
    final removed = <String>[];
    await _pump(
      tester,
      SequenceContentsPanel(
        sequence: _read(
          name: 'Shot',
          tracks: [
            _track(
              kind: ProjectTimelineTrackKind.video,
              clips: [_clip(clipId: 'clip-9', mediaName: 'b-roll.mov')],
            ),
          ],
        ),
        onRemoveClip: (clip) => removed.add(clip.clipId),
      ),
    );
    expect(find.text('b-roll.mov'), findsOneWidget);
    await tester.tap(
      find.byKey(const ValueKey('sequence-remove-track-1-clip-9')),
    );
    await tester.pumpAndSettle();
    expect(removed, ['clip-9']);
  });

  testWidgets('with no session the edits are absent, not inert', (
    tester,
  ) async {
    await _pump(
      tester,
      SequenceContentsPanel(
        sequence: _read(name: 'Shot', tracks: const []),
      ),
    );
    // A button that cannot act teaches people not to trust the ones beside it.
    expect(
      find.byKey(const ValueKey('sequence-add-video-track')),
      findsNothing,
    );
    expect(find.byType(OutlinedButton), findsNothing);
  });
}
