import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/timeline_clip_clipboard.dart';

ProjectTimelineClip _compound({String? sequenceId = 'sequence-1'}) =>
    ProjectTimelineClip(
      clipId: 'clip-1',
      contentKind: ProjectTimelineClipContentKind.compound,
      sequenceId: sequenceId,
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(5), 1),
    );

ProjectTimelineClipSnapshot _snapshot() => ProjectTimelineClipSnapshot(
  contentJson: '{"type":"compound","sequence":"sequence-1"}',
  settingsJson: '{"kind":"visual","value":{}}',
  timelineDuration: ProjectRationalTime(BigInt.from(5), 1),
);

void main() {
  test(
    'a copied clip carries its full content snapshot and source track kind',
    () {
      final clipboard = TimelineClipClipboard.fromClip(
        _compound(),
        trackKind: ProjectTimelineTrackKind.video,
        snapshot: _snapshot(),
      );
      // A recreated clip reads the snapshot's content and settings instead of
      // being rebuilt from a media id or an empty title: a sequence clip pastes
      // as the sequence it draws.
      expect(clipboard.contentKind, ProjectTimelineClipContentKind.compound);
      expect(clipboard.trackKind, ProjectTimelineTrackKind.video);
      expect(clipboard.snapshot.contentJson, contains('"type":"compound"'));
      expect(clipboard.snapshot.settingsJson, contains('"kind":"visual"'));
      expect(clipboard.duration.canonical, '5/1');
    },
  );
}
