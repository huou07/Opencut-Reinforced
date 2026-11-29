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

void main() {
  test('a sequence clip copies the sequence it draws, not its text', () {
    final clipboard = TimelineClipClipboard.fromClip(_compound());
    expect(clipboard, isNotNull);
    // The defect this lane exists for: before the compound arm, a sequence clip
    // fell into the text branch and was copied as an empty title, so a paste
    // recreated the sequence as a blank caption.
    expect(clipboard!.contentKind, ProjectTimelineClipContentKind.compound);
    expect(clipboard.sequenceId, 'sequence-1');
    expect(
      clipboard.text,
      isNull,
      reason: 'a sequence clip has no text to copy',
    );
  });

  test('a sequence clip with no sequence cannot be copied', () {
    // A clip that cannot say what it draws cannot be recreated: copying nothing is
    // honest, and it is what stops a paste inventing one.
    expect(TimelineClipClipboard.fromClip(_compound(sequenceId: null)), isNull);
  });
}
